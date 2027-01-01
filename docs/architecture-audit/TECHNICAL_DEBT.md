# TECHNICAL_DEBT — 技术债务清单与安全/质量审计

> **基线状态**：Phase 1 只读审计基线（`dev` 分支，源提交 `8db23ad`）；后续已在 `dev` 分支分批完成 Phase 2A–2C、Phase 3 M1–M3 及实机缺陷修复（包含：`pack_manager/` 子模块导入清理与死变量 `compared_by_header` 移除、`FirstLogon` 互斥锁与桌面兜底、Win10 `ProductVersion`/`Windows Feeds`、安全 `DisablePCA=1`、非锁定自定义锁屏壁纸、`WSHub` Per-Monitor V2 DPI 与纯黑无边框衬底、手动替换版本跳过与 PE 版本回退、替换弹窗拖拽路由）。以下表格保留原始审计快照供溯源。
> **分级标准**：
> - **P0**：可能造成数据损坏、安全漏洞或核心功能失效。
> - **P1**：影响核心架构、功能完整性、跨层一致性或维护能力。
> - **P2**：影响开发效率、次级可靠性或长期可维护性。
> - **P3**：一般性代码质量改善与风格偏好（单独列出，不与结构性缺陷混淆）。
> **注意**：本文中所有涉及历史特性或已清理代号的说明均采用描述性表述，不含仓库卫生扫描禁止的字面量。

---

## 1. 定量代码热点与复杂度表

| 文件 | 总 LOC（实测/估算） | 最大函数 / 组件 | 行范围 | 函数 LOC | 最大嵌套 | 核心问题 | 严重度 |
| :--- | ---: | :--- | :--- | ---: | ---: | :--- | :--- |
| `crates/windsys-core/src/pack_manager.rs` | 4,002 | `check_updates_async` / `run_update_packs_async` / `replace_core_pack_from_file` | L585-1334 / L1336-1951 / L2230-2568 | 750 / 616 / 339 | 12 / 11 / 6 | 混杂 6 个域（含 727 LOC Studio 自更新与 HTML→MD 抓取）；内部双套核心包打包 | **P1** |
| `crates/windsys-core/src/wim_engine.rs` | 3,251 | `finish_with_source` / `run_build_pipeline` / `run_elevated_self_test` / `unmount_commit` | L1470-2756 / L1033-1467 / L2759-3044 / L595-764 | 1,287 / 435 / 286 / 170 | 8 / 6 / 6 / 8 | 1,287 LOC 单体构建流程；内含 `unmount_commit` 逻辑 Bug（**P0**） | **P1**（内部 Bug **P0**） |
| `apps/windsys-studio/src/features/software/SoftwareStep.tsx` | 2,201 | `SoftwareStep` | L161-2201 | 2,041 | 10 | 巨型单组件（核心包、自定义包、拖拽排序、工具箱、`WindsysTools+`、右键菜单、检视器） | **P1** |
| `apps/windsys-studio/src/store/studioStore.tsx` | 2,148 | `StudioProvider` | L229-2148 | 1,920 | 10 | 48 个 `useState` + 19 个 `useRef` 镜像 + 41 个 `useCallback` + 112 依赖单 Context；每行日志触发全树重渲染；正则解析 `[CHECK_ITEM]` | **P1** |
| `crates/windsys-core/src/importer.rs` | 1,896 | `import_custom_software` / `inspect_software_import_source` | L869-1466 / L418-690 | 598 / 273 | 8 / 11 | 混杂 4 种导入模式、特征扫描、清单/配置修改、PascalCase 响应；`.vbs` 绕过（**P0**） | **P1**（`.vbs` 绕过 **P0**） |
| `crates/windsys-core/src/template.rs` | 1,658 | `render_pack_config` / `render_modernopt_config_json` / `render_wtdr_config` | L557-845 / L930-1072 / L306-446 | 289 / 143 / 141 | 8 / 4 / 3 | 硬编码 52 项调优默认值绕过 YAML；INI 注入未转义 | **P1** |
| `crates/windsys-core/src/offline_reg.rs` | 1,355 | `apply_offline_registry_tweaks` | L430-1306 | 877 | 7 | 串行拉起 100+ 次 `reg.exe`；重复调优默认值与 30 国 EEA 表；软降级吞错 | **P1** |
| `apps/windsys-studio/src-tauri/src/lib.rs` | 1,327 | 34 命令 + `launch_elevated_build` / `run_workflow_task` | L989-1145 / L806-943 | 157 / 138 | 6 / 8 | 单文件承载 34 IPC + 提权工作入口 + 窗口几何；无类型 `Value` 与 `Result<_, String>` | **P1** |
| `apps/wshub/src-tauri/src/native_deploy.rs` | 1,273 | `GdiPlusApi::render` / `load` / `run_native_deploy_ui` | L489-826 / L175-375 / L1148-1273 | 338 / 201 / 126 | 4 / 5 / 7 | 58 处 `unsafe`，0 单测；时钟跳变 Bug（**P1**）；20 FPS 重建位图/画刷（**P3**） | **P2**（时钟 Bug **P1**） |
| `crates/windsys-core/src/toolbox_builder.rs` | 1,034 | `build_custom_toolbox_pack` / `inspect_windsys_tools_plus_status` | L713-928 / L401-513 | 216 / 113 | 7 / 5 | 仅 1 单测；`copy_dir_recursive` 静默吞错（**P0**） | **P1**（吞错 **P0**） |
| `crates/windsys-core/src/progress.rs` | 1,029 | `run_tracked_command_with_phases` | L527-756 | 230 | 10 | 读线程前同步写 stdin；裸 `taskkill.exe` | **P2** |
| `apps/windsys-studio/src/features/tweaks/TweaksStep.tsx` | 948 | `TweaksStep` | L157-948 | 792 | 9 | 巨型三页签视图 | **P2** |
| `apps/windsys-studio/src/features/settings/SettingsView.tsx` | 838 | `SettingsView` | L31-838 | 808 | 8 | 巨型设置/代理/工具/更新视图 | **P2** |
| `crates/windsys-core/src/pack_builder.rs` | 812 | `http_download_file` / `resolve_github_release_asset` / `new_wtdr_pack` | L198-315 / L390-477 / L592-676 | 118 / 88 / 85 | 7 / 7 / 5 | 非原子替换；`curl` 缺重定向防降级；`GITHUB_TOKEN` 子串匹配 | **P2** |
| `crates/windsys-core/src/scanner.rs` | 727 | `scan_source_image_appx` / `mount_iso_via_vhd_api` | L517-727 / L131-307 | 211 / 177 | 5 / 8 | 10 处 `unsafe`，0 单测；PS 回退弯引号注入（**P0**） | **P1**（注入 **P0**） |
| `apps/windsys-studio/src/features/deploy/DeployStep.tsx` | 703 | `DeployStep` | L28-703 | 676 | 8 | 巨型部署表单；`descTemplate` 静默覆盖 | **P2**（覆写 Bug **P1**） |
| `apps/windsys-studio/src/features/build/BuildStep.tsx` | 679 | `BuildStep` | L47-679 | 633 | 7 | 预检 + 提权交接 + 命令/YAML 预览混杂 | **P2** |
| `deploy/Apply-DeployOpt.ps1` / `Apply-DesktopOpt.ps1` | 664 / 509 | `Apply-MachinePolicies` / 顶层 | L358-625 / L1-509 | 268 / 509 | 5 / 5 | 复制粘贴 ~180 LOC；缺 `EdgeWebView2` 验证日志 | **P2** |
| `apps/windsys-studio/src/components/shared/ImportModal.tsx` | 644 | `ImportModal` | L63-644 | 582 | 8 | 14 个 `useState` 跨 4 种导入模式 | **P2** |
| `crates/windsys-cli/src/main.rs` | 585 | `run_cli` | L228-585 | 358 | 12 | 0 单测；`PATH` 查找 `sudo.exe` | **P2** |

### 错误处理、共享状态与 IPC 统计
- 全部 Rust crate 均返回 `Result<T, String>`（无 `thiserror`/错误码），导致 Studio 前端用正则匹配中文错误文案（如 `studioStore.tsx:1478` `/频率限制|rate limit|HTTP 403|HTTP 429/i`）。
- 生产代码 `.unwrap()` 70 处：54 处为 `OnceLock<Regex>` 初始化（安全但冗余），11 处为 `tools.rs:68-125` `pe_imports_dll` 切片 `.try_into().unwrap()`，2 处为 `encoding.rs:149,312` `chars().next().unwrap()`，1 处为 `progress.rs:432`，2 处为 `wim_engine.rs:3017-3018` 自检正则，另有 1 处 `.expect()` 在 `studio/lib.rs:1281`。
- 全局/共享可变状态：`studioStore.tsx`（单 Mega-Context）、`native_deploy.rs:985-989`（`thread_local! RefCell` + `static START_EPOCH`）、`workspace.rs:92-95`（2 个 `Mutex`）、`runner.rs:21`（`TaskRegistry` `Arc<Mutex<HashMap>>`）。
- Tauri IPC：34 个命令中 16 个使用无类型 `serde_json::Value`；`importer.rs` 混用 PascalCase 与其他模块的 camelCase。

---

## 2. 编码规范、PS 5.1 陷阱与安全红线实测审计

### 2.1 字节级编码扫描结果
- **14/14 个 `.ps1` 文件实测 UTF-8 with BOM（`EF BB BF 23`）— 全部通过**：`Build.ps1`、`Update-Packs.ps1`、`deploy/{Apply-DeployOpt,Apply-DesktopOpt,Create-Win32CalcShortcut,Show-OutDateWarning,SuperfetchSet}.ps1`、`scripts/{Init-FromOldEsd,Install-DevToolchain,Launch-Studio,Pack-WindsysToolsPlus,Set-AppVersion,Test-ElevatedPipeline}.ps1`、`tests/Test-Workflow.ps1`。
- **非 `.ps1` 源码 BOM 扫描**：0 个意外 BOM（仅第三方 `assets/toolbox-legacy/DDU/*.xml` 原生文件含 BOM）。
- **生成文件编码审计**：
  - `Pack_Config.ini`、`@@Pack@@\Config.ini`、`install*.cmd`、`_wfy_run.cmd`：全部使用 `write_text_gbk`（CP936 + CRLF）— **通过**。
  - `Windsys.ini`、`WTDR_SysOpt.ini`、`tis\config.ini`、`ModernOpt\config.json`、`Oobe.xml`、`unattend.xml`、`WTDR_Config.ini`、`Windsys_Profile.yaml`、`*.profile.yaml`、`.versions.json`、`toolbox-user.json`、`custom-packs-manifest.json`：全部使用 `write_text_utf8_nobom`（UTF-8 NoBOM + CRLF）— **通过**。
  - 细微缺陷：`encoding.rs:147`（`write_text_utf8_bom`）未调用 `normalize_crlf()`（且该函数本身目前 0 调用）。

### 2.2 PowerShell 5.1 常见陷阱扫描（全部 14 个 `.ps1`）
- `$ErrorActionPreference = 'Stop'` + `2>&1`：**0 处不安全用法**（`Test-Workflow.ps1` 全部以 `$prevEap`/`Continue`/`finally` 保护）。
- `Get-ChildItem -Recurse -Include`：**0 处**。
- `Invoke-Expression` / `iex`：**0 处**。
- 次要改进：`Init-FromOldEsd.ps1:210`、`SuperfetchSet.ps1:9` 调用裸 `powershell.exe`；`Apply-DeployOpt.ps1:179`、`Apply-DesktopOpt.ps1:471` 依赖内建 `.Count`/`[0]` 未显式 `@(...)` 包裹。

### 2.3 安全红线核验表
| 安全红线 | 状态 | 证据 / 缺口 |
| :--- | :--- | :--- |
| 原版只读 `.esd` 严禁触碰 | **通过** | `Init-FromOldEsd.ps1` 只读 `7z x`；`scanner.rs` 只读挂载；`Test-Workflow.ps1:156` 校验精确字节数 `4,894,015,096` |
| 不禁用 SSD TRIM（`defragsvc`/`ScheduledDefrag`），不清空 `BootExecute` | **通过** | `tweaks-catalog.yaml:3` 强禁；`offline_reg.rs`/`Apply-DeployOpt.ps1` 从不触碰 |
| 不禁用 `mpssvc`（仅关闭防火墙配置档） | **通过** | `offline_reg.rs:560-578` 仅置 `EnableFirewall=0`；`Apply-DeployOpt.ps1:388-399` 显式保障 `mpssvc` 自动运行 |
| Defender 默认基线开启 | **通过** | 两内置预设均设为 `enabled`；`offline_reg.rs:641-664` 与 `Apply-DeployOpt.ps1:419-428` 在 `enabled` 时移除残留禁用策略 |
| 欧盟 DMA 仅纯注册表 `DeviceRegion` | **通过** | 未修改签名系统文件 `IntegratedServicesRegionPolicySet.json` |
| VC++ AIO 禁用 `/aiR` | **通过** | 仅用 `/ai9 /gm2`（或 `full_aio` 的 `/aiX239TE` + `/ai58`） |
| 禁止旧版 .NET 3.5 特性、`gsudo` 与已清理发行代号 | **通过** | 仓库卫生正则扫描全仓 0 命中 |
| Edge 卸载保留 `EdgeWebView2` 并输出校验日志 | **缺口（P2）** | 已传 `--msedge` 且过滤 `EdgeWebView`，但未在卸载后校验并记录 `EdgeWebView2` 完好性日志（违反 `deploy/AGENTS.md` 规则 4） |
| 目标镜像零 `.vbs` 脚本 | **绕过缺口（P0）** | 仅拦截直传 `.vbs`；`importer.rs:1044-1102` 目录/压缩包未递归拦截内含 `.vbs`；`importer.rs:1350-1390` CLI `portable_toolbox`/`manual_installer` 完全未检；`import_wtdr_pack` 仅告警不阻断 |

---

## 3. 测试覆盖盲区与 CI/CD 审计

- **高危零/弱测试盲区（P1）**：
  1. `crates/windsys-core/src/scanner.rs`（727 LOC，10 `unsafe`）：**0 单测**。
  2. `apps/wshub/src-tauri/src/{native_deploy,sysinfo,lib}.rs`（2,003 LOC，68 `unsafe`）：**0 单测**（仅外部 `--info` 烟测）。
  3. `crates/windsys-core/src/offline_reg.rs`（1,355 LOC，877 LOC 注册表写入）：仅 **3 个单测**（未测 `OfflineHiveGuard`、`resolve_offline_control_set` 与调优逻辑）。
  4. `crates/windsys-core/src/toolbox_builder.rs`（1,034 LOC）：仅 **1 个单测**（未测 `copy_dir_recursive`、构建打包、架构排序）。
  5. `apps/windsys-studio/src-tauri/src/{lib,runner}.rs`（1,463 LOC）：仅 **2 个单测**（未测 `runner.rs`、`TaskRegistry`、`ps_quote`、Worker 入口）。
  6. `crates/windsys-cli/src/main.rs`（585 LOC）：**0 单测**。
  7. `apps/windsys-studio/src/lib/validation.ts`（613 LOC）：**0 单测**（前端无 Vitest/Jest/Playwright/ESLint）。
  8. `deploy/Apply-DeployOpt.ps1`、`Apply-DesktopOpt.ps1`、`Show-OutDateWarning.ps1`（1,452 LOC）：仅语法与正则检查，无行为级测试。
- **CI/CD 关键缺陷（P1）**：
  - `.github/workflows/release.yml` 发版打包前**完全不运行 `cargo test`、Studio 测试或 `Test-Workflow.ps1`**。
  - `.github/workflows/release.yml:48` 直接调用 `windsys-cli.exe update --target tools --only wimlib` 抓取 `https://wimlib.net/` HTML 并随正式 Release 分发，**零 SHA-256 或签名校验**。
- **测试副作用（P2）**：`tests/Test-Workflow.ps1:234-264` 在 CLI 导入烟测时直接写入真实 `assets\packs\` 与 `assets\toolbox-custom\`，异常中断会污染工作区；且未执行前端 `npm run build` / `tsc --noEmit`。

---

## 4. 统一优先级技术债务总表（架构/安全/正确性 vs 风格偏好）

### P0 — 严重缺陷（数据损坏、安全漏洞、核心功能失效）

| ID | 类别 | 问题与精确代码证据 | 影响 |
| :--- | :--- | :--- | :--- |
| **TD-01** | 安全 / 命令注入 | **PowerShell Unicode 弯引号命令注入**：`apps/windsys-studio/src-tauri/src/runner.rs:84-86` (`ps_quote`)、`studio/lib.rs:687-725`、`runner.rs:104-134`、`scanner.rs:99,312`、`pack_manager.rs:1961-1970` 仅转义 ASCII `'`，但 PS 5.1/7 将 `‘` `’` `‚` `‛` 视为单引号定界符 | 恶意 `.profile.yaml` 或含 `’` 路径的 ISO/ZIP 可逃逸单引号执行任意 PowerShell 命令 |
| **TD-02** | 安全 / 本地提权 IPC | **命名管道缺 DACL / 缺远端拒绝 / 缺模拟限制 + 请求文件 TOCTOU**：`ipc.rs:60,82`（`LPSECURITY_ATTRIBUTES=null`、缺 `PIPE_REJECT_REMOTE_CLIENTS`）、`ipc.rs:437,455`（缺 `SECURITY_SQOS_PRESENT \| SECURITY_IDENTIFICATION`）；`studio/lib.rs:1007-1065` 与 `:146-180` 在普通用户可写 `work/` 下落盘 `_build_req_<run_id>.json`，高权限进程无条件信任 `req.repo_root` | UAC 弹窗期间篡改 `repo_root` 可诱导管理员进程执行攻击者目录中的 `7z.exe`/`wimlib`/`oscdimg` |
| **TD-03** | 核心功能 / AV 误杀 | **`runtime/tis/tis.exe` 运行时三重故障**：未签名 UPX AutoIt3 + `#RequireAdmin` 冲突 `LogonRunasAdmin=0`（`template.rs:437`）+ 双杀 Explorer 且重启路径未展开 + `hideQuickAccessRecent` 拆分依赖 TIS 写 `ShowRecent=0` | `NewAccount` 首登弹 UAC 或静默丢失全部 21 项 TIS 调优；Defender 默认开启下高误杀风险；桌面闪烁/黑屏 |
| **TD-04** | 数据完整性 | **`copy_dir_recursive` 静默吞错**：`crates/windsys-core/src/toolbox_builder.rs:526` 使用 `WalkDir::new(src).into_iter().filter_map(Result::ok)` | 向 WIM 拷贝挂载 ISO/驱动/覆盖文件/配置时任何 I/O 错误被静默跳过 |
| **TD-05** | WIM 挂载损坏 | **`unmount_commit` `0xC1420117` 重试循环逻辑错 + `/Mount-Image` 取消无保护**：`wim_engine.rs:714-730` 在 `Some(3) \| None` 分支内判断 `!= Some(0)`（对 `Some(3)` 恒真导致第 1 次即 `break`）；`wim_engine.rs:1656-1681` 挂载成功后才建 Guard | 残留 `Status=3` 僵尸挂载未被清理，或取消挂载遗留脏挂载锁死目录 |
| **TD-06** | 安全 / 红线 / 供应链 | ① 路径穿越：`pack_manager.rs:1471,1720` 仅 `rsplit('/')` 未防 `\`/`..`，`replace_toolbox_tool_from_file:2700` 对拼接路径调 `remove_dir_all`，`wim_engine.rs:2387` `output.imageName` 未净化；② INI 注入：`template.rs:334,822,1138`、`pack_builder.rs:617-633`、`pack_manager.rs:1609,2496` 未过滤 `\r`/`\n`/`\|`；③ **`.vbs` 禁止红线绕过**（`importer.rs:1044-1102,1350-1390` 及 `import_wtdr_pack`）；④ 提权裸名调用 `reg.exe`/`dism.exe`/`curl.exe`/`sudo.exe`/`taskkill.exe`/`powershell.exe`/`msiexec.exe` 及无 `LOAD_LIBRARY_SEARCH_SYSTEM32` 的 `LoadLibraryW`；⑤ 下载器与 `release.yml:48` 零 SHA-256/签名校验 | 命令/任务注入、偷渡 `.vbs`、PATH/DLL 劫持与供应链篡改风险 |

### P1 — 高优先级（核心架构、功能完整性、跨层重复与实证 Bug）
- **TD-07**：4 大 God Modules（`pack_manager.rs` 4,002、`wim_engine.rs` 3,251、`SoftwareStep.tsx` 2,201、`studioStore.tsx` 2,148）与次级超大文件（`importer.rs`、`template.rs`、`offline_reg.rs` 串行拉起 100+ `reg.exe`、`studio/lib.rs`）。
- **TD-08**：`windsys-core` 2 处循环依赖（`template.rs` ↔ `offline_reg.rs`、`pack_builder.rs` ↔ `proxy.rs`）。
- **TD-09**：YAML SSOT 绕过与多端重复（4 份 EEA 表、3 份 `EEA_LINKED_TWEAK_IDS`、52 项调优白名单硬编码、TS `DEFAULT_PROFILE_DATA` 7 处漂移、`pack_manager.rs` 双套核心包打包）。
- **TD-10**：非结构化日志旁路 IPC（`pack_manager.rs` `[CHECK_ITEM]`/`[UPDATE_*]` ↔ `studioStore.tsx:555-637` 正则解析）。
- **TD-11**：4 项实证运行时 Bug：① `studio/lib.rs:1104,1132` 提权取消恒报 `cancelled: false`；② `wshub/src-tauri/src/native_deploy.rs:992,1018,1149` 用 `SystemTime::now()` 导致时区/NTP 跳变误触发“部署超时 30 分钟”警告；③ `crates/windsys-deploy/src/main.rs:479-489` 每 2.5s 重复注册 `RegNotifyChangeKeyValue` 泄漏异步通知；④ `offline_reg.rs:179-231` 将任意 `reg.exe` exit-1 误吞为 UCPD 并用 `println!` 丢失日志。
- **TD-12**：高危模块测试盲区与 `release.yml` 零测试发布门禁。
- **TD-13**：`OOSU10++` 3 处覆盖漏洞 + 多个生效 Profile 字段无 UI 入口及 `DeployStep.tsx:247` 静默覆盖 `descTemplate`。

### P2 — 中优先级（开发效率、次级安全与清理）
- **TD-14**：3 份独立 `Cargo.lock` 引起 Studio 多版本重复编译 + 3 份 `[profile.release]`。
- **TD-15**：`Apply-DeployOpt.ps1` 与 `Apply-DesktopOpt.ps1` 复制粘贴 ~180 LOC、缺 `EdgeWebView2` 卸载后校验日志、`copy_deploy_ps1_only` 泄露 `SuperfetchSet.ps1`/`Create-Win32CalcShortcut.ps1` 进 `ModernOpt/`。
- **TD-16**：已验证死代码/不可达分支（`wshub/DeployingView.ts` + 3 命令、`check_software_updates`、`updateCommand`、`write_text_utf8_bom`、`render_wtdr_sysopt*`、`PipeServer::base_name`、`PipeCancelSender::abort_waiting`）。
- **TD-17**：次级安全问题（`proxy.rs:146-152` PAC `HTTPS` 代理降级为 `http://`、`GITHUB_TOKEN` 子串匹配外泄、`curl.exe` 缺 `--proto-redir =https`、`extract_archive_7z` 解压前未扫 `..`/符号链接、先删后 `rename` 非原子替换、`read_external_profile` 缺扩展名/大小保护、`wshub/lib.rs:94` `open_url` 允许 `http://` 与控制字符）。
- **TD-18**：IPC 契约与校验不统一（无类型 `Value`、PascalCase/camelCase 混用、`Result<_, String>`、`targetReleaseVersion` 仅 TS 校验、`wim_xml` 扫/构优先级分歧、`Test-Workflow.ps1` 污染真实 `assets/`、`runner.rs` 调 PS1 发 Toast、多处文档数值漂移）。
- **TD-19**：`WindsysTools+` 名单 3 处重复且脚本正则解析 YAML、`pack_manager.rs` 重复辅助函数、`studio/lib.rs:447` 绕过 `importer`、巨型 React 表单及按键 `JSON.parse(JSON.stringify)` 深拷贝。

### P3 — 一般性代码质量改善与风格偏好（非架构缺陷）
- `pack_manager.rs:580` 死变量 `compared_by_header`。
- `encoding.rs:232` 每次调用编译正则；`encoding.rs:147` 未做 CRLF 归一。
- `tools.rs:61-141` `pe_imports_dll` 整文件读入内存且含 11 处切片 `.unwrap()`。
- `toolbox_builder.rs:673` 每条 `.lnk` 启停一次 STA 线程；`:830` 硬编码 `C:\`。
- `native_deploy.rs:1072-1102` 20 FPS 每帧重建画刷/兼容位图。
- `studio/lib.rs:1007` 变量 `nanos` 实际存放毫秒。
- 仅测试调用的公开 API 收窄为 `#[cfg(test)]`。
- `docs/design/04-*` 归档标注、`README.md:60` 笔误、`Set-AppVersion.ps1` 缺尾换行、`windsys-deploy` 内部日志 `v1.0.0`。
