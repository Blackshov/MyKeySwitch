use std::collections::{BTreeMap, HashMap};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::{
    ExtractIconExW, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumWindows, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowThreadProcessId,
    IsWindowVisible, GWL_EXSTYLE, HICON, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone)]
pub struct ProcessEntry {
    pub name: String,
    pub path: String,
    pub running: bool,
    pub excepted: bool,
}

/// Extract the executable name from a full path or a bare file name.
pub fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .trim()
        .to_string()
}

struct EnumContext {
    current_pid: u32,
    found: BTreeMap<String, ProcessInfo>,
}

/// Enumerate visible top-level windows and return one entry per executable,
/// sorted by executable name. The MyKeySwitch process itself is skipped.
pub fn windowed_processes() -> Vec<ProcessInfo> {
    let mut context = EnumContext {
        current_pid: std::process::id(),
        found: BTreeMap::new(),
    };
    unsafe {
        EnumWindows(
            Some(enum_window),
            &mut context as *mut EnumContext as LPARAM,
        );
    }
    context.found.into_values().collect()
}

unsafe extern "system" fn enum_window(hwnd: HWND, lparam: LPARAM) -> i32 {
    let context = &mut *(lparam as *mut EnumContext);
    if IsWindowVisible(hwnd) == 0 || GetWindowTextLengthW(hwnd) <= 0 {
        return 1;
    }
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if ex_style & WS_EX_TOOLWINDOW != 0 {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == context.current_pid {
        return 1;
    }
    let Some(path) = process_path(pid) else {
        return 1;
    };
    let name = file_name(&path);
    if name.is_empty() {
        return 1;
    }
    context
        .found
        .entry(name.to_lowercase())
        .or_insert(ProcessInfo { name, path });
    1
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 || size == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..size as usize]))
    }
}

/// Lazily loaded executable icons. Handles are owned by the cache and are
/// destroyed together with it.
pub struct IconCache {
    icons: HashMap<String, HICON>,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            icons: HashMap::new(),
        }
    }

    pub fn icon_for(&mut self, path: &str) -> HICON {
        if path.is_empty() {
            return null_mut();
        }
        if let Some(icon) = self.icons.get(path) {
            return *icon;
        }
        let wide = crate::win32::to_wide(path);
        let mut large: HICON = null_mut();
        let mut small: HICON = null_mut();
        let count = unsafe { ExtractIconExW(wide.as_ptr(), 0, &mut large, &mut small, 1) };
        if !small.is_null() {
            unsafe {
                DestroyIcon(small);
            }
        }
        let icon = if count > 0 && !large.is_null() {
            large
        } else {
            let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
            let ok = unsafe {
                SHGetFileInfoW(
                    wide.as_ptr(),
                    0,
                    &mut info,
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_LARGEICON,
                )
            };
            if ok != 0 {
                info.hIcon
            } else {
                null_mut()
            }
        };
        self.icons.insert(path.to_string(), icon);
        icon
    }

    pub fn destroy_all(&mut self) {
        for (_, icon) in self.icons.drain() {
            if !icon.is_null() {
                unsafe {
                    DestroyIcon(icon);
                }
            }
        }
    }
}

impl Drop for IconCache {
    fn drop(&mut self) {
        self.destroy_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_file_name_from_paths_and_names() {
        assert_eq!(file_name(r"C:\Program Files\App\app.exe"), "app.exe");
        assert_eq!(file_name(r"C:/Tools/app.exe"), "app.exe");
        assert_eq!(file_name("app.exe"), "app.exe");
        assert_eq!(file_name("  app.exe  "), "app.exe");
    }

    #[test]
    fn enumerates_only_named_executables() {
        for process in windowed_processes() {
            assert!(!process.name.is_empty());
            assert!(!process.path.is_empty());
            assert!(!process.name.contains('\\'));
        }
    }
}
