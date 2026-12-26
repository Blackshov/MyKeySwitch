//! Built-in user guide access. The PDF is compiled into the executable so the
//! guide tab also works for the portable build, while an identical copy next
//! to the executable (placed by the installer) is reused directly.

use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};

use anyhow::{bail, Context, Result};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::win32;

pub const FILE_NAME: &str = "USER_GUIDE.pdf";
const EMBEDDED_PDF: &[u8] = include_bytes!("../USER_GUIDE.pdf");

pub fn open() -> Result<()> {
    let path = pdf_path()?;
    let operation = win32::to_wide("open");
    let file: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if (result as isize) <= 32 {
        bail!(
            "Windows не смогла открыть файл {} (код {})",
            path.display(),
            result as isize
        );
    }
    Ok(())
}

pub fn open_folder() -> Result<()> {
    let path = pdf_path()?;
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .with_context(|| format!("не удалось открыть папку {}", folder.display()))?;
    Ok(())
}

/// Find the guide copy shipped next to the executable, or extract the embedded
/// copy into the local application data folder when it is missing or stale.
pub fn pdf_path() -> Result<PathBuf> {
    let cache = local_data_dir();
    match std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
    {
        Some(exe_dir) => resolve_pdf(&exe_dir, &cache, EMBEDDED_PDF),
        None => extract_pdf(&cache, EMBEDDED_PDF),
    }
}

fn local_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MyKeySwitch")
}

fn resolve_pdf(exe_dir: &Path, cache_dir: &Path, embedded: &[u8]) -> Result<PathBuf> {
    let installed = exe_dir.join(FILE_NAME);
    if fs::read(&installed).is_ok_and(|bytes| bytes == embedded) {
        return Ok(installed);
    }
    extract_pdf(cache_dir, embedded)
}

fn extract_pdf(cache_dir: &Path, embedded: &[u8]) -> Result<PathBuf> {
    let path = cache_dir.join(FILE_NAME);
    if fs::read(&path).is_ok_and(|bytes| bytes == embedded) {
        return Ok(path);
    }
    fs::create_dir_all(cache_dir)
        .with_context(|| format!("не удалось создать папку {}", cache_dir.display()))?;
    fs::write(&path, embedded)
        .with_context(|| format!("не удалось сохранить {}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "mykeyswitch-guide-{name}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn embedded_guide_is_a_pdf() {
        assert!(EMBEDDED_PDF.starts_with(b"%PDF-"));
        assert!(EMBEDDED_PDF.len() > 10_000);
        assert!(EMBEDDED_PDF.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn matching_pdf_next_to_executable_is_reused() {
        let root = temp_dir("installed");
        let app = root.join("app");
        let cache = root.join("cache");
        fs::create_dir_all(&app).unwrap();
        let embedded = b"%PDF-1.4 test guide\n%%EOF\n";
        let installed = app.join(FILE_NAME);
        fs::write(&installed, embedded).unwrap();

        let resolved = resolve_pdf(&app, &cache, embedded).expect("resolve guide");
        assert_eq!(resolved, installed);
        assert!(!cache.join(FILE_NAME).exists());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn missing_or_stale_pdf_is_extracted_to_cache() {
        let root = temp_dir("cache");
        let app = root.join("app");
        let cache = root.join("cache");
        fs::create_dir_all(&app).unwrap();
        let embedded = b"%PDF-1.4 embedded guide\n%%EOF\n";

        let resolved = resolve_pdf(&app, &cache, embedded).expect("extract missing guide");
        assert_eq!(resolved, cache.join(FILE_NAME));
        assert_eq!(fs::read(&resolved).unwrap(), embedded);

        fs::write(app.join(FILE_NAME), b"stale guide").unwrap();
        fs::write(&resolved, b"outdated cache copy").unwrap();
        let refreshed = resolve_pdf(&app, &cache, embedded).expect("refresh stale guide");
        assert_eq!(refreshed, cache.join(FILE_NAME));
        assert_eq!(fs::read(&refreshed).unwrap(), embedded);

        let _ = fs::remove_dir_all(root);
    }
}
