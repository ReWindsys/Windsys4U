# .github/ — GitHub Actions CI/CD 工作流

| 工作流 / 配置 | 触发条件 | 主要任务 |
| :--- | :--- | :--- |
| [workflows/ci.yml](workflows/ci.yml) | Push (`main` / `dev`)、Pull Request | 启用 `permissions: contents: read`、`concurrency` 取消过期跑与 `rust-cache`/`npm` 缓存。4 个任务：1) `rust-core-and-cli`（`clippy -D warnings` + `cargo test --workspace` + 编译 `windsys-cli`/`WindsysTakeover` + `--check` 冒烟 + 上传临时 Artifact）；2) `build-wshub`（`clippy -D warnings` + WSHub Rust 单测 + 编译 `WSHub` + `--info` 冒烟 + 上传临时 Artifact）；3) `build-windsys-studio`（`clippy -D warnings` + Studio Rust/TS 单测 + 前端构建 + `npx tauri build --no-bundle`）；4) `powershell-tests`（复用 Artifact 中的 CLI/`WindsysTakeover`/`WSHub`，在 PS 5.1 与 PS 7 双引擎运行 `tests/Test-Workflow.ps1 -SkipCargoTests -SkipNodeTests`，消除重复编译与 3 倍重复测试） |
| [workflows/release.yml](workflows/release.yml) | 推送 `v*` 标签 / 手动 `workflow_dispatch`（默认 `dry_run=true`） | 校验不可变 CalVer 标签格式（`^v\d{2}\.\d{1,2}\.\d+(\.\d+)?$`）与 `Set-AppVersion.ps1 -Check`（含 `Cargo.lock`）；采用 MSVC 静态 CRT（`+crt-static`）与 `WebView2LoaderStatic.lib` 编译 CLI、`WindsysTakeover`、`WSHub` 与 `Windsys Studio`；**在新编二进制全部就位后**执行双引擎 `Test-Workflow.ps1 -SkipCargoTests -SkipNodeTests` 门禁；使用 `7z` 打包核心 ZIP、复用上一 Release 的 `WindsysTools+.zip`、产出 `SHA256SUMS.txt` 并保留 `<!-- windsys-app-version: X.Y.Z -->` 自动生成带体积与 SHA-256 的校验表（dry-run 仅上传 Artifact 不发布正式 Release） |
| [dependabot.yml](dependabot.yml) | 每周 | 按生态分组检查 `github-actions`、根目录与双 Tauri 应用的 `cargo` / `npm` 依赖更新 |

社区模板位于 `ISSUE_TEMPLATE/`（含 `config.yml` 安全报告引导）与 `PULL_REQUEST_TEMPLATE.md`。
