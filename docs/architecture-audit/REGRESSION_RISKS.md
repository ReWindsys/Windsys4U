# REGRESSION_RISKS — 重构与迁移回归风险登记册

> **基线状态**：Phase 1 只读审计基线（`dev` 分支，源提交 `8db23ad`）。
> **用途**：为 Phase 2A/2B/2C 与 Phase 3（TIS 迁移）提供强制验证门禁、行为保留核对表与回滚策略。

---

## 1. 行为保留优先（Behavior Preservation First）核对表

任何涉及以下领域的 PR 合并前必须逐条核对：
- [ ] **UWP 反向差集**：`appx::compute_removal_plan` 保持动态反向差集计算，未退化为静态删除黑名单。
- [ ] **未知系统组件默认保留**：未显式列入处理列表的未知 Appx / 系统组件 / 包仍默认保留。
- [ ] **TIS 安全守卫优先**：迁移与导入拦截中，SSD TRIM（`defragsvc`/`ScheduledDefrag`）、`BootExecute`、`mpssvc`、Defender 基线、纯注册表欧盟 DMA、无 `/aiR`、零 `.vbs`、禁旧版 .NET 3.5 及 `gsudo` 全部受保护。
- [ ] **DISM 异常恢复与离线注册表卸载验证完整**：`DismMountGuard`、`0xC1420117` 清理与哨兵文件校验、`OfflineHiveGuard` 重试卸载验证均未被简化删除。
- [ ] **前端状态持久化与交互不退化**：拆分 `studioStore.tsx` / `SoftwareStep.tsx` 后，配置保存、未保存提示、分支/快照、拖放导入、任务日志、偏好持久化与全部交互路径保持等价。
- [ ] **配置兼容性**：旧配置缺字段取默认值、未知字段不静默丢弃、改名提供迁移、改类型明确报错/转换、UI 隐藏字段保存时原值无损保留、旧 Profile 导入语义一致。

---

## 2. 风险登记册（R1–R11）

| ID | 风险域 | 具体失效模式（重构 / TIS 迁移） | 严重度 | 强制验证门禁与回滚策略 |
| :--- | :--- | :--- | :--- | :--- |
| **R1** | **TIS 迁移遗漏或阶段失序** | 过早移除 `tis.exe` 导致 21 条 TIS-ONLY 调优或 `hideQuickAccessRecent` 的 `ShowRecent=0` 静默丢失；或破坏 `[FirstDesktop]`/`[OSUpdate]` 顺序及 `WindsysTakeover` 进程守卫（`policy.rs:132`、`main.rs:528`） | **P0** | M1 保持 `tis.exe` 影子对照；扩展 `sudo test-elevated` 对新迁键值做离线注册表断言；M2 须经干净 Win11 24H2/25H2/26H2 VM 实机验证 `Admin` + `NewAccount` + `OSUpdate` 后方可进入 M3；回滚保留特性开关瞬切回退 |
| **R2** | **字节级编码回退（BOM / NoBOM / GBK+CRLF）** | 抽取 `Common-OptLib.ps1` 或重构 `template.rs`/`pack_builder.rs`/`importer.rs` 时丢失 `.ps1` UTF-8 BOM（PS 5.1 中文解析崩溃）、向 `unattend.xml`/`WTDR_Config.ini`/`config.json` 引入 BOM、或令 `Pack_Config.ini`/`*.cmd` 偏离 GBK+CRLF（`WTDR.Pack.exe` 乱码或静默跳过） | **P0** | 每次提交必过 `cargo test --workspace`（GBK 往返 + CRLF 断言）与双引擎 `Test-Workflow.ps1`（PS 5.1 & PS 7 BOM + `Test-ValidGbk` + `DryRun` 字节校验）；补全全部生成产物的编码单测 |
| **R3** | **DISM / WIM 挂载锁死与 `0xC1420117`** | 拆分 `wim_engine.rs` 破坏 `DismMountGuard` Drop 顺序、`WIMMount` 状态判断或哨兵完整性验证；或挂载中途取消遗留脏挂载目录 | **P0** | 先修 `unmount_commit` `.is_none()` 与挂载前建 Guard 再拆分；任何 `wim_engine.rs` 变更必跑 `sudo .\target\release\windsys-cli.exe test-elevated` |
| **R4** | **离线注册表 Hive 句柄泄漏与 Win11 UCPD.sys** | 改造 `offline_reg.rs`（尤其若未来改为 Win32 `RegLoadKeyW`/`RegSetValueExW`）遗留未关 `HKEY`，导致 `RegUnLoadKeyW` 失败引发 DISM `0xC1420117` 或损坏镜像注册表 | **P0** | 任何原生 `HKEY` 必须封装为 RAII `OwnedHKey` 且作用域严格短于 `OfflineHiveGuard`；UCPD 软降级仅限 `ERROR_ACCESS_DENIED`；必跑 `sudo test-elevated` 验证 4 个 Hive 加载、精确类型写入（含 4 字节 `REG_BINARY`）、卸载及 DISM 提交 |
| **R5** | **首登接管死锁、黑屏或提前重启** | 变更 `WTDR_Config.ini`、`WSHub -deploying` 或 `WindsysTakeover` 导致 WebView2 COM `0x80080005` 黑屏、`powershell_wait_cap_ms`（120s）强杀长优化脚本、时钟跳变误报 30 分钟超时、或动态链接外部 DLL 在 OOBE 失败 | **P0** | 保留 `tools.rs::pe_import_scanner` 断言 `WindsysTakeover.exe` 零外部 DLL 导入；保留 CI `WindsysTakeover.exe --check` 与 `WSHub.exe --info` 烟测；补充 `native_deploy` 单调时钟单测；Release Tag 前必须完成 Win11 VM 实机验证 |
| **R6** | **UAC 命名管道 DACL 过严或断开误取消** | 加固 `ipc.rs` DACL 时误排除 High-IL 管理员或 `SYSTEM` 导致连接失败；或 Studio 关闭导致控制管道 EOF 误置 `cancel_flag` | **P1** | DACL 必须同时授予 Owner SID + `BUILTIN\Administrators` + `NT AUTHORITY\SYSTEM`（加 `PIPE_REJECT_REMOTE_CLIENTS` 与客户端 `SECURITY_IDENTIFICATION`）；新增“断开控制管道后 `cancel_flag` 保持 `false`”单测与真实 UAC 取消/关闭烟测 |
| **R7** | **Tauri Serde 契约与前端状态树撕裂** | 拆分 `studioStore.tsx` / `studio/lib.rs` 或统一 `importer.rs` PascalCase 键名时未前后端原子同步，导致运行时静默 `undefined` | **P1** | 严禁零碎改键名——统一键名须用 `#[serde(alias = ...)]` 过渡或在同一 Commit 同步更新 Rust、TS 与 `Test-Workflow.ps1`；引入 Rust Serde 键名快照测试 + 前端 `npm run build` + Vitest 门禁 |
| **R8** | **PS 5.1 与 PS 7 语法/行为分歧** | 重构 `deploy/*.ps1` 或 `scripts/*.ps1` 引入 PS 7 专有语法（`??`、`&&`、`?.`、`[Encoding]::Latin1`）或 `$ErrorActionPreference='Stop'` 下 `2>&1` 抛异常，在目标机自带 PS 5.1 上崩溃 | **P1** | 本地、CI 与 Release 均强制双跑 `powershell.exe` 5.1 与 `pwsh` 7 的 `Test-Workflow.ps1` |
| **R9** | **历史 Profile 快照与 `WTDR.Pack` 导入回退** | 重构 `profiles.rs`、`validation.ts`、`importer.rs` 破坏旧版精简 `.profile.yaml` 快照、旧 `firstDesktop` 自定义包、`# Windsys-Base-Profile:` 血统头、内置预设只读保护或 GBK `.Pack` 导入 | **P1** | 维护黄金夹具测试：最小残缺快照、旧 `firstDesktop` 无 `runTiming` 包、内置预设写保护、GBK `.Pack` 往返、`packOrder` 排序 |
| **R10** | **Win11 新版本特性变化（24H2 / 25H2 / 26H2+）** | Recall 功能名、`UCPD.sys` 受保护键、简中镜像 `Oobe.xml` specialize 重置、Edge/WebView2 安装布局、单卷 UUP WIM XML 或 `boot.wim` Index 2 变化 | **P1** | 保留受限范围优雅降级、`FirstLogon` 复原重申与 `EdgeWebView2` 卸载后验证日志；发版前用最新 Win11 ISO 实测扫描与提权构建 |
| **R11** | **配置兼容性与隐藏/未知字段静默丢失** | 引入强类型 Rust 结构体替代 `serde_json::Value` 或改造前端表单时：① 未知字段反序列化/保存时丢失；② UI 不展示的有效字段（`appx.strict`、`deployUi.wtdrTakeover`、`output.optimizeWim`、`meta.{registeredOwner,timeZone,workgroup}`、`volumes[].{customUser,adminGroup,descTemplate}`）被覆盖或清零（当前 `DeployStep.tsx:247` 已存在 `descTemplate` 被 `nameTemplate` 静默覆盖 Bug）；③ 字段改名/改类型缺乏迁移或明确报错 | **P0/P1** | Phase 2A 建立 **`docs/architecture-audit/CONFIG_COMPATIBILITY_MATRIX.md`**（8 项强制列）；强类型结构体强制加 `#[serde(flatten)] extra: Map<String, Value>`；修复 `DeployStep.tsx:247`；新增“含未知字段 + 全量隐藏字段 + 旧缺失字段 + 错误类型”4 类 Serde 与 Studio 保存往返回归测试 |

---

## 3. 强制验证门禁矩阵

| 变更范围 | `cargo test --workspace` | PS 5.1 & PS 7 `Test-Workflow.ps1` | `sudo test-elevated` | 前端 `npm run build` + Vitest + Tauri Build | 视觉 / VM 实机检查 |
| :--- | :---: | :---: | :---: | :---: | :---: |
| 仅文档（如本次审计基线） | 无需 | **必跑**（卫生扫描） | 无需 | 无需 | 无需 |
| `crates/windsys-core` 纯逻辑 / `template` / `importer` | **必跑** | **必跑** | 视涉及模块 | 若改 IPC 契约必跑 | 无需 |
| `offline_reg.rs` / `wim_engine.rs` / `ipc.rs` | **必跑** | **必跑** | **必跑** | 若改 IPC 契约必跑 | 关键变更需实测 |
| `apps/windsys-studio` / `apps/wshub` | 若改 Core | **必跑** | 若改提权链路 | **必跑** | **必跑**（实机窗口截图） |
| `deploy/*.ps1` / `TIS` M1–M3 / `windsys-deploy` | **必跑** | **必跑** | M1 必跑 | 若改 UI 必跑 | M2/M3 与发版 **必跑 Win11 VM** |
