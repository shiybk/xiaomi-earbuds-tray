#include <winsock2.h>
#include <ws2bth.h>
#include <windows.h>
#include <objbase.h>

#include "bt_link.h"
#include "pnp_discover.h"
#include "smtc_ble.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <queue>
#include <thread>
#include <vector>

namespace hs {

#pragma pack(push, 1)
struct HsSockAddrBth {
    USHORT addressFamily;
    ULONGLONG btAddr;
    GUID serviceClassId;
    ULONG port;
};
#pragma pack(pop)
static_assert(sizeof(HsSockAddrBth) == 30, "SOCKADDR_BTH must be 30 bytes packed");

namespace {

constexpr GUID kGfpsServiceGuid = {
    0xDF21FE2C, 0x2515, 0x4FDB, {0x88, 0x86, 0xF1, 0x2C, 0x4D, 0x67, 0x92, 0x7C}
};

constexpr int POLL_VISIBLE_MS = 4000;
constexpr int POLL_HIDDEN_MS  = 20000;
constexpr int RETRY_MIN_MS    = 5000;
constexpr int RETRY_MAX_MS    = 60000;

int64_t NowMs() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
               std::chrono::steady_clock::now().time_since_epoch())
        .count();
}

void LogBattery(const HeadsetSnapshot& s, const char* src) {
    auto fmt = [](int v, char* out, size_t n) {
        if (v < 0) std::snprintf(out, n, "-");
        else std::snprintf(out, n, "%d%%", v);
    };
    char bl[16], br[16], bc[16];
    fmt(s.batt_l, bl, sizeof(bl));
    fmt(s.batt_r, br, sizeof(br));
    fmt(s.batt_c, bc, sizeof(bc));
    LogFormat("电量 L=%s R=%s C=%s (%s)", bl, br, bc, src);
}

SOCKET ConnectRfcommNonBlocking(uint64_t mac, int channel, const GUID* svc_guid, int timeout_ms, int& err_out) {
    err_out = 0;
    SOCKET s = socket(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM);
    if (s == INVALID_SOCKET) {
        err_out = WSAGetLastError();
        return INVALID_SOCKET;
    }

    u_long nb = 1;
    ioctlsocket(s, FIONBIO, &nb);

    HsSockAddrBth addr{};
    addr.addressFamily = AF_BTH;
    addr.btAddr = mac;
    if (svc_guid) {
        addr.serviceClassId = *svc_guid;
        addr.port = 0;
    } else {
        addr.port = static_cast<ULONG>(channel);
    }

    int rc = connect(s, reinterpret_cast<const sockaddr*>(&addr), sizeof(addr));
    if (rc == SOCKET_ERROR) {
        int err = WSAGetLastError();
        if (err != WSAEWOULDBLOCK) {
            err_out = err;
            closesocket(s);
            return INVALID_SOCKET;
        }
        fd_set wfds, efds;
        FD_ZERO(&wfds);
        FD_ZERO(&efds);
        FD_SET(s, &wfds);
        FD_SET(s, &efds);
        timeval tv{};
        tv.tv_sec = timeout_ms / 1000;
        tv.tv_usec = (timeout_ms % 1000) * 1000;
        int sel = select(0, nullptr, &wfds, &efds, &tv);
        if (sel <= 0) {
            err_out = (sel == 0) ? WSAETIMEDOUT : WSAGetLastError();
            closesocket(s);
            return INVALID_SOCKET;
        }
        int so_err = 0;
        int slen = sizeof(so_err);
        getsockopt(s, SOL_SOCKET, SO_ERROR, reinterpret_cast<char*>(&so_err), &slen);
        if (so_err != 0 || FD_ISSET(s, &efds)) {
            err_out = so_err ? so_err : WSAECONNREFUSED;
            closesocket(s);
            return INVALID_SOCKET;
        }
    }

    nb = 0;
    ioctlsocket(s, FIONBIO, &nb);
    return s;
}

std::vector<int> BuildChannelCandidates(const PairedDevice& dev, int cached_ch) {
    static const int kAll[] = {29, 1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 16, 17, 18, 20, 22, 25, 28, 30};
    static const int kFast[] = {29, 1, 2, 3, 4, 5, 15, 16};
    std::vector<int> out;
    auto push_unique = [&](int c) {
        if (c > 0 && c <= 30 && std::find(out.begin(), out.end(), c) == out.end()) {
            out.push_back(c);
        }
    };
    if (cached_ch > 0) push_unique(cached_ch);
    if (dev.has_rcsp_uuid || dev.has_spp || dev.looks_xiaomi) {
        for (int c : kAll) push_unique(c);
    } else {
        for (int c : kFast) push_unique(c);
    }
    return out;
}

bool TryProbeAivsRfcomm(uint64_t mac, int ch, uint8_t seq, HeadsetSnapshot& snap_out, SOCKET& sock_out, int& err_out) {
    SOCKET s = ConnectRfcommNonBlocking(mac, ch, nullptr, 1200, err_out);
    if (s == INVALID_SOCKET) return false;

    auto req = BuildQueryTargetInfo(seq);
    if (send(s, reinterpret_cast<const char*>(req.data()), static_cast<int>(req.size()), 0) < 0) {
        err_out = WSAGetLastError();
        closesocket(s);
        return false;
    }

    AivsStreamParser parser;
    int64_t deadline = NowMs() + 450;
    uint8_t buf[2048];
    bool hit = false;
    while (NowMs() < deadline) {
        int rem = static_cast<int>(deadline - NowMs());
        if (rem <= 0) break;
        fd_set rfds;
        FD_ZERO(&rfds);
        FD_SET(s, &rfds);
        timeval tv{rem / 1000, (rem % 1000) * 1000};
        if (select(0, &rfds, nullptr, nullptr, &tv) <= 0) break;
        int n = recv(s, reinterpret_cast<char*>(buf), sizeof(buf), 0);
        if (n <= 0) break;
        auto frames = parser.Feed(buf, static_cast<size_t>(n));
        for (const auto& f : frames) {
            ApplyAivsFrame(snap_out, f, nullptr);
            hit = true;
        }
        if (hit) break;
    }

    if (hit) {
        sock_out = s;
        return true;
    }
    closesocket(s);
    return false;
}

bool TryProbeGfpsRfcomm(uint64_t mac, int cached_ch, HeadsetSnapshot& snap_out, SOCKET& sock_out) {
    // Try service GUID first, then channels 1..5
    for (int attempt = 0; attempt <= 5; ++attempt) {
        int err = 0;
        SOCKET s = INVALID_SOCKET;
        int ch = 0;
        if (attempt == 0) {
            s = ConnectRfcommNonBlocking(mac, 0, &kGfpsServiceGuid, 1200, err);
        } else {
            ch = (attempt == 1 && cached_ch > 0 && cached_ch <= 5) ? cached_ch : attempt;
            s = ConnectRfcommNonBlocking(mac, ch, nullptr, 900, err);
        }
        if (s == INVALID_SOCKET) continue;

        GfpsStreamParser parser;
        int64_t deadline = NowMs() + 500;
        uint8_t buf[1024];
        bool hit = false;
        while (NowMs() < deadline) {
            int rem = static_cast<int>(deadline - NowMs());
            if (rem <= 0) break;
            fd_set rfds;
            FD_ZERO(&rfds);
            FD_SET(s, &rfds);
            timeval tv{rem / 1000, (rem % 1000) * 1000};
            if (select(0, &rfds, nullptr, nullptr, &tv) <= 0) break;
            int n = recv(s, reinterpret_cast<char*>(buf), sizeof(buf), 0);
            if (n <= 0) break;
            auto pkts = parser.Feed(buf, static_cast<size_t>(n));
            for (const auto& p : pkts) {
                bool bc = false;
                ApplyGfpsPacket(snap_out, p, bc);
                if (p.group >= 0x01 && p.group <= 0x08) hit = true;
            }
            if (hit) break;
        }
        if (hit) {
            snap_out.rfcomm_channel = ch;
            sock_out = s;
            return true;
        }
        closesocket(s);
    }
    return false;
}

}  // namespace

struct OutgoingCmd {
    enum class Kind { QueryInfo, QueryConfigs, SetAnc, SetEq, SetGame, SetMultipoint };
    Kind kind = Kind::QueryInfo;
    int a = 0;
    int b = 0;
    bool flag = false;
};

struct BluetoothLink::Impl {
    HWND notify_hwnd = nullptr;
    HANDLE wake_ev = nullptr;
    std::atomic<bool> stop_flag{false};
    std::atomic<bool> visible{false};
    std::atomic<bool> refresh_req{false};
    std::atomic<bool> rediscover_req{false};
    std::atomic<uint64_t> switch_mac{0};

    mutable std::mutex mtx;
    HeadsetSnapshot snap;
    std::vector<PairedDevice> paired;
    PersistedConfig cfg;
    std::queue<OutgoingCmd> tx_queue;

    std::thread th;
    uint8_t seq = 0x38;

    uint8_t NextSeq() {
        seq = static_cast<uint8_t>((seq + 1) & 0xFF);
        return seq;
    }

    void PostSnapChanged(bool cmd_ok = false, bool is_cmd_res = false, int cmd_val = 0) {
        if (!notify_hwnd) return;
        PostMessageW(notify_hwnd, WM_APP_LINK_UPDATED, 0, 0);
        if (is_cmd_res) {
            PostMessageW(notify_hwnd, WM_APP_CMD_RESULT, cmd_ok ? 1 : 0, cmd_val);
        }
    }

    void SetState(LinkState st) {
        bool changed = false;
        {
            std::lock_guard<std::mutex> lk(mtx);
            if (snap.state != st) {
                snap.state = st;
                changed = true;
            }
        }
        if (changed) {
            const char* s = (st == LinkState::Live) ? "live"
                            : (st == LinkState::Connecting ? "connecting" : "offline");
            LogFormat("链路状态：%s", s);
            PostSnapChanged();
        }
    }

    void Run() {
        CoInitializeEx(nullptr, COINIT_MULTITHREADED);

        SOCKET sock = INVALID_SOCKET;
        WSAEVENT sock_ev = WSACreateEvent();
        BleGattSession ble;
        AivsStreamParser aivs_parser;
        GfpsStreamParser gfps_parser;
        TransportKind active_transport = TransportKind::None;

        int retry_ms = RETRY_MIN_MS;
        int cache_fails = 0;
        bool use_cache = false;
        uint64_t target_mac = 0;
        {
            std::lock_guard<std::mutex> lk(mtx);
            if (!cfg.preferred_mac.empty()) target_mac = HexToMac(cfg.preferred_mac);
            if (target_mac == 0 && !cfg.mac.empty()) target_mac = HexToMac(cfg.mac);
            use_cache = (target_mac != 0 && !cfg.transport.empty());
        }

        auto close_active = [&]() {
            if (sock != INVALID_SOCKET) {
                WSAEventSelect(sock, sock_ev, 0);
                closesocket(sock);
                sock = INVALID_SOCKET;
            }
            if (ble.IsConnected()) {
                ble.Close();
            }
            active_transport = TransportKind::None;
            aivs_parser.Clear();
            gfps_parser.Clear();
        };

        int64_t next_poll_ms = 0;
        int64_t poll_sent_ms = 0;
        bool poll_pending = false;
        int missed_polls = 0;
        bool pending_anc = false;
        int pending_anc_mode = -1;
        int64_t pending_anc_deadline = 0;

        while (!stop_flag.load()) {
            // Check user switch/rediscover requests
            uint64_t req_mac = switch_mac.exchange(0);
            if (req_mac != 0) {
                close_active();
                target_mac = req_mac;
                use_cache = false;
                cache_fails = 0;
                retry_ms = RETRY_MIN_MS;
                std::lock_guard<std::mutex> lk(mtx);
                cfg.preferred_mac = MacToHex(req_mac);
                cfg.mac = cfg.preferred_mac;
                cfg.channel = 0;
                cfg.transport.clear();
                SaveDeviceCache(cfg);
            }
            if (rediscover_req.exchange(false)) {
                close_active();
                use_cache = false;
                cache_fails = 0;
                retry_ms = RETRY_MIN_MS;
            }

            if (active_transport == TransportKind::None) {
                SetState(LinkState::Connecting);

                std::string pref;
                {
                    std::lock_guard<std::mutex> lk(mtx);
                    pref = cfg.preferred_mac;
                }
                auto devs = EnumPairedAudioDevices(pref);
                {
                    std::lock_guard<std::mutex> lk(mtx);
                    paired = devs;
                }

                if (devs.empty()) {
                    SetState(LinkState::Offline);
                    WaitForSingleObject(wake_ev, static_cast<DWORD>(retry_ms));
                    retry_ms = std::min(RETRY_MAX_MS, retry_ms * 2);
                    continue;
                }

                // Choose target device
                const PairedDevice* picked = &devs[0];
                if (target_mac != 0) {
                    for (const auto& d : devs) {
                        if (d.mac == target_mac) { picked = &d; break; }
                    }
                }

                HeadsetSnapshot cand;
                {
                    std::lock_guard<std::mutex> lk(mtx);
                    cand = snap;
                }
                cand.mac = picked->mac;
                cand.mac_str = picked->mac_str;
                cand.name = picked->name;
                cand.cap_anc = false;
                cand.cap_anc_level = false;
                cand.cap_eq = false;
                cand.cap_game = false;
                cand.cap_multipoint = false;
                cand.game_via_cfg = false;
                cand.game_via_target = false;
                cand.codec_name.clear();
                cand.fw_ver.clear();

                bool connected = false;
                std::string cached_tr;
                int cached_ch = 0;
                {
                    std::lock_guard<std::mutex> lk(mtx);
                    cached_tr = cfg.transport;
                    cached_ch = cfg.channel;
                }

                // 1) Fast cache path
                if (use_cache && cache_fails < 3) {
                    if (cached_tr == "aivs_rfcomm" && cached_ch > 0) {
                        int err = 0;
                        if (TryProbeAivsRfcomm(picked->mac, cached_ch, NextSeq(), cand, sock, err)) {
                            active_transport = TransportKind::AivsRfcomm;
                            cand.rfcomm_channel = cached_ch;
                            connected = true;
                        }
                    } else if (cached_tr == "aivs_ble") {
                        if (ble.Connect(picked->mac, picked->name, wake_ev)) {
                            auto req = BuildQueryTargetInfo(NextSeq());
                            if (ble.SendFrame(req)) {
                                int64_t dl = NowMs() + 700;
                                while (NowMs() < dl && !stop_flag.load()) {
                                    WaitForSingleObject(wake_ev, 100);
                                    auto rx = ble.PopReceived();
                                    if (!rx.empty()) {
                                        for (const auto& f : aivs_parser.Feed(rx.data(), rx.size())) {
                                            ApplyAivsFrame(cand, f, nullptr);
                                            connected = true;
                                        }
                                        if (connected) break;
                                    }
                                }
                            }
                            if (connected) {
                                active_transport = TransportKind::AivsBle;
                            } else {
                                ble.Close();
                            }
                        }
                    } else if (cached_tr == "gfps_rfcomm") {
                        if (TryProbeGfpsRfcomm(picked->mac, cached_ch, cand, sock)) {
                            active_transport = TransportKind::GfpsRfcomm;
                            connected = true;
                        }
                    }
                    if (!connected) {
                        ++cache_fails;
                        if (cache_fails >= 3) {
                            use_cache = false;
                            LogLine("缓存路径连续 3 次未连上，将在下次自动全路径发现");
                        }
                    }
                }

                // 2) Full multi-tier discovery path
                if (!connected && !use_cache) {
                    // Tier A: AIVS/RCSP over RFCOMM
                    if (picked->has_rcsp_uuid || picked->has_spp || picked->has_audio) {
                        auto chs = BuildChannelCandidates(*picked, cached_ch);
                        for (int ch : chs) {
                            if (stop_flag.load() || switch_mac.load() != 0) break;
                            int err = 0;
                            if (TryProbeAivsRfcomm(picked->mac, ch, NextSeq(), cand, sock, err)) {
                                active_transport = TransportKind::AivsRfcomm;
                                cand.rfcomm_channel = ch;
                                connected = true;
                                LogFormat("发现命中：%s (%s) RCSP 通道 %d",
                                          cand.name.c_str(), cand.mac_str.c_str(), ch);
                                break;
                            }
                        }
                    }

                    // Tier B: AIVS over BLE GATT (0xAF00)
                    if (!connected && !stop_flag.load() && switch_mac.load() == 0 && picked->has_ble) {
                        if (ble.Connect(picked->mac, picked->name, wake_ev)) {
                            auto req = BuildQueryTargetInfo(NextSeq());
                            if (ble.SendFrame(req)) {
                                int64_t dl = NowMs() + 700;
                                while (NowMs() < dl && !stop_flag.load()) {
                                    WaitForSingleObject(wake_ev, 100);
                                    auto rx = ble.PopReceived();
                                    if (!rx.empty()) {
                                        for (const auto& f : aivs_parser.Feed(rx.data(), rx.size())) {
                                            ApplyAivsFrame(cand, f, nullptr);
                                            connected = true;
                                        }
                                        if (connected) break;
                                    }
                                }
                            }
                            if (connected) {
                                active_transport = TransportKind::AivsBle;
                                LogFormat("发现命中：%s (%s) BLE 0xAF00",
                                          cand.name.c_str(), cand.mac_str.c_str());
                            } else {
                                ble.Close();
                            }
                        }
                    }

                    // Tier C: Google Fast Pair RFCOMM
                    if (!connected && !stop_flag.load() && switch_mac.load() == 0 && picked->has_gfps) {
                        if (TryProbeGfpsRfcomm(picked->mac, cached_ch, cand, sock)) {
                            active_transport = TransportKind::GfpsRfcomm;
                            connected = true;
                            LogFormat("发现命中：%s (%s) Fast Pair 通道 %d",
                                      cand.name.c_str(), cand.mac_str.c_str(), cand.rfcomm_channel);
                        }
                    }

                    // Persist cache if a rich transport connected
                    if (connected) {
                        std::lock_guard<std::mutex> lk(mtx);
                        cfg.mac = cand.mac_str;
                        cfg.name = cand.name;
                        cfg.channel = cand.rfcomm_channel;
                        cfg.vid = cand.vid;
                        cfg.pid = cand.pid;
                        if (active_transport == TransportKind::AivsRfcomm) cfg.transport = "aivs_rfcomm";
                        else if (active_transport == TransportKind::AivsBle) cfg.transport = "aivs_ble";
                        else if (active_transport == TransportKind::GfpsRfcomm) cfg.transport = "gfps_rfcomm";
                        SaveDeviceCache(cfg);
                        use_cache = true;
                    }
                }

                // Tier D: PnP fallback (show paired device & PnP battery if any, retry gently)
                if (!connected) {
                    cand.transport = (picked->pnp_battery >= 0) ? TransportKind::PnpOnly : TransportKind::None;
                    if (picked->pnp_battery >= 0) {
                        cand.batt_l = picked->pnp_battery;
                    }
                    {
                        std::lock_guard<std::mutex> lk(mtx);
                        snap = cand;
                        snap.state = LinkState::Offline;
                    }
                    PostSnapChanged();
                    WaitForSingleObject(wake_ev, static_cast<DWORD>(retry_ms));
                    retry_ms = std::min(RETRY_MAX_MS, retry_ms * 2);
                    continue;
                }

                // Connected!
                cand.transport = active_transport;
                cand.state = LinkState::Live;
                cand.updated_ms = NowMs();
                {
                    std::lock_guard<std::mutex> lk(mtx);
                    snap = cand;
                }
                retry_ms = RETRY_MIN_MS;
                cache_fails = 0;
                missed_polls = 0;
                poll_pending = false;

                if (sock != INVALID_SOCKET) {
                    WSAEventSelect(sock, sock_ev, FD_READ | FD_CLOSE);
                }

                LogFormat("%s 已连接 (%s)", cand.name.c_str(), TransportLabel(active_transport));
                if (cand.batt_l >= 0 || cand.batt_r >= 0 || cand.batt_c >= 0) {
                    LogBattery(cand, "poll");
                }
                PostSnapChanged();

                // Probe extended DeviceConfig capabilities once on AIVS connect
                if (active_transport == TransportKind::AivsRfcomm ||
                    active_transport == TransportKind::AivsBle) {
                    std::lock_guard<std::mutex> lk(mtx);
                    tx_queue.push({OutgoingCmd::Kind::QueryConfigs, 0, 0, false});
                }
                next_poll_ms = NowMs() + (visible.load() ? POLL_VISIBLE_MS : POLL_HIDDEN_MS);
            }

            // Active event-driven loop
            auto send_bytes = [&](const std::vector<uint8_t>& pkt) -> bool {
                if (active_transport == TransportKind::AivsBle) {
                    return ble.SendFrame(pkt);
                }
                if (sock != INVALID_SOCKET) {
                    int n = send(sock, reinterpret_cast<const char*>(pkt.data()),
                                 static_cast<int>(pkt.size()), 0);
                    return n == static_cast<int>(pkt.size());
                }
                return false;
            };

            // Drain outgoing commands
            while (!stop_flag.load()) {
                OutgoingCmd cmd;
                {
                    std::lock_guard<std::mutex> lk(mtx);
                    if (tx_queue.empty()) break;
                    cmd = tx_queue.front();
                    tx_queue.pop();
                }
                if (active_transport != TransportKind::AivsRfcomm &&
                    active_transport != TransportKind::AivsBle) {
                    continue;
                }
                std::vector<uint8_t> frame;
                bool via_cfg = false;
                {
                    std::lock_guard<std::mutex> lk(mtx);
                    via_cfg = snap.game_via_cfg;
                }
                switch (cmd.kind) {
                    case OutgoingCmd::Kind::QueryInfo:
                        frame = BuildQueryTargetInfo(NextSeq());
                        break;
                    case OutgoingCmd::Kind::QueryConfigs:
                        frame = BuildQueryConfigs(NextSeq());
                        break;
                    case OutgoingCmd::Kind::SetAnc:
                        frame = BuildSetAncMode(NextSeq(), cmd.a, cmd.b, cmd.flag);
                        pending_anc = true;
                        pending_anc_mode = cmd.a;
                        pending_anc_deadline = NowMs() + 1400;
                        break;
                    case OutgoingCmd::Kind::SetEq:
                        frame = BuildSetEqMode(NextSeq(), cmd.a);
                        break;
                    case OutgoingCmd::Kind::SetGame:
                        frame = BuildSetGameMode(NextSeq(), cmd.flag, via_cfg);
                        break;
                    case OutgoingCmd::Kind::SetMultipoint:
                        frame = BuildSetMultipoint(NextSeq(), cmd.flag);
                        break;
                }
                if (!frame.empty() && !send_bytes(frame)) {
                    if (pending_anc) {
                        pending_anc = false;
                        PostSnapChanged(false, true, pending_anc_mode);
                    }
                    close_active();
                    break;
                }
            }
            if (active_transport == TransportKind::None) continue;

            // Periodic poll check
            int64_t now = NowMs();
            if (refresh_req.exchange(false)) {
                next_poll_ms = now;
            }
            if ((active_transport == TransportKind::AivsRfcomm ||
                 active_transport == TransportKind::AivsBle) &&
                now >= next_poll_ms) {
                if (send_bytes(BuildQueryTargetInfo(NextSeq()))) {
                    int iv = visible.load() ? POLL_VISIBLE_MS : POLL_HIDDEN_MS;
                    next_poll_ms = now + iv;
                    poll_sent_ms = now;
                    poll_pending = true;
                } else {
                    close_active();
                    continue;
                }
            }

            // Compute exact wait timeout in kernel mode (zero polling wakeups!)
            now = NowMs();
            DWORD wait_ms = INFINITE;
            if (active_transport == TransportKind::AivsRfcomm ||
                active_transport == TransportKind::AivsBle) {
                int64_t rem = next_poll_ms - now;
                if (poll_pending) {
                    int64_t p_rem = (poll_sent_ms + 6000) - now;
                    if (p_rem < rem) rem = p_rem;
                }
                if (pending_anc) {
                    int64_t a_rem = pending_anc_deadline - now;
                    if (a_rem < rem) rem = a_rem;
                }
                wait_ms = static_cast<DWORD>(std::max<int64_t>(50, rem));
            } else {
                wait_ms = 20000;
            }

            if (sock != INVALID_SOCKET) {
                HANDLE handles[2] = {sock_ev, wake_ev};
                DWORD wr = WSAWaitForMultipleEvents(2, handles, FALSE, wait_ms, FALSE);
                if (wr == WSA_WAIT_EVENT_0) {
                    WSANETWORKEVENTS ne{};
                    WSAEnumNetworkEvents(sock, sock_ev, &ne);
                    if (ne.lNetworkEvents & FD_READ) {
                        uint8_t rbuf[4096];
                        int n = recv(sock, reinterpret_cast<char*>(rbuf), sizeof(rbuf), 0);
                        if (n <= 0) {
                            LogLine("蓝牙连接已断开（对端关闭）");
                            close_active();
                            continue;
                        }
                        if (active_transport == TransportKind::AivsRfcomm) {
                            auto frames = aivs_parser.Feed(rbuf, static_cast<size_t>(n));
                            bool any_changed = false;
                            bool any_batt = false;
                            uint8_t batt_op = 0;
                            HeadsetSnapshot snap_copy;
                            for (const auto& f : frames) {
                                missed_polls = 0;
                                if (f.opcode == 0x02) poll_pending = false;
                                std::vector<uint8_t> ack;
                                AivsApplyResult r;
                                {
                                    std::lock_guard<std::mutex> lk(mtx);
                                    r = ApplyAivsFrame(snap, f, &ack);
                                    if (r.got_battery || r.changed) snap.updated_ms = NowMs();
                                    if (r.got_battery && r.changed) {
                                        any_batt = true;
                                        batt_op = f.opcode;
                                        snap_copy = snap;
                                    }
                                }
                                if (!ack.empty()) send_bytes(ack);
                                if (r.changed) any_changed = true;
                                if (pending_anc && (r.anc_updated || r.write_ack_ok)) {
                                    int cur_anc = -1;
                                    {
                                        std::lock_guard<std::mutex> lk(mtx);
                                        cur_anc = snap.anc_mode;
                                    }
                                    if (r.anc_updated || r.write_ack_ok) {
                                        pending_anc = false;
                                        PostSnapChanged(true, true, cur_anc);
                                        any_changed = false;
                                    }
                                }
                            }
                            if (any_batt) LogBattery(snap_copy, batt_op == 0x0E ? "push" : "poll");
                            if (any_changed) PostSnapChanged();
                        } else if (active_transport == TransportKind::GfpsRfcomm) {
                            auto pkts = gfps_parser.Feed(rbuf, static_cast<size_t>(n));
                            bool any_changed = false;
                            for (const auto& p : pkts) {
                                bool bc = false;
                                std::lock_guard<std::mutex> lk(mtx);
                                if (ApplyGfpsPacket(snap, p, bc) && bc) {
                                    snap.updated_ms = NowMs();
                                    any_changed = true;
                                }
                            }
                            if (any_changed) PostSnapChanged();
                        }
                    }
                    if (ne.lNetworkEvents & FD_CLOSE) {
                        LogLine("蓝牙连接已断开（FD_CLOSE）");
                        close_active();
                        continue;
                    }
                }
            } else if (active_transport == TransportKind::AivsBle) {
                WaitForSingleObject(wake_ev, wait_ms);
                if (!ble.IsConnected()) {
                    LogLine("BLE GATT 连接已断开");
                    close_active();
                    continue;
                }
                auto rx = ble.PopReceived();
                if (!rx.empty()) {
                    auto frames = aivs_parser.Feed(rx.data(), rx.size());
                    bool any_changed = false;
                    bool any_batt = false;
                    uint8_t batt_op = 0;
                    HeadsetSnapshot snap_copy;
                    for (const auto& f : frames) {
                        missed_polls = 0;
                        if (f.opcode == 0x02) poll_pending = false;
                        std::vector<uint8_t> ack;
                        AivsApplyResult r;
                        {
                            std::lock_guard<std::mutex> lk(mtx);
                            r = ApplyAivsFrame(snap, f, &ack);
                            if (r.got_battery || r.changed) snap.updated_ms = NowMs();
                            if (r.got_battery && r.changed) {
                                any_batt = true;
                                batt_op = f.opcode;
                                snap_copy = snap;
                            }
                        }
                        if (!ack.empty()) send_bytes(ack);
                        if (r.changed) any_changed = true;
                        if (pending_anc && (r.anc_updated || r.write_ack_ok)) {
                            pending_anc = false;
                            PostSnapChanged(true, true, pending_anc_mode);
                            any_changed = false;
                        }
                    }
                    if (any_batt) LogBattery(snap_copy, batt_op == 0x0E ? "push" : "poll");
                    if (any_changed) PostSnapChanged();
                }
            }

            // Timeout checks
            now = NowMs();
            if (pending_anc && now >= pending_anc_deadline) {
                pending_anc = false;
                PostSnapChanged(false, true, pending_anc_mode);
            }
            if (poll_pending && now - poll_sent_ms > 6000) {
                poll_pending = false;
                ++missed_polls;
                if (missed_polls >= 3) {
                    LogFormat("连续 %d 次查询无应答，重连", missed_polls);
                    close_active();
                }
            }
        }

        close_active();
        if (sock_ev != WSA_INVALID_EVENT) WSACloseEvent(sock_ev);
        SetState(LinkState::Offline);
        CoUninitialize();
    }
};

BluetoothLink::BluetoothLink() : impl_(std::make_unique<Impl>()) {}
BluetoothLink::~BluetoothLink() { Stop(); }

void BluetoothLink::Start(HWND notify_hwnd, const PersistedConfig& initial_cfg) {
    if (impl_->th.joinable()) return;
    WSADATA wsa{};
    WSAStartup(MAKEWORD(2, 2), &wsa);

    impl_->notify_hwnd = notify_hwnd;
    impl_->cfg = initial_cfg;
    impl_->snap.anc_mode = initial_cfg.anc_mode;
    impl_->snap.anc_level = initial_cfg.anc_level;
    impl_->snap.trans_level = initial_cfg.trans_level;
    impl_->snap.eq_mode = initial_cfg.eq_mode;
    impl_->stop_flag.store(false);
    impl_->wake_ev = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    impl_->th = std::thread([this]() { impl_->Run(); });
}

void BluetoothLink::Stop() {
    impl_->stop_flag.store(true);
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
    if (impl_->th.joinable()) impl_->th.join();
    if (impl_->wake_ev) {
        CloseHandle(impl_->wake_ev);
        impl_->wake_ev = nullptr;
    }
}

void BluetoothLink::SetPanelVisible(bool vis) {
    bool prev = impl_->visible.exchange(vis);
    if (vis && !prev) {
        impl_->refresh_req.store(true);
        if (impl_->wake_ev) SetEvent(impl_->wake_ev);
    }
}

void BluetoothLink::RefreshNow() {
    impl_->refresh_req.store(true);
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

void BluetoothLink::SelectDevice(uint64_t mac) {
    impl_->switch_mac.store(mac);
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

void BluetoothLink::Rediscover() {
    InvalidateDeviceCache();
    impl_->rediscover_req.store(true);
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

void BluetoothLink::SetAncMode(int mode, int level, bool use_cfg) {
    {
        std::lock_guard<std::mutex> lk(impl_->mtx);
        impl_->tx_queue.push({OutgoingCmd::Kind::SetAnc, mode, level, use_cfg});
    }
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

void BluetoothLink::SetEqMode(int eq) {
    {
        std::lock_guard<std::mutex> lk(impl_->mtx);
        impl_->tx_queue.push({OutgoingCmd::Kind::SetEq, eq, 0, false});
    }
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

void BluetoothLink::SetGameMode(bool on) {
    {
        std::lock_guard<std::mutex> lk(impl_->mtx);
        impl_->tx_queue.push({OutgoingCmd::Kind::SetGame, 0, 0, on});
    }
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

void BluetoothLink::SetMultipoint(bool on) {
    {
        std::lock_guard<std::mutex> lk(impl_->mtx);
        impl_->tx_queue.push({OutgoingCmd::Kind::SetMultipoint, 0, 0, on});
    }
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

HeadsetSnapshot BluetoothLink::GetSnapshot() const {
    std::lock_guard<std::mutex> lk(impl_->mtx);
    return impl_->snap;
}

std::vector<PairedDevice> BluetoothLink::GetPairedDevices() const {
    std::lock_guard<std::mutex> lk(impl_->mtx);
    if (!impl_->paired.empty()) return impl_->paired;
    return EnumPairedAudioDevices(impl_->cfg.preferred_mac);
}

std::string BluetoothLink::FormatDiagnostics() const {
    HeadsetSnapshot s;
    std::vector<PairedDevice> devs;
    {
        std::lock_guard<std::mutex> lk(impl_->mtx);
        s = impl_->snap;
        devs = impl_->paired;
    }
    if (devs.empty()) devs = EnumPairedAudioDevices();

    char buf[1024];
    std::snprintf(buf, sizeof(buf),
                  "当前设备：%s (%s)\n"
                  "传输协议：%s%s\n"
                  "链路状态：%s\n"
                  "支持能力：降噪=%s  深度=%s  EQ=%s  低延迟=%s  双设备=%s\n\n",
                  s.name.empty() ? "未识别" : s.name.c_str(),
                  s.mac_str.empty() ? "-" : s.mac_str.c_str(),
                  TransportLabel(s.transport)[0] ? TransportLabel(s.transport) : "未连接",
                  s.rfcomm_channel > 0 ? (" · 通道 " + std::to_string(s.rfcomm_channel)).c_str() : "",
                  s.state == LinkState::Live ? "在线" : (s.state == LinkState::Connecting ? "连接中" : "离线"),
                  s.cap_anc ? "是" : "否",
                  s.cap_anc_level ? "是" : "否",
                  s.cap_eq ? "是" : "否",
                  s.cap_game ? "是" : "否",
                  s.cap_multipoint ? "是" : "否");
    return std::string(buf) + FormatDiscoveryReport(devs);
}

}  // namespace hs
