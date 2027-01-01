# Git 工作流、CI/CD 与发版规范指南

本指南定义 **Windsys For You**（`ReWindsys/Windsys4U`）的分支模型、提交规范、本地 Git Hooks、不可变标签发版 SOP 与远端分支保护建议清单。

---

## 1. 分支模型

| 分支 | 定位 | 保护与合并策略 |
| :--- | :--- | :--- |
| `main` | 稳定主干（与最新 Release 对齐） | 禁止直接提交与强推；仅通过 PR 合入，且须通过全部 CI 必过检查 |
| `dev` | 日常集成与阶段验证分支 | 持续触发 `CI`；验证稳定后发起 PR 合入 `main` |
| `feat/*` / `fix/*` / `chore/*` / `docs/*` | 短期主题分支 | 从 `dev` 或 `main` 切出，原子提交，合并后删除分支 |

---

## 2. 提交规范（Conventional Commits）

所有提交标题遵循：

```text
<type>(<optional scope>): <description>
```

允许的 `type`：`feat`、`fix`、`docs`、`style`、`refactor`、`perf`、`test`、`build`、`ci`、`chore`、`revert`。

原子提交原则：
- **一次提交只做一件事**：避免将无关新功能、Bug 修复、版本号滚动和文档大改揉入同一个巨型提交。
- **可独立验证与回滚**：每个提交尽量保持可编译、测试通过，便于 `git bisect` 与定向 `git revert`。

---

## 3. 本地 Git Hooks（可选启用）

仓库在 `.githooks/` 提供跨平台轻量提交护栏，可通过以下命令显式启用或停用：

```powershell
# 启用（写入本地 git config core.hooksPath = .githooks）
.\scripts\Install-GitHooks.ps1

# 停用
.\scripts\Install-GitHooks.ps1 -Uninstall
```

护栏内容：
- **`pre-commit`**：
  - 拦截直接向 `main` 的提交（紧急情况可用 `ALLOW_MAIN_COMMIT=1` 单次放行）；
  - 校验暂存区 `.ps1` 必须含 UTF-8 BOM，其他文本源码（`.rs`/`.ts`/`.tsx`/`.yaml`/`.yml`/`.json`/`.toml`/`.md`/`.css`/`.html`）禁止含 UTF-8 BOM；
  - 拦截误暂存的 `.iso`/`.esd`/`.wim`/`.swm`/`.vhd`/`.vhdx`/`.vmdk`/`.vdi`/`.vbs` 文件及超过 5 MB 的单文件（特殊场景可设 `ALLOW_LARGE_FILES=1`）。
- **`commit-msg`**：校验首行是否符合 Conventional Commits（自动放行 `Merge` / `Revert` / `fixup!` / `squash!`）。

---

## 4. 换行符、编码与排除文件策略

- **`.gitattributes`**：文本默认归一化为 LF；`.bat`/`.cmd` 强制 CRLF；二进制与 UTF-16 LE Windows 文件（`.exe`/`.dll`/`.sys`/`.cat`/`.7z`/`.zip`/`.png`/`.jpg`/`.ico`/`.reg`/`.inf` 等）显式标记 `binary`，防止 CI Windows Runner `core.autocrlf=true` 回归。
- **`.editorconfig`**：`.ps1` 约定 `utf-8-bom` + LF，其余源码/配置约定 `utf-8`（无 BOM）+ LF。
- **自编译产物不入 Git**：`runtime/wshub/WSHub.exe`、`runtime/wshub/WebView2Loader.dll`、`runtime/wtdr/WindsysTakeover.exe` 已移出 Git 跟踪并写入 `.gitignore`。本地开发运行：

```powershell
.\scripts\Build-RuntimeBinaries.ps1
```

CI 与 Release 会直接从当前源码现编现测，杜绝源码与预编译二进制漂移及 MinGW/MSVC 混杂问题。

---

## 5. 不可变 CalVer Tag 发版 SOP

> [!IMPORTANT]
> **严格禁止原地覆写已发布 Tag（禁止 `git tag -f`）**。一旦标签推送至远端，即视为不可变快照；若发布后需紧急修补，必须发布新的热修标签。

### 标签格式（`release.yml` 强制正则校验：`^v\d{2}\.\d{1,2}\.\d+(\.\d+)?$`）
- **常规发版**：`vYY.MM.N`（如 `v26.12.5`）
- **同版热修**：`vYY.MM.N.P`（如 `v26.12.4.1`）
- **全部使用附注标签**：`git tag -a <tag> -m "Windsys For You <tag>"`

### 发版步骤
1. 同步并校验 `Windsys Studio` / `windsys-cli` / `windsys-core` 及其 `Cargo.lock` 的 SemVer 版本：
   ```powershell
   .\scripts\Set-AppVersion.ps1 -Version 1.1.14
   .\scripts\Set-AppVersion.ps1 -Check
   ```
2. 提交版本变更并合并至 `main`，等待 `CI` 全部 4 个任务绿灯。
3. **可选预演（强烈推荐）**：在 GitHub Actions 页面手动触发 `Release`（`workflow_dispatch`，保持 `dry_run = true`），完整跑通 MSVC 静态编译、新编 `WSHub` 门禁测试、`7z` 打包、`SHA256SUMS.txt` 与 Release Body 校验表生成，但不发布正式 Release。
4. 在 `main` 最新提交打不可变附注标签并推送：
   ```powershell
   git tag -a v26.12.5 -m "Windsys For You v26.12.5"
   git push origin v26.12.5
   ```
5. `release.yml` 将自动：
   - 校验标签格式与 `Set-AppVersion.ps1 -Check`；
   - 以 MSVC 静态 CRT（`+crt-static`）与 `WebView2LoaderStatic.lib` 编译 CLI、`WindsysTakeover`、`WSHub`、`Windsys Studio`；
   - 在新编二进制全部就位后执行 PS 5.1 / PS 7 双引擎 `Test-Workflow.ps1 -SkipCargoTests -SkipNodeTests` 门禁；
   - 使用 `7z` 打包核心 ZIP、复用上一 Release 的 `WindsysTools+.zip`（保持 `WindsysToolsPlus.zip#WindsysTools+.zip` 资产契约）、生成 `SHA256SUMS.txt` 附件，并在保留 `<!-- windsys-app-version: X.Y.Z -->` 注释标记的前提下自动写入真实体积与 SHA-256 校验表。

---

## 6. 远端 GitHub `main` 分支保护配置清单（合并后启用）

待当前 `dev` 分支合入 `main` 且新版 `CI` 至少成功运行一次后，在 GitHub 仓库 **Settings → Rules → Rulesets → New branch ruleset** 按以下清单配置：

- **Target branches**：`main`（Default branch）
- **Enforcement status**：`Active`
- **Rules**：
  - [x] Restrict deletions（禁止删除 `main`）
  - [x] Block force pushes（禁止强推）
  - [x] Require a pull request before merging（`Required approvals`: 单人维护可设为 `0`，团队协作设为 `1+`；开启 `Dismiss stale pull request approvals`）
  - [x] Require status checks to pass（绑定以下 4 个 Check 名称，勾选 `Require branches to be up to date`）：
    - `rust-core-and-cli`
    - `build-wshub`
    - `build-windsys-studio`
    - `powershell-tests`
- **Repository General Settings**：
  - [x] 勾选 `Automatically delete head branches`（合并 PR 后自动清理临时分支）

---

## 7. 既定后续规范项（`dev → main` 合并后执行）

1. **全仓 `cargo fmt` 归一化**：在 `main` 稳定后单独提交一次纯格式化 Commit（覆盖根 workspace、`apps/windsys-studio/src-tauri`、`apps/wshub/src-tauri`），同时添加 `.git-blame-ignore-revs` 屏蔽该 Commit 的 blame 噪音，并在 `.github/workflows/ci.yml` 中启用 `cargo fmt --all -- --check` 硬门禁。
