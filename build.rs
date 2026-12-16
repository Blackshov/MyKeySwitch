use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/flags");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        other => panic!("MyKeySwitch: неподдерживаемая архитектура {other:?}"),
    };

    let rc = find_rc(arch).unwrap_or_else(|| {
        panic!(
            "MyKeySwitch: не найден rc.exe ({arch}). Установите Windows SDK \
             или задайте переменную окружения RC."
        )
    });

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let assets = manifest_dir.join("assets");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let resource = out_dir.join("app.res");

    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg("app.rc")
        .current_dir(&assets)
        .status()
        .unwrap_or_else(|error| {
            panic!(
                "MyKeySwitch: не удалось запустить {}: {error}",
                rc.display()
            )
        });
    if !status.success() {
        panic!("MyKeySwitch: rc.exe завершился с ошибкой: {status}");
    }

    println!("cargo:rustc-link-arg={}", resource.display());
}

fn find_rc(arch: &str) -> Option<PathBuf> {
    if let Ok(custom) = env::var("RC") {
        let path = PathBuf::from(custom);
        if path.is_file() {
            return Some(path);
        }
    }

    if let Ok(sdk_dir) = env::var("WindowsSdkDir") {
        let version = env::var("WindowsSDKVersion").unwrap_or_default();
        let candidates = [
            Path::new(&sdk_dir)
                .join("bin")
                .join(version.trim_end_matches('\\'))
                .join(arch)
                .join("rc.exe"),
            Path::new(&sdk_dir).join("bin").join(arch).join("rc.exe"),
        ];
        for candidate in candidates {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut roots = Vec::new();
    if let Ok(program_files) = env::var("ProgramFiles(x86)") {
        roots.push(PathBuf::from(program_files).join("Windows Kits/10/bin"));
    }
    if let Ok(program_files) = env::var("ProgramFiles") {
        roots.push(PathBuf::from(program_files).join("Windows Kits/10/bin"));
    }

    let mut best: Option<(Vec<u64>, PathBuf)> = None;
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(version) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !version.starts_with(|ch: char| ch.is_ascii_digit()) {
                continue;
            }
            let rc = path.join(arch).join("rc.exe");
            if !rc.is_file() {
                continue;
            }
            let parsed: Vec<u64> = version
                .split('.')
                .map(|part| part.parse::<u64>().unwrap_or(0))
                .collect();
            if best.as_ref().is_none_or(|(current, _)| parsed > *current) {
                best = Some((parsed, rc));
            }
        }
    }
    best.map(|(_, path)| path)
}
