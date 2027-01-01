use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

pub const AUTOSTART_APP_NAME: &str = "gejian";
pub const LEGACY_AUTOSTART_APP_NAME: &str = "launchpad-rust";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyAutostartAction {
    /// 未检测到旧残留项，无需迁移。
    None,
    /// 检测到旧残留项且新项未开启：清理旧项并按新名称重写自启。
    MigrateToNewName,
    /// 检测到旧残留项且新项已开启：仅清理旧项避免双份自启。
    RemoveLegacyOnly,
}

/// 决定旧名称开机自启残留项的兼容处理动作。
pub fn decide_legacy_autostart_action(
    had_legacy: bool,
    new_enabled: bool,
) -> LegacyAutostartAction {
    if !had_legacy {
        LegacyAutostartAction::None
    } else if new_enabled {
        LegacyAutostartAction::RemoveLegacyOnly
    } else {
        LegacyAutostartAction::MigrateToNewName
    }
}

/// 状态查询并兼容迁移旧名称（`launchpad-rust`）残留：
/// 若检测到旧名称注册表自启项，先清理旧项；若新名称 `gejian` 尚未启用则自动按新名称重写，避免双份自启。
pub fn query_and_reconcile_autostart(app: &AppHandle) -> Result<bool, String> {
    let had_legacy = cleanup_legacy_autostart_entries();
    let manager = app.autolaunch();
    let currently_enabled = manager
        .is_enabled()
        .map_err(|e| format!("读取开机自启状态失败：{e}"))?;

    if decide_legacy_autostart_action(had_legacy, currently_enabled)
        == LegacyAutostartAction::MigrateToNewName
    {
        #[cfg(debug_assertions)]
        eprintln!(
            "[autostart] migrating legacy `{LEGACY_AUTOSTART_APP_NAME}` entry to `{AUTOSTART_APP_NAME}`"
        );
        if let Err(err) = manager.enable() {
            #[cfg(debug_assertions)]
            eprintln!("[autostart] failed to rewrite migrated entry: {err}");
            let _ = err;
        }
        return manager
            .is_enabled()
            .map_err(|e| format!("读取开机自启状态失败：{e}"));
    }

    Ok(currently_enabled)
}

/// 启用或禁用开机自启，始终先清理旧名称残留项以避免双份自启或卸载/关闭不彻底。
pub fn set_autostart_with_legacy_cleanup(app: &AppHandle, enabled: bool) -> Result<bool, String> {
    let _ = cleanup_legacy_autostart_entries();
    let manager = app.autolaunch();
    let op = if enabled {
        manager
            .enable()
            .map_err(|e| format!("启用开机自启失败：{e}"))
    } else {
        manager
            .disable()
            .map_err(|e| format!("关闭开机自启失败：{e}"))
    };

    let actual = manager.is_enabled().unwrap_or(!enabled);
    op?;
    Ok(actual)
}

/// 清理 Windows 注册表 HKCU / HKLM 中遗留的旧自启名称 `launchpad-rust`（返回是否曾存在旧 Run 项）。
pub fn cleanup_legacy_autostart_entries() -> bool {
    #[cfg(windows)]
    {
        win_reg::cleanup_legacy_entries(LEGACY_AUTOSTART_APP_NAME)
    }

    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
mod win_reg {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, RegCloseKey,
        RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows_core::HSTRING;

    const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const STARTUP_APPROVED_SUBKEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    struct OwnedHkey(HKEY);

    impl Drop for OwnedHkey {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = RegCloseKey(self.0);
                }
            }
        }
    }

    fn value_exists(root: HKEY, subkey: &str, value_name: &str) -> bool {
        let subkey_w = HSTRING::from(subkey);
        let value_w = HSTRING::from(value_name);
        let mut hkey = HKEY::default();
        let open_status =
            unsafe { RegOpenKeyExW(root, &subkey_w, Some(0), KEY_QUERY_VALUE, &mut hkey) };
        if open_status != ERROR_SUCCESS {
            return false;
        }
        let _guard = OwnedHkey(hkey);
        let query_status = unsafe { RegQueryValueExW(hkey, &value_w, None, None, None, None) };
        query_status == ERROR_SUCCESS
    }

    fn delete_value(root: HKEY, subkey: &str, value_name: &str) -> bool {
        let subkey_w = HSTRING::from(subkey);
        let value_w = HSTRING::from(value_name);
        let mut hkey = HKEY::default();
        let open_status =
            unsafe { RegOpenKeyExW(root, &subkey_w, Some(0), KEY_SET_VALUE, &mut hkey) };
        if open_status != ERROR_SUCCESS {
            return false;
        }
        let _guard = OwnedHkey(hkey);
        let del_status = unsafe { RegDeleteValueW(hkey, &value_w) };
        del_status == ERROR_SUCCESS
    }

    pub fn cleanup_legacy_entries(legacy_name: &str) -> bool {
        let mut had_legacy_run = false;
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            if value_exists(root, RUN_SUBKEY, legacy_name) {
                had_legacy_run = true;
                let _ = delete_value(root, RUN_SUBKEY, legacy_name);
            }
            if value_exists(root, STARTUP_APPROVED_SUBKEY, legacy_name) {
                let _ = delete_value(root, STARTUP_APPROVED_SUBKEY, legacy_name);
            }
        }
        had_legacy_run
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_autostart_decision_covers_all_migration_cases() {
        assert_eq!(
            decide_legacy_autostart_action(false, false),
            LegacyAutostartAction::None
        );
        assert_eq!(
            decide_legacy_autostart_action(false, true),
            LegacyAutostartAction::None
        );
        assert_eq!(
            decide_legacy_autostart_action(true, false),
            LegacyAutostartAction::MigrateToNewName
        );
        assert_eq!(
            decide_legacy_autostart_action(true, true),
            LegacyAutostartAction::RemoveLegacyOnly
        );
    }
}
