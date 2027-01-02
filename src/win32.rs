use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GetLastError, FILETIME, HWND, RECT, SYSTEMTIME};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, DrawTextW, GetMonitorInfoW, InvalidateRect, MonitorFromRect,
    SetBkMode, SetTextColor, DEFAULT_CHARSET, DT_CALCRECT, DT_NOPREFIX, DT_SINGLELINE, FW_NORMAL,
    FW_SEMIBOLD, HBRUSH, HDC, HFONT, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST, TRANSPARENT,
};
use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Time::FileTimeToSystemTime;
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

use windows_sys::Win32::UI::WindowsAndMessaging::{
    LoadCursorW, LoadIconW, MessageBoxW, RegisterClassW, SendMessageW, SystemParametersInfoW,
    CS_HREDRAW, CS_VREDRAW, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, SPI_GETWORKAREA,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_SETICON, WNDCLASSW, WNDPROC,
};

pub const MB_ICONERROR: u32 = 0x10;
pub const SW_HIDE: i32 = 0;
pub const SW_SHOW: i32 = 5;
pub const SW_SHOWMAXIMIZED: i32 = 3;
pub const SW_RESTORE: i32 = 9;

pub const WM_TRAY_CALLBACK: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1;
pub const WM_SHOW_SETTINGS: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 2;
pub const WM_CAPTURE_DONE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 3;
pub const WM_AUTOCORRECT_STATE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 4;
pub const WM_AUTOCORRECT_NOTICE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 5;
pub const WM_AUTOCORRECT_TOGGLE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 6;
pub const WM_SELECTION_ACTION: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 7;
pub const WM_UNDO_BUTTON: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 8;

pub const SELECTION_LAYOUT: usize = 1;
pub const SELECTION_CASE: usize = 2;
pub const SELECTION_TRANSLIT: usize = 3;

pub fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn fill_wide_buffer(buffer: &mut [u16], text: &str) {
    if buffer.is_empty() {
        return;
    }
    let mut index = 0;
    for unit in text.encode_utf16() {
        if index + 1 >= buffer.len() {
            break;
        }
        buffer[index] = unit;
        index += 1;
    }
    buffer[index] = 0;
}

pub fn last_error_code() -> u32 {
    unsafe { GetLastError() }
}

pub fn error_text(code: u32) -> String {
    if code == 0 {
        return "неизвестная ошибка".to_string();
    }
    let text = std::io::Error::from_raw_os_error(code as i32).to_string();
    format!("{text} (код {code})")
}

pub fn last_error_text() -> String {
    error_text(last_error_code())
}

pub unsafe fn hinstance() -> windows_sys::Win32::Foundation::HINSTANCE {
    GetModuleHandleW(null()) as _
}

pub unsafe fn register_class(name: &str, proc: WNDPROC, background: HBRUSH) -> anyhow::Result<()> {
    let class_name = to_wide(name);
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance(),
        hIcon: null::<c_void>() as HICON,
        hCursor: LoadCursorW(null::<c_void>() as _, IDC_ARROW),
        hbrBackground: background,
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
    };
    let atom = RegisterClassW(&wc);
    if atom == 0 {
        let code = last_error_code();
        if code != windows_sys::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS {
            return Err(anyhow::anyhow!(
                "RegisterClassW({name}) failed: {}",
                error_text(code)
            ));
        }
    }
    Ok(())
}

pub unsafe fn create_font(size_pt: f32, weight: u32, dpi: u32, face: &str) -> HFONT {
    let dpi = dpi.max(96);
    let height = -((size_pt * dpi as f32 / 72.0).round() as i32);
    let face = to_wide(face);
    CreateFontW(
        height,
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        5, // CLEARTYPE_QUALITY
        0,
        face.as_ptr(),
    )
}

pub unsafe fn delete_object(object: *mut c_void) {
    if !object.is_null() {
        DeleteObject(object as HGDIOBJ);
    }
}

pub unsafe fn draw_text(hdc: HDC, text: &str, mut rect: RECT, flags: u32, font: HFONT, color: u32) {
    let old_font = if font.is_null() {
        std::ptr::null_mut()
    } else {
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, font as HGDIOBJ)
    };
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color);
    let wide = to_wide(text);
    DrawTextW(hdc, wide.as_ptr(), -1, &mut rect, flags);
    if !old_font.is_null() {
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_font);
    }
}

/// Measure a single line of text with the same font used for drawing. Does not
/// paint anything; `DT_CALCRECT` only updates the supplied rectangle.
pub unsafe fn measure_text(hdc: HDC, text: &str, font: HFONT) -> (i32, i32) {
    let old_font = if font.is_null() {
        std::ptr::null_mut()
    } else {
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, font as HGDIOBJ)
    };
    let wide = to_wide(text);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    DrawTextW(
        hdc,
        wide.as_ptr(),
        -1,
        &mut rect,
        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
    );
    if !old_font.is_null() {
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_font);
    }
    (rect.right - rect.left, rect.bottom - rect.top)
}

pub fn scale(value: i32, dpi: u32) -> i32 {
    ((value as i64 * dpi.max(96) as i64) / 96) as i32
}

pub unsafe fn dpi_for_window(hwnd: HWND) -> u32 {
    let dpi = GetDpiForWindow(hwnd);
    if dpi == 0 {
        GetDpiForSystem().max(96)
    } else {
        dpi
    }
}

pub fn system_dpi() -> u32 {
    unsafe { GetDpiForSystem().max(96) }
}

pub unsafe fn init_dpi_awareness() {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
}

pub unsafe fn adjust_window_size(
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dpi: u32,
    client_width: i32,
    client_height: i32,
) -> (i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: client_width,
        bottom: client_height,
    };
    AdjustWindowRectExForDpi(&mut rect, style, 0, ex_style, dpi);
    (rect.right - rect.left, rect.bottom - rect.top)
}

/// Clamp a window rectangle to a work area. If the window is larger than the
/// work area it is pinned to the top-left corner instead of overflowing.
pub fn clamp_window_origin(x: i32, y: i32, width: i32, height: i32, work: &RECT) -> (i32, i32) {
    let max_x = (work.right - width).max(work.left);
    let max_y = (work.bottom - height).max(work.top);
    (x.clamp(work.left, max_x), y.clamp(work.top, max_y))
}

/// Work area of the monitor nearest to the given window rectangle.
pub unsafe fn work_area_for_window(x: i32, y: i32, width: i32, height: i32) -> RECT {
    let rect = RECT {
        left: x,
        top: y,
        right: x.saturating_add(width),
        bottom: y.saturating_add(height),
    };
    let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0 {
        info.rcWork
    } else {
        work_area()
    }
}

pub unsafe fn fit_window_to_nearest_monitor(x: i32, y: i32, width: i32, height: i32) -> (i32, i32) {
    let work = work_area_for_window(x, y, width, height);
    clamp_window_origin(x, y, width, height, &work)
}

/// Clamp a client size so the outer window fits the work area without going
/// below the configured minimum. When the work area is too small even for the
/// minimum, the minimum wins so the layout stays usable and the window only
/// overflows the screen rather than clipping its controls.
pub fn clamp_client_size_to_work_area(
    client_width: i32,
    client_height: i32,
    min_client_width: i32,
    min_client_height: i32,
    frame_width: i32,
    frame_height: i32,
    work: &RECT,
) -> (i32, i32) {
    let max_client_width = (work.right - work.left - frame_width).max(min_client_width);
    let max_client_height = (work.bottom - work.top - frame_height).max(min_client_height);
    (
        client_width.clamp(min_client_width, max_client_width),
        client_height.clamp(min_client_height, max_client_height),
    )
}

/// Convert a Unix timestamp in milliseconds to local time for backup labels.
pub fn format_local_timestamp(stamp_ms: u64) -> String {
    let ticks = stamp_ms
        .saturating_add(11_644_473_600_000)
        .saturating_mul(10_000);
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut local: FILETIME = unsafe { std::mem::zeroed() };
    let mut system: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let converted = unsafe {
        FileTimeToLocalFileTime(&utc, &mut local) != 0
            && FileTimeToSystemTime(&local, &mut system) != 0
    };
    if !converted {
        return format!("{stamp_ms}");
    }
    format!(
        "{:02}.{:02}.{:04} {:02}:{:02}:{:02}",
        system.wDay, system.wMonth, system.wYear, system.wHour, system.wMinute, system.wSecond
    )
}

pub unsafe fn work_area() -> RECT {
    let mut rect: RECT = std::mem::zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect as *mut RECT as *mut c_void, 0);
    if rect.right <= rect.left || rect.bottom <= rect.top {
        rect.left = 0;
        rect.top = 0;
        rect.right = 1280;
        rect.bottom = 800;
    }
    rect
}

#[allow(clippy::manual_dangling_ptr)] // MAKEINTRESOURCEW(1)
pub unsafe fn set_window_icon(hwnd: HWND) {
    let icon = LoadIconW(hinstance(), 1 as *const u16);
    if !icon.is_null() {
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
    }
}

pub unsafe fn show_error(parent: HWND, message: &str) {
    let text = to_wide(message);
    let caption = to_wide("MyKeySwitch");
    MessageBoxW(parent, text.as_ptr(), caption.as_ptr(), MB_ICONERROR);
}

pub unsafe fn invalidate(hwnd: HWND) {
    InvalidateRect(hwnd, null(), 0);
}

pub fn semibold_weight() -> u32 {
    FW_SEMIBOLD
}

pub fn normal_weight() -> u32 {
    FW_NORMAL
}

pub fn fatal_error(message: &str) {
    unsafe {
        show_error(null_mut(), message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_window_origin_keeps_visible_on_current_work_area() {
        let primary = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(clamp_window_origin(100, 80, 800, 650, &primary), (100, 80));
        assert_eq!(
            clamp_window_origin(1800, 900, 800, 650, &primary),
            (1120, 390)
        );
        assert_eq!(clamp_window_origin(-500, -200, 800, 650, &primary), (0, 0));

        let left_monitor = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        assert_eq!(
            clamp_window_origin(-1800, 50, 800, 650, &left_monitor),
            (-1800, 50)
        );
    }

    #[test]
    fn clamp_window_origin_pins_oversized_windows_to_work_corner() {
        let small = RECT {
            left: 10,
            top: 20,
            right: 510,
            bottom: 420,
        };
        assert_eq!(clamp_window_origin(300, 250, 800, 650, &small), (10, 20));
    }

    #[test]
    fn clamp_client_size_fits_work_area_but_keeps_minimum() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let frame = (16, 39);
        assert_eq!(
            clamp_client_size_to_work_area(900, 700, 760, 620, frame.0, frame.1, &work),
            (900, 700)
        );
        assert_eq!(
            clamp_client_size_to_work_area(4000, 3000, 760, 620, frame.0, frame.1, &work),
            (1904, 1001)
        );
        assert_eq!(
            clamp_client_size_to_work_area(300, 200, 760, 620, frame.0, frame.1, &work),
            (760, 620)
        );

        let tiny = RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 480,
        };
        assert_eq!(
            clamp_client_size_to_work_area(900, 700, 760, 620, frame.0, frame.1, &tiny),
            (760, 620)
        );
    }

    #[test]
    fn backup_timestamp_label_is_formatted() {
        let label = format_local_timestamp(1_700_000_000_000);
        assert_eq!(label.len(), 19);
        assert_eq!(&label[2..3], ".");
        assert_eq!(&label[10..11], " ");
        assert_eq!(&label[13..14], ":");
    }
}
