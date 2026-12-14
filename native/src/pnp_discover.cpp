#include <windows.h>
#include <initguid.h>
#include <cfgmgr32.h>
#include <devpkey.h>

#include "pnp_discover.h"

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <map>
#include <set>

// {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid=2 -> DEVPKEY_Bluetooth_Battery
DEFINE_DEVPROPKEY(HS_DEVPKEY_BT_BATTERY,
                  0x104EA319, 0x6EE2, 0x4701, 0xBD, 0x47, 0x8D, 0xDB, 0xF4, 0x25, 0xBB, 0xE5, 2);

namespace hs {

namespace {

std::string ToUpperAscii(std::string s) {
    for (char& c : s) {
        c = static_cast<char>(std::toupper(static_cast<unsigned char>(c)));
    }
    return s;
}

std::string ToLowerAscii(std::string s) {
    for (char& c : s) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return s;
}

bool ContainsAsciiIC(const std::string& hay_utf8, const char* needle_lower) {
    std::string low = ToLowerAscii(hay_utf8);
    return low.find(needle_lower) != std::string::npos;
}

bool LooksXiaomiName(const std::string& name) {
    if (name.empty()) return false;
    static const char* kTokens[] = {
        "xiaomi", "redmi", "buds", "poco", "1more", "zmi",
        "小米", "红米", "胶囊", "airdots", "haylou",
    };
    for (const char* t : kTokens) {
        if (ContainsAsciiIC(name, t)) return true;
    }
    std::string low = ToLowerAscii(name);
    if (low.find("mi ") == 0 || low.find("mi buds") != std::string::npos ||
        low.find("mi true") != std::string::npos || low.find("mi air") != std::string::npos) {
        return true;
    }
    return false;
}

bool ExtractHex12AfterDev(const std::wstring& upper_id, const wchar_t* prefix, std::string& mac_out) {
    size_t plen = wcslen(prefix);
    if (upper_id.compare(0, plen, prefix) != 0) return false;
    if (upper_id.size() < plen + 12) return false;
    std::string hex;
    hex.reserve(12);
    for (size_t i = 0; i < 12; ++i) {
        wchar_t ch = upper_id[plen + i];
        if (!iswxdigit(ch)) return false;
        hex.push_back(static_cast<char>(towupper(ch)));
    }
    mac_out = hex;
    return true;
}

bool ExtractGuid(const std::string& upper_id, std::string& guid_out) {
    size_t l = upper_id.find('{');
    while (l != std::string::npos) {
        if (l + 37 < upper_id.size() && upper_id[l + 37] == '}') {
            std::string g = upper_id.substr(l + 1, 36);
            if (g[8] == '-' && g[13] == '-' && g[18] == '-' && g[23] == '-') {
                bool ok = true;
                for (size_t i = 0; i < 36; ++i) {
                    if (i == 8 || i == 13 || i == 18 || i == 23) continue;
                    if (!std::isxdigit(static_cast<unsigned char>(g[i]))) { ok = false; break; }
                }
                if (ok) {
                    guid_out = g;
                    return true;
                }
            }
        }
        l = upper_id.find('{', l + 1);
    }
    return false;
}

std::vector<std::wstring> EnumListFor(const wchar_t* enumerator) {
    ULONG len = 0;
    CONFIGRET cr = CM_Get_Device_ID_List_SizeW(&len, enumerator, CM_GETIDLIST_FILTER_ENUMERATOR);
    if (cr != CR_SUCCESS || len <= 1) return {};
    std::wstring buf(len, L'\0');
    cr = CM_Get_Device_ID_ListW(enumerator, buf.data(), len, CM_GETIDLIST_FILTER_ENUMERATOR);
    if (cr != CR_SUCCESS) return {};
    std::vector<std::wstring> out;
    const wchar_t* p = buf.c_str();
    while (*p) {
        size_t slen = wcslen(p);
        out.emplace_back(p, slen);
        p += slen + 1;
    }
    return out;
}

std::string ReadDevNodeStringProp(DEVINST dn, const DEVPROPKEY& key) {
    DEVPROPTYPE type = 0;
    ULONG sz = 0;
    CONFIGRET cr = CM_Get_DevNode_PropertyW(dn, &key, &type, nullptr, &sz, 0);
    if (cr != CR_BUFFER_SMALL || sz == 0 || sz > 4096) return {};
    std::wstring w(sz / sizeof(wchar_t), L'\0');
    cr = CM_Get_DevNode_PropertyW(dn, &key, &type, reinterpret_cast<PBYTE>(w.data()), &sz, 0);
    if (cr != CR_SUCCESS || type != DEVPROP_TYPE_STRING) return {};
    while (!w.empty() && w.back() == L'\0') w.pop_back();
    return WideToUtf8(w);
}

int ReadDevNodeBattery(DEVINST dn) {
    DEVPROPTYPE type = 0;
    BYTE val = 0;
    ULONG sz = sizeof(val);
    CONFIGRET cr = CM_Get_DevNode_PropertyW(dn, &HS_DEVPKEY_BT_BATTERY, &type, &val, &sz, 0);
    if (cr == CR_SUCCESS && type == DEVPROP_TYPE_BYTE && val <= 100) {
        return static_cast<int>(val);
    }
    return -1;
}

}  // namespace

std::vector<PairedDevice> EnumPairedAudioDevices(const std::string& preferred_mac) {
    std::vector<std::wstring> all_ids;
    for (const wchar_t* e : {L"BTHENUM", L"BTHLE", L"BTHLEDEVICE"}) {
        auto v = EnumListFor(e);
        all_ids.insert(all_ids.end(), v.begin(), v.end());
    }

    std::map<std::string, PairedDevice> by_mac;

    // Pass 1: Device root nodes (BTHENUM\DEV_xxx and BTHLE\DEV_xxx)
    for (const auto& wid : all_ids) {
        std::wstring up = wid;
        for (wchar_t& ch : up) ch = towupper(ch);

        std::string mac;
        bool is_ble = false;
        if (ExtractHex12AfterDev(up, L"BTHENUM\\DEV_", mac)) {
            is_ble = false;
        } else if (ExtractHex12AfterDev(up, L"BTHLE\\DEV_", mac)) {
            is_ble = true;
        } else {
            continue;
        }

        DEVINST dn = 0;
        if (CM_Locate_DevNodeW(&dn, const_cast<LPWSTR>(wid.c_str()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS) {
            continue;
        }

        auto& dev = by_mac[mac];
        dev.mac_str = mac;
        dev.mac = HexToMac(mac);
        if (is_ble) dev.has_ble = true;

        if (dev.name.empty()) {
            std::string nm = ReadDevNodeStringProp(dn, DEVPKEY_NAME);
            if (nm.empty()) nm = ReadDevNodeStringProp(dn, DEVPKEY_Device_FriendlyName);
            dev.name = nm;
        }
        int bat = ReadDevNodeBattery(dn);
        if (bat >= 0 && dev.pnp_battery < 0) dev.pnp_battery = bat;
    }

    // Pass 2: Service nodes and battery attributes carrying MAC in instance ID
    for (const auto& wid : all_ids) {
        std::string up = ToUpperAscii(WideToUtf8(wid));
        std::string guid;
        bool has_guid = ExtractGuid(up, guid);

        DEVINST dn = 0;
        int bat = -1;
        if (CM_Locate_DevNodeW(&dn, const_cast<LPWSTR>(wid.c_str()), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS) {
            bat = ReadDevNodeBattery(dn);
        }

        for (auto& [mac, dev] : by_mac) {
            if (up.find(mac) == std::string::npos) continue;
            if (has_guid) {
                if (std::find(dev.services.begin(), dev.services.end(), guid) == dev.services.end()) {
                    dev.services.push_back(guid);
                }
            }
            if (bat >= 0 && dev.pnp_battery < 0) {
                dev.pnp_battery = bat;
            }
        }
    }

    static constexpr const char* kRcspUuids[] = {
        "8A482A08-5507-42AC-B673-A88DF48B3FC7",  // JieLi / Redmi RCSP
        "00001101-0000-1000-8000-008584D01810",  // XiaoAi SPP
        "0000FD2D-0000-1000-8000-00805F9B34FB",  // MIUI SPP
        "0000AF00-0000-1000-8000-00805F9B34FB",  // AIVS BLE GATT
    };
    static constexpr const char* kGfpsUuids[] = {
        "DF21FE2C-2515-4FDB-8886-F12C4D67927C",
        "0000FE2C-0000-1000-8000-00805F9B34FB",
    };

    std::vector<PairedDevice> out;
    for (auto& [mac, dev] : by_mac) {
        std::sort(dev.services.begin(), dev.services.end());
        for (const auto& s : dev.services) {
            for (const char* u : kRcspUuids) {
                if (s == u) dev.has_rcsp_uuid = true;
            }
            for (const char* u : kGfpsUuids) {
                if (s == u) dev.has_gfps = true;
            }
            if (s == "00001101-0000-1000-8000-00805F9B34FB") dev.has_spp = true;
            if (s == "0000110B-0000-1000-8000-00805F9B34FB" ||
                s == "0000111E-0000-1000-8000-00805F9B34FB") {
                dev.has_audio = true;
            }
        }
        dev.looks_xiaomi = LooksXiaomiName(dev.name);

        if (dev.has_rcsp_uuid || dev.has_gfps || dev.has_audio || (dev.has_ble && dev.looks_xiaomi)) {
            out.push_back(std::move(dev));
        }
    }

    std::string pref_up = ToUpperAscii(preferred_mac);
    auto rank = [&](const PairedDevice& d) -> int {
        if (!pref_up.empty() && d.mac_str == pref_up) return 0;
        if (d.has_rcsp_uuid) return 1;
        if (d.has_gfps && d.has_audio) return 2;
        if (d.has_audio && d.looks_xiaomi) return 3;
        if (d.has_audio) return 4;
        return 5;
    };

    std::sort(out.begin(), out.end(), [&](const PairedDevice& a, const PairedDevice& b) {
        int ra = rank(a), rb = rank(b);
        if (ra != rb) return ra < rb;
        return a.name < b.name;
    });
    return out;
}

std::string FormatDiscoveryReport(const std::vector<PairedDevice>& devs) {
    std::string out = "== 已配对蓝牙音频/耳机设备 ==\n";
    if (devs.empty()) {
        out += "  (未发现已配对的蓝牙耳机设备)\n";
        return out;
    }
    for (const auto& d : devs) {
        char line[512];
        std::snprintf(line, sizeof(line),
                      "  %s  %-12s  %-22s  [RCSP:%d BLE:%d GFPS:%d SPP:%d Audio:%d PnPBat:%d]\n",
                      d.has_rcsp_uuid ? "★" : (d.looks_xiaomi ? "☆" : " "),
                      d.mac_str.c_str(),
                      d.name.empty() ? "?" : d.name.c_str(),
                      d.has_rcsp_uuid ? 1 : 0,
                      d.has_ble ? 1 : 0,
                      d.has_gfps ? 1 : 0,
                      d.has_spp ? 1 : 0,
                      d.has_audio ? 1 : 0,
                      d.pnp_battery);
        out += line;
        if (!d.services.empty()) {
            out += "      UUIDs: ";
            for (size_t i = 0; i < d.services.size(); ++i) {
                if (i) out += ", ";
                out += d.services[i].substr(0, 8);
            }
            out += "\n";
        }
    }
    return out;
}

}  // namespace hs
