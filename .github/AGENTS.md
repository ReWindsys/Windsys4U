# AGENTS.md — `.github/` 开发约定

1. **双引擎 CI 守门**：`ci.yml` 必须持续覆盖 `powershell.exe`（5.1）与 `pwsh`（7）两项测试任务，不得仅保留其一。
2. **GUI 冒烟标准**：`WSHub` 与 `WindsysTakeover` 都是 `windows_subsystem = "windows"` 应用，CI 冒烟中必须使用 `Start-Process -RedirectStandardOutput` 读取 `--info` / `--check` JSON；`WindsysTakeover` 不对外暴露版本号，断言不得校验 `version` 字段。
3. **发版产物完整性**：`release.yml` 须先通过 `scripts/Set-AppVersion.ps1 -Check`（仅校验 Studio / CLI / Core），并采用 MSVC 静态 CRT（`+crt-static`）与 `WebView2LoaderStatic.lib` 构建，发布包中的 `Windsys Studio.exe`、`runtime/wshub/WSHub.exe` 与 `runtime/wtdr/WindsysTakeover.exe` 无需 `WebView2Loader.dll`（且构建步骤会自动清理旧的 GNU `WebView2Loader.dll`）；仅当使用 MinGW GNU 工具链构建时才需随附同目录 `WebView2Loader.dll`。
4. **保持与本地行为一致**：修改 Node/Rust 版本、Tauri 特性或构建脚本路径时，必须同步验证根目录 `README.md` 与 `apps/*/README.md`。
5. **禁止在 `.github/` 下创建 `README.md`**：GitHub 会优先将 `.github/README.md` 作为仓库主页 README 覆盖根目录 `README.md`；工作流说明统一维护在 `.github/WORKFLOWS.md`。
