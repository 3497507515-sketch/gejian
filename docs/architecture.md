# 格间 Gejian 架构设计与安全基线

## 1. 项目目标

**格间 Gejian**（包名 `gejian`，标识符 `com.caiyudawang.gejian`，MIT 许可证）是一个面向 Windows 10/11 的轻量级桌面启动台应用，提供类似 macOS Launchpad / 手机桌面的全屏图标墙体验，支持通过图标网格、文件夹整理、拼音检索与全局快捷键快速定位和启动本地应用程序。

> 交互思路参考 DesktopGo（未使用其代码、名称或素材），全部代码、原创图标与工程架构均从零独立设计与实现。

技术栈固定为 **Tauri 2 + Vue 3 + TypeScript + Rust**，包管理器采用 **pnpm**。当前已达 **v1.0.0（阶段 4 发布准备完成）**：涵盖快捷方式扫描与 96×96 高 DPI 图标提取、无边框全屏多屏覆盖与原生亚克力/云母背景、四档图标动态分页与跨页拖拽合并文件夹、离线拼音搜索、全局快捷键与系统托盘、手动启动直显与 `--autostart` 自启静默、毛玻璃设置面板、原子化配置持久化（含旧数据目录与旧自启项平滑迁移），以及 Per-User 中英双语 NSIS 安装包与便携版构建流水线。

---

## 2. 版本范围界定

### 2.1 第一版核心范围（MVP）

第一版仅聚焦于高频核心启动体验：

1. **快捷方式扫描**（阶段 1a 已完成）：扫描用户桌面、公共桌面与开始菜单目录中的 `.lnk` 快捷方式。
2. **全屏覆盖与分页网格**（阶段 3a 已完成）：无边框全屏铺满鼠标所在显示器（含任务栏区域），采用 `window-vibrancy` 原生亚克力/云母效果并在不支持时回退半透明深色背景；按固定图标尺寸与间距动态计算每页行列数，支持页码点、滚轮/触控板横滑、方向键与拖拽悬停左右边缘 0.6 秒跨页翻页。
3. **拖拽排序与文件夹**（阶段 2a/2b/3a 已完成）：支持基于 Pointer Events 的顶层与跨页拖拽重排、拖入中心热区合成一级文件夹、拖入已有文件夹、展开面板改名/子应用重排/拖出移回顶层、剩 1 个应用自动解散。
4. **点击启动**（阶段 1a/3a 已完成）：点击图标由 Rust 后端按编号 `id` 校验后安全拉起对应应用程序，启动成功后自动隐藏启动台。
5. **搜索与拼音搜索**（阶段 2a/2b 已完成）：支持原名、全拼连写、首字母与英文多词首字母即时过滤（前缀优先，覆盖文件夹内应用并展示所属文件夹标签）。
6. **快捷键呼出**（阶段 1b 已完成）：通过全局快捷键（默认 `Ctrl+Shift+Space`）切换显示/隐藏。
7. **系统托盘与单实例**（阶段 1b 已完成）：常驻系统托盘，提供显示/隐藏、开机自启同步勾选与退出入口；关闭窗口隐藏到托盘；重复启动唤起已有窗口。
8. **布局与设置持久化**（阶段 1b/2b 已完成）：`layout.json` 已升级至 `schema_version: 2`（支持 v1 自动迁移并保留 `.bak`），采用原子写入、`.bak` 备份与损坏留档恢复。

### 2.2 明确不做（Non-Goals）

为保持轻量、离线与低攻击面，第一版及当前规划中明确排除以下功能：

- AI 自动整理与云端智能分类
- Everything 全盘文件搜索集成
- 在线壁纸下载与远程主题商店
- 应用内自动更新器

---

## 3. 分层与模块规划

项目严格遵循「前端纯展示、后端掌权力」的职责隔离原则：

- **前端层（`src/`，Vue 3 + TypeScript）**
  - `App.vue`、`components/`（`AppTile.vue`、`FolderTile.vue`、`FolderOverlay.vue`、`SettingsOverlay.vue`）与 `composables/useGridDrag.ts`：负责全屏毛玻璃舞台、居中置顶毛玻璃搜索框、分页网格与页码指示点、跨页边缘拖拽提示、2×2 文件夹预览与缩放展开面板、设置面板（快捷键录制、四档图标大小、三档背景效果、启动后隐藏、开机自启）、淡入淡出缩放过渡（尊重 `prefers-reduced-motion`）与点击空白隐藏。
  - `apps.ts` / `drag.ts` / `layout.ts` / `pagination.ts` / `settings.ts` / `ipc.ts`：纯逻辑模块与受限 IPC 封装；严禁前端直接接触本地文件系统路径、环境变量、进程执行、注册表或外部网络。
- **后端层（`src-tauri/src/`，Rust + Tauri 2）**
  - `scanner.rs`：通过 Windows `SHGetKnownFolderPath` 扫描四大白名单根目录，用 `IShellLinkW` 解析目标路径与启动参数，按「目标路径 + 启动参数」去重（桌面优先）、过滤卸载条目、生成 16 位 SHA-256 稳定 `id`。
  - `icon.rs`：通过 Windows Shell（`IShellItemImageFactory` + `SHGetFileInfoW` 兜底）提取 96×96 高 DPI PNG 图标并反预乘编码为 `data:image/png;base64,...`，失败时回退内置占位图。
  - `launcher.rs`：按严格顺序校验 `id`、白名单根目录逐组件包含关系与 `.lnk` 文件属性，校验通过后调用 `ShellExecuteW` 启动。
  - `storage.rs`：统一管理 `app_data_dir`（`%APPDATA%\com.caiyudawang.gejian`）下的 `layout.json` 与 `settings.json`，实现原子写入、`.bak` 备份、`.corrupt.<timestamp>` 损坏留档恢复，以及从旧目录 `com.launchpadrust.desktop` 的只读复制迁移（保留旧目录不删）。
  - `autostart.rs`：封装开机自启注册（显式名称 `gejian` + `--autostart`），在查询/启用/禁用时自动检测并清理旧名称 `launchpad-rust` 残留项，避免双份自启。
  - `window_ctrl.rs`：判定鼠标所在显示器物理边界（含任务栏）并全屏铺满，调用 `window-vibrancy` 应用原生亚克力/云母效果并在不支持时安全回退。
  - `tray.rs` & `lib.rs`：首位注册单实例插件、注册全局快捷键与开机自启插件、管理系统托盘菜单及 `gejian://` 主窗口显现/隐藏动画事件。

---

## 4. 安全硬约束（后续开发必须遵守）

以下五条约束属于项目不可妥协的安全基线，**任何后续阶段不得为图方便而放宽或绕过**：

1. **严格内容安全策略（CSP）**
   - `src-tauri/tauri.conf.json` 中必须保持严格的 `app.security.csp` 配置，严禁将 `csp` 设为 `null`。
   - 禁止加载任何远程脚本、远程图片、远程样式或远程字体；仅允许同源本地资源（`'self'`）与 Tauri 内部 IPC 通道（`connect-src ipc: http://ipc.localhost`）。
   - 禁止出现通配符 `*`、`https:`、非 IPC 的 `http:`、`'unsafe-eval'`；仅开出两处窄口子并由守门测试精确锁定：① `img-src` 放行 `data:` 用于渲染后端提取的本地 PNG 图标，其余指令严禁 `data:`；② 阶段 2a 仅对 `style-src` 放行 `'unsafe-inline'` 用于 Pointer Events 拖拽浮层与让位动画的动态内联位移样式（`transform`），`script-src` 保持严格 `'self'` 且其余所有指令继续严禁 `'unsafe-inline'`；必须保持 `app.withGlobalTauri` 为 `false`，且不开启 `dangerousDisableAssetCspModification`。
2. **Capabilities 最小权限原则**
   - 严禁在 Rust（`Cargo.toml`）或前端（`package.json`）引入 `shell`、`opener`、`fs`、`http` 等高危插件。
   - 前端不得拥有执行系统命令、打开任意路径/URL、读写任意本地文件或访问外部网络的权限。
   - `global-shortcut`、`autostart` 等官方插件仅在 Rust 侧注册与调用，默认不对前端开放任何插件权限。
   - `core:*` 权限严格限制为仅在需要后端事件通知前端时允许 `core:event:allow-listen` 一项，严禁引入 `core:default` 或 `core:window:*` 等宽泛权限。
   - 后续每新增一个暴露给前端的 Tauri 命令，都必须先加入 `src-tauri/build.rs` 的 `AppManifest::commands` 白名单，并在 `src-tauri/capabilities/` 中逐个显式授权。
3. **前端启动应用只传编号 `id`、不传路径**
   - 前端点击启动应用时，**只能传递由后端生成并下发的应用编号 `id`**，严禁向后端传递文件路径、可执行文件名、命令行参数或协议 URI。
   - Rust 后端收到 `id` 后，必须在自身扫描建立的可信索引中查询对应条目，并依次校验：
     1. `id` 存在于当前索引中；
     2. 解析并规范化后的快捷方式路径仍位于允许的白名单根目录（用户/公共桌面、用户/公共开始菜单）之下，无目录穿越或同前缀目录伪造；
     3. 目标文件当前存在且文件类型属于 `.lnk` 快捷方式；
   - 校验全部通过后，方由 Rust 侧调用 `ShellExecuteW` 启动应用；任何来自前端的原始路径或附加参数一律拒绝。
4. **单实例插件必须第一个注册**
   - `tauri-plugin-single-instance` 必须是 `tauri::Builder::default()` 上第一个调用 `.plugin(...)` 注册的插件，确保重复启动进程在初始化其他资源前被立即拦截并转发给已运行实例。
5. **守门测试不可随意放宽**
   - `src-tauri/tests/security_baseline.rs` 与前端 `src/__tests__/smoke.test.ts` 是项目安全基线的自动化守门测试。
   - 修改或放宽守门测试等同于放宽系统安全策略，必须经过专项安全评审，绝不允许为了临时让功能或开发环境跑通而删除断言或注释测试。

---

## 5. 布局与设置持久化要求

布局与设置持久化由 `src-tauri/src/storage.rs` 统一负责，严格遵守以下可靠性与原子性规范：

1. **文件位置与结构版本**
   - 统一存放于 Tauri 应用数据目录（`app_data_dir`）下：
     - `layout.json`（`schema_version: 2`）：`{ "schema_version": 2, "items": [{ "type": "app", "id": "<app_id>" }, { "type": "folder", "id": "folder-<16hex>", "name": "文件夹名", "children": ["<app_id>", ...] }] }`
     - `settings.json`（`schema_version: 2`）：`{ "schema_version": 2, "hotkey": "ctrl+shift+space", "icon_size": 96, "background_effect": "acrylic", "hide_on_launch": true }`
   - 读到旧版 `schema_version: 1` 的 `layout.json` 或 `settings.json` 时自动迁移至 v2（缺失字段补默认值）并原子写回，原 v1 文件自动保留在对应的 `.bak` 备份中。
   - JSON 顶层必须包含显式的 `schema_version` 字段，用于未来结构演进时的兼容性判断与迁移。
2. **原子写入流程**
   - 写入时严禁直接截断覆写原文件，必须按以下顺序执行：
     1. 在目标文件所在**同一目录**下创建临时文件（`<file>.tmp.<pid>.<ns>`）；
     2. 将序列化后的完整 JSON 写入临时文件；
     3. 调用 `flush()` 与 `sync_all()` 确保数据完整刷入磁盘；
     4. 若原文件存在，先将当前有效旧文件以同样刷盘方式保留为上一版备份（`<file>.bak`）；
     5. 使用同分区原子重命名替换目标文件。
3. **损坏检测与回退恢复**
   - 读取时若主文件缺失、JSON 语法损坏或 `schema_version`/内容校验失败，自动回退读取 `.bak`。
   - 若主文件与 `.bak` 均不可用，则回退默认值以保证应用正常启动。
   - **禁止直接覆盖损坏的文件**：在回退或重建前，必须先将损坏文件改名留档（`<file>.corrupt.<timestamp>`），以便后续排查与人工恢复。
   - **离线应用 id 保留与布局严格校验**：扫描写回 `layout.json` 时，暂时不存在的离线应用 `id` 不返回给前端，但会在落盘文件中保留（原本在某文件夹内的放回同一文件夹，若文件夹已不存在则追加到顶层末尾；原本在顶层的追加到顶层末尾）；前端提交 `save_layout(items)` 必须满足：① 每个当前在线应用 `id` 在顶层或文件夹内恰好出现一次（不重不漏、无未知 `id`）；② 文件夹 `children` 只能是应用 `id`，严禁嵌套文件夹与空文件夹；③ 文件夹 `id` 满足 `folder-` + 16 位小写十六进制且全局唯一；④ 文件夹名去空白后 1–30 字符且不含控制字符。任一校验失败即拒绝写入且不改动原文件。

---

## 6. 设置项清单与校验规则

所有用户偏好均通过白名单命令 `update_settings(partial)` 提交（`PartialSettings` 启用 `#[serde(deny_unknown_fields)]`，拒绝任何未知字段），由 Rust 后端校验后原子写入 `settings.json`（`schema_version: 2`），前端严禁直接写文件；开机自启继续通过独立的 `set_autostart(enabled: bool)` 写入 Windows 注册表（附带 `--autostart` 启动参数，用以区分自启静默托盘与手动启动直接全屏显示）。

| 字段名 | 类型 | 默认值 | 允许范围与校验规则 | 生效与异常回退机制 |
| --- | --- | --- | --- | --- |
| `hotkey` | `string` | `"ctrl+shift+space"` | 禁止控制字符、长度 1–64；必须包含至少一个修饰键（`ctrl`/`alt`/`shift`/`super`）与一个有效主键（禁止纯修饰键、无修饰键普通键与 `Esc`），且能被 `tauri-plugin-global-shortcut` 解析 | 修改时先尝试注册新快捷键，成功并原子落盘后再注销旧快捷键；注册冲突或落盘失败均完整回滚，旧快捷键与磁盘文件保持不变。录制期间通过 `gejian://hotkey-toggle` 屏蔽触发隐藏 |
| `icon_size` | `u32` | `96` | 仅允许 `64` / `80` / `96` / `112` 四档 | 切换后前端按对应单元格与图标尺寸立即重新计算行列并稳页重排 |
| `background_effect` | `string` | `"acrylic"` | 仅允许 `"acrylic"` / `"mica"` / `"fallback"` 三值（忽略大小写并规范化为小写） | 切换时先清理旧毛玻璃状态再即时应用目标效果；若当前系统不支持目标效果自动降级并通过状态告警上报，绝不白屏或全透明 |
| `hide_on_launch` | `bool` | `true` | 严格布尔值 | 为 `true` 时应用启动成功后自动平滑隐藏启动台；为 `false` 时启动后保持启动台开启 |

**单字段降级策略**：启动读取 `settings.json` 时，仅当文件语法损坏或 `schema_version` 既非 1 也非 2 时才整文件归档为 `.corrupt.<timestamp>` 并尝试 `.bak`；若某个配置项出现非法值（如未知档位、未知背景效果或无法解析的快捷键），仅将该字段回退为默认值、保留其余合法字段，通过 `AppStatus.settings_warnings` 向前端报告告警，并原子写回修复后的 v2 配置（旧文件留 `.bak`）。
