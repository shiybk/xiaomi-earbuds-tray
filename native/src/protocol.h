#pragma once

#include "common.h"

#include <cstdint>
#include <string>
#include <vector>

namespace hs {

struct HeadsetSnapshot {
    LinkState state = LinkState::Offline;
    TransportKind transport = TransportKind::None;
    uint64_t mac = 0;
    std::string mac_str;
    std::string name;
    int rfcomm_channel = 0;
    uint16_t vid = 0;
    uint16_t pid = 0;
    std::string fw_ver;
    std::string codec_name;

    int batt_l = -1;
    int batt_r = -1;
    int batt_c = -1;
    bool chg_l = false;
    bool chg_r = false;
    bool chg_c = false;

    bool cap_anc = false;
    bool cap_anc_level = false;
    bool cap_eq = false;
    bool cap_game = false;
    bool cap_multipoint = false;
    bool game_via_cfg = false;
    bool game_via_target = false;

    int anc_mode = 1;       // 0=off, 1=anc, 2=transparent
    int anc_level = 0;      // 0=balance, 1=light/comfort, 2=deep, 3=adaptive
    int trans_level = 0;    // 0=standard, 1=vocal, 2=env
    int eq_mode = 0;
    bool game_mode = false;
    bool multipoint = false;

    int64_t updated_ms = 0;
};

struct AivsFrame {
    uint8_t type = 0;
    uint8_t opcode = 0;
    std::vector<uint8_t> payload;
};

struct AivsApplyResult {
    bool changed = false;
    bool got_battery = false;
    bool anc_updated = false;
    bool is_target_info = false;
    bool is_config_resp = false;
    bool write_ack_ok = false;
    uint8_t ack_seq = 0;
};

class AivsStreamParser {
public:
    void Clear();
    std::vector<AivsFrame> Feed(const uint8_t* data, size_t len);
    bool HasBytes() const { return !rx_buf_.empty(); }

private:
    std::vector<uint8_t> rx_buf_;
};

std::vector<uint8_t> BuildAivsFrame(uint8_t type, uint8_t opcode, uint8_t seq, const std::vector<uint8_t>& body);
std::vector<uint8_t> BuildQueryTargetInfo(uint8_t seq);
std::vector<uint8_t> BuildQueryConfigs(uint8_t seq);
std::vector<uint8_t> BuildSetAncMode(uint8_t seq, int mode, int level, bool use_cfg);
std::vector<uint8_t> BuildSetEqMode(uint8_t seq, int eq);
std::vector<uint8_t> BuildSetGameMode(uint8_t seq, bool on, bool via_cfg);
std::vector<uint8_t> BuildSetMultipoint(uint8_t seq, bool on);

AivsApplyResult ApplyAivsFrame(HeadsetSnapshot& snap, const AivsFrame& f, std::vector<uint8_t>* ack_out);

struct GfpsPacket {
    uint8_t group = 0;
    uint8_t code = 0;
    std::vector<uint8_t> data;
};

class GfpsStreamParser {
public:
    void Clear();
    std::vector<GfpsPacket> Feed(const uint8_t* data, size_t len);

private:
    std::vector<uint8_t> rx_buf_;
};

bool ApplyGfpsPacket(HeadsetSnapshot& snap, const GfpsPacket& pkt, bool& batt_changed);

const char* TransportLabel(TransportKind t);
const char* EqModeLabel(int eq);

}  // namespace hs
