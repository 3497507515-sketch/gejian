fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "list_apps",
            "rescan_apps",
            "launch_app",
            "get_app_status",
            "set_autostart",
            "hide_window",
            "save_layout",
            "update_settings",
        ]),
    ))
    .expect("failed to run tauri-build");
}
