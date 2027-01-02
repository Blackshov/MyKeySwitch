use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, HFONT, HGDIOBJ};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, PostQuitMessage, RegisterWindowMessageW, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, ShowWindow, CREATESTRUCTW, GWLP_USERDATA, HICON, WM_CLOSE,
    WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MBUTTONUP, WM_NCCREATE,
    WM_QUERYENDSESSION, WM_RBUTTONUP, WM_TIMER, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use crate::autostart;
use crate::config::{Config, Hotkey, UPDATE_REPO};
use crate::flags::FlagCache;
use crate::history;
use crate::hotkeys;
use crate::input;
use crate::layouts::{self, Layout};
use crate::log;
use crate::processes;
use crate::settings;
use crate::theme;
use crate::tray;
use crate::undo_button;
use crate::update;
use crate::win32;
use crate::win32::{
    SW_HIDE as SW_HIDE_CMD, SW_RESTORE as SW_RESTORE_CMD, SW_SHOW as SW_SHOW_CMD,
    SW_SHOWMAXIMIZED as SW_SHOWMAXIMIZED_CMD,
};

const HIDDEN_CLASS: &str = "MyKeySwitch.HiddenWindow";
const TIMER_POLL: usize = 1;
const WINDOW_TITLE: &str = "MyKeySwitch";
const MUTEX_NAME: &str = r"Local\MyKeySwitch-7c6eb03b-0e5d-4a30-9f13-7a11c7d4a9e2";
const HOTKEY_ID_BASE: i32 = 1000;
const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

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
    fn capture_token(self) -> &'static str {
        match self {
            Self::Manual => "action:manual",
            Self::Undo => "action:undo",
            Self::Suspend => "action:suspend",
            Self::SelectionLayout => "action:selection-layout",
            Self::SelectionCase => "action:selection-case",
            Self::SelectionTranslit => "action:selection-translit",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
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

    fn label(self) -> &'static str {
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

pub struct App {
    pub hidden: HWND,
    pub settings: HWND,
    pub config: Config,
    pub layouts: Vec<Layout>,
    layouts_source: String,
    layouts_signature: String,
    layout_poll_ticks: u32,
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
    tray_retry_ticks: u32,
    pub capture_active: bool,
    pub capture_target: Option<String>,
    pub selected_klid: Option<String>,
    pub settings_page: u8,
    pub settings_data_mode: u8,
    pub editing_snippet: Option<usize>,
    pub snippet_enabled: bool,
    pub history_query: String,
    pub ui_state_dirty: bool,
    pub status: String,
    pub status_error: bool,
    pub dpi: u32,
    seen_corrections: u64,
    pub update_rx: Option<Receiver<update::UpdateEvent>>,
    pub update_info: Option<update::UpdateInfo>,
    next_update_check: Instant,
    pub heading_font: HFONT,
    pub body_font: HFONT,
    pub bold_font: HFONT,
    pub small_font: HFONT,
    retired_fonts: Vec<HFONT>,
}

impl App {
    pub fn new(config: Config) -> Self {
        let dpi = win32::system_dpi();
        let mut app = Self {
            hidden: null_mut(),
            settings: null_mut(),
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
            taskbar_created: 0,
            tray_added: false,
            tray_cc: None,
            tray_tooltip: String::new(),
            tray_add_logged: false,
            tray_retry_ticks: 0,
            capture_active: false,
            capture_target: None,
            selected_klid: None,
            settings_page: 0,
            settings_data_mode: 0,
            editing_snippet: None,
            snippet_enabled: true,
            history_query: String::new(),
            ui_state_dirty: false,
            status: String::new(),
            status_error: false,
            dpi,
            seen_corrections: 0,
            update_rx: None,
            update_info: None,
            next_update_check: Instant::now() + Duration::from_secs(8),
            heading_font: null_mut(),
            body_font: null_mut(),
            bold_font: null_mut(),
            small_font: null_mut(),
            retired_fonts: Vec::new(),
        };
        let message = win32::to_wide("TaskbarCreated");
        app.taskbar_created = unsafe { RegisterWindowMessageW(message.as_ptr()) };
        app.ensure_fonts(dpi);
        app
    }

    pub fn ensure_fonts(&mut self, dpi: u32) {
        if dpi == self.dpi && !self.body_font.is_null() {
            return;
        }
        unsafe {
            let heading = win32::create_font(16.0, win32::semibold_weight(), dpi, "Segoe UI");
            let body = win32::create_font(9.5, win32::normal_weight(), dpi, "Segoe UI");
            let bold = win32::create_font(9.5, win32::semibold_weight(), dpi, "Segoe UI");
            let small = win32::create_font(8.5, win32::normal_weight(), dpi, "Segoe UI");
            for old in [
                self.heading_font,
                self.body_font,
                self.bold_font,
                self.small_font,
            ] {
                if !old.is_null() {
                    self.retired_fonts.push(old);
                }
            }
            self.heading_font = heading;
            self.body_font = body;
            self.bold_font = bold;
            self.small_font = small;
            self.dpi = dpi;
        }
    }

    fn delete_fonts(&mut self) {
        unsafe {
            for font in self.retired_fonts.drain(..) {
                win32::delete_object(font as HGDIOBJ);
            }
            for font in [
                self.heading_font,
                self.body_font,
                self.bold_font,
                self.small_font,
            ] {
                win32::delete_object(font as HGDIOBJ);
            }
        }
        self.heading_font = null_mut();
        self.body_font = null_mut();
        self.bold_font = null_mut();
        self.small_font = null_mut();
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

    pub fn refresh_layouts(&mut self) {
        self.layouts_source = layouts::source_signature();
        self.layouts = layouts::enumerate();
        self.layouts_signature = layouts::signature(&self.layouts);
        self.sync_autocorrect();
        self.reregister_hotkeys();
        self.poll_layout(true);
    }

    /// Re-read the Windows layout list and apply it if it changed. Called from
    /// the poll timer so adding or removing a language in Windows shows up
    /// without restarting the app or pressing "Обновить список".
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
        if !self.settings.is_null() {
            settings::refresh(self);
        }
    }

    pub fn sync_autocorrect(&self) {
        let mut ru: HKL = std::ptr::null_mut();
        let mut en: HKL = std::ptr::null_mut();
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

    /// Persist layout rules learned from the double press of the manual key.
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
        if !self.settings.is_null() {
            settings::refresh(self);
        }
    }

    pub fn reload_layouts(&mut self) {
        self.refresh_layouts();
        self.report_hotkey_errors();
        if !self.settings.is_null() {
            settings::refresh(self);
        }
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
        if !self.settings.is_null() {
            unsafe {
                InvalidateRect(self.settings, null(), 0);
            }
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

    pub fn flag_icon(&mut self, country: Option<&str>, size: u32) -> HICON {
        self.flags.icon_for(country, size)
    }

    pub fn retry_tray(&mut self) {
        if self.tray_added {
            self.tray_retry_ticks = 0;
            return;
        }
        // Shell_NotifyIcon can fail while Explorer is still starting at logon.
        // Retry every five seconds until the icon is accepted.
        self.tray_retry_ticks = (self.tray_retry_ticks + 1) % 25;
        if self.tray_retry_ticks == 0 {
            self.update_tray(true);
        }
    }

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.status_error = error;
        if !self.settings.is_null() {
            unsafe {
                InvalidateRect(self.settings, null(), 0);
            }
        }
    }

    /// Start a GitHub release check. The network work happens on a worker
    /// thread and reports back through `update_rx`.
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
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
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

    fn update_interval(&self) -> Duration {
        let hours = self.config.updates.check_interval_hours.clamp(1, 24 * 30);
        Duration::from_secs(u64::from(hours) * 60 * 60)
    }

    /// Called once after the message loop ends. If a verified installer is
    /// waiting and this is an installed copy, a helper finishes the update
    /// silently and restarts MyKeySwitch.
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

    /// Toggle autocorrection and persist the choice. Used by the settings
    /// checkbox and the both-Shift gesture.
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
        if !self.settings.is_null() {
            settings::refresh(self);
        }
        enabled
    }

    /// Pause or resume autocorrection for this session only. Mirrors the
    /// Ctrl+Alt+P hotkey and is available from the tray menu.
    pub fn toggle_autocorrect_pause(&mut self) -> bool {
        if !self.config.autocorrect.enabled {
            self.set_status("Автокоррекция выключена.", false);
            return false;
        }
        let suspended = input::set_suspended(!input::suspended());
        self.set_status(
            if suspended {
                "Автокоррекция на паузе. Ctrl+Alt+P — возобновить."
            } else {
                "Автокоррекция возобновлена."
            },
            false,
        );
        log::info(&format!("autocorrect suspended from tray: {suspended}"));
        self.update_tray(true);
        self.update_undo_button();
        if !self.settings.is_null() {
            settings::refresh(self);
        }
        suspended
    }

    pub fn show_settings(&mut self) {
        if self.settings.is_null() {
            return;
        }
        self.poll_layout(true);
        let visible = unsafe { IsWindowVisible(self.settings) != 0 };
        unsafe {
            let command = if IsIconic(self.settings) != 0 {
                SW_RESTORE_CMD
            } else if !visible && self.config.interface.window_maximized {
                SW_SHOWMAXIMIZED_CMD
            } else {
                SW_SHOW_CMD
            };
            ShowWindow(self.settings, command);
        }
        settings::on_show(self);
        unsafe {
            SetForegroundWindow(self.settings);
        }
    }

    /// Save settings changed by the settings page and apply them without a
    /// restart. Returns true on success.
    pub fn persist_settings(&mut self, message: &str) -> bool {
        if let Err(error) = self.config.save() {
            self.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
            return false;
        }
        self.config.migrated_from_v1 = false;
        self.sync_autocorrect();
        self.update_tray(true);
        if !self.settings.is_null() {
            settings::refresh(self);
        }
        self.set_status(message.to_string(), false);
        true
    }

    pub fn apply_theme(&mut self) {
        theme::set_mode(self.config.interface.theme);
        settings::apply_control_themes(self);
        if !self.settings.is_null() {
            unsafe {
                theme::apply_window_theme(self.settings);
                InvalidateRect(self.settings, null(), 1);
            }
        }
        if !self.hidden.is_null() {
            unsafe {
                theme::apply_window_theme(self.hidden);
            }
        }
    }

    /// Keep the floating "Отменить" button in sync with the undo journal.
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
        undo_button::show(self.hidden, self.dpi);
    }

    pub fn toggle_settings(&mut self) {
        if self.settings.is_null() {
            return;
        }
        let visible = unsafe { IsWindowVisible(self.settings) != 0 };
        let minimized = unsafe { IsIconic(self.settings) != 0 };
        if visible && !minimized {
            self.hide_settings();
        } else {
            self.show_settings();
        }
    }

    pub fn hide_settings(&mut self) {
        if self.settings.is_null() {
            return;
        }
        self.cancel_capture();
        settings::flush_text_edits(self);
        settings::persist_ui_state(self);
        unsafe {
            ShowWindow(self.settings, SW_HIDE_CMD);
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
                    settings::update_capture_ui(self);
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
                    settings::update_capture_ui(self);
                }
                Err(error) => {
                    log::error(&format!("action hotkey capture failed: {error}"));
                    self.set_status(error, true);
                }
            }
        }
    }

    pub fn cancel_capture(&mut self) {
        if self.capture_active || unsafe { hotkeys::is_capturing() } {
            unsafe {
                hotkeys::cancel_capture();
            }
            self.capture_active = false;
            self.capture_target = None;
            settings::update_capture_ui(self);
        }
    }

    pub fn on_capture_done(&mut self) {
        let result = unsafe { hotkeys::finish_capture() };
        self.capture_active = false;
        let target = self.capture_target.take();
        settings::update_capture_ui(self);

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

    fn assign_action_hotkey(&mut self, action: ActionKey, hotkey: Hotkey) {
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
        self.sync_autocorrect();
        self.set_status(
            format!(
                "Клавиша для действия «{}»: {}.",
                action.label(),
                hotkeys::format_hotkey(&hotkey)
            ),
            false,
        );
        if !self.settings.is_null() {
            settings::refresh(self);
        }
    }

    fn assign_hotkey(&mut self, klid: &str, hotkey: Hotkey) {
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
            settings::refresh(self);
            return;
        }

        let name = self
            .layouts
            .iter()
            .find(|layout| layout.klid == klid)
            .map(|layout| layout.name.clone())
            .unwrap_or_else(|| klid.to_string());
        self.set_status(
            format!(
                "Для «{name}» назначено {}.",
                hotkeys::format_hotkey(&hotkey)
            ),
            false,
        );
        settings::refresh(self);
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
            settings::refresh(self);
            return;
        }
        self.reregister_hotkeys();
        self.set_status("Сочетание сброшено.", false);
        settings::refresh(self);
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
            if !self.settings.is_null() {
                unsafe {
                    InvalidateRect(self.settings, null(), 0);
                }
            }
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
                let text = if enabled {
                    "Автозапуск включён."
                } else {
                    "Автозапуск выключен."
                };
                self.set_status(text, false);
            }
            Err(error) => {
                self.set_status(format!("Не удалось изменить автозапуск: {error:#}"), true);
            }
        }
        if !self.settings.is_null() {
            settings::refresh(self);
        }
    }

    fn open_tray_menu(&mut self) {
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

    fn on_tray_message(&mut self, message: u32) {
        match message {
            WM_LBUTTONUP => self.toggle_settings(),
            WM_RBUTTONUP => self.open_tray_menu(),
            WM_MBUTTONUP => self.switch_next_layout(),
            WM_LBUTTONDBLCLK => self.show_settings(),
            _ => {}
        }
    }

    fn switch_next_layout(&mut self) {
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

    fn request_exit(&mut self) {
        unsafe {
            PostMessageW(self.hidden, WM_CLOSE, 0, 0);
        }
    }

    pub unsafe fn cleanup(&mut self) {
        input::stop();
        undo_button::shutdown();
        hotkeys::cancel_capture();
        if !self.settings.is_null() {
            settings::flush_text_edits(self);
        }
        self.capture_active = false;
        for id in self.hotkey_ids.keys() {
            UnregisterHotKey(self.hidden, *id);
        }
        self.hotkey_ids.clear();
        if self.tray_added && !self.hidden.is_null() {
            tray::delete(self.hidden);
            self.tray_added = false;
        }
        if !self.settings.is_null() {
            settings::persist_ui_state(self);
            DestroyWindow(self.settings);
            self.settings = null_mut();
        }
        if !self.hidden.is_null() && IsWindow(self.hidden) != 0 {
            DestroyWindow(self.hidden);
        }
        self.hidden = null_mut();
        self.flags.destroy_all();
        self.process_icons.destroy_all();
        self.delete_fonts();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.flags.destroy_all();
        self.process_icons.destroy_all();
    }
}

pub fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let autostart_mode = args.iter().any(|arg| arg == "--autostart");
    let list_layouts = args.iter().any(|arg| arg == "--list-layouts");

    unsafe {
        win32::init_dpi_awareness();
    }
    log::init();
    log::info(&format!(
        "args: {args:?}; exe: {}; autostart value: {:?}",
        std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "?".to_string()),
        autostart::current_value()
    ));
    log::info(&format!("autostart effective: {}", autostart::is_enabled()));
    log::info(&format!("history entries: {}", history::count()));

    if update::helper_requested(&args) {
        if let Err(error) = update::run_helper(&args) {
            log::error(&format!("update helper: {error:#}"));
        }
        return Ok(());
    }
    update::cleanup_stale();

    if list_layouts {
        print_layouts();
        return Ok(());
    }

    let mutex = create_single_instance_mutex();
    if let Some(handle) = mutex {
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            if !autostart_mode {
                notify_existing_instance();
            }
            return Ok(());
        }
    }

    let mut config = Config::load();
    theme::set_mode(config.interface.theme);
    let needs_config_save = config.new_install || config.migrated_from_v1;
    if needs_config_save {
        if let Err(error) = config.save() {
            log::error(&format!("initial config save failed: {error:#}"));
        }
    }
    if config.migrated_from_v1 {
        log::info("config migrated from v1: autocorrect disabled until enabled in settings");
    }
    let mut app = Box::new(App::new(config));
    let class_name = win32::to_wide(HIDDEN_CLASS);
    let title = win32::to_wide(WINDOW_TITLE);
    unsafe {
        win32::register_class(HIDDEN_CLASS, Some(hidden_wndproc), null_mut())?;
        let app_ptr = (&mut *app) as *mut App as *const c_void;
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
            app_ptr,
        );
        if hwnd.is_null() {
            anyhow::bail!(
                "не удалось создать скрытое окно: {}",
                win32::last_error_text()
            );
        }
        app.hidden = hwnd;
        SetTimer(hwnd, TIMER_POLL, 200, None);
    }

    app.settings = settings::create(&mut app)?;
    app.refresh_layouts();
    unsafe {
        if let Err(error) = input::start(app.hidden) {
            log::error(&format!("autocorrect hook failed: {error}"));
            app.set_status(error, true);
        }
    }
    app.sync_autocorrect();
    settings::refresh(&mut app);
    app.report_hotkey_errors();

    if !autostart_mode {
        app.show_settings();
    }

    let mut message: windows_sys::Win32::UI::WindowsAndMessaging::MSG =
        unsafe { std::mem::zeroed() };
    loop {
        let result = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetMessageW(&mut message, null_mut(), 0, 0)
        };
        if result == 0 {
            break;
        }
        if result == -1 {
            log::error(&format!("GetMessageW failed: {}", win32::last_error_text()));
            break;
        }
        let handled = settings::is_message_for_settings(app.settings, &mut message);
        if !handled {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::TranslateMessage(&message);
                windows_sys::Win32::UI::WindowsAndMessaging::DispatchMessageW(&message);
            }
        }
    }

    unsafe {
        app.schedule_update_on_exit();
        app.cleanup();
        if let Some(handle) = mutex {
            CloseHandle(handle);
        }
    }
    log::info("---- MyKeySwitch stop ----");
    Ok(())
}

fn create_single_instance_mutex() -> Option<windows_sys::Win32::Foundation::HANDLE> {
    let mutex_name = match std::env::var("MYKEYSWITCH_INSTANCE") {
        Ok(value) if !value.trim().is_empty() => {
            format!(r"Local\MyKeySwitch-test-{}", value.trim())
        }
        _ => MUTEX_NAME.to_string(),
    };
    let name = win32::to_wide(&mutex_name);
    let handle = unsafe { CreateMutexW(null::<SECURITY_ATTRIBUTES>(), 0, name.as_ptr()) };
    if handle.is_null() {
        log::error(&format!(
            "CreateMutexW failed: {}",
            win32::last_error_text()
        ));
        None
    } else {
        Some(handle)
    }
}

fn notify_existing_instance() {
    let class_name = win32::to_wide(HIDDEN_CLASS);
    for _ in 0..20 {
        let hwnd = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(class_name.as_ptr(), null())
        };
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, win32::WM_SHOW_SETTINGS, 0, 0);
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn print_layouts() {
    let config = Config::load();
    let layouts = layouts::enumerate();
    let hkl = layouts::current_hkl();
    let current = layouts::find_current(&layouts, hkl);
    println!("MyKeySwitch: найдено раскладок: {}", layouts.len());
    for (index, layout) in layouts.iter().enumerate() {
        let hotkey = config
            .hotkeys
            .get(&layout.klid)
            .map(hotkeys::format_hotkey)
            .unwrap_or_else(|| "—".to_string());
        println!(
            "{:>2}. klid={} effective={} hkl={:p} langid=0x{:04X} country={} name={} flag={} hotkey={}",
            index + 1,
            layout.klid,
            layout.effective_klid,
            layout.hkl,
            layout.langid,
            layout.country.as_deref().unwrap_or("?"),
            layout.name,
            layout.flag_file(),
            hotkey
        );
    }
    match current {
        Some(index) => println!("Текущая: {} ({})", layouts[index].klid, layouts[index].name),
        None => println!("Текущая: не определена (hkl={hkl:p})"),
    }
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

    let app_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if app_ptr.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let app = &mut *app_ptr;

    match message {
        WM_HOTKEY => {
            let id = wparam as i32;
            if let Some(klid) = app.hotkey_ids.get(&id).cloned() {
                if let Some(index) = app.layouts.iter().position(|layout| layout.klid == klid) {
                    app.switch_to_layout_index(index, false);
                }
            }
            0
        }
        WM_TIMER if wparam == TIMER_POLL => {
            app.layout_poll_ticks = app.layout_poll_ticks.wrapping_add(1);
            if app.layout_poll_ticks >= 25 {
                app.layout_poll_ticks = 0;
                app.check_layouts_changed();
            }
            app.poll_layout(false);
            app.retry_tray();
            app.apply_pending_rule();
            app.poll_updates();
            app.maybe_check_updates();
            input::tick();
            app.update_undo_button();
            0
        }
        WM_CLOSE => {
            // Keep the hidden window alive until cleanup removes the tray icon and hotkeys.
            PostQuitMessage(0);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_QUERYENDSESSION => 1,
        win32::WM_SHOW_SETTINGS => {
            app.show_settings();
            0
        }
        win32::WM_CAPTURE_DONE => {
            app.on_capture_done();
            0
        }
        win32::WM_AUTOCORRECT_STATE => {
            let suspended = wparam != 0;
            app.set_status(
                if suspended {
                    "Автокоррекция приостановлена до перезапуска. Ctrl+Alt+P — возобновить."
                } else {
                    "Автокоррекция возобновлена."
                },
                false,
            );
            app.update_tray(true);
            app.update_undo_button();
            if !app.settings.is_null() {
                settings::refresh(app);
            }
            0
        }
        win32::WM_AUTOCORRECT_TOGGLE => {
            let enabled = app.toggle_autocorrect();
            app.set_status(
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
            crate::selection::start(wparam, hwnd);
            0
        }
        win32::WM_AUTOCORRECT_NOTICE => {
            if let Some(notice) = input::take_notice().or_else(crate::selection::take_notice) {
                if app.config.notifications.enabled && app.tray_added {
                    tray::balloon(
                        app.hidden,
                        "MyKeySwitch",
                        &notice,
                        app.config.notifications.sound,
                    );
                }
                app.set_status(notice, false);
            }
            0
        }
        win32::WM_UNDO_BUTTON => {
            undo_button::hide();
            match input::request_undo() {
                Ok(()) => app.set_status("Исправление отменено.", false),
                Err(reason) => app.set_status(format!("Отмена невозможна: {reason}"), true),
            }
            0
        }
        win32::WM_TRAY_CALLBACK => {
            // Legacy NOTIFYICONDATA callback: wParam is the icon id, lParam is the
            // mouse message (WM_LBUTTONUP, WM_RBUTTONUP, WM_LBUTTONDBLCLK, ...).
            app.on_tray_message(lparam as u32);
            0
        }
        other if other == app.taskbar_created && other != 0 => {
            app.tray_added = false;
            app.tray_add_logged = false;
            app.tray_cc = None;
            app.update_tray(true);
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}
