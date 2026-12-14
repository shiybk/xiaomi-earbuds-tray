#pragma once

#include <memory>
#include <string>

typedef struct HWND__* HWND;

namespace hs {

struct AudioSnapshot {
    std::string friendly;
    std::string display_name;
    bool endpoint_matched = false;
    bool is_default = false;
    int volume = 0;   // 0..100
    bool muted = false;
    bool valid = false;
};

class AudioService {
public:
    AudioService();
    ~AudioService();
    AudioService(const AudioService&) = delete;
    AudioService& operator=(const AudioService&) = delete;

    void Start(HWND notify_hwnd, const std::string& initial_key = {});
    void Stop();
    void SetMatchKey(const std::string& key);
    void Refresh();
    AudioSnapshot GetSnapshot() const;
    bool SetVolume(int pct);
    bool SetMute(bool muted);

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace hs
