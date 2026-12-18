//! Local correction history. Only the pair "before -> after" is stored, one
//! JSON object per line. The file never leaves this computer.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;

use serde::{Deserialize, Serialize};

pub const MIN_LIMIT: usize = 100;
pub const MAX_LIMIT: usize = 10_000;
pub const DEFAULT_LIMIT: usize = 1000;

pub fn clamp_limit(limit: usize) -> usize {
    limit.clamp(MIN_LIMIT, MAX_LIMIT)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pair {
    pub from: String,
    pub to: String,
}

static COUNT: AtomicUsize = AtomicUsize::new(0);
static INIT: Once = Once::new();

pub fn path() -> PathBuf {
    if let Ok(path) = std::env::var("MYKEYSWITCH_HISTORY") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MyKeySwitch")
        .join("history.jsonl")
}

pub fn record(from: &str, to: &str, limit: usize) {
    let from = from.trim();
    let to = to.trim();
    if from.is_empty() || to.is_empty() || from == to {
        return;
    }
    let path = path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let entry = Pair {
        from: from.to_string(),
        to: to.to_string(),
    };
    let Ok(line) = serde_json::to_string(&entry) else {
        return;
    };
    let mut file = match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(file) => file,
        Err(error) => {
            crate::log::error(&format!("history append failed: {error}"));
            return;
        }
    };
    if let Err(error) = writeln!(file, "{line}") {
        crate::log::error(&format!("history write failed: {error}"));
        return;
    }
    drop(file);

    ensure_count();
    let count = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    let limit = clamp_limit(limit);
    if count > limit {
        if let Err(error) = trim_to_path(&path, limit) {
            crate::log::error(&format!("history trim failed: {error}"));
        }
    }
}

fn ensure_count() {
    INIT.call_once(|| {
        COUNT.store(count_lines(&path()), Ordering::Relaxed);
    });
}

fn parse_pair(line: &str) -> Option<Pair> {
    serde_json::from_str::<Pair>(line.trim()).ok()
}

fn count_lines(path: &PathBuf) -> usize {
    let Ok(text) = fs::read_to_string(path) else {
        return 0;
    };
    text.lines()
        .filter(|line| parse_pair(line).is_some())
        .count()
}

fn trim_to_path(path: &Path, limit: usize) -> std::io::Result<usize> {
    let limit = clamp_limit(limit);
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            COUNT.store(0, Ordering::Relaxed);
            return Ok(0);
        }
        Err(error) => return Err(error),
    };
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| parse_pair(line).is_some())
        .collect();
    let remaining = lines.len().min(limit);
    if lines.len() > limit {
        let start = lines.len() - remaining;
        let mut output = lines[start..].join("\n");
        if !output.is_empty() {
            output.push('\n');
        }
        fs::write(path, output)?;
    }
    COUNT.store(remaining, Ordering::Relaxed);
    Ok(remaining)
}

/// Trim the active history file to the newest `limit` readable records.
/// Returns the number of records left in the file.
pub fn trim_to(limit: usize) -> std::io::Result<usize> {
    trim_to_path(&path(), limit)
}

#[allow(dead_code)] // reserved for the history settings page
pub fn clear() -> std::io::Result<()> {
    let path = path();
    if path.exists() {
        fs::write(&path, "")?;
    }
    COUNT.store(0, Ordering::Relaxed);
    Ok(())
}

pub fn count() -> usize {
    ensure_count();
    COUNT.load(Ordering::Relaxed)
}

fn pair_matches(pair: &Pair, needle: &str) -> bool {
    needle.is_empty()
        || pair.from.to_lowercase().contains(needle)
        || pair.to.to_lowercase().contains(needle)
}

fn search_recent_from(path: &Path, query: &str, limit: usize) -> Vec<Pair> {
    if limit == 0 {
        return Vec::new();
    }
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let needle = query.trim().to_lowercase();
    let mut matches = Vec::new();
    for line in text.lines().rev() {
        let Some(pair) = parse_pair(line) else {
            continue;
        };
        if pair_matches(&pair, &needle) {
            matches.push(pair);
            if matches.len() >= limit {
                break;
            }
        }
    }
    matches
}

/// Search readable history, newest first. Empty query returns the newest
/// records without filtering. Matching is case-insensitive for Cyrillic and
/// Latin text.
pub fn search_recent(query: &str, limit: usize) -> Vec<Pair> {
    search_recent_from(&path(), query, limit)
}

/// Remove the newest occurrence of `pair` from the file. Returns the number
/// of remaining readable pairs, or `None` when the file does not exist.
fn remove_from(path: &Path, pair: &Pair) -> std::io::Result<Option<usize>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let Some(index) = lines
        .iter()
        .rposition(|line| parse_pair(line).is_some_and(|candidate| candidate == *pair))
    else {
        return Ok(Some(
            lines
                .iter()
                .filter(|line| parse_pair(line).is_some())
                .count(),
        ));
    };
    lines.remove(index);
    let remaining = lines
        .iter()
        .filter(|line| parse_pair(line).is_some())
        .count();
    let mut output = lines.join("\n");
    if !output.is_empty() {
        output.push('\n');
    }
    fs::write(path, output)?;
    Ok(Some(remaining))
}

/// Delete one correction pair from the local history file.
pub fn remove(pair: &Pair) -> std::io::Result<()> {
    if let Some(remaining) = remove_from(&path(), pair)? {
        COUNT.store(remaining, Ordering::Relaxed);
    } else {
        COUNT.store(0, Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "mykeyswitch-{tag}-{}-{}.jsonl",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    #[test]
    fn pair_serializes_as_only_from_and_to() {
        let entry = Pair {
            from: "ghbdtn".to_string(),
            to: "привет".to_string(),
        };
        let text = serde_json::to_string(&entry).expect("json");
        assert_eq!(text, r#"{"from":"ghbdtn","to":"привет"}"#);
    }

    #[test]
    fn recent_reads_last_pairs_and_skips_broken_lines() {
        let path = temp_path("recent");
        fs::write(
            &path,
            "{\"from\":\"ghbdtn\",\"to\":\"привет\"}\n\
             not json at all\n\
             \n\
             {\"from\":\"rty\",\"to\":\"кно\"}\n\
             {\"from\":\"zxcv\",\"to\":\"ячсм\"}\n",
        )
        .expect("write history");

        let all = search_recent_from(&path, "", 10);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].from, "zxcv");
        assert_eq!(all[2].from, "ghbdtn");

        let last_two = search_recent_from(&path, "", 2);
        assert_eq!(last_two.len(), 2);
        assert_eq!(last_two[0].from, "zxcv");
        assert_eq!(last_two[1].from, "rty");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn search_is_case_insensitive_newest_first_and_skips_broken_lines() {
        let path = temp_path("search");
        let pairs = [("ghbdtn", "привет"), ("rty", "hello"), ("Ghbdtn", "Привет")];
        let mut text = String::new();
        for (from, to) in pairs {
            let pair = Pair {
                from: from.to_string(),
                to: to.to_string(),
            };
            text.push_str(&serde_json::to_string(&pair).expect("json"));
            text.push('\n');
            text.push_str("broken\n");
        }
        fs::write(&path, text).expect("write history");

        let hits = search_recent_from(&path, "ПРИВЕТ", 500);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].from, "Ghbdtn");
        assert_eq!(hits[1].from, "ghbdtn");

        let limited = search_recent_from(&path, "ghbdtn", 1);
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].from, "Ghbdtn");

        let english = search_recent_from(&path, "HELLO", 500);
        assert_eq!(english.len(), 1);
        assert_eq!(english[0].from, "rty");

        let all = search_recent_from(&path, "  ", 2);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].from, "Ghbdtn");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn trim_to_clamps_limit_and_keeps_newest_readable_pairs() {
        let path = temp_path("trim");
        let mut text = String::new();
        for index in 0..250 {
            let pair = Pair {
                from: format!("from-{index}"),
                to: format!("to-{index}"),
            };
            text.push_str(&serde_json::to_string(&pair).expect("json"));
            text.push('\n');
        }
        fs::write(&path, text).expect("write history");

        let remaining = trim_to_path(&path, 1).expect("trim");
        assert_eq!(remaining, MIN_LIMIT);
        let lines: Vec<Pair> = fs::read_to_string(&path)
            .expect("read history")
            .lines()
            .filter_map(parse_pair)
            .collect();
        assert_eq!(lines.len(), MIN_LIMIT);
        assert_eq!(lines[0].from, format!("from-{}", 250 - MIN_LIMIT));
        assert_eq!(lines[MIN_LIMIT - 1].from, "from-249");

        let after = trim_to_path(&path, 5000).expect("trim larger");
        assert_eq!(after, MIN_LIMIT);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn remove_deletes_newest_matching_pair_and_keeps_others() {
        let path = temp_path("remove");
        let pair = Pair {
            from: "ghbdtn".to_string(),
            to: "привет".to_string(),
        };
        let other = Pair {
            from: "rty".to_string(),
            to: "кно".to_string(),
        };
        let mut text = String::new();
        for entry in [&pair, &other, &pair] {
            text.push_str(&serde_json::to_string(entry).expect("json"));
            text.push('\n');
        }
        text.push_str("damaged line\n");
        fs::write(&path, &text).expect("write history");

        let remaining = remove_from(&path, &pair).expect("remove").expect("file");
        assert_eq!(remaining, 2);
        let after = fs::read_to_string(&path).expect("read history");
        let lines: Vec<Pair> = after
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        assert_eq!(lines, vec![pair.clone(), other]);
        assert!(after.contains("damaged line"));
        let _ = fs::remove_file(&path);
    }
}
