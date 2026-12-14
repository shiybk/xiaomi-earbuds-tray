#include <windows.h>
#include <objbase.h>
#include <shellapi.h>

#include "audio_wasapi.h"
#include "bt_link.h"
#include "common.h"
#include "pnp_discover.h"
#include "smtc_ble.h"
#include "ui_glass.h"

#include <chrono>
#include <cstdio>
#include <string>
#include <vector>

namespace {

std::vector<std::wstring> ParseArgs() {
    int argc = 0;
    LPWSTR* argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    std::vector<std::wstring> args;
    if (argv) {
        for (int i = 0; i < argc; ++i) args.emplace_back(argv[i]);
        LocalFree(argv);
    }
    return args;
}

bool HasArg(const std::vector<std::wstring>& args, const wchar_t* flag) {
    for (const auto& a : args) {
        if (_wcsicmp(a.c_str(), flag) == 0) return true;
    }
    return false;
}

}  // namespace

int WINAPI wWinMain(HINSTANCE hInstance, HINSTANCE, PWSTR, int) {
    using namespace hs;

    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    auto args = ParseArgs();

    if (HasArg(args, L"--discover")) {
        HANDLE hOut = GetStdHandle(STD_OUTPUT_HANDLE);
        DWORD ft = (hOut && hOut != INVALID_HANDLE_VALUE) ? GetFileType(hOut) : FILE_TYPE_UNKNOWN;
        if (ft == FILE_TYPE_UNKNOWN) {
            if (AttachConsole(ATTACH_PARENT_PROCESS)) {
                FILE* fp = nullptr;
                freopen_s(&fp, "CONOUT$", "w", stdout);
            }
        }
        SetConsoleOutputCP(CP_UTF8);
        auto devs = EnumPairedAudioDevices();
        std::string rep = FormatDiscoveryReport(devs);
        std::printf("%s", rep.c_str());
        std::fflush(stdout);
        CoUninitialize();
        return 0;
    }

    if (HasArg(args, L"--shot")) {
        std::wstring out = L"panel.png";
        for (size_t i = 0; i + 1 < args.size(); ++i) {
            if (_wcsicmp(args[i].c_str(), L"--shot") == 0) {
                out = args[i + 1];
                break;
            }
        }
        bool ok = GlassPanel::RenderOffscreenShot(out);
        CoUninitialize();
        return ok ? 0 : 1;
    }

    if (HasArg(args, L"--shot-board")) {
        std::wstring out = L"board.png";
        for (size_t i = 0; i + 1 < args.size(); ++i) {
            if (_wcsicmp(args[i].c_str(), L"--shot-board") == 0) {
                out = args[i + 1];
                break;
            }
        }
        bool ok = GlassPanel::RenderVerificationBoard(out);
        CoUninitialize();
        return ok ? 0 : 1;
    }

    HANDLE mtx = CreateMutexW(nullptr, FALSE, MUTEX_NAME_W);
    if (mtx && GetLastError() == ERROR_ALREADY_EXISTS) {
        HWND existing = FindWindowW(PANEL_CLASS_W, nullptr);
        if (existing) {
            PostMessageW(existing, WM_APP_TOGGLE_PANEL, 1, 0);
        }
        CloseHandle(mtx);
        CoUninitialize();
        return 0;
    }

    LogFormat("启动 pid=%lu (Native C++20)", GetCurrentProcessId());
    HealAutostart();

    PersistedConfig cfg = LoadConfig();
    BluetoothLink link;
    AudioService audio;
    SmtcService smtc;
    GlassPanel panel;

    int64_t sleep_end_ms = 0;
    auto steady_ms = []() {
        return std::chrono::duration_cast<std::chrono::milliseconds>(
                   std::chrono::steady_clock::now().time_since_epoch())
            .count();
    };

    PanelCallbacks cbs;
    cbs.link = &link;
    cbs.audio = &audio;
    cbs.smtc = &smtc;
    cbs.cfg = &cfg;
    cbs.on_quit = []() { PostQuitMessage(0); };
    cbs.on_set_sleep = [&](int minutes) {
        if (minutes <= 0) {
            sleep_end_ms = 0;
            KillTimer(panel.Hwnd(), 104);
        } else {
            sleep_end_ms = steady_ms() + static_cast<int64_t>(minutes) * 60000LL;
            SetTimer(panel.Hwnd(), 104, 5000, nullptr);
        }
        panel.UpdateTrayTooltip();
    };
    cbs.on_get_sleep_left = [&]() -> int {
        if (sleep_end_ms <= 0) return 0;
        int64_t rem = sleep_end_ms - steady_ms();
        if (rem <= 0) {
            sleep_end_ms = 0;
            KillTimer(panel.Hwnd(), 104);
            audio.SetMute(true);
            LogLine("睡眠定时到点，已自动静音");
            return 0;
        }
        return static_cast<int>((rem + 59999) / 60000);
    };
    cbs.on_toggle_autostart = [&]() {
        bool cur = IsAutostartEnabled();
        if (!SetAutostart(!cur)) {
            MessageBoxW(nullptr, L"写入开机启动项失败（注册表权限）。", APP_TITLE_W, MB_ICONWARNING);
        }
    };
    cbs.on_show_diagnostics = [&]() {
        std::wstring msg = Utf8ToWide(link.FormatDiagnostics());
        MessageBoxW(panel.Hwnd(), msg.c_str(), L"设备能力与协议诊断", MB_OK | MB_ICONINFORMATION);
    };

    if (!panel.Create(hInstance, std::move(cbs))) {
        LogLine("创建主窗口失败");
        if (mtx) CloseHandle(mtx);
        CoUninitialize();
        return 1;
    }

    audio.Start(panel.Hwnd(), cfg.name);
    link.Start(panel.Hwnd(), cfg);
    smtc.Start(panel.Hwnd());
    panel.UpdateTrayTooltip();

    if (HasArg(args, L"--show")) {
        panel.ShowNearTray();
    }

    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    smtc.Stop();
    link.Stop();
    audio.Stop();
    if (mtx) CloseHandle(mtx);
    CoUninitialize();
    return 0;
}
