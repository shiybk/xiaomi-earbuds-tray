pub mod aivs;
pub mod gfps;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkState {
    #[default]
    Offline = 0,
    Connecting = 1,
    Live = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransportKind {
    #[default]
    None = 0,
    AivsRfcomm = 1,
    AivsBle = 2,
    GfpsRfcomm = 3,
    PnpOnly = 4,
}

#[derive(Debug, Clone, Default)]
pub struct PairedDevice {
    pub mac: u64,
    pub mac_str: String,
    pub name: String,
    pub pnp_battery: i32,
    pub has_ble: bool,
    pub has_rcsp_uuid: bool,
    pub has_gfps: bool,
    pub has_spp: bool,
    pub has_audio: bool,
    pub looks_xiaomi: bool,
    pub services: Vec<String>,
}

impl PairedDevice {
    pub fn protocol_tag(&self) -> &'static str {
        if self.has_rcsp_uuid {
            "RCSP"
        } else if self.has_gfps {
            "Fast Pair"
        } else if self.has_ble {
            "BLE"
        } else {
            "系统"
        }
    }
}

#[derive(Debug, Clone)]
pub struct HeadsetSnapshot {
    pub state: LinkState,
    pub transport: TransportKind,
    pub mac: u64,
    pub mac_str: String,
    pub name: String,
    pub rfcomm_channel: i32,
    pub vid: u16,
    pub pid: u16,
    pub fw_ver: String,
    pub codec_name: String,

    pub batt_l: i32,
    pub batt_r: i32,
    pub batt_c: i32,
    pub chg_l: bool,
    pub chg_r: bool,
    pub chg_c: bool,

    pub cap_anc: bool,
    pub cap_anc_level: bool,
    pub cap_eq: bool,
    pub cap_game: bool,
    pub cap_multipoint: bool,
    pub game_via_cfg: bool,
    pub game_via_target: bool,
    pub anc_via_cfg: bool,
    pub anc_via_target: bool,
    pub anc_cfg_len: u8,

    pub anc_mode: i32,    // 0=off, 1=anc, 2=transparent
    pub anc_level: i32,   // 0=balance, 1=light/comfort, 2=deep, 3=adaptive
    pub trans_level: i32, // 0=standard, 1=vocal, 2=env
    pub eq_mode: i32,
    pub game_mode: bool,
    pub multipoint: bool,

    pub updated_ms: i64,
    pub acl_connected: bool,
}

impl Default for HeadsetSnapshot {
    fn default() -> Self {
        Self {
            state: LinkState::Offline,
            transport: TransportKind::None,
            mac: 0,
            mac_str: String::new(),
            name: String::new(),
            rfcomm_channel: 0,
            vid: 0,
            pid: 0,
            fw_ver: String::new(),
            codec_name: String::new(),
            batt_l: -1,
            batt_r: -1,
            batt_c: -1,
            chg_l: false,
            chg_r: false,
            chg_c: false,
            cap_anc: false,
            cap_anc_level: false,
            cap_eq: false,
            cap_game: false,
            cap_multipoint: false,
            game_via_cfg: false,
            game_via_target: false,
            anc_via_cfg: false,
            anc_via_target: false,
            anc_cfg_len: 0,
            anc_mode: 1,
            anc_level: 0,
            trans_level: 0,
            eq_mode: 0,
            game_mode: false,
            multipoint: false,
            updated_ms: 0,
            acl_connected: false,
        }
    }
}

pub fn transport_label(t: TransportKind) -> &'static str {
    match t {
        TransportKind::AivsRfcomm => "RCSP",
        TransportKind::AivsBle => "BLE",
        TransportKind::GfpsRfcomm => "Fast Pair",
        TransportKind::PnpOnly => "系统",
        TransportKind::None => "",
    }
}

pub fn eq_mode_label(eq: i32) -> &'static str {
    match eq {
        0 => "默认",
        1 => "人声",
        2 => "摇滚",
        3 => "古典",
        4 => "流行",
        5 => "低音",
        6 => "高音",
        7 => "增强",
        14 => "Harman",
        _ => "预设",
    }
}

pub fn anc_level_label(mode: i32, anc_level: i32, trans_level: i32) -> &'static str {
    if mode == 2 {
        match trans_level {
            1 => "人声增强",
            _ => "标准",
        }
    } else {
        match anc_level {
            1 => "轻度",
            2 => "深度",
            3 => "自适应",
            _ => "均衡",
        }
    }
}
