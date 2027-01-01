use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, EVENT_AUTOSTART_CHANGED, autostart, toggle_main_window};

pub const TRAY_ID: &str = "main-tray";
const MENU_TOGGLE_ID: &str = "toggle";
const MENU_AUTOSTART_ID: &str = "autostart";
const MENU_QUIT_ID: &str = "quit";

pub fn setup_tray(app: &AppHandle, initial_autostart: bool) -> Result<(), String> {
    let toggle_item = MenuItem::with_id(app, MENU_TOGGLE_ID, "显示/隐藏格间", true, None::<&str>)
        .map_err(|e| format!("创建托盘菜单项失败：{e}"))?;
    let autostart_item = CheckMenuItem::with_id(
        app,
        MENU_AUTOSTART_ID,
        "开机自启",
        true,
        initial_autostart,
        None::<&str>,
    )
    .map_err(|e| format!("创建开机自启托盘菜单项失败：{e}"))?;
    let separator =
        PredefinedMenuItem::separator(app).map_err(|e| format!("创建托盘分隔线失败：{e}"))?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT_ID, "退出", true, None::<&str>)
        .map_err(|e| format!("创建退出托盘菜单项失败：{e}"))?;

    let menu = Menu::with_items(
        app,
        &[&toggle_item, &autostart_item, &separator, &quit_item],
    )
    .map_err(|e| format!("构建托盘菜单失败：{e}"))?;

    if let Some(state) = app.try_state::<AppState>() {
        state.set_tray_autostart_item(autostart_item);
    }

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("格间 Gejian")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main_window(tray.app_handle());
            }
        })
        .on_menu_event(|app_handle, event| match event.id().as_ref() {
            MENU_TOGGLE_ID => toggle_main_window(app_handle),
            MENU_AUTOSTART_ID => handle_tray_autostart_toggle(app_handle),
            MENU_QUIT_ID => app_handle.exit(0),
            _ => {}
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder
        .build(app)
        .map_err(|e| format!("初始化系统托盘失败：{e}"))?;
    Ok(())
}

fn handle_tray_autostart_toggle(app: &AppHandle) {
    let current = autostart::query_and_reconcile_autostart(app).unwrap_or(false);
    let desired = !current;
    let op = autostart::set_autostart_with_legacy_cleanup(app, desired);

    #[cfg(debug_assertions)]
    if let Err(err) = &op {
        eprintln!("[tray] failed to toggle autostart to {desired}: {err}");
    }

    let actual = match op {
        Ok(val) => val,
        Err(_) => autostart::query_and_reconcile_autostart(app).unwrap_or(current),
    };
    if let Some(state) = app.try_state::<AppState>() {
        state.sync_tray_autostart(actual);
    }
    let _ = app.emit(EVENT_AUTOSTART_CHANGED, actual);
}
