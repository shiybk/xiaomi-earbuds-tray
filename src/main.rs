#![windows_subsystem = "windows"]

mod audio;
mod bluetooth;
mod common;
mod config;
mod protocol;
mod ui;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Console::{
    AttachConsole, SetConsoleOutputCP, ATTACH_PARENT_PROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, KillTimer, MessageBoxW, PostMessageW, PostQuitMessage,
    SetTimer, TranslateMessage, GetMessageW, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MSG,
};

use audio::AudioService;
use bluetooth::{enum_paired_audio_devices, format_discovery_report, BluetoothLink};
use common::{to_wide_null, APP_TITLE, MUTEX_NAME, PANEL_CLASS, WM_APP_TOGGLE_PANEL};
use config::{heal_autostart, is_autostart_enabled, load_config, log_line, set_autostart};
use ui::{render_offscreen_shot, render_verification_board, GlassPanel, PanelCallbacks};

const TIMER_SLEEP: usize = 104;

fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let args: Vec<String> = std::env::args().collect();
    let has_arg = |flag: &str| args.iter().any(|a| a.eq_ignore_ascii_case(flag));
    let get_arg_val = |flag: &str, default: &str| -> String {
        for i in 0..args.len().saturating_sub(1) {
            if args[i].eq_ignore_ascii_case(flag) {
                return args[i + 1].clone();
            }
        }
        default.to_string()
    };

    if has_arg("--discover") {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            let _ = SetConsoleOutputCP(65001);
        }
        let devs = enum_paired_audio_devices("");
        let rep = format_discovery_report(&devs);
        print!("{rep}");
        unsafe {
            CoUninitialize();
        }
        return;
    }

    if has_arg("--shot") {
        let out = get_arg_val("--shot", "panel.png");
        let ok = render_offscreen_shot(&out);
        unsafe {
            CoUninitialize();
        }
        std::process::exit(if ok { 0 } else { 1 });
    }

    if has_arg("--shot-board") {
        let out = get_arg_val("--shot-board", "board.png");
        let ok = render_verification_board(&out);
        unsafe {
            CoUninitialize();
        }
        std::process::exit(if ok { 0 } else { 1 });
    }

    // Single-instance guard
    let mtx_name = to_wide_null(MUTEX_NAME);
    let mtx = unsafe { CreateMutexW(None, false, PCWSTR(mtx_name.as_ptr())) }.ok();
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let cls_w = to_wide_null(PANEL_CLASS);
        if let Ok(existing) = unsafe { FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null()) } {
            if existing.0 as isize != 0 {
                unsafe {
                    let _ = PostMessageW(existing, WM_APP_TOGGLE_PANEL, WPARAM(1), LPARAM(0));
                }
            }
        }
        if let Some(h) = mtx {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        unsafe {
            CoUninitialize();
        }
        return;
    }

    log_line(&format!(
        "启动 pid={} (Rust + Direct2D Apple UI)",
        std::process::id()
    ));
    heal_autostart();

    let cfg = Rc::new(RefCell::new(load_config()));
    let link = Rc::new(RefCell::new(BluetoothLink::new()));
    let audio = Rc::new(RefCell::new(AudioService::new()));
    let panel_hwnd: Rc<Cell<isize>> = Rc::new(Cell::new(0));

    let origin = Instant::now();
    let sleep_end_ms: Rc<Cell<i64>> = Rc::new(Cell::new(0));

    let cbs = PanelCallbacks {
        link: Rc::clone(&link),
        audio: Rc::clone(&audio),
        cfg: Rc::clone(&cfg),
        on_quit: Box::new(|| unsafe {
            PostQuitMessage(0);
        }),
        on_set_sleep: {
            let sleep_end_ms = Rc::clone(&sleep_end_ms);
            let panel_hwnd = Rc::clone(&panel_hwnd);
            Box::new(move |minutes: i32| {
                let hw = HWND(panel_hwnd.get() as *mut std::ffi::c_void);
                if minutes <= 0 {
                    sleep_end_ms.set(0);
                    unsafe {
                        let _ = KillTimer(hw, TIMER_SLEEP);
                    }
                } else {
                    let end = origin.elapsed().as_millis() as i64 + (minutes as i64) * 60_000;
                    sleep_end_ms.set(end);
                    unsafe {
                        SetTimer(hw, TIMER_SLEEP, 5000, None);
                    }
                }
            })
        },
        on_get_sleep_left: {
            let sleep_end_ms = Rc::clone(&sleep_end_ms);
            let panel_hwnd = Rc::clone(&panel_hwnd);
            let audio = Rc::clone(&audio);
            Box::new(move || -> i32 {
                let end = sleep_end_ms.get();
                if end <= 0 {
                    return 0;
                }
                let rem = end - origin.elapsed().as_millis() as i64;
                if rem <= 0 {
                    sleep_end_ms.set(0);
                    let hw = HWND(panel_hwnd.get() as *mut std::ffi::c_void);
                    unsafe {
                        let _ = KillTimer(hw, TIMER_SLEEP);
                    }
                    audio.borrow_mut().set_mute(true);
                    log_line("睡眠定时到点，已自动静音");
                    0
                } else {
                    ((rem + 59_999) / 60_000) as i32
                }
            })
        },
        on_toggle_autostart: Box::new(|| {
            let cur = is_autostart_enabled();
            if !set_autostart(!cur) {
                let title = to_wide_null(APP_TITLE);
                let msg = to_wide_null("写入开机启动项失败（注册表权限）。");
                unsafe {
                    MessageBoxW(
                        HWND::default(),
                        PCWSTR(msg.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        MB_OK | MB_ICONWARNING,
                    );
                }
            }
        }),
        on_show_diagnostics: {
            let link = Rc::clone(&link);
            let panel_hwnd = Rc::clone(&panel_hwnd);
            Box::new(move || {
                let text = link.borrow().format_diagnostics();
                let title = to_wide_null("设备能力与协议诊断");
                let msg = to_wide_null(&text);
                let hw = HWND(panel_hwnd.get() as *mut std::ffi::c_void);
                unsafe {
                    MessageBoxW(hw, PCWSTR(msg.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONINFORMATION);
                }
            })
        },
    };

    let hinst = unsafe { GetModuleHandleW(None) }
        .map(|m| windows::Win32::Foundation::HINSTANCE(m.0))
        .unwrap_or_default();
    let Some(mut panel) = GlassPanel::create(hinst, cbs) else {
        log_line("创建主窗口失败");
        if let Some(h) = mtx {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        unsafe {
            CoUninitialize();
        }
        std::process::exit(1);
    };
    panel_hwnd.set(panel.hwnd().0 as isize);

    {
        let cfg_ref = cfg.borrow();
        audio.borrow_mut().start(panel.hwnd(), &cfg_ref.name);
        link.borrow_mut().start(panel.hwnd(), &cfg_ref);
    }
    panel.update_tray_tooltip();

    if has_arg("--show") {
        panel.show_near_tray();
    }

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    link.borrow_mut().stop();
    audio.borrow_mut().stop();
    if let Some(h) = mtx {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
    unsafe {
        CoUninitialize();
    }
}
