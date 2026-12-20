use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use windows::core::{GUID, HSTRING};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattCharacteristicProperties,
    GattClientCharacteristicConfigurationDescriptorValue, GattCommunicationStatus,
    GattDeviceService, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::{
    BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::SetEvent;

use crate::config::log_line;

const UUID_AIVS_SERVICE: GUID = GUID::from_u128(0x0000AF00_0000_1000_8000_00805F9B34FB);
const UUID_WRITE_STD: GUID = GUID::from_u128(0x0000AF05_0000_1000_8000_00805F9B34FB);
const UUID_NOTIFY_STD: GUID = GUID::from_u128(0x0000AF06_0000_1000_8000_00805F9B34FB);
const UUID_WRITE_ANBEI: GUID = GUID::from_u128(0x0000AF07_0000_1000_8000_00805F9B34FB);
const UUID_NOTIFY_ANBEI: GUID = GUID::from_u128(0x0000AF08_0000_1000_8000_00805F9B34FB);

#[derive(Clone, Copy)]
struct SendHandle(isize);
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

impl SendHandle {
    fn signal(self) {
        if self.0 != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(self.0 as *mut std::ffi::c_void));
            }
        }
    }
}

pub struct BleGattSession {
    dev: Option<BluetoothLEDevice>,
    svc: Option<GattDeviceService>,
    write_ch: Option<GattCharacteristic>,
    notify_ch: Option<GattCharacteristic>,
    val_tok: EventRegistrationToken,
    conn_tok: EventRegistrationToken,
    connected: Arc<AtomicBool>,
    rx_buf: Arc<Mutex<Vec<u8>>>,
}

impl BleGattSession {
    pub fn new() -> Self {
        Self {
            dev: None,
            svc: None,
            write_ch: None,
            notify_ch: None,
            val_tok: EventRegistrationToken::default(),
            conn_tok: EventRegistrationToken::default(),
            connected: Arc::new(AtomicBool::new(false)),
            rx_buf: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn connect(&mut self, bt_addr: u64, device_name: &str, wake_ev: HANDLE) -> bool {
        self.close();
        let wake = SendHandle(wake_ev.0 as isize);

        let mut dev = BluetoothLEDevice::FromBluetoothAddressAsync(bt_addr)
            .ok()
            .and_then(|op| op.get().ok());

        if dev.is_none() && !device_name.is_empty() {
            if let Ok(selector) = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) {
                if let Ok(list) = DeviceInformation::FindAllAsyncAqsFilter(&selector)
                    .and_then(|op| op.get())
                {
                    let target = HSTRING::from(device_name);
                    for info in list {
                        if info.Name().ok().as_ref() == Some(&target) {
                            if let Ok(id) = info.Id() {
                                if let Ok(d) =
                                    BluetoothLEDevice::FromIdAsync(&id).and_then(|op| op.get())
                                {
                                    dev = Some(d);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        let Some(dev) = dev else {
            return false;
        };

        let Ok(svcs_res) = dev
            .GetGattServicesForUuidWithCacheModeAsync(
                UUID_AIVS_SERVICE,
                BluetoothCacheMode::Uncached,
            )
            .and_then(|op| op.get())
        else {
            let _ = dev.Close();
            return false;
        };

        if svcs_res.Status().ok() != Some(GattCommunicationStatus::Success) {
            let _ = dev.Close();
            return false;
        }
        let Ok(services) = svcs_res.Services() else {
            let _ = dev.Close();
            return false;
        };
        if services.Size().unwrap_or(0) == 0 {
            let _ = dev.Close();
            return false;
        }
        let Ok(svc) = services.GetAt(0) else {
            let _ = dev.Close();
            return false;
        };

        let Ok(chs_res) = svc
            .GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Uncached)
            .and_then(|op| op.get())
        else {
            let _ = svc.Close();
            let _ = dev.Close();
            return false;
        };
        if chs_res.Status().ok() != Some(GattCommunicationStatus::Success) {
            let _ = svc.Close();
            let _ = dev.Close();
            return false;
        }
        let Ok(chars) = chs_res.Characteristics() else {
            let _ = svc.Close();
            let _ = dev.Close();
            return false;
        };

        let (mut w_std, mut n_std, mut w_anb, mut n_anb) = (None, None, None, None);
        for c in chars {
            if let Ok(u) = c.Uuid() {
                if u == UUID_WRITE_STD {
                    w_std = Some(c);
                } else if u == UUID_NOTIFY_STD {
                    n_std = Some(c);
                } else if u == UUID_WRITE_ANBEI {
                    w_anb = Some(c);
                } else if u == UUID_NOTIFY_ANBEI {
                    n_anb = Some(c);
                }
            }
        }

        let (Some(w_pick), Some(n_pick)) = (w_std.or(w_anb), n_std.or(n_anb)) else {
            let _ = svc.Close();
            let _ = dev.Close();
            return false;
        };

        self.connected.store(true, Ordering::SeqCst);

        let rx_ref = Arc::clone(&self.rx_buf);
        let val_handler = TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
            move |_sender, args| {
                if let Some(args) = args {
                    if let Ok(buf) = args.CharacteristicValue() {
                        let len = buf.Length().unwrap_or(0);
                        if len > 0 {
                            if let Ok(reader) = DataReader::FromBuffer(&buf) {
                                let mut tmp = vec![0u8; len as usize];
                                if reader.ReadBytes(&mut tmp).is_ok() {
                                    if let Ok(mut g) = rx_ref.lock() {
                                        g.extend_from_slice(&tmp);
                                    }
                                    wake.signal();
                                }
                            }
                        }
                    }
                }
                Ok(())
            },
        );
        self.val_tok = n_pick.ValueChanged(&val_handler).unwrap_or_default();

        let conn_ref = Arc::clone(&self.connected);
        let conn_handler =
            TypedEventHandler::<BluetoothDevice, windows::core::IInspectable>::new(move |_, _| {
                let _ = &conn_ref;
                Ok(())
            });
        let _ = conn_handler;

        let le_conn_ref = Arc::clone(&self.connected);
        let le_conn_handler =
            TypedEventHandler::<BluetoothLEDevice, windows::core::IInspectable>::new(
                move |sender, _| {
                    if let Some(d) = sender {
                        if d.ConnectionStatus().ok() != Some(BluetoothConnectionStatus::Connected) {
                            le_conn_ref.store(false, Ordering::SeqCst);
                            wake.signal();
                        }
                    }
                    Ok(())
                },
            );
        self.conn_tok = dev
            .ConnectionStatusChanged(&le_conn_handler)
            .unwrap_or_default();

        self.dev = Some(dev);
        self.svc = Some(svc);
        self.write_ch = Some(w_pick);
        self.notify_ch = Some(n_pick);

        let notify_ok = self
            .notify_ch
            .as_ref()
            .and_then(|c| {
                c.WriteClientCharacteristicConfigurationDescriptorAsync(
                    GattClientCharacteristicConfigurationDescriptorValue::Notify,
                )
                .ok()
            })
            .and_then(|op| op.get().ok())
            == Some(GattCommunicationStatus::Success);

        if !notify_ok {
            self.close();
            return false;
        }
        true
    }

    pub fn send_frame(&self, frame: &[u8]) -> bool {
        if !self.is_connected() || frame.is_empty() {
            return false;
        }
        let Some(ref ch) = self.write_ch else {
            return false;
        };
        let Ok(dw) = DataWriter::new() else {
            return false;
        };
        if dw.WriteBytes(frame).is_err() {
            return false;
        }
        let Ok(buf) = dw.DetachBuffer() else {
            return false;
        };
        let props = ch.CharacteristicProperties().unwrap_or_default();
        let no_resp = (props.0 & GattCharacteristicProperties::WriteWithoutResponse.0) != 0;
        let opt = if no_resp {
            GattWriteOption::WriteWithoutResponse
        } else {
            GattWriteOption::WriteWithResponse
        };
        match ch
            .WriteValueWithOptionAsync(&buf, opt)
            .and_then(|op| op.get())
        {
            Ok(GattCommunicationStatus::Success) => true,
            _ => {
                self.connected.store(false, Ordering::SeqCst);
                false
            }
        }
    }

    pub fn pop_received(&self) -> Vec<u8> {
        if let Ok(mut g) = self.rx_buf.lock() {
            std::mem::take(&mut *g)
        } else {
            Vec::new()
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    pub fn close(&mut self) {
        self.connected.store(false, Ordering::SeqCst);
        if let Some(ref ch) = self.notify_ch {
            if self.val_tok.Value != 0 {
                let _ = ch.RemoveValueChanged(self.val_tok);
            }
        }
        if let Some(ref dev) = self.dev {
            if self.conn_tok.Value != 0 {
                let _ = dev.RemoveConnectionStatusChanged(self.conn_tok);
            }
        }
        self.val_tok = EventRegistrationToken::default();
        self.conn_tok = EventRegistrationToken::default();
        if let Some(svc) = self.svc.take() {
            let _ = svc.Close();
        }
        if let Some(dev) = self.dev.take() {
            let _ = dev.Close();
        }
        self.write_ch = None;
        self.notify_ch = None;
        if let Ok(mut g) = self.rx_buf.lock() {
            g.clear();
        }
    }
}

impl Drop for BleGattSession {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct BtConnWatcher {
    dev: Option<BluetoothDevice>,
    tok: EventRegistrationToken,
    mac: u64,
    status: Arc<AtomicI32>,
}

impl BtConnWatcher {
    pub fn new() -> Self {
        Self {
            dev: None,
            tok: EventRegistrationToken::default(),
            mac: 0,
            status: Arc::new(AtomicI32::new(-1)),
        }
    }

    pub fn bind(&mut self, mac: u64, wake_ev: HANDLE) -> bool {
        self.unbind();
        self.mac = mac;
        let wake = SendHandle(wake_ev.0 as isize);

        let dev = BluetoothDevice::FromBluetoothAddressAsync(mac)
            .ok()
            .and_then(|op| op.get().ok());
        let Some(dev) = dev else {
            self.status.store(-1, Ordering::SeqCst);
            log_line(&format!(
                "系统蓝牙对象不可用 mac={:012X}，退回轮询模式",
                mac
            ));
            return false;
        };

        let init_st = i32::from(
            dev.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Connected),
        );
        self.status.store(init_st, Ordering::SeqCst);

        let st_ref = Arc::clone(&self.status);
        let handler =
            TypedEventHandler::<BluetoothDevice, windows::core::IInspectable>::new(
                move |sender, _| {
                    if let Some(d) = sender {
                        let s = i32::from(
                            d.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Connected),
                        );
                        let prev = st_ref.swap(s, Ordering::SeqCst);
                        if prev != s {
                            log_line(&format!(
                                "系统蓝牙连接状态：{}",
                                if s != 0 { "已连接" } else { "已断开" }
                            ));
                            wake.signal();
                        }
                    }
                    Ok(())
                },
            );
        self.tok = dev.ConnectionStatusChanged(&handler).unwrap_or_default();
        self.dev = Some(dev);
        log_line(&format!(
            "系统蓝牙连接状态：{}",
            if init_st != 0 { "已连接" } else { "已断开" }
        ));
        true
    }

    pub fn unbind(&mut self) {
        if let Some(dev) = self.dev.take() {
            if self.tok.Value != 0 {
                let _ = dev.RemoveConnectionStatusChanged(self.tok);
            }
            let _ = dev.Close();
        }
        self.tok = EventRegistrationToken::default();
        self.status.store(-1, Ordering::SeqCst);
    }

    pub fn bound_mac(&self) -> u64 {
        self.mac
    }

    pub fn status(&self) -> i32 {
        let Some(ref dev) = self.dev else {
            return -1;
        };
        if let Ok(st) = dev.ConnectionStatus() {
            let s = i32::from(st == BluetoothConnectionStatus::Connected);
            self.status.store(s, Ordering::SeqCst);
            s
        } else {
            self.status.load(Ordering::SeqCst)
        }
    }
}

impl Drop for BtConnWatcher {
    fn drop(&mut self) {
        self.unbind();
    }
}
