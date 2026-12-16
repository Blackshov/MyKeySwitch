//! Local correction history. Only the pair "before -> after" is stored, one
//! JSON object per line. The file never leaves this computer.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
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

fn count_lines(path: &PathBuf) -> usize {
    let Ok(file) = fs::File::open(path) else {
        return 0;
    };
    BufReader::new(file)
        .lines()
        .filter(|line| line.as_ref().is_ok_and(|line| !line.trim().is_empty()))
        .count()
}

fn trim(path: &PathBuf, limit: usize) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_serializes_as_only_from_and_to() {
        let entry = Pair {
            from: "ghbdtn".to_string(),
            to: "привет".to_string(),
        };
        let text = serde_json::to_string(&entry).expect("json");
        assert_eq!(text, r#"{"from":"ghbdtn","to":"привет"}"#);
    }
}
