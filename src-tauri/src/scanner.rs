use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::icon;
use crate::storage::LayoutItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Desktop,
    StartMenu,
}

impl SourceKind {
    /// 优先级数值越小越优先：桌面优先于开始菜单。
    pub fn priority(self) -> u8 {
        match self {
            Self::Desktop => 0,
            Self::StartMenu => 1,
        }
    }
}

/// 返回给前端的单个应用条目：严格只含 id、名称与 data URL 图标，不暴露任何路径。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppItem {
    pub id: String,
    pub name: String,
    pub icon: String,
}

/// 返回给前端的扫描统计信息。
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScanStats {
    pub total: usize,
    pub skipped: usize,
    pub deduplicated: usize,
    pub filtered: usize,
    pub icon_extracted: usize,
    pub icon_fallback: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppListResponse {
    pub apps: Vec<AppItem>,
    pub layout: Vec<LayoutItem>,
    pub stats: ScanStats,
}

/// 后端内存中的应用索引：只有后端持有 `id -> 规范化 .lnk 路径` 与白名单根目录列表。
#[derive(Debug, Clone, Default)]
pub struct AppIndex {
    pub roots: Vec<PathBuf>,
    pub entries: HashMap<String, PathBuf>,
    pub apps: Vec<AppItem>,
    pub layout: Vec<LayoutItem>,
    pub stats: ScanStats,
}

impl AppIndex {
    pub fn to_response(&self) -> AppListResponse {
        AppListResponse {
            apps: self.apps.clone(),
            layout: self.layout.clone(),
            stats: self.stats.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CandidateApp {
    pub id: String,
    pub name: String,
    pub shortcut_path: PathBuf,
    pub target_key: String,
    pub source: SourceKind,
    pub icon: String,
    pub icon_fallback: bool,
}

/// 名称包含「卸载」或 `uninstall`（不区分大小写）的快捷方式应被过滤。
pub fn should_filter_uninstall(name: &str) -> bool {
    name.contains("卸载") || name.to_ascii_lowercase().contains("uninstall")
}

/// 对规范化后的快捷方式完整路径计算 SHA-256，取前 16 位十六进制作为稳定编号 id。
pub fn compute_app_id(canonical_shortcut_path: &Path) -> String {
    let normalized = canonical_shortcut_path
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase();
    let digest = Sha256::digest(normalized.as_bytes());
    let mut out = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// 规范化快捷方式启动参数：折叠连续空白、去首尾空白并转小写。
pub fn normalize_arguments(arguments: &str) -> String {
    arguments
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// 将解析出的目标路径规范化为大小写无关的字符串。
pub fn normalize_target_key(target_path: &Path) -> String {
    let canonical = dunce::canonicalize(target_path).unwrap_or_else(|_| target_path.to_path_buf());
    canonical
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
}

/// 生成去重键：规范化目标路径 + 规范化启动参数。
/// 同一目标程序带不同启动参数的快捷方式会得到不同的键并保留为不同条目。
pub fn build_dedup_key(target_path: &Path, arguments: &str) -> String {
    let target = normalize_target_key(target_path);
    let args = normalize_arguments(arguments);
    if args.is_empty() {
        target
    } else {
        format!("{target}\0{args}")
    }
}

/// 按「目标路径 + 启动参数」去重：同一组合只保留一个，优先保留桌面（Desktop > StartMenu）。
/// 返回 `(保留后的候选列表（已按名称稳定排序）, 去重移除数量)`。
pub fn deduplicate_candidates(candidates: Vec<CandidateApp>) -> (Vec<CandidateApp>, usize) {
    let mut key_to_idx: HashMap<String, usize> = HashMap::new();
    let mut kept: Vec<CandidateApp> = Vec::new();
    let mut deduplicated = 0usize;

    for cand in candidates {
        if let Some(&existing_idx) = key_to_idx.get(&cand.target_key) {
            deduplicated += 1;
            if cand.source.priority() < kept[existing_idx].source.priority() {
                kept[existing_idx] = cand;
            }
        } else {
            let idx = kept.len();
            key_to_idx.insert(cand.target_key.clone(), idx);
            kept.push(cand);
        }
    }

    kept.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });

    (kept, deduplicated)
}

fn is_lnk_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
}

fn collect_lnk_files(root: &Path, source: SourceKind) -> Vec<PathBuf> {
    let mut files = Vec::new();
    match source {
        // 桌面只扫第一层
        SourceKind::Desktop => {
            if let Ok(read_dir) = fs::read_dir(root) {
                for entry in read_dir.flatten() {
                    let path = entry.path();
                    if entry.file_type().is_ok_and(|ft| ft.is_file()) && is_lnk_extension(&path) {
                        files.push(path);
                    }
                }
            }
        }
        // 开始菜单递归子目录（不跟随符号链接避免环路与越界）
        SourceKind::StartMenu => {
            for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
                if entry.file_type().is_file() && is_lnk_extension(entry.path()) {
                    files.push(entry.into_path());
                }
            }
        }
    }
    files.sort();
    files
}

/// 扫描四个 Windows 已知文件夹并构建最新的应用索引。
pub fn scan_all_apps() -> Result<AppIndex, String> {
    #[cfg(windows)]
    {
        win_scan::scan_windows_shortcuts()
    }

    #[cfg(not(windows))]
    {
        Ok(AppIndex::default())
    }
}

#[cfg(windows)]
mod win_scan {
    use std::collections::{HashMap, HashSet};
    use std::ffi::c_void;
    use std::mem::zeroed;
    use std::path::{Path, PathBuf};

    use windows::Win32::Foundation::{MAX_PATH, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{
        FOLDERID_CommonStartMenu, FOLDERID_Desktop, FOLDERID_PublicDesktop, FOLDERID_StartMenu,
        IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, SLGP_RAWPATH, ShellLink,
    };
    use windows_core::{GUID, HSTRING, Interface, PWSTR};

    use super::{
        AppIndex, AppItem, CandidateApp, ScanStats, SourceKind, build_dedup_key, collect_lnk_files,
        compute_app_id, deduplicate_candidates, icon, should_filter_uninstall,
    };

    struct ComStaGuard {
        should_uninit: bool,
    }

    impl ComStaGuard {
        fn init() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr == S_OK || hr == S_FALSE {
                Ok(Self {
                    should_uninit: true,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                })
            } else {
                Err(format!("COM 初始化失败（HRESULT: 0x{:08x}）", hr.0 as u32))
            }
        }
    }

    impl Drop for ComStaGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    struct CoTaskMemPwstr(PWSTR);

    impl Drop for CoTaskMemPwstr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CoTaskMemFree(Some(self.0.as_ptr().cast::<c_void>()));
                }
            }
        }
    }

    struct ResolvedShortcut {
        target_path: PathBuf,
        arguments: String,
    }

    fn get_known_folder(folder_id: &GUID) -> Option<PathBuf> {
        let raw = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) }.ok()?;
        let guard = CoTaskMemPwstr(raw);
        let text = unsafe { guard.0.to_string() }.ok()?;
        if text.is_empty() {
            return None;
        }
        let path = PathBuf::from(text);
        if !path.is_dir() {
            return None;
        }
        dunce::canonicalize(&path).ok().or(Some(path))
    }

    fn get_scan_roots() -> Vec<(PathBuf, SourceKind)> {
        let specs: [(&GUID, SourceKind); 4] = [
            (&FOLDERID_Desktop, SourceKind::Desktop),
            (&FOLDERID_PublicDesktop, SourceKind::Desktop),
            (&FOLDERID_StartMenu, SourceKind::StartMenu),
            (&FOLDERID_CommonStartMenu, SourceKind::StartMenu),
        ];

        let mut roots = Vec::new();
        let mut seen = HashSet::new();
        for (guid, kind) in specs {
            if let Some(path) = get_known_folder(guid) {
                let key = path.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    roots.push((path, kind));
                }
            }
        }
        roots
    }

    fn utf16_z_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    fn resolve_lnk_info(lnk_path: &Path) -> Option<ResolvedShortcut> {
        let link: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let hpath = HSTRING::from(lnk_path.as_os_str());
        unsafe { persist.Load(&hpath, STGM_READ) }.ok()?;

        let mut path_buf = vec![0u16; (MAX_PATH as usize) * 4];
        let mut find_data: WIN32_FIND_DATAW = unsafe { zeroed() };

        let mut target_opt = None;
        if unsafe { link.GetPath(&mut path_buf, &mut find_data, 0) }.is_ok() {
            let resolved = utf16_z_to_string(&path_buf);
            if !resolved.trim().is_empty() {
                let target = PathBuf::from(resolved.trim());
                if target.exists() {
                    target_opt = Some(target);
                }
            }
        }

        // 兜底尝试 SLGP_RAWPATH
        if target_opt.is_none() {
            path_buf.fill(0);
            if unsafe { link.GetPath(&mut path_buf, &mut find_data, SLGP_RAWPATH.0 as u32) }.is_ok()
            {
                let raw = utf16_z_to_string(&path_buf);
                if !raw.trim().is_empty() {
                    let target = PathBuf::from(raw.trim());
                    if target.exists() {
                        target_opt = Some(target);
                    }
                }
            }
        }

        let target_path = target_opt?;

        // 提取快捷方式启动参数用于精确去重
        let mut args_buf = vec![0u16; 4096];
        let arguments = if unsafe { link.GetArguments(&mut args_buf) }.is_ok() {
            utf16_z_to_string(&args_buf)
        } else {
            String::new()
        };

        Some(ResolvedShortcut {
            target_path,
            arguments,
        })
    }

    pub fn scan_windows_shortcuts() -> Result<AppIndex, String> {
        let _com = ComStaGuard::init()?;
        let root_specs = get_scan_roots();
        let allowed_roots: Vec<PathBuf> = root_specs.iter().map(|(p, _)| p.clone()).collect();

        let mut candidates = Vec::new();
        let mut skipped = 0usize;
        let mut filtered = 0usize;
        let mut seen_shortcuts = HashSet::new();

        for (root, source) in &root_specs {
            let lnk_files = collect_lnk_files(root, *source);
            for lnk_path in lnk_files {
                let Ok(canonical_lnk) = dunce::canonicalize(&lnk_path) else {
                    skipped += 1;
                    continue;
                };

                // 防御重复路径
                let lnk_key = canonical_lnk.to_string_lossy().to_lowercase();
                if !seen_shortcuts.insert(lnk_key) {
                    continue;
                }

                let Some(stem) = canonical_lnk.file_stem().and_then(|s| s.to_str()) else {
                    skipped += 1;
                    continue;
                };
                let name = stem.trim().to_string();
                if name.is_empty() {
                    skipped += 1;
                    continue;
                }

                if should_filter_uninstall(&name) {
                    filtered += 1;
                    continue;
                }

                let Some(resolved) = resolve_lnk_info(&canonical_lnk) else {
                    skipped += 1;
                    continue;
                };

                let id = compute_app_id(&canonical_lnk);
                let target_key = build_dedup_key(&resolved.target_path, &resolved.arguments);
                let extracted = icon::extract_icon_png(&canonical_lnk, Some(&resolved.target_path));

                candidates.push(CandidateApp {
                    id,
                    name,
                    shortcut_path: canonical_lnk,
                    target_key,
                    source: *source,
                    icon: extracted.data_url,
                    icon_fallback: extracted.used_fallback,
                });
            }
        }

        let (kept, deduplicated) = deduplicate_candidates(candidates);
        let mut entries = HashMap::with_capacity(kept.len());
        let mut apps = Vec::with_capacity(kept.len());
        let mut icon_extracted = 0usize;
        let mut icon_fallback = 0usize;

        for item in kept {
            if item.icon_fallback {
                icon_fallback += 1;
            } else {
                icon_extracted += 1;
            }
            entries.insert(item.id.clone(), item.shortcut_path);
            apps.push(AppItem {
                id: item.id,
                name: item.name,
                icon: item.icon,
            });
        }

        let stats = ScanStats {
            total: apps.len(),
            skipped,
            deduplicated,
            filtered,
            icon_extracted,
            icon_fallback,
        };

        let layout = apps
            .iter()
            .map(|a| super::LayoutItem::App { id: a.id.clone() })
            .collect();

        Ok(AppIndex {
            roots: allowed_roots,
            entries,
            apps,
            layout,
            stats,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_candidate(
        id: &str,
        name: &str,
        target_key: String,
        source: SourceKind,
    ) -> CandidateApp {
        CandidateApp {
            id: id.to_string(),
            name: name.to_string(),
            shortcut_path: PathBuf::from(format!("C:\\mock\\{name}.lnk")),
            target_key,
            source,
            icon: icon::default_icon_data_url().to_string(),
            icon_fallback: false,
        }
    }

    #[test]
    fn compute_app_id_is_stable_and_16_hex_chars() {
        let p1 = Path::new(r"C:\Users\Test\Desktop\App.lnk");
        let p2 = Path::new(r"c:\users\test\desktop\app.lnk");
        let p3 = Path::new(r"C:\Users\Test\Desktop\Other.lnk");

        let id1 = compute_app_id(p1);
        let id2 = compute_app_id(p2);
        let id3 = compute_app_id(p3);

        assert_eq!(id1.len(), 16);
        assert!(id1.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(id1, id2, "同一规范化路径（大小写不同）必须生成相同 id");
        assert_ne!(id1, id3, "不同路径应生成不同 id");
    }

    #[test]
    fn uninstall_filter_handles_chinese_and_english_case_insensitively() {
        assert!(should_filter_uninstall("明日之后卸载"));
        assert!(should_filter_uninstall("卸载程序"));
        assert!(should_filter_uninstall("Uninstall Git"));
        assert!(should_filter_uninstall("App UNINSTALL Tool"));
        assert!(should_filter_uninstall("my-uninstall"));

        assert!(!should_filter_uninstall("Visual Studio Code"));
        assert!(!should_filter_uninstall("记事本"));
        assert!(!should_filter_uninstall("Antigravity"));
    }

    #[test]
    fn deduplicate_prefers_desktop_over_start_menu() {
        let key = build_dedup_key(Path::new(r"C:\Program Files\Demo\app.exe"), "");
        let start_menu = make_candidate(
            "1111111111111111",
            "App (StartMenu)",
            key.clone(),
            SourceKind::StartMenu,
        );
        let desktop = make_candidate(
            "2222222222222222",
            "App (Desktop)",
            key,
            SourceKind::Desktop,
        );
        let another = make_candidate(
            "3333333333333333",
            "Beta",
            build_dedup_key(Path::new(r"C:\Program Files\Beta\beta.exe"), ""),
            SourceKind::StartMenu,
        );

        // 即使开始菜单先进入列表，也应优先保留桌面条目
        let (kept, dedup_count) = deduplicate_candidates(vec![start_menu, desktop, another]);
        assert_eq!(dedup_count, 1);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].id, "2222222222222222");
        assert_eq!(kept[0].name, "App (Desktop)");
        assert_eq!(kept[1].id, "3333333333333333");
    }

    #[test]
    fn deduplicate_keeps_first_desktop_when_both_on_desktop() {
        let key = build_dedup_key(Path::new(r"C:\App\tool.exe"), "--mode=fast");
        let user_desktop = make_candidate(
            "aaaaaaaaaaaaaaaa",
            "UserDeskApp",
            key.clone(),
            SourceKind::Desktop,
        );
        let public_desktop = make_candidate(
            "bbbbbbbbbbbbbbbb",
            "PublicDeskApp",
            key,
            SourceKind::Desktop,
        );

        let (kept, dedup_count) = deduplicate_candidates(vec![user_desktop, public_desktop]);
        assert_eq!(dedup_count, 1);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "aaaaaaaaaaaaaaaa");
    }

    #[test]
    fn deduplicate_keeps_same_target_with_different_arguments() {
        let exe = Path::new(r"C:\Program Files\Antigravity\antigravity.exe");
        let normal = make_candidate(
            "1111111111111111",
            "Antigravity",
            build_dedup_key(exe, ""),
            SourceKind::Desktop,
        );
        let proxy = make_candidate(
            "2222222222222222",
            "Antigravity (日本代理)",
            build_dedup_key(exe, "--proxy-server=http://127.0.0.1:7890"),
            SourceKind::Desktop,
        );

        let (kept, dedup_count) = deduplicate_candidates(vec![normal, proxy]);
        assert_eq!(
            dedup_count, 0,
            "同目标程序不同启动参数的快捷方式必须保留为不同条目"
        );
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn deduplicate_merges_same_target_with_equivalent_normalized_arguments() {
        let exe = Path::new(r"C:\Program Files\Browser\chrome.exe");
        let sm = make_candidate(
            "1111111111111111",
            "Chrome Work (StartMenu)",
            build_dedup_key(exe, "  --Profile-Directory=Work   --new-window "),
            SourceKind::StartMenu,
        );
        let desk = make_candidate(
            "2222222222222222",
            "Chrome Work (Desktop)",
            build_dedup_key(exe, "--profile-directory=work --new-window"),
            SourceKind::Desktop,
        );

        let (kept, dedup_count) = deduplicate_candidates(vec![sm, desk]);
        assert_eq!(dedup_count, 1);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "2222222222222222");
    }

    #[test]
    #[ignore = "实机诊断测试：扫描当前 Windows 桌面与开始菜单并检查真实图标分辨率与可见像素"]
    fn inspect_real_machine_scan_and_icons() {
        use base64::Engine;
        use base64::engine::general_purpose::STANDARD;

        let index = scan_all_apps().expect("real machine scan should succeed");
        eprintln!("=== REAL MACHINE SCAN STATS ===");
        eprintln!("roots: {:?}", index.roots);
        eprintln!("stats: {:?}", index.stats);

        let prefix = "data:image/png;base64,";
        let mut tiny_icons = Vec::new();
        let mut blank_icons = Vec::new();
        let mut size_buckets: HashMap<(u32, u32), usize> = HashMap::new();

        let mut total_b64_bytes = 0usize;
        for app in &index.apps {
            assert!(app.icon.starts_with(prefix));
            total_b64_bytes += app.icon.len();
            let bytes = STANDARD
                .decode(&app.icon[prefix.len()..])
                .expect("valid base64");
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid png");
            let mut buf = vec![0; reader.output_buffer_size().expect("buffer size")];
            let info = reader.next_frame(&mut buf).expect("decode png frame");
            *size_buckets.entry((info.width, info.height)).or_insert(0) += 1;

            if info.width < 32 || info.height < 32 {
                tiny_icons.push(format!("{} ({}x{})", app.name, info.width, info.height));
            }
            let visible = buf[..info.buffer_size()]
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[3] > 0)
                .count();
            if visible == 0 {
                blank_icons.push(app.name.clone());
            }
        }

        eprintln!("PNG size distribution: {:?}", size_buckets);
        eprintln!(
            "Total icon data-URL bytes: {} ({:.2} MB)",
            total_b64_bytes,
            total_b64_bytes as f64 / (1024.0 * 1024.0)
        );
        eprintln!("Tiny icons (<32px): {:?}", tiny_icons);
        eprintln!("Blank icons (0 visible px): {:?}", blank_icons);
    }
}
