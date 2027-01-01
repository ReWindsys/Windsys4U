# PROJECT_MAP — Windsys4U 完整项目架构地图

> **基线状态**：Phase 1 只读全面审计已落盘（`dev` 分支，源提交基线 `8db23ad`）。
> **零代码变更声明**：本文档及同目录下 6 份报告为长期架构基线，截至本提交**未修改任何源代码、配置或原版只读 `.esd`**。
> **文档编码规范**：UTF-8 without BOM。

---

## 1. 项目强制治理原则（长期有效）

### 1.1 Behavior Preservation First（行为保留优先）
任何后续重构、拆分、缺陷修复或 TIS 迁移，**必须优先保证现有正确行为不被破坏**：
1. **原有 UWP 反向差集逻辑不能因为重构而变成静态删除列表**（保持 `crates/windsys-core/src/appx.rs` 与 `catalog/appx-catalog.yaml` 的动态反向差集机制）。
2. **原有未知系统组件默认保留的行为不能丢失**（未列入明确移除/处理清单的新增系统组件或包默认保留）。
3. **TIS 中的优化规则不能未经审查就覆盖现有安全守卫**（SSD TRIM、`BootExecute`、`mpssvc` 服务、Defender 基线、纯注册表欧盟 DMA、无 `/aiR`、零 `.vbs`、禁止旧版 .NET 3.5 与 `gsudo`）。
4. **原有 DISM 异常恢复和离线注册表卸载验证不能被简化掉**（保留 `DismMountGuard`、`0xC1420117` 恢复校验、哨兵文件对比及 `OfflineHiveGuard` 重试卸载校验）。
5. **前端已有功能不能因为组件重组而失去状态持久化或交互能力**（保留配置保存、草稿状态、未保存提示、分支/快照、拖放导入、任务日志、偏好持久化与全部交互路径）。

### 1.2 先决 Git 与多 Agent 部署约束
1. **任何 Agent 不允许直接修改 `main`**（`main` 保持在基线 `8db23ad`）。
2. **建立 `dev` 分支，本阶段及后续所有工作均在 `dev` 分支内执行**。
3. **不允许自动删除文件**（即使确认死代码/废弃资源，也须经项目负责人明确批准后方可清理）。
4. **每个修改批次必须有独立 Git Commit**（小步提交、可独立审阅与回滚）。
5. **核心接口变更必须经过主控 Agent 审核**（CLI 参数、Tauri IPC 命令、命名管道协议、Profile/Catalog YAML Schema、`windsys-core` 公开 API）。
6. **不允许在没有测试证据的情况下声称功能迁移完成**（须附 `cargo test`、双引擎 `Test-Workflow.ps1`、`sudo test-elevated` 或 VM 实机验证输出）。
7. **涉及多个 Agent 修改同一个模块时，使用独立 Git Worktree 或分支，不共享可写工作区**。

### 1.3 配置兼容性契约（Config Compatibility Contract）

| 场景 | 预期行为 |
| :--- | :--- |
| 旧配置缺少新增字段 | 使用经过定义的默认值 |
| 配置包含未知字段 | 不应静默丢弃 |
| 字段名称发生变化 | 提供迁移机制 |
| 字段类型发生变化 | 明确报错或转换 |
| UI 不展示某个字段 | 保留其原始有效值 |
| 用户导入旧 Profile | 尽可能保持原有语义 |

> **Rust Serde 专项要求**：反序列化与序列化时严禁因某个字段暂无对应前端控件或在当前版本未被强类型结构体显式列出，就在保存 Profile 时将其静默丢弃（优先采用 `#[serde(flatten)]` 保留未知键或保序 `serde_json::Value` 无损往返）。
> **Phase 2A 专项交付计划**：在 Phase 2A 建立 `docs/architecture-audit/CONFIG_COMPATIBILITY_MATRIX.md`（本提交暂不创建），逐字段记录：**所属模块、默认值、是否必填、是否允许为空、序列化和反序列化规则、是否向前兼容、是否向后兼容、是否属于 UI 可编辑字段**。

---

## 2. 代码库规模基线

统计范围：排除 `.git`、`target`、`node_modules`、`dist`、`work`、`gen`。

| 语言 / 资产 | 文件数 | 代码行数（LOC） | 自动化测试 | 关键质量基线 |
| :--- | ---: | ---: | ---: | :--- |
| Rust (`.rs`) | 30 | 24,489 | 88 项 | `windsys-core`: 71，`windsys-deploy`: 9，`windsys-studio/src-tauri`: 8，`windsys-cli`: **0**，`wshub/src-tauri`: **0** |
| TypeScript / TSX (`.ts`/`.tsx`) | 52 | 14,781 | **0 项** | 无 `any` / `@ts-ignore` / 原生 `window.confirm\|prompt\|<select>`；仅 `tsc --noEmit` |
| PowerShell (`.ps1`) | 14 | 2,940 | 双引擎脚本回归 | **14/14 实测 UTF-8 with BOM (`EF BB BF`)**；**0 处** PS 5.1 已知陷阱违规 |
| YAML (`.yaml`) | 8 | 2,577 | 校验脚本 | `catalog/` 5 文件 + `profiles/` 2 个跟踪预设 + 1 个本地忽略分支 |
| CSS (`.css`) | 4 | 1,331 | — | Studio Tailwind v4 + WSHub 原生样式 |
| **合计** | **108** | **~46,118** | **88 项 Rust** | `scripts/Set-AppVersion.ps1 -Check` 通过（`1.1.13`） |

---

## 3. 仓库完整目录架构图

```text
d:\WindsysWorkflow
├── 入口与根配置层
│   ├── Cargo.toml (17 LOC)           # Rust Workspace（仅含 crates/*，显式排除 apps/*）
│   ├── Cargo.lock (202 pkgs)         # 根工作区锁文件
│   ├── .cargo/config.toml            # MSVC +crt-static 编译标志
│   ├── .gitignore (68 LOC)           # 忽略本地产物、自定义 profiles、本地软件/工具箱缓存
│   ├── Build.ps1 (64 LOC)            # 薄 PS 5.1 包装器 -> windsys-cli.exe build
│   ├── Update-Packs.ps1 (64 LOC)     # 薄 PS 5.1 包装器 -> windsys-cli.exe update
│   ├── AGENTS.md / README.md / CONTRIBUTING.md / SECURITY.md / THIRD_PARTY_NOTICES.md / LICENSE
│   └── 本地忽略可执行文件: Windsys Studio.exe (8.13 MB, MinGW GNU) / windsys-cli.exe (4.16 MB) / WebView2Loader.dll (161 KB)
├── 核心引擎层 crates/ (20,703 LOC Rust)
│   ├── windsys-core   (1.1.13)       # 17 个 .rs 文件（lib.rs + 16 模块，18,949 LOC）
│   ├── windsys-cli    (1.1.13)       # src/main.rs (585 LOC)，9 个子命令薄 CLI
│   └── windsys-deploy (1.0.0)        # src/main.rs (690 LOC) + src/policy.rs (479 LOC)，零外部 DLL -> WindsysTakeover.exe
├── 独立应用层 apps/ (位于根 Cargo Workspace 之外，各自维护 Cargo.lock)
│   ├── windsys-studio (1.1.13)       # src-tauri (4 文件 / 1,749 LOC, Cargo.lock 409 pkgs) + React 19/TS (47 文件 / 14,578 LOC)
│   └── wshub          (2.0.0)        # src-tauri (4 文件 / 2,028 LOC, Cargo.lock 367 pkgs) + Vanilla TS (447 LOC)
├── 单一数据源与预设层
│   ├── catalog/ (5 文件 / 1,543 LOC) # appx-catalog.yaml / options-help.yaml / tweaks-catalog.yaml / packs-catalog.yaml / toolbox-catalog.yaml
│   └── profiles/                     # Git 跟踪只读预设: pro-standard.yaml (230 LOC)、pro-ltsc-like.yaml (214 LOC)
│                                     # 本地忽略自定义分支: pro-standard-261230.yaml (207 LOC)
├── 目标系统运行时与资产层
│   ├── deploy/ (5 个 PS1 / 1,545 LOC)# Apply-DeployOpt.ps1 (664) / Apply-DesktopOpt.ps1 (509) / Show-OutDateWarning.ps1 (279)
│   │                                 # SuperfetchSet.ps1 (66) / Create-Win32CalcShortcut.ps1 (27)
│   ├── runtime/ (Git 跟踪 12.18 MB)  # 11 文件: wtdr/{WTDR.exe, WTDR.Pack.exe, WindsysTakeover.exe, Wallpaper.jpg},
│   │                                 # tis/tis.exe, other/Deploying_Helper.exe, privacy/{OOSU10.exe, ooshutup10.cfg},
│   │                                 # reg/7zip_ext.reg, wshub/{WSHub.exe, WebView2Loader.dll}
│   └── assets/ (Git 跟踪 5.84 MB)    # drivers/Intel_RST_VMD_Legacy/*, packs/{Notepad_Open,UserDirChanger}_Pack.7z,
│                                     # toolbox-legacy/{DriveLetterNote.exe, DnsClear.bat}
│                                     # 本地忽略缓存: packs/*.7z, packs/.versions.json, toolbox-cache/, toolbox-custom/, 其余 24 项 legacy 工具
├── 工程支撑与文档层
│   ├── scripts/ (6 个 PS1 / 645 LOC) # Init-FromOldEsd / Install-DevToolchain / Launch-Studio / Pack-WindsysToolsPlus / Set-AppVersion / Test-ElevatedPipeline
│   ├── tests/Test-Workflow.ps1 (622) # 非管理员 PS 5.1 / PS 7 双引擎回归套件
│   ├── .github/                      # workflows/{ci.yml, release.yml}, WORKFLOWS.md, ISSUE/PR 模板
│   └── docs/                         # design/ (5 份已归档 Studio 改版文档), images/, architecture-audit/ (本基线)
└── 本地忽略工作目录
    └── tools/wimlib/ / target/ / work/_build_progress.json / 根目录原版只读 .esd (4,894,015,096 B，严禁触碰)
```

---

## 4. 端到端架构与运行数据流

### 4.1 宿主机配置与构建管道数据流
```text
catalog/*.yaml + profiles/*.yaml + 本地 JSON 覆盖（toolbox-user.json / custom-packs-manifest.json）
    └──► windsys-core::profiles::read_yaml_as_json (serde_yaml_ng -> 保序 serde_json::Value)
           ├──► CLI 路径: Build.ps1 / Update-Packs.ps1 -> windsys-cli.exe -> windsys-core
           │             （--auto-elevate 优先 Win11 sudo.exe，回退 ShellExecuteW("runas")）
           └──► Studio 路径: React UI -> src/api/bridge.ts (39 方法)
                             -> src-tauri/src/lib.rs (34 #[tauri::command])
                             -> 进程内直连 windsys-core
                             -> 提权构建时写入 work/_build_req_<runId>.json + 绑定双单向命名管道 (ipc.rs)
                             -> ShellExecuteW("runas") 启动自身: Windsys Studio.exe --elevated-build --pipe ... --request ...
                             -> main.rs:4-7 在 Tauri/WebView2 初始化前拦截进入 run_elevated_worker_entry()
                             -> wim_engine::run_build_pipeline 经 BuildEvent::{Log, Progress, Done} 回传 UI
```

### 4.2 目标系统离线注入与首登执行链
```text
[离线构建期] wim_engine.rs + template.rs + offline_reg.rs
  ├── 注入运行库: WTDR.exe / WTDR.Pack.exe / WindsysTakeover.exe / Deploying_Helper.exe / tis.exe / WSHub.exe / (可选) OOSU10.exe
  ├── 注入配置: unattend.xml / WTDR_Config.ini / WTDR_SysOpt.ini / tis\config.ini / ModernOpt\config.json / Pack_Config.ini / Oobe.xml / Windsys.ini
  ├── 注入脚本: deploy/*.ps1 -> C:\Windsys_Setup\ModernOpt\（注: 当前误全量拷贝了 Create-Win32CalcShortcut.ps1 与 SuperfetchSet.ps1）
  └── 离线注册表: SYSTEM / SOFTWARE / DEFAULT / Users\Default\NTUSER.DAT
        └── 当 deployUi.wtdrTakeover == true 时: HKLM\SYSTEM\Setup\CmdLine = ..\..\Windsys_Setup\WTDR\WindsysTakeover.exe

[目标机执行期]
  Setup Boot ─► WindsysTakeover.exe
                  ├── 脱离守护进程: --watch-cmdline（监控 wtdr.pack.exe / tis.exe / powershell.exe / setup.exe，防 Win11 24H2–26H2+ 卡死）
                  └── 同步启动: WTDR.exe -Deploy
                        ├── [ReadyDeploy]  Show-OutDateWarning.ps1 (可选) + WSHub.exe -deploying (纯 Win32/GDI+) + Deploying_Helper.exe
                        ├── [Deploying]    tis.exe /tweak + WTDR.Pack.exe（Pack_Config.ini GBK -> Pack/*.7z|.Pack）
                        ├── [DeployOK]     Apply-DeployOpt.ps1 -Phase Deploy（若 runOOSU10=true 先跑 OOSU10 再重申 HKLM）
                        ├── [FirstLogon]   taskkill msedge.exe + Apply-DeployOpt.ps1 -Phase FirstLogon
                        ├── [FirstDesktop] taskkill msedge.exe + Apply-DesktopOpt.ps1 -Phase PreTis + tis.exe /tweak
                        │                  + Apply-DesktopOpt.ps1 (Main) + RunDll32 UpdatePerUserSystemParameters
                        └── [OSUpdate]     原地升级复原钩子（重跑 tis.exe、Apply-DeployOpt、Apply-DesktopOpt、OSUpdate=1 软件包）
```

---

## 5. `AGENTS.md` 治理核查与文档漂移清单

已通读根目录 `AGENTS.md` 及全部 11 个子目录 `AGENTS.md`（`.github`、`apps`、`apps/windsys-studio`、`apps/wshub`、`catalog`、`crates`、`deploy`、`profiles`、`runtime`、`scripts`、`tests`）。整体治理清晰一致，发现 **6 项实证漂移**：

| 级别 | 漂移项 | 文档位置 | 代码事实 |
| :--- | :--- | :--- | :--- |
| **P2** | Studio“零 PowerShell 胶水”声明失实 | `apps/windsys-studio/AGENTS.md:6` | `apps/windsys-studio/src-tauri/src/runner.rs:109-134`（`send_windows_toast`）调用 `powershell.exe` 发送 WinRT Toast；`windsys-core` 亦保留受控 PS 回退（`scanner.rs:108,326`、`pack_manager.rs:1964`） |
| **P2** | `runtime/wshub/WebView2Loader.dll` 入库与 MSVC Release 预期不对称 | `AGENTS.md` / `runtime/AGENTS.md` | PE 导入表实证当前入库的 `runtime/wshub/WSHub.exe` 为本地 MinGW/GNU 构建，动态导入该 DLL（`tools.rs:143-156` 检查，`release.yml:59-64` 在 MSVC Release 自动移除） |
| **P2** | `deploy/` 脚本泄露进目标 `ModernOpt/` | `deploy/README.md:3` | `wim_engine.rs:909-931`（`copy_deploy_ps1_only`）全量拷贝 `deploy/*.ps1`，把离线打包辅助脚本 `Create-Win32CalcShortcut.ps1` 与工具箱脚本 `SuperfetchSet.ps1` 多余写入 `ModernOpt/` |
| **P2** | `CONTRIBUTING.md` 与 `THIRD_PARTY_NOTICES.md` 陈旧 | `CONTRIBUTING.md:6,11`、`THIRD_PARTY_NOTICES.md:5`、`.gitignore:59` | 仍记 `windsys-core` 为 15 模块（漏 `proxy.rs`）、漏 `crates/windsys-deploy/`、称 `runtime/` 为 `~11.86 MB`（实际跟踪 **12.18 MB**），且漏列跟踪中的 `runtime/wshub/WebView2Loader.dll` |
| **P2** | Edge 卸载未落实 `EdgeWebView2` 校验日志 | `deploy/AGENTS.md` 规则 4 | `Apply-DeployOpt.ps1:176-198` 与 `Apply-DesktopOpt.ps1:468-488` 仅记录 `msedge.exe` 残留，未校验/记录 `EdgeWebView2` 完好性 |
| **P3** | 归档文档、README 笔误与内部日志版本字样 | `docs/design/04-architecture-and-roadmap.md`、`README.md:60,159`、`crates/windsys-deploy/src/main.rs:461-464` | 归档文档标注“已落地实施”却引用旧 `engine/*.ps1`/14 命令/`tauri-plugin-notification`；`README.md:60` 写 `4.00 MB`（L195 为 `4.04 MB`），“方式 C”漏写 `windsys-deploy` 编译同步步骤；`windsys-deploy` 内部日志仍写 `v1.0.0`（未违反无 `--version`/无 JSON `version` 规则） |

---

## 6. 首席架构师跨 Agent 矛盾裁决记录

| 矛盾点 | 原始报告差异 | 源码核验与最终裁决 |
| :--- | :--- | :--- |
| Studio 提权构建进程实体 | `arch-auditor` 指出为 `Windsys Studio.exe --elevated-build`；`integration-analyst` 表格误写为 `windsys-cli build --ipc-pipe` | 核验 `apps/windsys-studio/src-tauri/src/lib.rs:1058-1067` 与 `main.rs:4-7`：Studio 通过 `std::env::current_exe()` 启动自身 `--elevated-build --pipe ... --request ...`，在 Tauri 初始化前拦截进 `run_elevated_worker_entry()`。采信 `arch-auditor`。 |
| God Modules 严重度定级 | `quality-auditor` 将 `pack_manager.rs`、`wim_engine.rs`、`studioStore.tsx` 评为 P0；其余两人评为 P1 | 按统一口径（P0 = 数据损坏/安全漏洞/核心功能失效；P1 = 核心架构/完整性/维护能力）：**超大模块本身统一裁定为 P1**；其内部已实证的注入/TOCTOU/数据吞错/挂载死循环/`tis.exe` 三重故障维持 **P0**。 |
| 精确行号与规则计数 | `SoftwareStep.tsx`（2,201 vs 2,245）、`EEA_COUNTRIES`（L314 vs L365）、`render_tis_config`（61 vs 62）、`cancelled: false`（L1094 vs L1104/L1132） | 实测 `SoftwareStep.tsx` = **2,201 LOC**；`EEA_COUNTRIES` = `offline_reg.rs:365-404`；`render_tis_config`（`template.rs:847-919`）= **61 条去重规则**（`Security/DisableSmartScreen` 与 `forcedDisabledTisKeys` 重合 1 条）；`cancelled: false` = `lib.rs:1104,1132`。 |
| TIS 剩余迁移规则数 | “20+1” vs “21 + 5 部分缺口” | 核验一致：27 条 `target: tis` 中 **20 条纯 TIS** + 1 条动态跨组件 `Security/DisableSecurityCenterNotifications`（`template.rs:892`）= **21 条 TIS-ONLY**；另有 **5 条 PARTIAL**（典型如 `hideQuickAccessRecent` 缺原生 `ShowRecent=0`）与 **5 条 DUP**。 |
