use std::collections::HashMap;
use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Globalization::{
    GetLocaleInfoW, LOCALE_SISO3166CTRYNAME, LOCALE_SISO3166CTRYNAME2,
    LOCALE_SLOCALIZEDDISPLAYNAME, LOCALE_SLOCALIZEDLANGUAGENAME,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyboardLayout, LoadKeyboardLayoutW, HKL, KLF_SUBSTITUTE_OK,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, SendMessageTimeoutW,
    SMTO_ABORTIFHUNG, WM_INPUTLANGCHANGEREQUEST,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

#[derive(Debug, Clone)]
pub struct Layout {
    /// Logical KLID from HKCU\Keyboard Layout\Preload, e.g. "00000422".
    pub klid: String,
    /// Actual KLID after Substitutes, e.g. "00020422".
    pub effective_klid: String,
    pub hkl: HKL,
    pub langid: u16,
    pub country: Option<String>,
    pub name: String,
}

impl Layout {
    pub fn flag_file(&self) -> String {
        self.country
            .as_ref()
            .map(|code| format!("{}.png", code.to_ascii_lowercase()))
            .unwrap_or_else(|| "_globe.png".to_string())
    }

    pub fn tooltip(&self) -> String {
        format!("MyKeySwitch — {}", self.name)
    }
}

fn normalize_klid(value: &str) -> String {
    let upper = value.trim().to_ascii_uppercase();
    if upper.len() >= 8 {
        upper
    } else {
        format!("{upper:0>8}")
    }
}

fn read_preload() -> Vec<(u32, String)> {
    let mut result = Vec::new();
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Keyboard Layout\Preload") else {
        return result;
    };
    for item in key.enum_values() {
        let Ok((name, value)) = item else {
            continue;
        };
        let Ok(order) = name.parse::<u32>() else {
            continue;
        };
        let klid = normalize_klid(&value.to_string());
        if klid.len() == 8 && klid.chars().all(|c| c.is_ascii_hexdigit()) {
            result.push((order, klid));
        }
    }
    result.sort_by_key(|(order, _)| *order);
    result
}

fn read_substitutes() -> HashMap<String, String> {
    let mut result = HashMap::new();
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Keyboard Layout\Substitutes")
    else {
        return result;
    };
    for item in key.enum_values() {
        let Ok((name, value)) = item else {
            continue;
        };
        let logical = normalize_klid(&name);
        let effective = normalize_klid(&value.to_string());
        if logical.len() == 8 && effective.len() == 8 {
            result.insert(logical, effective);
        }
    }
    result
}

fn read_layout_text(effective_klid: &str) -> Option<String> {
    let path = format!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{effective_klid}");
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(path).ok()?;
    let text: String = key.get_value("Layout Text").ok()?;
    let text = text.trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn locale_info(langid: u16, kind: u32) -> Option<String> {
    let mut buf = [0u16; 512];
    let written =
        unsafe { GetLocaleInfoW(langid as u32, kind, buf.as_mut_ptr(), buf.len() as i32) };
    if written <= 0 {
        return None;
    }
    let len = (written as usize).saturating_sub(1).min(buf.len());
    let value = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

fn country_for_langid(langid: u16) -> Option<String> {
    locale_info(langid, LOCALE_SISO3166CTRYNAME)
        .or_else(|| locale_info(langid, LOCALE_SISO3166CTRYNAME2))
        .map(|code| code.to_ascii_uppercase())
        .filter(|code| {
            (2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphabetic())
        })
}

fn load_hkl(klid: &str) -> Option<HKL> {
    let wide: Vec<u16> = klid.encode_utf16().chain(std::iter::once(0)).collect();
    let hkl = unsafe { LoadKeyboardLayoutW(wide.as_ptr(), KLF_SUBSTITUTE_OK) };
    if hkl.is_null() {
        crate::log::error(&format!("LoadKeyboardLayoutW failed for {klid}"));
        None
    } else {
        Some(hkl)
    }
}

pub fn hkl_langid(hkl: HKL) -> u16 {
    (hkl as usize & 0xFFFF) as u16
}

pub fn enumerate() -> Vec<Layout> {
    let substitutes = read_substitutes();
    let preload = read_preload();
    let mut layouts = Vec::new();

    for (_, logical) in preload {
        let effective = substitutes
            .get(&logical)
            .cloned()
            .unwrap_or_else(|| logical.clone());
        let Some(hkl) = load_hkl(&effective) else {
            continue;
        };
        let langid = hkl_langid(hkl);
        let country = country_for_langid(langid);
        let mut name = locale_info(langid, LOCALE_SLOCALIZEDDISPLAYNAME)
            .or_else(|| locale_info(langid, LOCALE_SLOCALIZEDLANGUAGENAME))
            .unwrap_or_else(|| effective.clone());
        if effective != logical {
            if let Some(text) = read_layout_text(&effective) {
                if !name.contains(&text) {
                    name = format!("{name} — {text}");
                }
            }
        }
        layouts.push(Layout {
            klid: logical,
            effective_klid: effective,
            hkl,
            langid,
            country,
            name,
        });
    }

    // If one language has several variants, distinguish them by registry layout text.
    let mut counts: HashMap<u16, usize> = HashMap::new();
    for layout in &layouts {
        *counts.entry(layout.langid).or_insert(0) += 1;
    }
    for layout in &mut layouts {
        if counts.get(&layout.langid).copied().unwrap_or(0) > 1
            && !layout.effective_klid.eq_ignore_ascii_case(&layout.klid)
        {
            if let Some(text) = read_layout_text(&layout.effective_klid) {
                if !layout.name.contains(&text) {
                    layout.name = format!("{} — {}", layout.name, text);
                }
            }
        }
    }

    layouts
}

pub fn current_hkl() -> HKL {
    let foreground = unsafe { GetForegroundWindow() };
    let mut hkl: HKL = std::ptr::null_mut();
    if !foreground.is_null() {
        let mut process_id = 0u32;
        let thread_id = unsafe { GetWindowThreadProcessId(foreground, &mut process_id) };
        if thread_id != 0 {
            hkl = unsafe { GetKeyboardLayout(thread_id) };
        }
    }
    if hkl.is_null() {
        hkl = unsafe { GetKeyboardLayout(0) };
    }
    hkl
}

pub fn find_current(layouts: &[Layout], hkl: HKL) -> Option<usize> {
    if hkl.is_null() {
        return None;
    }
    layouts
        .iter()
        .position(|layout| layout.hkl == hkl)
        .or_else(|| {
            let langid = hkl_langid(hkl);
            layouts.iter().position(|layout| layout.langid == langid)
        })
}

pub fn switch_to(hkl: HKL) -> bool {
    if hkl.is_null() {
        return false;
    }
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_null() {
        let result = unsafe { ActivateKeyboardLayout(hkl, 0) };
        !result.is_null()
    } else {
        unsafe { PostMessageW(foreground, WM_INPUTLANGCHANGEREQUEST, 0, hkl as LPARAM) != 0 }
    }
}

/// Switch the foreground window's layout and wait briefly for the target thread
/// to process the request. Used by the low-level hook so the next physical key
/// is already interpreted with the corrected layout.
pub fn switch_to_sync(hkl: HKL) -> bool {
    if hkl.is_null() {
        return false;
    }
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_null() {
        let result = unsafe { ActivateKeyboardLayout(hkl, 0) };
        return !result.is_null();
    }
    let mut result = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            foreground,
            WM_INPUTLANGCHANGEREQUEST,
            0,
            hkl as LPARAM,
            SMTO_ABORTIFHUNG,
            100,
            &mut result,
        )
    };
    sent != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_klid() {
        assert_eq!(normalize_klid("00000419"), "00000419");
        assert_eq!(normalize_klid("419"), "00000419");
        assert_eq!(normalize_klid(" 00000409 "), "00000409");
    }

    #[test]
    fn extracts_langid_from_hkl() {
        let hkl = 0xF0A8_0419usize as HKL;
        assert_eq!(hkl_langid(hkl), 0x0419);
    }

    #[test]
    fn maps_known_langids_to_country_flags() {
        assert_eq!(country_for_langid(0x0419).as_deref(), Some("RU"));
        assert_eq!(country_for_langid(0x0409).as_deref(), Some("US"));
        assert_eq!(country_for_langid(0x0407).as_deref(), Some("DE"));
        let layout = Layout {
            klid: "00000419".to_string(),
            effective_klid: "00000419".to_string(),
            hkl: std::ptr::null_mut(),
            langid: 0x0419,
            country: Some("RU".to_string()),
            name: "Русский (Россия)".to_string(),
        };
        assert_eq!(layout.flag_file(), "ru.png");
        assert_eq!(layout.tooltip(), "MyKeySwitch — Русский (Россия)");
    }

    #[test]
    fn unknown_country_uses_globe_flag() {
        let layout = Layout {
            klid: "00000401".to_string(),
            effective_klid: "00000401".to_string(),
            hkl: std::ptr::null_mut(),
            langid: 0x0401,
            country: None,
            name: "Арабский".to_string(),
        };
        assert_eq!(layout.flag_file(), "_globe.png");
    }
}
