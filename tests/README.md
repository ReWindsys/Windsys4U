# tests/ — 自动化回归测试套件

本目录包含免管理员权限、可直接在 CI 与本地双引擎（Windows PowerShell 5.1 / PowerShell 7）运行的验证脚本 [Test-Workflow.ps1](Test-Workflow.ps1)。

## 覆盖范围
1. **语法、编码与换行符**：全部活跃 `.ps1` 语法解析与 UTF-8 BOM 检查、全部非 `.ps1` 活跃文本文件无 UTF-8 BOM 与全仓换行符一致性校验（零混合 CRLF/LF），以及旧 `engine/` 目录退役校验
2. **Rust 核心 CLI 冒烟**：`windsys-cli.exe tools --json` 校验 `rustEngine=true` 与 `7-Zip` 就绪
3. **卫生红线扫描**：确认活跃源码/配置/文档（含 `.rs`/`.toml`）不含旧版 .NET Framework 3.5 与旧版发行代号残留
4. **`runtime/`、`WSHub`、`WindsysTakeover`、内置预设与源 ESD 审计**：文件存在性、GitHub 体积上限、`WindsysTakeover.exe --check`（校验无 `version` 字段且 `shouldStop=true`）、`WSHub.exe --info` JSON 冒烟、源参考 ESD 字节数完整性、`.gitignore` 分支策略及内置预设基线字段校验
5. **`windsys-cli` 预扫描与三合一导入集成测试**：对参考 ESD 免挂载只读扫描（`22631.3374`、双卷、框架过滤、内嵌快照字段）及 `import inspect/add/remove` 完整生命周期测试
6. **打包资产、黑名单与工具箱快捷方式审计**：`defaultPackFile` 与本地 `.7z` 匹配 `packFilePattern`、无黑名单泄露、`Win32Calc` 零 `.vbs`、工具箱 `.lnk` 快捷方式目标解析（含 `MemReduct\64\memreduct.exe` 与 `ContextMenuManager.NET.4.0.exe`）
7. **`Build.ps1 -DryRun` 端到端产物校验**：双卷 `unattend.xml`、`Pack_Config.ini` GBK、`/ai9 /gm2`、`WTDR_Config.ini` 完整 `powershell.exe` 路径、`WTDR_SysOpt.ini` 的 `OffHiber` 与 `DisableWD` 留空、`ModernOpt\config.json` 中 `meta.version` 展开、三态 EEA 与 6 项联动调优键校验，以及 `windsys-cli import tis-ini` 拦截危险/过时规则与映射安全项
8. **CLI `WTDR.Pack` 与脚本导入集成测试**：验证 `.Pack` 扩展名保留、`.cmd` 自动封装 `_wfy_run.cmd`、移除清理与直接拒绝 `.vbs` 脚本导入
9. **Rust 与前端单元测试套件**：调用 `cargo test --workspace`（含 `windsys-core` 代理/补充包探测/DISM 恢复校验与 `windsys-deploy` 策略单测）、Studio Rust 单元测试（`apps/windsys-studio/src-tauri` 下 `cargo test --lib`）以及 `apps/windsys-studio` 的 Node TypeScript 单元测试（`npm test`）
10. **嵌套子项目结构与版本同步检查**：根 `Cargo.toml`、`crates/windsys-core`、`crates/windsys-cli`、`apps/windsys-studio`、`apps/wshub`、`scripts/Set-AppVersion.ps1 -Check`

## 运行方式
```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1

# 仅运行轻量编码/EOL/卫生红线与 SemVer 一致性检查（跨平台兼容，供 CI docs-and-hygiene 常驻使用）
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1 -HygieneOnly
```
如需实测真实提权 DISM 挂载与离线注册表写入，请参阅 [scripts/Test-ElevatedPipeline.ps1](../scripts/Test-ElevatedPipeline.ps1)（或运行 `sudo .\target\release\windsys-cli.exe test-elevated`）。
