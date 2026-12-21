//! Selection commands: copy the selected text, transform it locally and type
//! the replacement back. The clipboard work runs on a short-lived worker so the
//! low-level keyboard hook is never blocked.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::Com::{
    DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_ENHMF, TYMED_GDI, TYMED_HGLOBAL,
    TYMED_MFPICT, TYMED_NULL,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::{
    OleGetClipboard, OleInitialize, OleUninitialize, ReleaseStgMedium,
};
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

fn normalize_line_endings(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Standard multiline EDIT controls turn a Unicode CR into a paragraph break
/// and a following LF into another one, so injected line breaks must be LF
/// only. Snippets already normalize to LF before injection.
fn unicode_inputs(text: &str) -> Vec<INPUT> {
    let text = normalize_line_endings(text);
    let mut inputs = Vec::with_capacity(text.encode_utf16().count() * 2);
    for unit in text.encode_utf16() {
        inputs.push(unicode_input(unit, 0));
        inputs.push(unicode_input(unit, KEYEVENTF_KEYUP));
    }
    inputs
}

fn send_unicode(text: &str) {
    let inputs = unicode_inputs(text);
    send_inputs(&inputs);
}

type ComReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
type EnumFormatEtcFn = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
type NextFormatEtcFn = unsafe extern "system" fn(*mut c_void, u32, *mut FORMATETC, *mut u32) -> i32;
type GetDataFn = unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> i32;

unsafe fn com_slot(object: *mut c_void, index: usize) -> *const c_void {
    let vtable = *(object as *const *const c_void);
    *(vtable as *const *const c_void).add(index)
}

unsafe fn com_release(object: *mut c_void) {
    if object.is_null() {
        return;
    }
    let release: ComReleaseFn = std::mem::transmute(com_slot(object, 2));
    release(object);
}

struct OleSession;

impl Drop for OleSession {
    fn drop(&mut self) {
        unsafe {
            OleUninitialize();
        }
    }
}

fn init_ole() -> Option<OleSession> {
    let hr = unsafe { OleInitialize(null()) };
    if hr >= 0 {
        Some(OleSession)
    } else {
        log::error(&format!("selection: OleInitialize failed: 0x{hr:08X}"));
        None
    }
}

/// One clipboard format rendered while the clipboard still held the previous
/// contents. The STGMEDIUM owns its data until it is transferred back with
/// SetClipboardData or released on drop.
struct SavedFormat {
    format: u32,
    medium: STGMEDIUM,
}

impl SavedFormat {
    fn handle(&self) -> HANDLE {
        unsafe {
            match self.medium.tymed {
                value if value == TYMED_HGLOBAL as u32 => self.medium.u.hGlobal as HANDLE,
                value if value == TYMED_GDI as u32 => self.medium.u.hBitmap as HANDLE,
                value if value == TYMED_MFPICT as u32 => self.medium.u.hMetaFilePict as HANDLE,
                value if value == TYMED_ENHMF as u32 => self.medium.u.hEnhMetaFile as HANDLE,
                _ => null_mut(),
            }
        }
    }

    fn mark_transferred(&mut self) {
        self.medium = unsafe { std::mem::zeroed() };
    }
}

impl Drop for SavedFormat {
    fn drop(&mut self) {
        if self.medium.tymed != TYMED_NULL as u32 || !self.medium.pUnkForRelease.is_null() {
            unsafe {
                ReleaseStgMedium(&mut self.medium);
            }
        }
    }
}

unsafe fn enum_format_etc(data: *mut c_void) -> Option<*mut c_void> {
    let function: EnumFormatEtcFn = std::mem::transmute(com_slot(data, 8));
    let mut enumerator: *mut c_void = null_mut();
    let hr = function(data, DATADIR_GET as u32, &mut enumerator);
    if hr >= 0 && !enumerator.is_null() {
        Some(enumerator)
    } else {
        if !enumerator.is_null() {
            com_release(enumerator);
        }
        None
    }
}

unsafe fn next_format_etc(enumerator: *mut c_void) -> Option<FORMATETC> {
    let function: NextFormatEtcFn = std::mem::transmute(com_slot(enumerator, 3));
    let mut format = FORMATETC::default();
    let mut fetched = 0u32;
    let hr = function(enumerator, 1, &mut format, &mut fetched);
    if hr >= 0 && fetched == 1 {
        Some(format)
    } else {
        None
    }
}

unsafe fn get_data(data: *mut c_void, format: &FORMATETC) -> Option<STGMEDIUM> {
    let function: GetDataFn = std::mem::transmute(com_slot(data, 3));
    let mut medium: STGMEDIUM = std::mem::zeroed();
    let hr = function(data, format, &mut medium);
    if hr >= 0 {
        Some(medium)
    } else {
        if medium.tymed != TYMED_NULL as u32 || !medium.pUnkForRelease.is_null() {
            ReleaseStgMedium(&mut medium);
        }
        None
    }
}

/// Copy every clipboard format that the Win32 clipboard can own again. OLE
/// data objects keep delayed-rendered formats (files, images, rich text,
/// custom formats) available even though a simulated Ctrl+C is about to
/// replace the clipboard with the selected text.
unsafe fn snapshot_clipboard_formats() -> Option<Vec<SavedFormat>> {
    let mut data: *mut c_void = null_mut();
    let hr = OleGetClipboard(&mut data);
    if hr < 0 || data.is_null() {
        if !data.is_null() {
            com_release(data);
        }
        log::error(&format!("selection: OleGetClipboard failed: 0x{hr:08X}"));
        return None;
    }
    let Some(enumerator) = enum_format_etc(data) else {
        log::error("selection: EnumFormatEtc failed");
        com_release(data);
        return None;
    };

    let mut formats = Vec::new();
    let mut seen: HashSet<u16> = HashSet::new();
    let mut skipped = 0usize;
    while let Some(format) = next_format_etc(enumerator) {
        if format.cfFormat == 0
            || format.dwAspect != DVASPECT_CONTENT
            || format.lindex != -1
            || !format.ptd.is_null()
            || seen.contains(&format.cfFormat)
        {
            continue;
        }
        let mut stored = false;
        for tymed in [TYMED_HGLOBAL, TYMED_GDI, TYMED_MFPICT, TYMED_ENHMF] {
            if format.tymed & tymed as u32 == 0 {
                continue;
            }
            let mut request = format;
            request.tymed = tymed as u32;
            let Some(medium) = get_data(data, &request) else {
                continue;
            };
            let candidate = SavedFormat {
                format: format.cfFormat as u32,
                medium,
            };
            if candidate.medium.pUnkForRelease.is_null() && !candidate.handle().is_null() {
                seen.insert(format.cfFormat);
                formats.push(candidate);
                stored = true;
                break;
            }
        }
        if !stored {
            skipped += 1;
        }
    }
    com_release(enumerator);
    com_release(data);
    if skipped > 0 {
        log::info(&format!(
            "selection: clipboard backup skipped {skipped} unsupported format(s)"
        ));
    }
    Some(formats)
}

enum ClipboardBackup {
    Formats(Vec<SavedFormat>),
    Text(Option<String>),
}

impl ClipboardBackup {
    fn capture(ole: Option<&OleSession>) -> Self {
        if ole.is_some() {
            if let Some(formats) = unsafe { snapshot_clipboard_formats() } {
                return Self::Formats(formats);
            }
        }
        Self::Text(read_clipboard_text())
    }

    fn restore(self) {
        match self {
            Self::Formats(mut formats) => {
                for _ in 0..20 {
                    let opened = unsafe { OpenClipboard(null_mut()) != 0 };
                    if opened {
                        unsafe {
                            EmptyClipboard();
                            for saved in &mut formats {
                                let stored = SetClipboardData(saved.format, saved.handle());
                                if stored.is_null() {
                                    log::error(&format!(
                                        "selection: failed to restore clipboard format {}",
                                        saved.format
                                    ));
                                } else {
                                    saved.mark_transferred();
                                }
                            }
                            CloseClipboard();
                        }
                        return;
                    }
                    std::thread::sleep(CLIPBOARD_WAIT);
                }
                log::error("selection: failed to open clipboard for restore");
            }
            Self::Text(Some(saved)) => {
                write_clipboard_text(&saved);
            }
            Self::Text(None) => {}
        }
    }
}

fn copy_selection(hidden: usize, backup: ClipboardBackup) -> Option<String> {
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
    backup.restore();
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
    let ole = init_ole();
    let backup = ClipboardBackup::capture(ole.as_ref());
    if unsafe { GetForegroundWindow() } as usize != foreground {
        set_notice(hidden, "Фокус изменился — действие отменено.");
        return;
    }
    let Some(selected) = copy_selection(hidden, backup) else {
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
    if unsafe { GetForegroundWindow() } as usize != foreground {
        set_notice(hidden, "Фокус изменился — действие отменено.");
        return;
    }
    log::info(&format!(
        "selection: action {action}, {} chars -> {} chars",
        selected.chars().count(),
        converted.chars().count()
    ));
    send_unicode(&converted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_inputs_use_lf_for_all_line_breaks() {
        let inputs = unicode_inputs("a\r\nb\rc\nd");
        let units: Vec<u16> = inputs
            .chunks(2)
            .map(|pair| unsafe { pair[0].Anonymous.ki.wScan })
            .collect();
        let text = String::from_utf16(&units).expect("unicode inputs");
        assert_eq!(text, "a\nb\nc\nd");
        assert_eq!(inputs.len(), text.encode_utf16().count() * 2);
        assert!(units.iter().all(|&unit| unit != '\r' as u16));
    }

    #[test]
    fn normalization_borrows_clean_text() {
        assert!(matches!(
            normalize_line_endings("plain"),
            Cow::Borrowed("plain")
        ));
        assert_eq!(normalize_line_endings("a\r\nb\rc"), "a\nb\nc");
    }
}
