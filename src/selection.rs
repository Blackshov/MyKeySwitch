//! Selection commands: copy the selected text, transform it locally and type
//! the replacement back. The clipboard work runs on a short-lived worker so the
//! low-level keyboard hook is never blocked.

use std::sync::Mutex;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, PostMessageW};

use crate::log;
use crate::text;
use crate::win32;

const CF_UNICODETEXT: u32 = 13;
const INJECT_MAGIC: usize = 0x4B53_494E_4A45_4354;
const CLIPBOARD_WAIT: Duration = Duration::from_millis(12);

static NOTICE: Mutex<Option<String>> = Mutex::new(None);

pub fn take_notice() -> Option<String> {
    NOTICE.lock().ok().and_then(|mut notice| notice.take())
}

fn set_notice(hidden: usize, message: impl Into<String>) {
    let message = message.into();
    log::info(&format!("selection: {message}"));
    if let Ok(mut notice) = NOTICE.lock() {
        *notice = Some(message);
    }
    if hidden != 0 {
        unsafe {
            PostMessageW(hidden as HWND, win32::WM_AUTOCORRECT_NOTICE, 0, 0);
        }
    }
}

pub fn start(action: usize, hidden: HWND) {
    let foreground = unsafe { GetForegroundWindow() } as usize;
    let hidden = hidden as usize;
    std::thread::spawn(move || run(action, hidden, foreground));
}

fn wait_modifiers_released() {
    for _ in 0..120 {
        let down = unsafe {
            GetAsyncKeyState(VK_CONTROL as i32) < 0
                || GetAsyncKeyState(VK_MENU as i32) < 0
                || GetAsyncKeyState(VK_SHIFT as i32) < 0
                || GetAsyncKeyState(VK_LWIN as i32) < 0
                || GetAsyncKeyState(VK_RWIN as i32) < 0
        };
        if !down {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn read_clipboard_text() -> Option<String> {
    for _ in 0..20 {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                let handle = GetClipboardData(CF_UNICODETEXT);
                let result = if handle.is_null() {
                    None
                } else {
                    let pointer = GlobalLock(handle) as *const u16;
                    if pointer.is_null() {
                        None
                    } else {
                        let mut length = 0;
                        while *pointer.add(length) != 0 && length < 1_000_000 {
                            length += 1;
                        }
                        let units = std::slice::from_raw_parts(pointer, length);
                        let text = String::from_utf16_lossy(units);
                        GlobalUnlock(handle);
                        Some(text)
                    }
                };
                CloseClipboard();
                return result;
            }
        }
        std::thread::sleep(CLIPBOARD_WAIT);
    }
    None
}

pub fn write_clipboard_text(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * 2;
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if handle.is_null() {
            return false;
        }
        let pointer = GlobalLock(handle) as *mut u16;
        if pointer.is_null() {
            GlobalFree(handle);
            return false;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), pointer, units.len());
        GlobalUnlock(handle);
        for _ in 0..20 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                EmptyClipboard();
                let stored = SetClipboardData(CF_UNICODETEXT, handle);
                CloseClipboard();
                if stored.is_null() {
                    GlobalFree(handle);
                    return false;
                }
                return true;
            }
            std::thread::sleep(CLIPBOARD_WAIT);
        }
        GlobalFree(handle);
        false
    }
}

fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let mut input: INPUT = unsafe { std::mem::zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous = INPUT_0 {
        ki: KEYBDINPUT {
            wVk: vk,
            wScan: 0,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: INJECT_MAGIC,
        },
    };
    input
}

fn unicode_input(unit: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let mut input: INPUT = unsafe { std::mem::zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous = INPUT_0 {
        ki: KEYBDINPUT {
            wVk: 0,
            wScan: unit,
            dwFlags: flags | KEYEVENTF_UNICODE,
            time: 0,
            dwExtraInfo: INJECT_MAGIC,
        },
    };
    input
}

fn send_inputs(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize != inputs.len() {
        log::error(&format!(
            "selection: SendInput sent {sent}/{}",
            inputs.len()
        ));
    }
}

fn send_copy() {
    let inputs = [
        key_input(VK_CONTROL, 0),
        key_input(b'C' as VIRTUAL_KEY, 0),
        key_input(b'C' as VIRTUAL_KEY, KEYEVENTF_KEYUP),
        key_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    send_inputs(&inputs);
}

fn send_unicode(text: &str) {
    let mut inputs = Vec::with_capacity(text.encode_utf16().count() * 2);
    for unit in text.encode_utf16() {
        inputs.push(unicode_input(unit, 0));
        inputs.push(unicode_input(unit, KEYEVENTF_KEYUP));
    }
    send_inputs(&inputs);
}

fn copy_selection(hidden: usize) -> Option<String> {
    let saved = read_clipboard_text();
    let before = unsafe { GetClipboardSequenceNumber() };
    send_copy();
    let mut copied = false;
    for _ in 0..120 {
        if unsafe { GetClipboardSequenceNumber() } != before {
            copied = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !copied {
        set_notice(hidden, "Не удалось скопировать выделенный текст.");
        return None;
    }
    let text = read_clipboard_text();
    if let Some(saved) = saved {
        write_clipboard_text(&saved);
    }
    match text {
        Some(text) if !text.is_empty() => Some(text),
        _ => {
            set_notice(hidden, "Выделенный текст пуст.");
            None
        }
    }
}

fn run(action: usize, hidden: usize, foreground: usize) {
    wait_modifiers_released();
    if unsafe { GetForegroundWindow() } as usize != foreground {
        set_notice(hidden, "Фокус изменился — действие отменено.");
        return;
    }
    let Some(selected) = copy_selection(hidden) else {
        return;
    };
    if unsafe { GetForegroundWindow() } as usize != foreground {
        set_notice(hidden, "Фокус изменился — действие отменено.");
        return;
    }
    let converted = match action {
        win32::SELECTION_LAYOUT => text::to_other_layout(&selected),
        win32::SELECTION_CASE => Some(text::cycle_case(&selected)),
        win32::SELECTION_TRANSLIT => text::transliterate(&selected),
        _ => None,
    };
    let Some(converted) = converted else {
        set_notice(hidden, "Не удалось преобразовать выделенный текст.");
        return;
    };
    if converted == selected {
        return;
    }
    log::info(&format!(
        "selection: action {action}, {} chars -> {} chars",
        selected.chars().count(),
        converted.chars().count()
    ));
    send_unicode(&converted);
}
