# `crates/` — Windsys Core 原生 Rust 引擎与 CLI

本目录包含 **Windsys For You** 的原生 Rust 核心库与独立命令行工具，同时驱动 `Windsys Studio`（进程内直连）与 `Build.ps1` / `Update-Packs.ps1` 薄封装入口。

## Workspace 结构
- `crates/windsys-core/`：无 UI 核心库（17 个模块）
  - `schema.rs`：跨模块共享公共契约、30 国欧盟/EEA `GeoID` 单一真源表与 `EEA_LINKED_TWEAK_IDS`。
  - `encoding.rs`：UTF-8 BOM / NoBOM、GBK（CP936）+ CRLF、驱动器根/相对路径规范化、日期与变量模板展开、通配符匹配。
  - `tools.rs`：外部 CLI 工具探测（`7z` / `oscdimg` / `wimlib` / `dism` / `curl` / `WSHub`）与提权令牌检测。
  - `profiles.rs`：工作区识别、内置只读预设保护、Copy-on-Write 分支创建/重命名/删除与 YAML/JSON 读写。
  - `appx.rs`：`keep_selected` 反向差集、`extraRemoveList` 与系统框架包过滤。
  - `wim_xml.rs`：`7z` / `wimlib` WIM XML 元数据解析（`quick-xml`）与卷选择。
  - `scanner.rs`：免管理员零挂载 UWP 预扫描（Win32 `OpenVirtualDisk` / `AttachVirtualDisk` 只读挂载 + 自动卸载，回退 `Mount-DiskImage`）与内嵌配置快照探测。
  - `template.rs`：部署产物渲染（`unattend.xml`、`WTDR_Config.ini`、`WTDR_SysOpt.ini`、GBK `Pack_Config.ini`、`ModernOpt\config.json`、`Oobe.xml` 与双轨快照 YAML）。
  - `pack_builder.rs`：HTTP/HTTPS（Windows SChannel）、GitHub Releases API + `expanded_assets` 回退、网页抓取、HTML 假下载拦截与 `WTDR.Pack` 打包。
  - `toolbox_builder.rs`：工具箱动态打包、逐项本地可用性探测（空目录排除）、`WindsysTools+` 完整性状态检测、可执行文件架构排序与原生 COM `.lnk` 快捷方式生成。
  - `importer.rs`：3 合 1 本地软件、`WTDR.Pack`/脚本导入器与只读旧版 `tis\config.ini` 迁移分析（Inno / NSIS / InstallShield / WiX Burn 签名探测、`.Pack` 元数据解析、静默包 / 便携工具 / 手动安装包，拒绝 `.vbs`）。
  - `proxy.rs`：自动网络代理探测与规范化（手动代理 -> Windows 系统代理 -> WinHTTP PAC -> 环境变量 -> 直连），拒绝 `socks*://` 并探测本地常用代理端口候选。
  - `pack_manager/`：子模块化的高并发（`tokio` + `buffer_unordered(8)`）在线更新检测（识别缺失 `WindsysTools+` 离线项与即时取消）、工具/核心包/工具箱下载更新、Studio 自更新与本地手动替换。
  - `offline_reg.rs`：RAII 离线注册表 hive 挂载（显式 `unload()` 12 次递增重试与键存在复核）及安全策略写入。
  - `progress.rs`：实时进度/ETA 跟踪、原子写 `work\_build_progress.json`、外部命令进度解析与可取消执行器。
  - `wim_engine/`：子模块化的完整离线 WIM/ESD/ISO 构建引擎（自适应线程缩放、64M chunk LZMS 固实压缩、预置清理与空间预检、`FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` 降噪、DISM `0xC1420117` 重试与 `/Cleanup-Wim` + WIM 完整性校验、多卷继承、`boot.wim` 修补、SHA256 摘要）与提权合成管线自检。
  - `ipc.rs`：Windows 双单向命名管道双向 NDJSON IPC（`ev` 事件上行 + `ctl` 取消下行）与 `ShellExecuteW("runas")` 无黑框提权启动。
- `crates/windsys-cli/`：独立命令行二进制 `target\release\windsys-cli.exe`（`build` / `scan` / `check-updates` / `update` / `replace-pack` / `replace-toolbox` / `import` / `tools` / `test-elevated`）。
- `crates/windsys-deploy/`：原生 Win32 GUI 接管守护二进制 `windsys-takeover.exe`（同步至 `runtime\wtdr\WindsysTakeover.exe`），在 Windows 10 至 Windows 11 26H2+ 上无黑框拉起 `WTDR.exe -Deploy` 并守护退出重启交接；不对外暴露版本号也不随 Studio/CLI 滚动版本号。

## 常用命令
```powershell
# 运行全部核心单元测试
cargo test --workspace

# 编译独立 CLI 与接管守护 release 二进制
cargo build --release -p windsys-cli -p windsys-deploy
Copy-Item target\release\windsys-takeover.exe runtime\wtdr\WindsysTakeover.exe -Force

# 查看检测到的工具链
.\target\release\windsys-cli.exe tools

# 非管理员 DryRun
.\target\release\windsys-cli.exe build --profile pro-standard --dry-run

# 管理员合成管线自检（会触发 UAC）
sudo .\target\release\windsys-cli.exe test-elevated
```
