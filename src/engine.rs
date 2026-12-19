use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crate::dictionary::{self, Dictionaries};
use crate::keymap::{self, Lang};
use crate::snippets::{self, Snippet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stroke {
    pub scan: u8,
    pub shifted: bool,
    pub caps: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Text(char),
    Enter,
    Tab,
}

impl Trigger {
    fn from_scan(scan: u8, shifted: bool, caps: bool, lang: Lang) -> Option<Self> {
        match scan {
            0x1C => Some(Self::Enter),
            0x0F => Some(Self::Tab),
            _ => keymap::trigger_char(scan, shifted, caps, lang).map(Self::Text),
        }
    }

    fn text(self) -> String {
        match self {
            Self::Text(ch) => ch.to_string(),
            Self::Enter => "\n".to_string(),
            Self::Tab => "\t".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorrectionKind {
    Trigger,
    Pause,
    Early,
    Manual,
    Rollback,
    Undo,
    Typo,
    Telegram,
    Context,
    Snippet,
}

#[derive(Debug, Clone)]
pub struct Injection {
    pub backspaces: usize,
    pub text: String,
    pub trigger: Option<Trigger>,
    pub target: Lang,
    pub kind: CorrectionKind,
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub suppress: bool,
    pub injection: Option<Injection>,
}

/// A finished correction, used for the local history and the undo UI.
#[derive(Debug, Clone)]
pub struct Completed {
    pub original: String,
    pub replacement: String,
    pub kind: CorrectionKind,
}

#[derive(Debug, Clone)]
pub struct UndoPlan {
    pub backspaces: usize,
    pub text: String,
    pub target: Lang,
    pub original: String,
    pub replacement: String,
}

#[derive(Debug, Clone)]
pub enum UndoOutcome {
    Ready(UndoPlan),
    Refused(&'static str),
}

#[derive(Debug, Clone)]
struct LastCorrection {
    original: String,
    replacement: String,
    original_lang: Lang,
    replacement_lang: Lang,
    at: Instant,
}

#[derive(Debug, Clone)]
struct PendingEarly {
    original_lang: Lang,
}

#[derive(Debug, Clone)]
struct Deleting {
    original: String,
    replacement: String,
    original_lang: Lang,
    replacement_lang: Lang,
    remaining: usize,
}

#[derive(Debug, Clone)]
struct Protected {
    original: String,
    replacement: String,
    original_lang: Lang,
    replacement_lang: Lang,
    at: Instant,
}

#[derive(Debug, Clone)]
struct Deferred {
    typed: String,
    candidate: String,
    separator: String,
    original_lang: Lang,
    target: Lang,
    at: Instant,
}

struct Word {
    strokes: Vec<Stroke>,
    lang: Lang,
    last_input: Instant,
    early_switched: bool,
    rolled_back: bool,
}

impl Word {
    fn new(lang: Lang, now: Instant) -> Self {
        Self {
            strokes: Vec::new(),
            lang,
            last_input: now,
            early_switched: false,
            rolled_back: false,
        }
    }

    fn len(&self) -> usize {
        self.strokes.len()
    }

    fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }

    fn render(&self, lang: Lang) -> String {
        render_strokes(&self.strokes, lang)
    }
}

fn render_strokes(strokes: &[Stroke], lang: Lang) -> String {
    strokes
        .iter()
        .filter_map(|stroke| keymap::char_for(stroke.scan, stroke.shifted, stroke.caps, lang))
        .collect()
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub enabled: bool,
    pub pause: Duration,
    pub early_switch: bool,
    pub early_threshold: usize,
    pub fix_double_caps: bool,
    pub correct_typos: bool,
    pub telegram_at: bool,
    pub use_context: bool,
    pub undo_timeout_ms: u32,
    pub exceptions: BTreeSet<String>,
    pub custom_words: BTreeSet<String>,
    pub layout_rules: BTreeMap<String, Lang>,
    pub snippets: Vec<Snippet>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            pause: Duration::from_millis(700),
            early_switch: true,
            early_threshold: 4,
            fix_double_caps: true,
            correct_typos: true,
            telegram_at: true,
            use_context: true,
            undo_timeout_ms: 10_000,
            exceptions: BTreeSet::new(),
            custom_words: BTreeSet::new(),
            layout_rules: BTreeMap::new(),
            snippets: Vec::new(),
        }
    }
}

pub struct Engine {
    config: EngineConfig,
    auto: bool,
    word: Option<Word>,
    corrected_words: u64,
    last: Option<LastCorrection>,
    pending: Option<PendingEarly>,
    tail: String,
    deleting: Option<Deleting>,
    protected: Option<Protected>,
    completed: Option<Completed>,
    telegram: bool,
    context_lang: Option<Lang>,
    deferred: Option<Deferred>,
    snippet_buffer: Vec<char>,
    snippet_start_known: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(EngineConfig::default())
    }
}

impl Engine {
    pub fn new(config: EngineConfig) -> Self {
        Self {
            auto: config.enabled,
            config,
            word: None,
            corrected_words: 0,
            last: None,
            pending: None,
            tail: String::new(),
            deleting: None,
            protected: None,
            completed: None,
            telegram: false,
            context_lang: None,
            deferred: None,
            snippet_buffer: Vec::new(),
            snippet_start_known: true,
        }
    }

    pub fn configure(&mut self, config: EngineConfig) {
        if !config.enabled {
            self.word = None;
        }
        self.auto = config.enabled;
        self.config = config;
        self.completed = None;
        self.telegram = false;
        self.clear_undo();
        self.context_lang = None;
        self.deferred = None;
        self.reset_snippet_buffer(true);
    }

    pub fn reset(&mut self) {
        self.word = None;
        self.completed = None;
        self.telegram = false;
        self.clear_undo();
        self.context_lang = None;
        self.deferred = None;
        self.reset_snippet_buffer(true);
    }

    fn reset_snippet_buffer(&mut self, start_known: bool) {
        self.snippet_buffer.clear();
        self.snippet_start_known = start_known;
    }

    fn push_snippet_char(&mut self, ch: char) {
        self.snippet_buffer.push(ch);
        if self.snippet_buffer.len() > snippets::MAX_BUFFER_CHARS {
            self.snippet_buffer.remove(0);
            self.snippet_start_known = false;
        }
    }

    fn pop_snippet_char(&mut self) {
        if self.snippet_buffer.pop().is_none() {
            self.snippet_start_known = false;
        }
    }

    fn snippet_protected(&self) -> bool {
        snippets::protects_typing(
            &self.config.snippets,
            &self.snippet_buffer,
            self.snippet_start_known,
        )
    }

    fn push_snippet_boundary(&mut self, trigger: Trigger) {
        if trigger_is_word_boundary(trigger) {
            self.reset_snippet_buffer(true);
        } else if let Trigger::Text(ch) = trigger {
            self.push_snippet_char(ch);
        }
    }

    fn reset_snippet_after_screen_change(&mut self, trigger: Trigger) {
        if trigger_is_word_boundary(trigger) {
            self.reset_snippet_buffer(true);
        } else if let Trigger::Text(ch) = trigger {
            self.reset_snippet_buffer(false);
            self.push_snippet_char(ch);
        }
    }

    fn clear_undo(&mut self) {
        self.last = None;
        self.pending = None;
        self.tail.clear();
        self.deleting = None;
        self.protected = None;
    }

    #[cfg(test)]
    pub fn word_len(&self) -> usize {
        self.word.as_ref().map(Word::len).unwrap_or(0)
    }

    pub fn corrected_words(&self) -> u64 {
        self.corrected_words
    }

    pub fn has_word(&self) -> bool {
        self.word.as_ref().is_some_and(|word| !word.is_empty())
    }

    pub fn take_completed(&mut self) -> Option<Completed> {
        self.completed.take()
    }

    /// Remember the last corrected pair as an explicit layout rule. Used by the
    /// double press of the manual key: after `Pause` converts a word, a second
    /// `Pause` teaches MyKeySwitch that this word belongs to the other layout.
    pub fn add_layout_rule_from_last(&mut self, now: Instant) -> Option<(String, Lang)> {
        let last = self.last.as_ref()?;
        if now.saturating_duration_since(last.at) > Duration::from_secs(30) {
            return None;
        }
        let original = dictionary::normalize(&last.original);
        if original.is_empty() {
            return None;
        }
        let target = last.replacement_lang;
        self.config.layout_rules.insert(original.clone(), target);
        Some((original, target))
    }

    /// The user deleted the corrected word and typed the original text again.
    /// The engine leaves it untouched for this one word.
    fn is_protected(&self, word: &Word) -> bool {
        let Some(protected) = self.fresh_protected() else {
            return false;
        };
        word.lang == protected.original_lang
            && dictionary::normalize(&word.render(word.lang))
                == dictionary::normalize(&protected.original)
    }

    fn is_protected_prefix(&self) -> bool {
        let (Some(protected), Some(word)) = (self.fresh_protected(), &self.word) else {
            return false;
        };
        if word.lang != protected.original_lang {
            return false;
        }
        dictionary::normalize(&protected.original)
            .starts_with(&dictionary::normalize(&word.render(word.lang)))
    }

    fn fresh_protected(&self) -> Option<&Protected> {
        let protected = self.protected.as_ref()?;
        if Instant::now().saturating_duration_since(protected.at) > Duration::from_secs(120) {
            None
        } else {
            Some(protected)
        }
    }

    pub fn undo_ready(&self) -> bool {
        let Some(last) = &self.last else {
            return false;
        };
        if self.pending.is_some() || self.deleting.is_some() {
            return false;
        }
        let timeout =
            Duration::from_millis(u64::from(self.config.undo_timeout_ms.clamp(1_000, 120_000)));
        Instant::now().saturating_duration_since(last.at) <= timeout
    }

    pub fn undo(&mut self, now: Instant) -> UndoOutcome {
        let Some(last) = self.last.take() else {
            return UndoOutcome::Refused("Нет исправления, которое можно отменить.");
        };
        let timeout =
            Duration::from_millis(u64::from(self.config.undo_timeout_ms.clamp(1_000, 120_000)));
        if now.saturating_duration_since(last.at) > timeout {
            self.tail.clear();
            return UndoOutcome::Refused("Время отмены истекло.");
        }
        if self.pending.is_some() || self.deleting.is_some() {
            self.tail.clear();
            return UndoOutcome::Refused("Слово ещё редактируется — отмена недоступна.");
        }
        let replacement_units = utf16_len(&last.replacement);
        let tail_units = utf16_len(&self.tail);
        let target = if self.tail.chars().any(char::is_alphabetic) {
            None
        } else {
            Some(last.original_lang)
        };
        let plan = UndoPlan {
            backspaces: replacement_units + tail_units,
            text: format!("{}{}", last.original, self.tail),
            target: target.unwrap_or(last.replacement_lang),
            original: last.original,
            replacement: last.replacement,
        };
        self.word = None;
        self.pending = None;
        self.tail.clear();
        self.deleting = None;
        self.protected = None;
        self.reset_snippet_buffer(false);
        UndoOutcome::Ready(plan)
    }

    /// Feed a printable key. Returns whether the caller must suppress the key
    /// and an optional replacement to inject after the key has been delivered.
    pub fn on_key(
        &mut self,
        scan: u8,
        shifted: bool,
        caps: bool,
        lang: Option<Lang>,
        now: Instant,
    ) -> Outcome {
        let Some(lang) = lang else {
            self.word = None;
            self.reset_snippet_buffer(false);
            return Outcome::default();
        };

        let Some(ch) = keymap::char_for(scan, shifted, caps, lang)
            .filter(|ch| ch.is_alphabetic() || *ch == '\'')
        else {
            self.word = None;
            self.reset_snippet_buffer(false);
            return Outcome::default();
        };
        self.push_snippet_char(ch);
        self.deleting = None;

        if self.telegram {
            self.telegram = false;
            if lang == Lang::Ru {
                // The quote was most likely a real quotation mark: restore it
                // and continue tracking the Russian word behind it.
                if self.last.is_some() {
                    if self.tail.ends_with('@') {
                        self.tail.pop();
                    }
                    self.tail.push('"');
                    self.tail.push(ch);
                }
                let word = self.word.get_or_insert_with(|| Word::new(lang, now));
                word.last_input = now;
                word.strokes.push(Stroke {
                    scan,
                    shifted,
                    caps,
                });
                self.reset_snippet_buffer(false);
                return Outcome {
                    suppress: true,
                    injection: Some(Injection {
                        backspaces: 1,
                        text: format!("\"{ch}"),
                        trigger: None,
                        target: Lang::Ru,
                        kind: CorrectionKind::Telegram,
                    }),
                };
            }
        }

        let mismatch = self
            .word
            .as_ref()
            .is_some_and(|word| word.lang != lang && !word.early_switched && !word.rolled_back);
        if mismatch {
            self.word = None;
        }
        let word = self.word.get_or_insert_with(|| Word::new(lang, now));
        word.last_input = now;
        word.strokes.push(Stroke {
            scan,
            shifted,
            caps,
        });
        let (early_switched, rolled_back, len) =
            (word.early_switched, word.rolled_back, word.len());

        if !self.auto || !self.config.enabled {
            return Outcome::default();
        }

        if !self.snippet_protected() {
            if early_switched && !rolled_back {
                if let Some(injection) = self.rollback_injection(now) {
                    self.reset_snippet_buffer(false);
                    return Outcome {
                        suppress: true,
                        injection: Some(injection),
                    };
                }
            } else if self.config.early_switch
                && !early_switched
                && !rolled_back
                && len >= self.config.early_threshold
                && !self.is_protected_prefix()
            {
                if let Some(injection) = self.early_injection(now) {
                    self.reset_snippet_buffer(false);
                    return Outcome {
                        suppress: true,
                        injection: Some(injection),
                    };
                }
            }
        }

        if self.pending.is_none() && self.last.is_some() {
            self.tail.push(ch);
        }

        Outcome::default()
    }

    /// A separator was pressed. The word is finalized and, when needed, the
    /// separator key is suppressed and replayed after the corrected word.
    #[cfg(test)]
    pub fn on_trigger(
        &mut self,
        scan: u8,
        shifted: bool,
        caps: bool,
        lang: Lang,
        now: Instant,
    ) -> Outcome {
        self.on_trigger_rendered(scan, shifted, caps, lang, now, &mut |_| None)
    }

    /// Like [`Engine::on_trigger`], but lets the caller expand a snippet found
    /// before the boundary. Returning `None` from `render` falls back to normal
    /// autocorrection.
    pub fn on_trigger_rendered(
        &mut self,
        scan: u8,
        shifted: bool,
        caps: bool,
        lang: Lang,
        now: Instant,
        render: &mut dyn FnMut(&Snippet) -> Option<String>,
    ) -> Outcome {
        if !self.config.enabled || !self.auto {
            self.word = None;
            match Trigger::from_scan(scan, shifted, caps, lang) {
                Some(trigger) => self.push_snippet_boundary(trigger),
                None => self.reset_snippet_buffer(false),
            }
            return Outcome::default();
        }
        let Some(trigger) = Trigger::from_scan(scan, shifted, caps, lang) else {
            self.word = None;
            self.reset_snippet_buffer(false);
            return Outcome::default();
        };

        let word_boundary = trigger_is_word_boundary(trigger);
        let continues = match trigger {
            Trigger::Text(ch) if !word_boundary => snippets::continues(
                &self.config.snippets,
                &self.snippet_buffer,
                self.snippet_start_known,
                ch,
            ),
            _ => false,
        };

        if word_boundary || !continues {
            if let Some(found) = snippets::find(
                &self.config.snippets,
                &self.snippet_buffer,
                self.snippet_start_known,
            ) {
                let snippet = found.snippet.clone();
                if let Some(rendered) = render(&snippet) {
                    return self.expand_snippet(&snippet, rendered, trigger, lang);
                }
            }
        }
        self.push_snippet_boundary(trigger);
        if continues
            && snippets::anchored_prefix(
                &self.config.snippets,
                &self.snippet_buffer,
                self.snippet_start_known,
            )
        {
            // The punctuation is part of a trigger typed from the start of
            // the word (for example `user.` for `user.mail`). Keep the prefix
            // intact instead of letting autocorrection rewrite it.
            self.word = None;
            self.pending = None;
            self.deferred = None;
            self.telegram = false;
            self.deleting = None;
            self.protected = None;
            self.context_lang = None;
            self.append_tail_trigger(trigger);
            return Outcome::default();
        }

        let outcome = self.process_trigger(trigger, lang, now);
        if outcome.injection.is_some() {
            self.reset_snippet_after_screen_change(trigger);
        }
        outcome
    }

    fn expand_snippet(
        &mut self,
        snippet: &Snippet,
        rendered: String,
        boundary: Trigger,
        lang: Lang,
    ) -> Outcome {
        self.word = None;
        self.pending = None;
        self.deferred = None;
        self.telegram = false;
        self.context_lang = None;
        self.clear_undo();
        self.completed = Some(Completed {
            original: snippet.trigger.clone(),
            replacement: rendered.clone(),
            kind: CorrectionKind::Snippet,
        });
        self.reset_snippet_after_screen_change(boundary);
        Outcome {
            suppress: true,
            injection: Some(Injection {
                backspaces: utf16_len(&snippet.trigger),
                text: rendered,
                trigger: Some(boundary),
                target: lang,
                kind: CorrectionKind::Snippet,
            }),
        }
    }

    fn process_trigger(&mut self, trigger: Trigger, lang: Lang, now: Instant) -> Outcome {
        if self.config.telegram_at
            && lang == Lang::Ru
            && trigger == Trigger::Text('"')
            && self.word.as_ref().is_none_or(Word::is_empty)
        {
            self.telegram = true;
            self.pending = None;
            self.deleting = None;
            self.protected = None;
            if self.last.is_some() {
                self.tail.push('@');
            }
            return Outcome {
                suppress: true,
                injection: Some(Injection {
                    backspaces: 0,
                    text: "@".to_string(),
                    trigger: None,
                    target: Lang::Ru,
                    kind: CorrectionKind::Telegram,
                }),
            };
        }
        self.telegram = false;
        self.deleting = None;
        let Some(word) = self.word.take() else {
            self.deferred = None;
            return Outcome::default();
        };
        if word.is_empty() {
            self.deferred = None;
            return Outcome::default();
        }

        if self.deferred.is_some() {
            let injection = if !word.early_switched && !word.rolled_back {
                self.apply_deferred(&word, Some(trigger), now)
            } else {
                None
            };
            if let Some(injection) = injection {
                return Outcome {
                    suppress: true,
                    injection: Some(injection),
                };
            }
            self.deferred = None;
        }

        if word.early_switched && !word.rolled_back {
            self.finalize_early(&word, now);
            self.append_tail_trigger(trigger);
            return Outcome::default();
        }

        if self.is_protected(&word) {
            if let Some(protected) = &self.protected {
                crate::log::info(&format!(
                    "autocorrect: keep '{}' as typed (instead of '{}', {:?})",
                    protected.original, protected.replacement, protected.replacement_lang
                ));
            }
            self.protected = None;
            self.append_tail_trigger(trigger);
            return Outcome::default();
        }
        if self.protected.is_some() {
            self.protected = None;
        }

        let typed = word.render(word.lang);
        match self.plan(&word, now, false) {
            Some(injection) => {
                self.context_lang = Some(injection.target);
                self.deferred = None;
                self.remember(
                    &typed,
                    word.lang,
                    &injection.text,
                    injection.target,
                    injection.kind,
                    now,
                );
                self.set_tail_trigger(trigger);
                Outcome {
                    suppress: true,
                    injection: Some(Injection {
                        trigger: Some(trigger),
                        ..injection
                    }),
                }
            }
            None => {
                self.context_lang = Some(word.lang);
                if self.config.use_context {
                    self.deferred = self.defer_ambiguous(&word, trigger, now);
                }
                self.append_tail_trigger(trigger);
                Outcome::default()
            }
        }
    }

    pub fn on_backspace(&mut self) {
        self.pop_snippet_char();
        self.telegram = false;
        self.deferred = None;
        if self.word.is_some() {
            let pending = self.pending.is_some();
            let word = self.word.as_mut().expect("word");
            word.strokes.pop();
            if word.strokes.is_empty() {
                self.word = None;
                self.pending = None;
            } else if !pending {
                // Typing after a deletion is a new editing context.
                word.early_switched = false;
                word.rolled_back = false;
            }
            if !pending && self.last.is_some() {
                if self.tail.is_empty() {
                    self.start_deleting();
                } else {
                    self.tail.pop();
                }
            }
            return;
        }
        if self.pending.take().is_some() {
            return;
        }
        if let Some(deleting) = self.deleting.as_mut() {
            deleting.remaining = deleting.remaining.saturating_sub(1);
            if deleting.remaining == 0 {
                let deleted = self.deleting.take().expect("deleting");
                self.protected = Some(Protected {
                    original: deleted.original,
                    replacement: deleted.replacement,
                    original_lang: deleted.original_lang,
                    replacement_lang: deleted.replacement_lang,
                    at: Instant::now(),
                });
            }
            return;
        }
        if self.last.is_some() {
            if self.tail.is_empty() {
                self.start_deleting();
            } else {
                self.tail.pop();
            }
        }
    }

    /// A printable character that does not belong to a word (a digit or `-`).
    pub fn on_nonletter(&mut self, ch: char, now: Instant) {
        self.push_snippet_char(ch);
        self.telegram = false;
        self.deferred = None;
        self.context_lang = None;
        if let Some(word) = self.word.take() {
            if word.early_switched && !word.rolled_back {
                self.finalize_early(&word, now);
            }
        }
        self.pending = None;
        self.deleting = None;
        self.protected = None;
        if self.last.is_some() {
            self.tail.push(ch);
        }
    }

    /// Pause timer. If the current word has been idle long enough, finalize it
    /// and optionally correct it.
    pub fn tick(&mut self, now: Instant) -> Option<Injection> {
        if !self.config.enabled || !self.auto {
            return None;
        }
        if self.snippet_protected() {
            return None;
        }
        let idle = {
            let word = self.word.as_ref()?;
            now.saturating_duration_since(word.last_input)
        };
        if idle < self.config.pause {
            return None;
        }
        let word = self.word.take()?;
        if word.is_empty() {
            self.pending = None;
            return None;
        }
        if word.early_switched && !word.rolled_back {
            self.finalize_early(&word, now);
            return None;
        }
        self.pending = None;
        if self.is_protected(&word) {
            self.protected = None;
            return None;
        }
        if self.protected.is_some() {
            self.protected = None;
        }
        if self.deferred.is_some() {
            let injection = if !word.early_switched && !word.rolled_back {
                self.apply_deferred(&word, None, now)
            } else {
                None
            };
            if let Some(injection) = injection {
                self.reset_snippet_buffer(false);
                return Some(injection);
            }
            self.deferred = None;
        }
        let typed = word.render(word.lang);
        let Some(mut injection) = self.plan(&word, now, false) else {
            self.context_lang = Some(word.lang);
            return None;
        };
        self.context_lang = Some(injection.target);
        injection.kind = CorrectionKind::Pause;
        self.remember(
            &typed,
            word.lang,
            &injection.text,
            injection.target,
            injection.kind,
            now,
        );
        self.reset_snippet_buffer(false);
        Some(injection)
    }

    /// Force conversion of the current word to the other layout. Works even
    /// when automatic correction is disabled.
    pub fn manual(&mut self, now: Instant) -> Option<Injection> {
        let word = self.word.take()?;
        if word.is_empty() {
            self.pending = None;
            return None;
        }
        self.pending = None;
        self.deleting = None;
        self.deferred = None;
        self.reset_snippet_buffer(false);
        let typed = word.render(word.lang);
        let target = word.lang.other();
        self.context_lang = Some(target);
        let mut text = word.render(target);
        if self.config.fix_double_caps {
            text = fix_leading_double_caps(&text);
        }
        self.corrected_words += 1;
        self.remember(
            &typed,
            word.lang,
            &text,
            target,
            CorrectionKind::Manual,
            now,
        );
        Some(Injection {
            backspaces: word.len(),
            text,
            trigger: None,
            target,
            kind: CorrectionKind::Manual,
        })
    }

    fn finalize_early(&mut self, word: &Word, now: Instant) {
        self.context_lang = Some(word.lang);
        let original_lang = self
            .pending
            .take()
            .map(|pending| pending.original_lang)
            .unwrap_or_else(|| word.lang.other());
        let original = word.render(original_lang);
        let replacement = word.render(word.lang);
        if original != replacement {
            self.remember(
                &original,
                original_lang,
                &replacement,
                word.lang,
                CorrectionKind::Early,
                now,
            );
        }
    }

    fn remember(
        &mut self,
        original: &str,
        original_lang: Lang,
        replacement: &str,
        replacement_lang: Lang,
        kind: CorrectionKind,
        now: Instant,
    ) {
        self.last = Some(LastCorrection {
            original: original.to_string(),
            replacement: replacement.to_string(),
            original_lang,
            replacement_lang,
            at: now,
        });
        self.tail.clear();
        self.deleting = None;
        self.protected = None;
        self.completed = Some(Completed {
            original: original.to_string(),
            replacement: replacement.to_string(),
            kind,
        });
    }

    fn start_deleting(&mut self) {
        let Some(last) = self.last.take() else {
            return;
        };
        self.tail.clear();
        let remaining = utf16_len(&last.replacement).saturating_sub(1);
        if remaining == 0 {
            self.protected = Some(Protected {
                original: last.original,
                replacement: last.replacement,
                original_lang: last.original_lang,
                replacement_lang: last.replacement_lang,
                at: Instant::now(),
            });
        } else {
            self.deleting = Some(Deleting {
                original: last.original,
                replacement: last.replacement,
                original_lang: last.original_lang,
                replacement_lang: last.replacement_lang,
                remaining,
            });
        }
    }

    fn append_tail_trigger(&mut self, trigger: Trigger) {
        if self.last.is_none() {
            return;
        }
        let mut buffer = [0u8; 4];
        let text = match trigger {
            Trigger::Text(ch) => ch.encode_utf8(&mut buffer).to_string(),
            Trigger::Enter => "\n".to_string(),
            Trigger::Tab => "\t".to_string(),
        };
        self.tail.push_str(&text);
    }

    fn set_tail_trigger(&mut self, trigger: Trigger) {
        self.tail.clear();
        self.append_tail_trigger(trigger);
    }

    fn early_injection(&mut self, now: Instant) -> Option<Injection> {
        let mut word = self.word.take()?;
        let mut result = None;
        if word.len() >= 2 {
            let typed = word.render(word.lang);
            if looks_like_word(&typed) && !self.is_excepted(&typed) {
                let target = word.lang.other();
                let candidate = word.render(target);
                let ruled = self.rule_for(&typed).is_some() || self.rule_for(&candidate).is_some();
                if looks_like_word(&candidate) && !ruled {
                    let typed_dict = Dictionaries::get(word.lang);
                    let candidate_dict = Dictionaries::get(target);
                    let typed_is_word = typed_dict.contains(&typed) || self.is_custom(&typed);
                    let typed_prefix =
                        typed_dict.has_prefix(&typed) || self.is_custom_prefix(&typed);
                    let target_frequency = candidate_dict.best_prefix_frequency(&candidate);
                    let typed_frequency = typed_dict.best_prefix_frequency(&typed);
                    let allowed = candidate_dict.has_prefix(&candidate)
                        && !typed_is_word
                        && !(typed_prefix && typed.len() >= 4)
                        && target_frequency >= 100
                        && (typed_frequency == 0
                            || typed_frequency.saturating_mul(4) <= target_frequency);
                    if allowed {
                        let mut text = candidate;
                        if self.config.fix_double_caps {
                            text = fix_leading_double_caps(&text);
                        }
                        word.lang = target;
                        word.early_switched = true;
                        self.corrected_words += 1;
                        self.last = None;
                        self.tail.clear();
                        self.deleting = None;
                        self.protected = None;
                        self.pending = Some(PendingEarly {
                            original_lang: word.lang.other(),
                        });
                        result = Some(Injection {
                            backspaces: word.len(),
                            text,
                            trigger: None,
                            target,
                            kind: CorrectionKind::Early,
                        });
                    }
                }
            }
        }
        self.word = Some(word);
        let _ = now;
        result
    }

    fn rollback_injection(&mut self, now: Instant) -> Option<Injection> {
        let mut word = self.word.take()?;
        let mut result = None;
        if word.len() >= self.config.early_threshold {
            let target = word.lang;
            let original = target.other();
            let typed = word.render(target);
            let candidate = word.render(original);
            let target_valid =
                Dictionaries::get(target).has_prefix(&typed) || self.is_custom_prefix(&typed);
            let original_valid = Dictionaries::get(original).has_prefix(&candidate)
                || self.is_custom_prefix(&candidate);
            if !target_valid && original_valid {
                word.lang = original;
                word.early_switched = false;
                word.rolled_back = true;
                self.pending = None;
                result = Some(Injection {
                    backspaces: word.len(),
                    text: candidate,
                    trigger: None,
                    target: original,
                    kind: CorrectionKind::Rollback,
                });
            }
        }
        self.word = Some(word);
        let _ = now;
        result
    }

    /// A word whose conversion is plausible but not certain. Its correction is
    /// postponed until the next word shows which language the user continues
    /// in. This is the local context model: adjacent words only, no cloud.
    fn defer_ambiguous(&self, word: &Word, trigger: Trigger, now: Instant) -> Option<Deferred> {
        if !self.config.use_context
            || word.len() < 2
            || word.len() > 12
            || word.early_switched
            || word.rolled_back
        {
            return None;
        }
        let typed = word.render(word.lang);
        if !looks_like_word(&typed) || self.is_excepted(&typed) {
            return None;
        }
        if self.rule_for(&typed).is_some() || self.is_custom(&typed) {
            return None;
        }
        let target = word.lang.other();
        let candidate = word.render(target);
        if candidate == typed || !looks_like_word(&candidate) {
            return None;
        }
        if self.is_excepted(&candidate)
            || self.is_custom(&candidate)
            || self.rule_for(&candidate).is_some()
        {
            return None;
        }
        let typed_frequency = Dictionaries::get(word.lang).frequency(&typed);
        let candidate_frequency = Dictionaries::get(target).frequency(&candidate);
        if candidate_frequency < 50 {
            return None;
        }

        // Protect common words: a word like English "here" is almost certainly
        // intentional, even when a plausible Russian conversion exists. For
        // less common words, the next word may confirm the layout mistake.
        if typed_frequency >= 100_000 {
            return None;
        }
        if candidate_frequency.saturating_mul(50) < typed_frequency {
            return None;
        }

        let mut text = candidate;
        if self.config.fix_double_caps {
            text = fix_leading_double_caps(&text);
        }
        Some(Deferred {
            typed,
            candidate: text,
            separator: trigger.text(),
            original_lang: word.lang,
            target,
            at: now,
        })
    }

    fn apply_deferred(
        &mut self,
        next: &Word,
        trigger: Option<Trigger>,
        now: Instant,
    ) -> Option<Injection> {
        let deferred = self.deferred.take()?;
        if next.is_empty()
            || next.early_switched
            || next.rolled_back
            || next.lang != deferred.target
            || now.saturating_duration_since(deferred.at) > Duration::from_secs(20)
        {
            return None;
        }
        let next_text = next.render(next.lang);
        if !looks_like_word(&next_text) || self.is_excepted(&next_text) {
            return None;
        }
        let next_frequency = Dictionaries::get(next.lang).frequency(&next_text);
        if !self.is_custom(&next_text) && next_frequency < 500 {
            return None;
        }

        let next_units = utf16_len(&next_text);
        let backspaces = utf16_len(&deferred.typed) + utf16_len(&deferred.separator) + next_units;
        let mut tail = format!("{}{}", deferred.separator, next_text);
        if let Some(trigger) = trigger {
            tail.push_str(&trigger.text());
        }
        let text = format!("{}{}{}", deferred.candidate, deferred.separator, next_text);
        self.corrected_words += 1;
        self.remember(
            &deferred.typed,
            deferred.original_lang,
            &deferred.candidate,
            deferred.target,
            CorrectionKind::Context,
            now,
        );
        self.tail = tail;
        self.context_lang = Some(next.lang);
        Some(Injection {
            backspaces,
            text,
            trigger,
            target: next.lang,
            kind: CorrectionKind::Context,
        })
    }

    fn plan(&mut self, word: &Word, now: Instant, force: bool) -> Option<Injection> {
        if let Some(injection) = self.layout_injection(word, now, force) {
            return Some(injection);
        }
        if self.config.correct_typos && !force {
            return self.typo_injection(word);
        }
        None
    }

    fn typo_injection(&mut self, word: &Word) -> Option<Injection> {
        if word.len() < 4 {
            return None;
        }
        let lang = word.lang;
        let typed = word.render(lang);
        if !looks_like_word(&typed) || self.is_excepted(&typed) || self.is_custom(&typed) {
            return None;
        }
        if self.rule_for(&typed).is_some() {
            return None;
        }
        let dictionary = Dictionaries::get(lang);
        if dictionary.frequency(&typed) > 0 {
            return None;
        }
        let candidate = dictionary.nearest(&typed, lang, 100)?;
        let mut text = match_case(&candidate.word, &typed);
        if self.config.fix_double_caps {
            text = fix_leading_double_caps(&text);
        }
        if text == typed {
            return None;
        }
        self.corrected_words += 1;
        Some(Injection {
            backspaces: word.len(),
            text,
            trigger: None,
            target: lang,
            kind: CorrectionKind::Typo,
        })
    }

    fn layout_injection(&mut self, word: &Word, now: Instant, force: bool) -> Option<Injection> {
        let typed = word.render(word.lang);
        if !looks_like_word(&typed) {
            return None;
        }
        if word.len() < 2 && !force {
            return None;
        }
        if self.is_excepted(&typed) {
            return None;
        }

        let target = self.rule_for(&typed).unwrap_or_else(|| word.lang.other());
        if target == word.lang && !force {
            return None;
        }
        let candidate = word.render(target);
        if candidate == typed || !looks_like_word(&candidate) {
            return None;
        }
        if self.is_excepted(&candidate) {
            return None;
        }

        let typed_frequency = Dictionaries::get(word.lang).frequency(&typed);
        let candidate_frequency = Dictionaries::get(target).frequency(&candidate);
        let typed_known = typed_frequency > 0 || self.is_custom(&typed);
        let candidate_known = candidate_frequency > 0 || self.is_custom(&candidate);

        let forced_by_rule = self.rule_for(&typed).is_some() || self.rule_for(&candidate).is_some();
        if !force && !forced_by_rule {
            if !candidate_known {
                return None;
            }
            if typed_known
                && (typed_frequency >= 500
                    || candidate_frequency < typed_frequency.saturating_mul(20))
            {
                return None;
            }
        }

        let mut text = candidate;
        if self.config.fix_double_caps {
            text = fix_leading_double_caps(&text);
        }
        let _ = now;
        self.corrected_words += 1;
        Some(Injection {
            backspaces: word.len(),
            text,
            trigger: None,
            target,
            kind: CorrectionKind::Trigger,
        })
    }

    fn rule_for(&self, word: &str) -> Option<Lang> {
        self.config
            .layout_rules
            .get(&dictionary::normalize(word))
            .copied()
    }

    fn is_custom(&self, word: &str) -> bool {
        self.config
            .custom_words
            .contains(&dictionary::normalize(word))
    }

    fn is_custom_prefix(&self, prefix: &str) -> bool {
        let prefix = dictionary::normalize(prefix);
        self.config
            .custom_words
            .iter()
            .any(|word| word.starts_with(&prefix))
    }

    fn is_excepted(&self, word: &str) -> bool {
        self.config
            .exceptions
            .contains(&dictionary::normalize(word))
    }
}

fn looks_like_word(word: &str) -> bool {
    !word.is_empty()
        && word.chars().all(|ch| ch.is_alphabetic() || ch == '\'')
        && word.chars().any(|ch| ch.is_alphabetic())
}

fn trigger_is_word_boundary(trigger: Trigger) -> bool {
    match trigger {
        Trigger::Enter | Trigger::Tab => true,
        Trigger::Text(ch) => ch.is_whitespace(),
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn match_case(replacement: &str, original: &str) -> String {
    let mut chars = replacement.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let first = if original.chars().next().is_some_and(char::is_uppercase) {
        first.to_uppercase().next().unwrap_or(first)
    } else {
        first
    };
    let mut result = String::with_capacity(replacement.len());
    result.push(first);
    result.push_str(chars.as_str());
    result
}

fn fix_leading_double_caps(word: &str) -> String {
    let mut chars: Vec<char> = word.chars().collect();
    if chars.len() >= 3
        && chars[0].is_uppercase()
        && chars[1].is_uppercase()
        && chars[2].is_lowercase()
    {
        chars[1] = chars[1].to_lowercase().next().unwrap_or(chars[1]);
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GHBDTN: [u8; 6] = [0x22, 0x23, 0x30, 0x20, 0x14, 0x31];

    fn engine() -> Engine {
        Engine::default()
    }

    fn engine_no_early() -> Engine {
        Engine::new(EngineConfig {
            early_switch: false,
            ..EngineConfig::default()
        })
    }

    fn type_scan(engine: &mut Engine, scan: u8, shifted: bool) {
        let _ = engine.on_key(scan, shifted, false, Some(Lang::En), Instant::now());
    }

    fn type_scan_lang(engine: &mut Engine, scan: u8, lang: Lang) {
        let _ = engine.on_key(scan, false, false, Some(lang), Instant::now());
    }

    fn snippet_engine(snippets: Vec<Snippet>) -> Engine {
        Engine::new(EngineConfig {
            early_switch: false,
            use_context: false,
            correct_typos: false,
            snippets,
            ..EngineConfig::default()
        })
    }

    fn scan_en(ch: char) -> (u8, bool) {
        if ch.is_ascii_alphabetic() {
            let shifted = ch.is_ascii_uppercase();
            let scan = match ch.to_ascii_lowercase() {
                'a' => 0x1E,
                'b' => 0x30,
                'c' => 0x2E,
                'd' => 0x20,
                'e' => 0x12,
                'f' => 0x21,
                'g' => 0x22,
                'h' => 0x23,
                'i' => 0x17,
                'j' => 0x24,
                'k' => 0x25,
                'l' => 0x26,
                'm' => 0x32,
                'n' => 0x31,
                'o' => 0x18,
                'p' => 0x19,
                'q' => 0x10,
                'r' => 0x13,
                's' => 0x1F,
                't' => 0x14,
                'u' => 0x16,
                'v' => 0x2F,
                'w' => 0x11,
                'x' => 0x2D,
                'y' => 0x15,
                'z' => 0x2C,
                _ => unreachable!(),
            };
            return (scan, shifted);
        }
        match ch {
            ' ' => (0x39, false),
            '\n' => (0x1C, false),
            '\t' => (0x0F, false),
            ';' => (0x27, false),
            '\'' => (0x28, false),
            '"' => (0x28, true),
            '.' => (0x34, false),
            '>' => (0x34, true),
            ',' => (0x33, false),
            '!' => (0x02, true),
            '(' => (0x0A, true),
            '-' => (0x0C, false),
            _ => panic!("no test scan for {ch:?}"),
        }
    }

    fn type_plain(engine: &mut Engine, text: &str) {
        for ch in text.chars() {
            if ch.is_ascii_digit() {
                engine.on_nonletter(ch, Instant::now());
                continue;
            }
            let (scan, shifted) = scan_en(ch);
            let outcome = if ch.is_alphabetic() || ch == '\'' {
                engine.on_key(scan, shifted, false, Some(Lang::En), Instant::now())
            } else {
                engine.on_trigger(scan, shifted, false, Lang::En, Instant::now())
            };
            assert!(
                outcome.injection.is_none(),
                "unexpected injection while typing {ch:?}: {outcome:?}"
            );
        }
    }

    #[test]
    fn context_confirms_ambiguous_word_with_the_next_word() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            ..EngineConfig::default()
        });
        for scan in [0x23u8, 0x12, 0x13, 0x30] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let first = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(!first.suppress);
        assert!(engine.deferred.is_some());

        for scan in [0x23u8, 0x12, 0x13, 0x12] {
            type_scan_lang(&mut engine, scan, Lang::Ru);
        }
        let second = engine.on_trigger(0x39, false, false, Lang::Ru, Instant::now());
        assert!(second.suppress);
        let injection = second.injection.expect("context injection");
        assert_eq!(injection.kind, CorrectionKind::Context);
        assert_eq!(injection.target, Lang::Ru);
        assert_eq!(injection.backspaces, 9);
        assert_eq!(injection.text, "руки руку");
        assert_eq!(injection.trigger, Some(Trigger::Text(' ')));
    }

    #[test]
    fn context_does_not_defer_a_common_word() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            ..EngineConfig::default()
        });
        for scan in [0x23u8, 0x12, 0x13, 0x12] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(outcome.injection.is_none());
        assert!(engine.deferred.is_none());
    }

    #[test]
    fn context_keeps_the_word_when_next_word_uses_its_language() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            ..EngineConfig::default()
        });
        for scan in [0x23u8, 0x12, 0x13, 0x30] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let first = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(!first.suppress);
        assert!(engine.deferred.is_some());

        for scan in [0x11u8, 0x18, 0x13, 0x26, 0x20] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let second = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(second.injection.is_none());
        assert!(engine.deferred.is_none());
    }

    #[test]
    fn context_correction_is_undoable() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            ..EngineConfig::default()
        });
        for scan in [0x23u8, 0x12, 0x13, 0x30] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let _ = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        for scan in [0x23u8, 0x12, 0x13, 0x12] {
            type_scan_lang(&mut engine, scan, Lang::Ru);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::Ru, Instant::now());
        assert!(outcome.suppress);

        let UndoOutcome::Ready(plan) = engine.undo(Instant::now()) else {
            panic!("context correction should be undoable");
        };
        assert_eq!(plan.text, "herb руку ");
        assert_eq!(plan.backspaces, 10);
        assert_eq!(plan.original, "herb");
        assert_eq!(plan.replacement, "руки");
    }

    #[test]
    fn context_disabled_never_defers() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            use_context: false,
            ..EngineConfig::default()
        });
        for scan in [0x23u8, 0x12, 0x13, 0x30] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(outcome.injection.is_none());
        assert!(engine.deferred.is_none());
    }

    #[test]
    fn context_deferred_is_dropped_when_editing_changes() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            ..EngineConfig::default()
        });
        for scan in [0x23u8, 0x12, 0x13, 0x30] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let _ = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(engine.deferred.is_some());
        engine.on_backspace();
        assert!(engine.deferred.is_none());

        for scan in [0x23u8, 0x12, 0x13, 0x30] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let _ = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(engine.deferred.is_some());
        engine.on_nonletter('-', Instant::now());
        assert!(engine.deferred.is_none());
    }

    #[test]
    fn context_applies_on_pause() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            ..EngineConfig::default()
        });
        for scan in [0x23u8, 0x12, 0x13, 0x30] {
            type_scan_lang(&mut engine, scan, Lang::En);
        }
        let _ = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        for scan in [0x23u8, 0x12, 0x13, 0x12] {
            type_scan_lang(&mut engine, scan, Lang::Ru);
        }
        let now = Instant::now() + Duration::from_millis(800);
        let injection = engine.tick(now).expect("deferred correction on pause");
        assert_eq!(injection.kind, CorrectionKind::Context);
        assert_eq!(injection.text, "руки руку");
        assert_eq!(injection.backspaces, 9);
        assert!(injection.trigger.is_none());
        assert!(engine.deferred.is_none());
    }

    #[test]
    fn corrects_wrong_layout_on_space() {
        let mut engine = engine_no_early();
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(outcome.suppress);
        let injection = outcome.injection.expect("injection");
        assert_eq!(injection.target, Lang::Ru);
        assert_eq!(injection.backspaces, 6);
        assert_eq!(injection.text, "привет");
        assert_eq!(injection.trigger, Some(Trigger::Text(' ')));
    }

    #[test]
    fn does_not_touch_a_correct_word() {
        let mut engine = engine();
        for scan in [0x23u8, 0x12, 0x26, 0x26, 0x18] {
            type_scan(&mut engine, scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(!outcome.suppress);
        assert!(outcome.injection.is_none());
    }

    #[test]
    fn preserves_leading_capital() {
        let mut engine = engine_no_early();
        let _ = engine.on_key(0x22, true, false, Some(Lang::En), Instant::now());
        for scan in &GHBDTN[1..] {
            type_scan(&mut engine, *scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert_eq!(outcome.injection.expect("injection").text, "Привет");
    }

    #[test]
    fn fixes_two_leading_capitals() {
        let mut engine = engine_no_early();
        let _ = engine.on_key(0x22, true, false, Some(Lang::En), Instant::now());
        let _ = engine.on_key(0x23, true, false, Some(Lang::En), Instant::now());
        for scan in &GHBDTN[2..] {
            type_scan(&mut engine, *scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert_eq!(outcome.injection.expect("injection").text, "Привет");
    }

    #[test]
    fn early_switches_at_threshold() {
        let mut engine = engine();
        let mut injection = None;
        for scan in &GHBDTN[..4] {
            let outcome = engine.on_key(*scan, false, false, Some(Lang::En), Instant::now());
            if outcome.injection.is_some() {
                injection = outcome.injection;
            }
        }
        let injection = injection.expect("early injection");
        assert_eq!(injection.kind, CorrectionKind::Early);
        assert_eq!(injection.text, "прив");
        assert_eq!(injection.target, Lang::Ru);
        assert_eq!(injection.backspaces, 4);
    }

    #[test]
    fn pause_corrects_idle_word() {
        let mut engine = engine_no_early();
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let now = Instant::now() + Duration::from_millis(800);
        let injection = engine.tick(now).expect("pause correction");
        assert_eq!(injection.text, "привет");
        assert!(injection.trigger.is_none());
    }

    #[test]
    fn manual_conversion_works_when_disabled() {
        let mut engine = engine();
        engine.configure(EngineConfig {
            enabled: false,
            ..EngineConfig::default()
        });
        // Manual typing still bypasses the enabled flag because it is explicit.
        let mut word = Word::new(Lang::En, Instant::now());
        for scan in GHBDTN {
            word.strokes.push(Stroke {
                scan,
                shifted: false,
                caps: false,
            });
        }
        engine.word = Some(word);
        let injection = engine.manual(Instant::now()).expect("manual");
        assert_eq!(injection.text, "привет");
    }

    #[test]
    fn exceptions_block_correction() {
        let mut engine = engine();
        engine.configure(EngineConfig {
            exceptions: ["ghbdtn".to_string()].into_iter().collect(),
            ..EngineConfig::default()
        });
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(!outcome.suppress);
    }

    #[test]
    fn backspace_updates_word() {
        let mut engine = engine();
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        engine.on_backspace();
        assert_eq!(engine.word_len(), 5);
        engine.on_backspace();
        assert_eq!(engine.word_len(), 4);
    }

    fn correct_on_space(engine: &mut Engine) -> String {
        for scan in GHBDTN {
            type_scan(engine, scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        outcome.injection.expect("correction").text
    }

    #[test]
    fn undo_restores_word_and_separator() {
        let mut engine = engine_no_early();
        assert_eq!(correct_on_space(&mut engine), "привет");
        let UndoOutcome::Ready(plan) = engine.undo(Instant::now()) else {
            panic!("undo should be available");
        };
        assert_eq!(plan.text, "ghbdtn ");
        assert_eq!(plan.backspaces, 7);
        assert_eq!(plan.target, Lang::En);
        assert_eq!(plan.original, "ghbdtn");
    }

    #[test]
    fn undo_works_after_following_words() {
        let mut engine = engine_no_early();
        assert_eq!(correct_on_space(&mut engine), "привет");
        for scan in [0x18u8, 0x25] {
            type_scan(&mut engine, scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(outcome.injection.is_none());
        let UndoOutcome::Ready(plan) = engine.undo(Instant::now()) else {
            panic!("undo should be available");
        };
        assert_eq!(plan.text, "ghbdtn ok ");
        assert_eq!(plan.backspaces, 10);
    }

    #[test]
    fn undo_refuses_after_timeout() {
        let mut engine = engine_no_early();
        correct_on_space(&mut engine);
        let late = Instant::now() + Duration::from_secs(11);
        assert!(matches!(engine.undo(late), UndoOutcome::Refused(_)));
    }

    #[test]
    fn deleted_correction_is_not_retranslated() {
        let mut engine = engine_no_early();
        correct_on_space(&mut engine);
        let _ = engine.take_completed();
        for _ in 0..7 {
            engine.on_backspace();
        }
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(outcome.injection.is_none());
        assert!(engine.take_completed().is_none());
    }

    #[test]
    fn early_correction_is_undoable_after_completion() {
        let mut engine = engine();
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        assert!(outcome.injection.is_none());
        let UndoOutcome::Ready(plan) = engine.undo(Instant::now()) else {
            panic!("undo should be available");
        };
        assert_eq!(plan.text, "ghbdtn ");
        assert_eq!(plan.backspaces, 7);
        assert_eq!(plan.target, Lang::En);
    }

    #[test]
    fn manual_correction_is_undoable() {
        let mut engine = engine_no_early();
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let injection = engine.manual(Instant::now()).expect("manual");
        assert_eq!(injection.text, "привет");
        let UndoOutcome::Ready(plan) = engine.undo(Instant::now()) else {
            panic!("undo should be available");
        };
        assert_eq!(plan.text, "ghbdtn");
        assert_eq!(plan.target, Lang::En);
    }

    #[test]
    fn double_pause_learns_a_layout_rule() {
        let mut engine = engine_no_early();
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let _ = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        let now = Instant::now();
        let rule = engine
            .add_layout_rule_from_last(now)
            .expect("layout rule from last pair");
        assert_eq!(rule, ("ghbdtn".to_string(), Lang::Ru));
        assert_eq!(engine.rule_for("ghbdtn"), Some(Lang::Ru));
        assert!(engine
            .add_layout_rule_from_last(now + Duration::from_secs(31))
            .is_none());
    }

    #[test]
    fn telegram_quote_becomes_at() {
        let mut engine = engine();
        let outcome = engine.on_trigger(0x03, true, false, Lang::Ru, Instant::now());
        assert!(outcome.suppress);
        let injection = outcome.injection.expect("telegram");
        assert_eq!(injection.text, "@");
        assert_eq!(injection.backspaces, 0);
        assert_eq!(injection.target, Lang::Ru);
        assert_eq!(injection.kind, CorrectionKind::Telegram);
    }

    #[test]
    fn telegram_quote_is_untouched_inside_a_word() {
        let mut engine = engine_no_early();
        for scan in [0x22u8, 0x23] {
            let _ = engine.on_key(scan, false, false, Some(Lang::Ru), Instant::now());
        }
        let outcome = engine.on_trigger(0x03, true, false, Lang::Ru, Instant::now());
        assert!(!outcome.suppress);
        assert!(outcome.injection.is_none());
    }

    #[test]
    fn telegram_quote_returns_when_russian_continues() {
        let mut engine = engine_no_early();
        let outcome = engine.on_trigger(0x03, true, false, Lang::Ru, Instant::now());
        assert_eq!(outcome.injection.expect("telegram").text, "@");
        let outcome = engine.on_key(0x22, false, false, Some(Lang::Ru), Instant::now());
        assert!(outcome.suppress);
        let injection = outcome.injection.expect("quote restored");
        assert_eq!(injection.text, "\"п");
        assert_eq!(injection.backspaces, 1);
        assert_eq!(injection.kind, CorrectionKind::Telegram);
        assert_eq!(engine.word_len(), 1);
    }

    #[test]
    fn telegram_at_stays_for_a_latin_handle() {
        let mut engine = engine_no_early();
        let _ = engine.on_trigger(0x03, true, false, Lang::Ru, Instant::now());
        let outcome = engine.on_key(0x22, false, false, Some(Lang::En), Instant::now());
        assert!(outcome.injection.is_none());
        assert_eq!(engine.word_len(), 1);
    }

    #[test]
    fn telegram_can_be_disabled() {
        let mut engine = Engine::new(EngineConfig {
            telegram_at: false,
            ..EngineConfig::default()
        });
        let outcome = engine.on_trigger(0x03, true, false, Lang::Ru, Instant::now());
        assert!(!outcome.suppress);
        assert!(outcome.injection.is_none());
    }

    #[test]
    fn fixes_a_russian_typo_on_space() {
        let mut engine = engine_no_early();
        for scan in [0x22u8, 0x23, 0x14, 0x20, 0x14, 0x31] {
            let _ = engine.on_key(scan, false, false, Some(Lang::Ru), Instant::now());
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::Ru, Instant::now());
        let injection = outcome.injection.expect("typo correction");
        assert_eq!(injection.text, "привет");
        assert_eq!(injection.kind, CorrectionKind::Typo);
        assert_eq!(injection.backspaces, 6);
    }

    #[test]
    fn fixes_an_english_typo_on_space() {
        let mut engine = engine_no_early();
        // "recieve" -> "receive"
        for scan in [0x13u8, 0x12, 0x2E, 0x17, 0x12, 0x2F, 0x12] {
            let _ = engine.on_key(scan, false, false, Some(Lang::En), Instant::now());
        }
        let outcome = engine.on_trigger(0x39, false, false, Lang::En, Instant::now());
        let injection = outcome.injection.expect("english typo correction");
        assert_eq!(injection.text, "receive");
        assert_eq!(injection.kind, CorrectionKind::Typo);
        assert_eq!(injection.target, Lang::En);
        assert_eq!(injection.backspaces, 7);
    }

    #[test]
    fn snippet_expands_on_space_with_rendered_text_and_metadata() {
        let mut engine = snippet_engine(vec![
            Snippet::new("addr", "Street Address"),
            Snippet::new(";sig", "signed"),
        ]);
        type_plain(&mut engine, "addr");
        let mut seen_trigger = None;
        let mut render = |snippet: &Snippet| {
            seen_trigger = Some(snippet.trigger.clone());
            Some(format!("[{}]", snippet.replacement))
        };
        let outcome =
            engine.on_trigger_rendered(0x39, false, false, Lang::En, Instant::now(), &mut render);
        assert_eq!(seen_trigger.as_deref(), Some("addr"));
        assert!(outcome.suppress);
        let injection = outcome.injection.expect("snippet injection");
        assert_eq!(injection.kind, CorrectionKind::Snippet);
        assert_eq!(injection.backspaces, 4);
        assert_eq!(injection.text, "[Street Address]");
        assert_eq!(injection.trigger, Some(Trigger::Text(' ')));
        assert_eq!(injection.target, Lang::En);
        assert_eq!(engine.corrected_words(), 0);
        assert!(!engine.has_word());
        let completed = engine.take_completed().expect("completed snippet");
        assert_eq!(completed.original, "addr");
        assert_eq!(completed.kind, CorrectionKind::Snippet);
        assert!(matches!(
            engine.undo(Instant::now()),
            UndoOutcome::Refused(_)
        ));
    }

    #[test]
    fn snippet_backspaces_count_utf16_units() {
        let mut engine = snippet_engine(vec![Snippet::new("😀x", "done")]);
        engine.snippet_buffer = "😀x".chars().collect();
        engine.snippet_start_known = true;
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("done".to_string()),
        );
        let injection = outcome.injection.expect("snippet injection");
        assert_eq!(injection.kind, CorrectionKind::Snippet);
        assert_eq!(injection.backspaces, 3);
        assert_eq!(injection.text, "done");
    }

    #[test]
    fn snippet_takes_precedence_over_autocorrection_and_falls_back() {
        let snippets = vec![Snippet::new("ghbdtn", "сниппет")];
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            use_context: false,
            snippets: snippets.clone(),
            ..EngineConfig::default()
        });
        for scan in GHBDTN {
            type_scan(&mut engine, scan, false);
        }
        let mut render = |_snippet: &Snippet| Some("сниппет".to_string());
        let outcome =
            engine.on_trigger_rendered(0x39, false, false, Lang::En, Instant::now(), &mut render);
        let injection = outcome.injection.expect("snippet");
        assert_eq!(injection.kind, CorrectionKind::Snippet);
        assert_eq!(injection.text, "сниппет");
        assert_eq!(injection.backspaces, 6);
        assert_eq!(engine.corrected_words(), 0);

        let mut fallback = Engine::new(EngineConfig {
            early_switch: false,
            use_context: false,
            snippets,
            ..EngineConfig::default()
        });
        for scan in GHBDTN {
            type_scan(&mut fallback, scan, false);
        }
        let outcome = fallback.on_trigger(0x39, false, false, Lang::En, Instant::now());
        let injection = outcome.injection.expect("autocorrection fallback");
        assert_eq!(injection.kind, CorrectionKind::Trigger);
        assert_eq!(injection.text, "привет");
        assert_eq!(injection.backspaces, 6);
        assert_eq!(fallback.corrected_words(), 1);
    }

    #[test]
    fn snippet_waits_while_punctuation_continues_its_trigger() {
        let mut engine = snippet_engine(vec![
            Snippet::new("user.mail", "user@example.test"),
            Snippet::new("->", "arrow"),
        ]);
        type_plain(&mut engine, "user");
        let mut calls = 0;
        let outcome = engine.on_trigger_rendered(
            0x34,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| {
                calls += 1;
                Some("wrong".to_string())
            },
        );
        assert!(outcome.injection.is_none());
        assert_eq!(calls, 0);
        type_plain(&mut engine, "mail");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("user@example.test".to_string()),
        );
        let injection = outcome.injection.expect("full dotted trigger");
        assert_eq!(injection.kind, CorrectionKind::Snippet);
        assert_eq!(injection.text, "user@example.test");
        assert_eq!(injection.backspaces, 9);

        let mut arrow = snippet_engine(vec![Snippet::new("->", "arrow")]);
        type_plain(&mut arrow, "->");
        let outcome = arrow.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("arrow".to_string()),
        );
        assert_eq!(outcome.injection.expect("arrow").backspaces, 2);
    }

    #[test]
    fn snippet_punctuation_boundary_keeps_context_and_sign_start_matches() {
        let mut engine = snippet_engine(vec![
            Snippet::new(";sig", "signed"),
            Snippet::new("addr", "address"),
            Snippet::new(".eml", "mail"),
        ]);
        type_plain(&mut engine, ";sig");
        let outcome = engine.on_trigger_rendered(
            0x02,
            true,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("signed".to_string()),
        );
        let injection = outcome.injection.expect("snippet on punctuation");
        assert_eq!(injection.trigger, Some(Trigger::Text('!')));
        assert_eq!(injection.backspaces, 4);
        assert_eq!(engine.snippet_buffer, vec!['!']);
        assert!(!engine.snippet_start_known);

        type_plain(&mut engine, "addr");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("should not expand".to_string()),
        );
        assert!(outcome.injection.is_none());

        let mut sign = snippet_engine(vec![Snippet::new(".eml", "mail")]);
        type_plain(&mut sign, "x.");
        type_plain(&mut sign, "eml");
        let outcome = sign.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("user@example.test".to_string()),
        );
        let injection = outcome.injection.expect("sign-start snippet");
        assert_eq!(injection.text, "user@example.test");
        assert_eq!(injection.backspaces, 4);
    }

    #[test]
    fn snippet_requires_word_start_and_matches_case_sensitively() {
        let mut engine = snippet_engine(vec![
            Snippet::new("addr", "address"),
            Snippet::new("ADDR", "upper"),
        ]);
        type_plain(&mut engine, "xaddr");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("should not expand".to_string()),
        );
        assert!(outcome.injection.is_none());

        let mut engine = snippet_engine(vec![
            Snippet::new("addr", "address"),
            Snippet::new("ADDR", "upper"),
        ]);
        type_plain(&mut engine, "(addr");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |snippet: &Snippet| Some(format!("<{}>", snippet.replacement)),
        );
        assert_eq!(outcome.injection.expect("lowercase").text, "<address>");

        type_plain(&mut engine, "ADDR");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |snippet: &Snippet| Some(format!("<{}>", snippet.replacement)),
        );
        assert_eq!(outcome.injection.expect("uppercase").text, "<upper>");

        let mut wrong_case = snippet_engine(vec![Snippet::new("addr", "address")]);
        type_plain(&mut wrong_case, "Addr");
        let outcome = wrong_case.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("should not expand".to_string()),
        );
        assert!(outcome.injection.is_none());
    }

    #[test]
    fn snippet_buffer_tracks_backspace_and_caps_its_length() {
        let mut engine = snippet_engine(vec![Snippet::new("addr", "address")]);
        type_plain(&mut engine, "adx");
        engine.on_backspace();
        assert_eq!(engine.snippet_buffer, vec!['a', 'd']);
        assert!(engine.snippet_start_known);
        type_plain(&mut engine, "dr");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("address".to_string()),
        );
        assert_eq!(outcome.injection.expect("expanded").backspaces, 4);

        engine.reset();
        engine.on_backspace();
        assert!(engine.snippet_buffer.is_empty());
        assert!(!engine.snippet_start_known);
        type_plain(&mut engine, "addr");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("address".to_string()),
        );
        assert!(outcome.injection.is_none());

        engine.reset();
        for _ in 0..snippets::MAX_BUFFER_CHARS {
            engine.on_nonletter('1', Instant::now());
        }
        assert_eq!(engine.snippet_buffer.len(), snippets::MAX_BUFFER_CHARS);
        assert!(engine.snippet_start_known);
        engine.on_nonletter('2', Instant::now());
        assert_eq!(engine.snippet_buffer.len(), snippets::MAX_BUFFER_CHARS);
        assert_eq!(engine.snippet_buffer.last(), Some(&'2'));
        assert!(!engine.snippet_start_known);
    }

    #[test]
    fn snippet_protects_typing_from_early_switch_and_pause() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: true,
            early_threshold: 4,
            use_context: false,
            snippets: vec![Snippet::new("ghbdtn", "сниппет")],
            ..EngineConfig::default()
        });
        for scan in GHBDTN {
            let outcome = engine.on_key(scan, false, false, Some(Lang::En), Instant::now());
            assert!(outcome.injection.is_none());
        }
        assert_eq!(engine.word_len(), 6);
        assert_eq!(engine.corrected_words(), 0);
        let late = Instant::now() + Duration::from_millis(800);
        assert!(engine.tick(late).is_none());
        assert_eq!(engine.word_len(), 6);
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("сниппет".to_string()),
        );
        assert_eq!(
            outcome.injection.expect("snippet after pause").kind,
            CorrectionKind::Snippet
        );
    }

    #[test]
    fn snippet_protects_typing_from_rollback() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: true,
            early_threshold: 4,
            snippets: vec![Snippet::new("'sig", "signed")],
            ..EngineConfig::default()
        });
        let mut early = None;
        for scan in &GHBDTN[..4] {
            let outcome = engine.on_key(*scan, false, false, Some(Lang::En), Instant::now());
            if outcome.injection.is_some() {
                early = outcome.injection;
            }
        }
        assert_eq!(early.expect("early switch").kind, CorrectionKind::Early);
        assert_eq!(engine.snippet_buffer.len(), 0);
        engine.config.custom_words.insert("ghbd'x".to_string());
        let outcome = engine.on_key(0x28, false, false, Some(Lang::En), Instant::now());
        assert!(outcome.injection.is_none());
        assert!(engine
            .word
            .as_ref()
            .is_some_and(|word| word.early_switched && !word.rolled_back));

        let mut control = Engine::new(EngineConfig {
            early_switch: true,
            early_threshold: 4,
            ..EngineConfig::default()
        });
        let mut early = None;
        for scan in &GHBDTN[..4] {
            let outcome = control.on_key(*scan, false, false, Some(Lang::En), Instant::now());
            if outcome.injection.is_some() {
                early = outcome.injection;
            }
        }
        assert_eq!(early.expect("early switch").kind, CorrectionKind::Early);
        control.config.custom_words.insert("ghbd'x".to_string());
        let outcome = control.on_key(0x28, false, false, Some(Lang::En), Instant::now());
        assert_eq!(
            outcome.injection.expect("control rollback").kind,
            CorrectionKind::Rollback
        );
    }

    #[test]
    fn snippet_expands_on_enter_and_tab_and_clears_undo() {
        let mut engine = snippet_engine(vec![Snippet::new("addr", "line1\nline2")]);
        type_plain(&mut engine, "addr");
        let outcome = engine.on_trigger_rendered(
            0x1C,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |snippet: &Snippet| Some(snippet.replacement.clone()),
        );
        let injection = outcome.injection.expect("enter snippet");
        assert_eq!(injection.trigger, Some(Trigger::Enter));
        assert_eq!(injection.text, "line1\nline2");
        assert_eq!(injection.backspaces, 4);

        let mut tab = snippet_engine(vec![Snippet::new("addr", "tabbed")]);
        type_plain(&mut tab, "addr");
        let outcome = tab.on_trigger_rendered(
            0x0F,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("tabbed".to_string()),
        );
        assert_eq!(
            outcome.injection.expect("tab snippet").trigger,
            Some(Trigger::Tab)
        );

        let mut undo = Engine::new(EngineConfig {
            early_switch: false,
            use_context: false,
            snippets: vec![Snippet::new("addr", "address")],
            ..EngineConfig::default()
        });
        for scan in GHBDTN {
            type_scan(&mut undo, scan, false);
        }
        let correction = undo
            .on_trigger(0x39, false, false, Lang::En, Instant::now())
            .injection
            .expect("initial correction");
        assert_eq!(correction.kind, CorrectionKind::Trigger);
        assert_eq!(undo.corrected_words(), 1);
        let _ = undo.take_completed();
        type_plain(&mut undo, "addr");
        let outcome = undo.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("address".to_string()),
        );
        assert_eq!(
            outcome.injection.expect("snippet").kind,
            CorrectionKind::Snippet
        );
        assert_eq!(undo.corrected_words(), 1);
        assert!(matches!(undo.undo(Instant::now()), UndoOutcome::Refused(_)));
    }

    #[test]
    fn snippet_continuing_punctuation_protects_trigger_prefix_from_typo() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            use_context: false,
            snippets: vec![Snippet::new("recieve.mail", "user@example.test")],
            ..EngineConfig::default()
        });
        type_plain(&mut engine, "recieve");
        assert_eq!(engine.corrected_words(), 0);
        let outcome = engine.on_trigger_rendered(
            0x34,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("wrong".to_string()),
        );
        assert!(outcome.injection.is_none());
        assert_eq!(engine.corrected_words(), 0);
        assert_eq!(
            engine.snippet_buffer,
            "recieve.".chars().collect::<Vec<_>>()
        );
        assert!(engine.snippet_start_known);
        type_plain(&mut engine, "mail");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |snippet: &Snippet| Some(snippet.replacement.clone()),
        );
        let injection = outcome.injection.expect("full dotted trigger");
        assert_eq!(injection.kind, CorrectionKind::Snippet);
        assert_eq!(injection.text, "user@example.test");
        assert_eq!(injection.backspaces, 12);
    }

    #[test]
    fn sign_start_snippet_keeps_autocorrection_on_the_dot_boundary() {
        let mut engine = Engine::new(EngineConfig {
            early_switch: false,
            use_context: false,
            snippets: vec![Snippet::new(".eml", "example.test")],
            ..EngineConfig::default()
        });
        type_plain(&mut engine, "recieve");
        let outcome = engine.on_trigger_rendered(
            0x34,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |_snippet: &Snippet| Some("wrong".to_string()),
        );
        let injection = outcome.injection.expect("typo before sign-start snippet");
        assert_eq!(injection.kind, CorrectionKind::Typo);
        assert_eq!(injection.text, "receive");
        assert_eq!(injection.backspaces, 7);
        assert_eq!(injection.trigger, Some(Trigger::Text('.')));
        assert_eq!(engine.snippet_buffer, vec!['.']);
        assert!(!engine.snippet_start_known);
        type_plain(&mut engine, "eml");
        let outcome = engine.on_trigger_rendered(
            0x39,
            false,
            false,
            Lang::En,
            Instant::now(),
            &mut |snippet: &Snippet| Some(snippet.replacement.clone()),
        );
        let injection = outcome.injection.expect("sign-start snippet");
        assert_eq!(injection.kind, CorrectionKind::Snippet);
        assert_eq!(injection.backspaces, 4);
        assert_eq!(injection.text, "example.test");
    }
}
