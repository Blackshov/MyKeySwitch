use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, Ellipse, FillRect, FrameRect, Polyline, RoundRect,
    SelectObject, HBRUSH, HDC, HGDIOBJ, PS_SOLID,
};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use crate::config::ThemeMode;

#[derive(Clone, Copy)]
struct Palette {
    window_bg: u32,
    surface: u32,
    border: u32,
    border_soft: u32,
    text: u32,
    text_muted: u32,
    text_dim: u32,
    text_disabled: u32,
    accent: u32,
    accent_light: u32,
    accent_muted: u32,
    accent_text: u32,
    error: u32,
    error_on_accent: u32,
    button_bg: u32,
    button_pressed: u32,
    button_border: u32,
    check_bg: u32,
    toggle_on: u32,
    toggle_thumb_on: u32,
    toggle_border_off: u32,
    toggle_thumb_off: u32,
    row_line: u32,
}

const DARK: Palette = Palette {
    window_bg: rgb(22, 24, 28),
    surface: rgb(29, 32, 38),
    border: rgb(51, 57, 67),
    border_soft: rgb(42, 47, 55),
    text: rgb(233, 236, 240),
    text_muted: rgb(154, 162, 173),
    text_dim: rgb(126, 134, 145),
    text_disabled: rgb(103, 111, 122),
    accent: rgb(56, 110, 235),
    accent_light: rgb(138, 181, 255),
    accent_muted: rgb(215, 228, 255),
    accent_text: rgb(255, 255, 255),
    error: rgb(255, 123, 114),
    error_on_accent: rgb(255, 219, 215),
    button_bg: rgb(38, 42, 50),
    button_pressed: rgb(30, 34, 41),
    button_border: rgb(63, 70, 83),
    check_bg: rgb(26, 29, 35),
    toggle_on: rgb(96, 205, 255),
    toggle_thumb_on: rgb(8, 11, 15),
    toggle_border_off: rgb(165, 166, 168),
    toggle_thumb_off: rgb(207, 208, 209),
    row_line: rgb(39, 44, 51),
};

const LIGHT: Palette = Palette {
    window_bg: rgb(246, 247, 249),
    surface: rgb(255, 255, 255),
    border: rgb(205, 210, 218),
    border_soft: rgb(226, 230, 236),
    text: rgb(31, 35, 42),
    text_muted: rgb(96, 106, 120),
    text_dim: rgb(122, 132, 146),
    text_disabled: rgb(162, 170, 181),
    accent: rgb(37, 99, 235),
    accent_light: rgb(29, 78, 216),
    accent_muted: rgb(219, 234, 254),
    accent_text: rgb(255, 255, 255),
    error: rgb(190, 38, 38),
    error_on_accent: rgb(255, 228, 226),
    button_bg: rgb(255, 255, 255),
    button_pressed: rgb(238, 241, 245),
    button_border: rgb(197, 203, 212),
    check_bg: rgb(255, 255, 255),
    toggle_on: rgb(0, 95, 184),
    toggle_thumb_on: rgb(255, 255, 255),
    toggle_border_off: rgb(102, 102, 102),
    toggle_thumb_off: rgb(102, 102, 102),
    row_line: rgb(236, 239, 243),
};

pub const fn rgb(red: u8, green: u8, blue: u8) -> u32 {
    (red as u32) | ((green as u32) << 8) | ((blue as u32) << 16)
}

static DARK_ACTIVE: AtomicBool = AtomicBool::new(true);
static WINDOW_BRUSH: OnceLock<Mutex<(u32, usize)>> = OnceLock::new();
static SURFACE_BRUSH: OnceLock<Mutex<(u32, usize)>> = OnceLock::new();
static INPUT_BRUSH: OnceLock<Mutex<(u32, usize)>> = OnceLock::new();

fn palette() -> &'static Palette {
    if DARK_ACTIVE.load(Ordering::Relaxed) {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn is_dark() -> bool {
    DARK_ACTIVE.load(Ordering::Relaxed)
}

pub fn set_mode(mode: ThemeMode) {
    let dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => system_uses_dark(),
    };
    DARK_ACTIVE.store(dark, Ordering::Relaxed);
    // Force cached brushes to be recreated for the new palette.
    for slot in [&WINDOW_BRUSH, &SURFACE_BRUSH, &INPUT_BRUSH] {
        if let Some(cache) = slot.get() {
            if let Ok(mut cache) = cache.lock() {
                cache.0 = u32::MAX;
            }
        }
    }
}

pub fn window_bg() -> u32 {
    palette().window_bg
}
pub fn surface() -> u32 {
    palette().surface
}
pub fn border() -> u32 {
    palette().border
}
pub fn border_soft() -> u32 {
    palette().border_soft
}
pub fn text() -> u32 {
    palette().text
}
pub fn text_muted() -> u32 {
    palette().text_muted
}
pub fn text_dim() -> u32 {
    palette().text_dim
}
pub fn text_disabled() -> u32 {
    palette().text_disabled
}
pub fn accent() -> u32 {
    palette().accent
}
pub fn accent_light() -> u32 {
    palette().accent_light
}
pub fn accent_muted() -> u32 {
    palette().accent_muted
}
pub fn accent_text() -> u32 {
    palette().accent_text
}
pub fn error() -> u32 {
    palette().error
}
pub fn error_on_accent() -> u32 {
    palette().error_on_accent
}
pub fn button_bg() -> u32 {
    palette().button_bg
}
pub fn button_pressed() -> u32 {
    palette().button_pressed
}
pub fn button_border() -> u32 {
    palette().button_border
}
pub fn check_bg() -> u32 {
    palette().check_bg
}
pub fn toggle_on() -> u32 {
    palette().toggle_on
}
pub fn toggle_thumb_on() -> u32 {
    palette().toggle_thumb_on
}
pub fn toggle_border_off() -> u32 {
    palette().toggle_border_off
}
pub fn toggle_thumb_off() -> u32 {
    palette().toggle_thumb_off
}
pub fn row_line() -> u32 {
    palette().row_line
}

fn system_uses_dark() -> bool {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    match key.and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme")) {
        Ok(light) => light == 0,
        Err(_) => true,
    }
}

pub fn window_brush() -> HBRUSH {
    cached_brush(&WINDOW_BRUSH, window_bg())
}

pub fn surface_brush() -> HBRUSH {
    cached_brush(&SURFACE_BRUSH, surface())
}

pub fn input_brush() -> HBRUSH {
    cached_brush(&INPUT_BRUSH, surface())
}

fn cached_brush(cell: &'static OnceLock<Mutex<(u32, usize)>>, color: u32) -> HBRUSH {
    let cache = cell.get_or_init(|| Mutex::new((u32::MAX, 0)));
    let mut cache = cache.lock().expect("theme brush cache");
    if cache.0 != color || cache.1 == 0 {
        let brush = unsafe { CreateSolidBrush(color) };
        if cache.1 != 0 {
            unsafe {
                DeleteObject(cache.1 as HGDIOBJ);
            }
        }
        cache.0 = color;
        cache.1 = brush as usize;
    }
    cache.1 as HBRUSH
}

pub unsafe fn apply_window_theme(hwnd: HWND) {
    let enabled: u32 = if is_dark() { 1 } else { 0 };
    let result = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &enabled as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );
    if result < 0 {
        // Windows 10 build 1809..20H2 uses attribute 19 instead of 20.
        const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE_OLD,
            &enabled as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    let caption = window_bg();
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_CAPTION_COLOR as u32,
        &caption as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );

    let text = text();
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TEXT_COLOR as u32,
        &text as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );

    let border = border_soft();
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR as u32,
        &border as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );
}

pub unsafe fn fill(hdc: HDC, rect: &RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    if !brush.is_null() {
        FillRect(hdc, rect, brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

pub unsafe fn frame(hdc: HDC, rect: &RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    if !brush.is_null() {
        FrameRect(hdc, rect, brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

pub unsafe fn round_rect(hdc: HDC, rect: &RECT, radius: i32, fill_color: u32, border_color: u32) {
    let brush = CreateSolidBrush(fill_color);
    let pen = CreatePen(PS_SOLID, 1, border_color);
    if brush.is_null() || pen.is_null() {
        if !brush.is_null() {
            DeleteObject(brush as HGDIOBJ);
        }
        if !pen.is_null() {
            DeleteObject(pen as HGDIOBJ);
        }
        return;
    }
    let old_brush = SelectObject(hdc, brush as HGDIOBJ);
    let old_pen = SelectObject(hdc, pen as HGDIOBJ);
    RoundRect(
        hdc,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        radius,
        radius,
    );
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pen as HGDIOBJ);
    DeleteObject(brush as HGDIOBJ);
}

pub unsafe fn ellipse(hdc: HDC, rect: &RECT, fill_color: u32, border_color: u32) {
    let brush = CreateSolidBrush(fill_color);
    let pen = CreatePen(PS_SOLID, 1, border_color);
    if brush.is_null() || pen.is_null() {
        if !brush.is_null() {
            DeleteObject(brush as HGDIOBJ);
        }
        if !pen.is_null() {
            DeleteObject(pen as HGDIOBJ);
        }
        return;
    }
    let old_brush = SelectObject(hdc, brush as HGDIOBJ);
    let old_pen = SelectObject(hdc, pen as HGDIOBJ);
    Ellipse(hdc, rect.left, rect.top, rect.right, rect.bottom);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pen as HGDIOBJ);
    DeleteObject(brush as HGDIOBJ);
}

pub unsafe fn checkmark(hdc: HDC, center_x: i32, center_y: i32, size: i32, color: u32) {
    let pen = CreatePen(PS_SOLID, (size / 5).max(2), color);
    if pen.is_null() {
        return;
    }
    let old_pen = SelectObject(hdc, pen as HGDIOBJ);
    let points = [
        POINT {
            x: center_x - size / 3,
            y: center_y,
        },
        POINT {
            x: center_x - size / 10,
            y: center_y + size / 4,
        },
        POINT {
            x: center_x + size / 3,
            y: center_y - size / 3,
        },
    ];
    Polyline(hdc, points.as_ptr(), points.len() as i32);
    SelectObject(hdc, old_pen);
    DeleteObject(pen as HGDIOBJ);
}
