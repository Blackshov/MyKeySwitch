#![allow(static_mut_refs)]

use crate::config::{Hotkey, Modifiers};
use crate::win32;
use windows_sys::Win32::Foundation::{LPARAM, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyNameTextW, MapVirtualKeyW, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_ADD, VK_APPS, VK_BACK,
    VK_CAPITAL, VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
    VK_F12, VK_F24, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_MULTIPLY, VK_NEXT, VK_NUMLOCK, VK_NUMPAD0, VK_NUMPAD9, VK_OEM_1, VK_OEM_102,
    VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS,
    VK_OEM_PERIOD, VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const WM_CAPTURE_DONE: u32 = win32::WM_CAPTURE_DONE;

pub struct CaptureResult {
    pub hotkey: Option<Hotkey>,
    pub error: Option<String>,
    pub cancelled: bool,
}

struct Capture {
    hook: HHOOK,
    hwnd: windows_sys::Win32::Foundation::HWND,
    modifiers: Modifiers,
    allow_single: bool,
    done: bool,
    result: Option<CaptureResult>,
}

static mut CAPTURE: Option<Capture> = None;

pub fn validate(hotkey: &Hotkey) -> Result<(), String> {
    if hotkey.vk == 0 || hotkey.vk > 0xFF {
        return Err("Клавиша не распознана. Попробуйте ещё раз.".to_string());
    }
    if hotkey.vk == VK_F12 as u32 {
        return Err(
            "F12 зарезервирована системой (отладчик). Выберите другую клавишу.".to_string(),
        );
    }
    let function_key = hotkey.vk >= VK_F1 as u32 && hotkey.vk <= VK_F24 as u32;
    if !hotkey.modifiers.any() && !function_key {
        return Err(
            "Нужен хотя бы один модификатор (Ctrl, Alt, Shift или Win) либо одиночная F1–F24."
                .to_string(),
        );
    }
    Ok(())
}

/// Action keys (manual correction, undo, suspend) may be a dedicated single
/// key such as Pause, but never an ordinary letter or digit.
pub fn validate_action(hotkey: &Hotkey) -> Result<(), String> {
    if hotkey.vk == 0 || hotkey.vk > 0xFF {
        return Err("Клавиша не распознана. Попробуйте ещё раз.".to_string());
    }
    if hotkey.vk == VK_F12 as u32 {
        return Err(
            "F12 зарезервирована системой (отладчик). Выберите другую клавишу.".to_string(),
        );
    }
    if hotkey.modifiers.any() || safe_bare_key(hotkey.vk) {
        return Ok(());
    }
    Err(
        "Для действия нужен модификатор либо отдельная служебная клавиша (Pause, F1–F24 и т. п.)."
            .to_string(),
    )
}

fn safe_bare_key(vk: u32) -> bool {
    if (VK_F1 as u32..=VK_F24 as u32).contains(&vk) {
        return true;
    }
    matches!(
        vk as VIRTUAL_KEY,
        VK_PAUSE | VK_SCROLL | VK_INSERT | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_SNAPSHOT
    )
}

pub fn format_hotkey(hotkey: &Hotkey) -> String {
    let key = key_name(hotkey.vk);
    let modifiers = hotkey.modifiers.label();
    if modifiers.is_empty() {
        key
    } else {
        format!("{modifiers}+{key}")
    }
}

pub fn key_name(vk: u32) -> String {
    if (0x30..=0x39).contains(&vk) {
        return char::from_u32(vk).unwrap_or('?').to_string();
    }
    if (0x41..=0x5A).contains(&vk) {
        return char::from_u32(vk).unwrap_or('?').to_string();
    }
    if vk >= VK_F1 as u32 && vk <= VK_F24 as u32 {
        return format!("F{}", vk - VK_F1 as u32 + 1);
    }
    if vk >= VK_NUMPAD0 as u32 && vk <= VK_NUMPAD9 as u32 {
        return format!("Num{}", vk - VK_NUMPAD0 as u32);
    }

    let name = match vk as VIRTUAL_KEY {
        VK_BACK => "Backspace",
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_ESCAPE => "Esc",
        VK_SPACE => "Space",
        VK_PRIOR => "PageUp",
        VK_NEXT => "PageDown",
        VK_END => "End",
        VK_HOME => "Home",
        VK_LEFT => "Left",
        VK_UP => "Up",
        VK_RIGHT => "Right",
        VK_DOWN => "Down",
        VK_INSERT => "Insert",
        VK_DELETE => "Delete",
        VK_SNAPSHOT => "PrintScreen",
        VK_SCROLL => "ScrollLock",
        VK_PAUSE => "Pause",
        VK_CAPITAL => "CapsLock",
        VK_NUMLOCK => "NumLock",
        VK_APPS => "Menu",
        VK_OEM_1 => ";",
        VK_OEM_PLUS => "=",
        VK_OEM_COMMA => ",",
        VK_OEM_MINUS => "-",
        VK_OEM_PERIOD => ".",
        VK_OEM_2 => "/",
        VK_OEM_3 => "`",
        VK_OEM_4 => "[",
        VK_OEM_5 => "\\",
        VK_OEM_6 => "]",
        VK_OEM_7 => "'",
        VK_OEM_102 => "\\",
        VK_MULTIPLY => "*",
        VK_ADD => "+",
        VK_SUBTRACT => "-",
        VK_DECIMAL => ".",
        VK_DIVIDE => "/",
        _ => "",
    };
    if !name.is_empty() {
        return name.to_string();
    }

    let scan = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) };
    let mut lparam = ((scan & 0xFF) << 16) as i32;
    if is_extended_key(vk) {
        lparam |= 1 << 24;
    }
    let mut buffer = [0u16; 64];
    let written = unsafe { GetKeyNameTextW(lparam, buffer.as_mut_ptr(), buffer.len() as i32) };
    if written > 0 {
        let text = String::from_utf16_lossy(&buffer[..written as usize]);
        let text = text.trim();
        if !text.is_empty() {
            return text.to_string();
        }
    }
    format!("VK 0x{vk:02X}")
}

fn is_extended_key(vk: u32) -> bool {
    matches!(
        vk,
        0x21..=0x2E | 0x5B | 0x5C | 0x5D | 0x6F | 0x90 | 0xA3 | 0xA5
    )
}

fn is_modifier(vk: u32) -> bool {
    matches!(
        vk as VIRTUAL_KEY,
        VK_SHIFT
            | VK_CONTROL
            | VK_MENU
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
    )
}

fn set_modifier(modifiers: &mut Modifiers, vk: u32, down: bool) {
    match vk as VIRTUAL_KEY {
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => modifiers.shift = down,
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => modifiers.ctrl = down,
        VK_MENU | VK_LMENU | VK_RMENU => modifiers.alt = down,
        VK_LWIN | VK_RWIN => modifiers.win = down,
        _ => {}
    }
}

pub unsafe fn start_capture(
    hwnd: windows_sys::Win32::Foundation::HWND,
    allow_single: bool,
) -> Result<(), String> {
    if CAPTURE.is_some() {
        return Err("Захват сочетания уже идёт.".to_string());
    }
    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), win32::hinstance(), 0);
    if hook.is_null() {
        return Err(format!(
            "Не удалось перехватить клавиатуру: {}",
            win32::last_error_text()
        ));
    }
    CAPTURE = Some(Capture {
        hook,
        hwnd,
        modifiers: Modifiers::default(),
        allow_single,
        done: false,
        result: None,
    });
    Ok(())
}

pub unsafe fn is_capturing() -> bool {
    CAPTURE.is_some()
}

pub unsafe fn cancel_capture() -> bool {
    let Some(capture) = CAPTURE.take() else {
        return false;
    };
    if !capture.hook.is_null() {
        UnhookWindowsHookEx(capture.hook);
    }
    true
}

pub unsafe fn finish_capture() -> Option<CaptureResult> {
    let capture = CAPTURE.take()?;
    if !capture.hook.is_null() {
        UnhookWindowsHookEx(capture.hook);
    }
    capture.result
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> isize {
    if code < 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let Some(capture) = CAPTURE.as_mut() else {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    };
    if capture.done {
        return 1;
    }

    let event = &*(lparam as *const KBDLLHOOKSTRUCT);
    let vk = event.vkCode;
    let message = wparam as u32;
    let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
    let up = message == WM_KEYUP || message == WM_SYSKEYUP;
    if !down && !up {
        return 1;
    }

    if is_modifier(vk) {
        set_modifier(&mut capture.modifiers, vk, down);
        return 1;
    }
    if !down {
        return 1;
    }

    if vk == VK_ESCAPE as u32 && !capture.modifiers.any() {
        capture.result = Some(CaptureResult {
            hotkey: None,
            error: None,
            cancelled: true,
        });
        capture.done = true;
        PostMessageW(capture.hwnd, WM_CAPTURE_DONE, 0, 0);
        return 1;
    }

    let hotkey = Hotkey {
        vk,
        modifiers: capture.modifiers,
    };
    capture.result = match if capture.allow_single {
        validate_action(&hotkey)
    } else {
        validate(&hotkey)
    } {
        Ok(()) => Some(CaptureResult {
            hotkey: Some(hotkey),
            error: None,
            cancelled: false,
        }),
        Err(error) => Some(CaptureResult {
            hotkey: None,
            error: Some(error),
            cancelled: false,
        }),
    };
    capture.done = true;
    PostMessageW(capture.hwnd, WM_CAPTURE_DONE, 0, 0);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_common_hotkeys() {
        let hotkey = Hotkey {
            vk: 49,
            modifiers: Modifiers {
                ctrl: true,
                alt: true,
                shift: false,
                win: false,
            },
        };
        assert_eq!(format_hotkey(&hotkey), "Ctrl+Alt+1");
        let hotkey = Hotkey {
            vk: VK_F1 as u32,
            modifiers: Modifiers::default(),
        };
        assert_eq!(format_hotkey(&hotkey), "F1");
    }

    #[test]
    fn rejects_bare_letters_and_f12() {
        let bare = Hotkey {
            vk: 65,
            modifiers: Modifiers::default(),
        };
        assert!(validate(&bare).is_err());
        let f12 = Hotkey {
            vk: VK_F12 as u32,
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        };
        assert!(validate(&f12).is_err());
    }

    #[test]
    fn accepts_modifier_combinations() {
        let hotkey = Hotkey {
            vk: 65,
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        };
        assert!(validate(&hotkey).is_ok());
    }
}
