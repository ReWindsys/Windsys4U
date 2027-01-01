# AGENTS.md — Windsys For You 根目录规范

本文件为 AI 编码助手在本仓库工作时必须遵守的总约定。修改特定子目录前，请先阅读对应子目录下的 `AGENTS.md`（若存在）。

## 仓库模块地图
- `Build.ps1`：主构建入口（委托 `windsys-cli.exe build` 的薄 PowerShell 包装器，支持 `-IsoPath` / `-MountedDrive` / `-WimPath` / `-DryRun` / `-AutoElevate`）。
- `Update-Packs.ps1`：下载/打包入口（委托 `windsys-cli.exe update` 的薄 PowerShell 包装器，支持 `-SkipDownload` 离线重打包）。
- `crates/windsys-core/`：核心原生 Rust 引擎（包含 `schema.rs` 公共契约模块、编码/模板、工具探测、配置分支、Appx 反向差集、WIM XML 解析、零挂载扫描器、离线注册表、WTDR.Pack/工具箱构建与 `WindsysTools+` 状态探测、三合一与 `WTDR.Pack`/脚本导入、自动代理探测与解析、`pack_manager/` 子模块化的并发更新与替换引擎、`wim_engine/` 子模块化的 DISM `0xC1420117` 自动恢复校验 + 6 阶段构建管道 + 提权自检，以及双单向命名管道 IPC）。
- `crates/windsys-cli/`：原生命令行入口 `windsys-cli.exe`（`build` / `scan` / `check-updates` / `update` / `replace-pack` / `replace-toolbox` / `import` [含只读旧版 `tis-ini` 迁移分析] / `tools` / `tools-plus-manifest` / `test-elevated`）。
- `crates/windsys-deploy/`：原生 Win32 GUI 接管守护 `windsys-takeover`（本地编译后暂存至 `runtime/wtdr/WindsysTakeover.exe`，不入 Git 跟踪，不参与 `Set-AppVersion.ps1` 同步版本号滚动，也不对外输出版本号）。
- `deploy/`：永久保留并注入目标系统的 PowerShell 部署与桌面优化脚本（含共享辅助库 `Common-OptLib.ps1`、`Apply-DeployOpt.ps1`、`Apply-DesktopOpt.ps1`、`Show-OutDateWarning.ps1`，由 `MODERNOPT_DEPLOY_SCRIPTS` 白名单控制注入）。
- `catalog/`：单一数据源 YAML 目录（`appx` / `options-help` / `tweaks` / `packs` / `toolbox`）。
- `profiles/`：声明式构建预设 YAML（`pro-standard.yaml`、`pro-ltsc-like.yaml`）。
- `runtime/`：Git 跟踪的第三方轻量运行二进制（单文件 < 2 MB，总计约 7.19 MB；本仓自研编译产物 `WSHub.exe`、`WebView2Loader.dll` 与 `WindsysTakeover.exe` 已移出 Git，通过 `scripts/Build-RuntimeBinaries.ps1` 或 CI/Release 构建；`runtime/tis/tis.exe` 已于 Phase 3 M3 彻底退役）。
- Release 开箱即用分发布局：根目录放置 `Windsys Studio.exe` 与 `windsys-cli.exe`（MSVC 静态 Release 无需 `WebView2Loader.dll`，本地 MinGW GNU 产物随附该 DLL；均本地忽略不入 Git 源码树），`WSHub.exe` 位于 `runtime/wshub/`（MSVC 静态构建无需 `WebView2Loader.dll`，本地 MinGW GNU 产物附带）；`assets/` 仅跟踪约 5.84 MB 必需 ESD 提取基础资产（已移除 `Win32Calc_X64_Pack.7z` 跟踪）。
- `scripts/`：启动、自研运行时构建（`Build-RuntimeBinaries.ps1`）、可选 Git Hooks 安装（`Install-GitHooks.ps1`）、工具链安装、同步版本号（含 `Cargo.lock`，仅 Studio / CLI / Core）、自包含资产迁移与提权管道验证脚本。
- `tests/`：非管理员双引擎（PS 5.1 / PS 7）回归测试 + Rust 工作区与 Studio 单测调用。
- `apps/windsys-studio/`：独立 Tauri v2 桌面配置器（进程内直连 `windsys-core`，通过双单向命名管道驱动静默 UAC 提权工作进程，并通过类型化 `UpdateEvent` 事件通道接收检查/更新状态；后端命令拆分在 `src-tauri/src/commands/`，前端状态拆分在 `src/store/` 下的域 Hook 与 Context）。
- `apps/wshub/`：独立 Tauri v2 `WSHub.exe` 忠实复刻版。
- `.github/`：CI 与 Release 工作流。

## 强制编码规范（字节级）
- 所有 `.ps1` 文件：**必须 UTF-8 with BOM**（Windows PowerShell 5.1 中文解析硬要求）。
- 生成的 `WTDR_Config.ini`、`WTDR_SysOpt.ini`、`Windsys.ini`、`unattend.xml`、`.yaml`、`.json`、`.md`：**UTF-8 without BOM**。
- `Pack_Config.ini`、`@@Pack@@\Config.ini` 与包内 `install*.cmd`：**GBK（CP936）+ CRLF**。

## 不可破坏的安全与质量不变量
1. **绝对禁止触碰原版只读 ESD**：不得修改、移动或删除工作区根目录的原版参考 `.esd` 文件。
2. **禁止危险系统优化**：绝不禁用 `defragsvc` / `ScheduledDefrag`（保护 SSD TRIM），绝不清空 `BootExecute`，绝不禁用 `mpssvc` 服务（仅关闭防火墙配置档）。
3. **欧盟 DMA 安全边界**：仅通过纯注册表 `DeviceRegion` 实现，绝不修改签名系统文件 `IntegratedServicesRegionPolicySet.json`。
4. **运行库与脚本安全**：VC++ AIO 绝不使用 `/aiR` 参数；目标镜像绝不携带 `.vbs` 脚本；不重新引入旧版 .NET Framework 3.5 或 `gsudo`。
5. **仓库卫生扫描红线**：`tests/Test-Workflow.ps1` 会对所有活跃 `.ps1`/`.yaml`/`.yml`/`.ts`/`.css`/`.html`/`.rs`/`.json`/`.md` 执行正则表达式扫描，禁止出现旧版 .NET Framework 3.5 特性名与已清理的旧版发行代号。撰写文档或注释时也必须避开这些字面量。

## PowerShell 5.1 常见陷阱
- 在 `$ErrorActionPreference = 'Stop'` 下，外部命令加 `2>&1` 只要输出 stderr 就会抛终止异常；必须用 `$prevEap` 临时切为 `Continue` 并在 `finally` 还原。
- `Get-ChildItem -LiteralPath <dir> -Recurse -Include '*.exe','*.msi'` 在 PS 5.1 中会忽略 `-Include`；必须改用 `Where-Object { $_.Extension -in '.exe', '.msi' }`。
- 本机脚本调用禁止假定存在 POSIX shell（无 `&&`/`||`）。

## 提权与验证流程
- 修改任意 `.ps1` / `.yaml` / Rust 核心逻辑后，必须同时通过：
  - `cargo test --workspace`
  - `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1`
  - `pwsh -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1`
- 修改 `crates/windsys-core/src/offline_reg/`、`wim_engine/`、`ipc.rs` 或提权相关逻辑后，可通过 Windows 11 原生 `sudo` 运行真实提权管道测试（会触发桌面 UAC 确认）：
  - `sudo .\target\release\windsys-cli.exe test-elevated`（或 `sudo powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Test-ElevatedPipeline.ps1`）
- 修改 `apps/windsys-studio/` 或 `apps/wshub/` 前端时，必须先查阅并使用 **Modern Web Guidance** 规范，再执行 `npm run build`、`npx tauri build --no-bundle` 并对实机窗口截图进行视觉检查。
- 涉及目标系统部署链、离线注册表策略或 Win10/Win11 新版本发布前验收时，按 [`docs/guides/VM_E2E_VERIFICATION_GUIDE.md`](docs/guides/VM_E2E_VERIFICATION_GUIDE.md) 执行 VirtualBox 5 阶段全自动端到端实测验收（`Admin`、`NewAccount`、`OSUpdate` 与只读 Hive 审计）。

## Git 分支与合并约束
- 日常开发、外部贡献者 PR 与 Dependabot 自动更新一律面向 **`dev`** 分支；严禁直推受 Ruleset `Protect main`（ID `31031281`，必过检查为 `enforce-main-pr-source` 与 `ci-gate`）保护的 `main` 分支。
- **合并策略**：短期主题/Dependabot 分支合入 `dev` 推荐使用 **Squash Merge**；长期分支 `dev → main` **必须使用 `--no-ff` 真合并 PR**（严禁 `--ff-only` 覆盖或对长期分支使用 Squash Merge，以免丢失共同基点、引发反复冲突或使发版 Tag 与 `main` 脱节），并保持仓库 `delete_branch_on_merge = false`。
