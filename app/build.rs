fn main() {
    // Overwatt needs administrator rights on Windows so PresentMon can read
    // the graphics events used to measure FPS (the same reason MSI Afterburner
    // and HWiNFO ask for it). The app itself never changes any system setting.
    let windows = tauri_build::WindowsAttributes::new()
        .app_manifest(include_str!("windows-app-manifest.xml"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri-build");
}
