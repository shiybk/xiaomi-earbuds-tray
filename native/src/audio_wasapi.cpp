#include <windows.h>
#include <mmdeviceapi.h>
#include <endpointvolume.h>
#include <propidl.h>

#include "audio_wasapi.h"
#include "common.h"

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cmath>
#include <mutex>

namespace hs {

namespace {

constexpr PROPERTYKEY kPkeyFriendlyName = {
    {0xA45C254E, 0xDF1C, 0x4EFD, {0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0}},
    14
};

std::string NormalizeNoSpaceLower(const std::string& s) {
    std::string out;
    out.reserve(s.size());
    for (unsigned char c : s) {
        if (c == ' ' || c == '\t' || c == '\r' || c == '\n') continue;
        if (c < 0x80) out.push_back(static_cast<char>(std::tolower(c)));
        else out.push_back(static_cast<char>(c));
    }
    return out;
}

std::string CleanDisplayName(const std::string& friendly, const std::string& fallback) {
    size_t l = friendly.find('(');
    if (l != std::string::npos && friendly.back() == ')') {
        std::string inner = friendly.substr(l + 1, friendly.size() - l - 2);
        while (!inner.empty() && inner.front() == ' ') inner.erase(inner.begin());
        while (!inner.empty() && inner.back() == ' ') inner.pop_back();
        if (!inner.empty()) return inner;
    }
    return friendly.empty() ? fallback : friendly;
}

class NotificationClient final : public IMMNotificationClient {
public:
    explicit NotificationClient(HWND hwnd) : hwnd_(hwnd) {}

    ULONG STDMETHODCALLTYPE AddRef() override { return ++ref_; }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG r = --ref_;
        if (r == 0) delete this;
        return r;
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == __uuidof(IUnknown) || riid == __uuidof(IMMNotificationClient)) {
            *ppv = static_cast<IMMNotificationClient*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }

    HRESULT STDMETHODCALLTYPE OnDeviceStateChanged(LPCWSTR, DWORD) override {
        Post();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnDeviceAdded(LPCWSTR) override {
        Post();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnDeviceRemoved(LPCWSTR) override {
        Post();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnDefaultDeviceChanged(EDataFlow flow, ERole role, LPCWSTR) override {
        if (flow == eRender && role == eConsole) Post();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnPropertyValueChanged(LPCWSTR, const PROPERTYKEY) override {
        return S_OK;
    }

private:
    void Post() {
        if (hwnd_) PostMessageW(hwnd_, WM_APP_AUDIO_CHANGED, 1, 0);
    }

    std::atomic<ULONG> ref_{1};
    HWND hwnd_;
};

class VolumeCallback final : public IAudioEndpointVolumeCallback {
public:
    VolumeCallback(HWND hwnd, std::mutex& mtx, AudioSnapshot& snap)
        : hwnd_(hwnd), mtx_(mtx), snap_(snap) {}

    ULONG STDMETHODCALLTYPE AddRef() override { return ++ref_; }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG r = --ref_;
        if (r == 0) delete this;
        return r;
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == __uuidof(IUnknown) || riid == __uuidof(IAudioEndpointVolumeCallback)) {
            *ppv = static_cast<IAudioEndpointVolumeCallback*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }

    HRESULT STDMETHODCALLTYPE OnNotify(PAUDIO_VOLUME_NOTIFICATION_DATA pNotify) override {
        if (!pNotify) return S_OK;
        {
            std::lock_guard<std::mutex> lk(mtx_);
            snap_.volume = std::clamp(static_cast<int>(std::lround(pNotify->fMasterVolume * 100.0f)), 0, 100);
            snap_.muted = (pNotify->bMuted != FALSE);
        }
        if (hwnd_) PostMessageW(hwnd_, WM_APP_AUDIO_CHANGED, 0, 0);
        return S_OK;
    }

private:
    std::atomic<ULONG> ref_{1};
    HWND hwnd_;
    std::mutex& mtx_;
    AudioSnapshot& snap_;
};

std::string GetEndpointFriendlyName(IMMDevice* dev) {
    if (!dev) return {};
    IPropertyStore* store = nullptr;
    if (FAILED(dev->OpenPropertyStore(STGM_READ, &store)) || !store) return {};
    PROPVARIANT pv;
    PropVariantInit(&pv);
    std::string out;
    if (SUCCEEDED(store->GetValue(kPkeyFriendlyName, &pv)) && pv.vt == VT_LPWSTR && pv.pwszVal) {
        out = WideToUtf8(pv.pwszVal);
    }
    PropVariantClear(&pv);
    store->Release();
    return out;
}

}  // namespace

struct AudioService::Impl {
    HWND hwnd = nullptr;
    std::string match_key;
    IMMDeviceEnumerator* enumerator = nullptr;
    NotificationClient* notif_client = nullptr;
    IMMDevice* dev = nullptr;
    IAudioEndpointVolume* vol = nullptr;
    VolumeCallback* vol_cb = nullptr;
    std::wstring dev_id;

    mutable std::mutex mtx;
    AudioSnapshot snap;

    void ReleaseEndpoint() {
        if (vol && vol_cb) {
            vol->UnregisterControlChangeNotify(vol_cb);
        }
        if (vol_cb) {
            vol_cb->Release();
            vol_cb = nullptr;
        }
        if (vol) {
            vol->Release();
            vol = nullptr;
        }
        if (dev) {
            dev->Release();
            dev = nullptr;
        }
        dev_id.clear();
    }

    void Resolve() {
        if (!enumerator) {
            CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                             __uuidof(IMMDeviceEnumerator), reinterpret_cast<void**>(&enumerator));
            if (enumerator && !notif_client) {
                notif_client = new NotificationClient(hwnd);
                enumerator->RegisterEndpointNotificationCallback(notif_client);
            }
        }
        if (!enumerator) return;

        std::wstring default_id;
        {
            IMMDevice* def_dev = nullptr;
            if (SUCCEEDED(enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &def_dev)) && def_dev) {
                LPWSTR wid = nullptr;
                if (SUCCEEDED(def_dev->GetId(&wid)) && wid) {
                    default_id = wid;
                    CoTaskMemFree(wid);
                }
                def_dev->Release();
            }
        }

        IMMDeviceCollection* col = nullptr;
        if (FAILED(enumerator->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &col)) || !col) {
            ReleaseEndpoint();
            std::lock_guard<std::mutex> lk(mtx);
            snap = AudioSnapshot{};
            return;
        }

        struct Cand {
            std::wstring id;
            std::string friendly;
            IMMDevice* ptr;
        };
        std::vector<Cand> cands;
        UINT count = 0;
        col->GetCount(&count);
        for (UINT i = 0; i < count; ++i) {
            IMMDevice* d = nullptr;
            if (SUCCEEDED(col->Item(i, &d)) && d) {
                LPWSTR wid = nullptr;
                std::wstring id;
                if (SUCCEEDED(d->GetId(&wid)) && wid) {
                    id = wid;
                    CoTaskMemFree(wid);
                }
                cands.push_back({id, GetEndpointFriendlyName(d), d});
            }
        }
        col->Release();

        std::string norm_key = NormalizeNoSpaceLower(match_key);
        int picked_idx = -1;
        bool matched = false;
        if (!norm_key.empty()) {
            for (int i = 0; i < static_cast<int>(cands.size()); ++i) {
                if (NormalizeNoSpaceLower(cands[i].friendly).find(norm_key) != std::string::npos) {
                    if (cands[i].id == default_id || picked_idx < 0) {
                        picked_idx = i;
                        matched = true;
                        if (cands[i].id == default_id) break;
                    }
                }
            }
        }
        if (picked_idx < 0) {
            for (int i = 0; i < static_cast<int>(cands.size()); ++i) {
                if (cands[i].id == default_id) {
                    picked_idx = i;
                    break;
                }
            }
            if (picked_idx < 0 && !cands.empty()) picked_idx = 0;
        }

        if (picked_idx < 0) {
            for (auto& c : cands) c.ptr->Release();
            ReleaseEndpoint();
            std::lock_guard<std::mutex> lk(mtx);
            snap = AudioSnapshot{};
            return;
        }

        const auto& pick = cands[picked_idx];
        bool rebind = (pick.id != dev_id || !vol);
        if (rebind) {
            ReleaseEndpoint();
            dev = pick.ptr;
            dev->AddRef();
            dev_id = pick.id;
            if (SUCCEEDED(dev->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr,
                                        reinterpret_cast<void**>(&vol))) && vol) {
                vol_cb = new VolumeCallback(hwnd, mtx, snap);
                vol->RegisterControlChangeNotify(vol_cb);
            }
        }

        AudioSnapshot next;
        next.friendly = pick.friendly;
        next.display_name = CleanDisplayName(pick.friendly, match_key);
        next.endpoint_matched = matched && (vol != nullptr);
        next.is_default = (pick.id == default_id);
        next.valid = (vol != nullptr);
        if (vol) {
            float scalar = 0.0f;
            BOOL muted = FALSE;
            if (SUCCEEDED(vol->GetMasterVolumeLevelScalar(&scalar))) {
                next.volume = std::clamp(static_cast<int>(std::lround(scalar * 100.0f)), 0, 100);
            }
            if (SUCCEEDED(vol->GetMute(&muted))) {
                next.muted = (muted != FALSE);
            }
        }

        for (auto& c : cands) c.ptr->Release();
        {
            std::lock_guard<std::mutex> lk(mtx);
            snap = next;
        }
    }
};

AudioService::AudioService() : impl_(std::make_unique<Impl>()) {}
AudioService::~AudioService() { Stop(); }

void AudioService::Start(HWND notify_hwnd, const std::string& initial_key) {
    impl_->hwnd = notify_hwnd;
    impl_->match_key = initial_key;
    impl_->Resolve();
}

void AudioService::Stop() {
    impl_->ReleaseEndpoint();
    if (impl_->enumerator) {
        if (impl_->notif_client) {
            impl_->enumerator->UnregisterEndpointNotificationCallback(impl_->notif_client);
            impl_->notif_client->Release();
            impl_->notif_client = nullptr;
        }
        impl_->enumerator->Release();
        impl_->enumerator = nullptr;
    }
}

void AudioService::SetMatchKey(const std::string& key) {
    if (!key.empty() && key != impl_->match_key) {
        impl_->match_key = key;
        impl_->Resolve();
    }
}

void AudioService::Refresh() {
    impl_->Resolve();
}

AudioSnapshot AudioService::GetSnapshot() const {
    std::lock_guard<std::mutex> lk(impl_->mtx);
    return impl_->snap;
}

bool AudioService::SetVolume(int pct) {
    if (!impl_->vol) impl_->Resolve();
    if (!impl_->vol) return false;
    pct = std::clamp(pct, 0, 100);
    float f = static_cast<float>(pct) / 100.0f;
    if (FAILED(impl_->vol->SetMasterVolumeLevelScalar(f, nullptr))) return false;
    BOOL m = FALSE;
    if (pct > 0 && SUCCEEDED(impl_->vol->GetMute(&m)) && m) {
        impl_->vol->SetMute(FALSE, nullptr);
        m = FALSE;
    }
    std::lock_guard<std::mutex> lk(impl_->mtx);
    impl_->snap.volume = pct;
    impl_->snap.muted = (m != FALSE);
    return true;
}

bool AudioService::SetMute(bool muted) {
    if (!impl_->vol) impl_->Resolve();
    if (!impl_->vol) return false;
    if (FAILED(impl_->vol->SetMute(muted ? TRUE : FALSE, nullptr))) return false;
    std::lock_guard<std::mutex> lk(impl_->mtx);
    impl_->snap.muted = muted;
    return true;
}

}  // namespace hs
