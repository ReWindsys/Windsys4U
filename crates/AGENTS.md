# AGENTS.md — `crates/` 开发约定

修改 `crates/windsys-core`、`crates/windsys-cli` 与 `crates/windsys-deploy` 时必须遵守以下规则：

1. **单一真源**：工作流核心逻辑（编码/模板、配置分支管理、Appx 反向差集、WIM XML 解析、零挂载镜像扫描、部署产物渲染、离线注册表修补、WTDR.Pack/工具箱打包与 `WindsysTools+` 探测、3 合 1 与脚本导入、自动代理探测、并发更新检测/替换、构建进度/ETA、WIM/ESD/ISO 离线构建与命名管道 IPC）统一位于 `crates/windsys-core`，严禁在 `apps/windsys-studio` 或外围脚本中复制业务实现。
2. **依赖与工具链约束（`x86_64-pc-windows-gnu` / `msvc`）**：
   - `reqwest` 必须保持 `default-features = false` 并启用 `native-tls`（Windows 原生 SChannel），避免引入 OpenSSL / NASM 构建依赖；代理统一由 `proxy.rs` 解析；
   - 所有 `serde_json` 必须启用 `features = ["preserve_order"]` 以维持 YAML 键顺序稳定；
   - `windows-sys`（0.59）负责文件系统、VHD、管道、注册表、内存、动态加载 `winhttp.dll` 与进程权限 API；`windows`（0.62）仅用于短生命周期 STA 线程中的 COM `.lnk` 生成。
   - `crates/windsys-deploy` 仅依赖系统内置 DLL 与 `windows-sys`，不得引入外部运行库依赖或版本号参数（`--version` / JSON `version`），也不纳入 `scripts/Set-AppVersion.ps1`。
3. **字节级编码红线**：
   - 生成的 `Pack_Config.ini`、`@@Pack@@\Config.ini` 与包内 `install*.cmd` 必须使用 `write_text_gbk`（CP936 + CRLF）；
   - 生成的 `unattend.xml`、`WTDR_Config.ini`、`WTDR_SysOpt.ini`、`tis\config.ini`、`Windsys.ini`、`ModernOpt\config.json` 与 `.profile.yaml` 必须使用 `write_text_utf8_nobom`。
4. **安全与不变量**：
   - `OfflineHiveGuard` 必须保留显式 `unload()`（递增重试 + 键消失复核）与 `Drop` 兜底；`DismMountGuard`、`IsoMountGuard` 必须保留 RAII `Drop` 自动清理（`/Discard` + `/Cleanup-Wim` / 卸载虚拟光驱）；
   - `DismMountGuard::unmount_commit` 遇 `0xC1420117` / 文件占用时必须先检查 `WIMMount` 状态并按重试 -> `/Cleanup-Wim` -> `verify_committed_wim`（`wimlib verify` + 哨兵文件字节比对，或 DISM `/Get-WimInfo`）安全恢复；
   - 欧盟区域仅写 `DeviceRegion` 注册表，绝不修改 `IntegratedServicesRegionPolicySet.json`；
   - 禁用防火墙仅写配置文件 `EnableFirewall=0`，不触碰 `mpssvc` 服务；
   - `Pack_Config.ini` 中 VC++ `modern_only` 仅使用 `/ai9 /gm2`，绝不使用 `/aiR`；
   - `forcedDisabledTisKeys` 与 `Security/Network_DisableFireWall=0` 始终生效；
   - 内置预设 `pro-standard.yaml`、`pro-ltsc-like.yaml` 永久只读。
5. **IPC 断连语义**：`WorkerPipeClient` 控制管道收到 EOF/断开时绝不置位 `cancel_flag`，确保关闭 Studio 不会误杀后台提权构建；仅显式 `{"type":"cancel"}` 才触发中止。
6. **验证要求**：修改后必须运行 `cargo test --workspace` 与 `cargo build --release -p windsys-cli -p windsys-deploy`（并将 `windsys-takeover.exe` 同步至 `runtime/wtdr/WindsysTakeover.exe`），且确保零旧版 .NET 3.5 / 遗留代号字面量泄漏。
