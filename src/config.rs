use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::common::{to_wide_null, wide_to_string, RUN_VALUE_NAME};

const LOG_MAX_BYTES: u64 = 512 * 1024;
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

static LOG_MTX: Mutex<()> = Mutex::new(());

fn default_version() -> u32 {
    2
}

fn default_anc_mode() -> i32 {
    1
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCacheFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub mac: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub channel: i32,
    #[serde(default)]
    pub transport: String,
    #[serde(default)]
    pub vid: u16,
    #[serde(default)]
    pub pid: u16,
    #[serde(default)]
    pub preferred_mac: String,
}

impl Default for DeviceCacheFile {
    fn default() -> Self {
        Self {
            version: 2,
            mac: String::new(),
            name: String::new(),
            channel: 0,
            transport: String::new(),
            vid: 0,
            pid: 0,
            preferred_mac: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AncStateFile {
    #[serde(rename = "mode", default = "default_anc_mode")]
    pub anc_mode: i32,
    #[serde(default)]
    pub anc_level: i32,
    #[serde(default)]
    pub trans_level: i32,
    #[serde(default)]
    pub eq_mode: i32,
    #[serde(default)]
    pub drawer_open: bool,
    #[serde(default)]
    pub theme_mode: i32,
    #[serde(default = "default_true")]
    pub auto_popup: bool,
}

impl Default for AncStateFile {
    fn default() -> Self {
        Self {
            anc_mode: 1,
            anc_level: 0,
            trans_level: 0,
            eq_mode: 0,
            drawer_open: false,
            theme_mode: 0,
            auto_popup: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PersistedConfig {
    // devices.json
    pub mac: String,
    pub name: String,
    pub channel: i32,
    pub transport: String,
    pub vid: u16,
    pub pid: u16,
    pub preferred_mac: String,

    // anc_state.json
    pub anc_mode: i32,    // 0=off, 1=anc, 2=transparent
    pub anc_level: i32,   // 0=balance, 1=light, 2=deep, 3=adaptive
    pub trans_level: i32, // 0=standard, 1=vocal
    pub eq_mode: i32,     // SoundEffectType
    pub drawer_open: bool,
    pub theme_mode: i32,  // 0=auto, 1=light, 2=dark
    pub auto_popup: bool, // auto open iOS proximity popup on connect
}

impl Default for PersistedConfig {
    fn default() -> Self {
        Self {
            mac: String::new(),
            name: String::new(),
            channel: 0,
            transport: String::new(),
            vid: 0,
            pid: 0,
            preferred_mac: String::new(),
            anc_mode: 1,
            anc_level: 0,
            trans_level: 0,
            eq_mode: 0,
            drawer_open: false,
            theme_mode: 0,
            auto_popup: true,
        }
    }
}

pub fn exe_path() -> PathBuf {
    let mut buf = vec![0u16; 520];
    let n = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    if n == 0 {
        return PathBuf::from(".");
    }
    PathBuf::from(wide_to_string(&buf[..n]))
}

pub fn exe_dir() -> PathBuf {
    let p = exe_path();
    p.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

pub fn log_line(msg: &str) {
    let Ok(_guard) = LOG_MTX.lock() else {
        return;
    };
    let dir = exe_dir();
    let log_path = dir.join("app.log");
    let old_path = dir.join("app.log.1");

    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() > LOG_MAX_BYTES {
            let _ = fs::remove_file(&old_path);
            let _ = fs::rename(&log_path, &old_path);
        }
    }

    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    let line = format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}\n",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, msg
    );

    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn load_config() -> PersistedConfig {
    let mut cfg = PersistedConfig::default();
    let dir = exe_dir();

    if let Ok(raw) = fs::read_to_string(dir.join("devices.json")) {
        if let Ok(dev) = serde_json::from_str::<DeviceCacheFile>(&raw) {
            cfg.mac = dev.mac;
            cfg.name = dev.name;
            cfg.channel = dev.channel;
            cfg.transport = dev.transport;
            cfg.vid = dev.vid;
            cfg.pid = dev.pid;
            cfg.preferred_mac = dev.preferred_mac;
        }
    }

    if let Ok(raw) = fs::read_to_string(dir.join("anc_state.json")) {
        if let Ok(anc) = serde_json::from_str::<AncStateFile>(&raw) {
            if (0..=2).contains(&anc.anc_mode) {
                cfg.anc_mode = anc.anc_mode;
            }
            if (0..=5).contains(&anc.anc_level) {
                cfg.anc_level = anc.anc_level;
            }
            if (0..=3).contains(&anc.trans_level) {
                cfg.trans_level = anc.trans_level;
            }
            if (0..=32).contains(&anc.eq_mode) {
                cfg.eq_mode = anc.eq_mode;
            }
            cfg.drawer_open = anc.drawer_open;
            if (0..=2).contains(&anc.theme_mode) {
                cfg.theme_mode = anc.theme_mode;
            }
            cfg.auto_popup = anc.auto_popup;
        }
    }

    cfg
}

pub fn save_device_cache(cfg: &PersistedConfig) {
    let file = DeviceCacheFile {
        version: 2,
        mac: cfg.mac.clone(),
        name: cfg.name.clone(),
        channel: cfg.channel,
        transport: cfg.transport.clone(),
        vid: cfg.vid,
        pid: cfg.pid,
        preferred_mac: cfg.preferred_mac.clone(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&file) {
        let _ = fs::write(exe_dir().join("devices.json"), format!("{json}\n"));
    }
}

pub fn invalidate_device_cache() {
    let mut cfg = load_config();
    if !cfg.preferred_mac.is_empty() {
        cfg.mac.clear();
        cfg.name.clear();
        cfg.channel = 0;
        cfg.transport.clear();
        save_device_cache(&cfg);
    } else {
        let _ = fs::remove_file(exe_dir().join("devices.json"));
    }
}

pub fn save_anc_state(cfg: &PersistedConfig) {
    let file = AncStateFile {
        anc_mode: cfg.anc_mode,
        anc_level: cfg.anc_level,
        trans_level: cfg.trans_level,
        eq_mode: cfg.eq_mode,
        drawer_open: cfg.drawer_open,
        theme_mode: cfg.theme_mode,
        auto_popup: cfg.auto_popup,
    };
    if let Ok(json) = serde_json::to_string(&file) {
        let _ = fs::write(exe_dir().join("anc_state.json"), format!("{json}\n"));
    }
}

fn autostart_command() -> String {
    format!("\"{}\"", exe_path().to_string_lossy())
}

pub fn is_autostart_enabled() -> bool {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let st = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if st != ERROR_SUCCESS {
        return false;
    }
    let mut ty = REG_VALUE_TYPE(0);
    let mut sz = 0u32;
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut ty),
            None,
            Some(&mut sz),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    q == ERROR_SUCCESS && sz > 2
}

pub fn set_autostart(enable: bool) -> bool {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let st = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if st != ERROR_SUCCESS {
        return false;
    }
    let res = if enable {
        let cmd_w = to_wide_null(&autostart_command());
        let bytes =
            unsafe { std::slice::from_raw_parts(cmd_w.as_ptr() as *const u8, cmd_w.len() * 2) };
        unsafe { RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes)) }
    } else {
        let r = unsafe { RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr())) };
        if r == ERROR_FILE_NOT_FOUND {
            ERROR_SUCCESS
        } else {
            r
        }
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res == ERROR_SUCCESS
}

pub fn heal_autostart() {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let st = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if st != ERROR_SUCCESS {
        return;
    }

    let mut buf = vec![0u16; 520];
    let mut ty = REG_VALUE_TYPE(0);
    let mut sz = (buf.len() * 2) as u32;
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
    };
    if q == ERROR_SUCCESS && ty == REG_SZ {
        let val = wide_to_string(&buf);
        let target = if let Some(rest) = val.strip_prefix('"') {
            rest.split('"').next().unwrap_or(rest).to_string()
        } else {
            val.split(' ').next().unwrap_or(&val).to_string()
        };
        let self_path = exe_path().to_string_lossy().into_owned();
        let target_w = to_wide_null(&target);
        let exists = unsafe { GetFileAttributesW(PCWSTR(target_w.as_ptr())) } != INVALID_FILE_ATTRIBUTES;
        if !target.eq_ignore_ascii_case(&self_path) && !exists {
            let cmd = autostart_command();
            let cmd_w = to_wide_null(&cmd);
            let bytes = unsafe {
                std::slice::from_raw_parts(cmd_w.as_ptr() as *const u8, cmd_w.len() * 2)
            };
            let wr = unsafe {
                RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes))
            };
            if wr == ERROR_SUCCESS {
                log_line(&format!("开机自启项已修复：{} -> {}", val, cmd));
            }
        }
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compat_existing_anc_state_json() {
        let raw = r#"{"mode": 1, "anc_level": 1, "trans_level": 0, "eq_mode": 0, "drawer_open": false, "theme_mode": 0}"#;
        let parsed: AncStateFile = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.anc_mode, 1);
        assert_eq!(parsed.anc_level, 1);
        assert_eq!(parsed.trans_level, 0);
        assert_eq!(parsed.eq_mode, 0);
        assert!(!parsed.drawer_open);
        assert_eq!(parsed.theme_mode, 0);
        assert!(parsed.auto_popup);
    }

    #[test]
    fn compat_existing_devices_json() {
        let raw = r#"{
  "version": 2,
  "mac": "0CEDC88C7DE6",
  "name": "缓释胶囊两粒",
  "channel": 29,
  "transport": "aivs_rfcomm",
  "vid": 10007,
  "pid": 20618,
  "preferred_mac": "0CEDC88C7DE6"
}"#;
        let parsed: DeviceCacheFile = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.mac, "0CEDC88C7DE6");
        assert_eq!(parsed.name, "缓释胶囊两粒");
        assert_eq!(parsed.channel, 29);
        assert_eq!(parsed.transport, "aivs_rfcomm");
    }
}
