#include <windows.h>
#include "common.h"

#include <cctype>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <mutex>

namespace hs {

namespace {
std::mutex g_log_mtx;
constexpr DWORD LOG_MAX_BYTES = 512 * 1024;
constexpr const wchar_t* RUN_SUBKEY = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";

std::wstring JoinPath(const std::wstring& dir, const wchar_t* file) {
    if (dir.empty()) return file;
    if (dir.back() == L'\\' || dir.back() == L'/') return dir + file;
    return dir + L"\\" + file;
}

std::string ReadWholeFile(const std::wstring& path) {
    HANDLE h = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
                           nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return {};
    LARGE_INTEGER sz{};
    if (!GetFileSizeEx(h, &sz) || sz.QuadPart <= 0 || sz.QuadPart > 1024 * 1024) {
        CloseHandle(h);
        return {};
    }
    std::string buf(static_cast<size_t>(sz.QuadPart), '\0');
    DWORD read = 0;
    BOOL ok = ReadFile(h, buf.data(), static_cast<DWORD>(buf.size()), &read, nullptr);
    CloseHandle(h);
    if (!ok) return {};
    buf.resize(read);
    return buf;
}

bool WriteWholeFile(const std::wstring& path, const std::string& data) {
    HANDLE h = CreateFileW(path.c_str(), GENERIC_WRITE, FILE_SHARE_READ,
                           nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    DWORD written = 0;
    BOOL ok = WriteFile(h, data.data(), static_cast<DWORD>(data.size()), &written, nullptr);
    CloseHandle(h);
    return ok && written == data.size();
}

std::string JsonEscape(const std::string& s) {
    std::string out;
    out.reserve(s.size() + 8);
    for (unsigned char c : s) {
        if (c == '"') out += "\\\"";
        else if (c == '\\') out += "\\\\";
        else if (c == '\n') out += "\\n";
        else if (c == '\r') out += "\\r";
        else if (c == '\t') out += "\\t";
        else if (c < 0x20) {
            char buf[8];
            std::snprintf(buf, sizeof(buf), "\\u%04x", c);
            out += buf;
        } else {
            out.push_back(static_cast<char>(c));
        }
    }
    return out;
}

// Lightweight flat-JSON field extractors (compatible with Python json.dump)
bool JsonFindKey(const std::string& json, const char* key, size_t& val_pos) {
    std::string pat = std::string("\"") + key + "\"";
    size_t pos = 0;
    while ((pos = json.find(pat, pos)) != std::string::npos) {
        size_t p = pos + pat.size();
        while (p < json.size() && (json[p] == ' ' || json[p] == '\t' || json[p] == '\r' || json[p] == '\n')) ++p;
        if (p < json.size() && json[p] == ':') {
            ++p;
            while (p < json.size() && (json[p] == ' ' || json[p] == '\t' || json[p] == '\r' || json[p] == '\n')) ++p;
            val_pos = p;
            return true;
        }
        pos += pat.size();
    }
    return false;
}

bool JsonGetString(const std::string& json, const char* key, std::string& out) {
    size_t p = 0;
    if (!JsonFindKey(json, key, p) || p >= json.size() || json[p] != '"') return false;
    ++p;
    std::string res;
    while (p < json.size()) {
        char c = json[p++];
        if (c == '"') {
            out = res;
            return true;
        }
        if (c == '\\' && p < json.size()) {
            char e = json[p++];
            if (e == '"' || e == '\\' || e == '/') res.push_back(e);
            else if (e == 'n') res.push_back('\n');
            else if (e == 'r') res.push_back('\r');
            else if (e == 't') res.push_back('\t');
            else if (e == 'u' && p + 4 <= json.size()) {
                unsigned int cp = std::strtoul(json.substr(p, 4).c_str(), nullptr, 16);
                p += 4;
                if (cp < 0x80) {
                    res.push_back(static_cast<char>(cp));
                } else if (cp < 0x800) {
                    res.push_back(static_cast<char>(0xC0 | (cp >> 6)));
                    res.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
                } else {
                    res.push_back(static_cast<char>(0xE0 | (cp >> 12)));
                    res.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
                    res.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
                }
            }
        } else {
            res.push_back(c);
        }
    }
    return false;
}

bool JsonGetInt(const std::string& json, const char* key, int& out) {
    size_t p = 0;
    if (!JsonFindKey(json, key, p) || p >= json.size()) return false;
    if (json[p] != '-' && !std::isdigit(static_cast<unsigned char>(json[p]))) return false;
    out = std::atoi(json.c_str() + p);
    return true;
}

bool JsonGetBool(const std::string& json, const char* key, bool& out) {
    size_t p = 0;
    if (!JsonFindKey(json, key, p) || p >= json.size()) return false;
    if (json.compare(p, 4, "true") == 0) { out = true; return true; }
    if (json.compare(p, 5, "false") == 0) { out = false; return true; }
    return false;
}
}  // namespace

std::wstring ExePath() {
    wchar_t buf[MAX_PATH * 2]{};
    DWORD n = GetModuleFileNameW(nullptr, buf, static_cast<DWORD>(std::size(buf)));
    return std::wstring(buf, n);
}

std::wstring ExeDir() {
    std::wstring p = ExePath();
    size_t pos = p.find_last_of(L"\\/");
    return (pos == std::wstring::npos) ? L"." : p.substr(0, pos);
}

std::string WideToUtf8(const std::wstring& w) {
    if (w.empty()) return {};
    int len = WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), nullptr, 0, nullptr, nullptr);
    if (len <= 0) return {};
    std::string out(len, '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), out.data(), len, nullptr, nullptr);
    return out;
}

std::wstring Utf8ToWide(const std::string& s) {
    if (s.empty()) return {};
    int len = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    if (len <= 0) return {};
    std::wstring out(len, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), out.data(), len);
    return out;
}

std::string MacToHex(uint64_t mac) {
    char buf[16];
    std::snprintf(buf, sizeof(buf), "%012llX", static_cast<unsigned long long>(mac & 0xFFFFFFFFFFFFULL));
    return std::string(buf);
}

uint64_t HexToMac(const std::string& s) {
    uint64_t val = 0;
    for (unsigned char c : s) {
        if (std::isxdigit(c)) {
            val <<= 4;
            if (c >= '0' && c <= '9') val |= (c - '0');
            else if (c >= 'a' && c <= 'f') val |= (c - 'a' + 10);
            else val |= (c - 'A' + 10);
        }
    }
    return val;
}

void LogLine(const std::string& msg) {
    std::lock_guard<std::mutex> lk(g_log_mtx);
    std::wstring dir = ExeDir();
    std::wstring log_path = JoinPath(dir, L"app.log");
    std::wstring old_path = JoinPath(dir, L"app.log.1");

    WIN32_FILE_ATTRIBUTE_DATA fad{};
    if (GetFileAttributesExW(log_path.c_str(), GetFileExInfoStandard, &fad)) {
        if (fad.nFileSizeHigh > 0 || fad.nFileSizeLow > LOG_MAX_BYTES) {
            MoveFileExW(log_path.c_str(), old_path.c_str(), MOVEFILE_REPLACE_EXISTING);
        }
    }

    SYSTEMTIME st{};
    GetLocalTime(&st);
    char hdr[48];
    std::snprintf(hdr, sizeof(hdr), "[%04d-%02d-%02d %02d:%02d:%02d] ",
                  st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
    std::string line = hdr + msg + "\n";

    HANDLE h = CreateFileW(log_path.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                           nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h != INVALID_HANDLE_VALUE) {
        DWORD written = 0;
        WriteFile(h, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
        CloseHandle(h);
    }
}

void LogFormat(const char* fmt, ...) {
    char buf[1024];
    va_list ap;
    va_start(ap, fmt);
    std::vsnprintf(buf, sizeof(buf), fmt, ap);
    va_end(ap);
    LogLine(buf);
}

PersistedConfig LoadConfig() {
    PersistedConfig cfg;
    std::wstring dir = ExeDir();

    std::string dev_json = ReadWholeFile(JoinPath(dir, L"devices.json"));
    if (!dev_json.empty()) {
        JsonGetString(dev_json, "mac", cfg.mac);
        JsonGetString(dev_json, "name", cfg.name);
        JsonGetInt(dev_json, "channel", cfg.channel);
        JsonGetString(dev_json, "transport", cfg.transport);
        int v = 0, p = 0;
        if (JsonGetInt(dev_json, "vid", v)) cfg.vid = static_cast<uint16_t>(v);
        if (JsonGetInt(dev_json, "pid", p)) cfg.pid = static_cast<uint16_t>(p);
        JsonGetString(dev_json, "preferred_mac", cfg.preferred_mac);
    }

    std::string anc_json = ReadWholeFile(JoinPath(dir, L"anc_state.json"));
    if (!anc_json.empty()) {
        int m = 1;
        if (JsonGetInt(anc_json, "mode", m) && m >= 0 && m <= 2) cfg.anc_mode = m;
        int al = 0;
        if (JsonGetInt(anc_json, "anc_level", al) && al >= 0 && al <= 5) cfg.anc_level = al;
        int tl = 0;
        if (JsonGetInt(anc_json, "trans_level", tl) && tl >= 0 && tl <= 3) cfg.trans_level = tl;
        int eq = 0;
        if (JsonGetInt(anc_json, "eq_mode", eq) && eq >= 0 && eq <= 32) cfg.eq_mode = eq;
        JsonGetBool(anc_json, "drawer_open", cfg.drawer_open);
        int tm = 0;
        if (JsonGetInt(anc_json, "theme_mode", tm) && tm >= 0 && tm <= 2) cfg.theme_mode = tm;
    }
    return cfg;
}

void SaveDeviceCache(const PersistedConfig& cfg) {
    char buf[1024];
    std::snprintf(buf, sizeof(buf),
                  "{\n"
                  "  \"version\": 2,\n"
                  "  \"mac\": \"%s\",\n"
                  "  \"name\": \"%s\",\n"
                  "  \"channel\": %d,\n"
                  "  \"transport\": \"%s\",\n"
                  "  \"vid\": %u,\n"
                  "  \"pid\": %u,\n"
                  "  \"preferred_mac\": \"%s\"\n"
                  "}\n",
                  JsonEscape(cfg.mac).c_str(),
                  JsonEscape(cfg.name).c_str(),
                  cfg.channel,
                  JsonEscape(cfg.transport).c_str(),
                  static_cast<unsigned>(cfg.vid),
                  static_cast<unsigned>(cfg.pid),
                  JsonEscape(cfg.preferred_mac).c_str());
    WriteWholeFile(JoinPath(ExeDir(), L"devices.json"), buf);
}

void InvalidateDeviceCache() {
    PersistedConfig cfg = LoadConfig();
    if (!cfg.preferred_mac.empty()) {
        cfg.mac.clear();
        cfg.name.clear();
        cfg.channel = 0;
        cfg.transport.clear();
        SaveDeviceCache(cfg);
    } else {
        DeleteFileW(JoinPath(ExeDir(), L"devices.json").c_str());
    }
}

void SaveAncState(const PersistedConfig& cfg) {
    char buf[320];
    std::snprintf(buf, sizeof(buf),
                  "{\"mode\": %d, \"anc_level\": %d, \"trans_level\": %d, \"eq_mode\": %d, \"drawer_open\": %s, \"theme_mode\": %d}\n",
                  cfg.anc_mode, cfg.anc_level, cfg.trans_level, cfg.eq_mode,
                  cfg.drawer_open ? "true" : "false", cfg.theme_mode);
    WriteWholeFile(JoinPath(ExeDir(), L"anc_state.json"), buf);
}

static std::wstring AutostartCommand() {
    return L"\"" + ExePath() + L"\"";
}

bool IsAutostartEnabled() {
    HKEY k = nullptr;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_QUERY_VALUE, &k) != ERROR_SUCCESS) {
        return false;
    }
    DWORD type = 0;
    DWORD sz = 0;
    LSTATUS st = RegQueryValueExW(k, RUN_VALUE_W, nullptr, &type, nullptr, &sz);
    RegCloseKey(k);
    return st == ERROR_SUCCESS && sz > sizeof(wchar_t);
}

bool SetAutostart(bool enable) {
    HKEY k = nullptr;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &k) != ERROR_SUCCESS) {
        return false;
    }
    LSTATUS st = ERROR_SUCCESS;
    if (enable) {
        std::wstring cmd = AutostartCommand();
        st = RegSetValueExW(k, RUN_VALUE_W, 0, REG_SZ,
                            reinterpret_cast<const BYTE*>(cmd.c_str()),
                            static_cast<DWORD>((cmd.size() + 1) * sizeof(wchar_t)));
    } else {
        st = RegDeleteValueW(k, RUN_VALUE_W);
        if (st == ERROR_FILE_NOT_FOUND) st = ERROR_SUCCESS;
    }
    RegCloseKey(k);
    return st == ERROR_SUCCESS;
}

void HealAutostart() {
    HKEY k = nullptr;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_QUERY_VALUE | KEY_SET_VALUE, &k) != ERROR_SUCCESS) {
        return;
    }
    wchar_t buf[MAX_PATH * 2]{};
    DWORD type = 0;
    DWORD sz = sizeof(buf);
    LSTATUS st = RegQueryValueExW(k, RUN_VALUE_W, nullptr, &type, reinterpret_cast<BYTE*>(buf), &sz);
    if (st == ERROR_SUCCESS && type == REG_SZ) {
        std::wstring val(buf);
        std::wstring target = val;
        if (!target.empty() && target.front() == L'"') {
            size_t q = target.find(L'"', 1);
            target = (q != std::wstring::npos) ? target.substr(1, q - 1) : target.substr(1);
        } else {
            size_t sp = target.find(L' ');
            if (sp != std::wstring::npos) target = target.substr(0, sp);
        }
        std::wstring self = ExePath();
        bool need_fix = (_wcsicmp(target.c_str(), self.c_str()) != 0) &&
                        (GetFileAttributesW(target.c_str()) == INVALID_FILE_ATTRIBUTES);
        if (need_fix) {
            std::wstring cmd = AutostartCommand();
            if (RegSetValueExW(k, RUN_VALUE_W, 0, REG_SZ,
                               reinterpret_cast<const BYTE*>(cmd.c_str()),
                               static_cast<DWORD>((cmd.size() + 1) * sizeof(wchar_t))) == ERROR_SUCCESS) {
                LogFormat("开机自启项已修复：%s -> %s", WideToUtf8(val).c_str(), WideToUtf8(cmd).c_str());
            }
        }
    }
    RegCloseKey(k);
}

}  // namespace hs
