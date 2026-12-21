use super::HeadsetSnapshot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AivsFrame {
    pub typ: u8,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct AivsApplyResult {
    pub changed: bool,
    pub got_battery: bool,
    pub anc_updated: bool,
    pub is_target_info: bool,
    pub is_config_resp: bool,
    pub write_ack_ok: bool,
    pub write_ack_err: Option<u8>,
    pub ack_seq: u8,
    pub ack_opcode: u8,
}

pub fn decode_batt_byte(b: u8) -> (i32, bool) {
    let lv = (b & 0x7F) as i32;
    if lv >= 0x7F || lv > 100 {
        (-1, false)
    } else {
        (lv, (b & 0x80) != 0)
    }
}

pub fn apply_battery_triplet(snap: &mut HeadsetSnapshot, bl: u8, br: u8, bc: u8) -> bool {
    let (l, cl) = decode_batt_byte(bl);
    let (r, cr) = decode_batt_byte(br);
    let (c, cc) = decode_batt_byte(bc);
    let changed = l != snap.batt_l
        || r != snap.batt_r
        || c != snap.batt_c
        || cl != snap.chg_l
        || cr != snap.chg_r
        || cc != snap.chg_c;
    snap.batt_l = l;
    snap.batt_r = r;
    snap.batt_c = c;
    snap.chg_l = cl;
    snap.chg_r = cr;
    snap.chg_c = cc;
    changed
}

fn clean_utf8_name(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    s.trim_end_matches(|c| c == '\0' || c == ' ' || c == '\t')
        .to_string()
}

fn codec_label(c: u8) -> &'static str {
    match c {
        0 => "SBC",
        1 => "AAC",
        2 => "LHDC",
        3 => "LDAC",
        4 => "LC3",
        _ => "",
    }
}

#[derive(Debug, Default)]
pub struct AivsStreamParser {
    rx_buf: Vec<u8>,
}

impl AivsStreamParser {
    pub fn new() -> Self {
        Self { rx_buf: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.rx_buf.clear();
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<AivsFrame> {
        let mut frames = Vec::new();
        if !data.is_empty() {
            self.rx_buf.extend_from_slice(data);
        }

        let mut consumed = 0usize;
        while consumed + 3 <= self.rx_buf.len() {
            let mut hdr = None;
            for i in consumed..self.rx_buf.len().saturating_sub(2) {
                if self.rx_buf[i] == 0xFE && self.rx_buf[i + 1] == 0xDC && self.rx_buf[i + 2] == 0xBA
                {
                    hdr = Some(i);
                    break;
                }
            }
            let Some(h) = hdr else {
                // Keep at most 2 trailing bytes in case FE DC is split across chunks.
                consumed = self.rx_buf.len().saturating_sub(2);
                break;
            };
            consumed = h;
            if h + 7 > self.rx_buf.len() {
                break;
            }
            let typ = self.rx_buf[h + 3];
            let opcode = self.rx_buf[h + 4];
            let ln = ((self.rx_buf[h + 5] as usize) << 8) | (self.rx_buf[h + 6] as usize);
            if ln > 16384 {
                consumed = h + 3;
                continue;
            }
            if h + 7 + ln > self.rx_buf.len() {
                break;
            }
            let payload = self.rx_buf[h + 7..h + 7 + ln].to_vec();
            frames.push(AivsFrame {
                typ,
                opcode,
                payload,
            });
            let mut next = h + 7 + ln;
            if next < self.rx_buf.len() && self.rx_buf[next] == 0xEF {
                next += 1;
            }
            consumed = next;
        }

        if consumed > 0 {
            self.rx_buf.drain(0..consumed);
        }
        if self.rx_buf.len() > 65536 {
            self.rx_buf.clear();
        }
        frames
    }
}

pub fn build_aivs_frame(typ: u8, opcode: u8, seq: u8, body: &[u8]) -> Vec<u8> {
    let blen = (1 + body.len()) as u16;
    let mut out = Vec::with_capacity(9 + body.len());
    out.push(0xFE);
    out.push(0xDC);
    out.push(0xBA);
    out.push(typ);
    out.push(opcode);
    out.push((blen >> 8) as u8);
    out.push((blen & 0xFF) as u8);
    out.push(seq);
    out.extend_from_slice(body);
    out.push(0xEF);
    out
}

pub fn build_query_target_info(seq: u8) -> Vec<u8> {
    build_aivs_frame(0xC4, 0x02, seq, &[0xFF, 0xFF, 0xFF, 0xFF])
}

pub fn build_query_configs(seq: u8) -> Vec<u8> {
    // Query 0x000B (ANC), 0x0007 (EQ), 0x002F (Low Latency), 0x0004 (Multipoint)
    build_aivs_frame(0xC4, 0xF3, seq, &[0x00, 0x0B, 0x00, 0x07, 0x00, 0x2F, 0x00, 0x04])
}

pub fn build_set_anc_mode_ext(
    seq: u8,
    mode: i32,
    level: i32,
    use_cfg: bool,
    cfg_1byte: bool,
) -> Vec<u8> {
    let m = mode.clamp(0, 2) as u8;
    if use_cfg {
        if cfg_1byte {
            build_aivs_frame(0xC4, 0xF2, seq, &[0x03, 0x00, 0x0B, m])
        } else {
            let lv = if m == 0 { 0 } else { level.clamp(0, 5) as u8 };
            build_aivs_frame(0xC4, 0xF2, seq, &[0x04, 0x00, 0x0B, m, lv])
        }
    } else {
        build_aivs_frame(0xC4, 0x08, seq, &[0x02, 0x04, m])
    }
}

pub fn build_set_anc_mode(seq: u8, mode: i32, level: i32, use_cfg: bool) -> Vec<u8> {
    build_set_anc_mode_ext(seq, mode, level, use_cfg, false)
}

pub fn build_set_eq_mode(seq: u8, eq: i32) -> Vec<u8> {
    build_aivs_frame(0xC4, 0xF2, seq, &[0x03, 0x00, 0x07, eq as u8])
}

pub fn build_set_game_mode(seq: u8, on: bool, via_cfg: bool) -> Vec<u8> {
    let v = u8::from(on);
    if via_cfg {
        build_aivs_frame(0xC4, 0xF2, seq, &[0x03, 0x00, 0x2F, v])
    } else {
        build_aivs_frame(0xC4, 0x08, seq, &[0x02, 0x05, v])
    }
}

pub fn build_set_multipoint(seq: u8, on: bool) -> Vec<u8> {
    build_aivs_frame(0xC4, 0xF2, seq, &[0x03, 0x00, 0x04, u8::from(on)])
}

pub fn apply_aivs_frame(snap: &mut HeadsetSnapshot, f: &AivsFrame) -> (AivsApplyResult, Option<Vec<u8>>) {
    let mut res = AivsApplyResult::default();
    let mut ack_out = None;
    let pl = &f.payload;

    if f.opcode == 0x02 {
        if pl.len() < 2 || pl[0] != 0x00 {
            return (res, None);
        }
        res.is_target_info = true;
        let mut i = 2usize;
        while i + 1 < pl.len() {
            let ln = pl[i] as usize;
            if ln < 2 || i + 1 + ln > pl.len() {
                break;
            }
            let typ = pl[i + 1];
            let data = &pl[i + 2..i + 1 + ln];
            match typ {
                0x00 if !data.is_empty() => {
                    let nm = clean_utf8_name(data);
                    if !nm.is_empty() && nm != snap.name {
                        snap.name = nm;
                        res.changed = true;
                    }
                }
                0x01 if !data.is_empty() => {
                    let is_ascii = data.iter().all(|&b| (0x20..=0x7E).contains(&b));
                    let fv = if is_ascii {
                        String::from_utf8_lossy(data).into_owned()
                    } else {
                        data.iter()
                            .map(|b| b.to_string())
                            .collect::<Vec<_>>()
                            .join(".")
                    };
                    if fv != snap.fw_ver {
                        snap.fw_ver = fv;
                        res.changed = true;
                    }
                }
                0x02 if !data.is_empty() && snap.batt_r < 0 && snap.batt_c < 0 => {
                    let (lv, ch) = decode_batt_byte(data[0]);
                    if lv != snap.batt_l || ch != snap.chg_l {
                        snap.batt_l = lv;
                        snap.chg_l = ch;
                        res.changed = true;
                    }
                    res.got_battery = true;
                }
                0x03 if data.len() >= 4 => {
                    let vid = ((data[0] as u16) << 8) | (data[1] as u16);
                    let pid = ((data[2] as u16) << 8) | (data[3] as u16);
                    if vid != snap.vid || pid != snap.pid {
                        snap.vid = vid;
                        snap.pid = pid;
                        res.changed = true;
                    }
                }
                0x04 => {
                    if !snap.cap_anc || !snap.anc_via_target {
                        snap.cap_anc = true;
                        snap.anc_via_target = true;
                        res.changed = true;
                    }
                }
                0x05 if !data.is_empty() => {
                    let gm = data[0] != 0;
                    if !snap.cap_game || !snap.game_via_target || snap.game_mode != gm {
                        snap.cap_game = true;
                        snap.game_via_target = true;
                        snap.game_mode = gm;
                        res.changed = true;
                    }
                }
                0x07 if data.len() == 3 => {
                    if apply_battery_triplet(snap, data[0], data[1], data[2]) {
                        res.changed = true;
                    }
                    res.got_battery = true;
                }
                0x08 if !data.is_empty() => {
                    let cd = codec_label(data[0]);
                    if !cd.is_empty() && cd != snap.codec_name {
                        snap.codec_name = cd.to_string();
                        res.changed = true;
                    }
                }
                _ => {}
            }
            i += 1 + ln;
        }
        return (res, None);
    }

    if f.opcode == 0x0E && pl.len() >= 6 {
        if apply_battery_triplet(snap, pl[3], pl[4], pl[5]) {
            res.changed = true;
        }
        res.got_battery = true;
        return (res, None);
    }

    if (f.opcode == 0x08 || f.opcode == 0xF2) && (f.typ & 0x80) == 0 && !pl.is_empty() {
        res.ack_opcode = f.opcode;
        if pl.len() >= 2 {
            res.ack_seq = pl[1];
        }
        if pl[0] == 0x00 {
            res.write_ack_ok = true;
        } else {
            res.write_ack_err = Some(pl[0]);
        }
        return (res, None);
    }

    if f.opcode == 0xF3 || f.opcode == 0xF4 {
        let is_resp = (f.typ & 0x80) == 0;
        let mut i = if is_resp {
            if pl.len() < 2 || pl[0] != 0x00 {
                return (res, None);
            }
            res.is_config_resp = f.opcode == 0xF3;
            2usize
        } else {
            if pl.len() < 2 {
                return (res, None);
            }
            let seq = pl[0];
            if f.typ == 0xC7 && f.opcode == 0xF4 {
                ack_out = Some(build_aivs_frame(0x04, 0xF4, 0x00, &[seq]));
            }
            1usize
        };

        while i + 2 < pl.len() {
            let ln = pl[i] as usize;
            if ln < 3 || i + 1 + ln > pl.len() {
                break;
            }
            let id = ((pl[i + 1] as u16) << 8) | (pl[i + 2] as u16);
            let val = &pl[i + 3..i + 1 + ln];
            match id {
                0x000B if !val.is_empty() => {
                    let mode = val[0] as i32;
                    snap.anc_via_cfg = true;
                    snap.anc_cfg_len = val.len().min(2) as u8;
                    if !snap.cap_anc || snap.anc_mode != mode {
                        snap.cap_anc = true;
                        snap.anc_mode = mode;
                        res.changed = true;
                    }
                    res.anc_updated = true;
                    if val.len() >= 2 && (f.opcode == 0xF3 || val[1] > 0) {
                        let lv = val[1] as i32;
                        if !snap.cap_anc_level {
                            snap.cap_anc_level = true;
                            res.changed = true;
                        }
                        if mode == 1 && snap.anc_level != lv {
                            snap.anc_level = lv;
                            res.changed = true;
                        } else if mode == 2 && snap.trans_level != lv {
                            snap.trans_level = lv;
                            res.changed = true;
                        }
                    }
                }
                0x0007 if !val.is_empty() => {
                    let eq = val[0] as i32;
                    if !snap.cap_eq || snap.eq_mode != eq {
                        snap.cap_eq = true;
                        snap.eq_mode = eq;
                        res.changed = true;
                    }
                }
                0x002F if !val.is_empty() => {
                    let gm = val[0] != 0;
                    if !snap.cap_game || !snap.game_via_cfg || snap.game_mode != gm {
                        snap.cap_game = true;
                        snap.game_via_cfg = true;
                        snap.game_mode = gm;
                        res.changed = true;
                    }
                }
                0x0004 if !val.is_empty() => {
                    let mp = val[0] != 0;
                    if !snap.cap_multipoint || snap.multipoint != mp {
                        snap.cap_multipoint = true;
                        snap.multipoint = mp;
                        res.changed = true;
                    }
                }
                _ => {}
            }
            i += 1 + ln;
        }
    }

    (res, ack_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_battery_flags_and_unknown() {
        assert_eq!(decode_batt_byte(86), (86, false));
        assert_eq!(decode_batt_byte(0x80 | 91), (91, true));
        assert_eq!(decode_batt_byte(0x7F), (-1, false));
        assert_eq!(decode_batt_byte(0xFF), (-1, false));
        assert_eq!(decode_batt_byte(101), (-1, false));
    }

    #[test]
    fn stream_parser_handles_split_noise_and_coalesced_frames() {
        let mut p = AivsStreamParser::new();
        let f1 = build_aivs_frame(0x04, 0x02, 0x01, &[0x00, 0xAA]);
        let f2 = build_aivs_frame(0xC7, 0x0E, 0x02, &[0x00, 0x00, 0x50, 0xD0, 0x7F]);
        let mut stream = vec![0x01, 0x02, 0xFE, 0x00]; // garbage before header
        stream.extend_from_slice(&f1);
        stream.extend_from_slice(&f2);

        // Feed in 3-byte chunks to verify split magic/length handling
        let mut got = Vec::new();
        for chunk in stream.chunks(3) {
            got.extend(p.feed(chunk));
        }
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].opcode, 0x02);
        assert_eq!(got[1].opcode, 0x0E);
    }

    #[test]
    fn stream_parser_resyncs_on_invalid_length() {
        let mut p = AivsStreamParser::new();
        let mut buf = vec![0xFE, 0xDC, 0xBA, 0x04, 0x02, 0xFF, 0xFF]; // invalid len 65535
        buf.extend_from_slice(&build_aivs_frame(0x04, 0x0E, 0x00, &[0x00, 0x00, 60, 70, 80]));
        let got = p.feed(&buf);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].opcode, 0x0E);
    }

    #[test]
    fn apply_target_info_tlv() {
        let mut snap = HeadsetSnapshot::default();
        let mut payload = vec![0x00, 0x39];
        // TLV 0x00: name "Buds"
        payload.extend_from_slice(&[5, 0x00, b'B', b'u', b'd', b's']);
        // TLV 0x07: triplet L=80, R=90(chg), C=unknown
        payload.extend_from_slice(&[4, 0x07, 80, 0x80 | 90, 0x7F]);
        // TLV 0x08: codec AAC
        payload.extend_from_slice(&[2, 0x08, 1]);
        // TLV 0x04: cap_anc
        payload.extend_from_slice(&[2, 0x04, 1]);
        let frame = AivsFrame {
            typ: 0x04,
            opcode: 0x02,
            payload,
        };
        let (r, ack) = apply_aivs_frame(&mut snap, &frame);
        assert!(r.is_target_info && r.got_battery && r.changed);
        assert!(ack.is_none());
        assert_eq!(snap.name, "Buds");
        assert_eq!((snap.batt_l, snap.batt_r, snap.batt_c), (80, 90, -1));
        assert!(!snap.chg_l && snap.chg_r && !snap.chg_c);
        assert_eq!(snap.codec_name, "AAC");
        assert!(snap.cap_anc);
        assert!(snap.anc_via_target);
    }

    #[test]
    fn apply_config_notify_generates_ack() {
        let mut snap = HeadsetSnapshot::default();
        // Device notify 0xC7 / 0xF4, seq=0x12, config 0x000B mode=2 (trans), lv=1
        let frame = AivsFrame {
            typ: 0xC7,
            opcode: 0xF4,
            payload: vec![0x12, 0x04, 0x00, 0x0B, 0x02, 0x01],
        };
        let (r, ack) = apply_aivs_frame(&mut snap, &frame);
        assert!(r.anc_updated && r.changed);
        assert_eq!(snap.anc_mode, 2);
        assert_eq!(snap.trans_level, 1);
        assert!(snap.anc_via_cfg);
        assert_eq!(snap.anc_cfg_len, 2);
        assert_eq!(ack, Some(build_aivs_frame(0x04, 0xF4, 0x00, &[0x12])));
    }

    #[test]
    fn set_anc_mode_rcsp_and_cfg_variants() {
        assert_eq!(
            build_set_anc_mode(0x41, 1, 2, false),
            build_aivs_frame(0xC4, 0x08, 0x41, &[0x02, 0x04, 0x01])
        );
        assert_eq!(
            build_set_anc_mode(0x42, 0, 2, false),
            build_aivs_frame(0xC4, 0x08, 0x42, &[0x02, 0x04, 0x00])
        );
        assert_eq!(
            build_set_anc_mode_ext(0x43, 0, 2, true, false),
            build_aivs_frame(0xC4, 0xF2, 0x43, &[0x04, 0x00, 0x0B, 0x00, 0x00])
        );
        assert_eq!(
            build_set_anc_mode_ext(0x44, 2, 1, true, true),
            build_aivs_frame(0xC4, 0xF2, 0x44, &[0x03, 0x00, 0x0B, 0x02])
        );
    }

    #[test]
    fn write_ack_and_nack_parsed() {
        let mut snap = HeadsetSnapshot::default();
        let ok_frame = AivsFrame {
            typ: 0x04,
            opcode: 0x08,
            payload: vec![0x00, 0x41],
        };
        let (r_ok, _) = apply_aivs_frame(&mut snap, &ok_frame);
        assert!(r_ok.write_ack_ok);
        assert_eq!(r_ok.write_ack_err, None);
        assert_eq!(r_ok.ack_seq, 0x41);
        assert_eq!(r_ok.ack_opcode, 0x08);

        let err_frame = AivsFrame {
            typ: 0x04,
            opcode: 0xF2,
            payload: vec![0x02, 0x42],
        };
        let (r_err, _) = apply_aivs_frame(&mut snap, &err_frame);
        assert!(!r_err.write_ack_ok);
        assert_eq!(r_err.write_ack_err, Some(0x02));
        assert_eq!(r_err.ack_seq, 0x42);
        assert_eq!(r_err.ack_opcode, 0xF2);
    }
}
