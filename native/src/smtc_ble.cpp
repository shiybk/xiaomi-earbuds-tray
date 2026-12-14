#include <windows.h>
#include <objbase.h>
#include <wincodec.h>

#ifdef GetCurrentTime
#undef GetCurrentTime
#endif

#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Media.Control.h>
#include <winrt/Windows.Storage.Streams.h>
#include <winrt/Windows.Devices.Bluetooth.h>
#include <winrt/Windows.Devices.Bluetooth.GenericAttributeProfile.h>
#include <winrt/Windows.Devices.Enumeration.h>

#include "smtc_ble.h"

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cmath>
#include <cstring>
#include <mutex>
#include <thread>

using namespace winrt;
using namespace winrt::Windows::Foundation;
using namespace winrt::Windows::Media::Control;
using namespace winrt::Windows::Storage::Streams;
using namespace winrt::Windows::Devices::Bluetooth;
using namespace winrt::Windows::Devices::Bluetooth::GenericAttributeProfile;
using namespace winrt::Windows::Devices::Enumeration;

namespace hs {

namespace {

// 0000AF00-0000-1000-8000-00805F9B34FB
constexpr winrt::guid kUuidAivsService{0x0000AF00, 0x0000, 0x1000, {0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB}};
constexpr winrt::guid kUuidWriteStd   {0x0000AF05, 0x0000, 0x1000, {0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB}};
constexpr winrt::guid kUuidNotifyStd  {0x0000AF06, 0x0000, 0x1000, {0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB}};
constexpr winrt::guid kUuidWriteAnbei {0x0000AF07, 0x0000, 0x1000, {0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB}};
constexpr winrt::guid kUuidNotifyAnbei{0x0000AF08, 0x0000, 0x1000, {0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB}};

std::string CleanAppLabel(const std::string& aumid) {
    if (aumid.empty()) return {};
    size_t bang = aumid.find('!');
    std::string name = (bang != std::string::npos) ? aumid.substr(0, bang) : aumid;
    if (name.rfind("Microsoft.", 0) == 0) name = name.substr(10);
    size_t us = name.find('_');
    if (us != std::string::npos) name = name.substr(0, us);
    size_t exe = name.rfind(".exe");
    if (exe != std::string::npos && exe + 4 == name.size()) name = name.substr(0, exe);

    std::string low = name;
    for (char& c : low) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));

    if (low.find("microsoftedge") == 0 || low == "msedge") return "Edge";
    if (low.find("chrome") == 0) return "Chrome";
    if (low.find("spotify") == 0) return "Spotify";
    if (low.find("cloudmusic") != std::string::npos) return "网易云音乐";
    if (low.find("qqmusic") != std::string::npos) return "QQ音乐";
    if (low.find("kugou") != std::string::npos) return "酷狗音乐";
    if (low.find("kuwo") != std::string::npos) return "酷我音乐";
    if (low.find("potplayer") != std::string::npos) return "PotPlayer";
    if (low.find("foobar") != std::string::npos) return "foobar2000";
    if (low.find("vlc") == 0) return "VLC";
    if (low.find("zunemusic") != std::string::npos) return "媒体播放器";
    return name;
}

uint32_t ExtractAccentColor(const std::vector<uint8_t>& bgra, int w, int h) {
    if (bgra.size() < static_cast<size_t>(w * h * 4)) return 0x7EB0FF;
    double sum_r = 0, sum_g = 0, sum_b = 0, sum_w = 0;
    for (int y = 0; y < h; y += 2) {
        for (int x = 0; x < w; x += 2) {
            const uint8_t* px = bgra.data() + (y * w + x) * 4;
            uint8_t a = px[3];
            if (a < 180) continue;
            float b = px[0] / 255.0f;
            float g = px[1] / 255.0f;
            float r = px[2] / 255.0f;
            float mx = std::max({r, g, b});
            float mn = std::min({r, g, b});
            float sat = (mx > 0.01f) ? (mx - mn) / mx : 0.0f;
            float lum = 0.299f * r + 0.587f * g + 0.114f * b;
            if (sat < 0.22f || lum < 0.12f || lum > 0.90f) continue;
            double wt = static_cast<double>(sat * sat) * (1.0 - std::abs(lum - 0.52));
            sum_r += r * wt;
            sum_g += g * wt;
            sum_b += b * wt;
            sum_w += wt;
        }
    }
    if (sum_w < 0.05) return 0x7EB0FF;
    int r = std::clamp(static_cast<int>(std::lround((sum_r / sum_w) * 255.0)), 40, 235);
    int g = std::clamp(static_cast<int>(std::lround((sum_g / sum_w) * 255.0)), 40, 235);
    int b = std::clamp(static_cast<int>(std::lround((sum_b / sum_w) * 255.0)), 40, 235);
    return (static_cast<uint32_t>(r) << 16) | (static_cast<uint32_t>(g) << 8) | static_cast<uint32_t>(b);
}

bool DecodeThumbnailToPbgra96(IWICImagingFactory* wic, const std::vector<uint8_t>& raw,
                              std::vector<uint8_t>& out_bgra, int& out_w, int& out_h, uint32_t& accent_rgb) {
    if (!wic || raw.empty()) return false;
    IWICStream* stream = nullptr;
    if (FAILED(wic->CreateStream(&stream)) || !stream) return false;
    if (FAILED(stream->InitializeFromMemory(const_cast<BYTE*>(raw.data()),
                                            static_cast<DWORD>(raw.size())))) {
        stream->Release();
        return false;
    }

    IWICBitmapDecoder* decoder = nullptr;
    HRESULT hr = wic->CreateDecoderFromStream(stream, nullptr, WICDecodeMetadataCacheOnDemand, &decoder);
    stream->Release();
    if (FAILED(hr) || !decoder) return false;

    IWICBitmapFrameDecode* frame = nullptr;
    hr = decoder->GetFrame(0, &frame);
    decoder->Release();
    if (FAILED(hr) || !frame) return false;

    UINT fw = 0, fh = 0;
    frame->GetSize(&fw, &fh);
    if (fw == 0 || fh == 0) {
        frame->Release();
        return false;
    }

    IWICBitmapSource* src = frame;
    src->AddRef();

    // Center square crop
    if (fw != fh) {
        UINT side = std::min(fw, fh);
        WICRect rc{static_cast<INT>((fw - side) / 2), static_cast<INT>((fh - side) / 2),
                   static_cast<INT>(side), static_cast<INT>(side)};
        IWICBitmapClipper* clipper = nullptr;
        if (SUCCEEDED(wic->CreateBitmapClipper(&clipper)) && clipper) {
            if (SUCCEEDED(clipper->Initialize(src, &rc))) {
                src->Release();
                src = clipper;
            } else {
                clipper->Release();
            }
        }
    }

    // Scale to 96x96
    constexpr UINT kTarget = 96;
    IWICBitmapScaler* scaler = nullptr;
    if (SUCCEEDED(wic->CreateBitmapScaler(&scaler)) && scaler) {
        if (SUCCEEDED(scaler->Initialize(src, kTarget, kTarget, WICBitmapInterpolationModeFant))) {
            src->Release();
            src = scaler;
        } else {
            scaler->Release();
        }
    }

    IWICFormatConverter* conv = nullptr;
    bool ok = false;
    if (SUCCEEDED(wic->CreateFormatConverter(&conv)) && conv) {
        if (SUCCEEDED(conv->Initialize(src, GUID_WICPixelFormat32bppPBGRA,
                                       WICBitmapDitherTypeNone, nullptr, 0.0,
                                       WICBitmapPaletteTypeCustom))) {
            UINT cw = 0, ch = 0;
            conv->GetSize(&cw, &ch);
            if (cw > 0 && ch > 0) {
                out_w = static_cast<int>(cw);
                out_h = static_cast<int>(ch);
                out_bgra.resize(static_cast<size_t>(cw * ch * 4));
                if (SUCCEEDED(conv->CopyPixels(nullptr, cw * 4,
                                               static_cast<UINT>(out_bgra.size()),
                                               out_bgra.data()))) {
                    accent_rgb = ExtractAccentColor(out_bgra, out_w, out_h);
                    ok = true;
                }
            }
        }
        conv->Release();
    }
    src->Release();
    frame->Release();
    return ok;
}

}  // namespace

// ---------------------------------------------------------------- BLE GATT

struct BleGattSession::Impl {
    BluetoothLEDevice dev{nullptr};
    GattDeviceService svc{nullptr};
    GattCharacteristic write_ch{nullptr};
    GattCharacteristic notify_ch{nullptr};
    winrt::event_token val_tok{};
    winrt::event_token conn_tok{};
    HANDLE wake_ev = nullptr;
    std::atomic<bool> connected{false};
    mutable std::mutex rx_mtx;
    std::vector<uint8_t> rx_buf;
};

BleGattSession::BleGattSession() : impl_(std::make_unique<Impl>()) {}
BleGattSession::~BleGattSession() { Close(); }

bool BleGattSession::Connect(uint64_t bt_addr, const std::string& device_name, HANDLE wake_event) {
    Close();
    impl_->wake_ev = wake_event;
    try {
        BluetoothLEDevice dev = BluetoothLEDevice::FromBluetoothAddressAsync(bt_addr).get();
        if (!dev && !device_name.empty()) {
            std::wstring wname = Utf8ToWide(device_name);
            auto list = DeviceInformation::FindAllAsync(
                            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true))
                            .get();
            for (const auto& info : list) {
                if (std::wstring(info.Name()) == wname) {
                    dev = BluetoothLEDevice::FromIdAsync(info.Id()).get();
                    if (dev) break;
                }
            }
        }
        if (!dev) return false;

        auto svcs_res = dev.GetGattServicesForUuidAsync(kUuidAivsService, BluetoothCacheMode::Uncached).get();
        if (svcs_res.Status() != GattCommunicationStatus::Success || svcs_res.Services().Size() == 0) {
            dev.Close();
            return false;
        }
        GattDeviceService svc = svcs_res.Services().GetAt(0);
        auto chs_res = svc.GetCharacteristicsAsync(BluetoothCacheMode::Uncached).get();
        if (chs_res.Status() != GattCommunicationStatus::Success) {
            svc.Close();
            dev.Close();
            return false;
        }

        GattCharacteristic w_std{nullptr}, n_std{nullptr}, w_anb{nullptr}, n_anb{nullptr};
        for (const auto& c : chs_res.Characteristics()) {
            auto u = c.Uuid();
            if (u == kUuidWriteStd) w_std = c;
            else if (u == kUuidNotifyStd) n_std = c;
            else if (u == kUuidWriteAnbei) w_anb = c;
            else if (u == kUuidNotifyAnbei) n_anb = c;
        }

        GattCharacteristic w_pick = w_std ? w_std : w_anb;
        GattCharacteristic n_pick = n_std ? n_std : n_anb;
        if (!w_pick || !n_pick) {
            svc.Close();
            dev.Close();
            return false;
        }

        impl_->dev = dev;
        impl_->svc = svc;
        impl_->write_ch = w_pick;
        impl_->notify_ch = n_pick;
        impl_->connected.store(true);

        impl_->val_tok = n_pick.ValueChanged([this](GattCharacteristic const&, GattValueChangedEventArgs const& args) {
            try {
                auto buf = args.CharacteristicValue();
                uint32_t len = buf.Length();
                if (len > 0) {
                    DataReader r = DataReader::FromBuffer(buf);
                    std::vector<uint8_t> tmp(len);
                    r.ReadBytes(tmp);
                    {
                        std::lock_guard<std::mutex> lk(impl_->rx_mtx);
                        impl_->rx_buf.insert(impl_->rx_buf.end(), tmp.begin(), tmp.end());
                    }
                    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
                }
            } catch (...) {
            }
        });

        impl_->conn_tok = dev.ConnectionStatusChanged([this](BluetoothLEDevice const& d, auto const&) {
            if (d.ConnectionStatus() != BluetoothConnectionStatus::Connected) {
                impl_->connected.store(false);
                if (impl_->wake_ev) SetEvent(impl_->wake_ev);
            }
        });

        auto st = n_pick.WriteClientCharacteristicConfigurationDescriptorAsync(
                      GattClientCharacteristicConfigurationDescriptorValue::Notify)
                      .get();
        if (st != GattCommunicationStatus::Success) {
            Close();
            return false;
        }
        return true;
    } catch (...) {
        Close();
        return false;
    }
}

bool BleGattSession::SendFrame(const std::vector<uint8_t>& frame) {
    if (!impl_->connected.load() || !impl_->write_ch || frame.empty()) return false;
    try {
        DataWriter dw;
        dw.WriteBytes(frame);
        IBuffer buf = dw.DetachBuffer();
        auto props = impl_->write_ch.CharacteristicProperties();
        bool no_resp = (static_cast<uint32_t>(props) &
                        static_cast<uint32_t>(GattCharacteristicProperties::WriteWithoutResponse)) != 0;
        auto opt = no_resp ? GattWriteOption::WriteWithoutResponse : GattWriteOption::WriteWithResponse;
        auto st = impl_->write_ch.WriteValueAsync(buf, opt).get();
        return st == GattCommunicationStatus::Success;
    } catch (...) {
        impl_->connected.store(false);
        return false;
    }
}

std::vector<uint8_t> BleGattSession::PopReceived() {
    std::lock_guard<std::mutex> lk(impl_->rx_mtx);
    std::vector<uint8_t> out;
    out.swap(impl_->rx_buf);
    return out;
}

bool BleGattSession::IsConnected() const {
    return impl_->connected.load();
}

void BleGattSession::Close() {
    impl_->connected.store(false);
    try {
        if (impl_->notify_ch && impl_->val_tok.value != 0) {
            impl_->notify_ch.ValueChanged(impl_->val_tok);
        }
    } catch (...) {
    }
    try {
        if (impl_->dev && impl_->conn_tok.value != 0) {
            impl_->dev.ConnectionStatusChanged(impl_->conn_tok);
        }
    } catch (...) {
    }
    impl_->val_tok = {};
    impl_->conn_tok = {};
    try { if (impl_->svc) impl_->svc.Close(); } catch (...) {}
    try { if (impl_->dev) impl_->dev.Close(); } catch (...) {}
    impl_->write_ch = nullptr;
    impl_->notify_ch = nullptr;
    impl_->svc = nullptr;
    impl_->dev = nullptr;
    std::lock_guard<std::mutex> lk(impl_->rx_mtx);
    impl_->rx_buf.clear();
}

// ---------------------------------------------------------------- SMTC Service

struct SmtcService::Impl {
    HWND notify_hwnd = nullptr;
    HANDLE wake_ev = nullptr;
    std::atomic<bool> stop_flag{false};
    std::atomic<bool> visible{false};
    std::atomic<bool> session_dirty{true};
    std::thread th;

    mutable std::mutex mtx;
    MediaSnapshot snap;
    uint64_t art_seq = 0;

    void Run() {
        winrt::init_apartment(winrt::apartment_type::multi_threaded);

        IWICImagingFactory* wic = nullptr;

        GlobalSystemMediaTransportControlsSessionManager mgr{nullptr};
        try {
            mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().get();
        } catch (...) {
            mgr = nullptr;
        }
        if (!mgr) {
            LogLine("SMTC 初始化失败：无法获取媒体会话管理器");
            if (wic) wic->Release();
            winrt::uninit_apartment();
            return;
        }

        winrt::event_token mgr_tok{};
        try {
            mgr_tok = mgr.CurrentSessionChanged([this](auto const&, auto const&) {
                session_dirty.store(true);
                if (wake_ev) SetEvent(wake_ev);
            });
        } catch (...) {
        }

        GlobalSystemMediaTransportControlsSession watched{nullptr};
        std::string watched_aumid;
        winrt::event_token prop_tok{};
        winrt::event_token info_tok{};

        auto detach_session = [&]() {
            if (watched) {
                try { if (prop_tok.value) watched.MediaPropertiesChanged(prop_tok); } catch (...) {}
                try { if (info_tok.value) watched.PlaybackInfoChanged(info_tok); } catch (...) {}
            }
            prop_tok = {};
            info_tok = {};
            watched = nullptr;
            watched_aumid.clear();
        };

        std::string last_track_key;
        std::string last_emit_sig;
        bool art_loaded_for_key = false;

        while (!stop_flag.load()) {
            try {
                GlobalSystemMediaTransportControlsSession sess = mgr.GetCurrentSession();
                if (!sess) {
                    detach_session();
                    last_track_key.clear();
                    art_loaded_for_key = false;
                    MediaSnapshot empty;
                    if (last_emit_sig != "EMPTY") {
                        last_emit_sig = "EMPTY";
                        {
                            std::lock_guard<std::mutex> lk(mtx);
                            snap = empty;
                        }
                        if (notify_hwnd) PostMessageW(notify_hwnd, WM_APP_MEDIA_CHANGED, 0, 0);
                    }
                } else {
                    std::string aumid = winrt::to_string(sess.SourceAppUserModelId());
                    if (session_dirty.exchange(false) || !watched || aumid != watched_aumid) {
                        detach_session();
                        watched = sess;
                        watched_aumid = aumid;
                        try {
                            prop_tok = sess.MediaPropertiesChanged([this](auto const&, auto const&) {
                                if (wake_ev) SetEvent(wake_ev);
                            });
                        } catch (...) {}
                        try {
                            info_tok = sess.PlaybackInfoChanged([this](auto const&, auto const&) {
                                if (wake_ev) SetEvent(wake_ev);
                            });
                        } catch (...) {}
                    }

                    bool playing = false;
                    try {
                        auto pb = sess.GetPlaybackInfo();
                        if (pb) {
                            playing = (pb.PlaybackStatus() == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
                        }
                    } catch (...) {
                    }

                    std::string title, artist, album;
                    IRandomAccessStreamReference thumb{nullptr};
                    try {
                        auto props = sess.TryGetMediaPropertiesAsync().get();
                        if (props) {
                            title = winrt::to_string(props.Title());
                            artist = winrt::to_string(props.Artist());
                            album = winrt::to_string(props.AlbumTitle());
                            thumb = props.Thumbnail();
                        }
                    } catch (...) {
                    }

                    std::string app = CleanAppLabel(aumid);
                    std::string track_key = title + "\n" + artist + "\n" + app;
                    bool track_changed = (track_key != last_track_key);

                    MediaSnapshot next;
                    {
                        std::lock_guard<std::mutex> lk(mtx);
                        if (!track_changed) {
                            next = snap;
                        }
                    }
                    next.title = title;
                    next.artist = artist;
                    next.album = album;
                    next.app = app;
                    next.playing = playing;
                    next.has_session = true;

                    if (track_changed) {
                        last_track_key = track_key;
                        art_loaded_for_key = false;
                        next.art_bgra.clear();
                        next.art_w = next.art_h = 0;
                        next.accent_rgb = 0x7EB0FF;
                        next.art_seq = 0;
                    }

                    if (!art_loaded_for_key && visible.load()) {
                        art_loaded_for_key = true;
                        if (thumb) {
                            try {
                                auto stream = thumb.OpenReadAsync().get();
                                uint64_t sz = stream ? stream.Size() : 0;
                                if (sz > 0 && sz <= 4 * 1024 * 1024) {
                                    DataReader dr(stream);
                                    dr.LoadAsync(static_cast<uint32_t>(sz)).get();
                                    std::vector<uint8_t> raw(static_cast<size_t>(sz));
                                    dr.ReadBytes(raw);
                                    dr.Close();
                                    stream.Close();
                                    if (!wic) {
                                        CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                                         __uuidof(IWICImagingFactory), reinterpret_cast<void**>(&wic));
                                    }
                                    if (DecodeThumbnailToPbgra96(wic, raw, next.art_bgra,
                                                                 next.art_w, next.art_h, next.accent_rgb)) {
                                        next.art_seq = ++art_seq;
                                    }
                                } else if (stream) {
                                    stream.Close();
                                }
                            } catch (...) {
                            }
                        }
                    }

                    std::string emit_sig = track_key + "\n" + (playing ? "1" : "0") +
                                           "\n" + std::to_string(next.art_seq);
                    if (emit_sig != last_emit_sig) {
                        if (last_emit_sig.empty() || last_emit_sig == "EMPTY") {
                            LogFormat("开始跟踪媒体会话：%s / '%s'", app.c_str(), title.c_str());
                        }
                        last_emit_sig = emit_sig;
                        {
                            std::lock_guard<std::mutex> lk(mtx);
                            snap = std::move(next);
                        }
                        if (notify_hwnd) PostMessageW(notify_hwnd, WM_APP_MEDIA_CHANGED, 0, 0);
                    }
                }
            } catch (...) {
            }

            // Kernel-mode wait: zero CPU wakeups until SMTC fires an event or panel opens!
            WaitForSingleObject(wake_ev, INFINITE);
            if (stop_flag.load()) break;
            // Coalesce burst WinRT notifications (80ms)
            Sleep(80);
        }

        detach_session();
        try { if (mgr_tok.value) mgr.CurrentSessionChanged(mgr_tok); } catch (...) {}
        if (wic) wic->Release();
        winrt::uninit_apartment();
    }
};

SmtcService::SmtcService() : impl_(std::make_unique<Impl>()) {}
SmtcService::~SmtcService() { Stop(); }

void SmtcService::Start(HWND notify_hwnd) {
    if (impl_->th.joinable()) return;
    impl_->notify_hwnd = notify_hwnd;
    impl_->stop_flag.store(false);
    impl_->wake_ev = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    impl_->th = std::thread([this]() { impl_->Run(); });
}

void SmtcService::Stop() {
    impl_->stop_flag.store(true);
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
    if (impl_->th.joinable()) impl_->th.join();
    if (impl_->wake_ev) {
        CloseHandle(impl_->wake_ev);
        impl_->wake_ev = nullptr;
    }
}

void SmtcService::SetVisible(bool vis) {
    bool prev = impl_->visible.exchange(vis);
    if (vis && !prev) Wake();
}

void SmtcService::Wake() {
    if (impl_->wake_ev) SetEvent(impl_->wake_ev);
}

MediaSnapshot SmtcService::GetSnapshot() const {
    std::lock_guard<std::mutex> lk(impl_->mtx);
    return impl_->snap;
}

}  // namespace hs
