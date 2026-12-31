# scripts/ — 辅助启动、工具链、构建、资产迁移与提权验证脚本

原 `Invoke-CustomImport.ps1`、`Invoke-ImageScan.ps1`、`Invoke-PackageManager.ps1` 已随核心引擎迁移至 Rust（`crates/windsys-core` + `crates/windsys-cli`）退役。

| 脚本 | 是否需要管理员 | 用途 |
| :--- | :--- | :--- |
| `Launch-Studio.ps1` | 否 | 启动 `Windsys Studio`（优先探测根目录 `Windsys Studio.exe`，其次 `apps\windsys-studio\src-tauri\target\release\`）并注入 `WINDSYS_FOR_YOU_ROOT` / `WINDSYS_WORKFLOW_ROOT`（支持 `-Dev`） |
| `Build-RuntimeBinaries.ps1` | 否 | 从源码一键编译并暂存不入 Git 的本仓运行时产物：`windsys-cli.exe`、`runtime\wtdr\WindsysTakeover.exe` 与 `runtime\wshub\WSHub.exe`（支持 `-SkipCli` / `-SkipTakeover` / `-SkipWshHub`） |
| `Install-GitHooks.ps1` | 否 | 显式启用或卸载仓库共享 Git Hooks（`.githooks/pre-commit` 与 `.githooks/commit-msg`；支持 `-Uninstall`） |
| `Install-DevToolchain.ps1` | 仅安装 VS Build Tools 时需 UAC | 通过 `winget` 安装 Node.js LTS、Rustup 与 Visual Studio 2022 C++ Build Tools |
| `Init-FromOldEsd.ps1` | 否 | 自包含脚本：从旧版参考 ESD 只读迁移核心运行组件至 `runtime/`、无 VBS 改造 `Win32Calc` 并过滤黑名单工具至 `assets/toolbox-legacy/` |
| `Pack-WindsysToolsPlus.ps1` | 否 | 将不入 Git 源码树的 `DirectX 9`、`Win32Calc` 及离线/防抓取/Legacy 工具打包为 **`WindsysTools+.zip`**（`output\WindsysToolsPlus.zip`，默认含全部 24 项，`-OfflineOnly` 仅含 `esd_legacy`/`scrapeOnly`；与核心包根目录层级一致，可跨版本复用） |
| `Set-AppVersion.ps1` | 否 | 校验或同步滚动 `windsys-core`、`windsys-cli`、`Windsys Studio` 及其 `Cargo.lock` 的 SemVer 版本号（独立于 GitHub Release CalVer 标签、`WSHub` 与无版本号的 `WindsysTakeover`） |
| `Test-ElevatedPipeline.ps1` | **是**（推荐 `sudo`） | 薄包装器：调用 `windsys-cli.exe test-elevated`，使用隔离的合成 WIM 与真实二进制注册表 Hive 端到端实测 DISM 挂载/提交、`offline_reg` 补丁、`boot.wim` `LabConfig` 与多卷 `wimlib` ESD 管道 |

## 常用命令
```powershell
# 编译本仓自研运行时产物（CLI / WindsysTakeover / WSHub）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-RuntimeBinaries.ps1

# 启用可选的仓库 Git Hooks
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Install-GitHooks.ps1

# 启动桌面配置器
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Launch-Studio.ps1

# 通过 Windows 11 原生 sudo 运行真实提权管道测试
sudo .\target\release\windsys-cli.exe test-elevated
# 或使用 PowerShell 薄包装：
sudo powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Test-ElevatedPipeline.ps1
```
