# MODULE_DEPENDENCIES — 模块依赖关系与边界审计

> **基线状态**：Phase 1 只读审计基线（`dev` 分支，源提交 `8db23ad`）。
> **范围**：Rust Workspace 与跨应用依赖、`crates/windsys-core` 16 模块内部依赖、跨边界 IPC、PowerShell ↔ Rust ↔ 运行时调用图、YAML 单一数据源流及已验证遗留/死代码分类。

---

## 1. Rust Workspace 与跨应用依赖结构

```text
Root Workspace (Cargo.toml / Cargo.lock: 202 pkgs)
├── crates/windsys-core   (1.1.13, lib)  [reqwest 0.12 native-tls, tokio, serde_yaml_ng, quick-xml, windows-sys 0.59, windows 0.62 COM]
├── crates/windsys-cli    (1.1.13, bin)  ──► windsys-core, clap 4, tokio, serde_json
└── crates/windsys-deploy (1.0.0,  bin)  ──► windows-sys 0.59 ONLY（零 windsys-core 依赖，零外部 CRT DLL 依赖）

Excluded from Root Workspace（独立 Cargo.lock + 重复 [profile.release]）:
├── apps/windsys-studio/src-tauri (1.1.13, Cargo.lock: 409 pkgs) ──► windsys-core (path), tauri 2, tauri-plugin-dialog 2, tokio, windows-sys 0.59
└── apps/wshub/src-tauri          (2.0.0,  Cargo.lock: 367 pkgs) ──► tauri 2, serde, serde_json, windows-sys 0.59（无 windsys-core 依赖）
```

### 1.1 独立 `Cargo.lock` 导致的多版本漂移（P2）
因 Tauri CLI 在各自 `apps/*/src-tauri/` 下独立构建并保留独立 `target/` 目录，`apps/*` 被排除出根 Workspace，仅靠父目录查找继承 `.cargo/config.toml`。长期演化后，`apps/windsys-studio/src-tauri/Cargo.lock` 在**同一二进制内**解析出多套主版本：
- `reqwest`: `0.12.28` + `0.13.5`
- `quick-xml`: `0.37.5` + `0.42.0`
- `sha2`: `0.10.9` + `0.11.3`
- `indexmap`: `1.9.3` + `2.15.0`
- `hashbrown`: `0.12.3` + `0.17.2`
- `base64`: `0.21.7` + `0.22.1` + `0.23.1`
- `windows-sys`: `0.45.0` + `0.59.0` + `0.61.2` + `0.101.0`
- `cc`: `1.15.0`（根工作区为 `1.16.0`）

同时 `[profile.release]` 在 3 份 `Cargo.toml` 中重复维护。

---

## 2. `crates/windsys-core` 16 模块内部依赖矩阵（18,949 LOC）

| 层级 | 模块 | LOC | 直接 `crate::*` 依赖 | 职责与耦合诊断 |
| :--- | :--- | ---: | :--- | :--- |
| L0 叶子 | `encoding.rs` | 503 | *(无)* | GBK/UTF-8、CRLF、Win32 转义、日期模板、通配符 |
| L0 叶子 | `appx.rs` | 157 | *(无)* | Appx 反向差集计算与框架依赖正则 |
| L1 基础 | `tools.rs` | 328 | `encoding` | 外部工具探测、PE 导入表扫描、管理员权限检测 |
| L1 基础 | `profiles.rs` | 481 | `encoding` | 工作区定位、YAML ↔ 保序 JSON、CoW 预设 CRUD |
| L2 媒体 | `wim_xml.rs` | 396 | `encoding`, `tools` | `WIMHEADER` 二进制直读 XML + 7z/wimlib 回退 |
| L2 运行 | `progress.rs` | 1,029 | `encoding`, `template`, `tools` | 构建阶段/ETA 跟踪 + 可取消子进程执行器 |
| L2 通信 | `ipc.rs` | 615 | `encoding`, `progress` | 双单向命名管道服务端/客户端 + `ShellExecuteW("runas")` |
| L2 网络 | **`proxy.rs`** | 689 | **`pack_builder`** ⚠️循环 | 系统/PAC/环境代理探测与端口检测（仅读 `pack_builder::USER_AGENT`） |
| L2 网络 | **`pack_builder.rs`** | 812 | `encoding`, **`proxy`** ⚠️循环, `tools` | reqwest/curl 下载、GitHub/网页抓取、7z 打包 |
| L3 领域 | `scanner.rs` | 727 | `appx`, `encoding`, `tools`, `wim_xml` | 零挂载 ISO/WIM/ESD Appx 与内嵌快照扫描 |
| L3 领域 | `toolbox_builder.rs` | 1,034 | `encoding`, `pack_builder`, `profiles` | 工具箱覆盖、`WindsysTools+` 探测、COM `.lnk` 生成、打包 |
| L3 领域 | `importer.rs` | 1,896 | `encoding`, `pack_builder`, `profiles`, `toolbox_builder`, `tools` | 三合一安装器 / `WTDR.Pack` / 脚本 / 绿色工具导入 |
| L3 渲染 | **`template.rs`** | 1,658 | `encoding`, **`offline_reg`** ⚠️循环, `profiles` | 渲染 Unattend / WTDR / Pack / TIS / ModernOpt / Oobe.xml / 快照 |
| L3 目标 | **`offline_reg.rs`** | 1,355 | `encoding`, **`template`** ⚠️循环, `tools` | 离线注册表 Hive RAII + 调优写入 + 30 国 EEA Geo 映射 |
| **God** | **`pack_manager.rs`** | **4,002** | `encoding`, `importer`, `pack_builder`, `profiles`, `proxy`, `toolbox_builder`, `tools` | 混杂 6 个域：更新检查、下载重打包、本地替换、工具安装、Chrome 解包、Studio 自更新 + HTML→MD |
| **God** | **`wim_engine.rs`** | **3,251** | `appx`, `encoding`, `offline_reg`, `profiles`, `progress`, `template`, `toolbox_builder`, `tools`, `wim_xml` | 混杂 6 阶段构建管道、`DismMountGuard` + `0xC1420117` 恢复、提权自检 |

### 2.1 已实证的 2 处循环依赖（P1）
1. **`template.rs` ↔ `offline_reg.rs`**
   - `crates/windsys-core/src/offline_reg.rs:1` 导入 `template::{get_bool, get_str, resolve_tweak_bool, resolve_tweak_str}`。
   - `crates/windsys-core/src/template.rs:943,1174` 调用 `offline_reg::get_eea_geo_info`。
   - **解耦方案**：新增 L1 公共契约模块（如 `schema.rs`），下沉 JSON 路径访问器、调优值解析、`EEA_COUNTRIES`、`get_eea_geo_info`、`EEA_LINKED_TWEAK_IDS` 与共用校验逻辑，令 `template.rs`、`offline_reg.rs`、`progress.rs` 单向依赖。
2. **`pack_builder.rs` ↔ `proxy.rs`**
   - `crates/windsys-core/src/pack_builder.rs:101,272` 调用 `proxy::resolve_effective_proxy`。
   - `crates/windsys-core/src/proxy.rs:368` 读取 `pack_builder::USER_AGENT`。
   - **解耦方案**：将 `USER_AGENT` 移至 `proxy.rs` 或公共 `http_client.rs` 叶子模块。

---

## 3. 跨边界架构与通信审计

### 3.1 Studio 前后端与提权工作进程 IPC
```text
[React Frontend]                      [Studio Tauri Backend]                 [Elevated Worker]
src/api/bridge.ts (39 方法) --invoke-> src-tauri/src/lib.rs (34 cmds)        Windsys Studio.exe --elevated-build
src/store/studioStore.tsx             ├── workspace.rs (AppState, prefs)     --pipe windsys-<runId>
  (2,148 LOC Mega-Context)  <-events-- ├── runner.rs (TaskRegistry, toasts)   --request work/_build_req_<id>.json
                             task-log └── windsys-core (进程内直连)           (main.rs:4-7 在 Tauri 启动前拦截)
                             task-done    │                                        │
                             build-progress └─ PipeServer (ipc.rs) <== 事件管道 ===┤ WorkerPipeClient (ipc.rs)
                                               └─ PipeCancelSender == 控制管道 ===>┘（EOF 不置位 cancel_flag）
```

- **重要核实**：Studio 提权构建**不**调用 `windsys-cli.exe`，而是由 `apps/windsys-studio/src-tauri/src/lib.rs:1058` 通过 `ShellExecuteW("runas")` 以 `SW_HIDE` 启动 `std::env::current_exe()`（`Windsys Studio.exe --elevated-build`），在 `apps/windsys-studio/src-tauri/src/main.rs:4-7` 拦截进入 `run_elevated_worker_entry()`。`windsys-cli.exe --auto-elevate`（`crates/windsys-cli/src/main.rs:248-308`）仅服务 CLI 自身。
- **非结构化日志旁路 IPC（P1）**：`crates/windsys-core/src/pack_manager.rs:925,1289,1329,1471,1664,1678,1805,1909,1926` 把更新状态以 `[CHECK_ITEM] <json>`、`[CHECK_SUMMARY] <json>`、`[UPDATE_START] <kind>:<id>|<name>`、`[UPDATE_OK]`、`[UPDATE_FAIL]` 魔法前缀塞入纯文本 `on_log` 回调 → `task-log` 事件；`apps/windsys-studio/src/store/studioStore.tsx:555-637` 用正则拦截并从人类可读日志中剔除 `[CHECK_*]`。对比构建进度使用强类型 `BuildEvent` → `build-progress`，此处存在明显架构断层。

### 3.2 各模块职责边界评估
| 模块 | 当前职责边界 | 评估结论 |
| :--- | :--- | :--- |
| `windsys-core` | 核心业务逻辑与引擎 | 边界总体正确，但 `pack_manager.rs` 混入了 Studio 专用的 `[CHECK_ITEM]`/`[UPDATE_*]` 协议前缀与中文 UI 文案 |
| `windsys-cli` | 9 个子命令的薄 clap 入口（585 LOC） | 边界清晰合理 |
| `windsys-studio` | 桌面配置器 + Tauri 命令层 + 提权宿主机 | 后端 `lib.rs` 基本清晰（除 `generate_build_command` 重复格式化命令行与 `runner.rs` 调 PS1 发 Toast 外）；前端 `studioStore.tsx`（2,148 LOC）与 `SoftwareStep.tsx`（2,201 LOC）严重过载 |
| `apps/wshub` | 目标系统助手（桌面 About 用 WebView2；`-deploying` 用原生 Win32/GDI+） | 正确独立于 `windsys-core`，但残留不可达的 WebView 版 `DeployingView.ts` |
| `crates/windsys-deploy` | 极简零依赖 Win32 部署接管与卡死救援（`policy.rs` 纯状态机 + `main.rs` Win32 I/O） | 边界设计最优，无需重构架构（仅修 `RegNotifyChangeKeyValue` 泄漏） |

---

## 4. PowerShell ↔ Rust ↔ 外部运行时调用图

### 4.1 宿主机 PS1 → Rust CLI
- `Build.ps1` → `windsys-cli.exe --repo-root <r> build ...`
- `Update-Packs.ps1` → `windsys-cli.exe --repo-root <r> update ...`
- `scripts/Test-ElevatedPipeline.ps1` → `windsys-cli.exe --repo-root <r> test-elevated ...`
- `tests/Test-Workflow.ps1` → 调用 `Build.ps1 -DryRun`、`windsys-cli.exe`（`tools`/`scan`/`import`）、`WSHub.exe --info`、`WindsysTakeover.exe --check`、`cargo test`、`scripts/Set-AppVersion.ps1 -Check`
- `scripts/Launch-Studio.ps1` → 启动 `Windsys Studio.exe` 并注入 `WINDSYS_FOR_YOU_ROOT` / `WINDSYS_WORKFLOW_ROOT`
- 独立宿主脚本（无 Rust 调用）：`scripts/Init-FromOldEsd.ps1`（调 `7z.exe` + `robocopy.exe`，将 `deploy/Create-Win32CalcShortcut.ps1` 打入 `Win32Calc_X64_Pack.7z`）、`scripts/Pack-WindsysToolsPlus.ps1`（调 `7z.exe` + 正则手解析 `catalog/toolbox-catalog.yaml`）、`scripts/Set-AppVersion.ps1`、`scripts/Install-DevToolchain.ps1`（`winget`）

### 4.2 Rust → 宿主机 PowerShell（全仓实证仅 5 处）
1. `apps/windsys-studio/src-tauri/src/lib.rs:713`（`preview_outdate_dialog`）→ `powershell.exe -File deploy/Show-OutDateWarning.ps1 -Preview ...`
2. `apps/windsys-studio/src-tauri/src/runner.rs:128`（`send_windows_toast`）→ `powershell.exe -Command` WinRT Toast（违背 `apps/windsys-studio/AGENTS.md:6` 零 PS 胶水约定）
3. `crates/windsys-core/src/scanner.rs:108,326`（`IsoMountGuard`）→ Win32 VHD API 挂载失败时回退 `Mount-DiskImage`/`Dismount-DiskImage`
4. `crates/windsys-core/src/pack_manager.rs:1964`（`extract_zip_builtin`）→ 无 `7z.exe` 时自举便携 7-Zip 的 `Expand-Archive` 回退
5. `apps/wshub/src-tauri/src/sysinfo.rs:415`（`probe_extended_cim`）→ 桌面 About / `--info` 模式的 CIM/注册表扩展探测（非 `-deploying` 模式；零 `.vbs`）

---

## 5. YAML 单一数据源（SSOT）管道与已实证绕过点

设计意图：`catalog/*.yaml` + `profiles/*.yaml`（+ 本地 JSON 覆盖）→ `profiles::read_yaml_as_json` → Studio / Core → 目标配置文件。

已实证绕过点与多端重复：
1. **[P1] 30 国 EEA GeoID 映射表 4 份重复**：`offline_reg.rs:365-404`、`deploy/Apply-DeployOpt.ps1:54-95`、`deploy/Apply-DesktopOpt.ps1:412-450`、`apps/windsys-studio/src/lib/validation.ts:226-271`（`ModernOpt/config.json` 未下发解析后的 `geoId`）。
2. **[P1] 52 项调优白名单硬编码绕过 `tweaks-catalog.yaml`**：`template.rs:967-1027`（`render_modernopt_config_json`）硬编码 7 个字符串 + 45 个布尔调优 ID 及默认值；`offline_reg.rs:430-1306` 亦独立硬编码；仅改 YAML + `deploy/*.ps1` 新增开关会被静默丢弃。
3. **[P1] `EEA_LINKED_TWEAK_IDS`（6 项）3 份重复**：`template.rs:921-928`、`offline_reg.rs:490-501`（内联未复用）、`validation.ts:267-281`，而 `catalog/tweaks-catalog.yaml` 仅靠隐式 `group: eea_benefits` 表达联动语义。
4. **[P2] `WindsysTools+` / 核心跟踪资产名单 3 份重复**：`toolbox_builder.rs:197-198`、`scripts/Pack-WindsysToolsPlus.ps1:39-75`（正则手解析 YAML）、`.gitignore:13-25`。
5. **[P2] 软件包特例硬编码跨 3 层**：`pack_manager.rs:287,326-379,1530-1615,2260-2515`、`template.rs:766-816`、`ImportModal.tsx`/`ReplaceSoftwareDialog.tsx`/`SoftwareStep.tsx` 各自硬编码 `vcredist`、`7zip`、`openhashtab`、`imageglass`、`chrome`、`directx9`、`windsystool`、`rufus`。
6. **[P2] `deploy/*.ps1` 复制粘贴 ~180 LOC**：`Apply-PowerPlan`、`Apply-EdgeUninstall`、`Set-RegValue`、`Invoke-OOSU10` 在 `Apply-DeployOpt.ps1` 与 `Apply-DesktopOpt.ps1` 重复。
7. **[P2] `BUILTIN_PROFILES` 多处重复**：`profiles.rs:7`、`studioStore.tsx:41`、`BranchDialogs.tsx:40`、`SaveAsDialog.tsx:40`。
8. **[P2] 无类型 JSON 跨层传递**：`windsys-core` 全程传递无类型 `serde_json::Value` 字符串路径，迫使 TS 侧 `types.ts`（532 LOC）与 `validation.ts` 手工镜像校验、默认值与 YAML 预览序列化。

---

## 6. 经调用链核验的活跃资产 vs 死代码/不可达代码分类

> **约束提醒**：按照项目规则，**禁止自动删除任何文件或代码**。下表仅作事实分类与待批清理候选清单。

| 候选对象 | 位置 | 分类判定 | 实证调用链依据 |
| :--- | :--- | :--- | :--- |
| `WTDR.exe` / `WTDR.Pack.exe` / `WindsysTakeover.exe` / `Wallpaper.jpg` / `Deploying_Helper.exe` / `OOSU10.exe` / `ooshutup10.cfg` / `7zip_ext.reg` / `WSHub.exe` | `runtime/**/*` | **活跃必需（绝不可删）** | 均被 `wim_engine.rs:1855-1910`、`template.rs`、`pack_manager.rs`、`offline_reg.rs` 或 `WindsysTakeover.exe` 注入/调用（`WindsysTakeover.exe` 是封装守护而非替代 `WTDR.exe`） |
| `runtime/tis/tis.exe` | `runtime/tis/tis.exe` | **活跃（计划于 Phase 3 退役）** | 现阶段被 `wim_engine.rs:1885-1892` 强校验、被 `Test-Workflow.ps1:147` 断言；须在 M1/M2 原生迁移验证完毕后才可退役 |
| `runtime/wshub/WebView2Loader.dll` | `runtime/wshub/` | **现阶段 GNU 构建必需** | PE 导入表实证当前入库的 `WSHub.exe` 动态导入此 DLL（`tools.rs:151-152`）；CI MSVC Release 构建会自动移除（`release.yml:62-64`） |
| `assets/toolbox-legacy/*`（26 项） | `assets/toolbox-legacy/` | **活跃必需** | 全部 26 项匹配 `catalog/toolbox-catalog.yaml` `legacyRelPath`（2 项跟踪 + 24 项本地忽略用于打 `WindsysTools+.zip`） |
| `profiles/pro-standard-261230.yaml` | `profiles/` | **本地用户分支（Git 忽略）** | `.gitignore:63` 忽略的本地 CoW 自定义分支，非仓库孤儿资产 |
| `scripts/Init-FromOldEsd.ps1` | `scripts/` | **历史并存（一次性自举工具）** | `scripts/AGENTS.md:5` 与 `wim_engine.rs:1858` 引用的资产恢复脚本 |
| `deploy/Create-Win32CalcShortcut.ps1` & `deploy/SuperfetchSet.ps1` | `deploy/` → `ModernOpt/` | **脚本本身活跃（打包泄露）** | 分别被 `Init-FromOldEsd.ps1:203` 与 `toolbox-catalog.yaml:57` 使用；但 `wim_engine.rs:909-931` 多余拷贝进了目标 `ModernOpt/` |
| `check_software_updates` Tauri 命令 + `bridge.ts:46-55` | `studio/src-tauri/src/lib.rs:347-366,1254` | **确认死代码（0 调用）** | 前端已改用流式 `runWorkflowTask({ action: 'check_updates' })` |
| `generate_build_command` 的 `updateCommand` 返回字段 | `studio/src-tauri/src/lib.rs:789-802`; `bridge.ts:183` | **确认未用字段** | `BuildStep.tsx:78` 仅消费 `res.command` |
| `write_text_utf8_bom` | `crates/windsys-core/src/encoding.rs:164` | **确认死函数（0 调用）** | 生产与测试均无调用者 |
| `render_wtdr_sysopt` / `render_wtdr_sysopt_with_wallpaper` | `crates/windsys-core/src/template.rs:483-492` | **确认死函数（0 调用）** | 所有调用均直调 `render_wtdr_sysopt_with_catalog` |
| `PipeServer::base_name` / `PipeCancelSender::abort_waiting` | `crates/windsys-core/src/ipc.rs:298-300,385-388` | **确认死函数（0 调用）** | 生产与测试均无调用者 |
| `encode_gbk` / `test_file_has_utf8_bom` / `test_file_is_valid_gbk` / `build_http_client` / `check_app_update_from_url_async` | `encoding.rs:179,236,242`; `pack_builder.rs:119`; `pack_manager.rs:3413` | **仅测试调用的公开 API** | 无生产调用者；可评估收窄至 `#[cfg(test)]` |
| `apps/wshub` WebView `DeployingView.ts` + 3 命令 + `is_deploying` WebView2 分支 | `wshub/src/views/DeployingView.ts` (161 LOC); `wshub/src/main.ts:3,6-7`; `wshub/src-tauri/src/lib.rs:25-33,77-92,166-171`; `main.rs:8-13` | **编译产物不可达遗留代码** | `wshub/src-tauri/src/lib.rs:148-160` 在 WebView2 启动前直接短路至 `native_deploy::run_native_deploy_ui()`。**注意**：`sysinfo::{read_deploy_message, read_mem_usage, CpuSampler}` 仍被 `native_deploy.rs` 活跃使用，绝不可误删 |
