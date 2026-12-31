# AGENTS.md — `.github/` 开发约定

1. **双引擎 CI 守门**：`ci.yml` 必须持续覆盖 `powershell.exe`（5.1）与 `pwsh`（7）两项测试任务，不得仅保留其一；可通过 `-SkipCargoTests -SkipNodeTests` 复用上游 Job 单测结果，不得绕过双引擎脚本与 DryRun 校验。
2. **GUI 冒烟标准**：`WSHub` 与 `WindsysTakeover` 都是 `windows_subsystem = "windows"` 应用，CI 冒烟中必须使用 `Start-Process -RedirectStandardOutput` 读取 `--info` / `--check` JSON；`WindsysTakeover` 不对外暴露版本号，断言不得校验 `version` 字段。
3. **发版产物完整性与门禁顺序**：`release.yml` 须先校验不可变标签格式（`^v\d{2}\.\d{1,2}\.\d+(\.\d+)?$`）与 `scripts/Set-AppVersion.ps1 -Check`（含 `Cargo.lock` 一致性），并采用 MSVC 静态 CRT（`+crt-static`）与 `WebView2LoaderStatic.lib` 构建；双引擎 `Test-Workflow.ps1` 门禁**必须**安排在 `WSHub`、`WindsysTakeover` 与 `windsys-cli` 全部新编完成后执行，且 Release Body 必须保留 `<!-- windsys-app-version: X.Y.Z -->` 注释标记供应用内更新器解析。
4. **保持与本地行为一致**：修改 Node/Rust 版本、Tauri 特性或构建脚本路径时，必须同步验证根目录 `README.md` 与 `apps/*/README.md`；新增静态检查门禁前应先确保本地与 CI 命令完全一致。
5. **禁止在 `.github/` 下创建 `README.md`**：GitHub 会优先将 `.github/README.md` 作为仓库主页 README 覆盖根目录 `README.md`；工作流说明统一维护在 `.github/WORKFLOWS.md`。
6. **最小权限与并发控制**：`ci.yml` 须保持顶层 `permissions: contents: read` 与 `concurrency` 取消旧跑；所有 Job 须设置 `timeout-minutes`。
