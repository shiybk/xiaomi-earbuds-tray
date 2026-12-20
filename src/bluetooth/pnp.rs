use std::collections::BTreeMap;

use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_LOCATE_DEVNODE_NORMAL, CR_BUFFER_SMALL,
    CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_FriendlyName, DEVPKEY_NAME, DEVPROPKEY, DEVPROPTYPE, DEVPROP_TYPE_BYTE,
    DEVPROP_TYPE_STRING,
};

use crate::common::{hex_to_mac, to_wide_null, wide_to_string};
use crate::protocol::PairedDevice;

// {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid=2 -> DEVPKEY_Bluetooth_Battery
const DEVPKEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};

fn looks_xiaomi_name(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let low = name.to_lowercase();
    const TOKENS: &[&str] = &[
        "xiaomi", "redmi", "buds", "poco", "1more", "zmi", "小米", "红米", "胶囊", "airdots",
        "haylou",
    ];
    if TOKENS.iter().any(|t| low.contains(t)) {
        return true;
    }
    low.starts_with("mi ")
        || low.contains("mi buds")
        || low.contains("mi true")
        || low.contains("mi air")
}

fn extract_hex12_after_prefix(upper_id: &str, prefix: &str) -> Option<String> {
    let rest = upper_id.strip_prefix(prefix)?;
    if rest.len() < 12 {
        return None;
    }
    let mac = &rest[..12];
    if mac.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(mac.to_ascii_uppercase())
    } else {
        None
    }
}

fn extract_guid(upper_id: &str) -> Option<String> {
    let mut search = upper_id;
    while let Some(pos) = search.find('{') {
        let rest = &search[pos..];
        if rest.len() >= 38 && rest.as_bytes()[37] == b'}' {
            let g = &rest[1..37];
            let b = g.as_bytes();
            if b[8] == b'-' && b[13] == b'-' && b[18] == b'-' && b[23] == b'-' {
                let valid = b.iter().enumerate().all(|(i, &ch)| {
                    i == 8 || i == 13 || i == 18 || i == 23 || ch.is_ascii_hexdigit()
                });
                if valid {
                    return Some(g.to_ascii_uppercase());
                }
            }
        }
        search = &rest[1..];
    }
    None
}

fn enum_list_for(enumerator: &str) -> Vec<String> {
    let ew = to_wide_null(enumerator);
    let mut len = 0u32;
    let cr = unsafe {
        CM_Get_Device_ID_List_SizeW(&mut len, PCWSTR(ew.as_ptr()), CM_GETIDLIST_FILTER_ENUMERATOR)
    };
    if cr != CR_SUCCESS || len <= 1 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    let cr = unsafe {
        CM_Get_Device_ID_ListW(PCWSTR(ew.as_ptr()), &mut buf, CM_GETIDLIST_FILTER_ENUMERATOR)
    };
    if cr != CR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < buf.len() && buf[start] != 0 {
        let mut end = start;
        while end < buf.len() && buf[end] != 0 {
            end += 1;
        }
        out.push(String::from_utf16_lossy(&buf[start..end]));
        start = end + 1;
    }
    out
}

fn read_devnode_string_prop(dn: u32, key: &DEVPROPKEY) -> String {
    let mut ty = DEVPROPTYPE(0);
    let mut sz = 0u32;
    let cr = unsafe { CM_Get_DevNode_PropertyW(dn, key, &mut ty, None, &mut sz, 0) };
    if cr != CR_BUFFER_SMALL || sz == 0 || sz > 4096 {
        return String::new();
    }
    let mut buf = vec![0u8; sz as usize];
    let cr = unsafe {
        CM_Get_DevNode_PropertyW(dn, key, &mut ty, Some(buf.as_mut_ptr()), &mut sz, 0)
    };
    if cr != CR_SUCCESS || ty != DEVPROP_TYPE_STRING {
        return String::new();
    }
    let u16s: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    wide_to_string(&u16s)
}

fn read_devnode_battery(dn: u32) -> i32 {
    let mut ty = DEVPROPTYPE(0);
    let mut val = 0u8;
    let mut sz = 1u32;
    let cr = unsafe {
        CM_Get_DevNode_PropertyW(dn, &DEVPKEY_BT_BATTERY, &mut ty, Some(&mut val), &mut sz, 0)
    };
    if cr == CR_SUCCESS && ty == DEVPROP_TYPE_BYTE && val <= 100 {
        val as i32
    } else {
        -1
    }
}

pub fn enum_paired_audio_devices(preferred_mac: &str) -> Vec<PairedDevice> {
    let mut all_ids = Vec::new();
    for e in ["BTHENUM", "BTHLE", "BTHLEDEVICE"] {
        all_ids.extend(enum_list_for(e));
    }

    let mut by_mac: BTreeMap<String, PairedDevice> = BTreeMap::new();

    // Pass 1: Root device nodes
    for id in &all_ids {
        let up = id.to_ascii_uppercase();
        let (mac, is_ble) = if let Some(m) = extract_hex12_after_prefix(&up, "BTHENUM\\DEV_") {
            (m, false)
        } else if let Some(m) = extract_hex12_after_prefix(&up, "BTHLE\\DEV_") {
            (m, true)
        } else {
            continue;
        };

        let idw = to_wide_null(id);
        let mut dn = 0u32;
        if unsafe { CM_Locate_DevNodeW(&mut dn, PCWSTR(idw.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) }
            != CR_SUCCESS
        {
            continue;
        }

        let dev = by_mac.entry(mac.clone()).or_insert_with(|| PairedDevice {
            mac: hex_to_mac(&mac),
            mac_str: mac,
            pnp_battery: -1,
            ..Default::default()
        });
        if is_ble {
            dev.has_ble = true;
        }
        if dev.name.is_empty() {
            let mut nm = read_devnode_string_prop(dn, &DEVPKEY_NAME);
            if nm.is_empty() {
                nm = read_devnode_string_prop(dn, &DEVPKEY_Device_FriendlyName);
            }
            dev.name = nm;
        }
        let bat = read_devnode_battery(dn);
        if bat >= 0 && dev.pnp_battery < 0 {
            dev.pnp_battery = bat;
        }
    }

    // Pass 2: Service nodes & battery properties carrying the MAC in instance ID
    for id in &all_ids {
        let up = id.to_ascii_uppercase();
        let guid = extract_guid(&up);

        let idw = to_wide_null(id);
        let mut dn = 0u32;
        let bat = if unsafe {
            CM_Locate_DevNodeW(&mut dn, PCWSTR(idw.as_ptr()), CM_LOCATE_DEVNODE_NORMAL)
        } == CR_SUCCESS
        {
            read_devnode_battery(dn)
        } else {
            -1
        };

        for (mac, dev) in by_mac.iter_mut() {
            if !up.contains(mac) {
                continue;
            }
            if let Some(ref g) = guid {
                if !dev.services.contains(g) {
                    dev.services.push(g.clone());
                }
            }
            if bat >= 0 && dev.pnp_battery < 0 {
                dev.pnp_battery = bat;
            }
        }
    }

    const RCSP_UUIDS: &[&str] = &[
        "8A482A08-5507-42AC-B673-A88DF48B3FC7", // JieLi / Redmi RCSP
        "00001101-0000-1000-8000-008584D01810", // XiaoAi SPP
        "0000FD2D-0000-1000-8000-00805F9B34FB", // MIUI SPP
        "0000AF00-0000-1000-8000-00805F9B34FB", // AIVS BLE GATT
    ];
    const GFPS_UUIDS: &[&str] = &[
        "DF21FE2C-2515-4FDB-8886-F12C4D67927C",
        "0000FE2C-0000-1000-8000-00805F9B34FB",
    ];

    let mut out = Vec::new();
    for (_mac, mut dev) in by_mac {
        dev.services.sort();
        for s in &dev.services {
            if RCSP_UUIDS.contains(&s.as_str()) {
                dev.has_rcsp_uuid = true;
            }
            if GFPS_UUIDS.contains(&s.as_str()) {
                dev.has_gfps = true;
            }
            if s == "00001101-0000-1000-8000-00805F9B34FB" {
                dev.has_spp = true;
            }
            if s == "0000110B-0000-1000-8000-00805F9B34FB"
                || s == "0000111E-0000-1000-8000-00805F9B34FB"
            {
                dev.has_audio = true;
            }
        }
        dev.looks_xiaomi = looks_xiaomi_name(&dev.name);

        if dev.has_rcsp_uuid || dev.has_gfps || dev.has_audio || (dev.has_ble && dev.looks_xiaomi) {
            out.push(dev);
        }
    }

    let pref_up = preferred_mac.to_ascii_uppercase();
    let rank = |d: &PairedDevice| -> i32 {
        if !pref_up.is_empty() && d.mac_str == pref_up {
            0
        } else if d.has_rcsp_uuid {
            1
        } else if d.has_gfps && d.has_audio {
            2
        } else if d.has_audio && d.looks_xiaomi {
            3
        } else if d.has_audio {
            4
        } else {
            5
        }
    };
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name)));
    out
}

pub fn format_discovery_report(devs: &[PairedDevice]) -> String {
    let mut out = String::from("== 已配对蓝牙音频/耳机设备 ==\n");
    if devs.is_empty() {
        out.push_str("  (未发现已配对的蓝牙耳机设备)\n");
        return out;
    }
    for d in devs {
        let star = if d.has_rcsp_uuid {
            "★"
        } else if d.looks_xiaomi {
            "☆"
        } else {
            " "
        };
        let name = if d.name.is_empty() { "?" } else { &d.name };
        out.push_str(&format!(
            "  {}  {:<12}  {:<22}  [RCSP:{} BLE:{} GFPS:{} SPP:{} Audio:{} PnPBat:{}]\n",
            star,
            d.mac_str,
            name,
            u8::from(d.has_rcsp_uuid),
            u8::from(d.has_ble),
            u8::from(d.has_gfps),
            u8::from(d.has_spp),
            u8::from(d.has_audio),
            d.pnp_battery
        ));
        if !d.services.is_empty() {
            let short: Vec<&str> = d.services.iter().map(|s| &s[..s.len().min(8)]).collect();
            out.push_str(&format!("      UUIDs: {}\n", short.join(", ")));
        }
    }
    out
}
