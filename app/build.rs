fn main() {
    // Manifest włącza UTF-8 w starszych funkcjach Windowsa. Bez tego silnik mowy nie otworzyłby
    // modelu w katalogu użytkownika z polską literą w nazwie.
    let windows = tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)).expect("tauri-build");
}
