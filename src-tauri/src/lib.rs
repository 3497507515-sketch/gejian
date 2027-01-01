pub mod autostart;
pub mod icon;
pub mod launcher;
pub mod scanner;
pub mod storage;
pub mod tray;
pub mod window_ctrl;

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use scanner::{AppIndex, AppListResponse};
use serde::Serialize;
use storage::{LayoutData, LayoutItem, PartialSettings, SettingsData};
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub const AUTOSTART_ARG: &str = "--autostart";
pub const EVENT_WINDOW_SHOWN: &str = "gejian://shown";
pub const EVENT_HIDE_REQUESTED: &str = "gejian://hide-requested";
pub const EVENT_HOTKEY_TOGGLE: &str = "gejian://hotkey-toggle";
pub const EVENT_AUTOSTART_CHANGED: &str = "gejian://autostart-changed";

/// 判断进程启动参数中是否包含开机自启标记 `--autostart`（忽略 `argv[0]` 可执行路径）。
pub fn has_autostart_arg<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .skip(1)
        .any(|arg| arg.as_ref() == OsStr::new(AUTOSTART_ARG))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AppStatus {
    pub hotkey_registered: bool,
    pub hotkey: String,
    pub autostart_enabled: bool,
    pub background_effect: String,
    pub settings: SettingsData,
    pub settings_warnings: Vec<String>,
}

pub(crate) struct AppState {
    index: Mutex<Option<AppIndex>>,
    app_data_dir: Mutex<Option<PathBuf>>,
    settings: Mutex<SettingsData>,
    settings_warnings: Mutex<Vec<String>>,
    hotkey_registered: Mutex<bool>,
    background_effect: Mutex<String>,
    frontend_ready: AtomicBool,
    visibility_epoch: AtomicU64,
    tray_autostart_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            index: Mutex::new(None),
            app_data_dir: Mutex::new(None),
            settings: Mutex::new(SettingsData::default()),
            settings_warnings: Mutex::new(Vec::new()),
            hotkey_registered: Mutex::new(false),
            background_effect: Mutex::new(
                window_ctrl::BackgroundEffect::Fallback.as_str().to_string(),
            ),
            frontend_ready: AtomicBool::new(false),
            visibility_epoch: AtomicU64::new(0),
            tray_autostart_item: Mutex::new(None),
        }
    }

    fn set_runtime_config(
        &self,
        data_dir: PathBuf,
        settings: SettingsData,
        warnings: Vec<String>,
        registered: bool,
    ) {
        if let Ok(mut guard) = self.app_data_dir.lock() {
            *guard = Some(data_dir);
        }
        if let Ok(mut guard) = self.settings.lock() {
            *guard = settings;
        }
        if let Ok(mut guard) = self.settings_warnings.lock() {
            *guard = warnings;
        }
        if let Ok(mut guard) = self.hotkey_registered.lock() {
            *guard = registered;
        }
    }

    fn get_settings(&self) -> SettingsData {
        self.settings.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn set_settings(&self, next: SettingsData) {
        if let Ok(mut guard) = self.settings.lock() {
            *guard = next;
        }
    }

    fn get_settings_warnings(&self) -> Vec<String> {
        self.settings_warnings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn set_settings_warnings(&self, warnings: Vec<String>) {
        if let Ok(mut guard) = self.settings_warnings.lock() {
            *guard = warnings;
        }
    }

    fn push_settings_warning(&self, warning: String) {
        if let Ok(mut guard) = self.settings_warnings.lock()
            && !guard.contains(&warning)
        {
            guard.push(warning);
        }
    }

    fn is_hotkey_registered(&self) -> bool {
        self.hotkey_registered.lock().map(|g| *g).unwrap_or(false)
    }

    fn set_hotkey_registered(&self, registered: bool) {
        if let Ok(mut guard) = self.hotkey_registered.lock() {
            *guard = registered;
        }
    }

    fn set_background_effect(&self, effect: window_ctrl::BackgroundEffect) {
        if let Ok(mut guard) = self.background_effect.lock() {
            *guard = effect.as_str().to_string();
        }
    }

    fn get_background_effect(&self) -> String {
        self.background_effect
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| window_ctrl::BackgroundEffect::Fallback.as_str().to_string())
    }

    fn mark_frontend_ready(&self) {
        self.frontend_ready.store(true, Ordering::SeqCst);
    }

    fn is_frontend_ready(&self) -> bool {
        self.frontend_ready.load(Ordering::SeqCst)
    }

    fn next_visibility_epoch(&self) -> u64 {
        self.visibility_epoch
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    fn current_visibility_epoch(&self) -> u64 {
        self.visibility_epoch.load(Ordering::SeqCst)
    }

    fn get_data_dir(&self) -> Option<PathBuf> {
        self.app_data_dir.lock().ok().and_then(|g| g.clone())
    }

    pub(crate) fn set_tray_autostart_item(&self, item: CheckMenuItem<tauri::Wry>) {
        if let Ok(mut guard) = self.tray_autostart_item.lock() {
            *guard = Some(item);
        }
    }

    pub(crate) fn sync_tray_autostart(&self, checked: bool) {
        if let Ok(guard) = self.tray_autostart_item.lock()
            && let Some(item) = guard.as_ref()
        {
            let _ = item.set_checked(checked);
        }
    }
}

pub(crate) fn show_and_focus_main_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.next_visibility_epoch();

    if let Some(window) = app.get_webview_window("main") {
        let _rect = window_ctrl::position_window_to_cursor_monitor(&window);
        #[cfg(debug_assertions)]
        if let Some(r) = _rect {
            eprintln!(
                "[window] positioned to cursor monitor: left={}, top={}, {}x{}",
                r.left, r.top, r.width, r.height
            );
        }
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit(EVENT_WINDOW_SHOWN, ());
    }
}

pub(crate) fn hide_main_window(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    state.next_visibility_epoch();

    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "未找到主窗口".to_string())?;
    window.hide().map_err(|e| format!("隐藏主窗口失败：{e}"))
}

pub(crate) fn request_animated_hide_main_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    let hide_epoch = state.next_visibility_epoch();

    let _ = app.emit(EVENT_HIDE_REQUESTED, ());

    // 兜底定时器：若前端未及时调用 hide_window（如尚未完成首屏挂载），320ms 后强制隐藏；
    // 若期间触发了重新呼出或前端已完成隐藏，epoch 已递增则自动忽略。
    let app_clone = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(320));
        let st = app_clone.state::<AppState>();
        if st.current_visibility_epoch() == hide_epoch
            && let Some(window) = app_clone.get_webview_window("main")
        {
            let _ = window.hide();
        }
    });
}

pub(crate) fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        let minimized = window.is_minimized().unwrap_or(false);
        if visible && !minimized {
            request_animated_hide_main_window(app);
        } else {
            show_and_focus_main_window(app);
        }
    }
}

/// 全局快捷键按下时的响应：
/// - 窗口隐藏时直接定位并全屏呼出；
/// - 窗口已显示且前端已就绪时发送 `launchpad://hotkey-toggle` 交由前端决定是否隐藏，
///   以便设置界面处于「录制快捷键」状态时安全屏蔽隐藏。
fn handle_global_hotkey_pressed(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        let minimized = window.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let state = app.state::<AppState>();
            if state.is_frontend_ready() {
                let _ = app.emit(EVENT_HOTKEY_TOGGLE, ());
            } else {
                let _ = hide_main_window(app);
            }
        } else {
            show_and_focus_main_window(app);
        }
    }
}

fn register_global_hotkey(app: &AppHandle, hotkey_str: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(hotkey_str, |app_handle, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                handle_global_hotkey_pressed(app_handle);
            }
        })
        .map_err(|err| format!("快捷键「{hotkey_str}」注册失败，可能已被其他软件占用：{err}"))
}

fn build_app_status(app: &AppHandle, state: &AppState) -> Result<AppStatus, String> {
    let settings = state.get_settings();
    let hotkey_registered = state.is_hotkey_registered();
    let autostart_enabled = autostart::query_and_reconcile_autostart(app)?;

    state.sync_tray_autostart(autostart_enabled);

    Ok(AppStatus {
        hotkey_registered,
        hotkey: settings.hotkey.clone(),
        autostart_enabled,
        background_effect: state.get_background_effect(),
        settings,
        settings_warnings: state.get_settings_warnings(),
    })
}

fn scan_and_apply_layout(data_dir: Option<PathBuf>) -> Result<AppIndex, String> {
    let mut scanned = scanner::scan_all_apps()?;

    if let Some(dir) = data_dir {
        let (saved_layout, needs_write) = storage::load_layout_for_scan(&dir);
        let (ordered_apps, visible_items, persisted_items) =
            storage::apply_layout_to_scan(scanned.apps, &saved_layout.items);
        scanned.apps = ordered_apps;
        scanned.layout = visible_items;

        let updated = LayoutData {
            schema_version: storage::LAYOUT_SCHEMA_VERSION,
            items: persisted_items,
        };
        if (needs_write || updated != saved_layout)
            && let Err(err) = storage::save_layout(&dir, &updated)
        {
            #[cfg(debug_assertions)]
            eprintln!("[storage] failed to save layout.json: {err}");
            let _ = err;
        }
    } else {
        scanned.layout = scanned
            .apps
            .iter()
            .map(|app| LayoutItem::App { id: app.id.clone() })
            .collect();
    }

    Ok(scanned)
}

/// 获取应用列表与扫描统计；首次调用时触发一次扫描、按 layout.json 排序并缓存于后端状态中。
#[tauri::command]
async fn list_apps(state: tauri::State<'_, AppState>) -> Result<AppListResponse, String> {
    {
        let guard = state
            .index
            .lock()
            .map_err(|_| "后端应用索引状态锁定失败".to_string())?;
        if let Some(index) = guard.as_ref() {
            return Ok(index.to_response());
        }
    }

    let data_dir = state.get_data_dir();
    let scanned = tauri::async_runtime::spawn_blocking(move || scan_and_apply_layout(data_dir))
        .await
        .map_err(|err| format!("后台扫描任务异常中断：{err}"))??;

    #[cfg(debug_assertions)]
    eprintln!(
        "[scan] total={}, skipped={}, deduplicated={}, filtered={}, icon_extracted={}, icon_fallback={}",
        scanned.stats.total,
        scanned.stats.skipped,
        scanned.stats.deduplicated,
        scanned.stats.filtered,
        scanned.stats.icon_extracted,
        scanned.stats.icon_fallback
    );

    let response = scanned.to_response();
    let mut guard = state
        .index
        .lock()
        .map_err(|_| "后端应用索引状态锁定失败".to_string())?;
    *guard = Some(scanned);
    Ok(response)
}

/// 强制重新扫描四个白名单目录、按 layout.json 排序并写回最新顺序。
#[tauri::command]
async fn rescan_apps(state: tauri::State<'_, AppState>) -> Result<AppListResponse, String> {
    let data_dir = state.get_data_dir();
    let scanned = tauri::async_runtime::spawn_blocking(move || scan_and_apply_layout(data_dir))
        .await
        .map_err(|err| format!("后台重新扫描任务异常中断：{err}"))??;

    #[cfg(debug_assertions)]
    eprintln!(
        "[rescan] total={}, skipped={}, deduplicated={}, filtered={}, icon_extracted={}, icon_fallback={}",
        scanned.stats.total,
        scanned.stats.skipped,
        scanned.stats.deduplicated,
        scanned.stats.filtered,
        scanned.stats.icon_extracted,
        scanned.stats.icon_fallback
    );

    let response = scanned.to_response();
    let mut guard = state
        .index
        .lock()
        .map_err(|_| "后端应用索引状态锁定失败".to_string())?;
    *guard = Some(scanned);
    Ok(response)
}

/// 按后端下发的稳定编号 `id` 校验并启动对应快捷方式，不接受任何路径或参数。
#[tauri::command]
fn launch_app(id: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let target = {
        let guard = state
            .index
            .lock()
            .map_err(|_| "后端应用索引状态锁定失败".to_string())?;
        let index = guard
            .as_ref()
            .ok_or_else(|| "应用列表尚未初始化，请先扫描".to_string())?;
        launcher::validate_launch_target(&id, &index.entries, &index.roots)?
    };

    launcher::launch_shortcut(&target)
}

/// 查询当前全局快捷键注册状态、开机自启实际状态、背景效果与完整设置。
#[tauri::command]
fn get_app_status(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<AppStatus, String> {
    state.mark_frontend_ready();
    build_app_status(&app, &state)
}

/// 逐字段校验并原子更新设置：
/// - 改快捷键时先尝试注册新快捷键，成功并原子落盘后才注销旧快捷键；失败则完整保持旧快捷键与旧设置；
/// - 改背景效果时立即应用到主窗口（不支持时自动降级并上报）。
#[tauri::command]
fn update_settings(
    partial: PartialSettings,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<AppStatus, String> {
    state.mark_frontend_ready();
    let data_dir = state
        .get_data_dir()
        .ok_or_else(|| "应用数据目录尚未初始化".to_string())?;

    let current = state.get_settings();
    let old_hotkey_registered = state.is_hotkey_registered();
    let next = storage::apply_partial_settings(&current, &partial)?;

    let hotkey_changed = next.hotkey != current.hotkey;
    let needs_hotkey_register =
        hotkey_changed || (partial.hotkey.is_some() && !old_hotkey_registered);

    if needs_hotkey_register {
        // 先注册新快捷键，失败直接返回错误，绝不注销旧快捷键也不修改磁盘文件
        register_global_hotkey(&app, &next.hotkey)?;
    }

    if let Err(err) = storage::save_settings(&data_dir, &next) {
        // 落盘失败时回滚刚才新注册的快捷键，确保运行时状态与磁盘一致
        if needs_hotkey_register {
            let _ = app.global_shortcut().unregister(next.hotkey.as_str());
        }
        return Err(err);
    }

    if needs_hotkey_register && old_hotkey_registered && hotkey_changed {
        let _ = app.global_shortcut().unregister(current.hotkey.as_str());
    }

    state.set_settings(next.clone());
    if needs_hotkey_register {
        state.set_hotkey_registered(true);
    }

    let mut warnings = Vec::new();
    if partial.background_effect.is_some()
        && let Some(window) = app.get_webview_window("main")
    {
        let desired = window_ctrl::BackgroundEffect::from_setting(&next.background_effect)
            .unwrap_or(window_ctrl::BackgroundEffect::Acrylic);
        let (actual, bg_warn) = window_ctrl::apply_window_background(&window, desired);
        #[cfg(debug_assertions)]
        eprintln!(
            "[window] background effect switched: desired={}, actual={}",
            desired.as_str(),
            actual.as_str()
        );
        state.set_background_effect(actual);
        if let Some(w) = bg_warn {
            warnings.push(w);
        }
    }
    state.set_settings_warnings(warnings);

    build_app_status(&app, &state)
}

/// 切换开机自启状态（只接受布尔值，兼容清理旧名称残留），返回注册表实际状态并同步托盘菜单勾选状态。
#[tauri::command]
fn set_autostart(
    enabled: bool,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    let result = autostart::set_autostart_with_legacy_cleanup(&app, enabled);
    let actual = match &result {
        Ok(val) => *val,
        Err(_) => autostart::query_and_reconcile_autostart(&app).unwrap_or(!enabled),
    };
    state.sync_tray_autostart(actual);

    result?;

    let _ = app.emit(EVENT_AUTOSTART_CHANGED, actual);
    Ok(actual)
}

/// 隐藏主窗口到系统托盘（供前端在搜索框为空时按 Esc 调用）。
#[tauri::command]
fn hide_window(app: AppHandle) -> Result<(), String> {
    hide_main_window(&app)
}

/// 校验并原子保存 v2 完整布局（支持顶层应用与一级文件夹，拒绝嵌套/空文件夹/缺重/非法名称）。
#[tauri::command]
fn save_layout(items: Vec<LayoutItem>, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let data_dir = state
        .get_data_dir()
        .ok_or_else(|| "应用数据目录尚未初始化".to_string())?;

    let mut guard = state
        .index
        .lock()
        .map_err(|_| "后端应用索引状态锁定失败".to_string())?;
    let index = guard
        .as_mut()
        .ok_or_else(|| "应用列表尚未初始化，请先扫描".to_string())?;

    let (clean_visible, _) = storage::validate_and_save_layout(&data_dir, &items, &index.entries)?;

    let (reordered_apps, visible_items, _) =
        storage::apply_layout_to_scan(std::mem::take(&mut index.apps), &clean_visible);
    index.apps = reordered_apps;
    index.layout = visible_items;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // 单实例插件必须第一个注册：二次手动启动时唤起并聚焦已存在窗口（忽略重复 --autostart）
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if !has_autostart_arg(&argv) {
                #[cfg(debug_assertions)]
                eprintln!("[single-instance] second instance detected, showing main window");
                show_and_focus_main_window(app);
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name(autostart::AUTOSTART_APP_NAME)
                .arg(AUTOSTART_ARG)
                .build(),
        )
        .manage(AppState::new())
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                // 点击关闭按钮仅隐藏到托盘，真正退出走托盘「退出」菜单
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            let handle = app.handle();
            let data_dir = handle
                .path()
                .app_data_dir()
                .map_err(|e| format!("获取应用数据目录失败：{e}"))?;

            // 若从旧标识符 com.launchpadrust.desktop 升级而来，先迁移旧 layout.json / settings.json（保留旧目录不删）
            let migration = storage::migrate_legacy_app_data_if_needed(&data_dir);
            #[cfg(debug_assertions)]
            if !migration.migrated_files.is_empty() {
                eprintln!(
                    "[storage] migrated legacy app data files: {:?}",
                    migration.migrated_files
                );
            }
            let _ = migration;

            // 从 settings.json 读取设置（v1 自动迁移到 v2 并留 .bak，非法单字段回退默认并记录告警）
            let loaded = storage::load_or_init_settings_with_report(&data_dir);
            let hotkey_str = loaded.settings.hotkey.clone();

            let hotkey_registered = match register_global_hotkey(handle, &hotkey_str) {
                Ok(()) => {
                    #[cfg(debug_assertions)]
                    eprintln!("[hotkey] registered `{hotkey_str}` successfully");
                    true
                }
                Err(err) => {
                    #[cfg(debug_assertions)]
                    eprintln!("[hotkey] failed to register `{hotkey_str}`: {err}");
                    let _ = err;
                    false
                }
            };

            let state = handle.state::<AppState>();
            let desired_bg =
                window_ctrl::BackgroundEffect::from_setting(&loaded.settings.background_effect)
                    .unwrap_or(window_ctrl::BackgroundEffect::Acrylic);
            state.set_runtime_config(
                data_dir,
                loaded.settings,
                loaded.warnings,
                hotkey_registered,
            );

            if let Some(window) = handle.get_webview_window("main") {
                let (actual_effect, bg_warning) =
                    window_ctrl::apply_window_background(&window, desired_bg);
                #[cfg(debug_assertions)]
                eprintln!(
                    "[window] background effect applied: desired={}, actual={}",
                    desired_bg.as_str(),
                    actual_effect.as_str()
                );
                state.set_background_effect(actual_effect);
                if let Some(warn) = bg_warning {
                    state.push_settings_warning(warn);
                }
            }

            let autostart_enabled =
                autostart::query_and_reconcile_autostart(handle).unwrap_or(false);
            tray::setup_tray(handle, autostart_enabled)?;

            // 手动启动直接显示全屏窗口；仅带 --autostart 参数开机自启时静默驻留托盘
            let launched_by_autostart = has_autostart_arg(std::env::args_os());
            #[cfg(debug_assertions)]
            eprintln!("[startup] launched_by_autostart={launched_by_autostart}");
            if !launched_by_autostart {
                show_and_focus_main_window(handle);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_apps,
            rescan_apps,
            launch_app,
            get_app_status,
            set_autostart,
            hide_window,
            save_layout,
            update_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_global_shortcut::Shortcut;

    #[test]
    fn default_hotkey_string_parses_successfully() {
        let parsed: Result<Shortcut, _> = storage::DEFAULT_HOTKEY.parse();
        assert!(
            parsed.is_ok(),
            "默认快捷键 `{}` 必须能被 global-shortcut 正常解析",
            storage::DEFAULT_HOTKEY
        );
    }

    #[test]
    fn has_autostart_arg_detects_flag_and_ignores_exe_name() {
        assert!(!has_autostart_arg(["gejian.exe"]));
        assert!(!has_autostart_arg(["--autostart"]));
        assert!(has_autostart_arg(["gejian.exe", "--autostart"]));
        assert!(has_autostart_arg([
            "D:\\app\\gejian.exe",
            "--foo",
            "--autostart"
        ]));
        assert!(!has_autostart_arg(["gejian.exe", "--autostart=1"]));
    }
}
