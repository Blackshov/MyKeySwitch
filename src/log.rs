use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Once;

static PANIC_HOOK: Once = Once::new();

pub fn dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MyKeySwitch")
        .join("logs")
}

pub fn log_path() -> PathBuf {
    dir().join("MyKeySwitch.log")
}

pub fn init() {
    let _ = std::fs::create_dir_all(dir());
    if let Ok(meta) = std::fs::metadata(log_path()) {
        if meta.len() > 1_000_000 {
            let _ = std::fs::rename(log_path(), dir().join("MyKeySwitch.old.log"));
        }
    }
    PANIC_HOOK.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            error(&format!(
                "panic: {info}\n{}",
                std::backtrace::Backtrace::force_capture()
            ));
        }));
    });
    info("---- MyKeySwitch start ----");
}

fn append(level: &str, message: &str) {
    let _ = std::fs::create_dir_all(dir());
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(file, "[{timestamp}] [{level}] {message}");
    }
}

pub fn info(message: &str) {
    append("INFO", message);
}

pub fn error(message: &str) {
    append("ERROR", message);
}
