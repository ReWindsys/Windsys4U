# .github/ — GitHub Actions CI/CD 工作流

| 工作流 / 配置 | 触发条件 | 主要任务 |
| :--- | :--- | :--- |
| [workflows/ci.yml](workflows/ci.yml) | Push (`main` / `dev`)、Pull Request | 启用 `permissions: contents: read`、`concurrency`（仅对非 `main` 分支取消过期跑，保护 `main` 基线检查不被中断）、`CARGO_PROFILE_RELEASE_LTO=thin` + `codegen-units=16` 与 `shared-key: ci-thin` 独立缓存；Actions 统一升级至 `checkout@v7`、`setup-node@v7`、`upload-artifact@v7`、`download-artifact@v8`。4 个任务：1) `rust-core-and-cli`（`clippy -D warnings` + `cargo test --workspace` + 单次合并编译 `windsys-cli` 与 `WindsysTakeover` + `--check` 冒烟 + 上传临时 Artifact）；2) `build-wshub`（先构建 `dist/` 再以默认特性执行 `clippy -D warnings` / `cargo test --lib` + 编译 `WSHub` + `--info` 冒烟 + 上传临时 Artifact）；3) `build-windsys-studio`（先执行前端单测与构建 `dist/`，再以默认特性执行 Studio Rust `clippy -D warnings` / `cargo test --lib` + `npx tauri build --no-bundle`）；4) `powershell-tests`（复用 Artifact 中的 CLI/`WindsysTakeover`/`WSHub`，在 PS 5.1 与 PS 7 双引擎运行 `tests/Test-Workflow.ps1 -SkipCargoTests -SkipNodeTests`） |
| [workflows/release.yml](workflows/release.yml) | 推送 `v*` 标签 / 手动 `workflow_dispatch`（默认 `dry_run=true`） | 采用 **5-Job 并行扇入架构** 与最小权限（顶层 `contents: read`，仅 `package-and-release` 提升至 `contents: write`）；移除冗余环境变量（复用 `.cargo/config.toml` 的 `+crt-static`）并保留 `lto = true` / `codegen-units = 1` 全量优化与 `shared-key: release-full` 缓存；升级至 `checkout@v7`、`setup-node@v7`、`upload-artifact@v7`、`download-artifact@v8`、`softprops/action-gh-release@v3`。流程：1) `validate` 校验 CalVer 标签、`Set-AppVersion.ps1 -Check` 与 `WSHub` 版本；2) 并行执行 `build-core-cli`（含 `WindsysTakeover --check` 与便携 `wimlib` 校验）、`build-wshub`（含 `--info` 冒烟）与 `build-studio`；3) `package-and-release` 汇总产物、运行双引擎 `Test-Workflow.ps1 -SkipCargoTests -SkipNodeTests` 门禁、`7z` 打包、复用 `WindsysTools+.zip`、产出 `SHA256SUMS.txt` 与带 `Windows 10/11` / `WSHub` 版本的发布说明（dry-run 仅上传 Artifact） |
| [workflows/pr-target-guard.yml](workflows/pr-target-guard.yml) | Pull Request 指向 `main`（`opened` / `edited` / `reopened` / `synchronize`） | 轻量 `ubuntu-latest` 守门工作流（`enforce-main-pr-source`，约 3 秒）：仅允许同仓库 `dev → main` 同步 PR，其余分支或 fork 指向 `main` 时立即失败并在 Step Summary 提示一键改 Base 为 `dev` |
| [dependabot.yml](dependabot.yml) | 每周 | 所有生态统一设置 `target-branch: "dev"`、`open-pull-requests-limit: 2`；`github-actions` 整组打包更新；根目录与双 Tauri 应用的 `cargo` / `npm` 仅按组提交 `minor`/`patch` 更新并忽略自动 `semver-major` PR（大版本升级在 `dev` 分支人工评估） |

## 分支保护规则（GitHub Rulesets）

仓库默认分支 `main` 已启用 active Ruleset `Protect main`（禁止删除分支、禁止 force-push / 非快进推送、要求通过 PR 合并，并要求 `enforce-main-pr-source`、`rust-core-and-cli`、`build-wshub`、`build-windsys-studio`、`powershell-tests` 五项状态检查通过；Repository Admin 保留紧急旁路权限）。所有功能迭代与依赖更新均须先在 `dev` 分支完成验证，再通过 `--no-ff` 真合并 PR 汇入 `main`。

社区模板位于 `ISSUE_TEMPLATE/`（含 `config.yml` 安全报告引导）与 `PULL_REQUEST_TEMPLATE.md`。
