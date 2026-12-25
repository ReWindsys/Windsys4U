# .github/ — GitHub Actions CI/CD 工作流

| 工作流 | 触发条件 | 主要任务 |
| :--- | :--- | :--- |
| [workflows/ci.yml](workflows/ci.yml) | Push (`main`/`master`)、Pull Request | 4 个任务：1) `rust-core-and-cli`（`cargo test --workspace` + release 构建）；2) `powershell-tests`（构建 CLI 后在 Windows PowerShell 5.1 与 PowerShell 7 双引擎运行 `tests/Test-Workflow.ps1`）；3) `build-wshub`（编译 `WSHub` 并以 stdout 重定向执行 `--info` 冒烟）；4) `build-windsys-studio`（`cargo test --lib --no-default-features` + 前端构建 + `npx tauri build --no-bundle`） |
| [workflows/release.yml](workflows/release.yml) | 推送 `v*` 标签 | 采用 MSVC 静态 CRT 与静态 WebView2Loader 编译 `windsys-cli.exe`、`WSHub`（同步至 `runtime/wshub/`）与 `Windsys Studio`，组装扁平根目录层级的开箱即用核心包 `Windsys-For-You-<tag>-win-x64.zip`（含 `Windsys Studio.exe`、`windsys-cli.exe`、`runtime/wshub/WSHub.exe`、`tools/wimlib/`，MSVC 静态构建无需 `WebView2Loader.dll`）并发布至 GitHub Release；离线补充包 `WindsysTools+.zip` 无版本号（由 `scripts/Pack-WindsysToolsPlus.ps1` 生成并与核心包层级对齐），后续发版会自动从上一 Release 复用挂载 |

社区模板位于 `ISSUE_TEMPLATE/` 与 `PULL_REQUEST_TEMPLATE.md`。
