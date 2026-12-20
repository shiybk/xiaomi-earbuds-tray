use super::aivs::apply_battery_triplet;
use super::HeadsetSnapshot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfpsPacket {
    pub group: u8,
    pub code: u8,
    pub data: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct GfpsStreamParser {
    rx_buf: Vec<u8>,
}

impl GfpsStreamParser {
    pub fn new() -> Self {
        Self { rx_buf: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.rx_buf.clear();
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<GfpsPacket> {
        let mut out = Vec::new();
        if !data.is_empty() {
            self.rx_buf.extend_from_slice(data);
        }
        let mut pos = 0usize;
        while pos + 4 <= self.rx_buf.len() {
            let group = self.rx_buf[pos];
            let code = self.rx_buf[pos + 1];
            let ln = ((self.rx_buf[pos + 2] as usize) << 8) | (self.rx_buf[pos + 3] as usize);
            if ln > 4096 {
                self.rx_buf.clear();
                return out;
            }
            if pos + 4 + ln > self.rx_buf.len() {
                break;
            }
            let data = self.rx_buf[pos + 4..pos + 4 + ln].to_vec();
            out.push(GfpsPacket { group, code, data });
            pos += 4 + ln;
        }
        if pos > 0 {
            self.rx_buf.drain(0..pos);
        }
        out
    }
}

pub fn apply_gfps_packet(snap: &mut HeadsetSnapshot, pkt: &GfpsPacket) -> (bool, bool) {
    if pkt.group == 0x03 && pkt.code == 0x03 && pkt.data.len() >= 3 {
        let changed = apply_battery_triplet(snap, pkt.data[0], pkt.data[1], pkt.data[2]);
        return (true, changed);
    }
    (false, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_apply_gfps_battery() {
        let mut p = GfpsStreamParser::new();
        let raw = [0x03, 0x03, 0x00, 0x03, 75, 0x80 | 88, 0x7F];
        let pkts = p.feed(&raw[..3]);
        assert!(pkts.is_empty());
        let pkts = p.feed(&raw[3..]);
        assert_eq!(pkts.len(), 1);

        let mut snap = HeadsetSnapshot::default();
        let (matched, changed) = apply_gfps_packet(&mut snap, &pkts[0]);
        assert!(matched && changed);
        assert_eq!((snap.batt_l, snap.batt_r, snap.batt_c), (75, 88, -1));
        assert!(!snap.chg_l && snap.chg_r && !snap.chg_c);
    }
}
