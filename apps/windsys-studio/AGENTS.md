# AGENTS.md — `apps/windsys-studio/` 开发约定

修改 `Windsys Studio` 前请同时遵循 [apps/AGENTS.md](../AGENTS.md)、根目录 [AGENTS.md](../../AGENTS.md) 与 [docs/design/](../../docs/design/README.md)。

## 后端约定（`src-tauri/src/`）
1. **进程内直连 `windsys-core`**：`Cargo.toml` 直接依赖 `windsys-core = { path = "../../../crates/windsys-core" }` 与 `serde_json` `preserve_order`；除 `preview_outdate_dialog` 预览 `deploy/Show-OutDateWarning.ps1` 外，其余扫描、导入、并发更新检测/下载替换与构建任务全部原生执行，零 PowerShell 胶水脚本。
2. **静默 UAC 提权与双单向命名管道 IPC**：
   - `main.rs` 在初始化 Tauri / WebView2 之前拦截 `--elevated-build --pipe <base> --request <req.json>` 进入无窗工作进程模式；
   - `launch_elevated_build` 创建 `PipeServer`（`<base>-ev` 事件上行 + `<base>-ctl` 取消下行）并以 `SW_HIDE` 调用 `ShellExecuteW("runas")`，若用户取消 UAC 则立即 `drop(server)` 避免阻塞；
   - `runner.rs` 的 `TaskRegistry` 统一管理 `AtomicToken(Arc<AtomicBool>)` 与 `Pipe(PipeCancelSender)` 取消机制。
3. **Windows 路径卫生**：
   - `workspace.rs` 复用 `windsys_core::profiles` 管理配置与分支读写，剥离 `\\?\` 长路径前缀后再存入 `AppState`；偏好设置 `StudioPrefs` 持久化于 `%LOCALAPPDATA%\WindsysStudio\studio-prefs.json`。
4. **无 UI `DryRun` 与工具链一键修复**：`run_workflow_task` 仅接受 `"check_updates"` / `"rebuild_toolbox"` / `"update_tools"` / `"update_packs"` / `"update_toolbox"` / `"update_all"`，`import_local_tool` 支持将本地 `.exe`（及同目录 `7z.dll`/`libwim*.dll`）导入 `tools\`；`generate_build_command` 不暴露 `dry_run` 参数，`windsys-cli.exe build --dry-run`（及 `Build.ps1 -DryRun`）仅保留给命令行与自动化测试。
5. **工具与运行库探测**：复用 `windsys_core::tools::find_workflow_tools`；`rustEngine` 恒为 `true`，`wshubBuilt` 通过 PE 导入表检测（`pe_imports_dll`）校验 `WSHub.exe`：MSVC 静态构建仅需 `WSHub.exe`，仅当二进制动态导入 `WebView2Loader.dll`（MinGW GNU 构建）时同时要求同目录存在该 DLL。
6. **配置文件名安全**：所有 `profiles/` 读写必须先经 `safe_profile_path`；外部快照 `read_external_profile` / `parse_profile_yaml` 仅做只读解析并校验 `meta` 与 `appx` 节点。
7. **原生桌面能力**：保持 `decorations: true`（Win11 原生标题栏 + Snap 分屏），通过 `set_window_theme` 同步明暗主题；`reveal_in_explorer` 校验路径存在后调用 `explorer.exe`。

## 前端约定（`src/`）
1. **技术栈**：`React 19 + TypeScript + Tailwind CSS v4 + Radix UI 无头基元 + lucide-react`；零外链 CDN/字体，严格遵守 `tauri.conf.json` 的 CSP（禁止 `index.html` 内联 `<script>`）。
2. **设计令牌与主题**：所有颜色/圆角/动效统一引用 `src/styles/tokens.css` 与 `globals.css`（`@theme inline`），深浅主题均支持 `light-dark()` 与 `prefers-color-scheme` 回退；动效严格遵守 `prefers-reduced-motion`。
3. **组件边界**：通用交互基元统一放在 `src/components/ui/`；禁止使用 `window.prompt` / `window.confirm` / 原生 `<select>` 替代 Radix `Dialog` / `Select` / `ContextMenu`。
4. **6 步架构与全局拖拽**：`SourceStep` 是源镜像路径与配置快照载入入口；`onDragDropEvent` 驱动全局 `DragDropOverlay` 区分 `.iso/.wim/.esd`、`.yaml` 快照与安装包/文件夹。
5. **状态与偏好卫生**：响应式窗口收窄（`< 1120px`）不得覆写持久化 `prefs.sidebarCollapsed`；`window.onCloseRequested` 必须保留未保存更改拦截。
6. **验证要求**：修改后必须运行 `npm.cmd run build`、`cargo test --lib`、`npx.cmd tauri build --no-bundle`，启动 release exe 核验深色/浅色与 `960×640` 最小窗口实机截图。
