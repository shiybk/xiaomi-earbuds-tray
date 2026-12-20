use std::sync::{Arc, Mutex};

use windows::core::{implement, Result as WinResult, GUID, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::common::WM_APP_AUDIO_CHANGED;

const PKEY_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0),
    pid: 14,
};

#[derive(Debug, Clone, Default)]
pub struct AudioSnapshot {
    pub display_name: String,
    pub volume: i32,
    pub muted: bool,
    pub valid: bool,
}

fn normalize_no_space_lower(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'))
        .flat_map(|c| {
            if c.is_ascii() {
                vec![c.to_ascii_lowercase()]
            } else {
                vec![c]
            }
        })
        .collect()
}

fn clean_display_name(friendly: &str, fallback: &str) -> String {
    if let Some(l) = friendly.find('(') {
        if friendly.ends_with(')') && l + 1 < friendly.len() - 1 {
            let inner = friendly[l + 1..friendly.len() - 1].trim();
            if !inner.is_empty() {
                return inner.to_string();
            }
        }
    }
    if friendly.is_empty() {
        fallback.to_string()
    } else {
        friendly.to_string()
    }
}

fn get_endpoint_friendly_name(dev: &IMMDevice) -> String {
    let Ok(store) = (unsafe { dev.OpenPropertyStore(STGM_READ) }) else {
        return String::new();
    };
    let Ok(pv) = (unsafe { store.GetValue(&PKEY_FRIENDLY_NAME) }) else {
        return String::new();
    };
    if let Ok(pw) = unsafe { PropVariantToStringAlloc(&pv) } {
        let s = unsafe { pw.to_string().unwrap_or_default() };
        unsafe {
            CoTaskMemFree(Some(pw.0 as *const _));
        }
        return s;
    }
    String::new()
}

fn get_device_id(dev: &IMMDevice) -> String {
    let Ok(pw) = (unsafe { dev.GetId() }) else {
        return String::new();
    };
    let s = unsafe { pw.to_string().unwrap_or_default() };
    unsafe {
        CoTaskMemFree(Some(pw.0 as *const _));
    }
    s
}

#[implement(IMMNotificationClient)]
struct NotificationClient {
    hwnd: isize,
}

impl NotificationClient {
    fn post(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut std::ffi::c_void),
                    WM_APP_AUDIO_CHANGED,
                    WPARAM(1),
                    LPARAM(0),
                );
            }
        }
    }
}

impl IMMNotificationClient_Impl for NotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _dwnewstate: windows::Win32::Media::Audio::DEVICE_STATE,
    ) -> WinResult<()> {
        self.post();
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> WinResult<()> {
        self.post();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> WinResult<()> {
        self.post();
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: windows::Win32::Media::Audio::EDataFlow,
        role: windows::Win32::Media::Audio::ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> WinResult<()> {
        if flow == eRender && role == eConsole {
            self.post();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> WinResult<()> {
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    hwnd: isize,
    snap: Arc<Mutex<AudioSnapshot>>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> WinResult<()> {
        if pnotify.is_null() {
            return Ok(());
        }
        let n = unsafe { &*pnotify };
        if let Ok(mut g) = self.snap.lock() {
            g.volume = (n.fMasterVolume * 100.0).round().clamp(0.0, 100.0) as i32;
            g.muted = n.bMuted.as_bool();
        }
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut std::ffi::c_void),
                    WM_APP_AUDIO_CHANGED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        Ok(())
    }
}

pub struct AudioService {
    hwnd: isize,
    match_key: String,
    enumerator: Option<IMMDeviceEnumerator>,
    notif_client: Option<IMMNotificationClient>,
    dev: Option<IMMDevice>,
    vol: Option<IAudioEndpointVolume>,
    vol_cb: Option<IAudioEndpointVolumeCallback>,
    dev_id: String,
    snap: Arc<Mutex<AudioSnapshot>>,
}

impl AudioService {
    pub fn new() -> Self {
        Self {
            hwnd: 0,
            match_key: String::new(),
            enumerator: None,
            notif_client: None,
            dev: None,
            vol: None,
            vol_cb: None,
            dev_id: String::new(),
            snap: Arc::new(Mutex::new(AudioSnapshot::default())),
        }
    }

    pub fn start(&mut self, notify_hwnd: HWND, initial_key: &str) {
        self.hwnd = notify_hwnd.0 as isize;
        self.match_key = initial_key.to_string();
        self.resolve();
    }

    pub fn stop(&mut self) {
        self.release_endpoint();
        if let Some(ref en) = self.enumerator {
            if let Some(ref nc) = self.notif_client {
                unsafe {
                    let _ = en.UnregisterEndpointNotificationCallback(nc);
                }
            }
        }
        self.notif_client = None;
        self.enumerator = None;
    }

    pub fn set_match_key(&mut self, key: &str) {
        if !key.is_empty() && key != self.match_key {
            self.match_key = key.to_string();
            self.resolve();
        }
    }

    pub fn refresh(&mut self) {
        self.resolve();
    }

    pub fn get_snapshot(&self) -> AudioSnapshot {
        self.snap.lock().unwrap().clone()
    }

    pub fn set_volume(&mut self, pct: i32) -> bool {
        if self.vol.is_none() {
            self.resolve();
        }
        let Some(ref vol) = self.vol else {
            return false;
        };
        let pct = pct.clamp(0, 100);
        let f = pct as f32 / 100.0;
        if unsafe { vol.SetMasterVolumeLevelScalar(f, std::ptr::null()) }.is_err() {
            return false;
        }
        let mut muted = unsafe { vol.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
        if pct > 0 && muted {
            if unsafe { vol.SetMute(false, std::ptr::null()) }.is_ok() {
                muted = false;
            }
        }
        if let Ok(mut g) = self.snap.lock() {
            g.volume = pct;
            g.muted = muted;
        }
        true
    }

    pub fn set_mute(&mut self, muted: bool) -> bool {
        if self.vol.is_none() {
            self.resolve();
        }
        let Some(ref vol) = self.vol else {
            return false;
        };
        if unsafe { vol.SetMute(muted, std::ptr::null()) }.is_err() {
            return false;
        }
        if let Ok(mut g) = self.snap.lock() {
            g.muted = muted;
        }
        true
    }

    fn release_endpoint(&mut self) {
        if let (Some(ref vol), Some(ref cb)) = (&self.vol, &self.vol_cb) {
            unsafe {
                let _ = vol.UnregisterControlChangeNotify(cb);
            }
        }
        self.vol_cb = None;
        self.vol = None;
        self.dev = None;
        self.dev_id.clear();
    }

    fn resolve(&mut self) {
        if self.enumerator.is_none() {
            if let Ok(en) = unsafe {
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            } {
                let client: IMMNotificationClient = NotificationClient { hwnd: self.hwnd }.into();
                unsafe {
                    let _ = en.RegisterEndpointNotificationCallback(&client);
                }
                self.notif_client = Some(client);
                self.enumerator = Some(en);
            }
        }
        let Some(ref en) = self.enumerator else {
            return;
        };

        let default_id = unsafe { en.GetDefaultAudioEndpoint(eRender, eConsole) }
            .ok()
            .map(|d| get_device_id(&d))
            .unwrap_or_default();

        let Ok(col) = (unsafe { en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }) else {
            self.release_endpoint();
            *self.snap.lock().unwrap() = AudioSnapshot::default();
            return;
        };

        let count = unsafe { col.GetCount() }.unwrap_or(0);
        let mut cands: Vec<(String, String, IMMDevice)> = Vec::new();
        for i in 0..count {
            if let Ok(d) = unsafe { col.Item(i) } {
                let id = get_device_id(&d);
                let friendly = get_endpoint_friendly_name(&d);
                cands.push((id, friendly, d));
            }
        }

        let norm_key = normalize_no_space_lower(&self.match_key);
        let mut picked_idx: Option<usize> = None;
        if !norm_key.is_empty() {
            for (i, (id, friendly, _)) in cands.iter().enumerate() {
                if normalize_no_space_lower(friendly).contains(&norm_key) {
                    if *id == default_id || picked_idx.is_none() {
                        picked_idx = Some(i);
                        if *id == default_id {
                            break;
                        }
                    }
                }
            }
        }
        if picked_idx.is_none() {
            picked_idx = cands
                .iter()
                .position(|(id, _, _)| *id == default_id)
                .or_else(|| if cands.is_empty() { None } else { Some(0) });
        }

        let Some(idx) = picked_idx else {
            self.release_endpoint();
            *self.snap.lock().unwrap() = AudioSnapshot::default();
            return;
        };

        let (pick_id, pick_friendly, pick_dev) = &cands[idx];
        let rebind = *pick_id != self.dev_id || self.vol.is_none();
        if rebind {
            self.release_endpoint();
            self.dev_id = pick_id.clone();
            self.dev = Some(pick_dev.clone());
            if let Ok(vol) = unsafe { pick_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) } {
                let cb: IAudioEndpointVolumeCallback = VolumeCallback {
                    hwnd: self.hwnd,
                    snap: Arc::clone(&self.snap),
                }
                .into();
                unsafe {
                    let _ = vol.RegisterControlChangeNotify(&cb);
                }
                self.vol_cb = Some(cb);
                self.vol = Some(vol);
            }
        }

        let mut next = AudioSnapshot {
            display_name: clean_display_name(pick_friendly, &self.match_key),
            valid: self.vol.is_some(),
            volume: 0,
            muted: false,
        };
        if let Some(ref vol) = self.vol {
            if let Ok(scalar) = unsafe { vol.GetMasterVolumeLevelScalar() } {
                next.volume = (scalar * 100.0).round().clamp(0.0, 100.0) as i32;
            }
            if let Ok(muted) = unsafe { vol.GetMute() } {
                next.muted = muted.as_bool();
            }
        }
        *self.snap.lock().unwrap() = next;
    }
}

impl Drop for AudioService {
    fn drop(&mut self) {
        self.stop();
    }
}
