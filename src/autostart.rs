use std::io::ErrorKind;

use winreg::enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE};
use winreg::RegKey;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const VALUE_NAME: &str = "MyKeySwitch";

pub fn command_line() -> anyhow::Result<String> {
    let exe = std::env::current_exe()?;
    Ok(format!("\"{}\" --autostart", exe.display()))
}

pub fn is_enabled() -> bool {
    is_registered() && !is_disabled_by_windows()
}

fn is_registered() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(VALUE_NAME))
        .is_ok()
}

fn is_disabled_by_windows() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(APPROVED_KEY, KEY_QUERY_VALUE)
        .ok()
        .and_then(|key| key.get_raw_value(VALUE_NAME).ok())
        .map(|value| approval_is_disabled(&value.bytes))
        .unwrap_or(false)
}

fn approval_is_disabled(bytes: &[u8]) -> bool {
    // Windows пишет 03 в первый байт StartupApproved, когда пользователь
    // отключает приложение в «Параметры → Приложения → Автозапуск».
    bytes.first() == Some(&3)
}

pub fn current_value() -> Option<String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .ok()
        .and_then(|key| key.get_value::<String, _>(VALUE_NAME).ok())
}

pub fn set_enabled(enabled: bool) -> anyhow::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY)?;
    if enabled {
        key.set_value(VALUE_NAME, &command_line()?)?;
    } else {
        delete_value_if_present(&key)?;
    }
    clear_startup_approval()?;
    Ok(())
}

fn delete_value_if_present(key: &RegKey) -> std::io::Result<()> {
    match key.delete_value(VALUE_NAME) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

fn clear_startup_approval() -> std::io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = match hkcu.open_subkey_with_flags(APPROVED_KEY, KEY_SET_VALUE) {
        Ok(key) => key,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    delete_value_if_present(&key)
}

#[cfg(test)]
mod tests {
    use super::approval_is_disabled;

    #[test]
    fn startup_approval_flags() {
        assert!(approval_is_disabled(&[3, 0, 0, 0]));
        assert!(!approval_is_disabled(&[2, 0, 0, 0]));
        assert!(!approval_is_disabled(&[]));
    }
}
