# 格间 Gejian

面向 Windows 10/11 的轻量级全屏桌面启动台——类 macOS Launchpad 的全屏图标墙、拖拽合并文件夹、拼音瞬搜与最小权限安全架构，基于 **Tauri 2 + Vue 3 + TypeScript + Rust** 构建。

> **English summary below** · [Jump to English README](#english-summary)

---

## 界面预览

<!-- TODO: 补充全屏图标墙主界面截图 -->
<!-- ![全屏图标墙](docs/screenshots/main-grid.png) -->

<!-- TODO: 补充文件夹展开与搜索界面截图 -->
<!-- ![文件夹与拼音搜索](docs/screenshots/folder-and-search.png) -->

<!-- TODO: 补充设置面板截图 -->
<!-- ![设置面板](docs/screenshots/settings.png) -->

---

## 核心功能

- **全屏毛玻璃覆盖**：无边框铺满鼠标所在显示器（含任务栏，多显示器自动跟随鼠标切换），支持 Windows 原生亚克力（Acrylic）、云母（Mica）与深色纯底三档背景效果，自动尊重系统「减少动画」偏好。
- **自动扫描与高 DPI 图标**：通过 Windows 已知文件夹接口（兼容 OneDrive 重定向桌面）扫描用户/公共桌面与开始菜单 `.lnk` 快捷方式，按「目标路径 + 启动参数」智能去重，自动过滤卸载条目并提取 96×96 高清图标。
- **分页网格与跨页拖拽**：按屏幕尺寸与四档图标大小（64 / 80 / 96 / 112）动态分页，支持滚轮、触控板横滑、方向键与页码点翻页；拖拽图标悬停屏幕左右边缘 0.6 秒自动跨页落位或跨页合并文件夹。
- **一级文件夹整理**：拖动应用到另一应用中心热区即可合成文件夹并立即改名；支持 2×2 迷你图标预览、展开面板内重排、拖出移回顶层以及剩 1 个应用时自动解散。
- **拼音与首字母瞬搜**：纯离线支持中文原名、全拼连写（如 `weixin`）、拼音首字母（如 `wx`）及英文多词缩写（如 `vscode`）过滤，搜索覆盖文件夹内应用并展示所属文件夹标签。
- **全局快捷键与系统托盘**：默认 `Ctrl+Shift+Space` 一键呼出/隐藏；常驻系统托盘，单实例防重复打开；手动启动直接全屏显示，开机自启附带 `--autostart` 参数静默驻留托盘。
- **完整设置面板**：支持按键录制改键（录制期屏蔽隐藏，冲突自动回滚）、四档图标大小、三档背景效果、启动应用后自动隐藏开关与开机自启开关。

---

## 安装方法

请从 GitHub Releases 下载对应版本（下载后建议核对 `SHA256SUMS`）：

### 方式一：NSIS 安装包（推荐）

- 下载 `格间 Gejian_1.0.0_x64-setup.exe` 并双击运行。
- 采用 **当前用户（Per-User）** 安装模式，无需管理员权限，安装向导支持简体中文与英文。
- 卸载时自动清理程序文件与开机自启注册表项，保留个人布局与设置文件（位于 `%APPDATA%\com.caiyudawang.gejian`）。

### 方式二：便携版（Portable ZIP）

- 下载 `gejian_1.0.0_x64-portable.zip`，解压后直接运行 `gejian.exe`。
- 运行环境需要 **Microsoft Edge WebView2 Runtime**（Windows 10/11 通常已预装；如极少数精简系统缺失，可从微软官方页面安装 Evergreen WebView2 Runtime）。

---

## 快捷键说明

- **默认全局快捷键**：`Ctrl + Shift + Space`（切换显示 / 隐藏）。
- **自定义改键**：点击界面右上角「⚙ 设置」→ 点击「呼出快捷键」右侧按键框进入录制状态 → 按下新组合键（须包含 `Ctrl` / `Alt` / `Shift` 修饰键与一个主键，按 `Esc` 取消录制）。
- 若新组合键已被其他软件占用，格间会自动保持原快捷键并提示错误；若启动时快捷键注册失败，可通过系统托盘图标左键/右键随时呼出窗口并进入设置改键。
- **其他常用按键**：`Esc` 依次取消拖拽 → 取消改名/关闭面板 → 清空搜索 → 隐藏窗口；`←` / `→` 翻页；点击网格空白区域隐藏窗口。

---

## 安全设计

格间从阶段 0 起即确立「前端纯展示、后端掌权力」的不可妥协安全基线（详见 [docs/architecture.md](docs/architecture.md)）：

1. **严格内容安全策略（CSP）**：禁止加载任何远程脚本、图片、字体或外部网络资源（`script-src 'self'`、`object-src 'none'`、`withGlobalTauri: false`），仅允许本地同源资源、后端提取的 PNG 图标（`img-src 'self' data:`）与拖拽/动画所需的内联样式（`style-src 'self' 'unsafe-inline'`）。
2. **前端零高危插件权限**：未引入 `shell`、`opener`、`fs`、`http` 等高危插件；前端无法执行系统命令、读写任意文件或发起网络请求，主窗口仅获授 8 条精确白名单命令与 `core:event:allow-listen`。
3. **启动应用只传编号不传路径**：前端仅拿到后端按规范化路径生成的 16 位 SHA-256 稳定 `id`，严禁向前端暴露路径，也不接受前端传入任何路径或启动参数；启动前 Rust 后端依次校验 `id` 在索引内 → 路径仍在四大白名单根目录内（防目录穿越与同前缀伪造）→ 文件存在且扩展名为 `.lnk`，通过后才由 `ShellExecuteW` 拉起。
4. **原子持久化与损坏留档**：`layout.json` 与 `settings.json` 均采用「同目录临时文件 → `flush` + `sync_all` → 旧文件保留 `.bak` → 原子替换」写入，读取异常时先将损坏文件改名 `.corrupt.<timestamp>` 留档再回退恢复，绝不直接截断覆盖。

---

## 从源码构建

### 环境要求

- **操作系统**：Windows 10 / 11（64 位）
- **Rust**：锁定版本见 [rust-toolchain.toml](rust-toolchain.toml)（MSVC 工具链，含 `clippy`、`rustfmt`）
- **C++ 构建工具**：Visual Studio 2022 Build Tools（「使用 C++ 的桌面开发」与 Windows SDK）
- **Node.js & pnpm**：Node 版本见 [.nvmrc](.nvmrc)，包管理器 `pnpm`
- **WebView2**：Microsoft Edge WebView2 Runtime（Windows 10/11 通常已自带）

### 开发、测试与打包命令

```powershell
# 安装前端依赖
pnpm install

# 启动开发模式
pnpm tauri dev

# 前端类型检查、单元测试与构建
pnpm typecheck
pnpm test
pnpm build

# Rust 格式检查、静态检查与测试（需先执行 pnpm build）
cd src-tauri
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cd ..

# 构建正式发布包（NSIS 安装包与 Release 可执行文件）
pnpm tauri build
```

---

## 已知限制

1. **暂不扫描 UWP / Microsoft Store 应用**：v1.0.0 仅扫描用户桌面、公共桌面、用户开始菜单与公共开始菜单中的 `.lnk` 快捷方式；UWP 应用扫描留待后续版本规划。
2. **Windows SmartScreen 提示**：本项目的免费开源安装包目前未购买商业代码签名证书，首次运行安装包或便携版 `gejian.exe` 时 Windows Defender SmartScreen 可能会弹出「Windows 已保护你的电脑」提示。你可以先核对发布页提供的 SHA-256 校验和，确认无误后点击弹窗中的「**更多信息**」→「**仍要运行**」，或选择直接从本开源仓库自行编译构建。

---

## 许可证

本项目基于 [MIT License](LICENSE) 开源（Copyright © 2027 caiyudawang）。

---

<a id="english-summary"></a>

## English Summary

**Gejian (格间)** is a lightweight, security-hardened fullscreen desktop app launcher for Windows 10/11 inspired by macOS Launchpad, built with **Tauri 2 + Vue 3 + TypeScript + Rust**.

### Highlights

- **Fullscreen Acrylic / Mica Overlay**: Borderless overlay covering the entire monitor under the cursor (including taskbar), with multi-monitor support, smooth fade/scale animations (`prefers-reduced-motion` aware), and dark fallback scrim.
- **Paginated Grid & Folders**: Dynamic pagination across four icon sizes (`64 / 80 / 96 / 112`), wheel/trackpad/arrow/dot navigation, cross-page drag-and-drop (0.6s screen-edge dwell), and one-level folders with 2×2 previews, inline rename, drag-out, and auto-dissolve.
- **Offline Instant Search**: Matches app names, full Pinyin, Pinyin initials, and multi-word English initials across both top-level items and folders.
- **Security by Design**: Strict CSP (`script-src 'self'`, `withGlobalTauri: false`), zero `shell`/`opener`/`fs`/`http` plugins, ID-only app launching validated against four Windows Known Folder roots in Rust, and crash-safe atomic JSON persistence with `.bak` backups.

### Installation & Usage

- **Installer (Recommended)**: Run `格间 Gejian_1.0.0_x64-setup.exe` (Per-User NSIS installer, Simplified Chinese & English, no admin rights required).
- **Portable**: Extract `gejian_1.0.0_x64-portable.zip` and run `gejian.exe` (requires WebView2 Runtime, preinstalled on most Windows 10/11 systems).
- **Default Hotkey**: `Ctrl+Shift+Space` (customizable in the top-right **Settings** panel).

### Known Limitations & License

- Scans `.lnk` shortcuts from Desktop and Start Menu only (UWP / Microsoft Store apps are not scanned in v1.0.0).
- Unsigned open-source binaries may trigger Windows SmartScreen; verify the release SHA-256 checksum and choose **More info → Run anyway**, or build directly from source (`pnpm install && pnpm tauri build`).
- Licensed under the [MIT License](LICENSE) © 2027 caiyudawang.
