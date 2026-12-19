#![allow(static_mut_refs)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_BACK, VK_CAPITAL,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW,
    GetWindowThreadProcessId, SetWindowsHookExW, UnhookWindowsHookEx, ES_PASSWORD, GUITHREADINFO,
    GWL_STYLE, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
};

use crate::config::{Config, Hotkey, ModifierAction};
use crate::dictionary::{self, Dictionaries};
use crate::engine::{
    CorrectionKind, Engine, EngineConfig, Injection, Outcome, Trigger, UndoOutcome,
};
use crate::history;
use crate::hotkeys;
use crate::keymap::{self, Lang};
use crate::layouts;
use crate::log;
use crate::selection;
use crate::snippets::{self, Snippet};
use crate::win32;

const INJECT_MAGIC: usize = 0x4B53_494E_4A45_4354;

static RU_HKL: AtomicUsize = AtomicUsize::new(0);
static EN_HKL: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static HOOK: Cell<HHOOK> = const { Cell::new(std::ptr::null_mut()) };
    static MOUSE_HOOK: Cell<HHOOK> = const { Cell::new(std::ptr::null_mut()) };
    static RUNTIME: RefCell<Runtime> = RefCell::new(Runtime::new());
}

struct Runtime {
    engine: Engine,
    autocorrect_enabled: bool,
    manual_key: Hotkey,
    undo_key: Hotkey,
    suspend_key: Hotkey,
    selection_layout_key: Hotkey,
    selection_case_key: Hotkey,
    selection_translit_key: Hotkey,
    exception_processes: BTreeSet<String>,
    last_foreground: HWND,
    last_focus: HWND,
    process_excepted: bool,
    password_focus: bool,
    foreground_excepted: bool,
    suspended: bool,
    history_enabled: bool,
    history_limit: usize,
    notify: bool,
    single_shift: ModifierAction,
    single_ctrl: ModifierAction,
    double_shift: bool,
    both_shift_toggle: bool,
    gesture: GestureState,
    manual_down: bool,
    last_manual: Option<Instant>,
    pending_rule: Option<(String, Lang)>,
    pending: Option<PendingInjection>,
    notice: Option<String>,
    hidden: HWND,
}

#[derive(Default)]
struct GestureState {
    shift_left: bool,
    shift_right: bool,
    ctrl_left: bool,
    ctrl_right: bool,
    shift_used: bool,
    ctrl_used: bool,
    both_shift_fired: bool,
    last_shift_tap: Option<Instant>,
    pending_shift: Option<Instant>,
}

impl GestureState {
    fn shift_down(&self) -> bool {
        self.shift_left || self.shift_right
    }

    fn ctrl_down(&self) -> bool {
        self.ctrl_left || self.ctrl_right
    }

    fn break_sequence(&mut self) {
        self.last_shift_tap = None;
        self.pending_shift = None;
    }
}

struct PendingInjection {
    injection: Injection,
    foreground: HWND,
}

impl Runtime {
    fn new() -> Self {
        Self {
            engine: Engine::default(),
            autocorrect_enabled: true,
            manual_key: Hotkey::default(),
            undo_key: Hotkey::default(),
            suspend_key: Hotkey::default(),
            selection_layout_key: Hotkey::default(),
            selection_case_key: Hotkey::default(),
            selection_translit_key: Hotkey::default(),
            exception_processes: BTreeSet::new(),
            last_foreground: std::ptr::null_mut(),
            last_focus: std::ptr::null_mut(),
            process_excepted: false,
            password_focus: false,
            foreground_excepted: false,
            suspended: false,
            history_enabled: false,
            history_limit: 1000,
            notify: true,
            single_shift: ModifierAction::Off,
            single_ctrl: ModifierAction::Off,
            double_shift: true,
            both_shift_toggle: true,
            gesture: GestureState::default(),
            manual_down: false,
            last_manual: None,
            pending_rule: None,
            pending: None,
            notice: None,
            hidden: std::ptr::null_mut(),
        }
    }
}

pub unsafe fn start(hidden: HWND) -> Result<(), String> {
    if !HOOK.with(|hook| hook.get().is_null()) {
        return Ok(());
    }
    // Load dictionaries before the first keystroke so the first correction does
    // not stall the keyboard hook.
    let _ = Dictionaries::get(Lang::En);
    let _ = Dictionaries::get(Lang::Ru);

    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), win32::hinstance(), 0);
    if hook.is_null() {
        return Err(format!(
            "не удалось установить перехват клавиатуры: {}",
            win32::last_error_text()
        ));
    }
    HOOK.with(|slot| slot.set(hook));
    RUNTIME.with(|cell| cell.borrow_mut().hidden = hidden);
    let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), win32::hinstance(), 0);
    if mouse.is_null() {
        log::error(&format!(
            "autocorrect mouse hook failed: {}",
            win32::last_error_text()
        ));
    } else {
        MOUSE_HOOK.with(|slot| slot.set(mouse));
    }
    log::info("autocorrect keyboard hook installed");
    if allow_synthetic() {
        log::info("autocorrect: synthetic input is allowed (test mode)");
    }
    Ok(())
}

fn allow_synthetic() -> bool {
    static ALLOW: OnceLock<bool> = OnceLock::new();
    *ALLOW.get_or_init(|| {
        std::env::var("MYKEYSWITCH_TEST_SYNTHETIC")
            .map(|value| value.trim() == "1")
            .unwrap_or(false)
    })
}

pub unsafe fn stop() {
    let hook = HOOK.with(|slot| slot.replace(std::ptr::null_mut()));
    if !hook.is_null() {
        UnhookWindowsHookEx(hook);
        log::info("autocorrect keyboard hook removed");
    }
    let mouse = MOUSE_HOOK.with(|slot| slot.replace(std::ptr::null_mut()));
    if !mouse.is_null() {
        UnhookWindowsHookEx(mouse);
    }
}

pub fn is_running() -> bool {
    HOOK.with(|hook| !hook.get().is_null())
}

pub fn configure(config: &Config) {
    let autocorrect = &config.autocorrect;
    let exceptions_enabled = config.exceptions.enabled;
    let mut exception_words = BTreeSet::new();
    if exceptions_enabled {
        exception_words.extend(
            config
                .exceptions
                .words
                .iter()
                .map(|word| normalize_word(word))
                .filter(|word| !word.is_empty()),
        );
    }
    let exception_processes = if exceptions_enabled {
        config
            .exceptions
            .processes
            .iter()
            .map(|name| normalize_process(name))
            .filter(|name| !name.is_empty())
            .collect()
    } else {
        BTreeSet::new()
    };

    let mut custom_words = BTreeSet::new();
    custom_words.extend(
        config
            .rules
            .custom_words
            .iter()
            .map(|word| normalize_word(word))
            .filter(|word| !word.is_empty()),
    );
    let mut layout_rules = BTreeMap::new();
    for (word, target) in &config.rules.layout_rules {
        let word = normalize_word(word);
        let target = match target.to_ascii_lowercase().as_str() {
            "ru" => Some(Lang::Ru),
            "en" => Some(Lang::En),
            _ => None,
        };
        if let (false, Some(target)) = (word.is_empty(), target) {
            layout_rules.insert(word, target);
        }
    }

    let engine_config = EngineConfig {
        enabled: autocorrect.enabled,
        pause: Duration::from_millis(u64::from(autocorrect.pause_ms.clamp(100, 5_000))),
        early_switch: autocorrect.early_switch,
        early_threshold: autocorrect.early_threshold.clamp(2, 8),
        fix_double_caps: autocorrect.fix_double_caps,
        correct_typos: autocorrect.correct_typos,
        telegram_at: autocorrect.telegram_at,
        use_context: autocorrect.use_context,
        undo_timeout_ms: autocorrect.undo_timeout_ms.clamp(1_000, 120_000),
        exceptions: exception_words,
        custom_words,
        layout_rules,
        snippets: config.snippets.clone(),
    };

    RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        runtime.engine.configure(engine_config);
        runtime.autocorrect_enabled = autocorrect.enabled;
        if !autocorrect.enabled {
            runtime.suspended = false;
            runtime.pending = None;
        }
        runtime.manual_key = autocorrect.manual_key;
        runtime.undo_key = autocorrect.undo_hotkey;
        runtime.suspend_key = autocorrect.suspend_hotkey;
        runtime.selection_layout_key = autocorrect.selection_layout_hotkey;
        runtime.selection_case_key = autocorrect.selection_case_hotkey;
        runtime.selection_translit_key = autocorrect.selection_translit_hotkey;
        runtime.single_shift = autocorrect.single_shift;
        runtime.single_ctrl = autocorrect.single_ctrl;
        runtime.double_shift = autocorrect.double_shift;
        runtime.both_shift_toggle = autocorrect.both_shift_toggle;
        runtime.gesture = GestureState::default();
        runtime.exception_processes = exception_processes;
        runtime.history_enabled = config.history.enabled;
        runtime.history_limit = history::clamp_limit(config.history.limit);
        runtime.notify = config.notifications.enabled;
        runtime.last_foreground = std::ptr::null_mut();
    });
}

pub fn set_layouts(ru_hkl: HKL, en_hkl: HKL) {
    RU_HKL.store(ru_hkl as usize, Ordering::Relaxed);
    EN_HKL.store(en_hkl as usize, Ordering::Relaxed);
}

pub fn reset() {
    RUNTIME.with(|cell| cell.borrow_mut().engine.reset());
}

pub fn tick() {
    flush_pending();
    let now = Instant::now();
    flush_gestures(now);
    let injection = RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        if runtime.suspended {
            runtime.engine.reset();
            return None;
        }
        if !refresh_foreground(&mut runtime) {
            runtime.engine.reset();
            return None;
        }
        runtime.engine.tick(now)
    });
    if let Some(injection) = injection {
        apply_injection(&injection);
        flush_history();
    }
}

/// Undo is triggered while Ctrl+Alt are still physically down. Injecting text
/// with those modifiers held would be interpreted as shortcuts, so the
/// replacement waits until the keys are released.
fn flush_pending() {
    let pending = RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        runtime.pending.as_ref()?;
        let modifiers = ModifierState::current();
        if modifiers.ctrl || modifiers.alt || modifiers.win {
            return None;
        }
        runtime.pending.take()
    });
    let Some(pending) = pending else {
        return;
    };
    let foreground = unsafe { GetForegroundWindow() };
    if foreground != pending.foreground {
        log::info("autocorrect: undo cancelled because focus changed");
        return;
    }
    if apply_injection(&pending.injection) {
        flush_history();
    }
}

pub fn corrected_words() -> u64 {
    RUNTIME.with(|cell| cell.borrow().engine.corrected_words())
}

pub fn suspended() -> bool {
    RUNTIME.with(|cell| cell.borrow().suspended)
}

/// Pause or resume autocorrection for the current session. Returns the new
/// state. Cancels an in-flight undo so no queued injection fires after pausing.
pub fn set_suspended(suspended: bool) -> bool {
    RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        if runtime.suspended != suspended {
            runtime.suspended = suspended;
            runtime.pending = None;
            runtime.engine.reset();
            log::info(&format!("autocorrect suspended: {suspended}"));
        }
        runtime.suspended
    })
}

pub fn undo_ready() -> bool {
    RUNTIME.with(|cell| cell.borrow().engine.undo_ready())
}

/// Undo requested from the floating button. Unlike the Ctrl+Alt+Z hotkey no
/// modifiers are held, so the replacement can be injected right away.
pub fn request_undo() -> Result<(), String> {
    let now = Instant::now();
    let outcome = RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        if !refresh_foreground(&mut runtime) {
            return Err("Активное окно исключено из автокоррекции.".to_string());
        }
        match runtime.engine.undo(now) {
            UndoOutcome::Ready(plan) => {
                log::info(&format!(
                    "autocorrect: button undo '{}' -> '{}'",
                    plan.replacement, plan.original
                ));
                Ok(Injection {
                    backspaces: plan.backspaces,
                    text: plan.text,
                    trigger: None,
                    target: plan.target,
                    kind: CorrectionKind::Undo,
                })
            }
            UndoOutcome::Refused(reason) => Err(reason.to_string()),
        }
    });
    match outcome {
        Ok(injection) => {
            if apply_injection(&injection) {
                flush_history();
                Ok(())
            } else {
                Err("Не удалось вернуть исходное слово.".to_string())
            }
        }
        Err(reason) => Err(reason),
    }
}

pub fn take_notice() -> Option<String> {
    RUNTIME.with(|cell| cell.borrow_mut().notice.take())
}

/// Layout rule learned by double-pressing the manual correction key. The app
/// persists it to the configuration on its next timer tick.
pub fn take_rule() -> Option<(String, String)> {
    RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        let (word, target) = runtime.pending_rule.take()?;
        Some((
            word,
            match target {
                Lang::Ru => "ru".to_string(),
                Lang::En => "en".to_string(),
            },
        ))
    })
}

fn flush_history() {
    let completed = RUNTIME.with(|cell| cell.borrow_mut().engine.take_completed());
    let Some(completed) = completed else {
        return;
    };
    let notify = RUNTIME.with(|cell| {
        let runtime = cell.borrow();
        if runtime.history_enabled
            && !matches!(
                completed.kind,
                CorrectionKind::Undo | CorrectionKind::Telegram | CorrectionKind::Snippet
            )
        {
            history::record(
                &completed.original,
                &completed.replacement,
                runtime.history_limit,
            );
        }
        runtime.notify
            && !matches!(
                completed.kind,
                CorrectionKind::Undo | CorrectionKind::Telegram | CorrectionKind::Rollback
            )
    });
    if notify {
        let message = if completed.kind == CorrectionKind::Snippet {
            format!(
                "Сниппет раскрыт: «{}» ({} символов)",
                completed.original,
                completed.replacement.chars().count()
            )
        } else {
            format!(
                "Исправлено: «{}» → «{}»",
                completed.original, completed.replacement
            )
        };
        RUNTIME.with(|cell| {
            post_notice(&mut cell.borrow_mut(), message);
        });
    }
}

fn post_notice(runtime: &mut Runtime, message: impl Into<String>) {
    let message = message.into();
    log::info(&format!("autocorrect notice: {message}"));
    runtime.notice = Some(message);
    if runtime.hidden.is_null() {
        return;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
            runtime.hidden,
            win32::WM_AUTOCORRECT_NOTICE,
            0,
            0,
        );
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let event = &*(lparam as *const KBDLLHOOKSTRUCT);
    if event.dwExtraInfo == INJECT_MAGIC
        || ((event.flags & LLKHF_INJECTED) != 0 && !allow_synthetic())
    {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    if hotkeys::is_capturing() {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    flush_pending();

    let message = wparam as u32;
    let vk = event.vkCode;
    let scan = event.scanCode as u8;
    let scan_extended = event.flags & 0x01 != 0;
    let now = Instant::now();

    if message == WM_KEYUP || message == WM_SYSKEYUP {
        let injection = RUNTIME.with(|cell| {
            let mut runtime = cell.borrow_mut();
            if !runtime.manual_key.is_empty() && runtime.manual_key.vk == vk {
                runtime.manual_down = false;
            }
            gesture_key_up(&mut runtime, vk, scan, scan_extended, now)
        });
        if let Some(injection) = injection {
            apply_injection(&injection);
            flush_history();
        }
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    if message != WM_KEYDOWN && message != WM_SYSKEYDOWN {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let gesture_injection =
        RUNTIME.with(|cell| gesture_key_down(&mut cell.borrow_mut(), vk, scan, scan_extended, now));
    if let Some(injection) = gesture_injection {
        apply_injection(&injection);
        flush_history();
    }

    let modifiers = ModifierState::current();
    let shifted = modifiers.shift;
    let caps = caps_lock();
    let lang = current_lang();

    let (suppress, injection) = RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        if runtime.autocorrect_enabled && runtime.suspend_key.matches(vk, modifiers) {
            runtime.suspended = !runtime.suspended;
            runtime.pending = None;
            runtime.engine.reset();
            let state = runtime.suspended;
            let hidden = runtime.hidden;
            if !hidden.is_null() {
                windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hidden,
                    win32::WM_AUTOCORRECT_STATE,
                    if state { 1 } else { 0 },
                    0,
                );
            }
            log::info(&format!("autocorrect suspended: {state}"));
            return (true, None);
        }

        if runtime.manual_key.matches(vk, modifiers) {
            if runtime.manual_down {
                return (true, None);
            }
            runtime.manual_down = true;
            let double = runtime
                .last_manual
                .is_some_and(|at| now.saturating_duration_since(at) <= MANUAL_DOUBLE_TAP);
            runtime.last_manual = Some(now);
            if double {
                let rule = if runtime.suspended {
                    None
                } else {
                    runtime.engine.add_layout_rule_from_last(now)
                };
                match rule {
                    Some((word, target)) => {
                        runtime.pending_rule = Some((word.clone(), target));
                        post_notice(
                            &mut runtime,
                            format!(
                                "Правило раскладки сохранено: «{word}» → {}.",
                                match target {
                                    Lang::Ru => "русская",
                                    Lang::En => "английская",
                                }
                            ),
                        );
                    }
                    None => post_notice(
                        &mut runtime,
                        "Правило не добавлено: сначала исправьте слово, затем дважды нажмите клавишу.",
                    ),
                }
                return (true, None);
            }
            let injection = if runtime.suspended {
                None
            } else {
                runtime.engine.manual(now)
            };
            return (true, injection);
        }

        if runtime.selection_layout_key.matches(vk, modifiers) {
            post_selection_action(&runtime, win32::SELECTION_LAYOUT);
            return (true, None);
        }
        if runtime.selection_case_key.matches(vk, modifiers) {
            post_selection_action(&runtime, win32::SELECTION_CASE);
            return (true, None);
        }
        if runtime.selection_translit_key.matches(vk, modifiers) {
            post_selection_action(&runtime, win32::SELECTION_TRANSLIT);
            return (true, None);
        }

        if runtime.suspended {
            runtime.engine.reset();
            return (false, None);
        }

        if !refresh_foreground(&mut runtime) {
            runtime.engine.reset();
            return (false, None);
        }

        if runtime.undo_key.matches(vk, modifiers) {
            return match runtime.engine.undo(now) {
                UndoOutcome::Ready(plan) => {
                    log::info(&format!(
                        "autocorrect: undo '{}' -> '{}'",
                        plan.replacement, plan.original
                    ));
                    runtime.pending = Some(PendingInjection {
                        injection: Injection {
                            backspaces: plan.backspaces,
                            text: plan.text,
                            trigger: None,
                            target: plan.target,
                            kind: CorrectionKind::Undo,
                        },
                        foreground: unsafe { GetForegroundWindow() },
                    });
                    (true, None)
                }
                UndoOutcome::Refused(reason) => {
                    post_notice(&mut runtime, format!("Отмена невозможна: {reason}"));
                    (true, None)
                }
            };
        }

        if is_modifier_key(vk) || vk == VK_CAPITAL as u32 {
            return (false, None);
        }

        if modifiers.ctrl || modifiers.alt || modifiers.win {
            runtime.engine.reset();
            return (false, None);
        }

        if is_navigation_key(vk) {
            runtime.engine.reset();
            return (false, None);
        }

        if vk == VK_BACK as u32 {
            runtime.engine.on_backspace();
            return (false, None);
        }

        let Some(lang) = lang else {
            runtime.engine.reset();
            return (false, None);
        };

        if matches!(scan, 0x1C | 0x0F) || scan == 0x39 {
            let outcome =
                on_trigger_with_snippets(&mut runtime.engine, scan, shifted, caps, lang, now);
            return decision(outcome);
        }

        let Some(ch) = keymap::char_for(scan, shifted, caps, lang) else {
            runtime.engine.reset();
            return (false, None);
        };

        if ch.is_alphabetic() || ch == '\'' {
            let outcome = runtime.engine.on_key(scan, shifted, caps, Some(lang), now);
            return decision(outcome);
        }

        if ch.is_alphanumeric() {
            runtime.engine.on_nonletter(ch, now);
            return (false, None);
        }

        let outcome = on_trigger_with_snippets(&mut runtime.engine, scan, shifted, caps, lang, now);
        decision(outcome)
    });

    if let Some(injection) = injection {
        let sent = apply_injection(&injection);
        if suppress && !sent {
            return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
        }
    }
    flush_history();
    if suppress {
        1
    } else {
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

fn decision(outcome: Outcome) -> (bool, Option<Injection>) {
    (outcome.suppress, outcome.injection)
}

fn on_trigger_with_snippets(
    engine: &mut Engine,
    scan: u8,
    shifted: bool,
    caps: bool,
    lang: Lang,
    now: Instant,
) -> Outcome {
    let local = snippets::local_now();
    let mut render = |snippet: &Snippet| -> Option<String> {
        let clipboard = if snippets::uses_clipboard(&snippet.replacement) {
            match selection::read_clipboard_text() {
                Some(text) => Some(text),
                None => {
                    log::info(&format!(
                        "autocorrect: snippet '{}' skipped: clipboard unavailable",
                        snippet.trigger
                    ));
                    return None;
                }
            }
        } else {
            None
        };
        match snippets::render_checked(&snippet.replacement, &local, clipboard.as_deref()) {
            Ok(text) => Some(text),
            Err(error) => {
                log::info(&format!(
                    "autocorrect: snippet '{}' skipped: {error}",
                    snippet.trigger
                ));
                None
            }
        }
    };
    engine.on_trigger_rendered(scan, shifted, caps, lang, now, &mut render)
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let message = wparam as u32;
        if matches!(
            message,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_MOUSEWHEEL
                | WM_MOUSEHWHEEL
        ) {
            if matches!(
                message,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            ) && crate::undo_button::cursor_inside()
            {
                return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
            }
            RUNTIME.with(|cell| {
                let mut runtime = cell.borrow_mut();
                runtime.engine.reset();
                runtime.gesture.break_sequence();
                runtime.gesture.shift_used = false;
                runtime.gesture.ctrl_used = false;
            });
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

fn refresh_foreground(runtime: &mut Runtime) -> bool {
    let foreground = unsafe { GetForegroundWindow() };
    if foreground != runtime.last_foreground {
        runtime.last_foreground = foreground;
        runtime.last_focus = std::ptr::null_mut();
        runtime.engine.reset();
        runtime.gesture.break_sequence();
        runtime.gesture.shift_used = false;
        runtime.gesture.ctrl_used = false;
        runtime.process_excepted = if foreground.is_null() {
            true
        } else {
            let executable = foreground_executable(foreground);
            executable
                .as_deref()
                .map(|exe| {
                    runtime
                        .exception_processes
                        .contains(&normalize_process(exe))
                })
                .unwrap_or(true)
        };
    }

    let focus = focused_window(foreground);
    if focus != runtime.last_focus {
        runtime.last_focus = focus;
        runtime.engine.reset();
        runtime.password_focus = is_password_field(focus);
        if runtime.password_focus {
            log::info("autocorrect: password field detected, corrections disabled");
        }
    }

    runtime.foreground_excepted = runtime.process_excepted || runtime.password_focus;
    !runtime.foreground_excepted
}

fn focused_window(foreground: HWND) -> HWND {
    if foreground.is_null() {
        return std::ptr::null_mut();
    }
    let thread = unsafe { GetWindowThreadProcessId(foreground, std::ptr::null_mut()) };
    if thread == 0 {
        return std::ptr::null_mut();
    }
    let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    if unsafe { GetGUIThreadInfo(thread, &mut info) } == 0 {
        return std::ptr::null_mut();
    }
    info.hwndFocus
}

/// Password edits (`ES_PASSWORD`) are never corrected. Custom controls that
/// do not expose this style are not covered, but the standard Win32 ones are.
fn is_password_field(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let mut class = [0u16; 64];
    let length = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    if length <= 0 {
        return false;
    }
    let class = String::from_utf16_lossy(&class[..length as usize]);
    let edit_like = class.eq_ignore_ascii_case("Edit")
        || class.to_ascii_lowercase().contains("edit")
        || class.to_ascii_lowercase().contains("textbox");
    if !edit_like {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as usize;
    style & ES_PASSWORD as usize != 0
}

fn foreground_executable(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut process_id = 0u32;
        GetWindowThreadProcessId(hwnd, &mut process_id);
        if process_id == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
        if process.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(process);
        if result == 0 || size == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..size as usize]))
    }
}

fn normalize_process(name: &str) -> String {
    let path = Path::new(name);
    path.file_name()
        .and_then(|part| part.to_str())
        .unwrap_or(name)
        .to_ascii_lowercase()
}

fn normalize_word(word: &str) -> String {
    dictionary::normalize(word)
}

fn current_lang() -> Option<Lang> {
    let hkl = layouts::current_hkl();
    if hkl.is_null() {
        return None;
    }
    Lang::from_langid(layouts::hkl_langid(hkl))
}

fn caps_lock() -> bool {
    unsafe { GetKeyState(VK_CAPITAL as i32) & 1 != 0 }
}

#[derive(Debug, Clone, Copy, Default)]
struct ModifierState {
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
}

impl ModifierState {
    fn current() -> Self {
        unsafe {
            Self {
                ctrl: GetAsyncKeyState(VK_CONTROL as i32) < 0,
                alt: GetAsyncKeyState(VK_MENU as i32) < 0,
                shift: GetAsyncKeyState(VK_SHIFT as i32) < 0,
                win: GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0,
            }
        }
    }
}

impl Hotkey {
    fn matches(&self, vk: u32, modifiers: ModifierState) -> bool {
        !self.is_empty()
            && self.vk == vk
            && self.modifiers.ctrl == modifiers.ctrl
            && self.modifiers.alt == modifiers.alt
            && self.modifiers.shift == modifiers.shift
            && self.modifiers.win == modifiers.win
    }
}

const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(400);
const MANUAL_DOUBLE_TAP: Duration = Duration::from_millis(550);

fn shift_side(vk: u32, scan: u8) -> Option<bool> {
    match vk {
        0xA0 => Some(true),
        0xA1 => Some(false),
        0x10 => match scan {
            0x2A => Some(true),
            0x36 => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn ctrl_side(vk: u32, scan: u8, extended: bool) -> Option<bool> {
    match vk {
        0xA2 => Some(true),
        0xA3 => Some(false),
        0x11 if scan == 0x1D => Some(!extended),
        _ => None,
    }
}

fn is_alt_or_win(vk: u32) -> bool {
    matches!(vk, 0x12 | 0x5B | 0x5C | 0xA4 | 0xA5)
}

fn extra_modifiers_down() -> bool {
    unsafe {
        GetAsyncKeyState(VK_MENU as i32) < 0
            || GetAsyncKeyState(VK_LWIN as i32) < 0
            || GetAsyncKeyState(VK_RWIN as i32) < 0
    }
}

fn switch_layout_pair() {
    let Some(current) = current_lang() else {
        log::info("gesture: layout switch ignored outside RU/EN");
        return;
    };
    let target = match current {
        Lang::En => RU_HKL.load(Ordering::Relaxed) as HKL,
        Lang::Ru => EN_HKL.load(Ordering::Relaxed) as HKL,
    };
    if target.is_null() {
        log::error("gesture: target layout is unknown");
        return;
    }
    if layouts::switch_to_sync(target) {
        log::info(&format!(
            "gesture: switched layout to {:?}",
            current.other()
        ));
    } else {
        log::error("gesture: layout switch failed");
    }
}

fn post_selection_action(runtime: &Runtime, action: usize) {
    if runtime.hidden.is_null() {
        return;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
            runtime.hidden,
            win32::WM_SELECTION_ACTION,
            action,
            0,
        );
    }
}

fn run_modifier_action(
    runtime: &mut Runtime,
    action: ModifierAction,
    now: Instant,
) -> Option<Injection> {
    match action {
        ModifierAction::Off => None,
        ModifierAction::SwitchLayout => {
            switch_layout_pair();
            None
        }
        ModifierAction::TranslateWord => {
            if runtime.engine.has_word() {
                runtime.engine.manual(now)
            } else {
                post_selection_action(runtime, win32::SELECTION_LAYOUT);
                None
            }
        }
    }
}

fn double_shift_action(runtime: &mut Runtime, now: Instant) -> Option<Injection> {
    log::info("gesture: double Shift");
    if runtime.engine.has_word() {
        return runtime.engine.manual(now);
    }
    post_selection_action(runtime, win32::SELECTION_LAYOUT);
    None
}

fn gesture_key_down(
    runtime: &mut Runtime,
    vk: u32,
    scan: u8,
    scan_extended: bool,
    now: Instant,
) -> Option<Injection> {
    if let Some(left) = shift_side(vk, scan) {
        if left {
            runtime.gesture.shift_left = true;
        } else {
            runtime.gesture.shift_right = true;
        }
        if runtime.gesture.ctrl_down() || extra_modifiers_down() {
            runtime.gesture.shift_used = true;
            runtime.gesture.ctrl_used = true;
            runtime.gesture.break_sequence();
        }
        if runtime.gesture.shift_left
            && runtime.gesture.shift_right
            && runtime.both_shift_toggle
            && !runtime.gesture.both_shift_fired
        {
            runtime.gesture.both_shift_fired = true;
            runtime.gesture.break_sequence();
            log::info("gesture: both Shift — toggle autocorrect");
            if !runtime.hidden.is_null() {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        runtime.hidden,
                        win32::WM_AUTOCORRECT_TOGGLE,
                        0,
                        0,
                    );
                }
            }
        }
        return None;
    }
    if let Some(left) = ctrl_side(vk, scan, scan_extended) {
        if left {
            runtime.gesture.ctrl_left = true;
        } else {
            runtime.gesture.ctrl_right = true;
        }
        if runtime.gesture.shift_down() {
            runtime.gesture.shift_used = true;
            runtime.gesture.break_sequence();
        }
        return None;
    }
    if is_alt_or_win(vk) {
        runtime.gesture.shift_used = true;
        runtime.gesture.ctrl_used = true;
        runtime.gesture.break_sequence();
        return None;
    }

    runtime.gesture.last_shift_tap = None;
    if runtime.gesture.ctrl_down() || extra_modifiers_down() {
        runtime.gesture.ctrl_used = true;
        runtime.gesture.pending_shift = None;
        runtime.gesture.shift_used = runtime.gesture.shift_down();
        return None;
    }
    if runtime.gesture.shift_down() {
        runtime.gesture.shift_used = true;
        runtime.gesture.pending_shift = None;
    } else if let Some(released) = runtime.gesture.pending_shift.take() {
        let action = runtime.single_shift;
        if now.saturating_duration_since(released) <= DOUBLE_TAP_WINDOW {
            return run_modifier_action(runtime, action, now);
        }
    }
    None
}

fn gesture_key_up(
    runtime: &mut Runtime,
    vk: u32,
    scan: u8,
    scan_extended: bool,
    now: Instant,
) -> Option<Injection> {
    if let Some(left) = shift_side(vk, scan) {
        if left {
            runtime.gesture.shift_left = false;
        } else {
            runtime.gesture.shift_right = false;
        }
        if runtime.gesture.both_shift_fired {
            if !runtime.gesture.shift_down() {
                runtime.gesture.both_shift_fired = false;
            }
            runtime.gesture.shift_used = false;
            runtime.gesture.break_sequence();
            return None;
        }
        let used = runtime.gesture.shift_used;
        runtime.gesture.shift_used = false;
        if used || runtime.gesture.ctrl_down() || extra_modifiers_down() {
            runtime.gesture.break_sequence();
            return None;
        }
        if runtime.double_shift {
            if let Some(previous) = runtime.gesture.last_shift_tap {
                if now.saturating_duration_since(previous) <= DOUBLE_TAP_WINDOW {
                    runtime.gesture.break_sequence();
                    return double_shift_action(runtime, now);
                }
            }
        }
        runtime.gesture.last_shift_tap = Some(now);
        if runtime.single_shift != ModifierAction::Off && runtime.gesture.pending_shift.is_none() {
            runtime.gesture.pending_shift = Some(now);
        }
        return None;
    }
    if let Some(left) = ctrl_side(vk, scan, scan_extended) {
        if left {
            runtime.gesture.ctrl_left = false;
        } else {
            runtime.gesture.ctrl_right = false;
        }
        if runtime.gesture.ctrl_down() {
            return None;
        }
        let used = runtime.gesture.ctrl_used;
        runtime.gesture.ctrl_used = false;
        if used || runtime.gesture.shift_down() || extra_modifiers_down() {
            return None;
        }
        if runtime.single_ctrl != ModifierAction::Off {
            let action = runtime.single_ctrl;
            return run_modifier_action(runtime, action, now);
        }
    }
    None
}

fn flush_gestures(now: Instant) {
    let injection = RUNTIME.with(|cell| {
        let mut runtime = cell.borrow_mut();
        let released = runtime.gesture.pending_shift?;
        if now.saturating_duration_since(released) < DOUBLE_TAP_WINDOW {
            return None;
        }
        runtime.gesture.pending_shift = None;
        runtime.gesture.last_shift_tap = None;
        let action = runtime.single_shift;
        run_modifier_action(&mut runtime, action, now)
    });
    if let Some(injection) = injection {
        apply_injection(&injection);
        flush_history();
    }
}

fn is_modifier_key(vk: u32) -> bool {
    matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
    )
}

fn is_navigation_key(vk: u32) -> bool {
    matches!(
        vk,
        v if v == VK_LEFT as u32
            || v == VK_RIGHT as u32
            || v == VK_UP as u32
            || v == VK_DOWN as u32
            || v == VK_HOME as u32
            || v == VK_END as u32
            || v == VK_PRIOR as u32
            || v == VK_NEXT as u32
            || v == VK_DELETE as u32
            || v == VK_INSERT as u32
            || v == VK_ESCAPE as u32
    )
}

fn apply_injection(injection: &Injection) -> bool {
    if injection.kind != CorrectionKind::Snippet {
        let target_hkl = match injection.target {
            Lang::En => EN_HKL.load(Ordering::Relaxed) as HKL,
            Lang::Ru => RU_HKL.load(Ordering::Relaxed) as HKL,
        };
        if !target_hkl.is_null() {
            let current = layouts::current_hkl();
            if current != target_hkl {
                let switched = layouts::switch_to_sync(target_hkl);
                if !switched {
                    log::error("autocorrect: layout switch failed");
                    return false;
                }
            }
        }
    }

    let mut inputs = Vec::with_capacity(injection.backspaces * 2 + injection.text.len() * 2 + 4);
    for _ in 0..injection.backspaces {
        inputs.push(key_input(VK_BACK, 0, 0));
        inputs.push(key_input(VK_BACK, 0, KEYEVENTF_KEYUP));
    }
    for unit in injection.text.encode_utf16() {
        inputs.push(unicode_input(unit, 0));
        inputs.push(unicode_input(unit, KEYEVENTF_KEYUP));
    }
    match injection.trigger {
        Some(Trigger::Text(ch)) => {
            let mut buffer = [0u16; 2];
            for unit in ch.encode_utf16(&mut buffer) {
                inputs.push(unicode_input(*unit, 0));
                inputs.push(unicode_input(*unit, KEYEVENTF_KEYUP));
            }
        }
        Some(Trigger::Enter) => {
            inputs.push(key_input(0x0D, 0, 0));
            inputs.push(key_input(0x0D, 0, KEYEVENTF_KEYUP));
        }
        Some(Trigger::Tab) => {
            inputs.push(key_input(VK_TAB, 0, 0));
            inputs.push(key_input(VK_TAB, 0, KEYEVENTF_KEYUP));
        }
        None => {}
    }

    if inputs.is_empty() {
        return true;
    }
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize != inputs.len() {
        let error = win32::last_error_text();
        log::error(&format!(
            "autocorrect: SendInput sent {sent}/{}: {error}",
            inputs.len()
        ));
        return false;
    }
    match injection.kind {
        CorrectionKind::Trigger | CorrectionKind::Pause => log::info(&format!(
            "autocorrect: '{}' -> '{}'",
            injection.backspaces, injection.text
        )),
        CorrectionKind::Early => log::info(&format!(
            "autocorrect: early switch -> '{}'",
            injection.text
        )),
        CorrectionKind::Manual => {
            log::info(&format!("autocorrect: manual -> '{}'", injection.text))
        }
        CorrectionKind::Rollback => {
            log::info(&format!("autocorrect: rollback -> '{}'", injection.text))
        }
        CorrectionKind::Undo => log::info(&format!("autocorrect: undo -> '{}'", injection.text)),
        CorrectionKind::Typo => log::info(&format!("autocorrect: typo -> '{}'", injection.text)),
        CorrectionKind::Telegram => log::info(&format!(
            "autocorrect: telegram -> '{}' (backspaces {})",
            injection.text, injection.backspaces
        )),
        CorrectionKind::Context => log::info(&format!(
            "autocorrect: context -> '{}' (backspaces {})",
            injection.text, injection.backspaces
        )),
        CorrectionKind::Snippet => log::info(&format!(
            "autocorrect: snippet expanded (backspaces {}, {} chars)",
            injection.backspaces,
            injection.text.chars().count()
        )),
    }
    true
}

fn key_input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let mut input: INPUT = unsafe { std::mem::zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous = INPUT_0 {
        ki: KEYBDINPUT {
            wVk: vk,
            wScan: scan,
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
