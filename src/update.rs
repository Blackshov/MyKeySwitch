//! GitHub release updates.
//!
//! The check runs in a background thread so the Win32 message loop never
//! blocks. The installer is downloaded over WinHTTP, verified with SHA-256
//! through Windows CNG and only then offered for a silent install on exit.

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptHash, BCryptOpenAlgorithmProvider, BCRYPT_SHA256_ALGORITHM,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
};

use crate::log;
use crate::win32;

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const USER_AGENT: &str = concat!("MyKeySwitch/", env!("CARGO_PKG_VERSION"));
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{76D5D4F0-5DE7-4D31-AB66-25D41BF1BFFC}_is1";
const MAX_API_BYTES: usize = 4 * 1024 * 1024;
const MAX_INSTALLER_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub installer: PathBuf,
    pub sha256: String,
    pub notes: String,
}

#[derive(Debug)]
pub enum UpdateEvent {
    Checking,
    Available(UpdateInfo),
    UpToDate,
    Failed(String),
}

/// Start a background update check. Configured GitHub releases only.
pub fn check_async(repo: String, installer_name: String) -> Receiver<UpdateEvent> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(UpdateEvent::Checking);
        match check(&repo, &installer_name) {
            Ok(Some(info)) => {
                let _ = sender.send(UpdateEvent::Available(info));
            }
            Ok(None) => {
                let _ = sender.send(UpdateEvent::UpToDate);
            }
            Err(error) => {
                log::error(&format!("update check failed: {error:#}"));
                let _ = sender.send(UpdateEvent::Failed(format!("{error:#}")));
            }
        }
    });
    receiver
}

#[derive(Debug, Deserialize)]
struct Release {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

fn check(repo: &str, installer_name: &str) -> Result<Option<UpdateInfo>> {
    let repo = validate_repo(repo)?;
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let (status, body) = http_get(&url, "application/vnd.github+json", MAX_API_BYTES)?;
    if status == 404 {
        bail!("репозиторий {repo} не содержит релизов");
    }
    if status == 403 {
        bail!("GitHub ограничил частоту проверок; попробуйте позже");
    }
    if status != 200 {
        bail!("GitHub вернул HTTP {status}");
    }
    let release: Release =
        serde_json::from_slice(&body).context("не удалось разобрать ответ GitHub")?;
    if release.tag_name.trim().is_empty() {
        bail!("в последнем релизе нет tag_name");
    }
    if !is_newer(CURRENT_VERSION, &release.tag_name) {
        return Ok(None);
    }

    let asset = find_installer_asset(&release.assets, installer_name).ok_or_else(|| {
        anyhow!(
            "в релизе {} нет установщика {installer_name}",
            release.tag_name
        )
    })?;
    if asset.browser_download_url.is_empty() {
        bail!("у установщика нет ссылки для скачивания");
    }

    let expected = expected_digest(asset, &release.assets)?
        .ok_or_else(|| anyhow!("релиз не содержит SHA-256 для установщика"))?;
    let (status, bytes) = http_get(
        &asset.browser_download_url,
        "application/octet-stream",
        MAX_INSTALLER_BYTES,
    )?;
    if status != 200 {
        bail!("не удалось скачать установщик: HTTP {status}");
    }
    if asset.size > 0 && bytes.len() as u64 != asset.size {
        bail!(
            "размер установщика не совпадает: ожидалось {}, получено {}",
            asset.size,
            bytes.len()
        );
    }
    let actual = sha256_hex(&bytes)?;
    if !actual.eq_ignore_ascii_case(&expected) {
        bail!("SHA-256 установщика не совпадает");
    }

    let version = normalize_version(&release.tag_name);
    let directory = updates_dir();
    fs::create_dir_all(&directory)
        .with_context(|| format!("не удалось создать {}", directory.display()))?;
    let destination = directory.join(format!(
        "MyKeySwitch-Setup-{}.exe",
        safe_file_part(&version)
    ));
    let temporary = destination.with_extension("exe.part");
    fs::write(&temporary, &bytes)
        .with_context(|| format!("не удалось записать {}", temporary.display()))?;
    if destination.exists() {
        let _ = fs::remove_file(&destination);
    }
    fs::rename(&temporary, &destination)
        .with_context(|| format!("не удалось сохранить {}", destination.display()))?;
    remove_old_installers(&directory, &destination);

    log::info(&format!(
        "update downloaded: {version} -> {} ({actual})",
        destination.display()
    ));
    Ok(Some(UpdateInfo {
        version,
        installer: destination,
        sha256: actual,
        notes: release.body.unwrap_or_default(),
    }))
}

fn validate_repo(repo: &str) -> Result<String> {
    let trimmed = repo.trim().trim_end_matches('/');
    let mut parts = trimmed.split('/');
    let owner = parts.next().unwrap_or_default();
    let name = parts.next().unwrap_or_default();
    if parts.next().is_some()
        || owner.is_empty()
        || name.is_empty()
        || !owner
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        bail!("репозиторий укажите как owner/repo");
    }
    Ok(format!("{owner}/{name}"))
}

fn find_installer_asset<'a>(assets: &'a [Asset], installer_name: &str) -> Option<&'a Asset> {
    assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(installer_name))
        .or_else(|| {
            assets.iter().find(|asset| {
                let name = asset.name.to_ascii_lowercase();
                name.ends_with(".exe") && (name.contains("setup") || name.contains("install"))
            })
        })
}

fn expected_digest(asset: &Asset, assets: &[Asset]) -> Result<Option<String>> {
    if let Some(digest) = asset.digest.as_deref() {
        if let Some(hash) = digest.strip_prefix("sha256:") {
            if is_sha256(hash) {
                return Ok(Some(hash.to_ascii_lowercase()));
            }
        }
    }
    let suffix = format!("{}.sha256", asset.name);
    let checksum = assets
        .iter()
        .find(|candidate| candidate.name.eq_ignore_ascii_case(&suffix))
        .or_else(|| {
            let stem = asset.name.trim_end_matches(".exe");
            assets.iter().find(|candidate| {
                candidate.name.to_ascii_lowercase().ends_with(".sha256")
                    && candidate
                        .name
                        .to_ascii_lowercase()
                        .contains(&stem.to_ascii_lowercase())
            })
        });
    let Some(checksum) = checksum else {
        return Ok(None);
    };
    let (status, body) = http_get(
        &checksum.browser_download_url,
        "application/octet-stream",
        64 * 1024,
    )?;
    if status != 200 {
        bail!("не удалось скачать файл SHA-256: HTTP {status}");
    }
    let text = String::from_utf8_lossy(&body);
    let hash = text
        .split_whitespace()
        .find(|part| is_sha256(part))
        .ok_or_else(|| anyhow!("файл SHA-256 имеет неверный формат"))?;
    Ok(Some(hash.to_ascii_lowercase()))
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn remove_old_installers(directory: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if name.starts_with("MyKeySwitch-Setup-") && name.ends_with(".exe") {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn updates_dir() -> PathBuf {
    if let Ok(path) = std::env::var("MYKEYSWITCH_UPDATE_DIR") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MyKeySwitch")
        .join("updates")
}

/// Remove helper copies and partial downloads left by an earlier update.
pub fn cleanup_stale() {
    let directory = updates_dir();
    let Ok(entries) = fs::read_dir(&directory) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let stale = name.starts_with("MyKeySwitch-helper-") || name.ends_with(".part");
        if !stale {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60));
        if old {
            let _ = fs::remove_file(path);
        }
    }
}

/// True when this executable lives in the per-user installation directory
/// registered by the Inno Setup package. Portable copies only get a notice.
pub fn is_installed() -> bool {
    let Some(location) = install_location() else {
        return false;
    };
    let (Ok(location), Ok(current)) = (fs::canonicalize(location), std::env::current_exe()) else {
        return false;
    };
    fs::canonicalize(current)
        .map(|current| current.starts_with(&location))
        .unwrap_or(false)
}

fn install_location() -> Option<PathBuf> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(UNINSTALL_KEY)
        .ok()?;
    let location: String = key.get_value("InstallLocation").ok()?;
    if location.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(location))
    }
}

fn installed_exe() -> Option<PathBuf> {
    if let Some(location) = install_location() {
        let candidate = location.join("MyKeySwitch.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let fallback = default_install_exe();
    fallback.is_file().then_some(fallback)
}

fn default_install_exe() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Programs")
        .join("MyKeySwitch")
        .join("MyKeySwitch.exe")
}

/// Copy the running executable to a helper name, wait for this process to
/// exit, install silently and restart the installed copy.
pub fn spawn_helper(installer: &Path) -> Result<()> {
    let directory = updates_dir();
    fs::create_dir_all(&directory)
        .with_context(|| format!("не удалось создать {}", directory.display()))?;
    let helper = directory.join(format!("MyKeySwitch-helper-{}.exe", std::process::id()));
    fs::copy(std::env::current_exe()?, &helper)
        .with_context(|| format!("не удалось скопировать helper в {}", helper.display()))?;

    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new(&helper)
        .arg("--apply-update")
        .arg(installer)
        .arg("--wait-pid")
        .arg(std::process::id().to_string())
        .current_dir(&directory)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .with_context(|| format!("не удалось запустить helper {}", helper.display()))?;
    log::info(&format!(
        "update helper started for {} (pid {})",
        installer.display(),
        std::process::id()
    ));
    Ok(())
}

pub fn helper_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--apply-update")
}

/// Handle `--apply-update <installer> --wait-pid <pid>`.
pub fn run_helper(args: &[String]) -> Result<()> {
    let installer = arg_value(args, "--apply-update")
        .ok_or_else(|| anyhow!("--apply-update требует путь к установщику"))?;
    let pid = arg_value(args, "--wait-pid")
        .and_then(|value| value.parse::<u32>().ok())
        .ok_or_else(|| anyhow!("--wait-pid требует числовой PID"))?;
    let installer = validate_installer_path(Path::new(&installer))?;

    log::info(&format!(
        "update helper: waiting for pid {pid}, installer {}",
        installer.display()
    ));
    wait_for_process(pid, Duration::from_secs(120))?;

    let result = Command::new(&installer)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CLOSEAPPLICATIONS",
        ])
        .status();
    match &result {
        Ok(status) => log::info(&format!("installer finished: {status}")),
        Err(error) => log::error(&format!("installer failed to start: {error}")),
    }

    if let Some(exe) = installed_exe() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match Command::new(&exe)
            .arg("--autostart")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(_) => log::info(&format!("restarted {}", exe.display())),
            Err(error) => log::error(&format!("restart failed: {error}")),
        }
    } else {
        log::error("update helper: installed MyKeySwitch.exe not found");
    }

    match result {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => bail!("установщик завершился с кодом {status}"),
        Err(error) => Err(error).context("не удалось запустить установщик"),
    }
}

fn validate_installer_path(path: &Path) -> Result<PathBuf> {
    let directory = fs::canonicalize(updates_dir()).context("папка обновлений не найдена")?;
    let installer = fs::canonicalize(path)
        .with_context(|| format!("установщик не найден: {}", path.display()))?;
    if !installer.starts_with(&directory) {
        bail!("установщик находится вне папки обновлений");
    }
    if installer.extension().and_then(|ext| ext.to_str()) != Some("exe") {
        bail!("установщик должен быть exe");
    }
    Ok(installer)
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn wait_for_process(pid: u32, timeout: Duration) -> Result<()> {
    let handle: HANDLE = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        // The process may have exited between spawning the helper and opening it.
        return Ok(());
    }
    let result = unsafe { WaitForSingleObject(handle, timeout.as_millis() as u32) };
    unsafe { CloseHandle(handle) };
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;
    match result {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => bail!("MyKeySwitch не завершился за отведённое время"),
        other => bail!("ожидание завершения MyKeySwitch: код {other}"),
    }
}

fn normalize_version(tag: &str) -> String {
    tag.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

fn is_newer(current: &str, remote: &str) -> bool {
    let (Some(current), Some(remote)) = (
        version_parts(current),
        version_parts(&normalize_version(remote)),
    ) else {
        return false;
    };
    let length = current.len().max(remote.len());
    for index in 0..length {
        let left = current.get(index).copied().unwrap_or(0);
        let right = remote.get(index).copied().unwrap_or(0);
        if right != left {
            return right > left;
        }
    }
    false
}

fn version_parts(text: &str) -> Option<Vec<u64>> {
    let core = text
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?
        .trim();
    if core.is_empty() {
        return None;
    }
    let parts: Vec<u64> = core
        .split('.')
        .map(|part| part.parse::<u64>())
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    (!parts.is_empty()).then_some(parts)
}

fn safe_file_part(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "update".to_string()
    } else {
        cleaned
    }
}

fn sha256_hex(bytes: &[u8]) -> Result<String> {
    let mut algorithm = null_mut();
    let status =
        unsafe { BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_SHA256_ALGORITHM, null(), 0) };
    if status < 0 {
        bail!("BCryptOpenAlgorithmProvider: 0x{status:08X}");
    }
    let mut digest = [0u8; 32];
    let status = unsafe {
        BCryptHash(
            algorithm,
            null(),
            0,
            bytes.as_ptr(),
            bytes.len() as u32,
            digest.as_mut_ptr(),
            digest.len() as u32,
        )
    };
    unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
    if status < 0 {
        bail!("BCryptHash: 0x{status:08X}");
    }
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

struct HttpHandle(*mut c_void);

impl Drop for HttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn http_get(url: &str, accept: &str, max_bytes: usize) -> Result<(u32, Vec<u8>)> {
    let (host, port, path) = split_url(url)?;
    let agent = win32::to_wide(USER_AGENT);
    let session = HttpHandle(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        )
    });
    if session.0.is_null() {
        bail!("WinHttpOpen: {}", win32::last_error_text());
    }
    unsafe {
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 30_000);
    }

    let host_wide = win32::to_wide(&host);
    let connect = HttpHandle(unsafe { WinHttpConnect(session.0, host_wide.as_ptr(), port, 0) });
    if connect.0.is_null() {
        bail!("WinHttpConnect: {}", win32::last_error_text());
    }
    let verb = win32::to_wide("GET");
    let path_wide = win32::to_wide(&path);
    let request = HttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path_wide.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if request.0.is_null() {
        bail!("WinHttpOpenRequest: {}", win32::last_error_text());
    }

    let headers = win32::to_wide(&format!("Accept: {accept}\r\nCache-Control: no-cache\r\n"));
    let sent =
        unsafe { WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, null(), 0, 0, 0) };
    if sent == 0 {
        bail!("WinHttpSendRequest: {}", win32::last_error_text());
    }
    let received = unsafe { WinHttpReceiveResponse(request.0, null_mut()) };
    if received == 0 {
        bail!("WinHttpReceiveResponse: {}", win32::last_error_text());
    }

    let mut status = 0u32;
    let mut length = std::mem::size_of::<u32>() as u32;
    let queried = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut length,
            null_mut(),
        )
    };
    if queried == 0 {
        status = 0;
    }

    let mut body = Vec::new();
    loop {
        let mut buffer = [0u8; 64 * 1024];
        let mut read = 0u32;
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
        };
        if ok == 0 {
            bail!("WinHttpReadData: {}", win32::last_error_text());
        }
        if read == 0 {
            break;
        }
        if body.len() + read as usize > max_bytes {
            bail!("ответ превышает допустимый размер");
        }
        body.extend_from_slice(&buffer[..read as usize]);
    }
    Ok((status, body))
}

fn split_url(url: &str) -> Result<(String, u16, String)> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| anyhow!("поддерживается только https"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains('@') || authority.contains('[') {
        bail!("некорректный адрес {url}");
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => {
            let port = port
                .parse::<u16>()
                .with_context(|| format!("некорректный порт в {url}"))?;
            (host, port)
        }
        None => (authority, INTERNET_DEFAULT_HTTPS_PORT),
    };
    if host.is_empty() || host.contains('\\') || host.chars().any(char::is_whitespace) {
        bail!("некорректный хост в {url}");
    }
    let mut path = if end < rest.len() {
        rest[end..].to_string()
    } else {
        "/".to_string()
    };
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    if let Some(fragment) = path.find('#') {
        path.truncate(fragment);
    }
    Ok((host.to_string(), port, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("1.9.9", "1.10.0"));
        assert!(!is_newer("0.2.0", "v0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
    }

    #[test]
    fn validates_repository_names() {
        assert!(validate_repo("owner/repo").is_ok());
        assert!(validate_repo("owner/repo/extra").is_err());
        assert!(validate_repo("owner").is_err());
        assert!(validate_repo("own er/repo").is_err());
    }

    #[test]
    fn splits_https_urls() {
        let (host, port, path) =
            split_url("https://api.github.com/repos/a/b/releases/latest").unwrap();
        assert_eq!(host, "api.github.com");
        assert_eq!(port, 443);
        assert_eq!(path, "/repos/a/b/releases/latest");

        let (_, _, path) = split_url("https://example.com").unwrap();
        assert_eq!(path, "/");
        assert!(split_url("http://example.com").is_err());
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parses_checksum_files() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(is_sha256(digest));
        assert!(!is_sha256("xyz"));
    }

    #[test]
    #[ignore = "requires network access"]
    fn live_github_api_responds() {
        let (status, body) = http_get(
            "https://api.github.com/repos/BurntSushi/ripgrep/releases/latest",
            "application/vnd.github+json",
            MAX_API_BYTES,
        )
        .expect("GitHub API request");
        assert_eq!(status, 200);
        let release: Release = serde_json::from_slice(&body).expect("release JSON");
        assert!(!release.tag_name.is_empty());
        assert!(!release.assets.is_empty());
    }

    #[test]
    #[ignore = "requires network access and downloads a third-party installer"]
    fn live_release_download_verifies_sha256() {
        let repo = "notepad-plus-plus/notepad-plus-plus";
        let (status, body) = http_get(
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
            "application/vnd.github+json",
            MAX_API_BYTES,
        )
        .expect("GitHub API request");
        assert_eq!(status, 200);
        let release: Release = serde_json::from_slice(&body).expect("release JSON");
        let asset = release
            .assets
            .iter()
            .find(|asset| {
                asset.name.ends_with(".exe")
                    && asset
                        .digest
                        .as_deref()
                        .is_some_and(|digest| digest.starts_with("sha256:"))
            })
            .expect("installer asset with digest");
        let expected = asset
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .expect("sha256 digest")
            .to_string();

        let directory =
            std::env::temp_dir().join(format!("mykeyswitch-update-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        std::env::set_var("MYKEYSWITCH_UPDATE_DIR", &directory);
        let info = check(repo, &asset.name)
            .expect("update check")
            .expect("newer release");
        assert!(info.installer.starts_with(&directory));
        assert!(info.installer.is_file());
        assert_eq!(info.sha256, expected);
        std::env::remove_var("MYKEYSWITCH_UPDATE_DIR");
        let _ = fs::remove_dir_all(&directory);
    }
}
