//! Local correction history. Only the pair "before -> after" is stored, one
//! JSON object per line. The file never leaves this computer.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;

use serde::{Deserialize, Serialize};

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
    let limit = limit.clamp(1, 100_000);
    if count > limit {
        trim(&path, limit);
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

fn trim(path: &PathBuf, limit: usize) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| parse_pair(line).is_some())
        .collect();
    if lines.len() <= limit {
        COUNT.store(lines.len(), Ordering::Relaxed);
        return;
    }
    let start = lines.len() - limit;
    let mut output = lines[start..].join("\n");
    output.push('\n');
    if let Err(error) = fs::write(path, output) {
        crate::log::error(&format!("history trim failed: {error}"));
    } else {
        COUNT.store(limit, Ordering::Relaxed);
    }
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

fn read_recent_from(path: &Path, limit: usize) -> Vec<Pair> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut pairs: Vec<Pair> = text.lines().filter_map(parse_pair).collect();
    if pairs.len() > limit {
        pairs.drain(..pairs.len() - limit);
    }
    pairs
}

/// The most recent readable pairs in chronological order. Broken lines are
/// skipped so one damaged record never hides the rest of the history.
pub fn recent(limit: usize) -> Vec<Pair> {
    read_recent_from(&path(), limit)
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

        let all = read_recent_from(&path, 10);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].from, "ghbdtn");
        assert_eq!(all[2].to, "ячсм");

        let last_two = read_recent_from(&path, 2);
        assert_eq!(last_two.len(), 2);
        assert_eq!(last_two[0].from, "rty");
        assert_eq!(last_two[1].from, "zxcv");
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
