use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_PAUSE,
};

use crate::snippets::{self, Snippet};

pub const CONFIG_VERSION: u32 = 2;
pub const CONFIG_BACKUP_KEEP: usize = 10;

/// Public repository used for automatic updates. Forks should change it here.
pub const UPDATE_REPO: &str = "Blackshov/MyKeySwitch";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Modifiers {
    pub fn any(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    pub fn to_win32(self) -> u32 {
        let mut flags = 0;
        if self.ctrl {
            flags |= MOD_CONTROL;
        }
        if self.alt {
            flags |= MOD_ALT;
        }
        if self.shift {
            flags |= MOD_SHIFT;
        }
        if self.win {
            flags |= MOD_WIN;
        }
        flags
    }

    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.win {
            parts.push("Win");
        }
        parts.join("+")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Hotkey {
    #[serde(default)]
    pub vk: u32,
    #[serde(default)]
    pub modifiers: Modifiers,
}

impl Hotkey {
    pub const fn new(vk: u32, ctrl: bool, alt: bool, shift: bool, win: bool) -> Self {
        Self {
            vk,
            modifiers: Modifiers {
                ctrl,
                alt,
                shift,
                win,
            },
        }
    }

    pub fn is_empty(&self) -> bool {
        self.vk == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModifierAction {
    #[default]
    Off,
    SwitchLayout,
    TranslateWord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayIndicator {
    #[default]
    Flags,
    Letters,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Autocorrect {
    pub enabled: bool,
    pub pause_ms: u32,
    pub early_switch: bool,
    pub early_threshold: usize,
    pub use_context: bool,
    pub correct_typos: bool,
    pub fix_double_caps: bool,
    pub telegram_at: bool,
    pub manual_key: Hotkey,
    pub single_shift: ModifierAction,
    pub single_ctrl: ModifierAction,
    pub double_shift: bool,
    pub both_shift_toggle: bool,
    pub undo_timeout_ms: u32,
    pub undo_hotkey: Hotkey,
    pub suspend_hotkey: Hotkey,
    pub selection_layout_hotkey: Hotkey,
    pub selection_case_hotkey: Hotkey,
    pub selection_translit_hotkey: Hotkey,
}

impl Default for Autocorrect {
    fn default() -> Self {
        Self {
            enabled: true,
            pause_ms: 700,
            early_switch: true,
            early_threshold: 4,
            use_context: true,
            correct_typos: true,
            fix_double_caps: true,
            telegram_at: true,
            manual_key: Hotkey::new(VK_PAUSE as u32, false, false, false, false),
            single_shift: ModifierAction::Off,
            single_ctrl: ModifierAction::Off,
            double_shift: true,
            both_shift_toggle: true,
            undo_timeout_ms: 10_000,
            undo_hotkey: Hotkey::new(b'Z' as u32, true, true, false, false),
            suspend_hotkey: Hotkey::new(b'P' as u32, true, true, false, false),
            selection_layout_hotkey: Hotkey::new(b'1' as u32, true, true, false, false),
            selection_case_hotkey: Hotkey::new(b'2' as u32, true, true, false, false),
            selection_translit_hotkey: Hotkey::new(b'3' as u32, true, true, false, false),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Exceptions {
    pub enabled: bool,
    pub processes: Vec<String>,
    pub words: Vec<String>,
    #[serde(skip)]
    known_processes: BTreeSet<String>,
    #[serde(skip)]
    known_words: BTreeSet<String>,
}

impl Default for Exceptions {
    fn default() -> Self {
        let mut exceptions = Self {
            enabled: true,
            processes: vec![
                "mykeyswitch.exe".to_string(),
                "keepass.exe".to_string(),
                "keepassxc.exe".to_string(),
                "1password.exe".to_string(),
                "bitwarden.exe".to_string(),
                "dashlane.exe".to_string(),
                "lastpass.exe".to_string(),
                "enpass.exe".to_string(),
                "roboform.exe".to_string(),
                "keeper.exe".to_string(),
                "protonpass.exe".to_string(),
                "mstsc.exe".to_string(),
            ],
            words: Vec::new(),
            known_processes: BTreeSet::new(),
            known_words: BTreeSet::new(),
        };
        exceptions.rebuild_cache();
        exceptions
    }
}

impl Exceptions {
    pub fn rebuild_cache(&mut self) {
        self.known_processes = self
            .processes
            .iter()
            .map(|name| normalize_process(name))
            .filter(|name| !name.is_empty())
            .collect();
        self.known_words = self
            .words
            .iter()
            .map(|word| normalize_word(word))
            .filter(|word| !word.is_empty())
            .collect();
    }

    pub fn contains_process(&self, executable: &str) -> bool {
        self.known_processes
            .contains(&normalize_process(executable))
    }

    pub fn add_process(&mut self, executable: &str) {
        let normalized = normalize_process(executable);
        if normalized.is_empty() || self.known_processes.contains(&normalized) {
            return;
        }
        self.processes.push(executable.trim().to_string());
        self.rebuild_cache();
    }

    pub fn remove_process(&mut self, executable: &str) {
        let normalized = normalize_process(executable);
        if normalized.is_empty() {
            return;
        }
        self.processes
            .retain(|entry| normalize_process(entry) != normalized);
        self.rebuild_cache();
    }

    pub fn add_word(&mut self, word: &str) {
        let normalized = normalize_word(word);
        if normalized.is_empty() || self.known_words.contains(&normalized) {
            return;
        }
        self.words.push(word.trim().to_string());
        self.rebuild_cache();
    }

    pub fn is_process_excepted(&self, executable: &str) -> bool {
        self.enabled && self.contains_process(executable)
    }

    #[cfg(test)]
    pub fn is_word_excepted(&self, word: &str) -> bool {
        self.enabled && self.known_words.contains(&normalize_word(word))
    }
}

fn normalize_process(name: &str) -> String {
    let trimmed = name.trim();
    let file = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_lowercase();
    file
}

fn normalize_word(word: &str) -> String {
    word.trim().to_lowercase().replace('ё', "е")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Rules {
    /// Word -> preferred layout ("ru" or "en"). A double press of the manual key
    /// adds or changes an entry.
    pub layout_rules: BTreeMap<String, String>,
    /// Known non-dictionary words for the local correction engine.
    pub custom_words: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub enabled: bool,
    pub limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            enabled: true,
            limit: crate::history::DEFAULT_LIMIT,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Notifications {
    pub enabled: bool,
    pub sound: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            enabled: true,
            sound: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    pub enabled: bool,
    pub check_interval_hours: u32,
    pub install_on_exit: bool,
    /// File name of the Inno Setup installer attached to a release.
    pub installer_name: String,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            enabled: true,
            check_interval_hours: 24,
            install_on_exit: true,
            installer_name: "MyKeySwitch-Setup.exe".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Interface {
    pub theme: ThemeMode,
    pub tray_indicator: TrayIndicator,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    /// Logical client size at 96 DPI; scaled to the current monitor DPI on restore.
    pub window_width: Option<i32>,
    pub window_height: Option<i32>,
    /// Whether the settings window was maximized when its state was saved.
    pub window_maximized: bool,
    /// Stable UI page key: layouts, autocorrect, exceptions, data, interface, guide.
    pub settings_tab: String,
    /// Stable data page key: history, rules, words, snippets.
    pub data_mode: String,
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            tray_indicator: TrayIndicator::Flags,
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            window_maximized: false,
            settings_tab: "layouts".to_string(),
            data_mode: "history".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    pub stamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub hotkeys: BTreeMap<String, Hotkey>,
    pub autocorrect: Autocorrect,
    pub exceptions: Exceptions,
    pub rules: Rules,
    pub snippets: Vec<Snippet>,
    pub history: History,
    pub notifications: Notifications,
    pub updates: Updates,
    pub interface: Interface,
    #[serde(skip)]
    pub migrated_from_v1: bool,
    #[serde(skip)]
    pub new_install: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            hotkeys: BTreeMap::new(),
            autocorrect: Autocorrect::default(),
            exceptions: Exceptions::default(),
            rules: Rules::default(),
            snippets: Vec::new(),
            history: History::default(),
            notifications: Notifications::default(),
            updates: Updates::default(),
            interface: Interface::default(),
            migrated_from_v1: false,
            new_install: true,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        if let Ok(path) = std::env::var("MYKEYSWITCH_CONFIG") {
            if !path.trim().is_empty() {
                return PathBuf::from(path);
            }
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("MyKeySwitch")
            .join("config.json")
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::path())
    }

    pub fn load_from_path(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Self::default();
            }
            Err(err) => {
                crate::log::error(&format!("config read failed: {err}"));
                return Self::default();
            }
        };

        match serde_json::from_str::<Self>(&text) {
            Ok(mut config) => {
                if config.version < 2 {
                    config.version = CONFIG_VERSION;
                    config.migrated_from_v1 = true;
                    // Do not surprise existing users: autocorrect starts disabled
                    // after an upgrade and is enabled on the settings page.
                    config.autocorrect.enabled = false;
                }
                config.exceptions.rebuild_cache();
                config.snippets = snippets::sanitize_list(&config.snippets);
                config.history.limit = crate::history::clamp_limit(config.history.limit);
                config
            }
            Err(err) => {
                let backup = match backup_rename(path, CONFIG_BACKUP_KEEP) {
                    Ok(backup) => backup,
                    Err(backup_err) => {
                        crate::log::error(&format!("config backup failed: {backup_err}"));
                        None
                    }
                };
                match backup {
                    Some(backup) => crate::log::error(&format!(
                        "config parse failed ({err}), backup: {}",
                        backup.display()
                    )),
                    None => crate::log::error(&format!(
                        "config parse failed ({err}), backup could not be created"
                    )),
                }
                Self::default()
            }
        }
    }

    /// Parse settings imported from a user-selected JSON file without touching
    /// the real config on disk. Applies the same v1 migration as load and
    /// rejects malformed hotkeys or files that contain no settings at all.
    pub fn parse_import(text: &str) -> anyhow::Result<Self> {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|err| anyhow::anyhow!("Файл не является корректным JSON: {err}"))?;
        let Some(object) = value.as_object() else {
            anyhow::bail!("Корневой элемент должен быть объектом JSON.");
        };
        const KNOWN_FIELDS: [&str; 10] = [
            "version",
            "hotkeys",
            "autocorrect",
            "exceptions",
            "rules",
            "snippets",
            "history",
            "notifications",
            "updates",
            "interface",
        ];
        if !KNOWN_FIELDS.iter().any(|key| object.contains_key(*key)) {
            anyhow::bail!("В файле не найдено ни одной настройки MyKeySwitch.");
        }
        let mut config: Self = serde_json::from_value(value)
            .map_err(|err| anyhow::anyhow!("Не удалось прочитать настройки: {err}"))?;
        if config.version < 2 {
            config.version = CONFIG_VERSION;
            config.migrated_from_v1 = true;
            config.autocorrect.enabled = false;
        }
        for (klid, hotkey) in &config.hotkeys {
            crate::hotkeys::validate(hotkey)
                .map_err(|error| anyhow::anyhow!("Некорректное сочетание для {klid}: {error}"))?;
        }
        config.exceptions.rebuild_cache();
        config.snippets = snippets::validate_list(&config.snippets)
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        config.history.limit = crate::history::clamp_limit(config.history.limit);
        config.new_install = false;
        Ok(config)
    }

    pub fn save(&mut self) -> anyhow::Result<()> {
        self.exceptions.rebuild_cache();
        self.save_to_path(&Self::path())
    }

    pub fn save_to_path(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, text)?;
        match fs::rename(&tmp, path) {
            Ok(()) => Ok(()),
            Err(first) => {
                // Some Windows configurations refuse replacing an existing file.
                let _ = fs::remove_file(path);
                fs::rename(&tmp, path).map_err(|second| {
                    anyhow::anyhow!("не удалось сохранить конфиг: {first}; повтор: {second}")
                })
            }
        }
    }
}

fn backup_stamp_for(path: &Path, file_name: &str) -> Option<u64> {
    let base = path.file_name()?.to_str()?;
    let prefix = format!("{base}.bak-");
    let suffix = file_name.strip_prefix(&prefix)?;
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok()
}

fn backup_path(path: &Path, stamp: u64) -> PathBuf {
    let base = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.json");
    path.with_file_name(format!("{base}.bak-{stamp}"))
}

fn next_backup_path(path: &Path) -> PathBuf {
    let mut stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    loop {
        let candidate = backup_path(path, stamp);
        if !candidate.exists() {
            return candidate;
        }
        stamp = stamp.saturating_add(1);
    }
}

/// Backup files for `path`, newest first. Only names matching
/// `<name>.bak-<digits>` are included.
pub fn list_backups(path: &Path) -> Vec<Backup> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut backups = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        let Some(stamp_ms) = backup_stamp_for(path, file_name) else {
            continue;
        };
        let backup_path = entry.path();
        if backup_path.is_file() {
            backups.push(Backup {
                path: backup_path,
                stamp_ms,
            });
        }
    }
    backups.sort_by(|left, right| {
        right
            .stamp_ms
            .cmp(&left.stamp_ms)
            .then_with(|| right.path.cmp(&left.path))
    });
    backups
}

fn prune_backups(path: &Path, keep: usize) {
    let keep = keep.max(1);
    for backup in list_backups(path).into_iter().skip(keep) {
        if let Err(error) = fs::remove_file(&backup.path) {
            crate::log::error(&format!(
                "config backup rotation failed for {}: {error}",
                backup.path.display()
            ));
        }
    }
}

/// Copy `path` to the next `config.json.bak-<timestamp>` name and rotate old
/// copies. Returns `None` when there is no source file yet.
pub fn backup_copy(path: &Path, keep: usize) -> std::io::Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let backup = next_backup_path(path);
    fs::copy(path, &backup)?;
    prune_backups(path, keep);
    Ok(Some(backup))
}

/// Move a damaged file aside under a backup name and rotate old copies.
pub fn backup_rename(path: &Path, keep: usize) -> std::io::Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let backup = next_backup_path(path);
    fs::rename(path, &backup)?;
    prune_backups(path, keep);
    Ok(Some(backup))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "mykeyswitch-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    #[test]
    fn parses_documented_example() {
        let text = r#"{
          "version": 1,
          "hotkeys": {
            "00000419": { "vk": 49, "modifiers": { "ctrl": true, "alt": true } },
            "00000409": { "vk": 50, "modifiers": { "ctrl": true, "alt": true } }
          }
        }"#;
        let config: Config = serde_json::from_str(text).expect("valid config");
        assert_eq!(config.hotkeys.len(), 2);
        let ru = config.hotkeys.get("00000419").expect("ru hotkey");
        assert_eq!(ru.vk, 49);
        assert!(ru.modifiers.ctrl && ru.modifiers.alt);
        assert!(!ru.modifiers.shift && !ru.modifiers.win);
    }

    #[test]
    fn ignores_unknown_fields_and_defaults_modifiers() {
        let text = r#"{
          "version": 1,
          "future": true,
          "hotkeys": { "00000409": { "vk": 65, "future": 1 } }
        }"#;
        let config: Config = serde_json::from_str(text).expect("valid config");
        let us = config.hotkeys.get("00000409").expect("us hotkey");
        assert_eq!(us.vk, 65);
        assert_eq!(us.modifiers, Modifiers::default());
    }

    #[test]
    fn modifiers_map_to_win32_flags() {
        let mods = Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
            win: true,
        };
        assert_eq!(mods.to_win32(), MOD_CONTROL | MOD_ALT | MOD_WIN);
        assert_eq!(mods.label(), "Ctrl+Alt+Win");
    }

    #[test]
    fn saves_and_loads_roundtrip() {
        let dir = temp_path("roundtrip");
        let path = dir.join("config.json");
        let mut config = Config::default();
        config.hotkeys.insert(
            "00000419".to_string(),
            Hotkey {
                vk: 49,
                modifiers: Modifiers {
                    ctrl: true,
                    alt: true,
                    shift: false,
                    win: false,
                },
            },
        );
        config.autocorrect.pause_ms = 900;
        config.save_to_path(&path).expect("save");
        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded.hotkeys.len(), 1);
        assert_eq!(
            loaded.hotkeys.get("00000419").copied(),
            config.hotkeys.get("00000419").copied()
        );
        assert_eq!(loaded.autocorrect.pause_ms, 900);
        assert_eq!(loaded.version, CONFIG_VERSION);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backs_up_corrupt_config() {
        let dir = temp_path("corrupt");
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        fs::write(&path, "{ this is not json").expect("write corrupt config");

        let config = Config::load_from_path(&path);
        assert!(config.hotkeys.is_empty());
        assert!(!path.exists());

        let backups: Vec<_> = fs::read_dir(&dir)
            .expect("read temp dir")
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("config.json.bak-")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backup_copy_rotates_to_newest_ten_and_ignores_foreign_files() {
        let dir = temp_path("rotation");
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        fs::write(&path, "current").expect("write config");
        for stamp in (1000..=1200).step_by(20) {
            fs::write(dir.join(format!("config.json.bak-{stamp}")), "old").expect("write backup");
        }
        fs::write(dir.join("config.json.bak-abc"), "foreign").expect("write foreign backup");
        fs::write(dir.join("other.json.bak-9999"), "foreign").expect("write other backup");

        let created = backup_copy(&path, CONFIG_BACKUP_KEEP)
            .expect("backup")
            .expect("path");
        assert!(created.exists());
        assert_eq!(
            fs::read_to_string(&created).expect("read backup"),
            "current"
        );

        let backups = list_backups(&path);
        assert_eq!(backups.len(), CONFIG_BACKUP_KEEP);
        assert_eq!(backups[0].path, created);
        assert!(backups
            .windows(2)
            .all(|pair| pair[0].stamp_ms > pair[1].stamp_ms));
        assert!(!dir.join("config.json.bak-1000").exists());
        assert!(!dir.join("config.json.bak-1020").exists());
        assert!(dir.join("config.json.bak-1040").exists());
        assert!(dir.join("config.json.bak-1200").exists());
        assert!(dir.join("config.json.bak-abc").exists());
        assert!(dir.join("other.json.bak-9999").exists());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backup_copy_missing_source_returns_none() {
        let path = temp_path("missing-backup").join("config.json");
        assert!(backup_copy(&path, CONFIG_BACKUP_KEEP)
            .expect("backup call")
            .is_none());
    }

    #[test]
    fn interface_window_and_page_memory_roundtrip() {
        let dir = temp_path("interface-memory");
        let path = dir.join("config.json");
        let mut config = Config::default();
        config.interface.window_x = Some(-1200);
        config.interface.window_y = Some(48);
        config.interface.window_width = Some(940);
        config.interface.window_height = Some(720);
        config.interface.window_maximized = true;
        config.interface.settings_tab = "data".to_string();
        config.interface.data_mode = "rules".to_string();
        config.save_to_path(&path).expect("save");

        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded.interface.window_x, Some(-1200));
        assert_eq!(loaded.interface.window_y, Some(48));
        assert_eq!(loaded.interface.window_width, Some(940));
        assert_eq!(loaded.interface.window_height, Some(720));
        assert!(loaded.interface.window_maximized);
        assert_eq!(loaded.interface.settings_tab, "data");
        assert_eq!(loaded.interface.data_mode, "rules");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn v1_config_migrates_with_autocorrect_disabled() {
        let dir = temp_path("migrate");
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.json");
        fs::write(
            &path,
            r#"{"version":1,"hotkeys":{"00000419":{"vk":49,"modifiers":{"ctrl":true}}}}"#,
        )
        .expect("write v1");

        let config = Config::load_from_path(&path);
        assert_eq!(config.version, CONFIG_VERSION);
        assert!(config.migrated_from_v1);
        assert!(!config.autocorrect.enabled);
        assert_eq!(config.autocorrect.pause_ms, 700);
        assert_eq!(config.hotkeys.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn updates_use_the_embedded_repository() {
        let config = Config::default();
        assert!(config.updates.enabled);
        assert_eq!(UPDATE_REPO, "Blackshov/MyKeySwitch");
    }

    #[test]
    fn old_update_repo_field_is_ignored() {
        let text = r#"{"version":2,"updates":{"repo":"old/repo","enabled":false}}"#;
        let config: Config = serde_json::from_str(text).expect("valid config");
        assert!(!config.updates.enabled);
        assert_eq!(config.updates.check_interval_hours, 24);
    }

    #[test]
    fn missing_config_is_new_install_with_autocorrect_enabled() {
        let path = temp_path("fresh").join("config.json");
        let config = Config::load_from_path(&path);
        assert!(config.new_install);
        assert!(config.autocorrect.enabled);
        assert_eq!(config.version, CONFIG_VERSION);
    }

    #[test]
    fn exception_matching_normalizes_case_paths_and_yo() {
        let mut exceptions = Exceptions::default();
        exceptions.words.push("Ёлка".to_string());
        exceptions.processes.push(r"C:\Tools\MyApp.exe".to_string());
        exceptions.rebuild_cache();
        assert!(exceptions.is_word_excepted("елка"));
        assert!(exceptions.is_process_excepted("myapp.exe"));
        assert!(!exceptions.is_process_excepted("other.exe"));
    }

    #[test]
    fn process_exceptions_can_be_added_and_removed_by_path_or_name() {
        let mut exceptions = Exceptions::default();
        exceptions.add_process(r"C:\Games\My Game\game.exe");
        assert!(exceptions.contains_process("GAME.EXE"));
        exceptions.add_process("game.exe");
        assert_eq!(
            exceptions
                .processes
                .iter()
                .filter(|entry| normalize_process(entry) == "game.exe")
                .count(),
            1
        );
        exceptions.remove_process(r"D:\Other\GAME.exe");
        assert!(!exceptions.contains_process("game.exe"));
    }

    #[test]
    fn parse_import_accepts_valid_config_and_rejects_broken_or_empty_files() {
        let valid = r#"{"version":2,"hotkeys":{"00000419":{"vk":49,"modifiers":{"ctrl":true,"alt":true}}},"autocorrect":{"pause_ms":900}}"#;
        let config = Config::parse_import(valid).expect("valid import");
        assert_eq!(config.autocorrect.pause_ms, 900);
        assert_eq!(config.hotkeys.len(), 1);
        assert!(!config.new_install);

        assert!(Config::parse_import("{ not json").is_err());
        assert!(Config::parse_import("[]").is_err());
        assert!(Config::parse_import("{}").is_err());

        let bad_hotkey =
            r#"{"version":2,"hotkeys":{"00000419":{"vk":0,"modifiers":{"ctrl":true}}}}"#;
        assert!(Config::parse_import(bad_hotkey).is_err());
    }

    #[test]
    fn parse_import_migrates_v1_with_autocorrect_disabled() {
        let config = Config::parse_import(
            r#"{"version":1,"hotkeys":{"00000419":{"vk":49,"modifiers":{"ctrl":true}}}}"#,
        )
        .expect("v1 import");
        assert_eq!(config.version, CONFIG_VERSION);
        assert!(config.migrated_from_v1);
        assert!(!config.autocorrect.enabled);
        assert_eq!(config.hotkeys.len(), 1);
    }

    #[test]
    fn snippets_roundtrip_and_load_sanitizes() {
        let dir = temp_path("snippets");
        let path = dir.join("config.json");
        let config = Config {
            snippets: vec![
                Snippet::new(";sig", "line1\nline2"),
                Snippet {
                    trigger: "off".to_string(),
                    replacement: "disabled".to_string(),
                    enabled: false,
                },
            ],
            ..Config::default()
        };
        config.save_to_path(&path).expect("save");
        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded.snippets, config.snippets);

        fs::write(
            &path,
            r#"{"version":2,"snippets":[
                {"trigger":" ;ok ","replacement":"yes\r\nno","enabled":false},
                {"trigger":";ok","replacement":"duplicate"},
                {"trigger":"bad space","replacement":"no"},
                {"trigger":";empty","replacement":"\u0007"},
                {"trigger":";missing-enabled","replacement":"ok"}
            ]}"#,
        )
        .expect("write config");
        let loaded = Config::load_from_path(&path);
        assert_eq!(
            loaded.snippets,
            vec![
                Snippet {
                    trigger: ";ok".to_string(),
                    replacement: "yes\nno".to_string(),
                    enabled: false,
                },
                Snippet::new(";missing-enabled", "ok"),
            ]
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn parse_import_recognizes_and_strictly_validates_snippets() {
        let imported =
            Config::parse_import(r#"{"snippets":[{"trigger":" ;sig ","replacement":"a\r\nb"}]}"#)
                .expect("snippets-only import");
        assert_eq!(imported.snippets, vec![Snippet::new(";sig", "a\nb")]);

        assert!(Config::parse_import(r#"{"snippets":[]}"#).is_ok());
        assert!(Config::parse_import(
            r#"{"snippets":[{"trigger":"bad space","replacement":"x"}]}"#
        )
        .is_err());
        assert!(Config::parse_import(
            r#"{"snippets":[{"trigger":"a","replacement":"x"},{"trigger":" a ","replacement":"y"}]}"#
        )
        .is_err());
        assert!(
            Config::parse_import(r#"{"snippets":[{"trigger":"a","replacement":"\u0007"}]}"#)
                .is_err()
        );
    }
}
