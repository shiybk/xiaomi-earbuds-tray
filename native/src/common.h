#pragma once

#include <cstdint>
#include <string>
#include <vector>

namespace hs {

constexpr const wchar_t* APP_TITLE_W = L"耳机控件";
constexpr const wchar_t* PANEL_CLASS_W = L"XiaomiBudsGlassPanel";
constexpr const wchar_t* MUTEX_NAME_W = L"Local\\HeadsetTraySingleInstance";
constexpr const wchar_t* RUN_VALUE_W = L"HeadsetTray";

// Custom window messages (WM_APP = 0x8000)
constexpr uint32_t WM_APP_TRAY          = 0x8001;
constexpr uint32_t WM_APP_LINK_UPDATED  = 0x8002;
constexpr uint32_t WM_APP_AUDIO_CHANGED = 0x8003;
constexpr uint32_t WM_APP_MEDIA_CHANGED = 0x8004;
constexpr uint32_t WM_APP_TOGGLE_PANEL  = 0x8005;
constexpr uint32_t WM_APP_DISMISS_PANEL = 0x8006;
constexpr uint32_t WM_APP_CMD_RESULT    = 0x8007;

enum class LinkState : uint8_t {
    Offline = 0,
    Connecting = 1,
    Live = 2,
};

enum class TransportKind : uint8_t {
    None = 0,
    AivsRfcomm = 1,
    AivsBle = 2,
    GfpsRfcomm = 3,
    PnpOnly = 4,
};

struct PairedDevice {
    uint64_t mac = 0;
    std::string mac_str;      // 12 uppercase hex chars
    std::string name;         // UTF-8
    int pnp_battery = -1;     // -1 = unavailable, 0..100
    bool has_ble = false;
    bool has_rcsp_uuid = false;
    bool has_gfps = false;
    bool has_spp = false;
    bool has_audio = false;
    bool looks_xiaomi = false;
    std::vector<std::string> services;
};

struct PersistedConfig {
    // devices.json
    std::string mac;
    std::string name;
    int channel = 0;
    std::string transport;
    uint16_t vid = 0;
    uint16_t pid = 0;
    std::string preferred_mac;

    // anc_state.json
    int anc_mode = 1;         // 0=off, 1=anc, 2=transparent
    int anc_level = 0;        // 0=balance, 1=light, 2=deep, 3=adaptive
    int trans_level = 0;      // 0=standard, 1=vocal
    int eq_mode = 0;          // SoundEffectType
    bool drawer_open = true;
    int theme_mode = 0;       // 0=auto (system), 1=light, 2=dark
};

struct MediaSnapshot {
    std::string title;
    std::string artist;
    std::string album;
    std::string app;
    bool playing = false;
    bool has_session = false;
    uint64_t art_seq = 0;
    int art_w = 0;
    int art_h = 0;
    std::vector<uint8_t> art_bgra;  // 96x96 premultiplied BGRA
    uint32_t accent_rgb = 0x7EB0FF; // extracted accent (0xRRGGBB)
};

// Path, encoding, logging, JSON, autostart
std::wstring ExeDir();
std::wstring ExePath();
std::string WideToUtf8(const std::wstring& w);
std::wstring Utf8ToWide(const std::string& s);
std::string MacToHex(uint64_t mac);
uint64_t HexToMac(const std::string& s);

void LogLine(const std::string& msg);
void LogFormat(const char* fmt, ...);

PersistedConfig LoadConfig();
void SaveDeviceCache(const PersistedConfig& cfg);
void InvalidateDeviceCache();
void SaveAncState(const PersistedConfig& cfg);

bool IsAutostartEnabled();
bool SetAutostart(bool enable);
void HealAutostart();

}  // namespace hs
