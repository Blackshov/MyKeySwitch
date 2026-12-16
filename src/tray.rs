use crate::win32;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, SetForegroundWindow,
    TrackPopupMenu, HICON, HMENU, MF_CHECKED, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_NULL,
};

pub const TRAY_ICON_ID: u32 = 1;
pub const MENU_SETTINGS: u32 = 1;
pub const MENU_AUTOSTART: u32 = 2;
pub const MENU_EXIT: u32 = 3;
pub const MENU_LAYOUT_BASE: u32 = 1000;

pub struct MenuLayout {
    pub name: String,
    pub hotkey: Option<String>,
    pub checked: bool,
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ICON_ID;
    data
}

pub fn add(hwnd: HWND, icon: HICON, tooltip: &str) -> bool {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = win32::WM_TRAY_CALLBACK;
    data.hIcon = icon;
    win32::fill_wide_buffer(&mut data.szTip, tooltip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 }
}

pub fn modify(hwnd: HWND, icon: HICON, tooltip: &str) -> bool {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON | NIF_TIP;
    data.hIcon = icon;
    win32::fill_wide_buffer(&mut data.szTip, tooltip);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
}

/// Show a Windows notification balloon through the existing tray icon.
pub fn balloon(hwnd: HWND, title: &str, text: &str, sound: bool) -> bool {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO | if sound { 0 } else { NIIF_NOSOUND };
    win32::fill_wide_buffer(&mut data.szInfoTitle, title);
    win32::fill_wide_buffer(&mut data.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
}

pub fn delete(hwnd: HWND) -> bool {
    let data = icon_data(hwnd);
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) != 0 }
}

fn append(menu: HMENU, flags: u32, id: u32, text: &str) {
    let wide = win32::to_wide(text);
    unsafe {
        AppendMenuW(menu, flags, id as usize, wide.as_ptr());
    }
}

pub fn show_menu(hwnd: HWND, layouts: &[MenuLayout], autostart: bool) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        append(menu, MF_STRING, MENU_SETTINGS, "Настройки…");
        append(menu, MF_SEPARATOR, 0, "");
        for (index, layout) in layouts.iter().enumerate() {
            let mut label = layout.name.clone();
            if let Some(hotkey) = &layout.hotkey {
                if !hotkey.is_empty() {
                    label.push('\t');
                    label.push_str(hotkey);
                }
            }
            let flags = MF_STRING | if layout.checked { MF_CHECKED } else { 0 };
            append(menu, flags, MENU_LAYOUT_BASE + index as u32, &label);
        }
        append(menu, MF_SEPARATOR, 0, "");
        let flags = MF_STRING | if autostart { MF_CHECKED } else { 0 };
        append(menu, flags, MENU_AUTOSTART, "Запускать при входе");
        append(menu, MF_SEPARATOR, 0, "");
        append(menu, MF_STRING, MENU_EXIT, "Выход");

        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if command <= 0 {
            0
        } else {
            command as u32
        }
    }
}
