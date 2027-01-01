use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri_plugin_global_shortcut::Shortcut;

use crate::scanner::AppItem;

pub const LAYOUT_SCHEMA_VERSION: u32 = 2;
pub const LAYOUT_V1_SCHEMA_VERSION: u32 = 1;
pub const SETTINGS_SCHEMA_VERSION: u32 = 2;
pub const SETTINGS_V1_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_HOTKEY: &str = "ctrl+shift+space";
pub const DEFAULT_ICON_SIZE: u32 = 96;
pub const ALLOWED_ICON_SIZES: [u32; 4] = [64, 80, 96, 112];
pub const DEFAULT_BACKGROUND_EFFECT: &str = "acrylic";
pub const ALLOWED_BACKGROUND_EFFECTS: [&str; 3] = ["acrylic", "mica", "fallback"];
pub const DEFAULT_HIDE_ON_LAUNCH: bool = true;
pub const MAX_HOTKEY_CHARS: usize = 64;
pub const LAYOUT_FILENAME: &str = "layout.json";
pub const SETTINGS_FILENAME: &str = "settings.json";
pub const LEGACY_APP_IDENTIFIER: &str = "com.launchpadrust.desktop";
pub const FOLDER_ID_PREFIX: &str = "folder-";
pub const MAX_FOLDER_NAME_CHARS: usize = 30;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyMigrationReport {
    pub migrated_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LayoutItem {
    App {
        id: String,
    },
    Folder {
        id: String,
        name: String,
        children: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LayoutData {
    pub schema_version: u32,
    pub items: Vec<LayoutItem>,
}

impl Default for LayoutData {
    fn default() -> Self {
        Self {
            schema_version: LAYOUT_SCHEMA_VERSION,
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct LayoutDataV1 {
    schema_version: u32,
    order: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SettingsData {
    pub schema_version: u32,
    pub hotkey: String,
    pub icon_size: u32,
    pub background_effect: String,
    pub hide_on_launch: bool,
}

impl Default for SettingsData {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            hotkey: DEFAULT_HOTKEY.to_string(),
            icon_size: DEFAULT_ICON_SIZE,
            background_effect: DEFAULT_BACKGROUND_EFFECT.to_string(),
            hide_on_launch: DEFAULT_HIDE_ON_LAUNCH,
        }
    }
}

/// 前端 `update_settings` 允许提交的设置子集；拒绝任何未知字段。
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PartialSettings {
    pub hotkey: Option<String>,
    pub icon_size: Option<u32>,
    pub background_effect: Option<String>,
    pub hide_on_launch: Option<bool>,
}

/// 加载设置文件的结果：保留所有合法字段，非法字段单独回退默认值并通过 `warnings` 上报。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsLoadResult {
    pub settings: SettingsData,
    pub warnings: Vec<String>,
}

pub fn layout_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(LAYOUT_FILENAME)
}

pub fn settings_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(SETTINGS_FILENAME)
}

fn copy_file_atomically(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目标数据目录失败：{e}"))?;
    }
    let bytes = fs::read(src).map_err(|e| format!("读取旧数据文件失败：{e}"))?;
    let tmp = temp_path(dst, "migrate");
    if let Err(err) = write_bytes_synced(&tmp, &bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp, dst) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("原子落盘迁移文件失败：{err}"));
    }
    Ok(())
}

/// 当新数据目录缺失 `layout.json` 或 `settings.json`、而旧目录存在对应文件时，
/// 原子复制迁移至新目录；旧目录及其中所有文件保持原样不删除，新目录已有文件不覆写。
pub fn migrate_legacy_data_dir(new_dir: &Path, legacy_dir: &Path) -> LegacyMigrationReport {
    let mut report = LegacyMigrationReport::default();
    if new_dir == legacy_dir || !legacy_dir.is_dir() {
        return report;
    }

    let pairs = [
        (LAYOUT_FILENAME, "layout.json.bak"),
        (SETTINGS_FILENAME, "settings.json.bak"),
    ];

    for (main_name, bak_name) in pairs {
        let dst = new_dir.join(main_name);
        let src = legacy_dir.join(main_name);
        if !dst.exists() && src.is_file() {
            if copy_file_atomically(&src, &dst).is_ok() {
                report.migrated_files.push(main_name.to_string());
            }
            let dst_bak = new_dir.join(bak_name);
            let src_bak = legacy_dir.join(bak_name);
            if !dst_bak.exists() && src_bak.is_file() {
                let _ = copy_file_atomically(&src_bak, &dst_bak);
            }
        }
    }

    report
}

/// 根据新应用数据目录推导旧标识符目录（同级 `com.launchpadrust.desktop`）并执行迁移。
pub fn migrate_legacy_app_data_if_needed(new_app_data_dir: &Path) -> LegacyMigrationReport {
    let Some(parent) = new_app_data_dir.parent() else {
        return LegacyMigrationReport::default();
    };
    let legacy_dir = parent.join(LEGACY_APP_IDENTIFIER);
    migrate_legacy_data_dir(new_app_data_dir, &legacy_dir)
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data.json".to_string());
    path.with_file_name(format!("{name}.bak"))
}

fn temp_path(path: &Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data.json".to_string());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    path.with_file_name(format!("{name}.{suffix}.{}.{nanos}", std::process::id()))
}

fn quarantine_corrupt_file(path: &Path) {
    if !path.exists() {
        return;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data.json".to_string());
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut candidate = path.with_file_name(format!("{name}.corrupt.{secs}"));
    let mut seq = 1u32;
    while candidate.exists() {
        candidate = path.with_file_name(format!("{name}.corrupt.{secs}.{seq}"));
        seq = seq.saturating_add(1);
    }
    let _ = fs::rename(path, &candidate);
}

fn write_bytes_synced(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = File::create(target).map_err(|e| format!("创建临时文件失败：{e}"))?;
    file.write_all(bytes)
        .map_err(|e| format!("写入临时文件失败：{e}"))?;
    file.flush().map_err(|e| format!("刷新临时文件失败：{e}"))?;
    file.sync_all()
        .map_err(|e| format!("同步落盘临时文件失败：{e}"))?;
    Ok(())
}

/// 按架构约束执行原子写入：
/// 同目录临时文件 -> 写入 -> flush + sync_all -> 保留旧文件为 `.bak` -> 原子替换原文件。
pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败：{e}"))?;
    }

    let mut bytes =
        serde_json::to_vec_pretty(value).map_err(|e| format!("序列化 JSON 失败：{e}"))?;
    bytes.push(b'\n');

    // 1. 同目录写入并刷盘临时文件
    let tmp = temp_path(path, "tmp");
    if let Err(err) = write_bytes_synced(&tmp, &bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    // 2. 替换前将旧版原文件安全保留为 .bak（同样先写临时备份文件并 sync 再原子替换 .bak）
    if path.exists() {
        let bak = backup_path(path);
        let bak_tmp = temp_path(&bak, "tmp");
        let old_bytes = fs::read(path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("读取旧文件以生成备份失败：{e}")
        })?;
        if let Err(err) = write_bytes_synced(&bak_tmp, &old_bytes) {
            let _ = fs::remove_file(&bak_tmp);
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }
        if let Err(err) = fs::rename(&bak_tmp, &bak) {
            let _ = fs::remove_file(&bak_tmp);
            let _ = fs::remove_file(&tmp);
            return Err(format!("更新 .bak 备份失败：{err}"));
        }
    }

    // 3. 原子替换目标文件
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("原子替换目标文件失败：{err}"));
    }

    Ok(())
}

fn try_read_valid<T, F>(path: &Path, validate: &F) -> Option<T>
where
    T: DeserializeOwned,
    F: Fn(&T) -> bool,
{
    let raw = fs::read_to_string(path).ok()?;
    let parsed: T = serde_json::from_str(&raw).ok()?;
    if validate(&parsed) {
        Some(parsed)
    } else {
        None
    }
}

/// 读取 JSON 并在主文件缺失/损坏/schema 不符时按约束回退：
/// 1. 主文件有效 -> 直接返回；
/// 2. 主文件存在但损坏 -> 改名留档 `.corrupt.<时间戳>`，再尝试读取 `.bak`；
/// 3. `.bak` 存在但损坏 -> 同样改名留档 `.corrupt.<时间戳>`，最终返回默认值。
pub fn load_json_with_recovery<T, F>(path: &Path, validate: F, default_value: T) -> T
where
    T: DeserializeOwned,
    F: Fn(&T) -> bool,
{
    if path.exists() {
        if let Some(valid) = try_read_valid(path, &validate) {
            return valid;
        }
        quarantine_corrupt_file(path);
    }

    let bak = backup_path(path);
    if bak.exists() {
        if let Some(valid_bak) = try_read_valid(&bak, &validate) {
            return valid_bak;
        }
        quarantine_corrupt_file(&bak);
    }

    default_value
}

/// 校验文件夹编号格式：`folder-` 后接精确 16 位小写十六进制字符。
pub fn is_valid_folder_id(id: &str) -> bool {
    let Some(hex) = id.strip_prefix(FOLDER_ID_PREFIX) else {
        return false;
    };
    hex.len() == 16 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 校验文件夹名称：不得包含控制字符，去首尾空白后长度必须在 1..=30 字符之间。
pub fn validate_folder_name(raw: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err("文件夹名称不能包含控制字符".to_string());
    }
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count == 0 || count > MAX_FOLDER_NAME_CHARS {
        return Err(format!(
            "文件夹名称长度必须在 1 到 {MAX_FOLDER_NAME_CHARS} 个字符之间"
        ));
    }
    Ok(trimmed.to_string())
}

fn is_valid_persisted_v2_layout(layout: &LayoutData) -> bool {
    if layout.schema_version != LAYOUT_SCHEMA_VERSION {
        return false;
    }
    let mut folder_ids = HashSet::new();
    let mut app_ids = HashSet::new();
    for item in &layout.items {
        match item {
            LayoutItem::App { id } => {
                if id.is_empty() || id.starts_with(FOLDER_ID_PREFIX) || !app_ids.insert(id.as_str())
                {
                    return false;
                }
            }
            LayoutItem::Folder { id, name, children } => {
                if !is_valid_folder_id(id)
                    || !folder_ids.insert(id.as_str())
                    || validate_folder_name(name).is_err()
                    || children.is_empty()
                {
                    return false;
                }
                for child in children {
                    if child.is_empty()
                        || child.starts_with(FOLDER_ID_PREFIX)
                        || !app_ids.insert(child.as_str())
                    {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn try_parse_layout_v2_or_v1(path: &Path) -> Option<(LayoutData, bool)> {
    let raw = fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let version = val.get("schema_version")?.as_u64()? as u32;

    match version {
        LAYOUT_SCHEMA_VERSION => {
            let parsed: LayoutData = serde_json::from_value(val).ok()?;
            if is_valid_persisted_v2_layout(&parsed) {
                Some((parsed, false))
            } else {
                None
            }
        }
        LAYOUT_V1_SCHEMA_VERSION => {
            let v1: LayoutDataV1 = serde_json::from_value(val).ok()?;
            if v1.schema_version != LAYOUT_V1_SCHEMA_VERSION {
                return None;
            }
            let mut seen = HashSet::new();
            let mut items = Vec::with_capacity(v1.order.len());
            for id in v1.order {
                if !id.is_empty() && !id.starts_with(FOLDER_ID_PREFIX) && seen.insert(id.clone()) {
                    items.push(LayoutItem::App { id });
                }
            }
            Some((
                LayoutData {
                    schema_version: LAYOUT_SCHEMA_VERSION,
                    items,
                },
                true,
            ))
        }
        _ => None,
    }
}

/// 供扫描/保存流程内部读取布局（不立即写盘，避免双写覆盖 `.bak`）：
/// 返回 `(解析后的 v2 布局, 是否需要写盘)`；当原文件为 v1、主文件不存在或从 `.bak` 恢复时返回 `true`。
pub fn load_layout_for_scan(app_data_dir: &Path) -> (LayoutData, bool) {
    let path = layout_path(app_data_dir);

    if path.exists() {
        if let Some((layout, migrated_from_v1)) = try_parse_layout_v2_or_v1(&path) {
            return (layout, migrated_from_v1);
        }
        quarantine_corrupt_file(&path);
    }

    let bak = backup_path(&path);
    if bak.exists() {
        if let Some((layout, _migrated_from_v1)) = try_parse_layout_v2_or_v1(&bak) {
            return (layout, true);
        }
        quarantine_corrupt_file(&bak);
    }

    (LayoutData::default(), true)
}

/// 读取布局文件，自动支持 v1 -> v2 迁移：
/// - 若读到 v1 主文件，先通过 `atomic_write_json` 原子写回 v2（同时自动将原 v1 保留到 `layout.json.bak`）；
/// - 主文件损坏时先改名留档 `.corrupt.<时间戳>`，再尝试从 `.bak` 恢复（同样兼容 v1/v2）；
/// - 主文件与 `.bak` 均损坏时双留档并返回默认空 v2 布局。
pub fn load_layout(app_data_dir: &Path) -> LayoutData {
    let path = layout_path(app_data_dir);

    if path.exists() {
        if let Some((layout, migrated_from_v1)) = try_parse_layout_v2_or_v1(&path) {
            if migrated_from_v1 {
                // 原子写回 v2，atomic_write_json 会先将原 v1 文件安全备份为 layout.json.bak
                let _ = atomic_write_json(&path, &layout);
            }
            return layout;
        }
        quarantine_corrupt_file(&path);
    }

    let bak = backup_path(&path);
    if bak.exists() {
        if let Some((layout, migrated_from_v1)) = try_parse_layout_v2_or_v1(&bak) {
            if migrated_from_v1 {
                let _ = atomic_write_json(&path, &layout);
            }
            return layout;
        }
        quarantine_corrupt_file(&bak);
    }

    LayoutData::default()
}

pub fn save_layout(app_data_dir: &Path, layout: &LayoutData) -> Result<(), String> {
    let path = layout_path(app_data_dir);
    atomic_write_json(&path, layout)
}

/// 校验并规范化全局快捷键字符串：
/// - 禁止控制字符与超长输入；
/// - 必须包含至少一个修饰键（Ctrl / Alt / Shift / Super）和一个有效主键；
/// - 必须能被 `tauri-plugin-global-shortcut` 正常解析。
pub fn validate_hotkey_string(raw: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err("快捷键格式无效：不能包含控制字符".to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_HOTKEY_CHARS {
        return Err("快捷键格式无效：不能为空或过长".to_string());
    }

    let parts: Vec<String> = trimmed
        .split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return Err("快捷键必须包含修饰键与主键（例如 ctrl+shift+space）".to_string());
    }

    let normalized = parts.join("+");
    let parsed = Shortcut::from_str(&normalized)
        .map_err(|_| format!("快捷键「{normalized}」无法解析，请更换其他组合"))?;

    if parsed.mods.is_empty() {
        return Err("快捷键必须包含至少一个修饰键（Ctrl / Alt / Shift）".to_string());
    }

    Ok(normalized)
}

/// 校验图标大小档位（仅允许 64 / 80 / 96 / 112 四档）。
pub fn validate_icon_size(size: u32) -> Result<u32, String> {
    if ALLOWED_ICON_SIZES.contains(&size) {
        Ok(size)
    } else {
        Err(format!(
            "图标大小档位无效（仅支持 64 / 80 / 96 / 112，收到 {size}）"
        ))
    }
}

/// 校验背景效果（仅允许 acrylic / mica / fallback 三值）。
pub fn validate_background_effect(raw: &str) -> Result<String, String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if ALLOWED_BACKGROUND_EFFECTS.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(format!(
            "背景效果无效（仅支持 acrylic / mica / fallback，收到「{raw}」）"
        ))
    }
}

/// 逐字段校验并合并前端提交的设置子集；任一字段不合法立即返回错误。
pub fn apply_partial_settings(
    current: &SettingsData,
    partial: &PartialSettings,
) -> Result<SettingsData, String> {
    let mut next = current.clone();
    next.schema_version = SETTINGS_SCHEMA_VERSION;

    if let Some(ref raw_hotkey) = partial.hotkey {
        next.hotkey = validate_hotkey_string(raw_hotkey)?;
    }
    if let Some(size) = partial.icon_size {
        next.icon_size = validate_icon_size(size)?;
    }
    if let Some(ref raw_effect) = partial.background_effect {
        next.background_effect = validate_background_effect(raw_effect)?;
    }
    if let Some(hide) = partial.hide_on_launch {
        next.hide_on_launch = hide;
    }

    Ok(next)
}

/// 解析 `settings.json`（兼容 v1 自动迁移到 v2）：
/// - 顶层不是 JSON 对象或 `schema_version` 不是 1/2 -> 返回 `None`（视作损坏文件留档）；
/// - 单个字段非法时仅回退该字段为默认值，并记录告警，绝不作废其余合法设置。
fn try_parse_settings_v2_or_v1(path: &Path) -> Option<(SettingsData, bool, Vec<String>)> {
    let raw = fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let obj = val.as_object()?;
    let version = obj.get("schema_version")?.as_u64()? as u32;
    if version != SETTINGS_SCHEMA_VERSION && version != SETTINGS_V1_SCHEMA_VERSION {
        return None;
    }

    let is_v1 = version == SETTINGS_V1_SCHEMA_VERSION;
    let defaults = SettingsData::default();
    let mut warnings = Vec::new();
    let mut needs_write = is_v1;

    // 1. hotkey
    let hotkey = match obj.get("hotkey").and_then(Value::as_str) {
        Some(raw_hk) => match validate_hotkey_string(raw_hk) {
            Ok(clean) => {
                if clean != raw_hk {
                    needs_write = true;
                }
                clean
            }
            Err(_) => {
                warnings.push(format!(
                    "设置中的快捷键「{raw_hk}」无效，已回退为默认值 {}",
                    defaults.hotkey
                ));
                needs_write = true;
                defaults.hotkey.clone()
            }
        },
        None => {
            warnings.push(format!(
                "设置中缺少有效快捷键字段，已回退为默认值 {}",
                defaults.hotkey
            ));
            needs_write = true;
            defaults.hotkey.clone()
        }
    };

    // 2. icon_size（v1 缺失时静默补默认值）
    let icon_size = match obj.get("icon_size") {
        None if is_v1 => defaults.icon_size,
        Some(v) => match v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .and_then(|n| validate_icon_size(n).ok())
        {
            Some(valid) => valid,
            None => {
                warnings.push(format!(
                    "设置中的图标大小无效，已回退为默认值 {}",
                    defaults.icon_size
                ));
                needs_write = true;
                defaults.icon_size
            }
        },
        None => {
            warnings.push(format!(
                "设置中缺少图标大小字段，已回退为默认值 {}",
                defaults.icon_size
            ));
            needs_write = true;
            defaults.icon_size
        }
    };

    // 3. background_effect（v1 缺失时静默补默认值）
    let background_effect = match obj.get("background_effect") {
        None if is_v1 => defaults.background_effect.clone(),
        Some(v) => match v.as_str().and_then(|s| validate_background_effect(s).ok()) {
            Some(valid) => {
                if v.as_str() != Some(valid.as_str()) {
                    needs_write = true;
                }
                valid
            }
            None => {
                warnings.push(format!(
                    "设置中的背景效果无效，已回退为默认值 {}",
                    defaults.background_effect
                ));
                needs_write = true;
                defaults.background_effect.clone()
            }
        },
        None => {
            warnings.push(format!(
                "设置中缺少背景效果字段，已回退为默认值 {}",
                defaults.background_effect
            ));
            needs_write = true;
            defaults.background_effect.clone()
        }
    };

    // 4. hide_on_launch（v1 缺失时静默补默认值）
    let hide_on_launch = match obj.get("hide_on_launch") {
        None if is_v1 => defaults.hide_on_launch,
        Some(v) => match v.as_bool() {
            Some(valid) => valid,
            None => {
                warnings.push(format!(
                    "设置中的「启动后隐藏」字段无效，已回退为默认值 {}",
                    defaults.hide_on_launch
                ));
                needs_write = true;
                defaults.hide_on_launch
            }
        },
        None => {
            warnings.push(format!(
                "设置中缺少「启动后隐藏」字段，已回退为默认值 {}",
                defaults.hide_on_launch
            ));
            needs_write = true;
            defaults.hide_on_launch
        }
    };

    Some((
        SettingsData {
            schema_version: SETTINGS_SCHEMA_VERSION,
            hotkey,
            icon_size,
            background_effect,
            hide_on_launch,
        },
        needs_write,
        warnings,
    ))
}

/// 读取设置并自动支持 v1 -> v2 迁移与单字段非法值降级：
/// - 读到 v1 主文件：补齐默认值后原子写回 v2，原 v1 自动保留为 `settings.json.bak`；
/// - 单个字段非法：仅回退该字段默认值、保留其余合法字段，记录告警并原子写回修复版；
/// - 主文件语法损坏或 schema 未知：留档 `.corrupt.<ts>` 并回退 `.bak` 或默认值。
pub fn load_or_init_settings_with_report(app_data_dir: &Path) -> SettingsLoadResult {
    let path = settings_path(app_data_dir);

    if path.exists() {
        if let Some((settings, needs_write, warnings)) = try_parse_settings_v2_or_v1(&path) {
            if needs_write {
                let _ = atomic_write_json(&path, &settings);
            }
            return SettingsLoadResult { settings, warnings };
        }
        quarantine_corrupt_file(&path);
    }

    let bak = backup_path(&path);
    if bak.exists() {
        if let Some((settings, _needs_write, mut warnings)) = try_parse_settings_v2_or_v1(&bak) {
            warnings.insert(0, "主设置文件已损坏留档，已从备份文件恢复设置".to_string());
            let _ = atomic_write_json(&path, &settings);
            return SettingsLoadResult { settings, warnings };
        }
        quarantine_corrupt_file(&bak);
    }

    let settings = SettingsData::default();
    let _ = atomic_write_json(&path, &settings);
    SettingsLoadResult {
        settings,
        warnings: Vec::new(),
    }
}

/// 读取设置的便捷封装（忽略非致命单字段告警列表）。
pub fn load_or_init_settings(app_data_dir: &Path) -> SettingsData {
    load_or_init_settings_with_report(app_data_dir).settings
}

pub fn save_settings(app_data_dir: &Path, settings: &SettingsData) -> Result<(), String> {
    let path = settings_path(app_data_dir);
    atomic_write_json(&path, settings)
}

/// 根据已保存的 v2 `items` 对扫描到的应用进行排序与分组：
/// - `visible_items` 与 `ordered_apps` 仅包含本次实际扫描到的在线应用（不向前端暴露离线应用，也不出现空文件夹）；
/// - `persisted_items` 保留所有暂时不存在的离线应用 id（原在某文件夹内的放回同一文件夹，原在顶层的追加到末尾）；
/// - 新扫描到的应用按名称大小写不敏感升序追加到顶层末尾。
///
/// 返回 `(展示应用列表, 前端可见 layout items, 落盘持久化 layout items)`。
pub fn apply_layout_to_scan(
    apps: Vec<AppItem>,
    saved_items: &[LayoutItem],
) -> (Vec<AppItem>, Vec<LayoutItem>, Vec<LayoutItem>) {
    let mut by_id: HashMap<String, AppItem> = HashMap::with_capacity(apps.len());
    for app in apps {
        by_id.insert(app.id.clone(), app);
    }

    let mut ordered_apps = Vec::with_capacity(by_id.len());
    let mut visible_items = Vec::new();
    let mut persisted_items = Vec::new();
    let mut offline_top_level = Vec::new();
    let mut seen_apps = HashSet::new();
    let mut seen_folders = HashSet::new();

    for item in saved_items {
        match item {
            LayoutItem::App { id } => {
                if !seen_apps.insert(id.clone()) {
                    continue;
                }
                if let Some(app) = by_id.remove(id) {
                    ordered_apps.push(app);
                    visible_items.push(LayoutItem::App { id: id.clone() });
                    persisted_items.push(LayoutItem::App { id: id.clone() });
                } else {
                    offline_top_level.push(LayoutItem::App { id: id.clone() });
                }
            }
            LayoutItem::Folder { id, name, children } => {
                if !is_valid_folder_id(id) || !seen_folders.insert(id.clone()) {
                    continue;
                }
                let Ok(clean_name) = validate_folder_name(name) else {
                    continue;
                };

                let mut visible_children = Vec::new();
                let mut persisted_children = Vec::new();
                for child_id in children {
                    if !seen_apps.insert(child_id.clone()) {
                        continue;
                    }
                    if let Some(app) = by_id.remove(child_id) {
                        ordered_apps.push(app);
                        visible_children.push(child_id.clone());
                        persisted_children.push(child_id.clone());
                    } else {
                        persisted_children.push(child_id.clone());
                    }
                }

                if !visible_children.is_empty() {
                    visible_items.push(LayoutItem::Folder {
                        id: id.clone(),
                        name: clean_name.clone(),
                        children: visible_children,
                    });
                }
                if !persisted_children.is_empty() {
                    persisted_items.push(LayoutItem::Folder {
                        id: id.clone(),
                        name: clean_name,
                        children: persisted_children,
                    });
                }
            }
        }
    }

    // 新扫描到的应用按名称升序追加到顶层末尾
    let mut new_apps: Vec<AppItem> = by_id.into_values().collect();
    new_apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    for app in new_apps {
        let id = app.id.clone();
        ordered_apps.push(app);
        visible_items.push(LayoutItem::App { id: id.clone() });
        persisted_items.push(LayoutItem::App { id });
    }

    // 原顶层离线应用 id 追加在落盘 items 末尾保留
    persisted_items.extend(offline_top_level);

    (ordered_apps, visible_items, persisted_items)
}

/// 严格校验前端提交的 v2 布局 items：
/// 1. 每个当前应用 id 恰好出现一次（顶层或文件夹内），不重不漏，不允许未知 id；
/// 2. 文件夹 children 只能是应用 id，不允许嵌套文件夹、不允许空文件夹；
/// 3. 文件夹 id 必须满足 `folder-` + 16 位小写十六进制且全局唯一；
/// 4. 文件夹名去空白后 1..=30 字符，不含控制字符。
pub fn validate_layout_items(
    items: &[LayoutItem],
    entries: &HashMap<String, PathBuf>,
) -> Result<Vec<LayoutItem>, String> {
    let mut seen_apps: HashSet<&str> = HashSet::with_capacity(entries.len());
    let mut seen_folders: HashSet<&str> = HashSet::new();
    let mut sanitized = Vec::with_capacity(items.len());

    for item in items {
        match item {
            LayoutItem::App { id } => {
                if !entries.contains_key(id) {
                    return Err("布局校验失败：包含不在当前应用列表中的未知编号".to_string());
                }
                if !seen_apps.insert(id.as_str()) {
                    return Err("布局校验失败：应用编号列表中存在重复项".to_string());
                }
                sanitized.push(LayoutItem::App { id: id.clone() });
            }
            LayoutItem::Folder { id, name, children } => {
                if !is_valid_folder_id(id) {
                    return Err(
                        "布局校验失败：文件夹编号格式无效（须为 folder- 加 16 位小写十六进制）"
                            .to_string(),
                    );
                }
                if !seen_folders.insert(id.as_str()) {
                    return Err("布局校验失败：文件夹编号存在重复".to_string());
                }
                let clean_name = validate_folder_name(name)
                    .map_err(|reason| format!("布局校验失败：{reason}"))?;
                if children.is_empty() {
                    return Err("布局校验失败：不允许存在空文件夹".to_string());
                }

                let mut clean_children = Vec::with_capacity(children.len());
                for child_id in children {
                    if child_id.starts_with(FOLDER_ID_PREFIX) {
                        return Err("布局校验失败：文件夹内不允许嵌套文件夹".to_string());
                    }
                    if !entries.contains_key(child_id) {
                        return Err(
                            "布局校验失败：文件夹内包含不在当前应用列表中的未知编号".to_string()
                        );
                    }
                    if !seen_apps.insert(child_id.as_str()) {
                        return Err("布局校验失败：应用编号列表中存在重复项".to_string());
                    }
                    clean_children.push(child_id.clone());
                }

                sanitized.push(LayoutItem::Folder {
                    id: id.clone(),
                    name: clean_name,
                    children: clean_children,
                });
            }
        }
    }

    if seen_apps.len() != entries.len() {
        return Err(format!(
            "布局校验失败：提交的应用数量（{}）与当前应用总数（{}）不一致",
            seen_apps.len(),
            entries.len()
        ));
    }

    Ok(sanitized)
}

/// 校验并原子保存 v2 布局；校验失败立即返回错误且不改动磁盘文件。
/// 校验通过后，将存储中暂时不存在的离线应用 id 合并回去：
/// - 原本在某文件夹内的离线 id 放回同一文件夹（若该文件夹已被解散/删除，则追加到顶层末尾）；
/// - 原本在顶层的离线 id 追加到顶层末尾。
///
/// 返回 `(清洗后的前端可见 items, 合并离线 id 后的落盘 items)`。
pub fn validate_and_save_layout(
    app_data_dir: &Path,
    items: &[LayoutItem],
    entries: &HashMap<String, PathBuf>,
) -> Result<(Vec<LayoutItem>, Vec<LayoutItem>), String> {
    let clean_visible = validate_layout_items(items, entries)?;

    let (existing, _) = load_layout_for_scan(app_data_dir);
    let mut offline_top: Vec<String> = Vec::new();
    let mut offline_by_folder: Vec<(String, Vec<String>)> = Vec::new();
    let mut seen_offline: HashSet<String> = HashSet::new();

    for old_item in existing.items {
        match old_item {
            LayoutItem::App { id } => {
                if !entries.contains_key(&id) && seen_offline.insert(id.clone()) {
                    offline_top.push(id);
                }
            }
            LayoutItem::Folder { id, children, .. } => {
                let mut folder_offline = Vec::new();
                for child_id in children {
                    if !entries.contains_key(&child_id) && seen_offline.insert(child_id.clone()) {
                        folder_offline.push(child_id);
                    }
                }
                if !folder_offline.is_empty() {
                    offline_by_folder.push((id, folder_offline));
                }
            }
        }
    }

    let mut folder_map: HashMap<String, Vec<String>> = offline_by_folder
        .iter()
        .map(|(fid, ids)| (fid.clone(), ids.clone()))
        .collect();

    let mut persisted = clean_visible.clone();
    let mut restored_folder_ids: HashSet<String> = HashSet::new();

    for item in &mut persisted {
        if let LayoutItem::Folder { id, children, .. } = item
            && let Some(offline_ids) = folder_map.remove(id)
        {
            restored_folder_ids.insert(id.clone());
            children.extend(offline_ids);
        }
    }

    // 原本在某文件夹内、但该文件夹已不存在的离线 id -> 追加到顶层末尾
    for (old_folder_id, offline_ids) in offline_by_folder {
        if !restored_folder_ids.contains(&old_folder_id) {
            for id in offline_ids {
                persisted.push(LayoutItem::App { id });
            }
        }
    }

    // 原本在顶层的离线 id -> 追加到顶层末尾
    for id in offline_top {
        persisted.push(LayoutItem::App { id });
    }

    let layout = LayoutData {
        schema_version: LAYOUT_SCHEMA_VERSION,
        items: persisted.clone(),
    };
    save_layout(app_data_dir, &layout)?;

    Ok((clean_visible, persisted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_test_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "launchpad_storage_v2_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn mock_app(id: &str, name: &str) -> AppItem {
        AppItem {
            id: id.to_string(),
            name: name.to_string(),
            icon: "data:image/png;base64,AA==".to_string(),
        }
    }

    fn mock_entries(ids: &[&str]) -> HashMap<String, PathBuf> {
        ids.iter()
            .map(|id| {
                (
                    (*id).to_string(),
                    PathBuf::from(format!("C:\\mock\\{id}.lnk")),
                )
            })
            .collect()
    }

    const F1: &str = "folder-0123456789abcdef";
    const F2: &str = "folder-fedcba9876543210";

    #[test]
    fn migrates_v1_layout_to_v2_and_preserves_v1_in_bak() {
        let dir = unique_test_dir("v1_to_v2");
        let path = layout_path(&dir);
        let v1_raw = r#"{
  "schema_version": 1,
  "order": ["id_b", "id_a", "id_b", "id_c"]
}
"#;
        fs::write(&path, v1_raw).expect("write v1 layout");

        let migrated = load_layout(&dir);
        assert_eq!(migrated.schema_version, 2);
        assert_eq!(
            migrated.items,
            vec![
                LayoutItem::App {
                    id: "id_b".to_string()
                },
                LayoutItem::App {
                    id: "id_a".to_string()
                },
                LayoutItem::App {
                    id: "id_c".to_string()
                },
            ]
        );

        // 主文件已原子写回为 schema_version 2
        let on_disk_v2: LayoutData =
            serde_json::from_str(&fs::read_to_string(&path).expect("read migrated"))
                .expect("parse v2");
        assert_eq!(on_disk_v2, migrated);

        // 原 v1 文件已自动保留在 layout.json.bak
        let bak_content = fs::read_to_string(backup_path(&path)).expect("read v1 .bak");
        assert_eq!(bak_content, v1_raw);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_persists_v2_content_and_keeps_previous_version_as_bak() {
        let dir = unique_test_dir("atomic_write");

        let v1 = LayoutData {
            schema_version: LAYOUT_SCHEMA_VERSION,
            items: vec![
                LayoutItem::App {
                    id: "id_a".to_string(),
                },
                LayoutItem::App {
                    id: "id_b".to_string(),
                },
            ],
        };
        save_layout(&dir, &v1).expect("save v1");
        assert_eq!(load_layout(&dir), v1);
        assert!(!backup_path(&layout_path(&dir)).exists());

        let v2 = LayoutData {
            schema_version: LAYOUT_SCHEMA_VERSION,
            items: vec![LayoutItem::Folder {
                id: F1.to_string(),
                name: "工具".to_string(),
                children: vec!["id_a".to_string(), "id_b".to_string()],
            }],
        };
        save_layout(&dir, &v2).expect("save v2");
        assert_eq!(load_layout(&dir), v2);

        let bak_parsed: LayoutData = serde_json::from_str(
            &fs::read_to_string(backup_path(&layout_path(&dir))).expect("read .bak"),
        )
        .expect("parse .bak");
        assert_eq!(bak_parsed, v1);

        let left_tmp = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
        assert!(!left_tmp, "原子写入后不应残留 .tmp 文件");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_main_file_falls_back_to_bak_and_quarantines_corrupt_file() {
        let dir = unique_test_dir("fallback_bak");

        let first = LayoutData {
            schema_version: LAYOUT_SCHEMA_VERSION,
            items: vec![LayoutItem::App {
                id: "id_1".to_string(),
            }],
        };
        let second = LayoutData {
            schema_version: LAYOUT_SCHEMA_VERSION,
            items: vec![
                LayoutItem::App {
                    id: "id_2".to_string(),
                },
                LayoutItem::App {
                    id: "id_1".to_string(),
                },
            ],
        };
        save_layout(&dir, &first).expect("save first");
        save_layout(&dir, &second).expect("save second");

        fs::write(layout_path(&dir), "{ broken json !!!").expect("corrupt main");

        let recovered = load_layout(&dir);
        assert_eq!(recovered, first);

        let corrupt_count = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("layout.json.corrupt.")
            })
            .count();
        assert_eq!(corrupt_count, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_main_and_bak_returns_default_and_quarantines_both() {
        let dir = unique_test_dir("both_corrupt");
        let main_path = settings_path(&dir);
        let bak_path = backup_path(&main_path);

        fs::write(
            &main_path,
            r#"{"schema_version": 999, "hotkey": "ctrl+shift+space"}"#,
        )
        .expect("write bad schema");
        fs::write(&bak_path, "corrupted-bak-bytes").expect("write bad bak");

        let loaded = load_or_init_settings(&dir);
        assert_eq!(loaded, SettingsData::default());

        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();

        assert!(
            names
                .iter()
                .any(|n| n.starts_with("settings.json.corrupt."))
        );
        assert!(
            names
                .iter()
                .any(|n| n.starts_with("settings.json.bak.corrupt."))
        );
        assert!(main_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_layout_with_folders_passes_and_merges_offline_ids_into_original_folder_or_top_level() {
        let dir = unique_test_dir("offline_merge");
        let entries = mock_entries(&["id_a", "id_b", "id_c"]);

        // 原存储中有：文件夹 F1 含在线 id_a + 离线 id_off_f1；文件夹 F2 含在线 id_b + 离线 id_off_f2；顶层离线 id_off_top
        let existing = LayoutData {
            schema_version: LAYOUT_SCHEMA_VERSION,
            items: vec![
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "工作".to_string(),
                    children: vec!["id_a".to_string(), "id_off_f1".to_string()],
                },
                LayoutItem::Folder {
                    id: F2.to_string(),
                    name: "临时".to_string(),
                    children: vec!["id_b".to_string(), "id_off_f2".to_string()],
                },
                LayoutItem::App {
                    id: "id_c".to_string(),
                },
                LayoutItem::App {
                    id: "id_off_top".to_string(),
                },
            ],
        };
        save_layout(&dir, &existing).expect("save existing");

        // 前端解散了 F2（id_b 回到顶层），保留 F1（改名为「开发工具」并加入 id_c）
        let submitted = vec![
            LayoutItem::Folder {
                id: F1.to_string(),
                name: "  开发工具  ".to_string(),
                children: vec!["id_a".to_string(), "id_c".to_string()],
            },
            LayoutItem::App {
                id: "id_b".to_string(),
            },
        ];

        let (visible, persisted) =
            validate_and_save_layout(&dir, &submitted, &entries).expect("valid layout must save");

        assert_eq!(
            visible,
            vec![
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "开发工具".to_string(),
                    children: vec!["id_a".to_string(), "id_c".to_string()],
                },
                LayoutItem::App {
                    id: "id_b".to_string(),
                },
            ]
        );
        // id_off_f1 回到 F1 内；id_off_f2 因 F2 已不存在追加到顶层末尾；id_off_top 保持在顶层末尾
        assert_eq!(
            persisted,
            vec![
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "开发工具".to_string(),
                    children: vec![
                        "id_a".to_string(),
                        "id_c".to_string(),
                        "id_off_f1".to_string(),
                    ],
                },
                LayoutItem::App {
                    id: "id_b".to_string(),
                },
                LayoutItem::App {
                    id: "id_off_f2".to_string(),
                },
                LayoutItem::App {
                    id: "id_off_top".to_string(),
                },
            ]
        );
        assert_eq!(load_layout(&dir).items, persisted);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_layout_rejects_all_invalid_cases_without_touching_disk_file() {
        let dir = unique_test_dir("save_reject_all");
        let entries = mock_entries(&["id_a", "id_b", "id_c"]);

        let initial = LayoutData {
            schema_version: LAYOUT_SCHEMA_VERSION,
            items: vec![
                LayoutItem::App {
                    id: "id_a".to_string(),
                },
                LayoutItem::App {
                    id: "id_b".to_string(),
                },
                LayoutItem::App {
                    id: "id_c".to_string(),
                },
            ],
        };
        save_layout(&dir, &initial).expect("save initial");
        let original_bytes = fs::read(layout_path(&dir)).expect("read original");

        // 1. 重复 app id（顶层与文件夹内重复）
        let err_dup = validate_and_save_layout(
            &dir,
            &[
                LayoutItem::App {
                    id: "id_a".to_string(),
                },
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "重复".to_string(),
                    children: vec!["id_a".to_string(), "id_b".to_string()],
                },
            ],
            &entries,
        )
        .expect_err("duplicate id must be rejected");
        assert!(err_dup.contains("重复"));

        // 2. 漏 app id（子集）
        let err_missing = validate_and_save_layout(
            &dir,
            &[LayoutItem::Folder {
                id: F1.to_string(),
                name: "缺少".to_string(),
                children: vec!["id_a".to_string(), "id_b".to_string()],
            }],
            &entries,
        )
        .expect_err("missing id must be rejected");
        assert!(err_missing.contains("数量"));

        // 3. 嵌套文件夹（children 中放入 folder-... id）
        let err_nested = validate_and_save_layout(
            &dir,
            &[
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "外层".to_string(),
                    children: vec![F2.to_string(), "id_a".to_string()],
                },
                LayoutItem::App {
                    id: "id_b".to_string(),
                },
                LayoutItem::App {
                    id: "id_c".to_string(),
                },
            ],
            &entries,
        )
        .expect_err("nested folder id in children must be rejected");
        assert!(err_nested.contains("嵌套"));

        // 3b. JSON 结构体嵌套文件夹对象也必须被 serde 拒绝
        let raw_nested_json = r#"{
            "type": "folder",
            "id": "folder-0123456789abcdef",
            "name": "外层",
            "children": [{ "type": "folder", "id": "folder-fedcba9876543210", "name": "内层", "children": ["id_a"] }]
        }"#;
        assert!(
            serde_json::from_str::<LayoutItem>(raw_nested_json).is_err(),
            "raw nested folder object must fail deserialization"
        );

        // 4. 空文件夹
        let err_empty_folder = validate_and_save_layout(
            &dir,
            &[
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "空夹".to_string(),
                    children: vec![],
                },
                LayoutItem::App {
                    id: "id_a".to_string(),
                },
                LayoutItem::App {
                    id: "id_b".to_string(),
                },
                LayoutItem::App {
                    id: "id_c".to_string(),
                },
            ],
            &entries,
        )
        .expect_err("empty folder must be rejected");
        assert!(err_empty_folder.contains("空文件夹"));

        // 5. 非法文件夹名（纯空白、超 30 字符、含控制字符）
        for bad_name in ["   ", &"名".repeat(31), "合法\n换行", "包含\0空字节"] {
            let err_name = validate_and_save_layout(
                &dir,
                &[
                    LayoutItem::Folder {
                        id: F1.to_string(),
                        name: bad_name.to_string(),
                        children: vec!["id_a".to_string(), "id_b".to_string()],
                    },
                    LayoutItem::App {
                        id: "id_c".to_string(),
                    },
                ],
                &entries,
            )
            .expect_err("invalid folder name must be rejected");
            assert!(err_name.contains("文件夹名称"));
        }

        // 6. 非法文件夹 id 格式
        let err_fid = validate_and_save_layout(
            &dir,
            &[
                LayoutItem::Folder {
                    id: "folder-nothex!".to_string(),
                    name: "常用".to_string(),
                    children: vec!["id_a".to_string(), "id_b".to_string()],
                },
                LayoutItem::App {
                    id: "id_c".to_string(),
                },
            ],
            &entries,
        )
        .expect_err("invalid folder id must be rejected");
        assert!(err_fid.contains("文件夹编号格式"));

        // 所有拒绝场景均不得改动原文件且不得生成 .bak
        assert_eq!(
            fs::read(layout_path(&dir)).expect("read bytes after rejections"),
            original_bytes
        );
        assert!(!backup_path(&layout_path(&dir)).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_layout_to_scan_hides_offline_apps_but_keeps_them_in_persisted_items() {
        let scanned = vec![
            mock_app("id_alpha", "Alpha"),
            mock_app("id_gamma", "Gamma"),
            mock_app("id_new", "BetaNew"),
        ];
        let saved = vec![
            LayoutItem::Folder {
                id: F1.to_string(),
                name: "常用".to_string(),
                children: vec!["id_gamma".to_string(), "id_offline_in_folder".to_string()],
            },
            LayoutItem::App {
                id: "id_offline_top".to_string(),
            },
            LayoutItem::App {
                id: "id_alpha".to_string(),
            },
        ];

        let (ordered_apps, visible_items, persisted_items) = apply_layout_to_scan(scanned, &saved);

        let names: Vec<&str> = ordered_apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Gamma", "Alpha", "BetaNew"]);
        assert_eq!(
            visible_items,
            vec![
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "常用".to_string(),
                    children: vec!["id_gamma".to_string()],
                },
                LayoutItem::App {
                    id: "id_alpha".to_string(),
                },
                LayoutItem::App {
                    id: "id_new".to_string(),
                },
            ]
        );
        assert_eq!(
            persisted_items,
            vec![
                LayoutItem::Folder {
                    id: F1.to_string(),
                    name: "常用".to_string(),
                    children: vec!["id_gamma".to_string(), "id_offline_in_folder".to_string()],
                },
                LayoutItem::App {
                    id: "id_alpha".to_string(),
                },
                LayoutItem::App {
                    id: "id_new".to_string(),
                },
                LayoutItem::App {
                    id: "id_offline_top".to_string(),
                },
            ]
        );
    }

    #[test]
    fn migrates_v1_settings_to_v2_with_defaults_and_preserves_v1_in_bak() {
        let dir = unique_test_dir("settings_v1_to_v2");
        let path = settings_path(&dir);
        let v1_raw = "{\n  \"schema_version\": 1,\n  \"hotkey\": \"ctrl+alt+l\"\n}\n";
        fs::write(&path, v1_raw).expect("write v1 settings");

        let loaded = load_or_init_settings_with_report(&dir);
        assert!(
            loaded.warnings.is_empty(),
            "合法 v1 迁移不应产生错误告警：{:?}",
            loaded.warnings
        );
        assert_eq!(
            loaded.settings,
            SettingsData {
                schema_version: SETTINGS_SCHEMA_VERSION,
                hotkey: "ctrl+alt+l".to_string(),
                icon_size: DEFAULT_ICON_SIZE,
                background_effect: DEFAULT_BACKGROUND_EFFECT.to_string(),
                hide_on_launch: DEFAULT_HIDE_ON_LAUNCH,
            }
        );

        let on_disk_v2: SettingsData =
            serde_json::from_str(&fs::read_to_string(&path).expect("read migrated v2"))
                .expect("parse v2 settings");
        assert_eq!(on_disk_v2, loaded.settings);

        let bak_raw = fs::read_to_string(backup_path(&path)).expect("read v1 .bak");
        assert_eq!(bak_raw, v1_raw);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_settings_fields_fallback_individually_and_report_warnings() {
        let dir = unique_test_dir("settings_partial_fallback");
        let path = settings_path(&dir);
        let raw = r#"{
  "schema_version": 2,
  "hotkey": "not-a-valid-key",
  "icon_size": 77,
  "background_effect": "neon-glass",
  "hide_on_launch": false
}
"#;
        fs::write(&path, raw).expect("write partially invalid v2");

        let loaded = load_or_init_settings_with_report(&dir);
        assert_eq!(loaded.settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(loaded.settings.hotkey, DEFAULT_HOTKEY);
        assert_eq!(loaded.settings.icon_size, DEFAULT_ICON_SIZE);
        assert_eq!(loaded.settings.background_effect, DEFAULT_BACKGROUND_EFFECT);
        // 合法的 hide_on_launch 必须被保留，不能因为其他字段非法而整个作废
        assert!(!loaded.settings.hide_on_launch);
        assert_eq!(loaded.warnings.len(), 3);

        // 旧文件已留 .bak，磁盘上已原子写回修复后的 v2
        assert!(backup_path(&path).exists());
        let saved: SettingsData =
            serde_json::from_str(&fs::read_to_string(&path).expect("read fixed")).expect("parse");
        assert_eq!(saved, loaded.settings);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_partial_settings_accepts_valid_and_rejects_invalid_or_unknown_fields() {
        let base = SettingsData::default();

        for size in ALLOWED_ICON_SIZES {
            let res = apply_partial_settings(
                &base,
                &PartialSettings {
                    icon_size: Some(size),
                    ..Default::default()
                },
            )
            .expect("allowed icon size must pass");
            assert_eq!(res.icon_size, size);
        }
        assert!(
            apply_partial_settings(
                &base,
                &PartialSettings {
                    icon_size: Some(72),
                    ..Default::default()
                }
            )
            .is_err()
        );

        for effect in ALLOWED_BACKGROUND_EFFECTS {
            let res = apply_partial_settings(
                &base,
                &PartialSettings {
                    background_effect: Some(effect.to_string()),
                    ..Default::default()
                },
            )
            .expect("allowed background effect must pass");
            assert_eq!(res.background_effect, effect);
        }
        assert!(
            apply_partial_settings(
                &base,
                &PartialSettings {
                    background_effect: Some("blur".to_string()),
                    ..Default::default()
                }
            )
            .is_err()
        );

        let valid_hk = apply_partial_settings(
            &base,
            &PartialSettings {
                hotkey: Some(" Ctrl + Alt + K ".to_string()),
                hide_on_launch: Some(false),
                ..Default::default()
            },
        )
        .expect("valid hotkey must pass");
        assert_eq!(valid_hk.hotkey, "ctrl+alt+k");
        assert!(!valid_hk.hide_on_launch);

        for bad_hk in ["", "a", "space", "ctrl+shift", "ctrl+???", "ctrl+alt+\n"] {
            assert!(
                validate_hotkey_string(bad_hk).is_err(),
                "invalid hotkey `{bad_hk}` must be rejected"
            );
        }

        // 未知字段必须被 serde deny_unknown_fields 拒绝
        assert!(
            serde_json::from_str::<PartialSettings>(r#"{"unknown_field": true}"#).is_err(),
            "unknown field in PartialSettings must be rejected"
        );
    }

    #[test]
    fn migrates_legacy_data_dir_files_without_deleting_legacy_dir() {
        let base = unique_test_dir("legacy_dir_migration");
        let legacy_dir = base.join(LEGACY_APP_IDENTIFIER);
        let new_dir = base.join("com.caiyudawang.gejian");
        fs::create_dir_all(&legacy_dir).expect("create legacy dir");

        let legacy_layout = r#"{"schema_version":2,"items":[{"type":"app","id":"a1"}]}"#;
        let legacy_settings = r#"{"schema_version":2,"hotkey":"ctrl+alt+l","icon_size":80,"background_effect":"mica","hide_on_launch":false}"#;
        fs::write(legacy_dir.join(LAYOUT_FILENAME), legacy_layout).expect("write legacy layout");
        fs::write(legacy_dir.join(SETTINGS_FILENAME), legacy_settings)
            .expect("write legacy settings");

        let report = migrate_legacy_data_dir(&new_dir, &legacy_dir);
        assert_eq!(
            report.migrated_files,
            vec![LAYOUT_FILENAME.to_string(), SETTINGS_FILENAME.to_string()]
        );

        // 新目录已获得完整迁移数据
        assert_eq!(
            fs::read_to_string(new_dir.join(LAYOUT_FILENAME)).expect("read new layout"),
            legacy_layout
        );
        assert_eq!(
            fs::read_to_string(new_dir.join(SETTINGS_FILENAME)).expect("read new settings"),
            legacy_settings
        );

        // 旧目录及原文件必须完好保留，不得删除
        assert!(legacy_dir.exists());
        assert_eq!(
            fs::read_to_string(legacy_dir.join(LAYOUT_FILENAME)).expect("legacy layout kept"),
            legacy_layout
        );
        assert_eq!(
            fs::read_to_string(legacy_dir.join(SETTINGS_FILENAME)).expect("legacy settings kept"),
            legacy_settings
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn migrate_legacy_data_dir_does_not_overwrite_existing_new_files() {
        let base = unique_test_dir("legacy_dir_no_overwrite");
        let legacy_dir = base.join(LEGACY_APP_IDENTIFIER);
        let new_dir = base.join("com.caiyudawang.gejian");
        fs::create_dir_all(&legacy_dir).expect("create legacy dir");
        fs::create_dir_all(&new_dir).expect("create new dir");

        let legacy_layout = r#"{"schema_version":2,"items":[{"type":"app","id":"old_only"}]}"#;
        let legacy_settings = r#"{"schema_version":2,"hotkey":"ctrl+alt+o","icon_size":64,"background_effect":"fallback","hide_on_launch":false}"#;
        let existing_new_settings = r#"{"schema_version":2,"hotkey":"ctrl+shift+space","icon_size":112,"background_effect":"acrylic","hide_on_launch":true}"#;

        fs::write(legacy_dir.join(LAYOUT_FILENAME), legacy_layout).expect("write legacy layout");
        fs::write(legacy_dir.join(SETTINGS_FILENAME), legacy_settings)
            .expect("write legacy settings");
        fs::write(new_dir.join(SETTINGS_FILENAME), existing_new_settings)
            .expect("write existing new settings");

        let report = migrate_legacy_data_dir(&new_dir, &legacy_dir);
        assert_eq!(report.migrated_files, vec![LAYOUT_FILENAME.to_string()]);

        // 缺失的 layout.json 已复制；已存在的 settings.json 未被覆盖
        assert_eq!(
            fs::read_to_string(new_dir.join(LAYOUT_FILENAME)).expect("read migrated layout"),
            legacy_layout
        );
        assert_eq!(
            fs::read_to_string(new_dir.join(SETTINGS_FILENAME)).expect("read kept settings"),
            existing_new_settings
        );

        let _ = fs::remove_dir_all(&base);
    }
}
