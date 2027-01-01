# FEATURE_INVENTORY — 现有功能清单与跨层整合分析

> **基线状态**：Phase 1 只读审计基线（`dev` 分支，源提交 `8db23ad`）；后续在 `dev` 分支已新增/加固：74 项调优重组为 9 组及 Win10 `minBuild: 22000` 自动置灰折叠、Win10 `Windows Feeds` 与动态 `ProductVersion`、安全 `DisablePCA=1`（保 `PcaSvc`）、`FirstLogon` 幂等互斥锁与桌面兜底、非锁定自定义锁屏壁纸与 Spotlight 关闭、`WSHub` Per-Monitor V2 纯黑无边框衬底、更新失败双徽章、手动替换自动跳过与 PE 版本回退及替换弹窗拖拽直通。以下主表保留审计基线对照。
> **说明**：已由首席架构师修正跨 Agent 核验差异（如 Studio 提权构建真实链路为 `Windsys Studio.exe --elevated-build`，而非 `windsys-cli`）。

---

## 1. 全项目端到端功能盘点总表（12 大能力域）

| # | 功能能力 | 所属模块 | 入口文件 | 核心实现文件 | 依赖模块 | 调用关系 | 当前完成度 | 重复实现? | 历史遗留并存? | 未完成 / 缺口 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | 镜像源选择与零挂载 WIM/ESD/ISO 扫描（含内嵌配置快照） | `windsys-core`, `windsys-cli`, `windsys-studio` | `SourceStep.tsx`, `windsys-cli/src/main.rs:58` (`scan`) | `scanner.rs`, `wim_xml.rs`, `studio/lib.rs:942` | `tools.rs`, `appx.rs`, `studioStore.tsx:1299` | UI/拖放 → `scanSourceImageAppx` → `scanner::scan_source_image` → `wim_xml::select_image_for_scan`；CLI 同调 `scanner` | 完整 | 是（扫描 vs 构建索引优先级分歧） | 否 | `wim_xml.rs:243`（scan）与 `:267`（build）在同时指定 `--image-index` 与 `--edition` 时语义不一致 |
| 2 | 预设配置管理、CoW 分支、快照、保存/加载与校验 | `windsys-core`, `windsys-studio`, `profiles/` | `Sidebar.tsx`, `BranchDialogs.tsx`, `SaveAsDialog.tsx`, `SnapshotDialog.tsx`, `UnsavedDialog.tsx` | `profiles.rs`, `studio/lib.rs:480-660`, `validation.ts`, `studioStore.tsx` | `catalog/*.yaml`, `profiles/pro-standard.yaml`, `profiles/pro-ltsc-like.yaml` | UI → `studioApi.{list/read/readExternal/parseYaml/save/fork/rename/delete}Profile` → `studio/lib.rs` → `profiles.rs` | 完整 | **重度**（`validation.ts` 重复默认值、命名/主机名校验、日期展开、手写 YAML 序列化） | 否 | `DEFAULT_PROFILE_DATA`（`validation.ts:285-374`）与 `pro-standard.yaml` 7 处漂移；`validateTargetReleaseVersion` 仅存于 TS，CLI 未校验 |
| 3 | Appx 反向差集精简 | `windsys-core`, `windsys-studio`, `catalog/` | `AppxStep.tsx` | `appx.rs`, `catalog/appx-catalog.yaml`, `wim_engine.rs:1700-1775` | `scanner.rs` | UI 写 `profile.appx.{keepList,extraRemoveList}` → 构建调 `appx::compute_removal_plan` → DISM `/Remove-ProvisionedAppxPackage` | 部分（UI 缺项） | 轻微（`Sidebar.tsx:86-107` 与 `AppxStep.tsx` 在 TS 侧重算保留/移除数量） | 否 | `appx.strict`（`types.ts`, `wim_engine.rs:1717`）在 `AppxStep.tsx` 中**无 UI 控件** |
| 4 | 系统调优、离线注册表、Unattend、欧盟 DMA、安全/更新/隐私 | `windsys-core`, `windsys-studio`, `deploy/`, `runtime/`, `catalog/` | `TweaksStep.tsx`, `DeployStep.tsx` | `offline_reg.rs`, `template.rs`, `Apply-DeployOpt.ps1`, `Apply-DesktopOpt.ps1`, `tweaks-catalog.yaml`, `options-help.yaml` | `runtime/tis/tis.exe`, `runtime/privacy/OOSU10.exe`, `wim_engine.rs` | UI → YAML → 离线写 `offline_reg` + 渲染 `ModernOpt/config.json`、`tis/config.ini`、`unattend.xml`、`Oobe.xml`、`WTDR_SysOpt.ini` → 目标机多阶段执行 | **双轨并存** | **重度**（4 份 EEA 表、3 份 EEA 联动 ID、52 项硬编码列表、多层重叠写） | **是**（`tis.exe`、`OOSU10.exe`、`WTDR_SysOpt.ini` 与 ModernOpt 并存） | `tweaks-catalog.yaml` 单值 `target` 失真；`offline_reg.rs:180` UCPD 警告用 `println!` 在 Studio 日志流不可见 |
| 5 | 核心软件包与 `WindsysTool` 工具箱管理、`WindsysTools+` 探测 | `windsys-core`, `windsys-cli`, `windsys-studio`, `scripts/`, `catalog/` | `SoftwareStep.tsx`, `Update-Packs.ps1`, `windsys-cli update`, `Pack-WindsysToolsPlus.ps1` | `pack_manager.rs`, `pack_builder.rs`, `toolbox_builder.rs`, `packs-catalog.yaml`, `toolbox-catalog.yaml` | `tools.rs`, `proxy.rs`, `template.rs` (`render_pack_config_ini`) | UI → `getCatalogBundle` / `runWorkflowTask` → `pack_manager.rs` / `toolbox_builder.rs` | 完整 | **重度**（`pack_manager` 与 `pack_builder`/`template`/自身重复；`Pack-WindsysToolsPlus.ps1` 重复 `toolbox_builder`；`SoftwareStep` 重算 `onlineUpdatable`） | 否（Win32Calc `.vbs` 已清除） | `pack_manager.rs` 达 4,002 LOC 混杂 6 个域 |
| 6 | 软件更新检查、下载与本地自定义包/工具替换 | `windsys-core`, `windsys-cli`, `windsys-studio` | `SoftwareStep.tsx`, `SoftwareUpdateDialog.tsx`, `ReplaceSoftwareDialog.tsx`, `windsys-cli {check-updates,replace-pack,replace-toolbox}` | `pack_manager.rs:585-2722`, `studio/lib.rs:348,370,390,806` | `pack_builder.rs`, `toolbox_builder.rs`, `proxy.rs`, `importer.rs` | 检查：`studioStore.checkUpdates` → `runWorkflowTask(check_updates)`；替换：`replaceCorePack`/`replaceToolboxTool` | 完整 | **重度**（`replace_core_pack_from_file` 与 `run_update_packs_async` 各自打包且漂移；`ImportModal`/`ReplaceSoftwareDialog` 重复默认参数） | 否 | 死命令 `check_software_updates`；`replace_core_pack_from_file` 拒收 `.pack` 后缀（而 `importer.rs:901` 允许） |
| 7 | 部署配置、接管守护与 WSHub 部署界面 | `windsys-core`, `windsys-deploy`, `wshub`, `windsys-studio`, `deploy/`, `runtime/` | `DeployStep.tsx`, `WindsysTakeover.exe`, `WSHub.exe` | `template.rs`, `windsys-deploy/src/{main,policy}.rs`, `wshub/src-tauri/src/{lib,native_deploy,sysinfo}.rs`, `AboutView.ts` | `WTDR.exe`, `WTDR.Pack.exe`, `Deploying_Helper.exe`, `wim_engine.rs` | 离线 `Setup\CmdLine` → `WindsysTakeover.exe`（守护 + `WTDR.exe -Deploy`）→ `[ReadyDeploy]` 启动 `WSHub.exe -deploying`（纯 Win32/GDI+） | **双轨（含死分支）** | 是（WSHub 残留不可达 WebView `DeployingView.ts`） | **是**（仍强依赖闭源 `WTDR.exe`/`WTDR.Pack.exe`/`Deploying_Helper.exe`） | `deployUi.wtdrTakeover`、`meta.{registeredOwner,timeZone,workgroup}`、`volumes[].{customUser,adminGroup}`、`output.optimizeWim` 无 UI；`descTemplate` 被 `DeployStep.tsx:247` 静默覆盖 |
| 8 | 部署后优化、首登桌面优化、过期提示、Win32Calc 快捷方式、Superfetch | `deploy/`, `windsys-core`, `windsys-studio` | `WTDR_Config.ini`, `DeployStep.tsx`（预览） | `Apply-DeployOpt.ps1`, `Apply-DesktopOpt.ps1`, `Show-OutDateWarning.ps1`, `Create-Win32CalcShortcut.ps1`, `SuperfetchSet.ps1`, `studio/lib.rs:668` | `ModernOpt/config.json`, `OOSU10.exe`, `tis.exe` | `[ReadyDeploy]`→OutDate；`[DeployOK]`/`[FirstLogon]`→`Apply-DeployOpt.ps1`；`[FirstDesktop]`/`[OSUpdate]`→`PreTis`→`tis.exe`→`Apply-DesktopOpt.ps1`→`RunDll32` | 完整 | **重度**（两份优化脚本复制 ~180 LOC；OutDate 默认文案 3 份且漂移） | **是**（已取代 `OutDate.exe`/`WPD.exe`/`.vbs`/`.bat`；仍与 `tis.exe`/`OOSU10.exe` 共存） | `DeployStep.tsx:58-70` 与 `studio/lib.rs:724-730` 双重展开日期模板 |
| 9 | 三合一 / `WTDR.Pack` / 脚本 / 工具箱导入与旧 ESD 自举 | `windsys-core`, `windsys-cli`, `windsys-studio`, `scripts/` | `ImportModal.tsx`, `DragDropOverlay.tsx`, `windsys-cli import`, `Init-FromOldEsd.ps1` | `importer.rs`, `studio/lib.rs:605-660` | `tools.rs`, `pack_builder.rs`, `toolbox_builder.rs`, `custom-packs-manifest.json`, `custom-toolbox.yaml` | 拖放/选择 → `inspect_import_file` → `ImportModal` → `import_custom_software` → 写 manifest/overlay | 完整 | 是（前端重复识别/默认参数；`studio/lib.rs:447` 直读 manifest 绕过 `importer::read_custom_packs_manifest`） | 是（保留 `Init-FromOldEsd.ps1`） | JSON 键名混用 PascalCase 与 camelCase；**无 `tis\config.ini` 导入功能** |
| 10 | WIM/ESD/ISO 全管道构建、DISM `0xC1420117` 恢复、进度/ETA、UAC 提权与双命名管道 IPC | `windsys-core`, `windsys-cli`, `windsys-studio` | `BuildStep.tsx`, `TasksView.tsx`, `TempLogDrawer.tsx`, `Build.ps1`, `windsys-cli {build,test-elevated}` | `wim_engine.rs`, `progress.rs`, `ipc.rs`, `studio/lib.rs:730,989`, `studio/runner.rs` | `tools.rs`, `offline_reg.rs`, `template.rs`, `appx.rs`, `toolbox_builder.rs` | `BuildStep` → `launch_elevated_build` → `ipc::PipeServer` + `ShellExecuteW("runas", "Windsys Studio.exe --elevated-build ...")` → `wim_engine::run_build_pipeline` → `build-progress`/`task-log`/`task-done` | 完整（含关键 Bug） | 轻微（`windsys-cli.exe` 查找 5 处重复；`updateCommand` 未用） | 否（旧 PS `engine/` 已退役） | `studio/lib.rs:1104,1132` 提权取消恒报 `cancelled: false`；`unmount_commit` 重试循环逻辑缺陷 |
| 11 | 网络代理自动探测、Studio 应用自更新、工具探测与本地导入 | `windsys-core`, `windsys-cli`, `windsys-studio` | `SettingsView.tsx`, `AppUpdateDialog.tsx`, `windsys-cli tools` | `proxy.rs`, `tools.rs`, `pack_manager.rs:3157+`, `studio/lib.rs:270-410`, `studio/workspace.rs` | WinHTTP/IE/Env/本地端口探测、GitHub Releases API | `SettingsView` → `detectProxyStatus` / `importLocalTool` / `checkAppUpdate` → `AppUpdateDialog` | 完整 | 是（`SettingsView.tsx:48-75` 重复代理规范化；`fetch_app_update_text` 重复 HTTP/curl 客户端） | 否 | `proxy.rs:146-152` PAC `HTTPS` 代理误降级为 `http://` |
| 12 | 开发、发布、版本同步与 CI/CD | `scripts/`, `.github/`, `tests/` | `Set-AppVersion.ps1`, `Launch-Studio.ps1`, `Install-DevToolchain.ps1`, `Test-ElevatedPipeline.ps1`, `Test-Workflow.ps1`, `ci.yml`, `release.yml` | 同左 | `cargo`, `npm`, `tauri`, `pwsh`, `powershell.exe` | CI 执行测试与构建；Release 打包便携包与可选 `WindsysTools+` | 部分（Release 无测试门禁） | 轻微（`7z.exe`/`windsys-cli.exe` 查找重复） | 否 | `release.yml` 未跑任何测试且直接裸抓 `wimlib.net` HTML 无 SHA-256 |

---

## 2. 跨层重复业务逻辑与类型/配置漂移矩阵

| 优先级 | 重复 / 漂移项 | 精确位置（`file:line` & 符号） | 具体漂移与风险 |
| :--- | :--- | :--- | :--- |
| **P1** | **30 国 EEA GeoID 映射表（4 份）** | `offline_reg.rs:365-404` (`EEA_COUNTRIES`)、`validation.ts:237-271`、`Apply-DeployOpt.ps1:56-95` (`Get-EeaGeoInfo`)、`Apply-DesktopOpt.ps1:413-449` (`$geoMap`) | `ModernOpt/config.json` 仅写 `country` 不写 `geoId`，迫使两份 PS1 各自维护 30 国表（测试仅抽检 6 国） |
| **P1** | **`EEA_LINKED_TWEAK_IDS`（3 份 + 隐式分组）** | `template.rs:921-928`、`offline_reg.rs:490-501`（内联未复用）、`validation.ts:274-281`、`TweaksStep.tsx:167,419-456` | Catalog 无显式 `forcedByEea: true`；增改联动项会在离线注册表、JSON 与 UI 锁定间静默漂移 |
| **P1** | **多层调优规则与 `target` 元数据失真** | `catalog/tweaks-catalog.yaml`、`offline_reg.rs:430-1306`、`template.rs:930-1072`、`template.rs:847-919`、`Apply-DeployOpt.ps1:354-580`、`Apply-DesktopOpt.ps1:201-389` | 默认值与 ID 白名单跨 3+ 处硬编码；10 条规则在 TIS 与原生层重复/拆分执行 |
| **P1** | **Profile 默认值漂移（TS vs `pro-standard.yaml`）** | `apps/windsys-studio/src/lib/validation.ts:285-374` (`DEFAULT_PROFILE_DATA`) vs `profiles/pro-standard.yaml` | **实证 7 处漂移**：`registeredOrganization`（`'Windsys For You'` vs `"Windsys"`）、`registeredOwner`（`'User'` vs `"WindowsUser"`）、`deployUi.wallpaper`（`''` vs `"runtime/wtdr/Wallpaper.jpg"`）、`hostname`（`enabled:false, 'WIN'` vs `enabled:true, 'W11'`）、`drivers`（全 `false`/空 vs 全 `true`/`"assets/drivers"`）、`output.esd`（`false` vs `true`）、`imageName`/`isoLabel` 模板 |
| **P1** | **`pack_manager.rs` 内部双套核心包打包逻辑** | `pack_manager.rs:1336-1623` (`run_update_packs_async`) vs `pack_manager.rs:2230-2548` (`replace_core_pack_from_file`) | 行为已漂移：特殊字符 EXE 参数包装、Chrome Enterprise 检测不一致；后者拒收 `.pack` 而 `importer.rs:901` 接受 |
| **P1** | **WSHub `-deploying` UI 双路径** | 活跃：`native_deploy.rs:1-1273`（由 `lib.rs:160` 调用）；死路径：`DeployingView.ts`、`main.ts:3,6-7`、`wshub/main.rs:8-13`、`wshub/lib.rs:25-34,77-92,166-171` | 维护陷阱：修改 `DeployingView.ts` 或 3 个部署命令在生产 `-deploying` 模式下完全无效 |
| **P2** | **PowerShell 部署脚本复制粘贴 ~180 LOC** | `Apply-DeployOpt.ps1` vs `Apply-DesktopOpt.ps1`：`Set-RegValue` (`:26-54` vs `:28-59`)、`Apply-PowerPlan` (`:210-291` vs `:107-194`)、`Apply-EdgeUninstall` (`:184-208` vs `:451-471`)、GeoID 表 | 修复电源计划或 Edge 卸载逻辑时易漏改其中一份 |
| **P2** | **OutDate 默认文案 3 份且漂移** | `template.rs:182-227`、`validation.ts:139-148` vs `Show-OutDateWarning.ps1:79` | 文案漂移（`"建议确认是否已有更新版本。"` vs `"建议关注是否已有更新版本镜像。"`）；预览时 TS 与 Rust 双重展开模板 |
| **P2** | **校验、模板展开与 YAML 序列化 TS ↔ Rust 重复** | 主机名 `template.rs:137` vs `validation.ts:11`；`TargetReleaseVersion` 仅 TS `:113`；预设名/只读表 `profiles.rs:7,126` vs `validation.ts:591` & `studioStore.tsx:37`；日期模板 `encoding.rs:248` vs `validation.ts:163`；YAML 预览 `validation.ts:607` vs `serde_yaml_ng`；代理校验 `proxy.rs:58` vs `SettingsView.tsx:48`；通配符 `encoding.rs:321` vs `utils.ts:48` | CLI 绕过 `TargetReleaseVersion`（`/^\d{2}H[12]$/`）格式校验；手写 TS YAML 预览可能与磁盘 `serde_yaml_ng` 输出不一致 |
| **P2** | **包/工具箱可用性、排序与导入启发式跨 3 层重复** | `SoftwareStep.tsx:266-352,1037` vs `template.rs:640-820`；`SoftwareStep.tsx:623` vs `toolbox_builder.rs:281`；`ImportModal.tsx:34-43,89-99` & `ReplaceSoftwareDialog.tsx:58-82` vs `pack_manager`/`importer`；`Pack-WindsysToolsPlus.ps1:50-75` vs `toolbox_builder.rs:197-280` | `CatalogBundle` 已下发 `onlineUpdatable`，UI 仍自行重算；`Pack-WindsysToolsPlus.ps1` 用正则解析 YAML 易脆 |
| **P2** | **`windsys-core` 与 Studio 后端内部辅助函数重复** | `pack_manager.rs:2823` (`percent_decode_simple`) vs `pack_builder.rs:416`；`pack_manager.rs:2847` (`decode_basic_html_entities`) vs `pack_builder.rs:381`；`pack_manager.rs:448` (`find_latest_matching_pack`) vs `template.rs:106`；`pack_manager.rs:3157` (`fetch_app_update_text`) 独立 HTTP/curl 客户端；`studio/lib.rs:447-460` 直读 `custom-packs-manifest.json` 绕过 `importer::read_custom_packs_manifest` | 解码、归档选择、HTTP 重试/代理与清单解析语义分叉 |
| **P2** | **`importer.rs` 混用 PascalCase 与 camelCase** | `importer.rs:40-64,1005,1297,1439,1554,1599`（`Ok`/`Kind`/`Id`/`File`/`ToolboxItems`）vs 其他全部模块的 `camelCase` | 注意：`tests/Test-Workflow.ps1:254-273,530-550` 断言 PascalCase，改造须保持向后兼容（`#[serde(alias)]` 或原子 PR） |
| **P3** | **`windsys-cli.exe` 与 `7z.exe` 查找样板重复** | `Build.ps1`、`Update-Packs.ps1`、`Test-ElevatedPipeline.ps1`、`studio/lib.rs:84`、`Test-Workflow.ps1`、`Init-FromOldEsd.ps1`、`Pack-WindsysToolsPlus.ps1`、`tools.rs:172` | 8 处轻微重复，维护噪声 |

---

## 3. 历史实现与新实现并存深度分析

### 3.1 WSHub：`native_deploy.rs` 不是部署脚本的重复实现
- `apps/wshub/src-tauri/src/native_deploy.rs`（1,273 LOC）**不执行任何系统调优**，也不与 `deploy/*.ps1` 重叠。它是纯原生 Win32 + GDI+（带 GDI32 回退）的 800×400 `-deploying` 进度窗口，仅轮询 `HKCU/HKLM\SOFTWARE\WTDR`、`C:\Windows\Windsys.ini` 与 CPU/内存。
- `WSHub.exe -deploying` 在 `wshub/src-tauri/src/main.rs:20-22` 跳过 WebView2 环境初始化，`lib.rs:159-162` 直接运行 `native_deploy::run_native_deploy_ui()`。**`-deploying` 模式下永不启动 WebView2**。
- `apps/wshub/src/views/DeployingView.ts`（161 LOC）与 3 个部署 Tauri 命令（`get_deploy_message`、`get_cpu_usage`、`get_mem_usage`）及 `CpuSampler` 管理在编译产物中均不可达。

### 3.2 目标系统部署链：闭源历史组件 vs 现代 Rust/PS
- **现阶段必须保留的闭源运行时**：`WTDR.exe`（调度器）、`WTDR.Pack.exe`（软件包解包执行器）、`Deploying_Helper.exe`（就绪辅助），由 `unattend.xml`、`WTDR_Config.ini`、`WindsysTakeover.exe` 调用。
- **已退役的历史工具**：`OutDate.exe` → `Show-OutDateWarning.ps1`；`WPD.exe` → `Apply-DeployOpt.ps1`；Win32Calc `.vbs` → `Create-Win32CalcShortcut.ps1`；`SuperfetchSet.bat` → `SuperfetchSet.ps1`；旧 WSHub → `apps/wshub/`。
- **待收敛的并存双轨**：`runtime/tis/tis.exe`（详见 `TIS_MIGRATION_MATRIX.md`）、`runtime/privacy/OOSU10.exe`（默认关闭）、`WTDR_SysOpt.ini`（`OffHiber`、`DisableWD` 与现代层重叠）。

### 3.3 `profiles/*.yaml` 与 `catalog/*.yaml` 一致性
- `git ls-files profiles/` 确认仅 `pro-standard.yaml` 与 `pro-ltsc-like.yaml` 入库；`pro-standard-261230.yaml` 为 `.gitignore` 忽略的本地 CoW 自定义分支（血统 `# Windsys-Base-Profile: pro-standard`，`appx.strict: true`，`runOOSU10: true`，1 卷 `NewAccount`，`output: {iso:false, esd:false, wim:true}`）。
- `Test-Workflow.ps1:295-315` 已验证 `packs-catalog.yaml` 全部 `defaultPackFile` 匹配 `packFilePattern`。
- 待补齐：`tweaks-catalog.yaml` 缺少机器可读的 `forcedByEea`、`layers`、`legacyTisKey` 与 `osVersionNotes`；`packs-catalog.yaml` / `toolbox-catalog.yaml` 缺少 `coreTracked` 标记。

---

## 4. UI 未暴露但仍生效的 Profile 字段（配置兼容性重点保护！）

> **行为保留与配置兼容红线**：以下字段虽暂无 Studio UI 控件，但均被引擎真实消费。**在补齐 UI 或建立 `CONFIG_COMPATIBILITY_MATRIX.md`（Phase 2A）前，保存 Profile 时绝不可丢弃其原始有效值！**

| 字段路径 | 消费位置 | 当前 Studio UI 状态 | 已知隐患 / 后续建议 |
| :--- | :--- | :--- | :--- |
| `deployUi.wtdrTakeover` | `wim_engine.rs:1951` | `DeployStep.tsx` 无控件 | 若在 YAML 中手动设为 `false`，`wim_engine` 跳过写 `Setup\CmdLine`，但 `render_unattend_xml` 仍输出 `WTDR.exe` 命令（语义不一致，需在 Phase 2 核查） |
| `appx.strict` | `wim_engine.rs:1717` | `AppxStep.tsx` 无控件 | 本地分支 `pro-standard-261230.yaml` 已启用 `true`；保存时必须保留 |
| `volumes[].customUser` & `volumes[].adminGroup` | `template.rs` | `DeployStep.tsx` 无编辑框 | 仅新建卷时初始化为空；保存时须原样保留 |
| `volumes[].descTemplate` | `template.rs` | **静默覆盖 Bug（P1）** | `DeployStep.tsx:247` 会用 `nameTemplate` 静默覆盖 `descTemplate`！违背配置兼容原则，需在 Phase 2A 修复 |
| `meta.registeredOwner`, `meta.timeZone`, `meta.workgroup` | `template.rs`（Unattend） | `DeployStep.tsx` 无编辑框 | 保存时必须保留；可在后续折叠高级区按需暴露 |
| `output.optimizeWim` | `progress.rs:133`, `wim_engine.rs` | `DeployStep.tsx` 无开关 | 保存时必须保留；可评估加入“高级输出”折叠项 |
