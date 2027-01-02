fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-changed=frontend");
    println!("cargo:rerun-if-changed=build.rs");

    // tauri-build генерирует ACL/возможности, сохраняет global API скрипты
    // (window.__TAURI__) и на Windows компилирует ресурсы: иконку, манифест
    // и версию приложения.
    let windows = tauri_build::WindowsAttributes::new()
        .window_icon_path("assets/app.ico")
        .app_manifest(include_str!("assets/app.manifest"));

    let attributes = tauri_build::Attributes::new().windows_attributes(windows);

    tauri_build::try_build(attributes).expect("не удалось выполнить tauri-build");
}
