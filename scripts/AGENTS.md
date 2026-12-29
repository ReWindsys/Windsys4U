# AGENTS.md — `scripts/` 开发约定

1. **编码**：全部 `.ps1` 必须保存为 **UTF-8 with BOM**。
2. **薄包装原则**：核心引擎逻辑均位于 `crates/windsys-core` 与 `crates/windsys-cli`，不要在 `scripts/` 下重建旧式 PowerShell JSON 桥接脚本；提权自测脚本 `Test-ElevatedPipeline.ps1` 仅薄委托给 `windsys-cli.exe test-elevated`。
3. **`Init-FromOldEsd.ps1` 边界**：
   - 自包含运行，不依赖任何外部核心模块；
   - 对源参考 ESD 严格**只读**（仅使用 `7z x` 提取）；
   - 仅向 `runtime/` 写入运行组件，不得重新复制冗余的 `assets\core\` 目录（除非显式传 `-IncludeLegacyWshHub`）；
   - 必须保持黑名单工具过滤与审计断言，以及 `Win32Calc` 的去 `.vbs` 改造。
4. **`Test-ElevatedPipeline.ps1` 安全原则**：
   - 仅薄调用 `windsys-cli.exe test-elevated`（在 `%TEMP%\ws_elev_test_<PID>\` 下操作合成 WIM 与临时 `HKCU` 导出 Hive，绝不触碰真实镜像或原版参考 ESD）。
5. **`Set-AppVersion.ps1` 范围约定**：
   - 仅同步 `windsys-core`、`windsys-cli` 与 `Windsys Studio`（含 `tauri.conf.json`、`package.json`、`package-lock.json`）；不要将 `crates/windsys-deploy`（`WindsysTakeover`）或 `apps/wshub` 纳入同步滚动目标。
