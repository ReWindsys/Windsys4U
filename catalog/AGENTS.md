# AGENTS.md — `catalog/` 开发约定

1. **编码与解析兼容性**：所有 `.yaml` 必须保存为 **UTF-8 without BOM**，修改后必须通过 `cargo test --workspace` 与 `tests/Test-Workflow.ps1`（由 Rust `serde_yaml_ng` 解析）。
2. **禁止重复定义**：同一选项只保留一个权威位置（例如 `hideUnsupportedHardwareWatermark` 仅归属 Tab 2 `bypass.*`，不得在 `tweaks-catalog.yaml` 重复添加）。
3. **强制禁用黑名单**：`tweaks-catalog.yaml` 中的 `forcedDisabledTisKeys` 不得擅自删除安全关键项（如 SSD TRIM `Optimize/DeleteScheduledDefrag`、Spectre/Meltdown 补丁、旧 TLS 协议开关等）。
4. **工具箱治理红线**：
   - 严禁重新加入已拉黑/高风险/失效工具（如旧远程协助、弹窗/垃圾推广包、会致蓝屏的旧版控制工具等）；
   - 若上游下载页为交互式 HTML 落地页或含反爬防护（如 `cpuz`、`gpuz`、`nvcleanstall`），必须标记 `scrapeOnly: true`，避免下载 HTML 假包；
   - `esd_legacy`（排除 Git 跟踪的 `DriveLetterNote.exe`、`DnsClear.bat`）与 `scrapeOnly: true` 条目会被 `toolbox_builder.rs` 归类为 `WindsysTools+` 离线补充包项，缺失时在 Studio 置灰锁定并提示解压覆盖或手动替换；
   - 多版本可执行文件目录需写明 `targetSubDir` 与首选 64 位 / `.NET 4.0` 文件名（例如 `ContextMenuManager.NET.4.0.exe`）。
5. **跨模块同步**：修改 schema 字段时必须同步更新 `apps/windsys-studio/src/types.ts` 与对应的 `crates/windsys-core/src/*.rs`；`packs-catalog.yaml` 中的 `packFilePattern`、`packNameTemplate` 与 `defaultPackFile` 必须与 `crates/windsys-core/src/pack_builder.rs` 及 `pack_manager.rs` 保持同步，并由 `tests/Test-Workflow.ps1` 校验。
6. **卫生扫描约束**：禁止在任何 YAML 注释或字段中写入旧版 .NET Framework 3.5 特性名或旧版发行代号字面量。
