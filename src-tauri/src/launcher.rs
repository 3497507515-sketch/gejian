use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

fn normalized_components(path: &Path) -> Vec<String> {
    path.components()
        .map(|comp| match comp {
            Component::Prefix(p) => p.as_os_str().to_string_lossy().to_lowercase(),
            Component::RootDir => "\\".to_string(),
            Component::CurDir => ".".to_string(),
            Component::ParentDir => "..".to_string(),
            Component::Normal(seg) => seg.to_string_lossy().to_lowercase(),
        })
        .collect()
}

/// 逐组件大小写不敏感判断 `canonical_path` 是否位于任一白名单根目录之下。
/// 逐组件比较可防止 `C:\Users\A\DesktopEvil` 绕过 `C:\Users\A\Desktop` 前缀检查。
pub fn is_path_within_roots(canonical_path: &Path, allowed_roots: &[PathBuf]) -> bool {
    let target_comps = normalized_components(canonical_path);
    for root in allowed_roots {
        let canonical_root = dunce::canonicalize(root).unwrap_or_else(|_| root.clone());
        let root_comps = normalized_components(&canonical_root);
        if !root_comps.is_empty()
            && target_comps.len() >= root_comps.len()
            && target_comps
                .iter()
                .zip(root_comps.iter())
                .all(|(a, b)| a == b)
        {
            return true;
        }
    }
    false
}

/// 按安全硬约束严格顺序校验待启动条目：
/// 1. `id` 必须在当前后端索引中存在；
/// 2. 规范化后的路径必须仍在四个白名单根目录之下；
/// 3. 目标文件存在（普通文件）且扩展名为 `.lnk`。
pub fn validate_launch_target(
    id: &str,
    entries: &HashMap<String, PathBuf>,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, String> {
    let stored_path = entries
        .get(id)
        .ok_or_else(|| "安全校验失败：未找到对应的应用编号，请重新扫描".to_string())?;

    let canonical_path = dunce::canonicalize(stored_path)
        .map_err(|_| "快捷方式文件已不存在或无法访问，请重新扫描".to_string())?;

    if !is_path_within_roots(&canonical_path, allowed_roots) {
        return Err("安全校验失败：快捷方式路径不在允许的白名单根目录内".to_string());
    }

    if !canonical_path.is_file() {
        return Err("安全校验失败：目标快捷方式不是有效文件".to_string());
    }

    let is_lnk = canonical_path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
    if !is_lnk {
        return Err("安全校验失败：仅允许启动 .lnk 快捷方式文件".to_string());
    }

    Ok(canonical_path)
}

/// 使用 Windows `ShellExecuteW` 启动已通过白名单校验的 `.lnk` 快捷方式。
/// 严禁传入前端参数或自定义协议。
pub fn launch_shortcut(canonical_lnk: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows_core::{HSTRING, PCWSTR, w};

        let file = HSTRING::from(canonical_lnk.as_os_str());
        let hinst = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &file,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        let code = hinst.0 as isize;
        if code > 32 {
            Ok(())
        } else {
            Err(format!("启动应用失败（ShellExecuteW 错误码：{code}）"))
        }
    }

    #[cfg(not(windows))]
    {
        let _ = canonical_lnk;
        Err("当前仅支持在 Windows 平台启动应用".to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "launchpad_rust_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn validate_rejects_unknown_id() {
        let entries = HashMap::new();
        let roots = vec![std::env::temp_dir()];
        let err = validate_launch_target("deadbeef00000000", &entries, &roots)
            .expect_err("unknown id must be rejected");
        assert!(err.contains("未找到"));
    }

    #[test]
    fn validate_rejects_path_outside_allowed_roots() {
        let allowed = unique_temp_dir("allowed");
        let outside = unique_temp_dir("outside");
        let outside_lnk = outside.join("evil.lnk");
        fs::write(&outside_lnk, b"mock").expect("write mock lnk");

        let mut entries = HashMap::new();
        entries.insert("0123456789abcdef".to_string(), outside_lnk);

        let err =
            validate_launch_target("0123456789abcdef", &entries, std::slice::from_ref(&allowed))
                .expect_err("path outside whitelist roots must be rejected");
        assert!(err.contains("白名单根目录"));

        let _ = fs::remove_dir_all(&allowed);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn validate_rejects_sibling_prefix_spoof_directory() {
        let base = unique_temp_dir("prefix_spoof");
        let allowed = base.join("Desktop");
        let spoof = base.join("DesktopEvil");
        fs::create_dir_all(&allowed).expect("create allowed");
        fs::create_dir_all(&spoof).expect("create spoof");

        let spoof_lnk = spoof.join("app.lnk");
        fs::write(&spoof_lnk, b"mock").expect("write spoof lnk");

        let mut entries = HashMap::new();
        entries.insert("fedcba9876543210".to_string(), spoof_lnk);

        let err = validate_launch_target("fedcba9876543210", &entries, &[allowed])
            .expect_err("sibling directory with shared string prefix must be rejected");
        assert!(err.contains("白名单根目录"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn validate_rejects_non_lnk_file_even_inside_allowed_root() {
        let allowed = unique_temp_dir("non_lnk");
        let script = allowed.join("calc.bat");
        fs::write(&script, b"@echo hi").expect("write bat");

        let mut entries = HashMap::new();
        entries.insert("1234567890abcdef".to_string(), script);

        let err =
            validate_launch_target("1234567890abcdef", &entries, std::slice::from_ref(&allowed))
                .expect_err("non-.lnk file must be rejected");
        assert!(err.contains(".lnk"));

        let _ = fs::remove_dir_all(&allowed);
    }

    #[test]
    fn validate_accepts_valid_lnk_inside_allowed_root() {
        let allowed = unique_temp_dir("valid_lnk");
        let valid_lnk = allowed.join("demo.lnk");
        fs::write(&valid_lnk, b"mock").expect("write valid lnk");

        let mut entries = HashMap::new();
        entries.insert("abcdef0123456789".to_string(), valid_lnk.clone());

        let resolved =
            validate_launch_target("abcdef0123456789", &entries, std::slice::from_ref(&allowed))
                .expect("valid .lnk in allowed root should pass");
        assert_eq!(resolved, dunce::canonicalize(&valid_lnk).unwrap());

        let _ = fs::remove_dir_all(&allowed);
    }
}
