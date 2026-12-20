pub const APP_TITLE: &str = "耳机控件";
pub const PANEL_CLASS: &str = "XiaomiBudsGlassPanel";
pub const MUTEX_NAME: &str = "Local\\HeadsetTraySingleInstance";
pub const RUN_VALUE_NAME: &str = "HeadsetTray";

// Custom window messages (WM_APP = 0x8000)
pub const WM_APP_TRAY: u32 = 0x8001;
pub const WM_APP_LINK_UPDATED: u32 = 0x8002;
pub const WM_APP_AUDIO_CHANGED: u32 = 0x8003;
pub const WM_APP_TOGGLE_PANEL: u32 = 0x8005;
pub const WM_APP_DISMISS_PANEL: u32 = 0x8006;
pub const WM_APP_CMD_RESULT: u32 = 0x8007;
pub const WM_APP_AUTO_POPUP: u32 = 0x8008;

/// Convert a UTF-8 string into a null-terminated UTF-16 buffer for Win32 APIs.
pub fn to_wide_null(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// Convert a UTF-16 slice (stopping at the first null terminator) to a UTF-8 String.
pub fn wide_to_string(w: &[u16]) -> String {
    let len = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..len])
}

/// Format a 48-bit Bluetooth MAC address as 12 uppercase hexadecimal characters.
pub fn mac_to_hex(mac: u64) -> String {
    format!("{:012X}", mac & 0xFFFF_FFFF_FFFF)
}

/// Parse hexadecimal digits from a string into a 48-bit Bluetooth MAC address.
pub fn hex_to_mac(s: &str) -> u64 {
    let mut val = 0u64;
    for b in s.bytes() {
        let d = match b {
            b'0'..=b'9' => (b - b'0') as u64,
            b'a'..=b'f' => (b - b'a' + 10) as u64,
            b'A'..=b'F' => (b - b'A' + 10) as u64,
            _ => continue,
        };
        val = (val << 4) | d;
    }
    val & 0xFFFF_FFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_roundtrip() {
        assert_eq!(mac_to_hex(0x0CED_C88C_7DE6), "0CEDC88C7DE6");
        assert_eq!(hex_to_mac("0CEDC88C7DE6"), 0x0CED_C88C_7DE6);
        assert_eq!(hex_to_mac("0c:ed:c8:8c:7d:e6"), 0x0CED_C88C_7DE6);
    }
}
