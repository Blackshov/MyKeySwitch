//! Small floating "Отменить" button that appears next to the caret after a
//! correction. It never takes focus from the target application, so clicking
//! it does not move the caret or break the undo journal.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateRoundRectRgn, DrawTextW, EndPaint, GetMonitorInfoW,
    GetStockObject, InvalidateRect, MonitorFromPoint, SelectObject, SetBkMode, SetTextColor,
    SetWindowRgn, DEFAULT_GUI_FONT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetCursorPos, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, LoadCursorW,
    PostMessageW, RegisterClassExW, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW,
    GUITHREADINFO, HTCLIENT, IDC_HAND, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT,
    WM_SETCURSOR, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::theme;
use crate::win32;

const CLASS_NAME: &str = "MyKeySwitch.UndoButton";
const BUTTON_TEXT: &str = "Отменить";
const BORDER: i32 = 1;
const BUTTON_WIDTH: i32 = 104;
const BUTTON_HEIGHT: i32 = 30;
const BUTTON_MIN_WIDTH: i32 = 60;
const BUTTON_MIN_HEIGHT: i32 = 20;
const BUTTON_MARGIN: i32 = 6;
const BUTTON_RADIUS: i32 = 8;
const BUTTON_FONT_SIZE: f32 = 9.0;

static BUTTON: AtomicIsize = AtomicIsize::new(0);
static HIDDEN: AtomicIsize = AtomicIsize::new(0);
static FOREGROUND: AtomicIsize = AtomicIsize::new(0);
static REGISTERED: AtomicIsize = AtomicIsize::new(0);
static FONT: AtomicIsize = AtomicIsize::new(0);
static FONT_DPI: AtomicU32 = AtomicU32::new(0);

fn scaled_size(dpi: u32) -> (i32, i32) {
    let dpi = dpi.max(96);
    (
        win32::scale(BUTTON_WIDTH, dpi).max(BUTTON_MIN_WIDTH),
        win32::scale(BUTTON_HEIGHT, dpi).max(BUTTON_MIN_HEIGHT),
    )
}

fn clamp_origin(
    caret_x: i32,
    caret_top: i32,
    caret_bottom: i32,
    width: i32,
    height: i32,
    dpi: u32,
    work: &RECT,
) -> (i32, i32) {
    let dpi = dpi.max(96);
    let mut x = caret_x;
    let mut y = caret_bottom + win32::scale(BUTTON_MARGIN, dpi);
    if x + width > work.right {
        x = work.right - width;
    }
    if x < work.left {
        x = work.left;
    }
    if y + height > work.bottom {
        y = caret_top - height - win32::scale(BUTTON_MARGIN, dpi);
    }
    if y < work.top {
        y = work.top;
    }
    if y + height > work.bottom {
        y = work.bottom - height;
    }
    (x, y)
}

fn monitor_dpi(monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR, fallback: u32) -> u32 {
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    unsafe {
        if !monitor.is_null()
            && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) >= 0
            && dpi_x >= 96
        {
            return dpi_x;
        }
    }
    fallback.max(96)
}

fn button_font(dpi: u32) -> HGDIOBJ {
    let dpi = dpi.max(96);
    let current = FONT.load(Ordering::Relaxed);
    if current != 0 && FONT_DPI.load(Ordering::Relaxed) == dpi {
        return current as HGDIOBJ;
    }
    let created =
        unsafe { win32::create_font(BUTTON_FONT_SIZE, win32::normal_weight(), dpi, "Segoe UI") };
    if created.is_null() {
        return unsafe { GetStockObject(DEFAULT_GUI_FONT) };
    }
    let created = created as HGDIOBJ;
    let old = FONT.swap(created as isize, Ordering::Relaxed);
    FONT_DPI.store(dpi, Ordering::Relaxed);
    if old != 0 && old != created as isize {
        unsafe {
            win32::delete_object(old as HGDIOBJ);
        }
    }
    created
}

pub fn show(hidden: HWND, fallback_dpi: u32) {
    HIDDEN.store(hidden as isize, Ordering::Relaxed);
    let hwnd = ensure_window();
    if hwnd.is_null() {
        return;
    }
    let (caret_x, caret_top, caret_bottom, foreground) = caret_anchor();
    let anchor = POINT {
        x: caret_x,
        y: caret_bottom,
    };
    let monitor = unsafe { MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST) };
    let dpi = monitor_dpi(monitor, fallback_dpi);
    let (width, height) = scaled_size(dpi);
    let (x, y) = match monitor_work(monitor) {
        Some(work) => clamp_origin(caret_x, caret_top, caret_bottom, width, height, dpi, &work),
        None => (caret_x, caret_bottom + win32::scale(BUTTON_MARGIN, dpi)),
    };
    FOREGROUND.store(foreground as isize, Ordering::Relaxed);
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let radius = win32::scale(BUTTON_RADIUS, dpi);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
            win32::delete_object(region as HGDIOBJ);
        }
        let _ = button_font(dpi);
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

pub fn shutdown() {
    hide();
    let old = FONT.swap(0, Ordering::Relaxed);
    FONT_DPI.store(0, Ordering::Relaxed);
    if old != 0 {
        unsafe {
            win32::delete_object(old as HGDIOBJ);
        }
    }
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

fn caret_anchor() -> (i32, i32, i32, HWND) {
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
    (caret_x, caret_top, caret_bottom, foreground)
}

fn monitor_work(monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> Option<RECT> {
    let mut monitor_info: MONITORINFO = unsafe { std::mem::zeroed() };
    monitor_info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if !monitor.is_null()
        && unsafe { GetMonitorInfoW(monitor, &mut monitor_info) } != 0
        && monitor_info.rcWork.right > monitor_info.rcWork.left
        && monitor_info.rcWork.bottom > monitor_info.rcWork.top
    {
        Some(monitor_info.rcWork)
    } else {
        None
    }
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
        let dpi = dpi_for(hwnd);
        theme::round_rect(
            hdc,
            &client,
            win32::scale(BUTTON_RADIUS, dpi),
            theme::accent(),
            theme::accent_light(),
        );
        let text = win32::to_wide(BUTTON_TEXT);
        let font = button_font(dpi);
        let old = if font.is_null() {
            null_mut()
        } else {
            SelectObject(hdc, font)
        };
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
        if !old.is_null() {
            SelectObject(hdc, old);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_size_follows_monitor_dpi() {
        assert_eq!(scaled_size(96), (104, 30));
        assert_eq!(scaled_size(120), (130, 37));
        assert_eq!(scaled_size(144), (156, 45));
        assert_eq!(scaled_size(192), (208, 60));
    }

    #[test]
    fn clamp_origin_keeps_button_inside_work_area() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(clamp_origin(500, 500, 520, 104, 30, 96, &work), (500, 526));
        assert_eq!(
            clamp_origin(1900, 100, 120, 104, 30, 96, &work),
            (1816, 126)
        );
        assert_eq!(
            clamp_origin(500, 1020, 1030, 104, 30, 96, &work),
            (500, 984)
        );
        assert_eq!(clamp_origin(-50, 500, 520, 104, 30, 96, &work), (0, 526));
    }

    #[test]
    fn show_sizes_the_existing_window() {
        unsafe {
            win32::init_dpi_awareness();
        }
        show(null_mut(), 96);
        let hwnd = BUTTON.load(Ordering::Relaxed) as HWND;
        assert!(!hwnd.is_null());
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        assert_ne!(unsafe { GetWindowRect(hwnd, &mut rect) }, 0);
        let dpi = dpi_for(hwnd);
        let (width, height) = scaled_size(dpi);
        assert_eq!(rect.right - rect.left, width);
        assert_eq!(rect.bottom - rect.top, height);
        shutdown();
    }
}
