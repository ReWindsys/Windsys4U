# Git 工作流、CI/CD 与发版规范指南

本指南定义 **Windsys For You**（`ReWindsys/Windsys4U`）的分支模型、合并策略、提交规范、本地 Git Hooks、不可变标签发版 SOP、远端分支保护与 Dependabot 治理。

---

## 1. 分支模型与合并策略

| 分支 | 定位 | 保护与合并策略 |
| :--- | :--- | :--- |
| `main` | 稳定主干（对外展示与最新 Release 对齐） | 受 GitHub Ruleset **`Protect main`** 保护，禁止直接提交、删分支与强推；仅通过 PR 合入，须通过全部 4 项 CI 必过检查 |
| `dev` | 日常集成与阶段验证分支（**默认 PR 目标分支**） | 持续触发 `CI`；外部贡献者 PR 与 Dependabot 自动更新均先进入 `dev`，验证稳定后通过 PR 合入 `main` |
| `feat/*` / `fix/*` / `chore/*` / `docs/*` | 短期主题分支 | 从 `dev` 切出，原子提交，合并至 `dev` 后手动或按需删除 |

### 合并方式铁律（防止基点丢失）

| 合并方向 | 分支生命周期 | 规定合并方式 | 原因 |
| :--- | :--- | :--- | :--- |
| **短期主题分支 / 协作者 PR / Dependabot → `dev`** | 短期（合完即删） | **Squash Merge（压缩合并）** | 分支合完即删，不存在共同基点丢失；可将过程性提交压成 1 条干净记录进 `dev` |
| **长期分支 `dev` → `main`** | 长期并存（`dev` 永不删除） | **Merge Commit（`--no-ff` 真合并）** | 唯一能同时保留 `dev` 完整溯源历史、维持共同基点与 Tag 祖先关系、且不冲断协作者分支的策略 |

> [!IMPORTANT]
> **严禁对长期保留的 `dev → main` 使用 Squash Merge 或快进覆盖（`--ff-only`）**：
> 1. 对不删除的 `dev` 做 Squash 会在 `main` 生成与 `dev` 无祖先关系的孤立提交，导致共同基点（`merge-base`）停留在旧节点；下一次 `dev → main` PR 会重新带出旧提交并引发反复虚假冲突，同时使打在 `dev` 上的发版 Tag 与 `main` 脱节。
> 2. 若在 Squash 后将 `dev` 强行 `reset` 到 `main`，会抹掉 `dev` 原有的细粒度溯源历史，并冲断协作者与 Dependabot 基于旧 `dev` 开启的 PR。
> 3. 使用 `--no-ff` 真合并后，本地运行 `git log --first-parent main` 即可只看到「每次发版 1 条主干节点」（GitHub 网页版 Commits 列表默认展开所有可达祖先，看到合入的 `dev` 节点属正常展示行为）。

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
- **常规发版**：`vYY.MM.N`（如 `v27.01.1`）
- **同版热修**：`vYY.MM.N.P`（如 `v27.01.1.1`）
- **全部使用附注标签**：`git tag -a <tag> -m "Windsys For You <tag>"`

### 发版步骤
1. 在 `dev` 分支同步并校验 `Windsys Studio` / `windsys-cli` / `windsys-core` 及其 `Cargo.lock` 的 SemVer 版本：
   ```powershell
   .\scripts\Set-AppVersion.ps1 -Version 1.2.0
   .\scripts\Set-AppVersion.ps1 -Check
   ```
2. 提交版本变更并推送至 `dev`，发起 **`dev → main` 真合并（Merge Commit）PR**，等待全部 4 项 CI 状态检查绿灯后合并至 `main`（严禁直推 `main` 或使用 Squash Merge）。
3. **可选预演（强烈推荐）**：在 GitHub Actions 页面手动触发 `Release`（`workflow_dispatch`，保持 `dry_run = true`），完整跑通 5-Job 并行 MSVC 静态编译、新编 `WSHub` / `WindsysTakeover` 冒烟与双引擎门禁测试、`7z` 打包、`SHA256SUMS.txt` 与 Release Body 校验表生成，但不发布正式 Release。
4. 在 `main` 最新合并提交打不可变附注标签并推送：
   ```powershell
   git checkout main
   git pull origin main
   git tag -a v27.01.1 -m "Windsys For You v27.01.1"
   git push origin v27.01.1
   ```
5. `release.yml` 采用 **5-Job 并行扇入架构**（顶层 `permissions: contents: read`，仅最终 `package-and-release` 提升至 `contents: write`）：
   - **`validate`**：校验不可变 CalVer 标签格式、`Set-AppVersion.ps1 -Check` 并解析 `WSHub` 版本号；
   - **三路并行构建**（保留全量 `lto = true` + `codegen-units = 1` 与独立 `shared-key: release-full` 缓存，复用 `.cargo/config.toml` 的 MSVC `+crt-static` 与 `WebView2LoaderStatic.lib`）：
     - `build-core-cli`：Clippy、工作区单测、单次合并编译 `windsys-cli` 与 `windsys-deploy`、`WindsysTakeover.exe --check` 冒烟及便携版 `wimlib` 校验打包；
     - `build-wshub`：构建前端 `dist/`、默认特性 Clippy/单测、`npx tauri build --no-bundle` 与 `WSHub.exe --info` 冒烟；
     - `build-studio`：运行前端单测并构建 `dist/`、默认特性 Clippy/单测、`npx tauri build --no-bundle`；
   - **`package-and-release`**：落位全部新编产物，执行 PS 5.1 / PS 7 双引擎 `Test-Workflow.ps1 -SkipCargoTests -SkipNodeTests` 门禁，使用 `7z` 打包核心 ZIP、复用上一 Release 的 `WindsysTools+.zip`（保持 `WindsysToolsPlus.zip#WindsysTools+.zip` 资产契约）、产出 `SHA256SUMS.txt` 附件，并在保留 `<!-- windsys-app-version: X.Y.Z -->` 标记的前提下自动写入带 `Windows 10/11` 说明、`WSHub` 版本、体积与 SHA-256 的校验表。

---

## 6. 远端 GitHub 分支保护、标签保护与仓库安全配置（已启用）

仓库已启用 3 条 active Rulesets（均保留 Repository Admin `actor_id: 5` 紧急旁路权限）：

| Ruleset | ID | 作用域 | 已生效规则 |
| :--- | :--- | :--- | :--- |
| **`Protect main`** | `31031281` | `~DEFAULT_BRANCH`（`main`） | `deletion`（禁删）、`non_fast_forward`（禁强推）、`pull_request`（`required_approving_review_count: 0`）、`required_status_checks`（`enforce-main-pr-source`、`rust-core-and-cli`、`build-wshub`、`build-windsys-studio`、`powershell-tests`，其中 `enforce-main-pr-source` 来自 `pr-target-guard.yml`，硬拦截非同仓库 `dev` 分支向 `main` 合并） |
| **`Protect v* tags`** | `31033297` | `refs/tags/v*` | `deletion`（禁删）+ `update`（禁原地覆写，保障 CalVer 标签不可变） |
| **`Protect dev`** | `31033299` | `refs/heads/dev` | `deletion`（仅防误删，不影响日常推送与分支整理） |

- **仓库功能与合并设置**：
  - `allow_merge_commit = true`、`allow_squash_merge = true`、`allow_rebase_merge = false`（防止改写提交哈希）
  - `allow_auto_merge = true`、`allow_update_branch = true`
  - **必须保持 `delete_branch_on_merge = false`**（禁止开启 `Automatically delete head branches`），防止合并长期分支 `dev → main` PR 时误删 `dev` 分支；短期主题分支在合并进 `dev` 后手动按需删除
  - `has_issues = true`、`has_wiki = false`、`has_projects = false`、`has_discussions = false`
- **安全配置**：
  - 已启用 `Secret Scanning`、`Secret Scanning Push Protection`、`Private Vulnerability Reporting`（私密漏洞提报）与 `Dependabot Vulnerability Alerts`（CVE 告警）
  - 保持 `Automated Security Fixes = disabled`（避免绕过 `.github/dependabot.yml` 直接向 `main` 提 PR）

---

## 7. Dependabot 依赖更新治理

[`.github/dependabot.yml`](../../.github/dependabot.yml) 统一采用低噪点、可验证的分组策略：

- **统一指向 `dev`**：全部 6 个生态配置均设置 `target-branch: "dev"`、`open-pull-requests-limit: 2`，绝不直接向 `main` 提 PR。
- **按生态分组**：
  - `github-actions`：整组打包为单个周更 PR（`groups.actions`）；
  - 根目录与双 Tauri 应用的 `cargo` / `npm`：仅按组提交 `minor` + `patch` 更新（`groups.minor-and-patch`）。
- **屏蔽自动大版本**：所有 `cargo` / `npm` 项均配置 `ignore: semver-major`，破坏性大版本（如 `windows-sys`、`quick-xml`、`vite`、`typescript`）改为在 `dev` 分支统一人工评估，避免双大版本重复链接或双应用工具链分裂。
- **生效注意**：GitHub Dependabot 通常读取默认分支（`main`）上的 `.github/dependabot.yml`；在 `dev` 更新该文件后，需通过 `dev → main` 真合并 PR 同步后方可对远端机器人立即生效。

---

## 8. 既定后续规范项（`dev → main` 合并后执行）

1. **全仓 `cargo fmt` 归一化**：在 `main` 稳定后单独提交一次纯格式化 Commit（覆盖根 workspace、`apps/windsys-studio/src-tauri`、`apps/wshub/src-tauri`），同时添加 `.git-blame-ignore-revs` 屏蔽该 Commit 的 blame 噪音，并在 `.github/workflows/ci.yml` 中启用 `cargo fmt --all -- --check` 硬门禁。
