# .github/ — GitHub Actions CI/CD 工作流

| 工作流 | 触发条件 | 主要任务 |
| :--- | :--- | :--- |
| [workflows/ci.yml](workflows/ci.yml) | Push (`main`/`master`)、Pull Request | 4 个任务：1) `rust-core-and-cli`（`cargo test --workspace` + `windsys-cli` release + `WindsysTakeover` release 与 `--check` 冒烟）；2) `powershell-tests`（构建 CLI 与 `WindsysTakeover` 后在 Windows PowerShell 5.1 与 PowerShell 7 双引擎运行 `tests/Test-Workflow.ps1`）；3) `build-wshub`（编译 `WSHub` 并以 stdout 重定向执行 `--info` 冒烟）；4) `build-windsys-studio`（`cargo test --lib --no-default-features` + 前端构建 + `npx tauri build --no-bundle`） |
| [workflows/release.yml](workflows/release.yml) | 推送 `v*` 标签 | 校验 `Set-AppVersion.ps1 -Check`（Studio / CLI / Core 同步版本号，独立于 CalVer 标签、`WSHub` 与无版本号的 `WindsysTakeover`），采用 MSVC 静态 CRT 与静态 WebView2Loader 编译 `windsys-cli.exe`、`WindsysTakeover.exe`、`WSHub`（同步至 `runtime/wshub/`）与 `Windsys Studio`，组装扁平根目录层级的开箱即用核心包 `Windsys-For-You-<tag>-win-x64.zip`（含 `Windsys Studio.exe`、`windsys-cli.exe`、`runtime/wshub/WSHub.exe`、`runtime/wtdr/WindsysTakeover.exe`、`tools/wimlib/`）并发布至 GitHub Release；离线补充包 `WindsysTools+.zip` 无版本号，后续发版自动从上一 Release 复用挂载 |

社区模板位于 `ISSUE_TEMPLATE/` 与 `PULL_REQUEST_TEMPLATE.md`。
