//! Text snippets: abbreviations that expand into a template with date, time
//! and clipboard placeholders.

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub const MAX_TRIGGER_CHARS: usize = 64;
pub const MAX_REPLACEMENT_CHARS: usize = 4096;
pub const MAX_RENDERED_CHARS: usize = 4096;
/// One extra character keeps the context before a maximum-length trigger.
pub const MAX_BUFFER_CHARS: usize = MAX_TRIGGER_CHARS + 1;
const OPENING_SIGNS: &[char] = &['(', '[', '{', '<', '"', '\'', '«', '„', '“'];
const DATE_FORMAT: &str = "DD.MM.YYYY";
const TIME_FORMAT: &str = "HH:mm";
const DATETIME_FORMAT: &str = "DD.MM.YYYY HH:mm";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub trigger: String,
    pub replacement: String,
    pub enabled: bool,
}

impl Default for Snippet {
    fn default() -> Self {
        Self {
            trigger: String::new(),
            replacement: String::new(),
            enabled: true,
        }
    }
}

impl Snippet {
    pub fn new(trigger: &str, replacement: &str) -> Self {
        Self {
            trigger: trigger.to_string(),
            replacement: replacement.to_string(),
            enabled: true,
        }
    }
}

pub fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn strip_controls(text: &str) -> String {
    text.chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect()
}

/// Validate a snippet from the editor or an imported config. The trigger is
/// trimmed, the replacement gets LF line endings and loses control characters
/// other than newline and tab.
pub fn validate(trigger: &str, replacement: &str) -> Result<(String, String), String> {
    let trigger = trigger.trim();
    if trigger.is_empty() {
        return Err("Триггер сниппета не может быть пустым.".to_string());
    }
    if trigger
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err("Триггер не может содержать пробелы и управляющие символы.".to_string());
    }
    if trigger.chars().count() > MAX_TRIGGER_CHARS {
        return Err(format!("Триггер длиннее {MAX_TRIGGER_CHARS} символов."));
    }
    let replacement = strip_controls(&normalize_newlines(replacement));
    if replacement.is_empty() {
        return Err("Текст сниппета не может быть пустым.".to_string());
    }
    if replacement.chars().count() > MAX_REPLACEMENT_CHARS {
        return Err(format!(
            "Текст сниппета длиннее {MAX_REPLACEMENT_CHARS} символов."
        ));
    }
    Ok((trigger.to_string(), replacement))
}

/// Whether another snippet already uses this trigger. Editing a snippet can
/// keep its own trigger; all other entries are checked case-sensitively.
pub fn trigger_in_use(items: &[Snippet], trigger: &str, skip: Option<usize>) -> bool {
    items
        .iter()
        .enumerate()
        .any(|(index, item)| Some(index) != skip && item.trigger == trigger)
}

/// Keep only usable snippets (first entry wins for duplicate triggers).
pub fn sanitize_list(items: &[Snippet]) -> Vec<Snippet> {
    let mut kept: Vec<Snippet> = Vec::new();
    for item in items {
        let Ok((trigger, replacement)) = validate(&item.trigger, &item.replacement) else {
            continue;
        };
        if kept.iter().any(|existing| existing.trigger == trigger) {
            continue;
        }
        kept.push(Snippet {
            trigger,
            replacement,
            enabled: item.enabled,
        });
    }
    kept
}

/// Strict validation for imported configs: any broken or duplicate entry is
/// an error instead of being silently dropped.
pub fn validate_list(items: &[Snippet]) -> Result<Vec<Snippet>, String> {
    let mut kept: Vec<Snippet> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let (trigger, replacement) = validate(&item.trigger, &item.replacement)
            .map_err(|error| format!("Сниппет {}: {error}", index + 1))?;
        if kept.iter().any(|existing| existing.trigger == trigger) {
            return Err(format!("Триггер сниппета «{trigger}» повторяется."));
        }
        kept.push(Snippet {
            trigger,
            replacement,
            enabled: item.enabled,
        });
    }
    Ok(kept)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

pub fn local_now() -> DateTime {
    let mut time: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut time);
    }
    DateTime {
        year: i32::from(time.wYear),
        month: u32::from(time.wMonth),
        day: u32::from(time.wDay),
        hour: u32::from(time.wHour),
        minute: u32::from(time.wMinute),
        second: u32::from(time.wSecond),
    }
}

fn format_date_pattern(pattern: &str, now: &DateTime) -> String {
    use std::fmt::Write as _;

    let fields: [(&str, usize, i32); 7] = [
        ("YYYY", 4, now.year),
        ("YY", 2, now.year.rem_euclid(100)),
        ("MM", 2, now.month as i32),
        ("DD", 2, now.day as i32),
        ("HH", 2, now.hour as i32),
        ("mm", 2, now.minute as i32),
        ("ss", 2, now.second as i32),
    ];
    let mut output = String::with_capacity(pattern.len());
    let mut rest = pattern;
    'scan: while let Some(ch) = rest.chars().next() {
        for (token, width, value) in fields {
            if let Some(after) = rest.strip_prefix(token) {
                let _ = write!(output, "{value:0width$}");
                rest = after;
                continue 'scan;
            }
        }
        output.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    output
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placeholder<'a> {
    Date(Option<&'a str>),
    Time,
    DateTime,
    Clipboard,
}

fn parse_placeholder(inner: &str) -> Option<Placeholder<'_>> {
    let (raw_name, argument) = match inner.split_once(':') {
        Some((name, argument)) => (name.trim(), Some(argument)),
        None => (inner.trim(), None),
    };
    let name = raw_name.to_lowercase();
    if matches!(name.as_str(), "date" | "дата") {
        return Some(Placeholder::Date(argument));
    }
    if argument.is_some() {
        return None;
    }
    match name.as_str() {
        "time" | "время" => Some(Placeholder::Time),
        "datetime" | "датавремя" => Some(Placeholder::DateTime),
        "clipboard" | "буфер" => Some(Placeholder::Clipboard),
        _ => None,
    }
}

pub fn uses_clipboard(template: &str) -> bool {
    let mut rest = template;
    while let Some(ch) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("{{") {
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("}}") {
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix('{') {
            if let Some((inner, tail)) = after.split_once('}') {
                if matches!(parse_placeholder(inner), Some(Placeholder::Clipboard)) {
                    return true;
                }
                rest = tail;
                continue;
            }
        }
        rest = &rest[ch.len_utf8()..];
    }
    false
}

/// Expand the template at `now`, substituting the clipboard only for
/// `{clipboard}`/`{буфер}`. Clipboard content is never parsed for placeholders.
pub fn render_snippet(template: &str, now: &DateTime, clipboard: Option<&str>) -> String {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(ch) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("{{") {
            output.push('{');
            rest = after;
        } else if let Some(after) = rest.strip_prefix("}}") {
            output.push('}');
            rest = after;
        } else if let Some(after) = rest.strip_prefix('{') {
            if let Some((inner, tail)) = after.split_once('}') {
                match parse_placeholder(inner) {
                    Some(Placeholder::Date(pattern)) => {
                        output.push_str(&format_date_pattern(pattern.unwrap_or(DATE_FORMAT), now))
                    }
                    Some(Placeholder::Time) => {
                        output.push_str(&format_date_pattern(TIME_FORMAT, now))
                    }
                    Some(Placeholder::DateTime) => {
                        output.push_str(&format_date_pattern(DATETIME_FORMAT, now))
                    }
                    Some(Placeholder::Clipboard) => output.push_str(clipboard.unwrap_or("")),
                    None => {
                        output.push('{');
                        output.push_str(inner);
                        output.push('}');
                    }
                }
                rest = tail;
            } else {
                output.push('{');
                rest = after;
            }
        } else {
            output.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    strip_controls(&output)
}

/// Single-line preview: placeholders are rendered with `now`, clipboard is
/// replaced with a visible marker, and line breaks/tabs become symbols.
pub fn preview(template: &str, now: &DateTime) -> String {
    let normalized = normalize_newlines(template);
    let rendered = render_snippet(&normalized, now, Some("[буфер обмена]"));
    let mut output = String::with_capacity(rendered.len());
    for ch in rendered.chars() {
        match ch {
            '\n' => output.push_str(" ↵ "),
            '\t' => output.push_str(" ⇥ "),
            _ => output.push(ch),
        }
    }
    output
}

pub fn render_checked(
    template: &str,
    now: &DateTime,
    clipboard: Option<&str>,
) -> Result<String, String> {
    let rendered = render_snippet(template, now, clipboard);
    if rendered.chars().count() > MAX_RENDERED_CHARS {
        return Err(format!(
            "Текст сниппета после подстановки длиннее {MAX_RENDERED_CHARS} символов."
        ));
    }
    Ok(rendered)
}

fn starts_a_word(before: &[char], start_known: bool) -> bool {
    for ch in before.iter().rev() {
        if OPENING_SIGNS.contains(ch) {
            continue;
        }
        return ch.is_whitespace();
    }
    start_known
}

fn placed(trigger: &[char], before: &[char], start_known: bool) -> bool {
    if trigger.first().is_some_and(|ch| ch.is_alphanumeric()) {
        starts_a_word(before, start_known)
    } else {
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetMatch<'a> {
    pub snippet: &'a Snippet,
    pub length: usize,
}

/// Longest enabled trigger that ends `buffer` at a valid place. Triggers that
/// start with a letter or digit only match at the start of a word.
pub fn find<'a>(
    snippets: &'a [Snippet],
    buffer: &[char],
    start_known: bool,
) -> Option<SnippetMatch<'a>> {
    let mut best: Option<SnippetMatch<'a>> = None;
    for snippet in snippets.iter().filter(|snippet| snippet.enabled) {
        let trigger: Vec<char> = snippet.trigger.chars().collect();
        let length = trigger.len();
        if length == 0 || length > buffer.len() {
            continue;
        }
        if best.as_ref().is_some_and(|found| found.length >= length) {
            continue;
        }
        let start = buffer.len() - length;
        if buffer[start..] != trigger[..] {
            continue;
        }
        if !placed(&trigger, &buffer[..start], start_known) {
            continue;
        }
        best = Some(SnippetMatch { snippet, length });
    }
    best
}

/// Whether `ch` can be part of an enabled trigger that is being typed at the
/// end of `buffer`. Punctuation that continues a trigger is kept in the
/// buffer instead of acting as a boundary.
pub fn continues(snippets: &[Snippet], buffer: &[char], start_known: bool, ch: char) -> bool {
    for snippet in snippets.iter().filter(|snippet| snippet.enabled) {
        let trigger: Vec<char> = snippet.trigger.chars().collect();
        let max_prefix = trigger.len().min(buffer.len() + 1);
        for length in (1..=max_prefix).rev() {
            if trigger[length - 1] != ch {
                continue;
            }
            let prefix_length = length - 1;
            let start = buffer.len() - prefix_length;
            if buffer[start..] != trigger[..prefix_length] {
                continue;
            }
            if placed(&trigger, &buffer[..start], start_known) {
                return true;
            }
        }
    }
    false
}

/// Whether the whole buffer is a prefix of an enabled trigger that starts at
/// the buffer beginning. Used to keep autocorrection away from a token that
/// may still become a snippet.
pub fn anchored_prefix(snippets: &[Snippet], buffer: &[char], start_known: bool) -> bool {
    if buffer.is_empty() {
        return false;
    }
    for snippet in snippets.iter().filter(|snippet| snippet.enabled) {
        let trigger: Vec<char> = snippet.trigger.chars().collect();
        if trigger.len() < buffer.len() {
            continue;
        }
        if trigger[..buffer.len()] == buffer[..] && placed(&trigger, &[], start_known) {
            return true;
        }
    }
    false
}

/// Whether what is typed could still become a snippet trigger, or already
/// ends with one. Used to keep autocorrection from rewriting the keys while
/// the user types an abbreviation.
pub fn protects_typing(snippets: &[Snippet], buffer: &[char], start_known: bool) -> bool {
    if find(snippets, buffer, start_known).is_some() {
        return true;
    }
    for snippet in snippets.iter().filter(|snippet| snippet.enabled) {
        let trigger: Vec<char> = snippet.trigger.chars().collect();
        if trigger.len() < 2 || buffer.is_empty() {
            continue;
        }
        let max_prefix = (trigger.len() - 1).min(buffer.len());
        for length in (1..=max_prefix).rev() {
            let start = buffer.len() - length;
            if buffer[start..] != trigger[..length] {
                continue;
            }
            if placed(&trigger, &buffer[..start], start_known) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_time() -> DateTime {
        DateTime {
            year: 2026,
            month: 4,
            day: 7,
            hour: 9,
            minute: 5,
            second: 3,
        }
    }

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn validates_trigger_and_replacement() {
        assert!(validate("   ", "text").is_err());
        assert!(validate("two words", "text").is_err());
        assert!(validate("tab\there", "text").is_err());
        assert!(validate(&"a".repeat(MAX_TRIGGER_CHARS + 1), "text").is_err());
        assert!(validate(&"a".repeat(MAX_TRIGGER_CHARS), "text").is_ok());
        assert!(validate(";ok", "").is_err());
        assert!(validate(";ok", "\u{7}\u{1}").is_err());
        assert_eq!(validate(";ok", " \u{7} ").unwrap().1, "  ");
        assert!(validate(";ok", &"x".repeat(MAX_REPLACEMENT_CHARS + 1)).is_err());
        let (trigger, replacement) =
            validate(" ;sig ", "line1\r\nline2\rline3\tend\u{1b}").unwrap();
        assert_eq!(trigger, ";sig");
        assert_eq!(replacement, "line1\nline2\nline3\tend");
    }

    #[test]
    fn sanitizes_and_strictly_validates_lists() {
        let items = vec![
            Snippet::new(";ok", "yes"),
            Snippet::new(";ok", "dup"),
            Snippet::new("bad space", "no"),
            Snippet {
                trigger: " ;off ".to_string(),
                replacement: "x\r\ny".to_string(),
                enabled: false,
            },
        ];
        let sanitized = sanitize_list(&items);
        assert_eq!(
            sanitized,
            vec![
                Snippet::new(";ok", "yes"),
                Snippet {
                    trigger: ";off".to_string(),
                    replacement: "x\ny".to_string(),
                    enabled: false,
                }
            ]
        );
        assert!(validate_list(&items).is_err());
        assert!(validate_list(&[Snippet::new("a", "x"), Snippet::new("a", "y")]).is_err());
        assert_eq!(
            validate_list(&[Snippet::new(" a ", "x\r\ny")]).unwrap(),
            vec![Snippet::new("a", "x\ny")]
        );
    }

    #[test]
    fn renders_placeholders_escapes_and_clipboard() {
        let now = sample_time();
        assert_eq!(render_snippet("{date}", &now, None), "07.04.2026");
        assert_eq!(render_snippet("{дата}", &now, None), "07.04.2026");
        assert_eq!(
            render_snippet("{date:YYYY-MM-DD HH:mm:ss / YY}", &now, None),
            "2026-04-07 09:05:03 / 26"
        );
        assert_eq!(render_snippet("{DATE:D.M.Y}", &now, None), "D.M.Y");
        assert_eq!(
            render_snippet("{time} / {время}", &now, None),
            "09:05 / 09:05"
        );
        assert_eq!(
            render_snippet("{datetime} / {датавремя}", &now, None),
            "07.04.2026 09:05 / 07.04.2026 09:05"
        );
        assert_eq!(
            render_snippet("Hi,\n{clipboard}\n-- {дата}", &now, Some("line1\r\nline2")),
            "Hi,\nline1\nline2\n-- 07.04.2026"
        );
        assert_eq!(render_snippet("[{буфер}]", &now, None), "[]");
        assert_eq!(
            render_snippet("{clipboard}", &now, Some("{date}")),
            "{date}"
        );
        assert_eq!(
            render_snippet(
                "{{date}} }} {unknown} {time:bad} {datetime:bad} {clipboard:bad} {unclosed",
                &now,
                None
            ),
            "{date} } {unknown} {time:bad} {datetime:bad} {clipboard:bad} {unclosed"
        );
        assert_eq!(
            render_snippet("a\tb{clipboard}", &now, Some("c\u{8}d\u{1b}[0m\r\ne")),
            "a\tbcd[0m\ne"
        );
        assert_eq!(
            render_snippet("{date:YYYY}", &DateTime { year: -1, ..now }, None),
            "-001"
        );
        assert_eq!(
            render_snippet("{date:YY}", &DateTime { year: -1, ..now }, None),
            "99"
        );
    }

    #[test]
    fn trigger_in_use_is_case_sensitive_and_skips_edited_entry() {
        let items = vec![Snippet::new("ab", "one"), Snippet::new("AB", "two")];
        assert!(trigger_in_use(&items, "ab", None));
        assert!(trigger_in_use(&items, "ab", Some(1)));
        assert!(!trigger_in_use(&items, "ab", Some(0)));
        assert!(trigger_in_use(&items, "AB", Some(0)));
        assert!(!trigger_in_use(&items, "AB", Some(1)));
        assert!(!trigger_in_use(&items, "Ab", None));
    }

    #[test]
    fn preview_renders_placeholders_and_visible_line_symbols() {
        let now = sample_time();
        assert_eq!(
            preview("Hi {date}\n{clipboard}\t{{x}}", &now),
            "Hi 07.04.2026 ↵ [буфер обмена] ⇥ {x}"
        );
        assert_eq!(preview("a\r\nb\rc\td", &now), "a ↵ b ↵ c ⇥ d");
        assert_eq!(preview("{time} {datetime}", &now), "09:05 07.04.2026 09:05");
        assert_eq!(preview("{unknown} {unclosed", &now), "{unknown} {unclosed");
    }

    #[test]
    fn detects_clipboard_use_outside_escapes() {
        assert!(uses_clipboard("prefix {clipboard} suffix"));
        assert!(uses_clipboard("prefix {буфер}"));
        assert!(!uses_clipboard("escaped {{clipboard}} and {date}"));
        assert!(!uses_clipboard("unclosed {clipboard"));
    }

    #[test]
    fn rendered_limit_includes_clipboard() {
        let now = sample_time();
        let exact = "a".repeat(MAX_RENDERED_CHARS);
        assert!(render_checked(&exact, &now, None).is_ok());
        assert!(render_checked(&format!("{exact}b"), &now, None).is_err());
        let template = "x{clipboard}";
        let clipboard = "b".repeat(MAX_RENDERED_CHARS - 2);
        assert!(render_checked(template, &now, Some(&clipboard)).is_ok());
        let clipboard = "b".repeat(MAX_RENDERED_CHARS - 1);
        assert!(render_checked(template, &now, Some(&clipboard)).is_ok());
        let clipboard = "b".repeat(MAX_RENDERED_CHARS);
        assert!(render_checked(template, &now, Some(&clipboard)).is_err());
    }

    #[test]
    fn finds_longest_trigger_case_sensitively_with_word_guard() {
        let snippets = vec![
            Snippet::new("addr", "address"),
            Snippet::new(";sig", "signed"),
            Snippet::new("sig", "signature"),
            Snippet::new("ADDR", "upper"),
            Snippet {
                trigger: "off".to_string(),
                replacement: "off".to_string(),
                enabled: false,
            },
        ];
        let found = find(&snippets, &chars("addr"), true).unwrap();
        assert_eq!(found.snippet.trigger, "addr");
        assert_eq!(found.length, 4);
        let upper = find(&snippets, &chars("ADDR"), true).unwrap();
        assert_eq!(upper.snippet.trigger, "ADDR");
        assert!(find(&snippets, &chars("Off"), true).is_none());
        assert!(find(&snippets, &chars("off"), true).is_none());
        for joined in [
            "paddr", "1addr", "ip_addr", "my-addr", "x.addr", "a@addr", "a/addr",
        ] {
            assert!(find(&snippets, &chars(joined), true).is_none(), "{joined}");
        }
        for opened in [
            "(addr", "(\"addr", "<addr", "[addr", "{addr", "\"addr", "'addr",
        ] {
            assert!(find(&snippets, &chars(opened), true).is_some(), "{opened}");
        }
        assert!(find(&snippets, &chars("addr"), false).is_none());
        assert!(find(&snippets, &chars("(addr"), false).is_none());
        // Sign-start triggers match after anything, including after another sign.
        let signed = find(&snippets, &chars("hello;sig"), true).unwrap();
        assert_eq!(signed.snippet.trigger, ";sig");
        assert_eq!(signed.length, 4);
        // A longer trigger wins over a shorter suffix.
        let longer = find(&snippets, &chars("x;sig"), true).unwrap();
        assert_eq!(longer.snippet.trigger, ";sig");
        let both = vec![Snippet::new("sig", "a"), Snippet::new(";sig", "b")];
        let longer = find(&both, &chars(";sig"), true).unwrap();
        assert_eq!(longer.snippet.trigger, ";sig");
        // Sign-start trigger is still found when the buffer start is unknown.
        assert!(find(&snippets, &chars(";sig"), false).is_some());
    }

    #[test]
    fn detects_punctuation_that_continues_a_trigger() {
        let snippets = vec![
            Snippet::new("addr", "address"),
            Snippet::new("user.mail", "user@example.test"),
            Snippet::new("->", "arrow"),
            Snippet::new(";sig", "signed"),
            Snippet::new(".eml", "e-mail"),
        ];
        // The sign is a prefix of a trigger; the keys before it do not matter
        // for sign-start triggers.
        assert!(continues(&snippets, &chars(""), true, 'a'));
        assert!(continues(&snippets, &chars("ad"), true, 'd'));
        assert!(continues(&snippets, &chars("user"), true, '.'));
        assert!(continues(&snippets, &chars("x"), true, ';'));
        assert!(continues(&snippets, &chars("hello;"), true, 's'));
        assert!(!continues(&snippets, &chars("hello;sig"), true, ' '));
        assert!(!continues(&snippets, &chars("hello;sig"), true, 'x'));
        assert!(!continues(&snippets, &chars("->"), true, '>'));
        assert!(continues(&snippets, &chars("a"), true, '-'));
        assert!(continues(&snippets, &chars("a-"), true, '>'));
        // `.eml` starts with a sign, so it may start after anything.
        assert!(continues(&snippets, &chars("x"), true, '.'));
        assert!(continues(&snippets, &chars("hello"), true, '.'));
        assert!(!continues(&snippets, &chars("x"), true, ','));
        assert!(!continues(&snippets, &chars("xaddr"), true, 'r'));
        assert!(!continues(&snippets, &chars(""), false, 'a'));
        assert!(continues(&snippets, &chars(""), false, ';'));
    }

    #[test]
    fn checks_anchored_prefixes_for_snippet_protection() {
        let snippets = vec![
            Snippet::new("addr", "address"),
            Snippet::new("user.mail", "mail"),
        ];
        assert!(anchored_prefix(&snippets, &chars("a"), true));
        assert!(anchored_prefix(&snippets, &chars("addr"), true));
        assert!(anchored_prefix(&snippets, &chars("user."), true));
        assert!(!anchored_prefix(&snippets, &chars("xaddr"), true));
        assert!(!anchored_prefix(&snippets, &chars("hello"), true));
        assert!(!anchored_prefix(&snippets, &chars(""), true));
        assert!(!anchored_prefix(&snippets, &chars("a"), false));
    }

    #[test]
    fn protects_typing_prefixes_and_complete_triggers() {
        let snippets = vec![
            Snippet::new("addr", "address"),
            Snippet::new(";sig", "signed"),
        ];
        for buffer in ["a", "ad", "add", "addr", ";", ";s", ";si", ";sig"] {
            assert!(protects_typing(&snippets, &chars(buffer), true), "{buffer}");
        }
        assert!(!protects_typing(&snippets, &chars("adx"), true));
        assert!(!protects_typing(&snippets, &chars("xaddr"), true));
        assert!(!protects_typing(&snippets, &chars("hello;sigx"), true));
        assert!(!protects_typing(&snippets, &chars("a"), false));
        assert!(protects_typing(&snippets, &chars(";s"), false));
    }
}
