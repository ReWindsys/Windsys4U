# TIS_MIGRATION_MATRIX — TIS 专项审计与全量 94 条规则迁移矩阵

> **最新执行状态**：**已完成（Phase 3 M1–M3，含 Win11 26H2 `26300.10253` 全自动 VM 验收）** — `runtime/tis/tis.exe` 已正式退役，`windsys-deploy` 进程守卫与 `render_tis_config` 已清理，只读旧版导入器 `importer::import_legacy_tis_ini`（`windsys-cli import tis-ini`）已上线。详见 `docs/guides/VM_E2E_VERIFICATION_GUIDE.md`。
> **历史基线**：Phase 1 只读审计基线（`dev` 分支，源提交 `8db23ad`）。
> **取证方式**：严格只读检查工作区源码、PE 静态元数据/节区/Authenticode/Manifest/SHA-256、Git 历史（`2f15e38`、`e220c3b`）以及 `runtime/tis/tis.exe` 精确对应的 GPLv3 上游源码（`whatk233/tis` commit `9eb3072913a22d9f2a493896f9213ddb11c4f408`，内置 **94** 条规则）。**全程未执行 `tis.exe` 或任何修改宿主机的二进制。**
> **安全原则**：任何 TIS 规则不得未经审查覆盖现有安全守卫（SSD TRIM、`BootExecute`、`mpssvc`、Defender 基线、纯注册表欧盟 DMA、无 `/aiR`、零 `.vbs`）。

---

## 1. 相关运行时二进制静态取证（只读）

| 资产 | 路径 | 大小 / SHA-256 | 静态取证发现 | 优先级 |
| :--- | :--- | :--- | :--- | :--- |
| **`tis.exe`** | `runtime/tis/tis.exe` | 541,696 B（`FFF218DA8EA3CA2D1BB16350EBFD5A9418F1CBA0CB36A7286F642C9A85EE5CAD`） | x64 PE，编译时间 `2024-03-30 03:00:36 UTC`，`TIS - 0.2.6 (9eb3072)`。**未签名（`NotSigned`）、UPX 加壳（`UPX0`/`UPX1`/`.rsrc`）、AutoIt3 编译（`AU3!`）**。嵌入 XML Manifest 强制 **`requestedExecutionLevel="requireAdministrator"`**。 | **P0**（AV 误杀 + 首登 UAC + 不可审计黑盒） |
| **`OOSU10.exe`** | `runtime/privacy/OOSU10.exe` | 1,908,488 B（`22D3A45792B749E70B908088E95C19ABAE0707B248FCB83744B23BC6F662425B`） | O&O ShutUp10++ `v1.9.1435.396`，Authenticode `Valid`（签名商 `O&O Software GmbH`，证书过期于 `2025-03-06` 含时间戳）。默认关闭（`runOOSU10: false`）。 | **P2** |
| **`ooshutup10.cfg`** | `runtime/privacy/ooshutup10.cfg` | 2,244 B（211 行） | OOSU10 v1.9.1435 配置：**41 项启用（`+`）**、约 150 项禁用（`-`）。 | **P2** |
| **`WTDR.exe`** | `runtime/wtdr/WTDR.exe` | 1,900,032 B | `FileVersion: 0.8.3.1`，`ProductVersion: 3.3.14.5`，`NotSigned`，UPX 加壳，无 `<trustInfo>`（沿用调用者权限），解释执行 `WTDR_Config.ini` 与 `WTDR_SysOpt.ini`。 | **P2** |
| **`SuperfetchSet.ps1`** | `deploy/SuperfetchSet.ps1` | 2,871 B（66 行） | 纯 PS 5.1 工具箱脚本（无 `.vbs`，切换 `SysMain`）。注：`wim_engine.rs:1926` 多余拷贝进了 `ModernOpt/`。 | **P3** |

---

## 2. 仓库内 TIS 代码与配置引用地图

| 文件 | 行号 | 符号 / 键 | 角色 |
| :--- | :--- | :--- | :--- |
| `catalog/tweaks-catalog.yaml` | L1-30, L32-748 | `forcedDisabledTisKeys` (28), `tweaks` (74：`tis`:27, `offline_reg`:8, `deploy_ps1`:19, `desktop_ps1`:20) | 调优元数据；`runOOSU10` 在 L398-408 |
| `catalog/options-help.yaml` | L27-31 | `osUpdateHook` | 说明原地升级重跑 TIS + ModernOpt |
| `catalog/toolbox-catalog.yaml` | L52-62, L334-345 | `superfetchset`, `oosu10` | 工具箱引用 |
| `profiles/pro-standard.yaml` / `pro-ltsc-like.yaml` | L96-170 / L81-155 | `securityAndTweaks`（`runOOSU10: false`） | 官方只读预设（本地分支 `pro-standard-261230.yaml` 设为 `true`） |
| `crates/windsys-core/src/template.rs` | L306-446 | `render_wtdr_config` | 在 `[Deploying] Task1` (L385)、`[FirstDesktop] Task3` (L394)、`[OSUpdate] U_Task1/D_Task2` (L421,L425) 输出 `tis.exe /tweak`；`LogonRunasAdmin=0` (L437) |
| `crates/windsys-core/src/template.rs` | L483-550 | `render_wtdr_sysopt*` | 输出 `WTDR_SysOpt.ini`（`OffHiber`、`DisableWD`、`Wallpaper`、`ClearIconCache=1`） |
| `crates/windsys-core/src/template.rs` | L847-919 | `render_tis_config` | 输出 `tis\config.ini`（UTF-8 NoBOM + CRLF）：28 强禁 + 27 `target: tis` + 4 动态同步 + 2 额外硬编码 `false` = **61 条去重规则**（`Security/DisableSmartScreen` 与强禁列表重合 1 条） |
| `crates/windsys-core/src/template.rs` | L930-1072 | `render_modernopt_config_json` | 输出 `ModernOpt\config.json`（硬编码 7 字符串 + 45 布尔调优回退） |
| `crates/windsys-core/src/offline_reg.rs` | L430-1306 | `apply_offline_registry_tweaks` | 离线修补 4 个 Hive；与 9 条活跃 TIS 规则重叠/拆分，接管了 `2f15e38` 隔离的 8 条旧 TIS 规则 |
| `crates/windsys-core/src/wim_engine.rs` | L1849-1980 | `finish_with_source` | 强依赖 `runtime/tis/tis.exe`（L1885-1892，缺失即构建失败）；按 `runOOSU10` 拷贝 `runtime/privacy` |
| `crates/windsys-core/src/importer.rs` | L1-1896 | — | **零 `tis\config.ini` 导入支持**（仅解析 `WTDR.Pack` `@@Pack@@\Config.ini`） |
| `crates/windsys-deploy/src/{policy,main}.rs` | `policy.rs:132-140,353`; `main.rs:528` | `evaluate_tick` / 重启前检查 | 等待 `tis.exe` 退出再触发重启接管 |
| `deploy/Apply-DeployOpt.ps1` / `Apply-DesktopOpt.ps1` | 各相位函数 | `Invoke-OOSU10`, `PreTis`, `Main`, `ReassertPolicies` | 现代 PowerShell 执行层 |
| `apps/windsys-studio/src/features/tweaks/TweaksStep.tsx` | L1-948 | `TweaksStep` | 仅展示原始 `target` 字符串（L918），未暴露 `tisKey` 或 `forcedDisabledTisKeys` |
| `scripts/Init-FromOldEsd.ps1` | L5, L143-172, L233 | ESD 迁移 | 提取 `tis.exe`、`OOSU10.exe`、`ooshutup10.cfg` |
| `tests/Test-Workflow.ps1` | L147, L378-403 | 烟测与 DryRun 校验 | 断言 `tis.exe` 存在、阶段顺序 `PreTis -> tis -> Main -> RunDll32`、以及 13 条隔离规则 `apply=0` |

---

## 3. `tis\config.ini` 结构与执行生命周期

### 3.1 配置格式与编码
- 目标路径：`C:\Windsys_Setup\tis\config.ini`（UTF-8 without BOM + CRLF，`template.rs:1158-1161`）。
- 格式：`[<Category>/<RuleName>]` 下设 `apply=<0|1>` 与 `applyDefaultUser=<0|1>`（未写 `applyMode=` 与 `showWindow=`）。
- 缺省语义：`whatk233/tis@9eb3072` `config.au3:15-28` 中未写入的内置规则默认 `apply=0`（不执行）。
- 编码说明：AutoIt `IniRead()` 调 Win32 `GetPrivateProfileStringW`（无 UTF-16 BOM 时走 ANSI/CP936），当前全 ASCII 键名和 `0/1` 值暂安全。

### 3.2 5 阶段执行轨迹
1. **离线构建期**：拷贝 `runtime/tis/`、覆盖渲染 `tis\config.ini`、执行 `offline_reg::apply_offline_registry_tweaks`。
2. **`[Deploying]`（WinPE→Specialize，`SYSTEM`，`SystemSetupInProgress=1`）**：`tis.exe /tweak` 调 `reg load HKLM\WIS_NTUSER C:\Users\Default\ntuser.dat` 写默认用户键，结束时**仅执行一次无重试无错误校验的 `reg unload`**；不重启 Explorer。
3. **`[DeployOK]`（Specialize 末尾，`SYSTEM`）**：`Apply-DeployOpt.ps1 -Phase Deploy`（若 `runOOSU10=true` 先跑 `OOSU10.exe`，再重申 HKLM、写 EEA `Oobe.xml` 并挂载 `Default\NTUSER.DAT` 同步 GeoID、卸载 Edge、处理保留存储与休眠）。
4. **`[FirstLogon]`（OOBE 后，`SYSTEM`，`SystemSetupInProgress=0`）**：`taskkill msedge.exe` → `Apply-DeployOpt.ps1 -Phase FirstLogon`（不运行 TIS）。
5. **`[FirstDesktop]`（交互用户会话，`LogonRunasAdmin=0`）**：`taskkill msedge.exe` → `Apply-DesktopOpt.ps1 -Phase PreTis`（仅提权时跑 OOSU10）→ **`tis.exe /tweak`**（含 `#RequireAdmin` 清单，无条件强杀并错误重启 Explorer）→ `Apply-DesktopOpt.ps1`（`Main`，再次杀并重启 Explorer）→ `RunDll32 UpdatePerUserSystemParameters`（重复）。
6. **`[OSUpdate]`（原地升级，`SystemSetupInProgress=0`）**：`U_Task1`（`tis.exe /tweak`）→ `U_Task2`（`Apply-DeployOpt.ps1`）→ `D_Task1`（`PreTis`）→ `D_Task2`（`tis.exe /tweak`）→ `D_Task3`（`Apply-DesktopOpt.ps1`）→ `D_Task4`（`RunDll32`）。

---

## 4. 全量 94 条 TIS v0.2.6 规则迁移矩阵

状态图例：`DUP`（原生已 100% 替代，TIS 仍冗余运行）、`PARTIAL`（原生部分实现，存在缺口）、`TIS-ONLY`（尚未迁移，移除 TIS 会丢失功能）、`REPLACED`（已原生替代并隔离为 `apply=0` 或未输出）、`OBSOLETE`（Win11 24H2–26H2+ 已失效/无意义）、`UNSAFE`（违反安全底线或默认危险）。

### 第一组：当前 `tis\config.ini` 活跃/动态规则（31 条：27 `target: tis` + 4 跨组件同步）

| # | TIS 规则键 | TIS v0.2.6 实际行为 | Windsys4U ID（默认） | 状态 | Win11 24H2–26H2+ 兼容 | 安全评级 | 现归属 | 目标归属与现代实现 | 优先级 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `OOBE/BypassNRO` | `HKLM\...\OOBE\BypassNRO=1` (DW) | `bypass.oobeBypassNro` (`true`) | **DUP** | 有效（注册表仍被读取） | 安全 | `offline_reg:608`, `DeployOpt:326`, `tis` | 仅保留原生 | P1 |
| 2 | `Shell/UnsupportedHardwareNotification` | `HKCU\Control Panel\UnsupportedHardwareNotificationCache\SV2=0` | `bypass.hideUnsupportedHardwareWatermark` (`true`) | **DUP** | 有效（需 `.DEFAULT`+`HKCU`） | 安全 | `offline_reg:1005`, `DeployOpt:334`, `DesktopOpt:205`, `tis` | 原生补写 `NTUSER.DAT`，去 TIS | P1 |
| 3 | `OOBE/SetPersonalDataExportIsShow_230627` | `HKCU\...\PersonalDataExport\PDEShown=2` | `disablePersonalDataExportNotice` (`true`) | **DUP** | 有效（KB5028723+） | 安全 | `offline_reg:781,1084`, `DeployOpt:535`, `DesktopOpt:256`, `tis` | 仅保留原生 | P1 |
| 4 | `Settings/DisableSearchBoxSuggestions` | `HKCU\...\Policies\Microsoft\Windows\Explorer\DisableSearchBoxSuggestions=1` | `disableSearchBoxSuggestions` (`true`) | **DUP** | 有效 | 安全 | `offline_reg:819,1284`, `DeployOpt:444`, `DesktopOpt:277`, `tis` | 仅保留原生 | P1 |
| 5 | `Service/DisableDiagTrackService` | `sc config DiagTrack start=disabled` + `net stop`（受 `_T_Run` bug 仅 Sysprep 执行） | `disableTelemetry` (`true`) | **DUP** | 有效 | 安全 | `DeployOpt:472`, `tis` | `offline_reg` 补写 `Services\DiagTrack\Start=4` + `DeployOpt` | P1 |
| 6 | `OOBE/DisableFristLoginInstallOD` | 删 `Run\OneDriveSetup` 及 4 处 `OneDrive.lnk`（`%AppData%` 受 `_T_Run` bug 影响） | `disableOneDriveAutoInstall` (`true`) | **PARTIAL** | 有效 | 安全 | `offline_reg:1029`, `DesktopOpt:264`, `tis` | `offline_reg` + `DeployOpt`（清 Default/Public/Admin `.lnk`）+ `DesktopOpt` | P1 |
| 7 | `Security/EnableFilterAdministratorToken` | `HKLM\...\Policies\System\FilterAdministratorToken=1` | `filterAdminToken` (`true`) | **PARTIAL** | Win11 内置 Admin 跑 Store 必需 | 安全必需 | `offline_reg:696`, `tis` | `offline_reg` + `DeployOpt`（`OSUpdate` 复原） | P1 |
| 8 | `Optimize/DisbaleWindowsErrorReporting` | `WER\{Disabled=1, LoggingDisabled=1}`；`PCHealth\ErrorReporting\DoReport=0` | `disableWer` (`true`) | **PARTIAL** | `WER` 有效；`PCHealth` 自 Vista 过时 | 安全 | `offline_reg:833`, `DeployOpt:496`, `tis` | `offline_reg` + `DeployOpt` 补 `LoggingDisabled=1`，弃 `PCHealth` | P1 |
| 9 | `Shell/Explorer/DismPP_ShowFileExtName` | `HKCU\...\Explorer\Advanced\HideFileExt=0` | `showFileExt` (`true`) | **PARTIAL** | 有效 | 安全 | `offline_reg:1143`, `tis` | `offline_reg` + `DesktopOpt`（补在线与 `OSUpdate`） | P1 |
| 10 | `Shell/Explorer/DismPP_ShowRecent_0` | `HKCU\...\Explorer\ShowRecent=0` | `hideQuickAccessRecent` (`true`) | **PARTIAL** | 有效（须配合 `Start_TrackDocs=0`） | 安全 | 原生仅写 `Start_TrackDocs`；`ShowRecent=0` **仅 TIS** | `offline_reg` + `DesktopOpt` 同写 `ShowRecent=0` 与 `Start_TrackDocs=0` | **P0** |
| 11 | `Security/DisableRemoteRegistry` | `SecurePipeServers\winreg\RemoteRegAccess=1`；`Services\RemoteRegistry\Start=4` | `disableRemoteRegistry` (`true`) | **TIS-ONLY** | 有效（默认手动 3） | 安全 | `tis` | `offline_reg` (`SYSTEM`) + `DeployOpt` | P1 |
| 12 | `Security/DisableSecurityCenterNotifications` | `Defender Security Center\Notifications\DisableNotifications=1`；旧 `Security Center\*` | `defender == "disabled"` (`false`) | **TIS-ONLY** | 现代键有效；旧键已过时 | 谨慎（仅关 Defender 时） | `tis` (`template.rs:892`) | `offline_reg` + `DeployOpt`（条件写入） | P2 |
| 13 | `Optimize/DisbaleNonBestEffortLimit` | `Policies\Microsoft\Windows\Psched\NonBestEffortLimit=0` | `disableBandwidthLimit` (`true`) | **TIS-ONLY** | 有效（低影响） | 安全 | `tis` | `offline_reg` + `DeployOpt` | P2 |
| 14 | `Shell/Explorer/DismPP_OpenExplorerShowThisPC` | `HKCU\...\Explorer\Advanced\LaunchTo=1` | `openExplorerThisPC` (`true`) | **TIS-ONLY** | 有效 | 安全 | `tis` | `offline_reg` (`NTUSER.DAT`) + `DesktopOpt` | P1 |
| 15 | `Shell/Explorer/ThisPCLnk` | `HideDesktopIcons\NewStartPanel\{20D04FE0-3AEA-1069-A2D8-08002B30309D}=0` | `showThisPCIcon` (`true`) | **TIS-ONLY** | 有效（HKCU 可覆盖 HKLM） | 安全 | `tis` | `offline_reg` (`SOFTWARE` + `NTUSER.DAT`) + `DeployOpt` + `DesktopOpt` | P1 |
| 16 | `Shell/Explorer/UserLnk` | `HideDesktopIcons\NewStartPanel\{59031a47-3f72-44a7-89c5-5595fe6b30ee}=0` | `showUserFolderIcon` (`true`) | **TIS-ONLY** | 有效 | 安全 | `tis` | `offline_reg` (`SOFTWARE` + `NTUSER.DAT`) + `DeployOpt` + `DesktopOpt` | P1 |
| 17 | `Shell/Explorer/DismPP_RemoveShotcutArrowIcon` | 释放 `%SystemRoot%\Blank.ico` + `Shell Icons\29` (`REG_EXPAND_SZ`) | `removeShortcutArrow` (`false`) | **TIS-ONLY** | **脆弱**（图标缓存/DPI 易现黑白块） | 谨慎（默认关） | `tis`（内嵌 hex） | `wim_engine` 写 318B 透明 `Blank.ico` + `offline_reg` + `DeployOpt` | P2 |
| 18 | `Shell/Explorer/DismPP_ShowFrequent_0` | `HKCU\...\Explorer\ShowFrequent=0` | `hideQuickAccessFrequent` (`true`) | **TIS-ONLY** | 有效 | 安全 | `tis` | `offline_reg` (`NTUSER.DAT`) + `DesktopOpt` | P1 |
| 19 | `Shell/DismPP_DisableStartMenuNotifyNewApps` | `HKCU\...\Explorer\Advanced\Start_NotifyNewApps=0` | `disableStartMenuNewAppHighlight` (`true`) | **TIS-ONLY** | Win10 键大多失效；Win11 用 `HideRecentlyAddedApps=1` | 安全 | `tis` | `offline_reg` + `DeployOpt`/`DesktopOpt` 写 `HideRecentlyAddedApps=1` + 兼容旧键 | P2 |
| 20 | `Settings/DismPP_EnableWindowsPhotoViewer` | `Windows Photo Viewer\Capabilities\FileAssociations` 10 项 `REG_SZ` | `enablePhotoViewer` (`false`) | **TIS-ONLY** | 有效（仅注册打开方式，不触 UCPD 默认关联） | 安全 | `tis` | `offline_reg` + `DeployOpt` | P2 |
| 21 | `Settings/EnableDeveloperMode` | `AppModelUnlock\AllowDevelopmentWithoutDevLicense=1` | `enableDeveloperMode` (`false`) | **TIS-ONLY** | 有效 | 谨慎（默认关） | `tis` | `offline_reg` + `DeployOpt` | P2 |
| 22 | `Shell/Explorer/DismPP_Delete_ContextMenuHandlers_OfflineFiles` | 删 3 处 `HKCR` `Offline Files` (`{474C98EE-CF3D-41f5-80E3-4AAB0AB04301}`) | `disableOfflineFilesMenu` (`true`) | **TIS-ONLY** | **脆弱**（`TrustedInstaller` 所有权 + LCU 复原） | 安全 | `tis` | **现代化**：`Shell Extensions\Blocked\{474C98EE-...}=""`（免 ACL、抗 LCU、可逆） | P1 |
| 23 | `Shell/Explorer/DismPP_Delete_ContextMenuHandlers_Sharing` | 删 5 处 `HKCR` `Sharing` (`{f81e9010-6ea4-11ce-a7ff-00aa003ca9f6}`) | `disableSharingMenu` (`true`) | **TIS-ONLY** | 同 #22 | 安全 | `tis` | **现代化**：`Shell Extensions\Blocked\{f81e9010-...}=""` | P1 |
| 24 | `IME/DismPP_MSPinyin_DefaultEng` | `HKCU\...\InputMethod\Settings\CHS\Default Mode=1` | `msPinyinDefaultEng` (`true`) | **TIS-ONLY** | 简中微软拼音有效 | 安全 | `tis` | `offline_reg` (`NTUSER.DAT`) + `DesktopOpt` | P1 |
| 25 | `IME/MSPinyin_EnableAutoCorrection` | `HKCU\...\InputMethod\Settings\CHS\Enable Auto Correction=1` | `msPinyinAutoCorrection` (`true`) | **TIS-ONLY** | 简中微软拼音有效 | 安全 | `tis` | `offline_reg` (`NTUSER.DAT`) + `DesktopOpt` | P1 |
| 26 | `IME/DismPP_MSPinyin_EnableFuzzyInput` | `Enable Fuzzy Input=1` + `EnableSmartFuzzyPinyin=1` | `msPinyinFuzzyInput` (`false`) | **TIS-ONLY** | 简中微软拼音有效 | 安全 | `tis` | `offline_reg` (`NTUSER.DAT`) + `DesktopOpt` | P2 |
| 27 | `IME/DismPP_HideHelpBtnOnLangBar` | `CTF\LangBar\ItemState\{ED9D5450-...}\DemoteLevel=3` | `hideLangBarHelp` (`true`) | **TIS-ONLY** | 旧浮动语言栏（无害） | 安全 | `tis` | `offline_reg` (`NTUSER.DAT`) + `DesktopOpt` | P2 |
| 28 | `IME/DismPP_HideLangBarToTaskbar` | `CTF\LangBar\{ShowStatus=4, ExtraIconsOnMinimized=0}` | `hideLangBarToTaskbar` (`true`) | **TIS-ONLY** | 有效 | 安全 | `tis` | `offline_reg` (`NTUSER.DAT`) + `DesktopOpt` | P2 |
| 29 | `WU/DismPP_AutoInstallMinorUpdates` | `WindowsUpdate\AU\AutoInstallMinorUpdates=1` | `wuAutoInstallMinor` (`true`) | **TIS-ONLY** | 传统 AU 策略（无害） | 安全 | `tis` | `offline_reg` + `DeployOpt` | P2 |
| 30 | `WU/DismPP_NoAutoRebootWithLoggedOnUsers` | `WindowsUpdate\AU\NoAutoRebootWithLoggedOnUsers=1` | `wuNoAutoRebootLoggedOn` (`true`) | **TIS-ONLY** | 部分有效（Win11 主用 Active Hours） | 安全 | `tis` | `offline_reg` + `DeployOpt` | P2 |
| 31 | `WU/DontOfferThroughWUAU` | `Policies\Microsoft\MRT\DontOfferThroughWUAU=1` | `wuSkipMsrt` (`true`) | **TIS-ONLY** | 有效（屏蔽每月 KB890830） | 安全 | `tis` | `offline_reg` + `DeployOpt` | P2 |

### 第二组：强制禁用（`apply=0`）规则（30 条：28 条在 `forcedDisabledTisKeys` + 2 条仅硬编码于 `template.rs:899,906`）

| # | TIS 规则键 | TIS 行为 / 已实证缺陷 | 状态 | Win11 兼容 | 安全评级 | 目标处理 | 优先级 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 32 | `Optimize/DeleteScheduledDefrag` | `schtasks /Delete /F /tn \Microsoft\Windows\Defrag\ScheduledDefrag` | **UNSAFE** | 破坏 SSD TRIM | **红线禁止** | 永久舍弃 | **P0** |
| 33 | `Security/DisableSpectreMeltdownPatch` | `FeatureSettingsOverride{,Mask}=3` | **UNSAFE** | 关闭 CPU 侧信道缓解 | **红线禁止** | 永久舍弃 | **P0** |
| 34 | `Security/EnableIntelTSX` | 删除 `Kernel\DisableTsx` | **UNSAFE** | 暴露 CVE-2019-11135 | **危险** | 永久舍弃 | P1 |
| 35 | `Security/Network_EnableOldSecureProtocols` | `SecureProtocols=10880`（启用 TLS 1.0/1.1） | **UNSAFE** | 违反 RFC 8996 | **红线禁止** | 永久舍弃 | **P0** |
| 36 | `Optimize/Less_AutoEndTasks_AppTimeout` | `AutoEndTasks=1`, `HungAppTimeout=5000`, `WaitToKillServiceTimeout=1000`（且写错到 HKCU） | **UNSAFE** | 强杀丢数据与关机竞态 | **危险** | 永久舍弃 | P1 |
| 37 | `Security/Network_DisableFireWall` | 硬编码 `ControlSet001`（漏列于 `forcedDisabledTisKeys`，仅 `template.rs:899` 拦截） | **REPLACED** | 硬编码 ControlSet | 原生安全（保留 `mpssvc`） | 暂补入 `forcedDisabledTisKeys`，随 TIS 退役 | P1 |
| 38 | `Optimize/EnableUltimatePerformancePowerPlan` | 错 GUID 且破坏 S0ix/双 CCD X3D/续航 | **REPLACED** | 非工作站/X3D 异常 | 盲开不安全 | 保留原生 `powerPlan: auto` | P2 |
| 39 | `Security/DisableSmartScreen` | 错写 `REG_DWORD=0`（应为 `REG_SZ="Off"`） | **REPLACED** | TIS 实现损坏 | 安全敏感 | 保留原生 | P2 |
| 40 | `Security/DisableExecuteRiskWarn` | 错写 `ModRiskFileTypes` 且含 `.vbs` | **REPLACED** | TIS 损坏且涉 `.vbs` | 谨慎 | 保留原生 | P2 |
| 41 | `Security/DisbaleAutoRun` | 错写 `Policies\Microsoft\Windows\Explorer` | **REPLACED** | TIS 损坏 | 安全 | 保留原生 | P2 |
| 42 | `Shell/DismPP_DisableWinSomePromotionTips` | `SubscribedContent-338389Enabled=1`（反转）+ `RotatingLockScreenEnable`（拼错） | **REPLACED** | TIS 损坏 | 安全 | 保留原生（全 12 项 CDM） | P2 |
| 43 | `Shell/DismPP_SetWallpaperHighQuality` | `JPEGImportQuality=256`（越界，上限 100） | **REPLACED** | TIS Bug | 安全 | 保留原生（`100`） | P2 |
| 44 | `Shell/Explorer/DismPP_NewShortcutNotAddNotes` | AutoIt `REG_BINARY` 写入 8 字节 ASCII `'0'` 而非 4 字节 `0x00` | **REPLACED** | TIS 损坏 | 安全 | 保留原生 | P2 |
| 45 | `Settings/DismPP_EnableKeypad` | 漏写 `.DEFAULT="2147483650"` 登录屏键 | **REPLACED** | TIS 不完整 | 安全 | 保留原生 | P2 |
| 46 | `Optimize/DisableHibernate` | `_T_Run` bug 致桌面时机失效 | **REPLACED** | 缺陷 | 谨慎 | 保留 `DeployOpt`（移除 `WTDR_SysOpt.ini OffHiber` 重复） | P2 |
| 47 | `OOBE/SetPersonalDataExportIsShow` | `PDEShown=1`（仅硬编码 `false` 于 `template.rs:906`） | **OBSOLETE** | 2023 年后已被 `=2` 取代 | 安全 | 随 TIS 舍弃 | P3 |
| 48–49 | `Service/DisableHomeGroupService`, `Shell/Explorer/DismPP_Attributes_2962489612` | HomeGroup 服务与 CLSID | **OBSOLETE** | Win10 1803 已移除 | 安全 | 永久舍弃 | P3 |
| 50–51 | `Shell/DismPP_HidePeopleBar`, `Shell/DismPP_HideTaskBarCortana` | Win10 人脉栏与 Cortana（且冲突 `taskbarSearchMode`） | **OBSOLETE** | Win11 已移除 | 安全 | 永久舍弃 | P3 |
| 52–61 | `IE/*`（10 条：`DismPP_DisbaleSuggestedSites`, `DismPP_EnableFormSuggest`, `DismPP_OpenInForeground_1`, `DismPP_PopupsUseNewWindow_2`, `DismPP_ShortcutBehavior_1`, `DismPP_SkipFirstRunSettings`, `EnableClearType`, `EnableDotNotTrack`, `EnableWarnOnClose`, `SetStartPageBlank`） | 旧版 IE11 注册表键 | **OBSOLETE** | Win11 已退役 IE11 桌面 | 安全 | 永久舍弃 | P3 |

### 第三组：未写入 `tis\config.ini` 的内置规则（33 条，默认 `apply=0`）

| # | TIS 规则键 | TIS 行为 | 状态 | Win11 兼容 | 评估 / 目标处理 | 优先级 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 62 | `Optimize/DisableReservedStorage` | DISM 关保留存储 | **REPLACED** | `SystemSetupInProgress=1` 时失败 | 保留原生（`DeployOpt:271` 延至 `FirstLogon`） | P3 |
| 63 | `Settings/DisableStickyKeys` | `StickyKeys\Flags="506"` | **REPLACED** | 有效 | 保留原生 | P3 |
| 64 | `Settings/EnableShowFileExt` | 与 #9 重复 | **REPLACED** | 有效 | 保留原生 | P3 |
| 65 | `Shell/Explorer/DismPP_DisableAutoplay` | `DisableAutoplay=1` | **REPLACED** | 有效 | 保留原生 | P3 |
| 66 | `Shell/Explorer/EnableWin11FullContextMenu` | 错写 `REG_DWORD=""` | **REPLACED** | TIS 损坏 | 保留原生（`REG_SZ=""`） | P3 |
| 67–76 | `Shell/Taskbar/{Align_Win11/{Center,Left}, Searchbox_Win11/{Bar,Hide,IconAndLable,IconOnly}, TaskView_Win11/{Hide,Show}, Widgets_Win11/{Hide,Show}}` (10) | `TaskbarAl`、`SearchboxTaskbarMode`、`ShowTaskViewButton`、`TaskbarDa`（24H2+ 被 UCPD 拦截） | **REPLACED** | `TaskbarDa` 受 UCPD 限制 | 保留原生（`AllowNewsAndInterests=0` 等） | P3 |
| 77–78 | `Shell/Taskbar/Chat_Win11/{Hide,Show}` (2) | Win11 21H2–22H2 Teams Chat | **OBSOLETE** | 23H2/24H2+ 已移除 | 舍弃 | P3 |
| 79 | `Shell/DisableFeed` | Win10 资讯与兴趣 | **OBSOLETE** | 仅 Win10 | 舍弃 | P3 |
| 80 | `Shell/Explorer/DismPP_Attributes_2696937728` | 隐藏 Win7/8 Favorites | **OBSOLETE** | 已替代 | 舍弃 | P3 |
| 81 | `Settings/EnableHttp1_1_Http_2` | 启用 HTTP/1.1 & HTTP/2 | **OBSOLETE** | 现代 Windows 默认开启 | 舍弃 | P3 |
| 82 | `Optimize/ClearPageFileAtShutdown` | 关机清空页面文件（硬编码 `ControlSet001`） | **UNSAFE** | 慢关机 + SSD 写入磨损 | 不迁移 | P3 |
| 83–84 | `Security/DisableComputerRestore`, `Security/DisbaleSystemRestore` | 禁用系统还原 | **UNSAFE** | 失去回滚安全网 | 不默认迁移 | P3 |
| 85 | `Service/DismPP_DisablePcaSvcService` | 禁用 `PcaSvc` | **UNSAFE** | 破坏兼容层与反作弊/安装器 | 不迁移 | P3 |
| 86 | `Security/DismPP_DisableAutoShare` | 禁 `C$`/`ADMIN$` | **NOT MIGRATED** | 有效 | 谨慎（破坏局域网管理共享），远期企业可选默认关 | P3 |
| 87 | `Security/DismPP_DisableRemoteAssistance` | `AllowToGetHelp=0` | **NOT MIGRATED** | 有效 | 安全，远期可选加固 | P3 |
| 88 | `Optimize/DisbalePreventNetworkTrafficPreUserSignIn` | OneDrive 登录前网络阻断 | **NOT MIGRATED** | 有效 | 安全，可并入 `disableOneDriveAutoInstall` | P3 |
| 89 | `Settings/ClearRecentDocsOnExit` | 退出清除最近文档 | **NOT MIGRATED** | 有效 | 安全，远期隐私可选 | P3 |
| 90 | `Settings/PowerMenuShowSleepOption` | 电源菜单显示睡眠 | **NOT MIGRATED** | 有效 | 通常已默认显示，无需迁移 | P3 |
| 91 | `Settings/DismPP_EnableColorPrevalence` | 标题栏/任务栏主题色 | **NOT MIGRATED** | 有效 | 安全，远期外观可选 | P3 |
| 92–93 | `Shell/Explorer/DismPP_Delete_{D6791A63-..., e2bf9676-...}` | 删便携设备/现代共享经典菜单 | **NOT MIGRATED** | `TrustedInstaller` 风险 | 若添加须改用 `Shell Extensions\Blocked` | P3 |
| 94 | `Shell/Explorer/DismPP_ShowBasedOnVelocityId_6527944` | 恢复经典右键 CMD | **OBSOLETE** | Win11 已用 Windows Terminal | 舍弃 | P3 |

---

## 5. TIS 与 Windsys4U 的 10 大冲突、重叠与缺陷

1. **[P0] `#RequireAdmin` Manifest 冲突 `LogonRunasAdmin=0`**：`template.rs:437` 在标准 UAC 下设 `LogonRunasAdmin=0`，导致 `NewAccount`（或开 `FilterAdministratorToken=1` 的 `Admin`）在 `[FirstDesktop] Task3` 触发意外 UAC 弹窗或 `ERROR_ELEVATION_REQUIRED (740)` 静默失败，**全部 21 项 TIS 独占用户态调优失效**。
2. **[P0] 未签名 UPX AutoIt3 与默认启用 Defender 冲突**：在 `defender: enabled` 基线下高概率触发误杀隔离。
3. **[P0] 双重强杀 Explorer 与损坏重启**：`tis.exe` `_Exit()` 杀 Explorer 后调未展开的 `Run("%SystemDrive%\Windows\Explorer.EXE")` 导致重启失败；紧接 `Task4` 再杀重启一次，`Task5` 又重复 `RunDll32`。
4. **[P1] `_T_Run` 引擎 Bug 令全部 `defaultApplyMode: desktop` 失效**：未写 `applyMode=` 时 TIS 内部覆写为 `"sysprep"`，`DisableDiagTrackService` 和 `%AppData%` 下的 `OneDrive.lnk` 清理在桌面与 `[OSUpdate]` 不执行。
5. **[P1] `Default\NTUSER.DAT` 卸载竞争**：`tis.exe` 在 `[Deploying]` 执行单次无重试无校验的 `reg unload`，紧接着 `[DeployOK]` `Apply-DeployOpt.ps1:145` 挂载同一 Hive 写入 EEA GeoID，存在锁冲突风险。
6. **[P1] 10 项双轨重叠与 `hideQuickAccessRecent` 拆分**：5 项 100% 重复（#1–#5），5 项拆分（#6–#10，其中 `hideQuickAccessRecent` 原生缺 `ShowRecent=0`）。
7. **[P1] `OOSU10++`（`runOOSU10: true`）3 处策略覆盖漏洞**：① `[Deploying]` TIS 先于 `[DeployOK]` OOSU10 执行被后者覆盖；② `Apply-DeployOpt.ps1`/`Apply-DesktopOpt.ps1` 缺少 `else` 复原分支，用户显式设为 `false` 的开关被 OOSU10 静默覆盖；③ `NewAccount` 非提权首登跳过 `PreTis` 的 OOSU10。
8. **[P2] `WTDR_SysOpt.ini` 重叠**：`OffHiber` 与 `Apply-DeployOpt.ps1:313` 重叠；`DisableWD` 与 `offline_reg.rs:647` + `Apply-DeployOpt.ps1:424` 重叠。
9. **[P2] `tweaks-catalog.yaml` `target` 元数据失真**，且 `Security/Network_DisableFireWall` / `OOBE/SetPersonalDataExportIsShow` 未纳入 `forcedDisabledTisKeys`。
10. **[P2] `WindsysTakeover` 进程守卫耦合**（`policy.rs:132`、`main.rs:528` 硬编码 `tis.exe`）。

---

## 6. 目标迁移架构与 M1 → M2 → M3 分阶段方案

> **核心结论**：`runtime/tis/tis.exe` **100% 可彻底退役**（0 条规则需要 AutoIt3）。

### 6.1 目标架构
- **`catalog/tweaks-catalog.yaml`（SSOT）**：保留全部既有 ID 与 `profiles/*.yaml` 键向后兼容；将单值 `target` 升级为 `layers: [offline_reg, deploy_ps1, desktop_ps1]`，保留 `legacyTisKey` 专用于旧配置导入映射。
- **`crates/windsys-core/src/offline_reg.rs`（主写入层）**：离线补齐全部 21 项 TIS-ONLY + 5 项 PARTIAL；`disableOfflineFilesMenu`/`disableSharingMenu` 改用现代 `Shell Extensions\Blocked`；`disableStartMenuNewAppHighlight` 补 `HideRecentlyAddedApps=1`；`removeShortcutArrow` 由 `wim_engine` 写 318B 透明 `Blank.ico`；`disableTelemetry` 补 `DiagTrack\Start=4`。
- **`deploy/Apply-DeployOpt.ps1` & `Apply-DesktopOpt.ps1`（在线重申与 `OSUpdate` 层）**：同步覆盖 HKLM/HKCU 规则，消除首登 UAC 与双重启；抽取 `deploy/Common-OptLib.ps1`（UTF-8 BOM）。
- **旧版 TIS 导入器（`importer::import_legacy_tis_ini`）**：纯 Rust 读取旧 `tis\config.ini`（自动探测编码），按 `legacyTisKey` 安全映射至 YAML Profile，对危险/过时项明确拦截并输出迁移原因。

### 6.2 分阶段实施计划
- **M1（影子原生实现，TIS 暂留）**：补齐 21+5 项原生实现与 `OOSU10++` 关键项 `else` 复原分支；扩展 `sudo test-elevated` 验证新迁键值离线 Hive 读写；保留 `tis.exe` 作为对照。
- **M2（切至原生主路径，停止注入 TIS）**：从 `WTDR_Config.ini` 移除 `tis.exe /tweak` 与多余 `RunDll32`，移除 `WTDR_SysOpt.ini` 重复 `OffHiber`，停拷 `runtime/tis/` 与停生 `tis\config.ini`；在干净 **Win11 24H2/25H2/26H2 VM** 验证 `Admin`、`NewAccount` 及 `OSUpdate`（零首登 UAC、单次 Explorer 重启、74 项全生效、TRIM/mpssvc/Defender/EdgeWebView2 完好）。
- **M3（审批后退役二进制与旧配置导入）**：经项目负责人批准后移除 `runtime/tis/tis.exe`（减重 542 KB），清理 `windsys-deploy` 中 `tis.exe` 守卫并重编同步 `WindsysTakeover.exe`，新增 `import_legacy_tis_ini` 含危险项拦截与夹具测试，同步更新 `Test-Workflow.ps1` 及全部文档。
