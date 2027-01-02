#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod core;
mod dictionary;
mod engine;
mod flags;
mod guide;
mod history;
mod hotkeys;
mod input;
mod keymap;
mod layouts;
mod log;
mod processes;
mod selection;
mod snippets;
mod text;
mod theme;
mod tray;
mod undo_button;
mod update;
mod win32;

use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{Builder, Manager, State, Theme, WebviewWindow};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, PostMessageW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, SWP_NOACTIVATE,
    SWP_NOZORDER,
};

use crate::config::{Config, Interface};
use crate::core::{CoreClient, SUPPRESS_FOCUS_LOST};

const MUTEX_NAME: &str = r"Local\MyKeySwitch-7c6eb03b-0e5d-4a30-9f13-7a11c7d4a9e2";

#[tauri::command]
async fn request(
    state: State<'_, CoreClient>,
    action: String,
    payload: Option<Value>,
) -> Result<Value, String> {
    let client = state.inner().clone();
    let payload = payload.unwrap_or(Value::Null);
    tauri::async_runtime::spawn_blocking(move || client.call(&action, payload))
        .await
        .map_err(|error| format!("Ошибка канала: {error}"))?
}

fn create_single_instance_mutex() -> Option<windows_sys::Win32::Foundation::HANDLE> {
    let mutex_name = match std::env::var("MYKEYSWITCH_INSTANCE") {
        Ok(value) if !value.trim().is_empty() => {
            format!(r"Local\MyKeySwitch-test-{}", value.trim())
        }
        _ => MUTEX_NAME.to_string(),
    };
    let name = win32::to_wide(&mutex_name);
    let handle = unsafe { CreateMutexW(null::<SECURITY_ATTRIBUTES>(), 0, name.as_ptr()) };
    if handle.is_null() {
        log::error(&format!(
            "CreateMutexW failed: {}",
            win32::last_error_text()
        ));
        None
    } else {
        Some(handle)
    }
}

fn notify_existing_instance() {
    let class_name = win32::to_wide(core::HIDDEN_CLASS);
    for _ in 0..20 {
        let hwnd = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(class_name.as_ptr(), null())
        };
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, win32::WM_SHOW_SETTINGS, 0, 0);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn print_layouts() {
    let config = Config::load();
    let layouts = layouts::enumerate();
    let hkl = layouts::current_hkl();
    let current = layouts::find_current(&layouts, hkl);
    println!("MyKeySwitch: найдено раскладок: {}", layouts.len());
    for (index, layout) in layouts.iter().enumerate() {
        let hotkey = config
            .hotkeys
            .get(&layout.klid)
            .map(hotkeys::format_hotkey)
            .unwrap_or_else(|| "—".to_string());
        println!(
            "{:>2}. klid={} effective={} hkl={:p} langid=0x{:04X} country={} name={} flag={} hotkey={}",
            index + 1,
            layout.klid,
            layout.effective_klid,
            layout.hkl,
            layout.langid,
            layout.country.as_deref().unwrap_or("?"),
            layout.name,
            layout.flag_file(),
            hotkey
        );
    }
    match current {
        Some(index) => println!(
            "Текущая: {} ({})",
            layouts[index].klid, layouts[index].name
        ),
        None => println!("Текущая: не определена (hkl={hkl:p})"),
    }
}

/// Windows "Text size" accessibility scaling is applied by WebView2 on top of
/// the DPI scale. The native Win32 layout only scales by DPI, so compensate the
/// extra WebView2 zoom to keep sizes and coordinates identical to native.
fn windows_text_scale() -> u32 {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Accessibility")
        .and_then(|key| key.get_value::<u32, _>("TextScaleFactor"))
        .unwrap_or(100)
        .clamp(100, 225)
}

fn saved_logical_client_size(width: Option<i32>, height: Option<i32>) -> (i32, i32) {
    let width = width.unwrap_or(760).clamp(760, 7680);
    let height = height.unwrap_or(620).clamp(620, 4320);
    (width, height)
}

/// Restore the saved logical client size, position and maximized state on the
/// native Tauri window before it is shown for the first time.
fn restore_window_geometry(window: &WebviewWindow, interface: &Interface) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = hwnd.0 as isize as HWND;
    unsafe {
        let dpi = win32::dpi_for_window(hwnd);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let min_client_width = win32::scale(760, dpi);
        let min_client_height = win32::scale(620, dpi);
        let (saved_width, saved_height) =
            saved_logical_client_size(interface.window_width, interface.window_height);
        let mut client_width = win32::scale(saved_width, dpi).max(min_client_width);
        let mut client_height = win32::scale(saved_height, dpi).max(min_client_height);
        let (mut width, mut height) = win32::adjust_window_size(
            style,
            ex_style,
            dpi,
            client_width,
            client_height,
        );
        let frame_width = (width - client_width).max(0);
        let frame_height = (height - client_height).max(0);
        let saved_position = match (interface.window_x, interface.window_y) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        };
        let work = match saved_position {
            Some((x, y)) => win32::work_area_for_window(x, y, width, height),
            None => win32::work_area(),
        };
        let (fitted_width, fitted_height) = win32::clamp_client_size_to_work_area(
            client_width,
            client_height,
            min_client_width,
            min_client_height,
            frame_width,
            frame_height,
            &work,
        );
        if fitted_width != client_width || fitted_height != client_height {
            client_width = fitted_width;
            client_height = fitted_height;
            let adjusted = win32::adjust_window_size(
                style,
                ex_style,
                dpi,
                client_width,
                client_height,
            );
            width = adjusted.0;
            height = adjusted.1;
        }
        let (x, y) = match saved_position {
            Some((x, y)) => win32::fit_window_to_nearest_monitor(x, y, width, height),
            None => {
                let default_x = work.left + ((work.right - work.left) - width) / 2;
                let default_y = work.top + ((work.bottom - work.top) - height) / 2;
                win32::clamp_window_origin(default_x, default_y, width, height, &work)
            }
        };
        SetWindowPos(
            hwnd,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        win32::set_window_icon(hwnd);
        theme::apply_window_theme(hwnd);
    }
}

fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            SUPPRESS_FOCUS_LOST.store(true, Ordering::SeqCst);
            let client = window.app_handle().state::<CoreClient>().inner().clone();
            // Do not block the UI thread; the core hides the window itself.
            std::thread::spawn(move || {
                let _ = client.call("hide_window", json!({}));
            });
        }
        tauri::WindowEvent::Focused(true) => {
            SUPPRESS_FOCUS_LOST.store(false, Ordering::SeqCst);
        }
        tauri::WindowEvent::Focused(false) => {
            if SUPPRESS_FOCUS_LOST.swap(false, Ordering::SeqCst) {
                return;
            }
            let client = window.app_handle().state::<CoreClient>().inner().clone();
            std::thread::spawn(move || {
                let _ = client.call("focus_lost", json!({}));
            });
        }
        _ => {}
    }
}

fn start(config: Config, autostart_mode: bool, mutex: Option<isize>) -> Result<(), String> {
    Builder::default()
        .setup(move |app| {
            let app_handle = app.handle().clone();
            let window = app_handle
                .get_webview_window("main")
                .ok_or_else(|| "главное окно не создано".to_string())?;
            let (client, init, _join) =
                core::spawn(app_handle.clone(), config.clone(), autostart_mode, mutex)?;
            restore_window_geometry(&window, &init.interface);
            let text_scale = windows_text_scale();
            if text_scale != 100 {
                let _ = window.set_zoom(100.0 / text_scale as f64);
            }
            let dark = theme::is_dark();
            let _ = window.set_theme(Some(if dark { Theme::Dark } else { Theme::Light }));
            app.manage(client.clone());
            if !autostart_mode {
                // Вызываем из отдельного потока: core запрашивает показ окна у
                // главного потока, который ещё не вошёл в цикл событий Tauri.
                std::thread::spawn(move || {
                    let _ = client.call("show_window", json!({}));
                });
            }
            Ok(())
        })
        .on_window_event(handle_window_event)
        .invoke_handler(tauri::generate_handler![request])
        .run(tauri::generate_context!())
        .map_err(|error| format!("ошибка запуска Tauri-приложения: {error}"))?;
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let autostart_mode = args.iter().any(|arg| arg == "--autostart");
    let list_layouts = args.iter().any(|arg| arg == "--list-layouts");

    unsafe {
        win32::init_dpi_awareness();
    }
    log::init();
    log::info(&format!(
        "args: {args:?}; exe: {}; autostart value: {:?}",
        std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "?".to_string()),
        autostart::current_value()
    ));
    log::info(&format!("autostart effective: {}", autostart::is_enabled()));
    log::info(&format!("history entries: {}", history::count()));

    if update::helper_requested(&args) {
        if let Err(error) = update::run_helper(&args) {
            log::error(&format!("update helper: {error:#}"));
        }
        return;
    }
    update::cleanup_stale();

    if list_layouts {
        print_layouts();
        return;
    }

    let mutex = create_single_instance_mutex();
    if let Some(handle) = mutex {
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            if !autostart_mode {
                notify_existing_instance();
            }
            return;
        }
    }

    let mut config = Config::load();
    theme::set_mode(config.interface.theme);
    let needs_config_save = config.new_install || config.migrated_from_v1;
    if needs_config_save {
        if let Err(error) = config.save() {
            log::error(&format!("initial config save failed: {error:#}"));
        }
    }
    if config.migrated_from_v1 {
        log::info("config migrated from v1: autocorrect disabled until enabled in settings");
    }

    let mutex_value = mutex.map(|handle| handle as isize);
    let result = start(config, autostart_mode, mutex_value);
    if let Err(error) = result {
        log::error(&format!("fatal: {error}"));
        log::info("---- MyKeySwitch stop ----");
        if let Some(handle) = mutex {
            unsafe { CloseHandle(handle) };
        }
        win32::fatal_error(&format!("MyKeySwitch не смог запуститься:\n\n{error}"));
        std::process::exit(1);
    }
}
