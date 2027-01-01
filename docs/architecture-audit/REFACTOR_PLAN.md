# REFACTOR_PLAN — 建议的重构路线与实施门禁

> **当前阶段状态**：**Phase 2A–2C 与 Phase 3 M1–M3 均已在 `dev` 分支完成并通过验证（含 Win11 26H2 `26300.10253` 全自动 VM 端到端验收，`runtime/tis/tis.exe` 已正式退役）。** 后续已完成 10 项实机缺陷与体验加固（`FirstLogon` 兜底、桌面+非锁定锁屏壁纸与 Spotlight 关闭、`WSHub` Per-Monitor V2 纯黑衬底、9 分组与 Win10 置灰折叠、Win10 Feeds/`ProductVersion`、安全 `DisablePCA`、检测失败本地状态双徽章、手动替换跳过+PE 版本回退、替换窗口拖拽直通与 `pack_manager/` 清理）。实测验收复用方案见 `docs/guides/VM_E2E_VERIFICATION_GUIDE.md`。

---

## 0. 强制执行准则（贯穿全部阶段）

1. **Behavior Preservation First（行为保留优先）**：
   - UWP 反向差集逻辑严禁退化为静态删除列表。
   - 未知系统组件默认保留行为严禁丢失。
   - TIS 规则不得未经审查覆盖现有安全守卫（SSD TRIM、`BootExecute`、`mpssvc`、Defender、纯注册表欧盟 DMA、无 `/aiR`、零 `.vbs`）。
   - DISM 异常恢复（`DismMountGuard`、`0xC1420117`、哨兵校验）与离线注册表卸载验证严禁简化。
   - 前端组件重组严禁丢失状态持久化、草稿保护、分支/快照与交互能力。
2. **Git 与多 Agent 协作约束**：
   - 严禁直接修改 `main`；所有工作在 `dev` 分支执行。
   - 严禁自动删除文件（清理死代码或退役二进制须获项目负责人明确批准）。
   - 每个修改批次必须有独立 Git Commit；核心接口变更须经主控 Agent 审核。
   - 无测试证据严禁宣称功能迁移完成。
   - 多 Agent 并行修改同一模块时必须使用独立 Git Worktree 或分支，严禁共享可写工作区。
3. **配置兼容性契约**：
   - 缺新字段用定义默认值、未知字段不静默丢弃（Serde `#[serde(flatten)]` / 无损 `Value`）、改名提供迁移机制、改类型明确报错或转换、UI 不展示字段保留原有效值、旧 Profile 保持原有语义。

---

## 1. Phase 2A：测试安全网、配置兼容矩阵与 P0/P1 安全/正确性修复

> **目标**：在不改变外部架构和公开契约的前提下，先铺设测试安全网与配置契约基准，再以最小局部 Commit 逐个消除 P0/P1 安全与数据完整性缺陷。

### 1.1 阶段 0 — 测试与发布安全网（前置门禁）
1. 为高危零测试区补建回归测试：
   - `apps/windsys-studio/src/lib/validation.ts`：引入轻量 Vitest 单测（覆盖主机名、预设合并、日期模板、安全名、`targetReleaseVersion`）。
   - `crates/windsys-core/src/scanner.rs`、`toolbox_builder.rs`、`ipc.rs`（显式测试“Server 断开控制管道后 `cancel_flag` 保持 `false`”）、`apps/windsys-studio/src-tauri/src/runner.rs`（`ps_quote` 与 `TaskRegistry`）。
   - `importer.rs` / `template.rs`：补 Serde JSON 键名快照测试与全部生成产物的字节级编码/换行断言。
2. `.github/workflows/release.yml` 发版打包前接入 `cargo test --workspace` + Studio Rust 单测 + 双引擎 `Test-Workflow.ps1`。
3. 隔离 `tests/Test-Workflow.ps1` 的 CLI 导入烟测至临时工作区，不再写入真实 `assets\`。

### 1.2 专项交付物 — 建立 `docs/architecture-audit/CONFIG_COMPATIBILITY_MATRIX.md`
本文件为 **Phase 2A 必交基线**（本提交不提前创建），必须完整覆盖 `profiles/*.yaml`、`catalog/*.yaml`、`toolbox-user.json`、`custom-packs-manifest.json`、`ModernOpt/config.json`、`StudioPrefs`、`BuildRequest` 中每个配置字段，且至少包含以下 **8 个强制列**：

| 所属模块 | 字段路径 | 默认值 | 是否必填 | 是否允许为空 | 序列化与反序列化规则 | 是否向前兼容 | 是否向后兼容 | 是否属于 UI 可编辑字段 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| *(Phase 2A 逐项实测填报，并重点标注 Rust Serde 未知字段保留策略与 Studio 保存时隐藏字段保留校验)* | ... | ... | ... | ... | ... | ... | ... | ... |

同时须在 Phase 2A 修复 `DeployStep.tsx:247` 用 `nameTemplate` 静默覆盖 `volumes[].descTemplate` 的兼容性缺陷，并补充“导入含未知字段与 UI 隐藏字段的旧 Profile → 保存 → 逐字段无损保留”的自动化回归测试。

### 1.3 阶段 1 — P0/P1 安全加固与已实证 Bug 修复（每项独立 Commit）
1. **TD-01 命令注入**：`preview_outdate_dialog` 改用 `-File` + 独立 `Command::arg()`；`scanner.rs`、`pack_manager.rs`、`runner.rs` 废除 `-Command` 字符串插值，改用环境变量 `$env:WS_*`（或直接替换 Toast 为原生 WinRT/Tauri 通知）。
2. **TD-02 提权 IPC 加固**：`ipc.rs` 加 Owner SID + `BUILTIN\Administrators` + `NT AUTHORITY\SYSTEM` DACL 与 `PIPE_REJECT_REMOTE_CLIENTS`；客户端加 `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`；使用密码学随机 `run_id`；`run_elevated_worker_entry` 校验 `req.repo_root` 与受信任根目录一致性（或改经受 DACL 保护的管道直传构建请求）。
3. **TD-04 / TD-05 数据吞错与挂载死循环**：`toolbox_builder.rs:526` `copy_dir_recursive` 传播 `WalkDir` 错误；`wim_engine.rs:720,729` 将 `!= Some(0)` 修正为 `.is_none()`；将 `DismMountGuard` 创建提前至 `/Mount-Image` 前。
4. **TD-11 4 项运行时 Bug**：`studio/lib.rs:1104,1132` 准确上报提权构建 `cancelled` 状态；`wshub/native_deploy.rs` 切换为单调时钟 `Instant`/`GetTickCount64`；`windsys-deploy/src/main.rs:479` 仅在首次与事件触发后重注册 `RegNotifyChangeKeyValue`；`offline_reg.rs:179` 仅对 `ERROR_ACCESS_DENIED` 做 UCPD 软降级并将警告接入 `BuildEvent::Log`。
5. **TD-06 / TD-17 输入净化、`.vbs` 拦截与供应链加固**：
   - `importer.rs` 对全部 4 种导入模式递归拦截 `.vbs`（含目录、压缩包及 `WTDR.Pack`）。
   - 为所有生成 INI 值做 `\r`/`\n`/`\0`（及 `|`）净化；校验远端文件名、`output.imageName`、`customRelPath`/`targetSubDir` 防路径穿越。
   - 提权执行的系统工具改用 `%SystemRoot%\System32\...` 绝对路径；`LoadLibraryW` 改为 `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)`。
   - 修正 `GITHUB_TOKEN` 宿主解析（`Url::parse`）、`curl.exe` `--proto-redir =https`、PAC `HTTPS` 代理协议、先校验再原子替换、`extract_archive_7z` 预扫描、`read_external_profile` 扩展名/大小保护、`wshub/lib.rs` `open_url` 校验。
   - 固定 `release.yml` 下载的 `wimlib` 版本与 SHA-256。

---

## 2. Phase 2B：单一数据源（SSOT）收拢与循环依赖解除

1. **解除 2 处循环依赖（TD-08）**：`USER_AGENT` 下沉至 `proxy.rs`（或 `http_client.rs`）；新增 L1 `schema.rs` 承载 JSON 访问器、共用校验（补齐 Rust 侧 `targetReleaseVersion` 格式校验）、`EEA_COUNTRIES`、`get_eea_geo_info`、`EEA_LINKED_TWEAK_IDS`。
2. **收拢 YAML 单一数据源（TD-09）**：
   - `catalog/tweaks-catalog.yaml` 增补 `forcedByEea`、`layers: [...]`、`legacyTisKey`、`defaultValue`（向后兼容保留旧键过渡）；`render_modernopt_config_json` 改为动态遍历 catalog，并在 `ModernOpt/config.json` 中下发解析后的 `eeaRegion.geoId`。
   - `get_catalog_bundle` 下发 `eeaCountries`、`eeaLinkedTweakIds`、`defaultProfile`（源于 `pro-standard.yaml`）与 `builtinProfiles`，消除 `validation.ts` 7 处默认值漂移与前端重复表。
   - `packs-catalog.yaml`/`toolbox-catalog.yaml` 增补 `coreTracked` 标记，由 `windsys-cli` 输出 JSON 清单供 `scripts/Pack-WindsysToolsPlus.ps1` 消费，废除正则手解析 YAML。
3. **部署脚本整理（TD-15）**：抽取 `deploy/Common-OptLib.ps1`（UTF-8 BOM）统一 `Set-RegValue`、`Apply-PowerPlan`、`Apply-EdgeUninstall`（并补齐 `EdgeWebView2` 卸载后验证日志）、`Get-EeaGeoInfo`（保留兼容回退）；在 `wim_engine.rs` 白名单拷贝部署运行时脚本，不再泄露 `Create-Win32CalcShortcut.ps1` / `SuperfetchSet.ps1` 进 `ModernOpt/`。

---

## 3. Phase 2C：God Modules 增量拆分与强类型事件升级

> **多 Agent 并行提示**：如并行拆分不同子模块，必须使用独立 Git Worktree，严禁共享可写工作区；每拆分 1 个模块即提交 1 个独立 Commit 并通过全套验证。

1. 拆分 `pack_manager.rs`（4,002 LOC）→ `app_updater.rs` + `update_checker.rs` + `pack_updater.rs`（与 `replace_core_pack_from_file` 共用统一打包原语并支持 `.pack`）+ `tool_installer.rs`，复用 `pack_builder.rs`/`template.rs` 公共函数。
2. 引入强类型 `UpdateEvent` 枚举替代 `[CHECK_ITEM]`/`[UPDATE_*]` 纯文本日志正则旁路（TD-10）；CLI 按文本输出，Studio 走专用 Tauri 事件通道。
3. 拆分 `wim_engine.rs`（3,251 LOC）→ `dism_guard.rs` + `wim_engine.rs`（拆解 1,287 LOC `finish_with_source` 为 6 阶段函数）+ `elevated_selftest.rs`。
4. 拆分 Studio 前后端：后端 `src-tauri/src/lib.rs` 按域拆为 `commands/{workspace,profile,software,build,system}.rs`；前端 `studioStore.tsx` 拆为 `WorkspaceContext` / `ProfileContext` / `TaskBuildContext` / `UpdateCenterContext` / `UiChromeContext`；`SoftwareStep.tsx` 及巨型表单拆为子组件。
5. **经项目负责人逐项批准后**清理已验证死代码（`DeployingView.ts`、`check_software_updates`、`updateCommand`、`write_text_utf8_bom`、`render_wtdr_sysopt*`、`PipeServer::base_name`、`PipeCancelSender::abort_waiting`）；对齐 Cargo 依赖版本以消除重复主版本编译；同步所有文档漂移；按决策评估是否暴露 `appx.strict`、`output.optimizeWim` 等高级 UI 开关。

---

## 4. Phase 3：TIS 全面原生迁移与退役（M1 → M2 → M3）

- **M1 — 影子原生实现（TIS 暂留对照）**：在 `offline_reg.rs` + `Apply-DeployOpt.ps1` + `Apply-DesktopOpt.ps1` 补齐全部 **21 条 TIS-ONLY + 5 条 PARTIAL 缺口**（详见 `TIS_MIGRATION_MATRIX.md`），补全 `OOSU10++` 启用时的安全关键项 `else` 复原分支；扩展 `sudo windsys-cli.exe test-elevated` 逐项验证离线 Hive 写入。
- **M2 — 切换原生主路径（停注 TIS）**：从 `WTDR_Config.ini` 全部阶段移除 `tis.exe /tweak` 与多余 `RunDll32`，移除 `WTDR_SysOpt.ini` 重复 `OffHiber`，停拷 `runtime/tis/` 与停生 `tis\config.ini`；在干净 **Win11 24H2/25H2/26H2 VM** 完成 `Admin`、`NewAccount`、`OSUpdate` 全链路实机验证。
- **M3 — 审批后退役二进制与旧配置导入**：经负责人批准移除 `runtime/tis/tis.exe`（减重 542 KB），清理 `windsys-deploy` 中 `tis.exe` 守卫并重编同步 `WindsysTakeover.exe`，新增纯 Rust 只读导入器 `importer::import_legacy_tis_ini`（按 `legacyTisKey` 映射并拦截危险/过时项），更新 `Test-Workflow.ps1` 与全部文档。

---

## 5. 各阶段验收门禁

每批 Commit 合并至 `dev` 前均须留存真实测试证据：
- `cargo test --workspace`（全通过）
- `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1`（通过）
- `pwsh -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1`（通过）
- 涉及 `offline_reg.rs` / `wim_engine.rs` / `ipc.rs` 提权路径：`sudo .\target\release\windsys-cli.exe test-elevated`
- 涉及 Studio / WSHub 前端：`npm run build` + Vitest 单测 + `npx tauri build --no-bundle` + 实机窗口视觉检查
- 涉及目标系统部署链 / TIS M2–M3：干净 Win11 24H2/25H2/26H2 VM 实机安装与 `OSUpdate` 验证

## 6. 当前等待审批项
- 批准启动 **Phase 2A**（阶段 0 + `CONFIG_COMPATIBILITY_MATRIX.md` + 阶段 1）。
- 明确是否希望在 Phase 2C 将 `apps/windsys-studio/src-tauri` 纳入根 Cargo Workspace。
- 明确是否要在后续 UI 中暴露 `appx.strict`、`output.optimizeWim`、`deployUi.wtdrTakeover`、`meta.{registeredOwner,timeZone,workgroup}` 等高级配置项（在未暴露前均严格保留原有效值）。
