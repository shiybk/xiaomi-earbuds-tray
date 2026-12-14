#include "protocol.h"

#include <algorithm>
#include <cctype>
#include <cstdio>

namespace hs {

namespace {

void DecodeBattByte(uint8_t b, int& level, bool& charging) {
    int lv = b & 0x7F;
    if (lv >= 0x7F || lv > 100) {
        level = -1;
        charging = false;
    } else {
        level = lv;
        charging = (b & 0x80) != 0;
    }
}

std::string CleanUtf8Name(const uint8_t* p, size_t n) {
    std::string s(reinterpret_cast<const char*>(p), n);
    while (!s.empty() && (s.back() == '\0' || s.back() == ' ' || s.back() == '\t')) {
        s.pop_back();
    }
    return s;
}

const char* CodecLabel(uint8_t c) {
    switch (c) {
        case 0: return "SBC";
        case 1: return "AAC";
        case 2: return "LHDC";
        case 3: return "LDAC";
        case 4: return "LC3";
        default: return "";
    }
}

bool ApplyBatteryTriplet(HeadsetSnapshot& snap, uint8_t bl, uint8_t br, uint8_t bc) {
    int l = -1, r = -1, c = -1;
    bool cl = false, cr = false, cc = false;
    DecodeBattByte(bl, l, cl);
    DecodeBattByte(br, r, cr);
    DecodeBattByte(bc, c, cc);
    bool changed = (l != snap.batt_l || r != snap.batt_r || c != snap.batt_c ||
                    cl != snap.chg_l || cr != snap.chg_r || cc != snap.chg_c);
    snap.batt_l = l;
    snap.batt_r = r;
    snap.batt_c = c;
    snap.chg_l = cl;
    snap.chg_r = cr;
    snap.chg_c = cc;
    return changed;
}

}  // namespace

void AivsStreamParser::Clear() {
    rx_buf_.clear();
}

std::vector<AivsFrame> AivsStreamParser::Feed(const uint8_t* data, size_t len) {
    std::vector<AivsFrame> frames;
    if (data && len > 0) {
        rx_buf_.insert(rx_buf_.end(), data, data + len);
    }

    size_t consumed = 0;
    while (consumed + 3 <= rx_buf_.size()) {
        size_t hdr = std::string::npos;
        for (size_t i = consumed; i + 2 < rx_buf_.size(); ++i) {
            if (rx_buf_[i] == 0xFE && rx_buf_[i + 1] == 0xDC && rx_buf_[i + 2] == 0xBA) {
                hdr = i;
                break;
            }
        }
        if (hdr == std::string::npos) {
            // Keep at most 2 trailing bytes in case FE DC is split across chunks
            consumed = rx_buf_.size() > 2 ? rx_buf_.size() - 2 : 0;
            break;
        }
        consumed = hdr;
        if (hdr + 7 > rx_buf_.size()) {
            break;
        }
        uint8_t typ = rx_buf_[hdr + 3];
        uint8_t op = rx_buf_[hdr + 4];
        size_t ln = (static_cast<size_t>(rx_buf_[hdr + 5]) << 8) | rx_buf_[hdr + 6];
        if (ln > 16384) {
            // Invalid length; advance past magic and resync
            consumed = hdr + 3;
            continue;
        }
        if (hdr + 7 + ln > rx_buf_.size()) {
            break;
        }
        AivsFrame f;
        f.type = typ;
        f.opcode = op;
        f.payload.assign(rx_buf_.begin() + hdr + 7, rx_buf_.begin() + hdr + 7 + ln);
        frames.push_back(std::move(f));

        size_t next = hdr + 7 + ln;
        if (next < rx_buf_.size() && rx_buf_[next] == 0xEF) {
            ++next;
        }
        consumed = next;
    }

    if (consumed > 0) {
        rx_buf_.erase(rx_buf_.begin(), rx_buf_.begin() + consumed);
    }
    if (rx_buf_.size() > 65536) {
        rx_buf_.clear();
    }
    return frames;
}

std::vector<uint8_t> BuildAivsFrame(uint8_t type, uint8_t opcode, uint8_t seq, const std::vector<uint8_t>& body) {
    uint16_t blen = static_cast<uint16_t>(1 + body.size());
    std::vector<uint8_t> out;
    out.reserve(8 + body.size());
    out.push_back(0xFE);
    out.push_back(0xDC);
    out.push_back(0xBA);
    out.push_back(type);
    out.push_back(opcode);
    out.push_back(static_cast<uint8_t>((blen >> 8) & 0xFF));
    out.push_back(static_cast<uint8_t>(blen & 0xFF));
    out.push_back(seq);
    out.insert(out.end(), body.begin(), body.end());
    out.push_back(0xEF);
    return out;
}

std::vector<uint8_t> BuildQueryTargetInfo(uint8_t seq) {
    return BuildAivsFrame(0xC4, 0x02, seq, {0xFF, 0xFF, 0xFF, 0xFF});
}

std::vector<uint8_t> BuildQueryConfigs(uint8_t seq) {
    // Query 0x000B (ANC), 0x0007 (EQ), 0x002F (Low Latency), 0x0004 (Multipoint)
    return BuildAivsFrame(0xC4, 0xF3, seq, {0x00, 0x0B, 0x00, 0x07, 0x00, 0x2F, 0x00, 0x04});
}

std::vector<uint8_t> BuildSetAncMode(uint8_t seq, int mode, int level, bool use_cfg) {
    uint8_t m = static_cast<uint8_t>(std::clamp(mode, 0, 2));
    if (use_cfg) {
        uint8_t lv = static_cast<uint8_t>(std::clamp(level, 0, 5));
        return BuildAivsFrame(0xC4, 0xF2, seq, {0x04, 0x00, 0x0B, m, lv});
    }
    return BuildAivsFrame(0xC4, 0x08, seq, {0x02, 0x04, m});
}

std::vector<uint8_t> BuildSetEqMode(uint8_t seq, int eq) {
    return BuildAivsFrame(0xC4, 0xF2, seq, {0x03, 0x00, 0x07, static_cast<uint8_t>(eq)});
}

std::vector<uint8_t> BuildSetGameMode(uint8_t seq, bool on, bool via_cfg) {
    uint8_t v = on ? 1 : 0;
    if (via_cfg) {
        return BuildAivsFrame(0xC4, 0xF2, seq, {0x03, 0x00, 0x2F, v});
    }
    return BuildAivsFrame(0xC4, 0x08, seq, {0x02, 0x05, v});
}

std::vector<uint8_t> BuildSetMultipoint(uint8_t seq, bool on) {
    return BuildAivsFrame(0xC4, 0xF2, seq, {0x03, 0x00, 0x04, static_cast<uint8_t>(on ? 1 : 0)});
}

AivsApplyResult ApplyAivsFrame(HeadsetSnapshot& snap, const AivsFrame& f, std::vector<uint8_t>* ack_out) {
    AivsApplyResult res;
    const auto& pl = f.payload;

    if (f.opcode == 0x02) {
        // Response: <status:1B> <seq:1B> <TLV...>
        if (pl.size() < 2 || pl[0] != 0x00) return res;
        res.is_target_info = true;
        size_t i = 2;
        while (i + 1 < pl.size()) {
            uint8_t ln = pl[i];
            if (ln < 2 || i + 1 + ln > pl.size()) break;
            uint8_t typ = pl[i + 1];
            const uint8_t* data = pl.data() + i + 2;
            size_t dlen = ln - 1;

            if (typ == 0x00 && dlen > 0) {
                std::string nm = CleanUtf8Name(data, dlen);
                if (!nm.empty() && nm != snap.name) {
                    snap.name = nm;
                    res.changed = true;
                }
            } else if (typ == 0x01 && dlen > 0) {
                bool ascii = true;
                for (size_t k = 0; k < dlen; ++k) {
                    if (data[k] < 0x20 || data[k] > 0x7E) { ascii = false; break; }
                }
                std::string fv;
                if (ascii) {
                    fv.assign(reinterpret_cast<const char*>(data), dlen);
                } else {
                    for (size_t k = 0; k < dlen; ++k) {
                        char h[4];
                        std::snprintf(h, sizeof(h), k ? ".%u" : "%u", data[k]);
                        fv += h;
                    }
                }
                if (fv != snap.fw_ver) {
                    snap.fw_ver = fv;
                    res.changed = true;
                }
            } else if (typ == 0x02 && dlen >= 1 && snap.batt_r < 0 && snap.batt_c < 0) {
                int lv = -1;
                bool ch = false;
                DecodeBattByte(data[0], lv, ch);
                if (lv != snap.batt_l || ch != snap.chg_l) {
                    snap.batt_l = lv;
                    snap.chg_l = ch;
                    res.changed = true;
                }
                res.got_battery = true;
            } else if (typ == 0x03 && dlen >= 4) {
                uint16_t vid = static_cast<uint16_t>((data[0] << 8) | data[1]);
                uint16_t pid = static_cast<uint16_t>((data[2] << 8) | data[3]);
                if (vid != snap.vid || pid != snap.pid) {
                    snap.vid = vid;
                    snap.pid = pid;
                    res.changed = true;
                }
            } else if (typ == 0x04) {
                if (!snap.cap_anc) {
                    snap.cap_anc = true;
                    res.changed = true;
                }
            } else if (typ == 0x05 && dlen >= 1) {
                bool gm = (data[0] != 0);
                if (!snap.cap_game || !snap.game_via_target || snap.game_mode != gm) {
                    snap.cap_game = true;
                    snap.game_via_target = true;
                    snap.game_mode = gm;
                    res.changed = true;
                }
            } else if (typ == 0x07 && dlen == 3) {
                if (ApplyBatteryTriplet(snap, data[0], data[1], data[2])) {
                    res.changed = true;
                }
                res.got_battery = true;
            } else if (typ == 0x08 && dlen >= 1) {
                std::string cd = CodecLabel(data[0]);
                if (!cd.empty() && cd != snap.codec_name) {
                    snap.codec_name = cd;
                    res.changed = true;
                }
            }
            i += 1 + ln;
        }
        return res;
    }

    if (f.opcode == 0x0E && pl.size() >= 6) {
        if (ApplyBatteryTriplet(snap, pl[3], pl[4], pl[5])) {
            res.changed = true;
        }
        res.got_battery = true;
        return res;
    }

    if ((f.opcode == 0x08 || f.opcode == 0xF2) && (f.type & 0x80) == 0 && pl.size() >= 2) {
        if (pl[0] == 0x00) {
            res.write_ack_ok = true;
            res.ack_seq = pl[1];
        }
        return res;
    }

    if (f.opcode == 0xF3 || f.opcode == 0xF4) {
        size_t i = 0;
        bool is_resp = (f.type & 0x80) == 0;
        if (is_resp) {
            if (pl.size() < 2 || pl[0] != 0x00) return res;
            res.is_config_resp = (f.opcode == 0xF3);
            i = 2;
        } else {
            if (pl.size() < 2) return res;
            uint8_t seq = pl[0];
            if (f.type == 0xC7 && f.opcode == 0xF4 && ack_out) {
                *ack_out = BuildAivsFrame(0x04, 0xF4, 0x00, {seq});
            }
            i = 1;
        }

        while (i + 2 < pl.size()) {
            uint8_t ln = pl[i];
            if (ln < 3 || i + 1 + ln > pl.size()) break;
            uint16_t id = static_cast<uint16_t>((pl[i + 1] << 8) | pl[i + 2]);
            const uint8_t* val = pl.data() + i + 3;
            size_t vlen = ln - 2;

            if (id == 0x000B && vlen >= 1) {
                int mode = val[0];
                if (!snap.cap_anc || snap.anc_mode != mode) {
                    snap.cap_anc = true;
                    snap.anc_mode = mode;
                    res.changed = true;
                }
                res.anc_updated = true;
                if (vlen >= 2 && (f.opcode == 0xF3 || val[1] > 0)) {
                    int lv = val[1];
                    if (!snap.cap_anc_level) {
                        snap.cap_anc_level = true;
                        res.changed = true;
                    }
                    if (mode == 1 && snap.anc_level != lv) {
                        snap.anc_level = lv;
                        res.changed = true;
                    } else if (mode == 2 && snap.trans_level != lv) {
                        snap.trans_level = lv;
                        res.changed = true;
                    }
                }
            } else if (id == 0x0007 && vlen >= 1) {
                int eq = val[0];
                if (!snap.cap_eq || snap.eq_mode != eq) {
                    snap.cap_eq = true;
                    snap.eq_mode = eq;
                    res.changed = true;
                }
            } else if (id == 0x002F && vlen >= 1) {
                bool gm = (val[0] != 0);
                if (!snap.cap_game || !snap.game_via_cfg || snap.game_mode != gm) {
                    snap.cap_game = true;
                    snap.game_via_cfg = true;
                    snap.game_mode = gm;
                    res.changed = true;
                }
            } else if (id == 0x0004 && vlen >= 1) {
                bool mp = (val[0] != 0);
                if (!snap.cap_multipoint || snap.multipoint != mp) {
                    snap.cap_multipoint = true;
                    snap.multipoint = mp;
                    res.changed = true;
                }
            }
            i += 1 + ln;
        }
    }

    return res;
}

void GfpsStreamParser::Clear() {
    rx_buf_.clear();
}

std::vector<GfpsPacket> GfpsStreamParser::Feed(const uint8_t* data, size_t len) {
    std::vector<GfpsPacket> out;
    if (data && len > 0) {
        rx_buf_.insert(rx_buf_.end(), data, data + len);
    }
    size_t pos = 0;
    while (pos + 4 <= rx_buf_.size()) {
        uint8_t grp = rx_buf_[pos];
        uint8_t code = rx_buf_[pos + 1];
        size_t ln = (static_cast<size_t>(rx_buf_[pos + 2]) << 8) | rx_buf_[pos + 3];
        if (ln > 4096) {
            rx_buf_.clear();
            return out;
        }
        if (pos + 4 + ln > rx_buf_.size()) break;
        GfpsPacket pkt;
        pkt.group = grp;
        pkt.code = code;
        pkt.data.assign(rx_buf_.begin() + pos + 4, rx_buf_.begin() + pos + 4 + ln);
        out.push_back(std::move(pkt));
        pos += 4 + ln;
    }
    if (pos > 0) {
        rx_buf_.erase(rx_buf_.begin(), rx_buf_.begin() + pos);
    }
    return out;
}

bool ApplyGfpsPacket(HeadsetSnapshot& snap, const GfpsPacket& pkt, bool& batt_changed) {
    batt_changed = false;
    if (pkt.group == 0x03 && pkt.code == 0x03 && pkt.data.size() >= 3) {
        batt_changed = ApplyBatteryTriplet(snap, pkt.data[0], pkt.data[1], pkt.data[2]);
        return true;
    }
    return false;
}

const char* TransportLabel(TransportKind t) {
    switch (t) {
        case TransportKind::AivsRfcomm: return "RCSP";
        case TransportKind::AivsBle:    return "BLE";
        case TransportKind::GfpsRfcomm: return "Fast Pair";
        case TransportKind::PnpOnly:    return "系统";
        default:                        return "";
    }
}

const char* EqModeLabel(int eq) {
    switch (eq) {
        case 0:  return "默认";
        case 1:  return "人声";
        case 2:  return "摇滚";
        case 3:  return "古典";
        case 4:  return "流行";
        case 5:  return "低音";
        case 6:  return "高音";
        case 7:  return "增强";
        case 14: return "Harman";
        default: return "预设";
    }
}

}  // namespace hs
