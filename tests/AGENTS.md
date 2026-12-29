# AGENTS.md — `tests/` 开发约定

1. **保持免管理员与自清理**：`Test-Workflow.ps1` 必须在普通非提权终端和 GitHub Actions 中直接运行通过；所有临时导入文件、测试目录与目录项修改必须在结束或 `finally` 中彻底回滚清理。
2. **双引擎必过**：每次修改后必须同时验证 `powershell.exe`（5.1）与 `pwsh`（7）退出码为 `0` 且 `0 failed`。
3. **GUI 子系统进程捕获**：测试 `WSHub.exe --info`、`WindsysTakeover.exe --check` 等 `windows_subsystem = "windows"` 程序时，必须使用 `Start-Process -RedirectStandardOutput`，不得用普通管道 `2>&1` 捕获（否则会拿到空字符串）；且不得在 `WindsysTakeover.exe --check` 中重新添加版本号校验。
4. **回归测试闭环**：每修复一个真实 bug（编码、解析、路径、封包、快捷方式、正则等），都应在 `crates/windsys-core` 单测或 `Test-Workflow.ps1` 对应章节补一条可自动复现的断言。
5. **PS 5.1 外部命令守卫**：在 `$ErrorActionPreference = 'Stop'` 下对 `cargo` 等会向 stderr 写进度的命令使用 `2>&1` 时，必须临时切换为 `Continue` 并在 `finally` 还原。
6. **卫生扫描自我豁免**：新增任何测试脚本时确保不要污染活跃代码目录的卫生扫描；对 `Test-Workflow.ps1` 自身的正则字面量保持最小化。
