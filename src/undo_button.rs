//! Small floating "Отменить" button that appears next to the caret after a
//! correction. It never takes focus from the target application, so clicking
//! it does not move the caret or break the undo journal.

use std::sync::atomic::{AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateRoundRectRgn, DrawTextW, EndPaint, GetMonitorInfoW,
    GetStockObject, InvalidateRect, MonitorFromPoint, SelectObject, SetBkMode, SetTextColor,
    SetWindowRgn, DEFAULT_GUI_FONT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetCursorPos, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, LoadCursorW,
    PostMessageW, RegisterClassExW, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW,
    GUITHREADINFO, HTCLIENT, IDC_HAND, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NCHITTEST,
    WM_PAINT, WM_SETCURSOR, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::theme;
use crate::win32;

const CLASS_NAME: &str = "MyKeySwitch.UndoButton";
const BUTTON_TEXT: &str = "Отменить";
const BORDER: i32 = 1;

static BUTTON: AtomicIsize = AtomicIsize::new(0);
static HIDDEN: AtomicIsize = AtomicIsize::new(0);
static FOREGROUND: AtomicIsize = AtomicIsize::new(0);
static REGISTERED: AtomicIsize = AtomicIsize::new(0);

pub fn show(hidden: HWND, dpi: u32) {
    HIDDEN.store(hidden as isize, Ordering::Relaxed);
    let hwnd = ensure_window();
    if hwnd.is_null() {
        return;
    }
    let width = win32::scale(104, dpi).max(60);
    let height = win32::scale(30, dpi).max(20);
    let (x, y, foreground) = position(dpi, width, height);
    FOREGROUND.store(foreground as isize, Ordering::Relaxed);
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
        );
        let region = CreateRoundRectRgn(
            0,
            0,
            width + 1,
            height + 1,
            win32::scale(8, dpi),
            win32::scale(8, dpi),
        );
        if !region.is_null() {
            SetWindowRgn(hwnd, region, 1);
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

pub fn hide() {
    let hwnd = BUTTON.load(Ordering::Relaxed) as HWND;
    if !hwnd.is_null() && unsafe { IsWindowVisible(hwnd) } != 0 {
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
    FOREGROUND.store(0, Ordering::Relaxed);
}

pub fn visible() -> bool {
    let hwnd = BUTTON.load(Ordering::Relaxed) as HWND;
    !hwnd.is_null() && unsafe { IsWindowVisible(hwnd) } != 0
}

/// True when the foreground window is still the one the button was shown for.
pub fn foreground_matches() -> bool {
    let expected = FOREGROUND.load(Ordering::Relaxed) as HWND;
    !expected.is_null() && unsafe { GetForegroundWindow() } == expected
}

/// Check whether the cursor hovers the button. The low-level mouse hook uses
/// this to avoid clearing the undo journal when the button itself is clicked.
pub fn cursor_inside() -> bool {
    let hwnd = BUTTON.load(Ordering::Relaxed) as HWND;
    if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) } == 0 {
        return false;
    }
    let mut point = POINT { x: 0, y: 0 };
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if GetCursorPos(&mut point) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }
    }
    point.x >= rect.left && point.x < rect.right && point.y >= rect.top && point.y < rect.bottom
}

fn ensure_window() -> HWND {
    let existing = BUTTON.load(Ordering::Relaxed) as HWND;
    if !existing.is_null() {
        return existing;
    }
    unsafe {
        if REGISTERED.swap(1, Ordering::Relaxed) == 0 {
            let class_name = win32::to_wide(CLASS_NAME);
            let cursor = LoadCursorW(std::ptr::null_mut(), IDC_HAND);
            let window_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: win32::hinstance(),
                hIcon: std::ptr::null_mut(),
                hCursor: cursor,
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&window_class);
        }
        let class_name = win32::to_wide(CLASS_NAME);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            100,
            30,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            win32::hinstance(),
            std::ptr::null(),
        );
        BUTTON.store(hwnd as isize, Ordering::Relaxed);
        hwnd
    }
}

fn position(dpi: u32, width: i32, height: i32) -> (i32, i32, HWND) {
    let mut caret_x = 0;
    let mut caret_top = 0;
    let mut caret_bottom = 0;
    let foreground = unsafe { GetForegroundWindow() };
    let mut found = false;

    if !foreground.is_null() {
        let thread = unsafe { GetWindowThreadProcessId(foreground, std::ptr::null_mut()) };
        if thread != 0 {
            let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if unsafe { GetGUIThreadInfo(thread, &mut info) } != 0 && !info.hwndCaret.is_null() {
                let mut point = POINT {
                    x: info.rcCaret.left,
                    y: info.rcCaret.bottom,
                };
                if unsafe { ClientToScreen(info.hwndCaret, &mut point) } != 0 {
                    caret_x = point.x;
                    caret_bottom = point.y;
                    caret_top = caret_bottom - (info.rcCaret.bottom - info.rcCaret.top).max(1);
                    found = true;
                }
            }
        }
    }

    if !found {
        let mut point = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut point) } != 0 {
            caret_x = point.x;
            caret_top = point.y;
            caret_bottom = point.y;
        }
    }

    let mut x = caret_x;
    let mut y = caret_bottom + win32::scale(6, dpi);
    let anchor = POINT {
        x: caret_x,
        y: caret_bottom,
    };
    let monitor = unsafe { MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST) };
    let mut monitor_info: MONITORINFO = unsafe { std::mem::zeroed() };
    monitor_info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if !monitor.is_null() && unsafe { GetMonitorInfoW(monitor, &mut monitor_info) } != 0 {
        let work = monitor_info.rcWork;
        if x + width > work.right {
            x = work.right - width;
        }
        if x < work.left {
            x = work.left;
        }
        if y + height > work.bottom {
            y = caret_top - height - win32::scale(6, dpi);
        }
        if y < work.top {
            y = work.top;
        }
        if y + height > work.bottom {
            y = work.bottom - height;
        }
    }
    (x, y, foreground)
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_NCHITTEST => HTCLIENT as LRESULT,
        WM_SETCURSOR => {
            let cursor = LoadCursorW(std::ptr::null_mut(), IDC_HAND);
            windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(cursor);
            1
        }
        WM_LBUTTONUP => {
            let hidden = HIDDEN.load(Ordering::Relaxed) as HWND;
            hide();
            if !hidden.is_null() {
                PostMessageW(hidden, win32::WM_UNDO_BUTTON, 0, 0);
            }
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam) as LRESULT,
    }
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetClientRect(hwnd, &mut client);
        theme::round_rect(
            hdc,
            &client,
            win32::scale(8, dpi_for(hwnd)),
            theme::accent(),
            theme::accent_light(),
        );
        let text = win32::to_wide(BUTTON_TEXT);
        let font = GetStockObject(DEFAULT_GUI_FONT);
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, theme::accent_text());
        let mut rect = client;
        rect.left += BORDER;
        rect.top += BORDER;
        rect.right -= BORDER;
        rect.bottom -= BORDER;
        DrawTextW(
            hdc,
            text.as_ptr(),
            -1,
            &mut rect,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
        SelectObject(hdc, old);
        EndPaint(hwnd, &ps);
    }
}

fn dpi_for(hwnd: HWND) -> u32 {
    let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd) };
    if dpi == 0 {
        96
    } else {
        dpi
    }
}
