use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewWindow};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HKL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsIconic, IsWindow, IsZoomed,
    PostMessageW, PostQuitMessage, RegisterWindowMessageW, SetTimer, SetWindowLongPtrW,
    TranslateMessage, CREATESTRUCTW, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, MSG, WINDOWPLACEMENT,
    WM_APP, WM_CLOSE, WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MBUTTONUP,
    WM_NCCREATE, WM_QUERYENDSESSION, WM_RBUTTONUP, WM_TIMER, WPF_RESTORETOMAXIMIZED,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use crate::autostart;
use crate::config::{
    self, Config, Hotkey, ModifierAction, ThemeMode, TrayIndicator, UPDATE_REPO,
};
use crate::dictionary;
use crate::flags::{self, FlagCache};
use crate::guide;
use crate::history;
use crate::hotkeys;
use crate::input;
use crate::layouts::{self, Layout};
use crate::log;
use crate::processes;
use crate::selection;
use crate::snippets;
use crate::theme;
use crate::tray;
use crate::undo_button;
use crate::update;
use crate::win32;

pub const HIDDEN_CLASS: &str = "MyKeySwitch.HiddenWindow";
const TIMER_POLL: usize = 1;
const WINDOW_TITLE: &str = "MyKeySwitch";
const HOTKEY_ID_BASE: i32 = 1000;
const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;
const DATA_HISTORY_VISIBLE_LIMIT: usize = 500;
pub const WM_APP_REQUEST: u32 = WM_APP + 10;

/// Set by the Tauri close handler so the following focus-loss event does not
/// replace the silent close cancellation with the "window lost focus" status.
pub static SUPPRESS_FOCUS_LOST: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKey {
    Manual,
    Undo,
    Suspend,
    SelectionLayout,
    SelectionCase,
    SelectionTranslit,
}

impl ActionKey {
    pub fn capture_token(self) -> &'static str {
        match self {
            Self::Manual => "action:manual",
            Self::Undo => "action:undo",
            Self::Suspend => "action:suspend",
            Self::SelectionLayout => "action:selection-layout",
            Self::SelectionCase => "action:selection-case",
            Self::SelectionTranslit => "action:selection-translit",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "action:manual" => Some(Self::Manual),
            "action:undo" => Some(Self::Undo),
            "action:suspend" => Some(Self::Suspend),
            "action:selection-layout" => Some(Self::SelectionLayout),
            "action:selection-case" => Some(Self::SelectionCase),
            "action:selection-translit" => Some(Self::SelectionTranslit),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "исправление слова",
            Self::Undo => "отмена",
            Self::Suspend => "пауза автокоррекции",
            Self::SelectionLayout => "другая раскладка",
            Self::SelectionCase => "регистр",
            Self::SelectionTranslit => "транслитерация",
        }
    }
}

pub struct CoreRequest {
    pub action: String,
    pub payload: Value,
    pub reply: Sender<Result<Value, String>>,
}

#[derive(Clone)]
pub struct CoreClient {
    pub tx: Sender<CoreRequest>,
    pub hwnd: isize,
}

impl CoreClient {
    pub fn call(&self, action: &str, payload: Value) -> Result<Value, String> {
        send_request(&self.tx, self.hwnd, action, payload)
    }
}

pub fn send_request(
    tx: &Sender<CoreRequest>,
    hwnd: isize,
    action: &str,
    payload: Value,
) -> Result<Value, String> {
    let (reply_tx, reply_rx) = mpsc::channel();
    tx.send(CoreRequest {
        action: action.to_string(),
        payload,
        reply: reply_tx,
    })
    .map_err(|_| "Приложение закрывается.".to_string())?;
    let posted = unsafe { PostMessageW(hwnd as HWND, WM_APP_REQUEST, 0, 0) };
    if posted == 0 {
        return Err("Окно приложения недоступно.".to_string());
    }
    reply_rx
        .recv()
        .map_err(|_| "Приложение закрывается.".to_string())?
}

#[derive(Clone)]
pub struct InitInfo {
    pub interface: crate::config::Interface,
}

pub struct Core {
    pub hidden: HWND,
    pub app: AppHandle,
    pub config: Config,
    pub layouts: Vec<Layout>,
    pub layouts_source: String,
    pub layouts_signature: String,
    pub layout_poll_ticks: u32,
    pub current_klid: Option<String>,
    pub current_hkl: HKL,
    pub flags: FlagCache,
    pub process_icons: processes::IconCache,
    pub exception_processes: Vec<processes::ProcessEntry>,
    pub hotkey_ids: BTreeMap<i32, String>,
    pub hotkey_errors: BTreeMap<String, String>,
    pub taskbar_created: u32,
    pub tray_added: bool,
    pub tray_cc: Option<String>,
    pub tray_tooltip: String,
    pub tray_add_logged: bool,
    pub tray_retry_ticks: u32,
    pub capture_active: bool,
    pub capture_target: Option<String>,
    pub selected_klid: Option<String>,
    pub editing_snippet: Option<usize>,
    pub snippet_enabled: bool,
    pub snippet_trigger: String,
    pub snippet_text: String,
    pub editor_seq: u64,
    pub edit_pause: String,
    pub edit_undo: String,
    pub edit_exception_words: String,
    pub history_query: String,
    pub ui_state_dirty: bool,
    pub status: String,
    pub status_error: bool,
    pub input_error: Option<String>,
    pub dpi: u32,
    pub seen_corrections: u64,
    pub last_corrected_words: u64,
    pub update_rx: Option<Receiver<update::UpdateEvent>>,
    pub update_info: Option<update::UpdateInfo>,
    pub next_update_check: Instant,
    pub running: bool,
    pub ui_ready: bool,
    pub pending_emit: bool,
    pub mutex: Option<isize>,
}

impl Core {
    pub fn new(app: AppHandle, mut config: Config, mutex: Option<isize>) -> Self {
        config.interface.settings_tab = normalize_page(&config.interface.settings_tab).to_string();
        config.interface.data_mode = normalize_data_mode(&config.interface.data_mode).to_string();
        let message = win32::to_wide("TaskbarCreated");
        let taskbar_created = unsafe { RegisterWindowMessageW(message.as_ptr()) };
        let dpi = win32::system_dpi();
        let edit_pause = config.autocorrect.pause_ms.to_string();
        let edit_undo = config.autocorrect.undo_timeout_ms.to_string();
        let edit_exception_words = config.exceptions.words.join(", ");
        Self {
            hidden: null_mut(),
            app,
            config,
            layouts: Vec::new(),
            layouts_source: String::new(),
            layouts_signature: String::new(),
            layout_poll_ticks: 0,
            current_klid: None,
            current_hkl: null_mut(),
            flags: FlagCache::new(),
            process_icons: processes::IconCache::new(),
            exception_processes: Vec::new(),
            hotkey_ids: BTreeMap::new(),
            hotkey_errors: BTreeMap::new(),
            taskbar_created,
            tray_added: false,
            tray_cc: None,
            tray_tooltip: String::new(),
            tray_add_logged: false,
            tray_retry_ticks: 0,
            capture_active: false,
            capture_target: None,
            selected_klid: None,
            editing_snippet: None,
            snippet_enabled: true,
            snippet_trigger: String::new(),
            snippet_text: String::new(),
            editor_seq: 1,
            edit_pause,
            edit_undo,
            edit_exception_words,
            history_query: String::new(),
            ui_state_dirty: false,
            status: String::new(),
            status_error: false,
            input_error: None,
            dpi,
            seen_corrections: 0,
            last_corrected_words: 0,
            update_rx: None,
            update_info: None,
            next_update_check: Instant::now() + Duration::from_secs(8),
            running: false,
            ui_ready: false,
            pending_emit: false,
            mutex,
        }
    }

    pub fn current_layout(&self) -> Option<&Layout> {
        if let Some(klid) = &self.current_klid {
            if let Some(layout) = self.layouts.iter().find(|layout| &layout.klid == klid) {
                return Some(layout);
            }
        }
        layouts::find_current(&self.layouts, self.current_hkl).map(|index| &self.layouts[index])
    }

    pub fn selected_layout(&self) -> Option<&Layout> {
        let klid = self.selected_klid.as_ref()?;
        self.layouts.iter().find(|layout| &layout.klid == klid)
    }

    pub fn selected_hotkey(&self) -> Option<Hotkey> {
        self.selected_layout()
            .and_then(|layout| self.config.hotkeys.get(&layout.klid).copied())
    }

    pub fn hotkey_text(&self, klid: &str) -> Option<String> {
        self.config.hotkeys.get(klid).map(hotkeys::format_hotkey)
    }

    pub fn reload_processes(&mut self) {
        let mut entries: Vec<processes::ProcessEntry> = processes::windowed_processes()
            .into_iter()
            .map(|process| processes::ProcessEntry {
                excepted: self.config.exceptions.is_process_excepted(&process.name),
                name: process.name,
                path: process.path,
                running: true,
            })
            .collect();
        let mut seen: std::collections::BTreeSet<String> = entries
            .iter()
            .map(|entry| entry.name.to_lowercase())
            .collect();
        for configured in &self.config.exceptions.processes {
            let name = processes::file_name(configured);
            if name.is_empty() {
                continue;
            }
            if !configured.contains('\\')
                && !configured.contains('/')
                && !seen.contains(&name.to_lowercase())
            {
                continue;
            }
            if !seen.insert(name.to_lowercase()) {
                continue;
            }
            entries.push(processes::ProcessEntry {
                name,
                path: configured.clone(),
                running: false,
                excepted: true,
            });
        }
        entries.sort_by_key(|entry| entry.name.to_lowercase());
        self.exception_processes = entries;
    }

    pub fn refresh_layouts(&mut self) {
        self.layouts_source = layouts::source_signature();
        self.layouts = layouts::enumerate();
        self.layouts_signature = layouts::signature(&self.layouts);
        self.sync_autocorrect();
        self.reregister_hotkeys();
        self.poll_layout(true);
    }

    pub fn check_layouts_changed(&mut self) {
        let source = layouts::source_signature();
        if source == self.layouts_source {
            return;
        }
        self.layouts_source = source;
        let new_layouts = layouts::enumerate();
        let signature = layouts::signature(&new_layouts);
        if signature == self.layouts_signature {
            return;
        }
        log::info(&format!(
            "keyboard layouts changed: {} ({})",
            new_layouts.len(),
            new_layouts
                .iter()
                .map(|layout| layout.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        self.layouts = new_layouts;
        self.layouts_signature = signature;
        self.sync_autocorrect();
        self.reregister_hotkeys();
        self.poll_layout(true);
        self.ensure_selection_valid();
        self.pending_emit = true;
    }

    pub fn sync_autocorrect(&self) {
        let mut ru: HKL = null_mut();
        let mut en: HKL = null_mut();
        for layout in &self.layouts {
            match layout.langid & 0x3FF {
                0x19 if ru.is_null() => ru = layout.hkl,
                0x09 if en.is_null() => en = layout.hkl,
                _ => {}
            }
        }
        input::set_layouts(ru, en);
        input::configure(&self.config);
    }

    pub fn apply_pending_rule(&mut self) {
        let Some((word, target)) = input::take_rule() else {
            return;
        };
        let previous = self.config.rules.layout_rules.insert(word.clone(), target);
        if let Err(error) = self.config.save() {
            match previous {
                Some(previous) => {
                    self.config.rules.layout_rules.insert(word, previous);
                }
                None => {
                    self.config.rules.layout_rules.remove(&word);
                }
            }
            self.set_status(format!("Не удалось сохранить правило: {error:#}"), true);
            return;
        }
        log::info(&format!("layout rule added: {word}"));
        self.sync_autocorrect();
        self.set_status(format!("Правило раскладки добавлено для «{word}»."), false);
    }

    pub fn report_hotkey_errors(&mut self) {
        let count = self.hotkey_errors.len();
        if count > 0 {
            self.set_status(
                format!(
                    "Не удалось зарегистрировать сочетания для раскладок: {count}. Подробности — в списке."
                ),
                true,
            );
        }
    }

    pub fn reregister_hotkeys(&mut self) {
        unsafe {
            for id in self.hotkey_ids.keys() {
                UnregisterHotKey(self.hidden, *id);
            }
        }
        self.hotkey_ids.clear();
        self.hotkey_errors.clear();

        for (index, layout) in self.layouts.iter().enumerate() {
            let Some(hotkey) = self.config.hotkeys.get(&layout.klid).copied() else {
                continue;
            };
            if let Err(error) = hotkeys::validate(&hotkey) {
                self.hotkey_errors.insert(layout.klid.clone(), error);
                continue;
            }
            let id = HOTKEY_ID_BASE + index as i32;
            let registered = unsafe {
                RegisterHotKey(
                    self.hidden,
                    id,
                    hotkey.modifiers.to_win32() | MOD_NOREPEAT,
                    hotkey.vk,
                )
            };
            if registered != 0 {
                self.hotkey_ids.insert(id, layout.klid.clone());
            } else {
                let code = win32::last_error_code();
                let message = if code == ERROR_HOTKEY_ALREADY_REGISTERED {
                    "Сочетание уже занято другой программой или системой.".to_string()
                } else {
                    format!(
                        "Не удалось зарегистрировать сочетание: {}",
                        win32::error_text(code)
                    )
                };
                log::error(&format!(
                    "RegisterHotKey({}, {}) failed: {message}",
                    layout.klid,
                    hotkeys::format_hotkey(&hotkey)
                ));
                self.hotkey_errors.insert(layout.klid.clone(), message);
            }
        }
    }

    pub fn poll_layout(&mut self, force: bool) {
        let hkl = layouts::current_hkl();
        let klid =
            layouts::find_current(&self.layouts, hkl).map(|index| self.layouts[index].klid.clone());
        if !force && klid == self.current_klid {
            return;
        }
        self.current_hkl = hkl;
        self.current_klid = klid;
        self.update_tray(force);
        if force {
            self.pending_emit = true;
        } else {
            self.pending_emit = true;
        }
    }

    pub fn update_tray(&mut self, force: bool) {
        let current = self.current_layout();
        let country = current.and_then(|layout| layout.country.clone());
        let use_letters =
            self.config.interface.tray_indicator == crate::config::TrayIndicator::Letters;
        let letters = if use_letters {
            current.and_then(|layout| layout.short_code())
        } else {
            None
        };
        let key = match &letters {
            Some(code) => format!("@letters-{code}"),
            None => country
                .as_ref()
                .map(|code| code.to_ascii_uppercase())
                .unwrap_or_else(|| "_globe".to_string()),
        };
        let tooltip = current
            .map(|layout| layout.tooltip())
            .unwrap_or_else(|| WINDOW_TITLE.to_string());
        let tooltip = if input::suspended() {
            format!("{tooltip}\nАвтокоррекция на паузе")
        } else {
            tooltip
        };

        if !force
            && self.tray_added
            && self.tray_cc.as_deref() == Some(key.as_str())
            && self.tray_tooltip == tooltip
        {
            return;
        }

        let icon = match &letters {
            Some(code) => self.flags.letters_icon(code, 32),
            None => self.flags.icon_for(country.as_deref(), 32),
        };
        if icon.is_null() {
            return;
        }

        if !self.tray_added {
            if tray::add(self.hidden, icon, &tooltip) {
                self.tray_added = true;
                self.tray_add_logged = false;
                log::info("tray icon added");
            } else if !self.tray_add_logged {
                log::error("Shell_NotifyIcon(NIM_ADD) failed");
                self.tray_add_logged = true;
            }
        } else {
            tray::modify(self.hidden, icon, &tooltip);
        }
        self.tray_cc = Some(key);
        self.tray_tooltip = tooltip;
    }

    pub fn retry_tray(&mut self) {
        if self.tray_added {
            self.tray_retry_ticks = 0;
            return;
        }
        self.tray_retry_ticks = (self.tray_retry_ticks + 1) % 25;
        if self.tray_retry_ticks == 0 {
            self.update_tray(true);
        }
    }

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.status_error = error;
        self.pending_emit = true;
    }

    pub fn check_updates(&mut self) {
        if self.update_rx.is_some() {
            self.set_status("Проверка обновлений уже выполняется.", false);
            return;
        }
        let installer = self.config.updates.installer_name.clone();
        self.next_update_check = Instant::now() + self.update_interval();
        self.update_rx = Some(update::check_async(UPDATE_REPO.to_string(), installer));
        self.set_status("Проверка обновлений…", false);
    }

    pub fn maybe_check_updates(&mut self) {
        if !self.config.updates.enabled
            || self.update_rx.is_some()
            || Instant::now() < self.next_update_check
        {
            return;
        }
        self.check_updates();
    }

    pub fn poll_updates(&mut self) {
        let Some(receiver) = self.update_rx.take() else {
            return;
        };
        let mut events = Vec::new();
        let mut finished = false;
        loop {
            match receiver.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        for event in events {
            self.on_update_event(event);
        }
        if finished {
            self.next_update_check = Instant::now() + self.update_interval();
        } else {
            self.update_rx = Some(receiver);
        }
    }

    fn on_update_event(&mut self, event: update::UpdateEvent) {
        match event {
            update::UpdateEvent::Checking => {
                self.set_status("Проверка обновлений…", false);
            }
            update::UpdateEvent::UpToDate => {
                self.set_status(
                    format!(
                        "Обновлений нет: установлена версия {}.",
                        env!("CARGO_PKG_VERSION")
                    ),
                    false,
                );
            }
            update::UpdateEvent::Available(info) => {
                log::info(&format!(
                    "update available: {} ({}, notes {} bytes)",
                    info.version,
                    info.sha256,
                    info.notes.len()
                ));
                let version = info.version.clone();
                let portable = !update::is_installed();
                let action = if !self.config.updates.install_on_exit {
                    format!("Файл: {}", info.installer.display())
                } else if portable {
                    "Портативная версия: установщик сохранён, запустите его вручную.".to_string()
                } else {
                    "Установится автоматически при выходе.".to_string()
                };
                self.set_status(format!("Доступно обновление {version}. {action}"), false);
                if self.config.notifications.enabled && self.tray_added {
                    tray::balloon(
                        self.hidden,
                        "MyKeySwitch",
                        &format!("Доступно обновление {version}. {action}"),
                        self.config.notifications.sound,
                    );
                }
                self.update_info = Some(info);
            }
            update::UpdateEvent::Failed(message) => {
                self.set_status(format!("Не удалось проверить обновления: {message}"), true);
            }
        }
    }

    pub fn update_interval(&self) -> Duration {
        let hours = self.config.updates.check_interval_hours.clamp(1, 24 * 30);
        Duration::from_secs(u64::from(hours) * 60 * 60)
    }

    pub fn schedule_update_on_exit(&mut self) {
        let Some(info) = self.update_info.take() else {
            return;
        };
        if !self.config.updates.enabled || !self.config.updates.install_on_exit {
            return;
        }
        if !update::is_installed() {
            log::info(&format!(
                "portable build: update {} left at {}",
                info.version,
                info.installer.display()
            ));
            return;
        }
        if let Err(error) = update::spawn_helper(&info.installer) {
            log::error(&format!("update helper failed: {error:#}"));
        }
    }

    pub fn toggle_autocorrect(&mut self) -> bool {
        let previous = self.config.autocorrect.enabled;
        self.config.autocorrect.enabled = !previous;
        if let Err(error) = self.config.save() {
            self.config.autocorrect.enabled = previous;
            self.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
            return previous;
        }
        self.config.migrated_from_v1 = false;
        let enabled = self.config.autocorrect.enabled;
        if !enabled {
            input::set_suspended(false);
        }
        self.sync_autocorrect();
        self.set_status(
            if enabled {
                "Автокоррекция включена. Pause — исправить слово, Ctrl+Alt+P — пауза."
            } else {
                "Автокоррекция выключена."
            },
            false,
        );
        self.update_tray(true);
        self.update_undo_button();
        enabled
    }

    pub fn toggle_autocorrect_pause(&mut self) -> bool {
        if !self.config.autocorrect.enabled {
            self.set_status("Автокоррекция выключена.", false);
            return false;
        }
        let suspended = input::set_suspended(!input::suspended());
        if suspended {
            self.set_status("Автокоррекция на паузе. Ctrl+Alt+P — возобновить.", false);
        } else {
            self.set_status("Автокоррекция возобновлена.", false);
        }
        log::info(&format!("autocorrect suspended from tray: {suspended}"));
        self.update_tray(true);
        self.update_undo_button();
        suspended
    }

    pub fn persist_settings(&mut self, message: &str) -> bool {
        if let Err(error) = self.config.save() {
            self.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
            return false;
        }
        self.config.migrated_from_v1 = false;
        self.sync_autocorrect();
        self.update_tray(true);
        self.set_status(message.to_string(), false);
        true
    }

    pub fn apply_theme(&mut self) {
        theme::set_mode(self.config.interface.theme);
        if !self.hidden.is_null() {
            unsafe {
                theme::apply_window_theme(self.hidden);
            }
        }
        let dark = theme::is_dark();
        if let Some(window) = self.main_window() {
            let _ = window.set_theme(Some(if dark { Theme::Dark } else { Theme::Light }));
        }
    }

    pub fn update_undo_button(&mut self) {
        let ready = self.config.autocorrect.enabled
            && input::is_running()
            && !input::suspended()
            && input::undo_ready();
        if !ready {
            undo_button::hide();
            return;
        }
        if undo_button::visible() {
            if !undo_button::foreground_matches() {
                undo_button::hide();
            }
            return;
        }
        let count = input::corrected_words();
        if count == 0 || count == self.seen_corrections {
            return;
        }
        self.seen_corrections = count;
        let dpi = self
            .main_hwnd()
            .map(|hwnd| unsafe { win32::dpi_for_window(hwnd) })
            .unwrap_or(self.dpi);
        undo_button::show(self.hidden, dpi);
    }

    pub fn main_window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window("main")
    }

    pub fn main_hwnd(&self) -> Option<HWND> {
        let window = self.main_window()?;
        let hwnd = window.hwnd().ok()?;
        Some(hwnd.0 as isize as HWND)
    }

    pub fn show_settings(&mut self) {
        self.poll_layout(true);
        if let Some(window) = self.main_window() {
            let visible = window.is_visible().unwrap_or(false);
            let minimized = window.is_minimized().unwrap_or(false);
            if minimized {
                let _ = window.unminimize();
            }
            let show_maximized = !visible && self.config.interface.window_maximized;
            let _ = window.show();
            if show_maximized {
                let _ = window.maximize();
            }
            let _ = window.set_focus();
        }
        self.on_show();
        self.pending_emit = true;
    }

    pub fn on_show(&mut self) {
        self.refresh_layouts();
        if self.current_klid.is_some() {
            self.selected_klid = self.current_klid.clone();
        }
        self.report_hotkey_errors();
        if self.config.interface.settings_tab == "exceptions" {
            self.reload_processes();
        }
        self.ensure_editor_valid();
        self.sync_text_fields_from_config();
        self.pending_emit = true;
    }

    pub fn hide_settings(&mut self) {
        self.apply_text_edits();
        self.cancel_capture_silent();
        self.persist_ui_state();
        if let Some(window) = self.main_window() {
            let _ = window.hide();
        }
        self.pending_emit = true;
    }

    pub fn toggle_settings(&mut self) {
        let Some(window) = self.main_window() else {
            return;
        };
        let visible = window.is_visible().unwrap_or(false);
        let minimized = window.is_minimized().unwrap_or(false);
        if visible && !minimized {
            self.hide_settings();
        } else {
            self.show_settings();
        }
    }

    pub fn focus_lost(&mut self) {
        if SUPPRESS_FOCUS_LOST.swap(false, Ordering::SeqCst) {
            return;
        }
        if self.capture_active || unsafe { hotkeys::is_capturing() } {
            self.cancel_capture_silent();
            self.set_status("Назначение отменено: окно потеряло фокус.", false);
        }
    }

    pub fn begin_capture(&mut self) {
        let Some(klid) = self.selected_klid.clone() else {
            self.set_status("Сначала выберите раскладку в списке.", true);
            return;
        };
        let name = self
            .selected_layout()
            .map(|layout| layout.name.clone())
            .unwrap_or_else(|| klid.clone());
        unsafe {
            match hotkeys::start_capture(self.hidden, false) {
                Ok(()) => {
                    log::info(&format!("hotkey capture started for {klid}"));
                    self.capture_active = true;
                    self.capture_target = Some(klid);
                    self.set_status(
                        format!("Нажмите сочетание клавиш для «{name}»… Esc — отмена."),
                        false,
                    );
                }
                Err(error) => {
                    log::error(&format!("hotkey capture failed: {error}"));
                    self.set_status(error, true);
                }
            }
        }
    }

    pub fn begin_action_capture(&mut self, action: ActionKey) {
        unsafe {
            match hotkeys::start_capture(self.hidden, true) {
                Ok(()) => {
                    log::info(&format!("action hotkey capture started: {action:?}"));
                    self.capture_active = true;
                    self.capture_target = Some(action.capture_token().to_string());
                    self.set_status(
                        format!(
                            "Нажмите клавишу для действия «{}»… Esc — отмена.",
                            action.label()
                        ),
                        false,
                    );
                }
                Err(error) => {
                    log::error(&format!("action hotkey capture failed: {error}"));
                    self.set_status(error, true);
                }
            }
        }
    }

    pub fn cancel_capture_silent(&mut self) {
        if self.capture_active || unsafe { hotkeys::is_capturing() } {
            unsafe {
                hotkeys::cancel_capture();
            }
            self.capture_active = false;
            self.capture_target = None;
            self.pending_emit = true;
        }
    }

    pub fn on_capture_done(&mut self) {
        let result = unsafe { hotkeys::finish_capture() };
        self.capture_active = false;
        let target = self.capture_target.take();
        self.pending_emit = true;

        let Some(result) = result else {
            log::info("hotkey capture finished without result");
            return;
        };
        if result.cancelled {
            log::info("hotkey capture cancelled");
            self.set_status("Назначение сочетания отменено.", false);
            return;
        }
        if let Some(error) = result.error {
            log::info(&format!("hotkey capture invalid: {error}"));
            self.set_status(error, true);
            return;
        }
        if let (Some(klid), Some(hotkey)) = (target, result.hotkey) {
            if let Some(action) = ActionKey::from_token(&klid) {
                self.assign_action_hotkey(action, hotkey);
                return;
            }
            log::info(&format!(
                "hotkey captured for {klid}: {}",
                hotkeys::format_hotkey(&hotkey)
            ));
            self.assign_hotkey(&klid, hotkey);
        }
    }

    pub fn assign_action_hotkey(&mut self, action: ActionKey, hotkey: Hotkey) {
        if let Err(error) = hotkeys::validate_action(&hotkey) {
            self.set_status(error, true);
            return;
        }
        let duplicate = self
            .config
            .hotkeys
            .values()
            .any(|other| other.vk == hotkey.vk && other.modifiers == hotkey.modifiers);
        if duplicate {
            self.set_status(
                "Это сочетание уже назначено раскладке. Выберите другое.",
                true,
            );
            return;
        }
        let previous = {
            let slot = match action {
                ActionKey::Manual => &mut self.config.autocorrect.manual_key,
                ActionKey::Undo => &mut self.config.autocorrect.undo_hotkey,
                ActionKey::Suspend => &mut self.config.autocorrect.suspend_hotkey,
                ActionKey::SelectionLayout => &mut self.config.autocorrect.selection_layout_hotkey,
                ActionKey::SelectionCase => &mut self.config.autocorrect.selection_case_hotkey,
                ActionKey::SelectionTranslit => {
                    &mut self.config.autocorrect.selection_translit_hotkey
                }
            };
            let previous = *slot;
            *slot = hotkey;
            previous
        };
        if let Err(error) = self.config.save() {
            match action {
                ActionKey::Manual => self.config.autocorrect.manual_key = previous,
                ActionKey::Undo => self.config.autocorrect.undo_hotkey = previous,
                ActionKey::Suspend => self.config.autocorrect.suspend_hotkey = previous,
                ActionKey::SelectionLayout => {
                    self.config.autocorrect.selection_layout_hotkey = previous
                }
                ActionKey::SelectionCase => {
                    self.config.autocorrect.selection_case_hotkey = previous
                }
                ActionKey::SelectionTranslit => {
                    self.config.autocorrect.selection_translit_hotkey = previous
                }
            }
            self.set_status(format!("Не удалось сохранить сочетание: {error:#}"), true);
            return;
        }
        self.config.migrated_from_v1 = false;
        self.sync_autocorrect();
        self.set_status(
            format!(
                "Клавиша для действия «{}»: {}.",
                action.label(),
                hotkeys::format_hotkey(&hotkey)
            ),
            false,
        );
    }

    pub fn assign_hotkey(&mut self, klid: &str, hotkey: Hotkey) {
        if let Err(error) = hotkeys::validate(&hotkey) {
            self.set_status(error, true);
            return;
        }
        let duplicate = self.config.hotkeys.iter().any(|(other_klid, other)| {
            other_klid != klid && other.vk == hotkey.vk && other.modifiers == hotkey.modifiers
        });
        if duplicate {
            self.set_status(
                "Это сочетание уже назначено другой раскладке. Выберите другое.",
                true,
            );
            return;
        }

        let old = self.config.hotkeys.insert(klid.to_string(), hotkey);
        if let Err(error) = self.config.save() {
            match old {
                Some(old) => {
                    self.config.hotkeys.insert(klid.to_string(), old);
                }
                None => {
                    self.config.hotkeys.remove(klid);
                }
            }
            self.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
            return;
        }

        self.reregister_hotkeys();
        if let Some(error) = self.hotkey_errors.get(klid).cloned() {
            match old {
                Some(old) => {
                    self.config.hotkeys.insert(klid.to_string(), old);
                }
                None => {
                    self.config.hotkeys.remove(klid);
                }
            }
            let _ = self.config.save();
            self.reregister_hotkeys();
            self.set_status(format!("Не удалось назначить: {error}"), true);
            return;
        }

        let name = self
            .layouts
            .iter()
            .find(|layout| layout.klid == klid)
            .map(|layout| layout.name.clone())
            .unwrap_or_else(|| klid.to_string());
        self.config.migrated_from_v1 = false;
        self.set_status(
            format!(
                "Для «{name}» назначено {}.",
                hotkeys::format_hotkey(&hotkey)
            ),
            false,
        );
    }

    pub fn reset_selected_hotkey(&mut self) {
        let Some(klid) = self.selected_klid.clone() else {
            self.set_status("Сначала выберите раскладку в списке.", true);
            return;
        };
        let Some(old) = self.config.hotkeys.remove(&klid) else {
            self.set_status("У этой раскладки нет назначенного сочетания.", false);
            return;
        };
        if let Err(error) = self.config.save() {
            self.config.hotkeys.insert(klid, old);
            self.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
            return;
        }
        self.reregister_hotkeys();
        self.set_status("Сочетание сброшено.", false);
    }

    pub fn switch_to_layout_index(&mut self, index: usize, announce: bool) {
        let Some(layout) = self.layouts.get(index) else {
            return;
        };
        let hkl = layout.hkl;
        let klid = layout.klid.clone();
        let name = layout.name.clone();
        input::reset();
        if layouts::switch_to(hkl) {
            log::info(&format!("switch layout -> {} ({name})", layout.klid));
            self.current_klid = Some(klid);
            self.current_hkl = hkl;
            self.update_tray(true);
            if announce {
                self.set_status(format!("Переключено: {name}."), false);
            }
            self.pending_emit = true;
        } else {
            self.set_status(
                "Windows не позволила переключить раскладку активного окна.",
                true,
            );
        }
    }

    pub fn toggle_autostart(&mut self) {
        let enabled = !autostart::is_enabled();
        match autostart::set_enabled(enabled) {
            Ok(()) => {
                self.set_status(
                    if enabled {
                        "Автозапуск включён."
                    } else {
                        "Автозапуск выключен."
                    },
                    false,
                );
            }
            Err(error) => {
                self.set_status(format!("Не удалось изменить автозапуск: {error:#}"), true);
            }
        }
    }

    pub fn open_tray_menu(&mut self) {
        self.poll_layout(true);
        let layouts: Vec<tray::MenuLayout> = self
            .layouts
            .iter()
            .map(|layout| tray::MenuLayout {
                name: layout.name.clone(),
                hotkey: self.hotkey_text(&layout.klid),
                checked: self.current_klid.as_deref() == Some(layout.klid.as_str()),
            })
            .collect();
        let suspended = input::suspended();
        let autocorrect = self.config.autocorrect.enabled;
        let status = format!(
            "автокоррекция: {} · история: {}",
            if !autocorrect {
                "выкл"
            } else if suspended {
                "пауза"
            } else {
                "вкл"
            },
            history::count()
        );
        let state = tray::MenuState {
            autocorrect_enabled: autocorrect,
            suspended,
            autostart: autostart::is_enabled(),
            update_busy: self.update_rx.is_some(),
            status,
        };
        let selected = tray::show_menu(self.hidden, &layouts, &state);
        match selected {
            0 => {}
            tray::MENU_SETTINGS => self.show_settings(),
            tray::MENU_AUTOSTART => self.toggle_autostart(),
            tray::MENU_EXIT => self.request_exit(),
            tray::MENU_AUTOCORRECT => {
                self.toggle_autocorrect();
            }
            tray::MENU_PAUSE => {
                self.toggle_autocorrect_pause();
            }
            tray::MENU_CHECK_UPDATES => self.check_updates(),
            id if id >= tray::MENU_LAYOUT_BASE => {
                self.switch_to_layout_index((id - tray::MENU_LAYOUT_BASE) as usize, true);
            }
            _ => {}
        }
    }

    pub fn on_tray_message(&mut self, message: u32) {
        match message {
            WM_LBUTTONUP => self.toggle_settings(),
            WM_RBUTTONUP => self.open_tray_menu(),
            WM_MBUTTONUP => self.switch_next_layout(),
            WM_LBUTTONDBLCLK => self.show_settings(),
            _ => {}
        }
    }

    pub fn switch_next_layout(&mut self) {
        if self.layouts.is_empty() {
            return;
        }
        let index = self
            .current_klid
            .as_ref()
            .and_then(|klid| self.layouts.iter().position(|layout| &layout.klid == klid))
            .map(|index| (index + 1) % self.layouts.len())
            .unwrap_or(0);
        self.switch_to_layout_index(index, false);
    }

    pub fn request_exit(&mut self) {
        unsafe {
            PostMessageW(self.hidden, WM_CLOSE, 0, 0);
        }
    }

    pub fn ensure_editor_valid(&mut self) {
        if self.config.interface.data_mode == "snippets"
            && self
                .editing_snippet
                .is_some_and(|index| index >= self.config.snippets.len())
        {
            self.reset_snippet_editor();
        }
    }

    pub fn reset_snippet_editor(&mut self) {
        self.editing_snippet = None;
        self.snippet_enabled = true;
        self.snippet_trigger.clear();
        self.snippet_text.clear();
        self.editor_seq = self.editor_seq.wrapping_add(1);
        self.pending_emit = true;
    }

    fn sync_text_fields_from_config(&mut self) {
        self.edit_pause = self.config.autocorrect.pause_ms.to_string();
        self.edit_undo = self.config.autocorrect.undo_timeout_ms.to_string();
        self.edit_exception_words = self.config.exceptions.words.join(", ");
    }

    fn ensure_selection_valid(&mut self) {
        if let Some(klid) = &self.selected_klid {
            if self.layouts.iter().any(|layout| &layout.klid == klid) {
                return;
            }
        }
        self.selected_klid = self.current_klid.clone();
    }

    pub fn persist_ui_state(&mut self) {
        let Some(hwnd) = self.main_hwnd() else {
            return;
        };
        if unsafe { IsWindow(hwnd) } == 0 {
            return;
        }
        let minimized = (unsafe { IsIconic(hwnd) }) != 0;
        let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        let placement_ok = (unsafe { GetWindowPlacement(hwnd, &mut placement) }) != 0;
        let maximized = if minimized {
            placement_ok && (placement.flags & WPF_RESTORETOMAXIMIZED) != 0
        } else {
            (unsafe { IsZoomed(hwnd) }) != 0
        };
        if !minimized {
            let dpi = unsafe { win32::dpi_for_window(hwnd) };
            let mut rect: RECT = unsafe { std::mem::zeroed() };
            if !maximized
                && (unsafe { GetWindowRect(hwnd, &mut rect) }) != 0
                && (self.config.interface.window_x != Some(rect.left)
                    || self.config.interface.window_y != Some(rect.top))
            {
                self.config.interface.window_x = Some(rect.left);
                self.config.interface.window_y = Some(rect.top);
                self.ui_state_dirty = true;
            }
            let (outer_width, outer_height) = if maximized && placement_ok {
                (
                    Some(placement.rcNormalPosition.right - placement.rcNormalPosition.left),
                    Some(placement.rcNormalPosition.bottom - placement.rcNormalPosition.top),
                )
            } else {
                (None, None)
            };
            let mut client: RECT = unsafe { std::mem::zeroed() };
            let client_size = if let (Some(width), Some(height)) = (outer_width, outer_height) {
                let (frame_width, frame_height) = window_frame_size(hwnd, dpi);
                ((width - frame_width).max(1), (height - frame_height).max(1))
            } else if !maximized && (unsafe { GetClientRect(hwnd, &mut client) }) != 0 {
                (client.right, client.bottom)
            } else {
                (0, 0)
            };
            if client_size.0 > 0 && client_size.1 > 0 {
                let width =
                    px_to_logical(client_size.0, dpi).clamp(760, 7680);
                let height =
                    px_to_logical(client_size.1, dpi).clamp(620, 4320);
                if self.config.interface.window_width != Some(width)
                    || self.config.interface.window_height != Some(height)
                {
                    self.config.interface.window_width = Some(width);
                    self.config.interface.window_height = Some(height);
                    self.ui_state_dirty = true;
                }
            }
        }
        if self.config.interface.window_maximized != maximized {
            self.config.interface.window_maximized = maximized;
            self.ui_state_dirty = true;
        }
        let tab = normalize_page(&self.config.interface.settings_tab).to_string();
        if self.config.interface.settings_tab != tab {
            self.config.interface.settings_tab = tab;
            self.ui_state_dirty = true;
        }
        let mode = normalize_data_mode(&self.config.interface.data_mode).to_string();
        if self.config.interface.data_mode != mode {
            self.config.interface.data_mode = mode;
            self.ui_state_dirty = true;
        }
        if !self.ui_state_dirty {
            return;
        }
        match self.config.save() {
            Ok(()) => {
                self.ui_state_dirty = false;
            }
            Err(error) => {
                log::error(&format!("ui state save failed: {error:#}"));
                self.set_status(
                    format!("Не удалось сохранить положение и размер окна: {error:#}"),
                    true,
                );
            }
        }
    }

    fn visible_history(&self) -> Vec<history::Pair> {
        history::search_recent(&self.history_query, DATA_HISTORY_VISIBLE_LIMIT)
    }

    fn data_items_with_history(&self, history_items: &[history::Pair]) -> Vec<String> {
        match self.config.interface.data_mode.as_str() {
            "history" => history_items
                .iter()
                .map(|pair| format!("{}  →  {}", pair.from, pair.to))
                .collect(),
            "rules" => self
                .config
                .rules
                .layout_rules
                .iter()
                .map(|(word, target)| {
                    let lower = target.to_ascii_lowercase();
                    let label = match lower.as_str() {
                        "ru" => "русская",
                        "en" => "английская",
                        other => other,
                    };
                    format!("{word}  →  {label}")
                })
                .collect(),
            "snippets" => self
                .config
                .snippets
                .iter()
                .map(|snippet| {
                    let preview = snippet
                        .replacement
                        .replace('\n', "\\n")
                        .replace('\t', "\\t");
                    let prefix = if snippet.enabled { "" } else { "[выкл] " };
                    format!("{prefix}{}  →  {preview}", snippet.trigger)
                })
                .collect(),
            _ => self.config.rules.custom_words.clone(),
        }
    }

    fn snippet_dirty(&self) -> bool {
        let current = self
            .editing_snippet
            .and_then(|index| self.config.snippets.get(index));
        snippet_fields_differ(
            &self.snippet_trigger,
            &self.snippet_text,
            self.snippet_enabled,
            current,
        )
    }

    pub fn apply_text_edits(&mut self) {
        if self.config.interface.settings_tab != "autocorrect" {
            return;
        }
        let mut pause = self.config.autocorrect.pause_ms;
        let mut undo = self.config.autocorrect.undo_timeout_ms;
        let mut errors: Vec<&'static str> = Vec::new();

        match self.edit_pause.trim().parse::<u32>() {
            Ok(value) => pause = value.clamp(100, 5_000),
            Err(_) => {
                self.edit_pause = pause.to_string();
                errors.push("Пауза должна быть числом от 100 до 5000 мс.");
            }
        }
        match self.edit_undo.trim().parse::<u32>() {
            Ok(value) => undo = value.clamp(1_000, 120_000),
            Err(_) => {
                self.edit_undo = undo.to_string();
                errors.push("Таймаут отмены должен быть от 1000 до 120000 мс.");
            }
        }
        let words = split_list(&self.edit_exception_words);
        let changed = self.config.autocorrect.pause_ms != pause
            || self.config.autocorrect.undo_timeout_ms != undo
            || self.config.exceptions.words != words;
        if !changed {
            if !errors.is_empty() {
                self.set_status(errors.join(" "), true);
            }
            return;
        }
        self.config.autocorrect.pause_ms = pause;
        self.config.autocorrect.undo_timeout_ms = undo;
        self.config.exceptions.words = words;
        let saved = self.persist_settings("Настройки сохранены.");
        self.sync_text_fields_from_config();
        if saved && !errors.is_empty() {
            self.set_status(errors.join(" "), true);
        }
    }

    fn toggle_checkbox(&mut self, key: &str) -> Result<(), String> {
        let auto = &mut self.config.autocorrect;
        match key {
            "early_switch" => auto.early_switch = !auto.early_switch,
            "correct_typos" => auto.correct_typos = !auto.correct_typos,
            "fix_double_caps" => auto.fix_double_caps = !auto.fix_double_caps,
            "telegram_at" => auto.telegram_at = !auto.telegram_at,
            "use_context" => auto.use_context = !auto.use_context,
            "double_shift" => auto.double_shift = !auto.double_shift,
            "both_shift_toggle" => auto.both_shift_toggle = !auto.both_shift_toggle,
            "notifications_enabled" => {
                self.config.notifications.enabled = !self.config.notifications.enabled
            }
            "notifications_sound" => {
                self.config.notifications.sound = !self.config.notifications.sound
            }
            "history_enabled" => self.config.history.enabled = !self.config.history.enabled,
            "updates_enabled" => self.config.updates.enabled = !self.config.updates.enabled,
            "updates_install_on_exit" => {
                self.config.updates.install_on_exit = !self.config.updates.install_on_exit
            }
            _ => return Err(format!("Неизвестный параметр: {key}")),
        }
        self.persist_settings("Настройка сохранена.");
        Ok(())
    }

    fn cycle_single_shift(&mut self) {
        self.config.autocorrect.single_shift = match self.config.autocorrect.single_shift {
            ModifierAction::Off => ModifierAction::SwitchLayout,
            ModifierAction::SwitchLayout => ModifierAction::TranslateWord,
            ModifierAction::TranslateWord => ModifierAction::Off,
        };
        self.persist_settings("Настройка одиночного Shift сохранена.");
    }

    fn cycle_single_ctrl(&mut self) {
        self.config.autocorrect.single_ctrl = match self.config.autocorrect.single_ctrl {
            ModifierAction::Off => ModifierAction::SwitchLayout,
            ModifierAction::SwitchLayout => ModifierAction::TranslateWord,
            ModifierAction::TranslateWord => ModifierAction::Off,
        };
        self.persist_settings("Настройка одиночного Ctrl сохранена.");
    }

    fn clear_history(&mut self) {
        match history::clear() {
            Ok(()) => {
                self.persist_settings("История исправлений очищена.");
            }
            Err(error) => {
                self.set_status(format!("Не удалось очистить историю: {error}"), true);
            }
        }
    }

    fn clear_rules(&mut self) {
        if self.config.rules.layout_rules.is_empty() {
            self.set_status("Правил раскладки пока нет.", false);
            return;
        }
        self.config.rules.layout_rules.clear();
        self.persist_settings("Правила раскладки очищены.");
    }

    fn open_data_folder(&mut self) {
        let path = history::path()
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        match std::process::Command::new("explorer.exe")
            .arg(&path)
            .spawn()
        {
            Ok(_) => self.set_status(format!("Открыта папка {}", path.display()), false),
            Err(error) => self.set_status(format!("Не удалось открыть папку: {error}"), true),
        }
    }

    fn open_config(&mut self) {
        let path = Config::path();
        match std::process::Command::new("notepad.exe")
            .arg(&path)
            .spawn()
        {
            Ok(_) => self.set_status(format!("Открыт {}", path.display()), false),
            Err(error) => {
                self.set_status(format!("Не удалось открыть config.json: {error}"), true)
            }
        }
    }

    fn open_log(&mut self) {
        let path = log::log_path();
        if !path.exists() {
            log::info("log opened from settings");
        }
        match std::process::Command::new("notepad.exe")
            .arg(&path)
            .spawn()
        {
            Ok(_) => self.set_status(format!("Открыт {}", path.display()), false),
            Err(error) => self.set_status(format!("Не удалось открыть журнал: {error}"), true),
        }
    }

    fn open_guide(&mut self) {
        match guide::open() {
            Ok(()) => self.set_status("Инструкция USER_GUIDE.pdf открыта.", false),
            Err(error) => {
                self.set_status(format!("Не удалось открыть инструкцию: {error:#}"), true)
            }
        }
    }

    fn open_guide_folder(&mut self) {
        match guide::open_folder() {
            Ok(()) => self.set_status("Открыта папка с инструкцией.", false),
            Err(error) => self.set_status(
                format!("Не удалось открыть папку с инструкцией: {error:#}"),
                true,
            ),
        }
    }

    fn export_config(&mut self, owner: HWND) {
        let Some(path) = choose_config_export_path(owner) else {
            return;
        };
        let text = match serde_json::to_string_pretty(&self.config) {
            Ok(text) => text,
            Err(error) => {
                self.set_status(format!("Не удалось подготовить экспорт: {error}"), true);
                return;
            }
        };
        match fs::write(&path, text) {
            Ok(()) => self.set_status(
                format!("Настройки экспортированы: {}", path.display()),
                false,
            ),
            Err(error) => self.set_status(format!("Не удалось записать файл: {error}"), true),
        }
    }

    fn import_config(&mut self, owner: HWND) {
        let Some(path) = choose_config_import_path(owner) else {
            return;
        };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                self.set_status(format!("Не удалось прочитать файл: {error}"), true);
                return;
            }
        };
        let replacement = match Config::parse_import(&text) {
            Ok(config) => config,
            Err(error) => {
                self.set_status(format!("Импорт отклонён: {error:#}"), true);
                return;
            }
        };
        self.replace_config(replacement, "Настройки импортированы.");
    }

    fn open_backup_folder(&mut self) {
        let path = Config::path();
        let folder = path.parent().map(PathBuf::from).unwrap_or_default();
        match std::process::Command::new("explorer.exe")
            .arg(&folder)
            .spawn()
        {
            Ok(_) => self.set_status(format!("Открыта папка {}", folder.display()), false),
            Err(error) => self.set_status(format!("Не удалось открыть папку: {error}"), true),
        }
    }

    fn prepare_backup_restore(&mut self, index: usize) -> Value {
        let backups = config::list_backups(&Config::path());
        let Some(backup) = backups.get(index) else {
            return json!({});
        };
        let text = match fs::read_to_string(&backup.path) {
            Ok(text) => text,
            Err(error) => {
                self.set_status(
                    format!(
                        "Не удалось прочитать копию {}: {error}",
                        backup.path.display()
                    ),
                    true,
                );
                return json!({});
            }
        };
        if let Err(error) = Config::parse_import(&text) {
            self.set_status(
                format!("Копия повреждена и не восстановлена: {error:#}"),
                true,
            );
            return json!({});
        }
        let stamp = win32::format_local_timestamp(backup.stamp_ms);
        let message = format!(
            "Восстановить настройки из копии от {stamp}?\n\nТекущий config.json будет сохранён в новую резервную копию. История исправлений не изменится."
        );
        json!({
            "confirm_restore": {
                "index": index,
                "stamp_ms": backup.stamp_ms,
                "stamp": stamp,
                "message": message,
            }
        })
    }

    fn restore_backup_at(&mut self, index: usize) {
        let backups = config::list_backups(&Config::path());
        let Some(backup) = backups.get(index).cloned() else {
            return;
        };
        let text = match fs::read_to_string(&backup.path) {
            Ok(text) => text,
            Err(error) => {
                self.set_status(
                    format!(
                        "Не удалось прочитать копию {}: {error}",
                        backup.path.display()
                    ),
                    true,
                );
                return;
            }
        };
        let replacement = match Config::parse_import(&text) {
            Ok(config) => config,
            Err(error) => {
                self.set_status(
                    format!("Копия повреждена и не восстановлена: {error:#}"),
                    true,
                );
                return;
            }
        };
        self.replace_config(replacement, "Настройки восстановлены из резервной копии.");
    }

    fn replace_config(&mut self, mut replacement: Config, action: &str) {
        let backup = match config::backup_copy(&Config::path(), config::CONFIG_BACKUP_KEEP) {
            Ok(backup) => backup,
            Err(error) => {
                self.set_status(
                    format!("Не удалось сохранить резервную копию config.json: {error}"),
                    true,
                );
                return;
            }
        };
        let old_tab = self.config.interface.settings_tab.clone();
        let old_mode = self.config.interface.data_mode.clone();
        replacement.interface.settings_tab = old_tab;
        replacement.interface.data_mode = old_mode;
        if let Err(error) = replacement.save_to_path(&Config::path()) {
            self.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
            return;
        }
        self.config = replacement;
        self.reset_snippet_editor();
        self.reregister_hotkeys();
        self.apply_theme();
        self.sync_autocorrect();
        self.update_tray(true);
        self.sync_text_fields_from_config();
        self.ensure_selection_valid();
        if self.config.interface.settings_tab == "exceptions" {
            self.reload_processes();
        }
        if !self.hotkey_errors.is_empty() {
            self.report_hotkey_errors();
        } else {
            let message = match backup {
                Some(path) => format!("{action} Прежний config.json сохранён: {}", path.display()),
                None => action.to_string(),
            };
            self.set_status(message, false);
        }
        self.pending_emit = true;
    }

    fn diagnostics_text(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!("MyKeySwitch {}", env!("CARGO_PKG_VERSION")));
        lines.push(format!("Раскладок Windows: {}", self.layouts.len()));
        for layout in &self.layouts {
            lines.push(format!(
                "  - {} — {} (langid 0x{:04X}, язык/страна: {})",
                layout.klid,
                layout.name,
                layout.langid,
                layout.country.as_deref().unwrap_or("?")
            ));
        }
        lines.push(format!(
            "Автозапуск: {}",
            if autostart::is_enabled() {
                "включён"
            } else {
                "выключен"
            }
        ));
        lines.push(format!(
            "Автокоррекция: {}",
            if self.config.autocorrect.enabled {
                "включена"
            } else {
                "выключена"
            }
        ));
        lines.push(format!(
            "Перехват клавиатуры: {}",
            if input::is_running() {
                "работает"
            } else {
                "не установлен"
            }
        ));
        lines.push(format!("История исправлений: записей {}", history::count()));
        lines.push(format!("config.json: {}", Config::path().display()));
        lines.push(format!("Журнал: {}", log::log_path().display()));
        if self.hotkey_errors.is_empty() {
            lines.push("Ошибки регистрации сочетаний: нет".to_string());
        } else {
            for (klid, error) in &self.hotkey_errors {
                lines.push(format!("Ошибка сочетания {klid}: {error}"));
            }
        }
        lines.join("\n")
    }

    fn copy_diagnostics(&mut self) {
        let text = self.diagnostics_text();
        if selection::write_clipboard_text(&text) {
            self.set_status("Диагностика скопирована в буфер обмена.", false);
        } else {
            self.set_status("Не удалось скопировать диагностику в буфер обмена.", true);
        }
    }

    pub fn snapshot(&self) -> Value {
        let history_items = self.visible_history();
        let data_items = self.data_items_with_history(&history_items);
        let layouts: Vec<Value> = self
            .layouts
            .iter()
            .map(|layout| {
                let error = self.hotkey_errors.get(&layout.klid);
                json!({
                    "klid": layout.klid,
                    "effective_klid": layout.effective_klid,
                    "name": layout.name,
                    "langid": format!("0x{:04X}", layout.langid),
                    "country": layout.country,
                    "flag": flags::flag_data_url(layout.country.as_deref()),
                    "short_code": layout.short_code(),
                    "tooltip": layout.tooltip(),
                    "hotkey": self.hotkey_text(&layout.klid),
                    "hotkey_error": error,
                    "hotkey_error_short": error.map(|error| error_short(error)),
                    "is_current": self.current_klid.as_deref() == Some(layout.klid.as_str()),
                    "is_selected": self.selected_klid.as_deref() == Some(layout.klid.as_str()),
                })
            })
            .collect();
        let processes: Vec<Value> = self
            .exception_processes
            .iter()
            .map(|entry| {
                json!({
                    "name": entry.name,
                    "path": entry.path,
                    "running": entry.running,
                    "excepted": entry.excepted,
                })
            })
            .collect();
        let backups: Vec<Value> = config::list_backups(&Config::path())
            .into_iter()
            .enumerate()
            .map(|(index, backup)| {
                let file_name = backup
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let timestamp = win32::format_local_timestamp(backup.stamp_ms);
                json!({
                    "index": index,
                    "path": backup.path.display().to_string(),
                    "file_name": file_name,
                    "stamp_ms": backup.stamp_ms,
                    "timestamp": timestamp,
                    "label": format!("{timestamp}  ·  {file_name}"),
                })
            })
            .collect();
        let backups_count = backups.len();
        let editing = self
            .editing_snippet
            .filter(|index| *index < self.config.snippets.len());
        let add_label = if editing.is_some() {
            "Сохранить"
        } else {
            "Добавить сниппет"
        };
        let data_dir = history::path()
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let guide_path = guide::pdf_path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| guide::FILE_NAME.to_string());
        let auto = &self.config.autocorrect;
        let config_value = serde_json::to_value(&self.config).unwrap_or(Value::Null);
        json!({
            "config": config_value,
            "migrated_from_v1": self.config.migrated_from_v1,
            "layouts": layouts,
            "selected_klid": self.selected_klid,
            "current_klid": self.current_klid,
            "capture_active": self.capture_active,
            "capture_target": self.capture_target,
            "status": { "text": self.status, "error": self.status_error },
            "autostart": autostart::is_enabled(),
            "running": input::is_running(),
            "input_error": self.input_error,
            "suspended": input::suspended(),
            "history_count": history::count(),
            "corrected_words": input::corrected_words(),
            "data_mode": self.config.interface.data_mode,
            "history_query": self.history_query,
            "history_items": history_items,
            "data_items": data_items,
            "data_visible_limit": DATA_HISTORY_VISIBLE_LIMIT,
            "processes": processes,
            "backups": backups,
            "backups_count": backups_count,
            "snippet_editor": {
                "seq": self.editor_seq,
                "editing_index": editing,
                "trigger": self.snippet_trigger,
                "text": self.snippet_text,
                "enabled": self.snippet_enabled,
                "add_label": add_label,
                "dirty": self.snippet_dirty(),
            },
            "autocorrect_fields": {
                "pause": self.edit_pause,
                "undo": self.edit_undo,
                "words": self.edit_exception_words,
            },
            "action_hotkeys": {
                "manual": hotkeys::format_hotkey(&auto.manual_key),
                "undo": hotkeys::format_hotkey(&auto.undo_hotkey),
                "suspend": hotkeys::format_hotkey(&auto.suspend_hotkey),
                "selection_layout": hotkeys::format_hotkey(&auto.selection_layout_hotkey),
                "selection_case": hotkeys::format_hotkey(&auto.selection_case_hotkey),
                "selection_translit": hotkeys::format_hotkey(&auto.selection_translit_hotkey),
            },
            "dark": theme::is_dark(),
            "app_version": env!("CARGO_PKG_VERSION"),
            "update_repo": UPDATE_REPO,
            "update_busy": self.update_rx.is_some(),
            "update_available": self.update_info.as_ref().map(|info| info.version.clone()),
            "paths": {
                "config": Config::path().display().to_string(),
                "log": log::log_path().display().to_string(),
                "data_dir": data_dir.display().to_string(),
                "guide": guide_path,
            },
        })
    }

    fn dispatch(&mut self, action: &str, payload: Value) -> Result<Value, String> {
        match action {
            "init" => {
                self.ui_ready = true;
                Ok(json!({}))
            }
            "select_layout" => {
                let klid = payload
                    .get("klid")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                self.selected_klid = klid.filter(|klid| {
                    self.layouts.iter().any(|layout| &layout.klid == klid)
                });
                self.pending_emit = true;
                Ok(json!({}))
            }
            "begin_capture" => {
                self.begin_capture();
                Ok(json!({}))
            }
            "begin_action_capture" => {
                let token = payload_string(&payload, "action");
                let key = match token.as_str() {
                    "manual" | "action:manual" => ActionKey::Manual,
                    "undo" | "action:undo" => ActionKey::Undo,
                    "suspend" | "action:suspend" => ActionKey::Suspend,
                    "selection_layout" | "selection-layout" | "action:selection-layout" => {
                        ActionKey::SelectionLayout
                    }
                    "selection_case" | "selection-case" | "action:selection-case" => {
                        ActionKey::SelectionCase
                    }
                    "selection_translit" | "selection-translit" | "action:selection-translit" => {
                        ActionKey::SelectionTranslit
                    }
                    other => return Err(format!("Неизвестное действие: {other}")),
                };
                self.begin_action_capture(key);
                Ok(json!({}))
            }
            "cancel_capture" => {
                self.cancel_capture_silent();
                Ok(json!({}))
            }
            "reset_hotkey" => {
                self.reset_selected_hotkey();
                Ok(json!({}))
            }
            "reload_layouts" => {
                self.refresh_layouts();
                self.ensure_selection_valid();
                self.report_hotkey_errors();
                self.pending_emit = true;
                Ok(json!({}))
            }
            "toggle_autostart" => {
                self.toggle_autostart();
                Ok(json!({}))
            }
            "apply_text_edits" => {
                self.apply_text_edits();
                Ok(json!({}))
            }
            "update_autocorrect_fields" => {
                if let Some(value) = payload.get("pause").and_then(Value::as_str) {
                    self.edit_pause = value.to_string();
                }
                if let Some(value) = payload.get("undo").and_then(Value::as_str) {
                    self.edit_undo = value.to_string();
                }
                if let Some(value) = payload.get("words").and_then(Value::as_str) {
                    self.edit_exception_words = value.to_string();
                }
                Ok(json!({}))
            }
            "toggle_autocorrect" => {
                self.toggle_autocorrect();
                Ok(json!({}))
            }
            "toggle_checkbox" => {
                let key = payload_string(&payload, "key");
                self.toggle_checkbox(&key)?;
                Ok(json!({}))
            }
            "cycle_single_shift" => {
                self.cycle_single_shift();
                Ok(json!({}))
            }
            "cycle_single_ctrl" => {
                self.cycle_single_ctrl();
                Ok(json!({}))
            }
            "clear_history" => {
                self.clear_history();
                Ok(json!({}))
            }
            "clear_rules" => {
                self.clear_rules();
                Ok(json!({}))
            }
            "set_tab" => {
                let tab = payload_string(&payload, "tab");
                let new_tab = normalize_page(&tab);
                if new_tab == self.config.interface.settings_tab {
                    return Ok(json!({}));
                }
                if self.config.interface.settings_tab == "autocorrect" {
                    self.apply_text_edits();
                }
                self.config.interface.settings_tab = new_tab.to_string();
                self.ui_state_dirty = true;
                if new_tab == "exceptions" {
                    self.reload_processes();
                }
                if new_tab == "autocorrect" {
                    self.sync_text_fields_from_config();
                }
                self.ensure_editor_valid();
                self.pending_emit = true;
                Ok(json!({}))
            }
            "set_data_mode" => {
                let mode = payload_string(&payload, "mode");
                let mode = normalize_data_mode(&mode);
                if mode != self.config.interface.data_mode {
                    self.config.interface.data_mode = mode.to_string();
                    self.ui_state_dirty = true;
                    self.ensure_editor_valid();
                    self.pending_emit = true;
                }
                Ok(json!({}))
            }
            "set_history_query" => {
                let query = payload_string(&payload, "query");
                if query != self.history_query {
                    self.history_query = query;
                    let found = self.visible_history().len();
                    if self.history_query.trim().is_empty() {
                        self.set_status(
                            format!("История: показаны последние {found} записей."),
                            false,
                        );
                    } else {
                        self.set_status(
                            format!(
                                "Найдено записей: {found} (показаны последние {DATA_HISTORY_VISIBLE_LIMIT})."
                            ),
                            false,
                        );
                    }
                }
                Ok(json!({}))
            }
            "set_history_limit" => {
                let raw = payload_string(&payload, "value");
                let limit = match raw.trim().parse::<usize>() {
                    Ok(value) if (history::MIN_LIMIT..=history::MAX_LIMIT).contains(&value) => value,
                    _ => {
                        self.set_status(
                            format!(
                                "Лимит истории должен быть числом от {} до {}.",
                                history::MIN_LIMIT,
                                history::MAX_LIMIT
                            ),
                            true,
                        );
                        return Ok(json!({}));
                    }
                };
                let previous = self.config.history.limit;
                if previous != limit {
                    self.config.history.limit = limit;
                    if let Err(error) = self.config.save() {
                        self.config.history.limit = previous;
                        self.set_status(
                            format!("Не удалось сохранить настройки: {error:#}"),
                            true,
                        );
                        return Ok(json!({}));
                    }
                    self.config.migrated_from_v1 = false;
                    self.sync_autocorrect();
                    self.update_tray(true);
                }
                match history::trim_to(limit) {
                    Ok(remaining) => self.set_status(
                        format!(
                            "Лимит истории: {limit}. В файле оставлено записей: {remaining}."
                        ),
                        false,
                    ),
                    Err(error) => self.set_status(
                        format!("Лимит сохранён, но не удалось сократить историю: {error}"),
                        true,
                    ),
                }
                Ok(json!({}))
            }
            "delete_data" => {
                let Some(index) = payload_index(&payload) else {
                    self.set_status("Выберите запись в списке.", true);
                    return Ok(json!({}));
                };
                let mode = self.config.interface.data_mode.clone();
                match mode.as_str() {
                    "history" => {
                        let Some(pair) = self.visible_history().get(index).cloned() else {
                            return Ok(json!({}));
                        };
                        match history::remove(&pair) {
                            Ok(()) => {
                                self.set_status(
                                    format!("Удалено из истории: {} → {}", pair.from, pair.to),
                                    false,
                                );
                                self.pending_emit = true;
                            }
                            Err(error) => {
                                self.set_status(
                                    format!("Не удалось обновить историю: {error}"),
                                    true,
                                );
                            }
                        }
                    }
                    "rules" => {
                        let key = self
                            .config
                            .rules
                            .layout_rules
                            .keys()
                            .nth(index)
                            .cloned();
                        if let Some(key) = key {
                            self.config.rules.layout_rules.remove(&key);
                            self.persist_settings(&format!("Правило для «{key}» удалено."));
                        }
                    }
                    "words" => {
                        if index < self.config.rules.custom_words.len() {
                            let word = self.config.rules.custom_words.remove(index);
                            self.persist_settings(&format!("Слово «{word}» удалено."));
                        }
                    }
                    "snippets" => {
                        if index < self.config.snippets.len() {
                            let snippet = self.config.snippets.remove(index);
                            self.reset_snippet_editor();
                            self.persist_settings(&format!(
                                "Сниппет «{}» удалён.",
                                snippet.trigger
                            ));
                        }
                    }
                    _ => {}
                }
                Ok(json!({}))
            }
            "add_history_exception" => {
                let Some(index) = payload_index(&payload) else {
                    self.set_status("Выберите запись в истории.", true);
                    return Ok(json!({}));
                };
                let Some(pair) = self.visible_history().get(index).cloned() else {
                    return Ok(json!({}));
                };
                let before = self.config.exceptions.words.len();
                self.config.exceptions.add_word(&pair.from);
                if self.config.exceptions.words.len() == before {
                    self.set_status(
                        format!("Слово «{}» уже есть в исключениях.", pair.from),
                        false,
                    );
                    return Ok(json!({}));
                }
                self.persist_settings(&format!(
                    "Слово «{}» добавлено в исключения.",
                    pair.from
                ));
                Ok(json!({}))
            }
            "add_custom_word" => {
                let raw = payload_string(&payload, "word");
                let word = raw.trim();
                if word.is_empty() {
                    self.set_status("Введите слово для добавления.", true);
                    return Ok(json!({}));
                }
                let normalized = dictionary::normalize(word);
                if !normalized
                    .chars()
                    .all(|ch| ch.is_alphabetic() || ch == '\'')
                {
                    self.set_status(
                        "Слово может содержать только буквы и апостроф.",
                        true,
                    );
                    return Ok(json!({}));
                }
                if self
                    .config
                    .rules
                    .custom_words
                    .iter()
                    .any(|entry| dictionary::normalize(entry) == normalized)
                {
                    self.set_status(format!("Слово «{word}» уже добавлено."), false);
                    return Ok(json!({}));
                }
                let word = word.to_string();
                self.config.rules.custom_words.push(word.clone());
                self.persist_settings(&format!("Слово «{word}» добавлено."));
                Ok(json!({ "clear_word": true }))
            }
            "update_snippet_fields" => {
                if let Some(value) = payload.get("trigger").and_then(Value::as_str) {
                    self.snippet_trigger = value.to_string();
                }
                if let Some(value) = payload.get("text").and_then(Value::as_str) {
                    self.snippet_text = value.to_string();
                }
                if let Some(value) = payload.get("enabled").and_then(Value::as_bool) {
                    self.snippet_enabled = value;
                }
                Ok(json!({}))
            }
            "snippet_edit" => {
                let Some(index) = payload_index(&payload) else {
                    return Ok(json!({}));
                };
                let Some(snippet) = self.config.snippets.get(index).cloned() else {
                    return Ok(json!({}));
                };
                self.editing_snippet = Some(index);
                self.snippet_enabled = snippet.enabled;
                self.snippet_trigger = snippet.trigger.clone();
                self.snippet_text = snippets::normalize_newlines(&snippet.replacement);
                self.editor_seq = self.editor_seq.wrapping_add(1);
                self.set_status(
                    format!(
                        "Редактирование сниппета «{}»: измените поля и нажмите «Сохранить».",
                        snippet.trigger
                    ),
                    false,
                );
                Ok(json!({}))
            }
            "snippet_new" => {
                self.reset_snippet_editor();
                self.set_status(
                    "Новый сниппет: введите триггер и текст замены.",
                    false,
                );
                Ok(json!({}))
            }
            "save_snippet" => {
                if let Some(index) = self.editing_snippet {
                    if index >= self.config.snippets.len() {
                        self.reset_snippet_editor();
                        self.set_status(
                            "Выбранный сниппет больше не существует. Форма очищена.",
                            true,
                        );
                        return Ok(json!({}));
                    }
                }
                let raw_trigger = payload_string(&payload, "trigger");
                let raw_text = payload_string(&payload, "text");
                let enabled = payload
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                self.snippet_trigger = raw_trigger.clone();
                self.snippet_text = raw_text.clone();
                self.snippet_enabled = enabled;
                let (trigger, replacement) = match snippets::validate(&raw_trigger, &raw_text) {
                    Ok(pair) => pair,
                    Err(error) => {
                        self.set_status(error, true);
                        return Ok(json!({}));
                    }
                };
                if snippets::trigger_in_use(&self.config.snippets, &trigger, self.editing_snippet)
                {
                    self.set_status(
                        format!("Сниппет с триггером «{trigger}» уже есть."),
                        true,
                    );
                    return Ok(json!({}));
                }
                let message = if let Some(index) = self.editing_snippet {
                    let snippet = &mut self.config.snippets[index];
                    snippet.trigger = trigger.clone();
                    snippet.replacement = replacement;
                    snippet.enabled = enabled;
                    format!("Сниппет «{trigger}» сохранён.")
                } else {
                    let mut snippet = snippets::Snippet::new(&trigger, &replacement);
                    snippet.enabled = enabled;
                    self.config.snippets.push(snippet);
                    format!("Сниппет «{trigger}» добавлен.")
                };
                self.reset_snippet_editor();
                self.persist_settings(&message);
                Ok(json!({}))
            }
            "reload_processes" => {
                self.reload_processes();
                self.set_status("Список программ обновлён.", false);
                Ok(json!({}))
            }
            "toggle_process" => {
                let Some(index) = payload_index(&payload) else {
                    return Ok(json!({}));
                };
                let Some(entry) = self.exception_processes.get(index).cloned() else {
                    return Ok(json!({}));
                };
                if entry.excepted {
                    self.config.exceptions.remove_process(&entry.name);
                    self.persist_settings(&format!(
                        "Автокоррекция включена для {}.",
                        entry.name
                    ));
                } else {
                    let value = if entry.path.is_empty() {
                        entry.name.clone()
                    } else {
                        entry.path.clone()
                    };
                    self.config.exceptions.add_process(&value);
                    self.persist_settings(&format!(
                        "Автокоррекция выключена для {}.",
                        entry.name
                    ));
                }
                self.reload_processes();
                Ok(json!({}))
            }
            "add_process_dialog" => {
                let owner = self.main_hwnd().unwrap_or_else(null_mut);
                if let Some(path) = choose_program(owner) {
                    let name = processes::file_name(&path);
                    if name.is_empty() {
                        return Ok(json!({}));
                    }
                    if self.config.exceptions.contains_process(&path) {
                        self.set_status(format!("{name} уже в исключениях."), false);
                        return Ok(json!({}));
                    }
                    self.config.exceptions.add_process(&path);
                    self.persist_settings(&format!("В исключения добавлено: {name}."));
                    self.reload_processes();
                }
                Ok(json!({}))
            }
            "cycle_theme" => {
                self.config.interface.theme = match self.config.interface.theme {
                    ThemeMode::System => ThemeMode::Dark,
                    ThemeMode::Dark => ThemeMode::Light,
                    ThemeMode::Light => ThemeMode::System,
                };
                self.apply_theme();
                self.persist_settings("Тема интерфейса изменена.");
                Ok(json!({}))
            }
            "cycle_tray" => {
                self.config.interface.tray_indicator =
                    match self.config.interface.tray_indicator {
                        TrayIndicator::Flags => TrayIndicator::Letters,
                        TrayIndicator::Letters => TrayIndicator::Flags,
                    };
                self.update_tray(true);
                self.persist_settings("Индикатор в трее изменён.");
                Ok(json!({}))
            }
            "check_updates" => {
                self.check_updates();
                Ok(json!({}))
            }
            "open_data_folder" => {
                self.open_data_folder();
                Ok(json!({}))
            }
            "open_config" => {
                self.open_config();
                Ok(json!({}))
            }
            "open_log" => {
                self.open_log();
                Ok(json!({}))
            }
            "open_guide" => {
                self.open_guide();
                Ok(json!({}))
            }
            "open_guide_folder" => {
                self.open_guide_folder();
                Ok(json!({}))
            }
            "open_backup_folder" => {
                self.open_backup_folder();
                Ok(json!({}))
            }
            "export_config" => {
                let owner = self.main_hwnd().unwrap_or_else(null_mut);
                self.export_config(owner);
                Ok(json!({}))
            }
            "import_config" => {
                let owner = self.main_hwnd().unwrap_or_else(null_mut);
                self.import_config(owner);
                Ok(json!({}))
            }
            "reset_config" => {
                self.replace_config(
                    Config::default(),
                    "Настройки сброшены к значениям по умолчанию.",
                );
                Ok(json!({}))
            }
            "open_backups" => {
                let backups = config::list_backups(&Config::path());
                if backups.is_empty() {
                    self.set_status(
                        "Резервных копий пока нет. Они создаются перед импортом, сбросом и восстановлением.",
                        false,
                    );
                }
                let items: Vec<String> = backups
                    .iter()
                    .map(|backup| {
                        let name = backup
                            .path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        format!(
                            "{}  ·  {name}",
                            win32::format_local_timestamp(backup.stamp_ms)
                        )
                    })
                    .collect();
                let owner = self.main_hwnd().unwrap_or_else(null_mut);
                if owner.is_null() {
                    return Ok(json!({}));
                }
                let selected = tray::show_backup_menu(owner, &items);
                match selected {
                    0 => {}
                    tray::MENU_BACKUP_FOLDER => self.open_backup_folder(),
                    id if id as usize <= backups.len() => {
                        return Ok(self.prepare_backup_restore(id as usize - 1));
                    }
                    _ => {}
                }
                Ok(json!({}))
            }
            "prepare_backup_restore" => {
                let Some(index) = payload_index(&payload) else {
                    return Ok(json!({}));
                };
                Ok(self.prepare_backup_restore(index))
            }
            "restore_backup" => {
                let Some(index) = payload_index(&payload) else {
                    return Ok(json!({}));
                };
                self.restore_backup_at(index);
                Ok(json!({}))
            }
            "copy_diagnostics" => {
                self.copy_diagnostics();
                Ok(json!({}))
            }
            "show_window" => {
                self.show_settings();
                Ok(json!({}))
            }
            "set_ui_ready" => {
                self.ui_ready = true;
                Ok(json!({}))
            }
            "hide_window" => {
                self.hide_settings();
                Ok(json!({}))
            }
            "focus_lost" => {
                self.focus_lost();
                Ok(json!({}))
            }
            "request_exit" => {
                self.request_exit();
                Ok(json!({}))
            }
            _ => Err(format!("Неизвестное действие: {action}")),
        }
    }

    pub fn flush_emit(&mut self) {
        if !self.ui_ready || !self.pending_emit {
            return;
        }
        self.pending_emit = false;
        let snapshot = self.snapshot();
        if let Ok(value) = serde_json::to_value(&snapshot) {
            let _ = self.app.emit("state", value);
        }
    }

    pub fn process_requests(&mut self, receiver: &Receiver<CoreRequest>) {
        while let Ok(request) = receiver.try_recv() {
            match self.dispatch(&request.action, request.payload) {
                Ok(extra) => {
                    let snapshot = self.snapshot();
                    let mut map = serde_json::Map::new();
                    if let Ok(value) = serde_json::to_value(&snapshot) {
                        map.insert("snapshot".to_string(), value);
                    }
                    if let Value::Object(extra_map) = extra {
                        for (key, value) in extra_map {
                            map.insert(key, value);
                        }
                    }
                    self.pending_emit = false;
                    let _ = request.reply.send(Ok(Value::Object(map)));
                }
                Err(error) => {
                    let _ = request.reply.send(Err(error));
                }
            }
        }
    }

    pub unsafe fn handle_message(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            WM_HOTKEY => {
                let id = wparam as i32;
                if let Some(klid) = self.hotkey_ids.get(&id).cloned() {
                    if let Some(index) = self.layouts.iter().position(|layout| layout.klid == klid) {
                        self.switch_to_layout_index(index, false);
                    }
                }
                0
            }
            WM_TIMER if wparam == TIMER_POLL => {
                self.layout_poll_ticks = self.layout_poll_ticks.wrapping_add(1);
                if self.layout_poll_ticks >= 25 {
                    self.layout_poll_ticks = 0;
                    self.check_layouts_changed();
                }
                self.poll_layout(false);
                self.retry_tray();
                self.apply_pending_rule();
                self.poll_updates();
                self.maybe_check_updates();
                input::tick();
                self.update_undo_button();
                let corrected = input::corrected_words();
                if corrected != self.last_corrected_words {
                    self.last_corrected_words = corrected;
                    self.pending_emit = true;
                }
                self.flush_emit();
                0
            }
            WM_CLOSE => {
                PostQuitMessage(0);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            WM_QUERYENDSESSION => 1,
            win32::WM_SHOW_SETTINGS => {
                self.show_settings();
                0
            }
            win32::WM_CAPTURE_DONE => {
                self.on_capture_done();
                0
            }
            win32::WM_AUTOCORRECT_STATE => {
                let suspended = wparam != 0;
                self.set_status(
                    if suspended {
                        "Автокоррекция приостановлена до перезапуска. Ctrl+Alt+P — возобновить."
                    } else {
                        "Автокоррекция возобновлена."
                    },
                    false,
                );
                self.update_tray(true);
                self.update_undo_button();
                0
            }
            win32::WM_AUTOCORRECT_TOGGLE => {
                let enabled = self.toggle_autocorrect();
                self.set_status(
                    if enabled {
                        "Автокоррекция включена (оба Shift)."
                    } else {
                        "Автокоррекция выключена (оба Shift)."
                    },
                    false,
                );
                0
            }
            win32::WM_SELECTION_ACTION => {
                crate::selection::start(wparam, self.hidden);
                0
            }
            win32::WM_AUTOCORRECT_NOTICE => {
                if let Some(notice) = input::take_notice().or_else(crate::selection::take_notice) {
                    if self.config.notifications.enabled && self.tray_added {
                        tray::balloon(
                            self.hidden,
                            "MyKeySwitch",
                            &notice,
                            self.config.notifications.sound,
                        );
                    }
                    self.set_status(notice, false);
                }
                0
            }
            win32::WM_UNDO_BUTTON => {
                undo_button::hide();
                match input::request_undo() {
                    Ok(()) => self.set_status("Исправление отменено.", false),
                    Err(reason) => self.set_status(format!("Отмена невозможна: {reason}"), true),
                }
                0
            }
            win32::WM_TRAY_CALLBACK => {
                self.on_tray_message(lparam as u32);
                0
            }
            other if other == self.taskbar_created && other != 0 => {
                self.tray_added = false;
                self.tray_add_logged = false;
                self.tray_cc = None;
                self.update_tray(true);
                0
            }
            _ => DefWindowProcW(self.hidden, message, wparam, lparam),
        }
    }

    pub unsafe fn cleanup(&mut self) {
        input::stop();
        undo_button::shutdown();
        hotkeys::cancel_capture();
        self.capture_active = false;
        for id in self.hotkey_ids.keys() {
            UnregisterHotKey(self.hidden, *id);
        }
        self.hotkey_ids.clear();
        if self.tray_added && !self.hidden.is_null() {
            tray::delete(self.hidden);
            self.tray_added = false;
        }
        if !self.hidden.is_null() && IsWindow(self.hidden) != 0 {
            DestroyWindow(self.hidden);
        }
        self.hidden = null_mut();
        self.flags.destroy_all();
        self.process_icons.destroy_all();
    }

    pub unsafe fn shutdown(&mut self) {
        self.schedule_update_on_exit();
        self.persist_ui_state();
        self.cleanup();
        if let Some(handle) = self.mutex.take() {
            CloseHandle(handle as *mut c_void);
        }
        log::info("---- MyKeySwitch stop ----");
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            app.exit(0);
        });
    }
}

fn normalize_page(key: &str) -> &'static str {
    match key {
        "layouts" => "layouts",
        "autocorrect" => "autocorrect",
        "exceptions" => "exceptions",
        "data" => "data",
        "interface" => "interface",
        "guide" => "guide",
        _ => "layouts",
    }
}

fn normalize_data_mode(key: &str) -> &'static str {
    match key {
        "history" => "history",
        "rules" => "rules",
        "words" => "words",
        "snippets" => "snippets",
        _ => "history",
    }
}

pub fn window_frame_size(hwnd: HWND, dpi: u32) -> (i32, i32) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        win32::adjust_window_size(style, ex_style, dpi, 0, 0)
    }
}

fn px_to_logical(px: i32, dpi: u32) -> i32 {
    let dpi = dpi.max(96) as i64;
    ((px as i64 * 96 + dpi / 2) / dpi) as i32
}

struct CoreHost {
    core: Core,
    req_rx: Receiver<CoreRequest>,
    busy: bool,
    pending_requests: bool,
    queued: VecDeque<(u32, WPARAM, LPARAM)>,
}

fn queueable_message(core: &Core, message: u32) -> bool {
    message == WM_CLOSE
        || message == WM_HOTKEY
        || message == win32::WM_SHOW_SETTINGS
        || message == win32::WM_CAPTURE_DONE
        || message == win32::WM_AUTOCORRECT_STATE
        || message == win32::WM_AUTOCORRECT_NOTICE
        || message == win32::WM_AUTOCORRECT_TOGGLE
        || message == win32::WM_SELECTION_ACTION
        || message == win32::WM_UNDO_BUTTON
        || message == win32::WM_TRAY_CALLBACK
        || (core.taskbar_created != 0 && message == core.taskbar_created)
}

unsafe extern "system" fn hidden_wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }

    let host_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreHost;
    if host_ptr.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let host = &mut *host_ptr;

    if host.busy {
        if message == WM_APP_REQUEST {
            host.pending_requests = true;
        } else if queueable_message(&host.core, message) {
            host.queued.push_back((message, wparam, lparam));
        }
        // Модальные циклы (TrackPopupMenu, файловые диалоги) продолжают
        // доставлять окну системные сообщения. Если не отдавать их
        // DefWindowProc, Windows 11 не рисует текст в тёмном всплывающем меню.
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }

    host.busy = true;
    let mut result: LRESULT = 0;
    if message == WM_APP_REQUEST {
        host.core.process_requests(&host.req_rx);
    } else {
        result = host.core.handle_message(message, wparam, lparam);
    }

    loop {
        if let Some((next_message, next_wparam, next_lparam)) = host.queued.pop_front() {
            result = host
                .core
                .handle_message(next_message, next_wparam, next_lparam);
        } else if host.pending_requests {
            host.pending_requests = false;
            host.core.process_requests(&host.req_rx);
        } else {
            break;
        }
    }
    host.core.flush_emit();
    host.busy = false;
    result
}

pub fn spawn(
    app: AppHandle,
    config: Config,
    autostart: bool,
    mutex: Option<isize>,
) -> Result<(CoreClient, InitInfo, JoinHandle<()>), String> {
    let (req_tx, req_rx) = mpsc::channel::<CoreRequest>();
    let (init_tx, init_rx) = mpsc::channel::<Result<(isize, InitInfo), String>>();
    let join = std::thread::Builder::new()
        .name("mykeyswitch-core".to_string())
        .spawn(move || {
            if let Err(error) = core_thread(app, req_rx, config, autostart, mutex, init_tx) {
                log::error(&format!("core thread failed: {error}"));
            }
        })
        .map_err(|error| format!("не удалось запустить рабочий поток: {error}"))?;
    let (hwnd, init) = init_rx
        .recv()
        .map_err(|_| "рабочий поток завершился до инициализации".to_string())??;
    Ok((
        CoreClient {
            tx: req_tx,
            hwnd,
        },
        init,
        join,
    ))
}

fn core_thread(
    app: AppHandle,
    req_rx: Receiver<CoreRequest>,
    config: Config,
    _autostart: bool,
    mutex: Option<isize>,
    init_tx: Sender<Result<(isize, InitInfo), String>>,
) -> Result<(), String> {
    let core = Core::new(app, config, mutex);
    let mut host = Box::new(CoreHost {
        core,
        req_rx,
        busy: false,
        pending_requests: false,
        queued: VecDeque::new(),
    });

    let class_name = win32::to_wide(HIDDEN_CLASS);
    let title = win32::to_wide(WINDOW_TITLE);
    let hwnd = unsafe {
        if let Err(error) = win32::register_class(HIDDEN_CLASS, Some(hidden_wndproc), null_mut()) {
            let _ = init_tx.send(Err(format!("{error:#}")));
            return Err(format!("{error:#}"));
        }
        let ptr = (&mut *host) as *mut CoreHost as *const c_void;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            win32::hinstance(),
            ptr,
        );
        if hwnd.is_null() {
            let message = format!(
                "не удалось создать скрытое окно: {}",
                win32::last_error_text()
            );
            let _ = init_tx.send(Err(message.clone()));
            return Err(message);
        }
        SetTimer(hwnd, TIMER_POLL, 200, None);
        hwnd
    };

    host.core.hidden = hwnd;
    host.core.refresh_layouts();
    unsafe {
        match input::start(hwnd) {
            Ok(()) => {
                host.core.running = true;
            }
            Err(error) => {
                log::error(&format!("autocorrect hook failed: {error}"));
                host.core.running = false;
                host.core.set_status(error, true);
            }
        }
    }
    host.core.sync_autocorrect();
    host.core.report_hotkey_errors();
    if host.core.current_klid.is_some() {
        host.core.selected_klid = host.core.current_klid.clone();
    }
    if host.core.config.interface.settings_tab == "exceptions" {
        host.core.reload_processes();
    }
    host.core.ensure_editor_valid();

    let init = InitInfo {
        interface: host.core.config.interface.clone(),
    };
    if init_tx.send(Ok((hwnd as isize, init))).is_err() {
        unsafe {
            host.busy = true;
            host.core.shutdown();
        }
        return Ok(());
    }

    let mut message: MSG = unsafe { std::mem::zeroed() };
    loop {
        let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if result == 0 {
            break;
        }
        if result == -1 {
            log::error(&format!("GetMessageW failed: {}", win32::last_error_text()));
            break;
        }
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    while let Ok(request) = host.req_rx.try_recv() {
        let _ = request
            .reply
            .send(Err("Приложение закрывается.".to_string()));
    }
    unsafe {
        host.busy = true;
        host.core.shutdown();
    }
    Ok(())
}

fn payload_string(payload: &Value, key: &str) -> String {
    payload
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn payload_index(payload: &Value) -> Option<usize> {
    payload
        .get("index")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
}

fn error_short(error: &str) -> &str {
    if error.contains("занято") {
        "занято"
    } else if error.contains("F12") {
        "F12"
    } else {
        "ошибка"
    }
}

fn split_list(text: &str) -> Vec<String> {
    text.split(['\n', '\r', ',', ';'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn snippet_fields_differ(
    trigger: &str,
    text: &str,
    enabled: bool,
    current: Option<&snippets::Snippet>,
) -> bool {
    match current {
        Some(snippet) => match snippets::validate(trigger, text) {
            Ok((trigger, replacement)) => {
                trigger != snippet.trigger
                    || replacement != snippets::normalize_newlines(&snippet.replacement)
                    || enabled != snippet.enabled
            }
            Err(_) => true,
        },
        None => !trigger.trim().is_empty() || !text.is_empty() || !enabled,
    }
}

fn dialog_path(file: &[u16]) -> Option<PathBuf> {
    let length = file
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(file.len());
    if length == 0 {
        None
    } else {
        Some(PathBuf::from(String::from_utf16_lossy(&file[..length])))
    }
}

fn choose_program(hwnd: HWND) -> Option<String> {
    let mut file = vec![0u16; 1024];
    let filter = win32::to_wide("Программы (*.exe)\0*.exe\0Все файлы (*.*)\0*.*\0");
    let title = win32::to_wide("Добавить программу в исключения");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let length = file
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(file.len());
    if length == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&file[..length]))
}

fn choose_config_export_path(hwnd: HWND) -> Option<PathBuf> {
    let mut file = vec![0u16; 1024];
    for (slot, unit) in file.iter_mut().zip("config.json".encode_utf16()) {
        *slot = unit;
    }
    let filter = win32::to_wide("Настройки MyKeySwitch (*.json)\0*.json\0Все файлы (*.*)\0*.*\0");
    let title = win32::to_wide("Экспорт настроек MyKeySwitch");
    let extension = win32::to_wide("json");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return None;
    }
    dialog_path(&file)
}

fn choose_config_import_path(hwnd: HWND) -> Option<PathBuf> {
    let mut file = vec![0u16; 1024];
    let filter = win32::to_wide("Настройки MyKeySwitch (*.json)\0*.json\0Все файлы (*.*)\0*.*\0");
    let title = win32::to_wide("Импорт настроек MyKeySwitch");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    dialog_path(&file)
}

#[allow(dead_code)]
fn _assert_hotkey_serde(hotkey: Hotkey) -> Value {
    json!({ "vk": hotkey.vk })
}
