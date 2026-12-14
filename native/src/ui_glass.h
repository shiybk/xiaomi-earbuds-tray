#pragma once

#include "audio_wasapi.h"
#include "bt_link.h"
#include "common.h"
#include "protocol.h"

#include <functional>
#include <memory>
#include <string>
#include <vector>

typedef struct HWND__* HWND;
typedef struct HINSTANCE__* HINSTANCE;

namespace hs {

struct PanelCallbacks {
    BluetoothLink* link = nullptr;
    AudioService* audio = nullptr;
    class SmtcService* smtc = nullptr;
    PersistedConfig* cfg = nullptr;
    std::function<void()> on_quit;
    std::function<void(int)> on_set_sleep;
    std::function<int()> on_get_sleep_left;
    std::function<void()> on_toggle_autostart;
    std::function<void()> on_show_diagnostics;
};

class GlassPanel {
public:
    GlassPanel();
    ~GlassPanel();
    GlassPanel(const GlassPanel&) = delete;
    GlassPanel& operator=(const GlassPanel&) = delete;

    bool Create(HINSTANCE hinst, PanelCallbacks cbs);
    HWND Hwnd() const;

    void ToggleAtTray();
    void ShowNearTray();
    void HidePanel(bool record_dismiss_time = true);
    bool IsVisible() const;

    void OnLinkUpdated();
    void OnAudioUpdated();
    void OnMediaUpdated();
    void OnCommandResult(bool ok, int mode);
    void ShowToast(const std::string& text, int duration_ms = 2000);
    void PlayLidAnimation(bool force);
    void UpdateTrayTooltip();

    static bool RenderOffscreenShot(const std::wstring& out_path);
    static bool RenderVerificationBoard(const std::wstring& out_path);

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace hs
