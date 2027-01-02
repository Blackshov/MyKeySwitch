use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, Ellipse, FillRect, GetStockObject, Polyline,
    RoundRect, SelectObject, HBRUSH, HDC, HGDIOBJ, HOLLOW_BRUSH, PS_SOLID,
};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use crate::config::ThemeMode;

const DWMWCP_ROUND: u32 = 2;

#[derive(Clone, Copy)]
struct Palette {
    window_bg: u32,
    surface: u32,
    surface_hover: u32,
    surface_pressed: u32,
    surface_alt: u32,
    border: u32,
    border_soft: u32,
    border_strong: u32,
    text: u32,
    text_muted: u32,
    text_dim: u32,
    text_disabled: u32,
    accent: u32,
    accent_hover: u32,
    accent_pressed: u32,
    accent_light: u32,
    accent_soft: u32,
    accent_soft_border: u32,
    accent_text: u32,
    error: u32,
    error_soft: u32,
    error_hover: u32,
    error_pressed: u32,
    error_border: u32,
    button_bg: u32,
    button_hover: u32,
    button_pressed: u32,
    button_border: u32,
    check_bg: u32,
    input_bg: u32,
    toggle_on: u32,
    toggle_thumb_on: u32,
    toggle_off_bg: u32,
    toggle_border_off: u32,
    toggle_thumb_off: u32,
    row_line: u32,
    selection_bg: u32,
    selection_border: u32,
    selection_text: u32,
    chip_bg: u32,
    chip_border: u32,
}

const DARK: Palette = Palette {
    window_bg: rgb(19, 22, 28),
    surface: rgb(27, 31, 39),
    surface_hover: rgb(36, 42, 53),
    surface_pressed: rgb(29, 34, 43),
    surface_alt: rgb(23, 27, 34),
    border: rgb(50, 58, 73),
    border_soft: rgb(39, 46, 57),
    border_strong: rgb(71, 82, 101),
    text: rgb(236, 240, 247),
    text_muted: rgb(160, 171, 189),
    text_dim: rgb(122, 134, 152),
    text_disabled: rgb(92, 103, 120),
    accent: rgb(56, 110, 235),
    accent_hover: rgb(78, 130, 246),
    accent_pressed: rgb(40, 90, 208),
    accent_light: rgb(143, 184, 255),
    accent_soft: rgb(27, 45, 77),
    accent_soft_border: rgb(46, 78, 128),
    accent_text: rgb(255, 255, 255),
    error: rgb(255, 138, 128),
    error_soft: rgb(58, 34, 37),
    error_hover: rgb(72, 40, 44),
    error_pressed: rgb(52, 30, 33),
    error_border: rgb(110, 58, 62),
    button_bg: rgb(34, 40, 51),
    button_hover: rgb(43, 51, 66),
    button_pressed: rgb(27, 32, 42),
    button_border: rgb(58, 68, 85),
    check_bg: rgb(22, 26, 33),
    input_bg: rgb(20, 24, 31),
    toggle_on: rgb(56, 110, 235),
    toggle_thumb_on: rgb(255, 255, 255),
    toggle_off_bg: rgb(31, 37, 48),
    toggle_border_off: rgb(67, 79, 98),
    toggle_thumb_off: rgb(158, 170, 190),
    row_line: rgb(39, 46, 57),
    selection_bg: rgb(26, 46, 80),
    selection_border: rgb(46, 84, 140),
    selection_text: rgb(238, 244, 255),
    chip_bg: rgb(38, 45, 57),
    chip_border: rgb(62, 73, 91),
};

const LIGHT: Palette = Palette {
    window_bg: rgb(244, 246, 250),
    surface: rgb(255, 255, 255),
    surface_hover: rgb(238, 242, 248),
    surface_pressed: rgb(228, 233, 242),
    surface_alt: rgb(237, 241, 247),
    border: rgb(211, 218, 229),
    border_soft: rgb(228, 233, 241),
    border_strong: rgb(178, 189, 205),
    text: rgb(24, 32, 46),
    text_muted: rgb(84, 98, 120),
    text_dim: rgb(119, 132, 152),
    text_disabled: rgb(162, 172, 187),
    accent: rgb(37, 99, 235),
    accent_hover: rgb(29, 84, 214),
    accent_pressed: rgb(25, 72, 187),
    accent_light: rgb(29, 78, 216),
    accent_soft: rgb(228, 238, 253),
    accent_soft_border: rgb(191, 213, 250),
    accent_text: rgb(255, 255, 255),
    error: rgb(190, 38, 38),
    error_soft: rgb(253, 236, 236),
    error_hover: rgb(252, 226, 226),
    error_pressed: rgb(248, 212, 212),
    error_border: rgb(240, 196, 196),
    button_bg: rgb(247, 249, 252),
    button_hover: rgb(237, 242, 249),
    button_pressed: rgb(226, 233, 244),
    button_border: rgb(203, 212, 225),
    check_bg: rgb(255, 255, 255),
    input_bg: rgb(248, 250, 252),
    toggle_on: rgb(37, 99, 235),
    toggle_thumb_on: rgb(255, 255, 255),
    toggle_off_bg: rgb(226, 231, 240),
    toggle_border_off: rgb(192, 202, 217),
    toggle_thumb_off: rgb(255, 255, 255),
    row_line: rgb(237, 240, 246),
    selection_bg: rgb(231, 240, 254),
    selection_border: rgb(194, 216, 250),
    selection_text: rgb(20, 34, 62),
    chip_bg: rgb(241, 244, 249),
    chip_border: rgb(220, 227, 237),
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
pub fn surface_hover() -> u32 {
    palette().surface_hover
}
pub fn surface_pressed() -> u32 {
    palette().surface_pressed
}
pub fn surface_alt() -> u32 {
    palette().surface_alt
}
pub fn border() -> u32 {
    palette().border
}
pub fn border_soft() -> u32 {
    palette().border_soft
}
pub fn border_strong() -> u32 {
    palette().border_strong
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
pub fn accent_hover() -> u32 {
    palette().accent_hover
}
pub fn accent_pressed() -> u32 {
    palette().accent_pressed
}
pub fn accent_light() -> u32 {
    palette().accent_light
}
pub fn accent_soft() -> u32 {
    palette().accent_soft
}
pub fn accent_soft_border() -> u32 {
    palette().accent_soft_border
}
pub fn accent_text() -> u32 {
    palette().accent_text
}
pub fn error() -> u32 {
    palette().error
}
pub fn error_soft() -> u32 {
    palette().error_soft
}
pub fn error_hover() -> u32 {
    palette().error_hover
}
pub fn error_pressed() -> u32 {
    palette().error_pressed
}
pub fn error_border() -> u32 {
    palette().error_border
}
pub fn button_bg() -> u32 {
    palette().button_bg
}
pub fn button_hover() -> u32 {
    palette().button_hover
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
pub fn input_bg() -> u32 {
    palette().input_bg
}
pub fn toggle_on() -> u32 {
    palette().toggle_on
}
pub fn toggle_thumb_on() -> u32 {
    palette().toggle_thumb_on
}
pub fn toggle_off_bg() -> u32 {
    palette().toggle_off_bg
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
pub fn selection_bg() -> u32 {
    palette().selection_bg
}
pub fn selection_border() -> u32 {
    palette().selection_border
}
pub fn selection_text() -> u32 {
    palette().selection_text
}
pub fn chip_bg() -> u32 {
    palette().chip_bg
}
pub fn chip_border() -> u32 {
    palette().chip_border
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
    cached_brush(&INPUT_BRUSH, input_bg())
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

    // Windows 11 rounds the window corners; older systems ignore the attribute.
    let corner: u32 = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        &corner as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );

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

/// Draws a rounded rectangle. `radius` is the diameter of the corner ellipse,
/// so a visible corner radius of 6 px needs `radius = 12`; pass the full height
/// of a control to get fully rounded pill ends.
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

/// Draws only the rounded border, leaving the interior untouched.
pub unsafe fn round_outline(hdc: HDC, rect: &RECT, radius: i32, border_color: u32) {
    let pen = CreatePen(PS_SOLID, 1, border_color);
    if pen.is_null() {
        return;
    }
    let old_brush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH) as HGDIOBJ);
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
