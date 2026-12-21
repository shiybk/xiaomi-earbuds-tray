use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Networking::WinSock::{
    closesocket, recv, WSACloseEvent, WSACreateEvent, WSAEnumNetworkEvents, WSAEventSelect,
    WSAGetLastError, WSAStartup, WSAWaitForMultipleEvents, FD_CLOSE, FD_READ, INVALID_SOCKET,
    SEND_RECV_FLAGS, SOCKET, WSADATA, WSAEHOSTDOWN, WSAEHOSTUNREACH, WSAENETUNREACH, WSAETIMEDOUT,
    WSAEWOULDBLOCK, WSANETWORKEVENTS, WSA_INVALID_EVENT,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForSingleObject, INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::common::{
    hex_to_mac, mac_to_hex, WM_APP_AUTO_POPUP, WM_APP_CMD_RESULT, WM_APP_LINK_UPDATED,
};
use crate::config::{invalidate_device_cache, log_line, save_device_cache, PersistedConfig};
use crate::protocol::aivs::{
    apply_aivs_frame, build_query_configs, build_query_target_info, build_set_anc_mode_ext,
    build_set_eq_mode, build_set_game_mode, build_set_multipoint, AivsFrame, AivsStreamParser,
};
use crate::protocol::gfps::{apply_gfps_packet, GfpsStreamParser};
use crate::protocol::{transport_label, HeadsetSnapshot, LinkState, PairedDevice, TransportKind};

use super::ble::{BleGattSession, BtConnWatcher};
use super::pnp::{enum_paired_audio_devices, format_discovery_report};
use super::rfcomm::{
    build_channel_candidates, send_all_rfcomm, try_probe_aivs_rfcomm, try_probe_gfps_rfcomm,
};

const POLL_VISIBLE_MS: i64 = 4000;
const POLL_HIDDEN_MS: i64 = 20000;
const RETRY_MIN_MS: u32 = 5000;
const RETRY_MAX_MS: u32 = 60000;
const RETRY_CONNECTED_MIN_MS: u32 = 2000;
const RETRY_CONNECTED_MAX_MS: u32 = 15000;
const IDLE_DISCONNECTED_MS: u32 = 30000;
const ACL_SETTLE_MS: u32 = 1500;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn log_battery(s: &HeadsetSnapshot, src: &str) {
    let fmt = |v: i32| {
        if v < 0 {
            "-".to_string()
        } else {
            format!("{v}%")
        }
    };
    log_line(&format!(
        "电量 L={} R={} C={} ({})",
        fmt(s.batt_l),
        fmt(s.batt_r),
        fmt(s.batt_c),
        src
    ));
}

#[derive(Clone, Copy)]
enum OutgoingCmd {
    QueryConfigs,
    SetAnc { mode: i32, level: i32, use_cfg: bool },
    SetEq { eq: i32 },
    SetGame { on: bool },
    SetMultipoint { on: bool },
}

#[derive(Clone, Copy)]
struct PendingAnc {
    seq: u8,
    mode: i32,
    level: i32,
    is_level_cmd: bool,
    sent_via_cfg: bool,
    tried_fallback: bool,
    prev: (i32, i32, i32), // (anc_mode, anc_level, trans_level)
    deadline_ms: i64,
}

#[allow(clippy::too_many_arguments)]
fn process_aivs_frames<F: FnMut() -> u8>(
    inner: &EngineInner,
    active_transport: TransportKind,
    ble: &BleGattSession,
    sock: SOCKET,
    frames: &[AivsFrame],
    next_seq: &mut F,
    missed_polls: &mut i32,
    poll_pending: &mut bool,
    confirmed_anc: &mut (i32, i32, i32),
    pending_anc: &mut Option<PendingAnc>,
) {
    let send_bytes = |pkt: &[u8]| -> bool {
        if active_transport == TransportKind::AivsBle {
            ble.send_frame(pkt)
        } else if sock != INVALID_SOCKET {
            send_all_rfcomm(sock, pkt)
        } else {
            false
        }
    };

    let mut any_changed = false;
    let mut batt_log = None;
    for f in frames {
        *missed_polls = 0;
        if f.opcode == 0x02 {
            *poll_pending = false;
        }
        let (r, ack, cur_anc, anc_via_target, anc_via_cfg, anc_cfg_len) = {
            let mut g = inner.state.lock().unwrap();
            let res = apply_aivs_frame(&mut g.snap, f);
            if res.0.got_battery || res.0.changed {
                g.snap.updated_ms = now_ms();
            }
            if res.0.got_battery && res.0.changed {
                batt_log = Some((g.snap.clone(), f.opcode));
            }
            (
                res.0,
                res.1,
                (g.snap.anc_mode, g.snap.anc_level, g.snap.trans_level),
                g.snap.anc_via_target,
                g.snap.anc_via_cfg,
                g.snap.anc_cfg_len,
            )
        };
        if let Some(ack_pkt) = ack {
            let _ = send_bytes(&ack_pkt);
        }
        if r.changed {
            any_changed = true;
        }
        if r.anc_updated {
            *confirmed_anc = cur_anc;
            if let Some(pa) = *pending_anc {
                if f.opcode == 0xF4 || cur_anc.0 == pa.mode {
                    *pending_anc = None;
                    inner.post_snap_changed(Some((true, cur_anc.0)));
                    any_changed = false;
                }
            }
        } else if let Some(mut pa) = *pending_anc {
            let expected_op = if pa.sent_via_cfg { 0xF2 } else { 0x08 };
            if r.write_ack_ok && (r.ack_seq == pa.seq || r.ack_opcode == expected_op) {
                {
                    let mut g = inner.state.lock().unwrap();
                    g.snap.anc_mode = pa.mode;
                    if pa.is_level_cmd {
                        if pa.mode == 1 {
                            g.snap.anc_level = pa.level;
                        } else if pa.mode == 2 {
                            g.snap.trans_level = pa.level;
                        }
                    }
                    g.snap.updated_ms = now_ms();
                    *confirmed_anc = (g.snap.anc_mode, g.snap.anc_level, g.snap.trans_level);
                }
                *pending_anc = None;
                inner.post_snap_changed(Some((true, pa.mode)));
                any_changed = false;
            } else if let Some(err) = r.write_ack_err {
                if r.ack_seq == pa.seq {
                    let can_fallback = !pa.is_level_cmd
                        && !pa.tried_fallback
                        && ((pa.sent_via_cfg && anc_via_target)
                            || (!pa.sent_via_cfg && anc_via_cfg)
                            || !anc_via_cfg);
                    if can_fallback && !pa.is_level_cmd && !pa.tried_fallback {
                        pa.sent_via_cfg = !pa.sent_via_cfg;
                        pa.tried_fallback = true;
                        pa.seq = next_seq();
                        pa.deadline_ms = now_ms() + 1400;
                        let fb = build_set_anc_mode_ext(
                            pa.seq,
                            pa.mode,
                            pa.level,
                            pa.sent_via_cfg,
                            anc_cfg_len == 1,
                        );
                        log_line(&format!(
                            "降噪指令应答 err=0x{:02X}，切换备用协议 op=0x{:02X} 重试",
                            err,
                            if pa.sent_via_cfg { 0xF2 } else { 0x08 }
                        ));
                        if send_bytes(&fb) {
                            *pending_anc = Some(pa);
                        } else {
                            {
                                let mut g = inner.state.lock().unwrap();
                                g.snap.anc_mode = pa.prev.0;
                                g.snap.anc_level = pa.prev.1;
                                g.snap.trans_level = pa.prev.2;
                            }
                            *pending_anc = None;
                            inner.post_snap_changed(Some((false, pa.prev.0)));
                            any_changed = false;
                        }
                    } else {
                        {
                            let mut g = inner.state.lock().unwrap();
                            g.snap.anc_mode = pa.prev.0;
                            g.snap.anc_level = pa.prev.1;
                            g.snap.trans_level = pa.prev.2;
                        }
                        *pending_anc = None;
                        log_line(&format!("降噪模式切换失败 err=0x{:02X}，已回滚", err));
                        inner.post_snap_changed(Some((false, pa.prev.0)));
                        any_changed = false;
                    }
                }
            }
        }
    }
    if let Some((snap_cp, op)) = batt_log {
        log_battery(&snap_cp, if op == 0x0E { "push" } else { "poll" });
    }
    if any_changed {
        inner.post_snap_changed(None);
    }
}

#[derive(Clone, Copy)]
struct SharedHandles {
    hwnd: isize,
    wake_ev: isize,
}
unsafe impl Send for SharedHandles {}
unsafe impl Sync for SharedHandles {}

impl SharedHandles {
    fn post(self, msg: u32, wp: usize, lp: isize) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut std::ffi::c_void),
                    msg,
                    WPARAM(wp),
                    LPARAM(lp),
                );
            }
        }
    }

    fn wake(self) {
        if self.wake_ev != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(self.wake_ev as *mut std::ffi::c_void));
            }
        }
    }

    fn wake_handle(self) -> HANDLE {
        HANDLE(self.wake_ev as *mut std::ffi::c_void)
    }
}

struct EngineState {
    snap: HeadsetSnapshot,
    paired: Vec<PairedDevice>,
    cfg: PersistedConfig,
    tx_queue: VecDeque<OutgoingCmd>,
}

struct EngineInner {
    stop_flag: AtomicBool,
    visible: AtomicBool,
    refresh_req: AtomicBool,
    rediscover_req: AtomicBool,
    kick_req: AtomicBool,
    switch_mac: AtomicU64,
    handles: Mutex<SharedHandles>,
    state: Mutex<EngineState>,
}

impl EngineInner {
    fn post_snap_changed(&self, cmd_res: Option<(bool, i32)>) {
        let h = *self.handles.lock().unwrap();
        h.post(WM_APP_LINK_UPDATED, 0, 0);
        if let Some((ok, val)) = cmd_res {
            h.post(WM_APP_CMD_RESULT, usize::from(ok), val as isize);
        }
    }

    fn set_state(&self, st: LinkState) {
        let changed = {
            let mut g = self.state.lock().unwrap();
            if g.snap.state != st {
                g.snap.state = st;
                true
            } else {
                false
            }
        };
        if changed {
            let label = match st {
                LinkState::Live => "live",
                LinkState::Connecting => "connecting",
                LinkState::Offline => "offline",
            };
            log_line(&format!("链路状态：{label}"));
            self.post_snap_changed(None);
        }
    }
}

pub struct BluetoothLink {
    inner: Arc<EngineInner>,
    thread: Option<JoinHandle<()>>,
}

impl BluetoothLink {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(EngineInner {
                stop_flag: AtomicBool::new(false),
                visible: AtomicBool::new(false),
                refresh_req: AtomicBool::new(false),
                rediscover_req: AtomicBool::new(false),
                kick_req: AtomicBool::new(false),
                switch_mac: AtomicU64::new(0),
                handles: Mutex::new(SharedHandles { hwnd: 0, wake_ev: 0 }),
                state: Mutex::new(EngineState {
                    snap: HeadsetSnapshot::default(),
                    paired: Vec::new(),
                    cfg: PersistedConfig::default(),
                    tx_queue: VecDeque::new(),
                }),
            }),
            thread: None,
        }
    }

    pub fn start(&mut self, notify_hwnd: HWND, initial_cfg: &PersistedConfig) {
        if self.thread.is_some() {
            return;
        }
        unsafe {
            let mut wsa = WSADATA::default();
            let _ = WSAStartup(0x0202, &mut wsa);
        }
        let wake_ev = unsafe { CreateEventW(None, false, false, None) }.unwrap_or_default();
        {
            let mut h = self.inner.handles.lock().unwrap();
            h.hwnd = notify_hwnd.0 as isize;
            h.wake_ev = wake_ev.0 as isize;
        }
        {
            let mut g = self.inner.state.lock().unwrap();
            g.cfg = initial_cfg.clone();
            g.snap.anc_mode = initial_cfg.anc_mode;
            g.snap.anc_level = initial_cfg.anc_level;
            g.snap.trans_level = initial_cfg.trans_level;
            g.snap.eq_mode = initial_cfg.eq_mode;
        }
        self.inner.stop_flag.store(false, Ordering::SeqCst);

        let inner = Arc::clone(&self.inner);
        self.thread = Some(thread::spawn(move || run_engine(inner)));
    }

    pub fn stop(&mut self) {
        self.inner.stop_flag.store(true, Ordering::SeqCst);
        let h = *self.inner.handles.lock().unwrap();
        h.wake();
        if let Some(th) = self.thread.take() {
            let _ = th.join();
        }
        if h.wake_ev != 0 {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(h.wake_handle());
            }
            self.inner.handles.lock().unwrap().wake_ev = 0;
        }
    }

    pub fn set_panel_visible(&self, vis: bool) {
        let prev = self.inner.visible.swap(vis, Ordering::SeqCst);
        if vis && !prev {
            self.inner.refresh_req.store(true, Ordering::SeqCst);
            self.inner.kick_req.store(true, Ordering::SeqCst);
            self.inner.handles.lock().unwrap().wake();
        }
    }

    pub fn select_device(&self, mac: u64) {
        self.inner.switch_mac.store(mac, Ordering::SeqCst);
        self.inner.handles.lock().unwrap().wake();
    }

    pub fn rediscover(&self) {
        invalidate_device_cache();
        self.inner.rediscover_req.store(true, Ordering::SeqCst);
        self.inner.handles.lock().unwrap().wake();
    }

    pub fn set_anc_mode(&self, mode: i32, level: i32, use_cfg: bool) {
        let m = mode.clamp(0, 2);
        {
            let mut g = self.inner.state.lock().unwrap();
            g.tx_queue
                .retain(|c| !matches!(c, OutgoingCmd::SetAnc { .. }));
            if g.snap.state == LinkState::Live {
                g.snap.anc_mode = m;
                if use_cfg {
                    if m == 1 {
                        g.snap.anc_level = level;
                    } else if m == 2 {
                        g.snap.trans_level = level;
                    }
                }
            }
            g.tx_queue.push_back(OutgoingCmd::SetAnc {
                mode: m,
                level,
                use_cfg,
            });
        }
        self.inner.handles.lock().unwrap().wake();
    }

    pub fn set_eq_mode(&self, eq: i32) {
        {
            let mut g = self.inner.state.lock().unwrap();
            if g.snap.state == LinkState::Live {
                g.snap.eq_mode = eq;
            }
            g.tx_queue.push_back(OutgoingCmd::SetEq { eq });
        }
        self.inner.handles.lock().unwrap().wake();
    }

    pub fn set_game_mode(&self, on: bool) {
        {
            let mut g = self.inner.state.lock().unwrap();
            if g.snap.state == LinkState::Live {
                g.snap.game_mode = on;
            }
            g.tx_queue.push_back(OutgoingCmd::SetGame { on });
        }
        self.inner.handles.lock().unwrap().wake();
    }

    pub fn set_multipoint(&self, on: bool) {
        {
            let mut g = self.inner.state.lock().unwrap();
            if g.snap.state == LinkState::Live {
                g.snap.multipoint = on;
            }
            g.tx_queue.push_back(OutgoingCmd::SetMultipoint { on });
        }
        self.inner.handles.lock().unwrap().wake();
    }

    pub fn get_snapshot(&self) -> HeadsetSnapshot {
        self.inner.state.lock().unwrap().snap.clone()
    }

    pub fn get_paired_devices(&self) -> Vec<PairedDevice> {
        let (paired, pref) = {
            let g = self.inner.state.lock().unwrap();
            (g.paired.clone(), g.cfg.preferred_mac.clone())
        };
        if !paired.is_empty() {
            paired
        } else {
            enum_paired_audio_devices(&pref)
        }
    }

    pub fn format_diagnostics(&self) -> String {
        let (s, mut devs) = {
            let g = self.inner.state.lock().unwrap();
            (g.snap.clone(), g.paired.clone())
        };
        if devs.is_empty() {
            devs = enum_paired_audio_devices("");
        }
        let tr = transport_label(s.transport);
        let tr_disp = if tr.is_empty() { "未连接" } else { tr };
        let ch_disp = if s.rfcomm_channel > 0 {
            format!(" · 通道 {}", s.rfcomm_channel)
        } else {
            String::new()
        };
        let state_disp = match s.state {
            LinkState::Live => "在线",
            LinkState::Connecting => "连接中",
            LinkState::Offline => "离线",
        };
        let yn = |b: bool| if b { "是" } else { "否" };
        let header = format!(
            "当前设备：{} ({})\n传输协议：{}{}\n链路状态：{}\n支持能力：降噪={}  深度={}  EQ={}  低延迟={}  双设备={}\n\n",
            if s.name.is_empty() { "未识别" } else { &s.name },
            if s.mac_str.is_empty() { "-" } else { &s.mac_str },
            tr_disp,
            ch_disp,
            state_disp,
            yn(s.cap_anc),
            yn(s.cap_anc_level),
            yn(s.cap_eq),
            yn(s.cap_game),
            yn(s.cap_multipoint)
        );
        format!("{header}{}", format_discovery_report(&devs))
    }
}

impl Drop for BluetoothLink {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_engine(inner: Arc<EngineInner>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let handles = *inner.handles.lock().unwrap();
    let wake_ev = handles.wake_handle();
    let mut sock: SOCKET = INVALID_SOCKET;
    let sock_ev = unsafe { WSACreateEvent() }.unwrap_or(WSA_INVALID_EVENT);
    let mut conn = BtConnWatcher::new();
    let mut ble = BleGattSession::new();
    let mut aivs_parser = AivsStreamParser::new();
    let mut gfps_parser = GfpsStreamParser::new();
    let mut active_transport = TransportKind::None;

    let mut prev_acl = -1i32;
    let mut logged_idle = false;
    let mut should_auto_popup = true; // trigger once on first real connect or after disconnect

    let mut retry_ms = RETRY_MIN_MS;
    let mut cache_fails = 0i32;
    let (mut target_mac, mut use_cache) = {
        let g = inner.state.lock().unwrap();
        let mut tm = if !g.cfg.preferred_mac.is_empty() {
            hex_to_mac(&g.cfg.preferred_mac)
        } else {
            0
        };
        if tm == 0 && !g.cfg.mac.is_empty() {
            tm = hex_to_mac(&g.cfg.mac);
        }
        let uc = tm != 0 && !g.cfg.transport.is_empty();
        (tm, uc)
    };

    let mut seq = 0x38u8;
    let mut next_seq = || -> u8 {
        seq = seq.wrapping_add(1);
        seq
    };

    let mut next_poll_ms = 0i64;
    let mut poll_sent_ms = 0i64;
    let mut poll_pending = false;
    let mut missed_polls = 0i32;
    let mut confirmed_anc = {
        let g = inner.state.lock().unwrap();
        (g.snap.anc_mode, g.snap.anc_level, g.snap.trans_level)
    };
    let mut pending_anc: Option<PendingAnc> = None;

    macro_rules! close_active {
        () => {{
            if sock != INVALID_SOCKET {
                unsafe {
                    if sock_ev != WSA_INVALID_EVENT {
                        let _ = WSAEventSelect(sock, sock_ev, 0);
                    }
                    closesocket(sock);
                }
                sock = INVALID_SOCKET;
            }
            if ble.is_connected() {
                ble.close();
            }
            active_transport = TransportKind::None;
            pending_anc = None;
            aivs_parser.clear();
            gfps_parser.clear();
        }};
    }

    while !inner.stop_flag.load(Ordering::SeqCst) {
        let req_mac = inner.switch_mac.swap(0, Ordering::SeqCst);
        if req_mac != 0 {
            close_active!();
            target_mac = req_mac;
            use_cache = false;
            cache_fails = 0;
            retry_ms = RETRY_MIN_MS;
            should_auto_popup = false; // manual switch shouldn't trigger unexpected auto-popup
            let mut g = inner.state.lock().unwrap();
            g.cfg.preferred_mac = mac_to_hex(req_mac);
            g.cfg.mac = g.cfg.preferred_mac.clone();
            g.cfg.channel = 0;
            g.cfg.transport.clear();
            save_device_cache(&g.cfg);
        }
        if inner.rediscover_req.swap(false, Ordering::SeqCst) {
            close_active!();
            use_cache = false;
            cache_fails = 0;
            retry_ms = RETRY_MIN_MS;
        }
        if inner.kick_req.swap(false, Ordering::SeqCst) {
            retry_ms = RETRY_MIN_MS;
            cache_fails = 0;
            let g = inner.state.lock().unwrap();
            if !g.cfg.transport.is_empty() && target_mac != 0 {
                use_cache = true;
            }
        }

        if active_transport == TransportKind::None {
            let pref = inner.state.lock().unwrap().cfg.preferred_mac.clone();
            let devs = enum_paired_audio_devices(&pref);
            inner.state.lock().unwrap().paired = devs.clone();

            if devs.is_empty() {
                inner.set_state(LinkState::Offline);
                unsafe {
                    WaitForSingleObject(wake_ev, retry_ms);
                }
                retry_ms = (retry_ms * 2).min(RETRY_MAX_MS);
                continue;
            }

            let picked = devs
                .iter()
                .find(|d| target_mac != 0 && d.mac == target_mac)
                .unwrap_or(&devs[0]);

            if conn.bound_mac() != picked.mac {
                conn.bind(picked.mac, wake_ev);
            }
            let acl = conn.status();
            if acl == 0 {
                should_auto_popup = true;
            }
            if acl == 1 && prev_acl != 1 {
                retry_ms = RETRY_CONNECTED_MIN_MS;
                cache_fails = 0;
                {
                    let g = inner.state.lock().unwrap();
                    if !g.cfg.transport.is_empty() && target_mac != 0 {
                        use_cache = true;
                    }
                }
                log_line("系统已连接耳机，开始建立控制通道");
                if !inner.stop_flag.load(Ordering::SeqCst) {
                    unsafe {
                        WaitForSingleObject(wake_ev, ACL_SETTLE_MS);
                    }
                }
            }
            prev_acl = acl;
            if acl != 0 {
                logged_idle = false;
            }

            if acl == 0 {
                {
                    let mut g = inner.state.lock().unwrap();
                    g.snap.mac = picked.mac;
                    g.snap.mac_str = picked.mac_str.clone();
                    g.snap.name = picked.name.clone();
                    g.snap.transport = TransportKind::None;
                    g.snap.acl_connected = false;
                    g.snap.state = LinkState::Offline;
                }
                inner.post_snap_changed(None);
                if !logged_idle {
                    logged_idle = true;
                    log_line("耳机未连接到系统蓝牙，等待连接事件");
                }
                unsafe {
                    WaitForSingleObject(wake_ev, IDLE_DISCONNECTED_MS);
                }
                continue;
            }

            inner.set_state(LinkState::Connecting);

            let (mut cand, cached_tr, cached_ch) = {
                let g = inner.state.lock().unwrap();
                (g.snap.clone(), g.cfg.transport.clone(), g.cfg.channel)
            };
            cand.mac = picked.mac;
            cand.mac_str = picked.mac_str.clone();
            cand.name = picked.name.clone();
            cand.cap_anc = false;
            cand.cap_anc_level = false;
            cand.cap_eq = false;
            cand.cap_game = false;
            cand.cap_multipoint = false;
            cand.game_via_cfg = false;
            cand.game_via_target = false;
            cand.anc_via_cfg = false;
            cand.anc_via_target = false;
            cand.anc_cfg_len = 0;
            cand.codec_name.clear();
            cand.fw_ver.clear();

            let mut connected = false;

            // 1) Fast cache path
            if use_cache && cache_fails < 3 {
                if cached_tr == "aivs_rfcomm" && cached_ch > 0 {
                    match try_probe_aivs_rfcomm(picked.mac, cached_ch, next_seq(), &mut cand) {
                        Ok(s) => {
                            sock = s;
                            active_transport = TransportKind::AivsRfcomm;
                            cand.rfcomm_channel = cached_ch;
                            connected = true;
                        }
                        Err(err) => {
                            log_line(&format!("缓存通道 {cached_ch} 探测失败 err={err}"));
                        }
                    }
                } else if cached_tr == "aivs_ble" {
                    if ble.connect(picked.mac, &picked.name, wake_ev) {
                        let req = build_query_target_info(next_seq());
                        if ble.send_frame(&req) {
                            let dl = Instant::now() + std::time::Duration::from_millis(700);
                            while Instant::now() < dl && !inner.stop_flag.load(Ordering::SeqCst) {
                                unsafe {
                                    WaitForSingleObject(wake_ev, 100);
                                }
                                let rx = ble.pop_received();
                                if !rx.is_empty() {
                                    for f in aivs_parser.feed(&rx) {
                                        let _ = apply_aivs_frame(&mut cand, &f);
                                        connected = true;
                                    }
                                    if connected {
                                        break;
                                    }
                                }
                            }
                        }
                        if connected {
                            active_transport = TransportKind::AivsBle;
                        } else {
                            ble.close();
                        }
                    }
                } else if cached_tr == "gfps_rfcomm" {
                    if let Some(s) = try_probe_gfps_rfcomm(picked.mac, cached_ch, &mut cand) {
                        sock = s;
                        active_transport = TransportKind::GfpsRfcomm;
                        connected = true;
                    }
                }
                if !connected {
                    cache_fails += 1;
                    if cache_fails >= 3 {
                        use_cache = false;
                        log_line("缓存路径连续 3 次未连上，将在下次自动全路径发现");
                    }
                }
            }

            // 2) Full multi-tier discovery path
            if !connected && !use_cache {
                if picked.has_rcsp_uuid || picked.has_spp || picked.has_audio {
                    let chs = build_channel_candidates(picked, cached_ch);
                    let mut fails = Vec::new();
                    for ch in chs {
                        if inner.stop_flag.load(Ordering::SeqCst)
                            || inner.switch_mac.load(Ordering::SeqCst) != 0
                        {
                            break;
                        }
                        match try_probe_aivs_rfcomm(picked.mac, ch, next_seq(), &mut cand) {
                            Ok(s) => {
                                sock = s;
                                active_transport = TransportKind::AivsRfcomm;
                                cand.rfcomm_channel = ch;
                                connected = true;
                                log_line(&format!(
                                    "发现命中：{} ({}) RCSP 通道 {}",
                                    cand.name, cand.mac_str, ch
                                ));
                                break;
                            }
                            Err(err) => {
                                if fails.len() < 4 {
                                    fails.push(format!("ch{ch} err={err}"));
                                }
                                if acl != 1
                                    && (err == WSAETIMEDOUT.0
                                        || err == WSAENETUNREACH.0
                                        || err == WSAEHOSTUNREACH.0
                                        || err == WSAEHOSTDOWN.0)
                                {
                                    break;
                                }
                            }
                        }
                    }
                    if !connected && !fails.is_empty() {
                        log_line(&format!("RCSP 全通道探测失败：{}", fails.join(", ")));
                    }
                }

                // Tier B: BLE GATT (0xAF00)
                if !connected
                    && !inner.stop_flag.load(Ordering::SeqCst)
                    && inner.switch_mac.load(Ordering::SeqCst) == 0
                    && picked.has_ble
                    && ble.connect(picked.mac, &picked.name, wake_ev)
                {
                    let req = build_query_target_info(next_seq());
                    if ble.send_frame(&req) {
                        let dl = Instant::now() + std::time::Duration::from_millis(700);
                        while Instant::now() < dl && !inner.stop_flag.load(Ordering::SeqCst) {
                            unsafe {
                                WaitForSingleObject(wake_ev, 100);
                            }
                            let rx = ble.pop_received();
                            if !rx.is_empty() {
                                for f in aivs_parser.feed(&rx) {
                                    let _ = apply_aivs_frame(&mut cand, &f);
                                    connected = true;
                                }
                                if connected {
                                    break;
                                }
                            }
                        }
                    }
                    if connected {
                        active_transport = TransportKind::AivsBle;
                        log_line(&format!("发现命中：{} ({}) BLE 0xAF00", cand.name, cand.mac_str));
                    } else {
                        ble.close();
                    }
                }

                // Tier C: Google Fast Pair
                if !connected
                    && !inner.stop_flag.load(Ordering::SeqCst)
                    && inner.switch_mac.load(Ordering::SeqCst) == 0
                    && picked.has_gfps
                {
                    if let Some(s) = try_probe_gfps_rfcomm(picked.mac, cached_ch, &mut cand) {
                        sock = s;
                        active_transport = TransportKind::GfpsRfcomm;
                        connected = true;
                        log_line(&format!(
                            "发现命中：{} ({}) Fast Pair 通道 {}",
                            cand.name, cand.mac_str, cand.rfcomm_channel
                        ));
                    }
                }

                if connected {
                    let mut g = inner.state.lock().unwrap();
                    g.cfg.mac = cand.mac_str.clone();
                    g.cfg.name = cand.name.clone();
                    g.cfg.channel = cand.rfcomm_channel;
                    g.cfg.vid = cand.vid;
                    g.cfg.pid = cand.pid;
                    g.cfg.transport = match active_transport {
                        TransportKind::AivsRfcomm => "aivs_rfcomm",
                        TransportKind::AivsBle => "aivs_ble",
                        TransportKind::GfpsRfcomm => "gfps_rfcomm",
                        _ => "",
                    }
                    .to_string();
                    save_device_cache(&g.cfg);
                    use_cache = true;
                }
            }

            // Tier D: PnP fallback
            if !connected {
                cand.transport = if picked.pnp_battery >= 0 {
                    TransportKind::PnpOnly
                } else {
                    TransportKind::None
                };
                cand.acl_connected = acl == 1;
                if picked.pnp_battery >= 0 {
                    cand.batt_l = picked.pnp_battery;
                }
                {
                    let mut g = inner.state.lock().unwrap();
                    cand.state = LinkState::Offline;
                    g.snap = cand;
                }
                inner.post_snap_changed(None);
                unsafe {
                    WaitForSingleObject(wake_ev, retry_ms);
                }
                retry_ms = if acl == 1 {
                    (retry_ms * 2).clamp(RETRY_CONNECTED_MIN_MS, RETRY_CONNECTED_MAX_MS)
                } else {
                    (retry_ms * 2).min(RETRY_MAX_MS)
                };
                continue;
            }

            // Connected!
            cand.transport = active_transport;
            cand.acl_connected = true;
            cand.state = LinkState::Live;
            cand.updated_ms = now_ms();
            let snap_log = cand.clone();
            confirmed_anc = (cand.anc_mode, cand.anc_level, cand.trans_level);
            {
                let mut g = inner.state.lock().unwrap();
                g.snap = cand;
            }
            retry_ms = RETRY_MIN_MS;
            cache_fails = 0;
            missed_polls = 0;
            poll_pending = false;

            if sock != INVALID_SOCKET && sock_ev != WSA_INVALID_EVENT {
                unsafe {
                    let _ = WSAEventSelect(sock, sock_ev, (FD_READ | FD_CLOSE) as i32);
                }
            }

            log_line(&format!(
                "{} 已连接 ({})",
                snap_log.name,
                transport_label(active_transport)
            ));
            if snap_log.batt_l >= 0 || snap_log.batt_r >= 0 || snap_log.batt_c >= 0 {
                log_battery(&snap_log, "poll");
            }
            inner.post_snap_changed(None);

            if should_auto_popup {
                should_auto_popup = false;
                handles.post(WM_APP_AUTO_POPUP, 0, 0);
            }

            if matches!(
                active_transport,
                TransportKind::AivsRfcomm | TransportKind::AivsBle
            ) {
                inner
                    .state
                    .lock()
                    .unwrap()
                    .tx_queue
                    .push_back(OutgoingCmd::QueryConfigs);
            }
            let iv = if inner.visible.load(Ordering::SeqCst) {
                POLL_VISIBLE_MS
            } else {
                POLL_HIDDEN_MS
            };
            next_poll_ms = now_ms() + iv;
        }

        // Send helper
        let send_bytes = |tr: TransportKind, ble: &BleGattSession, sock: SOCKET, pkt: &[u8]| -> bool {
            if tr == TransportKind::AivsBle {
                ble.send_frame(pkt)
            } else if sock != INVALID_SOCKET {
                send_all_rfcomm(sock, pkt)
            } else {
                false
            }
        };

        // Drain outgoing commands
        while !inner.stop_flag.load(Ordering::SeqCst) {
            let (cmd, via_cfg, anc_via_target, anc_via_cfg, anc_cfg_len) = {
                let mut g = inner.state.lock().unwrap();
                let Some(cmd) = g.tx_queue.pop_front() else {
                    break;
                };
                (
                    cmd,
                    g.snap.game_via_cfg,
                    g.snap.anc_via_target,
                    g.snap.anc_via_cfg,
                    g.snap.anc_cfg_len,
                )
            };
            if !matches!(
                active_transport,
                TransportKind::AivsRfcomm | TransportKind::AivsBle
            ) {
                continue;
            }
            let frame = match cmd {
                OutgoingCmd::QueryConfigs => build_query_configs(next_seq()),
                OutgoingCmd::SetAnc {
                    mode,
                    level,
                    use_cfg,
                } => {
                    let sent_via_cfg = if use_cfg {
                        true
                    } else if anc_via_target || !anc_via_cfg {
                        false
                    } else {
                        true
                    };
                    let prev = pending_anc.map(|p| p.prev).unwrap_or(confirmed_anc);
                    let s = next_seq();
                    pending_anc = Some(PendingAnc {
                        seq: s,
                        mode,
                        level,
                        is_level_cmd: use_cfg,
                        sent_via_cfg,
                        tried_fallback: false,
                        prev,
                        deadline_ms: now_ms() + 1400,
                    });
                    log_line(&format!(
                        "切换降噪模式 -> mode={} lv={} (op=0x{:02X})",
                        mode,
                        level,
                        if sent_via_cfg { 0xF2 } else { 0x08 }
                    ));
                    build_set_anc_mode_ext(s, mode, level, sent_via_cfg, anc_cfg_len == 1)
                }
                OutgoingCmd::SetEq { eq } => build_set_eq_mode(next_seq(), eq),
                OutgoingCmd::SetGame { on } => build_set_game_mode(next_seq(), on, via_cfg),
                OutgoingCmd::SetMultipoint { on } => build_set_multipoint(next_seq(), on),
            };
            if !frame.is_empty() && !send_bytes(active_transport, &ble, sock, &frame) {
                if let Some(pa) = pending_anc.take() {
                    let mut g = inner.state.lock().unwrap();
                    g.snap.anc_mode = pa.prev.0;
                    g.snap.anc_level = pa.prev.1;
                    g.snap.trans_level = pa.prev.2;
                    drop(g);
                    inner.post_snap_changed(Some((false, pa.prev.0)));
                }
                close_active!();
                break;
            }
        }
        if active_transport == TransportKind::None {
            continue;
        }

        // Periodic poll
        let now = now_ms();
        if inner.refresh_req.swap(false, Ordering::SeqCst) {
            next_poll_ms = now;
        }
        if matches!(
            active_transport,
            TransportKind::AivsRfcomm | TransportKind::AivsBle
        ) && now >= next_poll_ms
        {
            if send_bytes(active_transport, &ble, sock, &build_query_target_info(next_seq())) {
                let iv = if inner.visible.load(Ordering::SeqCst) {
                    POLL_VISIBLE_MS
                } else {
                    POLL_HIDDEN_MS
                };
                next_poll_ms = now + iv;
                poll_sent_ms = now;
                poll_pending = true;
            } else {
                close_active!();
                continue;
            }
        }

        // Compute kernel wait timeout
        let now = now_ms();
        let wait_ms: u32 = if matches!(
            active_transport,
            TransportKind::AivsRfcomm | TransportKind::AivsBle
        ) {
            let mut rem = next_poll_ms - now;
            if poll_pending {
                rem = rem.min((poll_sent_ms + 6000) - now);
            }
            if let Some(pa) = pending_anc {
                rem = rem.min(pa.deadline_ms - now);
            }
            rem.max(50) as u32
        } else {
            20000
        };

        if sock != INVALID_SOCKET && sock_ev != WSA_INVALID_EVENT {
            let wait_handles = [HANDLE(sock_ev.0 as *mut std::ffi::c_void), wake_ev];
            let wr = unsafe { WSAWaitForMultipleEvents(&wait_handles, false, wait_ms, false) };
            if wr == WAIT_OBJECT_0 {
                let mut ne = WSANETWORKEVENTS::default();
                unsafe {
                    let _ = WSAEnumNetworkEvents(sock, sock_ev, &mut ne);
                }
                if (ne.lNetworkEvents & FD_READ as i32) != 0 {
                    let mut rbuf = [0u8; 4096];
                    let n = unsafe { recv(sock, &mut rbuf, SEND_RECV_FLAGS(0)) };
                    if n == 0 {
                        log_line("蓝牙连接已断开（对端关闭）");
                        close_active!();
                        continue;
                    }
                    if n < 0 {
                        let wsa_err = unsafe { WSAGetLastError() };
                        if wsa_err != WSAEWOULDBLOCK {
                            log_line(&format!("蓝牙接收错误 err={}", wsa_err.0));
                            close_active!();
                            continue;
                        }
                    } else if active_transport == TransportKind::AivsRfcomm {
                        let frames = aivs_parser.feed(&rbuf[..n as usize]);
                        process_aivs_frames(
                            &inner,
                            active_transport,
                            &ble,
                            sock,
                            &frames,
                            &mut next_seq,
                            &mut missed_polls,
                            &mut poll_pending,
                            &mut confirmed_anc,
                            &mut pending_anc,
                        );
                    } else if active_transport == TransportKind::GfpsRfcomm {
                        let pkts = gfps_parser.feed(&rbuf[..n as usize]);
                        let mut any_changed = false;
                        for p in pkts {
                            let mut g = inner.state.lock().unwrap();
                            let (matched, bc) = apply_gfps_packet(&mut g.snap, &p);
                            if matched && bc {
                                g.snap.updated_ms = now_ms();
                                any_changed = true;
                            }
                        }
                        if any_changed {
                            inner.post_snap_changed(None);
                        }
                    }
                }
                if (ne.lNetworkEvents & FD_CLOSE as i32) != 0 {
                    log_line("蓝牙连接已断开（FD_CLOSE）");
                    close_active!();
                    continue;
                }
            }
        } else if active_transport == TransportKind::AivsBle {
            unsafe {
                WaitForSingleObject(wake_ev, wait_ms);
            }
            if !ble.is_connected() {
                log_line("BLE GATT 连接已断开");
                close_active!();
                continue;
            }
            let rx = ble.pop_received();
            if !rx.is_empty() {
                let frames = aivs_parser.feed(&rx);
                process_aivs_frames(
                    &inner,
                    active_transport,
                    &ble,
                    sock,
                    &frames,
                    &mut next_seq,
                    &mut missed_polls,
                    &mut poll_pending,
                    &mut confirmed_anc,
                    &mut pending_anc,
                );
            }
        } else {
            unsafe {
                WaitForSingleObject(wake_ev, INFINITE.min(wait_ms));
            }
        }

        let now = now_ms();
        if let Some(mut pa) = pending_anc {
            if now >= pa.deadline_ms {
                let (anc_via_target, anc_via_cfg, anc_cfg_len) = {
                    let g = inner.state.lock().unwrap();
                    (g.snap.anc_via_target, g.snap.anc_via_cfg, g.snap.anc_cfg_len)
                };
                let can_fallback = !pa.is_level_cmd
                    && !pa.tried_fallback
                    && ((pa.sent_via_cfg && anc_via_target)
                        || (!pa.sent_via_cfg && anc_via_cfg));
                if can_fallback {
                    pa.sent_via_cfg = !pa.sent_via_cfg;
                    pa.tried_fallback = true;
                    pa.seq = next_seq();
                    pa.deadline_ms = now + 1400;
                    let fb = build_set_anc_mode_ext(
                        pa.seq,
                        pa.mode,
                        pa.level,
                        pa.sent_via_cfg,
                        anc_cfg_len == 1,
                    );
                    log_line(&format!(
                        "降噪指令超时，切换备用协议 op=0x{:02X} 重试",
                        if pa.sent_via_cfg { 0xF2 } else { 0x08 }
                    ));
                    if send_bytes(active_transport, &ble, sock, &fb) {
                        pending_anc = Some(pa);
                    } else {
                        pending_anc = None;
                        let mut g = inner.state.lock().unwrap();
                        g.snap.anc_mode = pa.prev.0;
                        g.snap.anc_level = pa.prev.1;
                        g.snap.trans_level = pa.prev.2;
                        drop(g);
                        inner.post_snap_changed(Some((false, pa.prev.0)));
                    }
                } else {
                    pending_anc = None;
                    let mut g = inner.state.lock().unwrap();
                    g.snap.anc_mode = pa.prev.0;
                    g.snap.anc_level = pa.prev.1;
                    g.snap.trans_level = pa.prev.2;
                    drop(g);
                    log_line("降噪模式切换超时无应答，已回滚");
                    inner.post_snap_changed(Some((false, pa.prev.0)));
                }
            }
        }
        if poll_pending && now - poll_sent_ms > 6000 {
            poll_pending = false;
            missed_polls += 1;
            if missed_polls >= 3 {
                log_line(&format!("连续 {missed_polls} 次查询无应答，重连"));
                close_active!();
            }
        }
    }

    conn.unbind();
    if sock != INVALID_SOCKET {
        unsafe {
            if sock_ev != WSA_INVALID_EVENT {
                let _ = WSAEventSelect(sock, sock_ev, 0);
            }
            closesocket(sock);
        }
    }
    if ble.is_connected() {
        ble.close();
    }
    if sock_ev != WSA_INVALID_EVENT {
        unsafe {
            let _ = WSACloseEvent(sock_ev);
        }
    }
    inner.set_state(LinkState::Offline);
    unsafe {
        CoUninitialize();
    }
}
