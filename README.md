<div align="center">

<img src="apps/windsys-studio/src-tauri/icons/128x128@2x.png" width="88" height="88" alt="Windsys For You Logo" />

# Windsys For You

**向 [Windsys Project](https://windsys.org/) 与原作者 Whatk 致敬 —— 延续「也许是最适合年轻人使用的第三方社区系统」理念的开源 Windows 10 / 11 离线定制工作流。**

<p>
  <a href="#-致敬-windsys-project-与原作者-whatk">致敬初心</a> ·
  <a href="#-界面预览">界面预览</a> ·
  <a href="#-核心特性">核心特性</a> ·
  <a href="#-快速开始">快速开始</a> ·
  <a href="#-内置预设对比">预设对比</a> ·
  <a href="#-常见问题">常见问题</a> ·
  <a href="#-技术栈与仓库架构">仓库架构</a> ·
  <a href="#-社区交流">社区交流</a>
</p>

<p>
  <img alt="Platform" src="https://img.shields.io/badge/Windows_10_%2F_11-19045_~_26H2+-0078D4?style=flat-square&logo=windows11&logoColor=white" />
  <img alt="Rust Core" src="https://img.shields.io/badge/Core-Rust-CE422B?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Desktop UI" src="https://img.shields.io/badge/Studio-Tauri_v2_%2B_React_19-24C8D8?style=flat-square&logo=tauri&logoColor=white" />
  <img alt="License" src="https://img.shields.io/badge/License-MIT-3B82F6?style=flat-square" />
  <img alt="Tribute" src="https://img.shields.io/badge/Tribute_to-Windsys_Project_(2015--2024)-EC4899?style=flat-square&logo=heart&logoColor=white" />
  <a href="#-社区交流"><img alt="QQ Group" src="https://img.shields.io/badge/QQ_Group-241179167-12B7F5?style=flat-square&logo=qq&logoColor=white" /></a>
</p>

</div>

---

> 你只需从 [UUP dump](https://uupdump.net/) 下载原版 Windows 10 / 11 镜像，交给 **Windsys For You**（图形端 **Windsys Studio** 或命令行 **windsys-cli**），即可透明、可复现、离线地构建出只属于你自己的定制系统镜像。

---

## 🕊️ 致敬 Windsys Project 与原作者 Whatk

2015 年的一次“浴室冥想”，2016 年 1 月注册域名，2016 年 8 月 25 日发布首个正式作品——独立开发者 **Whatk** 用整整 **8 年**（`2015–2024`），以纯粹的热情与非盈利初心，打造出了许多装机玩家与极客青春记忆中的 **Windsys Project**

在 2024 年 4 月的告别文章《[2024.04] 是时候停下来了》中，Whatk 曾遗憾地提到：

- 早已构思过 **WorkFlow 配置文件 + WimFlow 自动构建引擎**，只需一份配置就能无人值守地离线封装出系统；
- 也曾为了开源计划重写过 **WTDR**，希望把这些想法与规则彻底透明化、交到社区手中；
- 然而受限于现实生活压力与圈内环境，这些蓝图最终停在了 2024 年 4 月的 23H2 最终版（`22631.3374`），没能继续陪伴大家走入 24H2、25H2 与 26H2+。

**Windsys For You 正是出于这份敬意与遗憾而诞生。**

不再依赖黑盒脚本或闭源小工具，而是用现代化的 **Rust 核心引擎 + Tauri v2 桌面端 + 透明声明式 YAML**，将 Whatk 留下的宝贵理念完整继承并面向当代 Windows 11 重新演绎。

<details>
<summary><strong>点击展开：Windsys Project 经典传承 vs. Windsys For You 现代演进</strong></summary>

<br />

| 维度 | Windsys Project（2015–2024，Whatk） | Windsys For You（开源工作流延续） |
| :--- | :--- | :--- |
| **交付形态** | 原作者自动构建后发布成品镜像（ESD / ISO） | **开源构建工作流 + 桌面端**：由用户自行导入 UUP 原版镜像本地生成 |
| **核心引擎** | `WorkFlow` + `WimFlow`（未完整开源） | 原生 **Rust** 核心库、CLI 与无黑框接管守护（`crates/windsys-core` + `windsys-cli.exe` + `WindsysTakeover.exe`） |
| **可视化配置** | 手改配置文件与 `WTDR.Pack` | **Windsys Studio**（Tauri v2 + React 19，6 步流水线 + 实时检查器） |
| **UWP 策略** | 静态移除低使用率 UWP 列表 | **反向差集（勾选 = 保留）** + 免管理员零挂载扫描，未知新系统应用默认保留 |
| **优化透明化** | `TIS` 开源规则 + 部分旧批处理/工具 | 100% 原生 Rust 离线注册表 + 全透明 PowerShell `deploy/*.ps1`（`tis.exe` 已退役，提供只读 `import tis-ini` 迁移分析，零 `.vbs`） |
| **运行库与软件** | VC++ 全家桶、DirectX 9、Honeyview、Firefox、VLC 等 | 默认仅装现代 VC++ v14（`/ai9 /gm2`）、7-Zip、OpenHashTab、ImageGlass；Chrome / PotPlayer / DirectX 9 按需勾选 |
| **过时提示与助手** | 闭源 `OutDate.exe` + 140 MB Electron `WSHub.exe` | 零依赖开源 `Show-OutDateWarning.ps1` + **4.00 MB Tauri v2 `WSHub.exe`** |
| **系统安全底线** | Defender 默认临时禁用；保留 UAC 与 WU | Defender **默认开启**、防火墙仅关配置档（保留 `mpssvc`）、保留 SSD TRIM、禁 BitLocker 自动加密、纯注册表欧盟/EEA 区域可选 |

</details>

---

## 📸 界面预览

以下为 **Windsys Studio** 根目录开箱即用版的实机渲染截图（同步 Windows 11 原生标题栏与 Snap 分屏布局）：

<table>
  <tr>
    <th width="50%">🌙 深色主题（Dark Mode）</th>
    <th width="50%">☀️ 浅色主题（Light Mode）</th>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/studio-dark.png" alt="Windsys Studio 深色主题预览" /></td>
    <td align="center"><img src="docs/images/studio-light.png" alt="Windsys Studio 浅色主题预览" /></td>
  </tr>
</table>

---

## ✨ 核心特性

- ⚡ **原生 Rust 构建引擎（`windsys-core` + `windsys-cli`）**
  将编码模板、离线注册表修补、WIM XML 解析、零挂载扫描、软件打包导入、并发更新检测与双单向命名管道提权通信统一收敛于单一 Rust 真源（`windsys-cli.exe`，`Windsys Studio.exe` 进程内直连嵌入）。
- 🔍 **免管理员零挂载预扫描（单卷 / 多卷全兼容）**
  直接只读扫描 `.iso` / `.wim` / `.esd` 或已挂载盘符，通过 Win32 VHD API 只读挂载并在退出时自动卸载；内置纯 Rust `WIMHEADER_V1_PACKED` 二进制头 UTF-16LE XML 直读器（`< 1 ms`），即使没有 `wimlib` 也能用 `7z.exe` 准确枚举单卷 UUP 镜像的中文版本名与全部预装 UWP 应用。
- 🧩 **UWP 反向差集清单**
  移除“静态目录中已知且用户未勾选”的应用，未来 Windows 11 新增的未知系统组件默认安全保留。
- 🚀 **自适应 `wimlib` 线程缩放与容错回退（`output.threads: auto`）**
  LZX 优化自动使用全部逻辑 CPU 线程；LZMS 固实 ESD 压缩（64M chunk）按 `min(CPU 线程数, floor((实时可用内存GB - 2) / 1.5))` 动态计算。
- 🔄 **高并发更新中心、自动代理与本地手动替换**
  基于 `tokio` 并发探测上游软件与工具箱更新，无需开启代理软件 TUN 模式即可自动识别 Windows 系统代理、WinHTTP PAC 与环境变量；支持直接拖入替换窗口或浏览本地 `.exe` / `.msi` / `.zip` / `.7z` / `.pack` / 便携文件夹（支持含版本号点号的目录名）手动替换任意核心运行库或工具箱条目；检测失败时以双徽章明确区分本地旧包是否可用，已手动替换条目在检查更新时自动跳过联网覆盖（支持读取 PE `FileVersion` 回退版本，并提供单条「恢复在线版」操作）；未覆盖 `WindsysTools+.zip` 时自动检测缺失项，在软件页置灰锁定离线工具并在环境设置与构建核验中给出下载覆盖指引。
- 🧰 **三合一本地软件与 `WTDR.Pack` 导入器**
  支持拖入或浏览 `.exe` / `.msi` / `.cmd` / `.bat` / `.ps1` / `.zip` / `.7z` / `.pack` / 文件夹，合并「导入可执行文件」与「导入自定义 WTDR.Pack」入口，自动识别 Inno Setup / NSIS / MSI / InstallShield / WiX Burn 静默参数，支持按部署期与首次进桌面期分组的拖拽排序与上下调序。
- 🛡️ **DISM 卸载提交加固与离线 Hive 显式校验**
  工作与挂载目录自动关闭内容索引属性，离线注册表 `OfflineHiveGuard` 显式重试卸载并校验键消失；遇杀毒或索引占用触发 DISM `0xC1420117` 时自动重试、清理残留挂载并用 `wimlib verify` 或 `DISM /Get-WimInfo` 复核提交完整性。
- 🎨 **开源透明组件替代闭源遗产**
  - [`apps/wshub/`](apps/wshub/)：基于 **Tauri v2**（部署期纯原生 Win32 + GDI+ 渲染，启用 Per-Monitor V2 DPI 与纯黑无边框衬底防止高分屏白边；桌面「关于系统」使用 WebView2，在未预装 WebView2 Runtime 的系统上自动平滑降级为原生 Win32/GDI 视图 `native_about.rs`）忠实复刻的 `WSHub.exe`
  - [`crates/windsys-deploy/`](crates/windsys-deploy/)：原生 Win32 GUI 接管守护 `WindsysTakeover.exe`（解决 Windows 11 26H2+ 部署结束阶段可能卡住不进 OOBE 的问题）
- 🧠 **面向现代 Win11 与兼容 Win10 的贴心细节**
  - 自动探测源镜像系统版本、架构与 SKU，新增 `${os}`（`Win10`/`Win11`）、`${osShort}`（`W10`/`W11`）、`${arch}`、`${edition}`、`${editionShort}` 动态模板变量，内置预设输出名、ISO 卷标、多卷名称与主机名前缀均自动适配；
  - 74 项系统调优重组为 9 大语义分组（含安全 `DisablePCA` 组策略且保留 `PcaSvc`、Win10 任务栏「资讯和兴趣」策略、以及类 LTSC 动态识别 Win10/Win11 `ProductVersion`）；检测到 Windows 10 源镜像时自动将仅 Win11 生效的选项置灰折叠并支持悬停说明，同时无损保留原配置值；
  - 支持自定义桌面壁纸（关闭 Spotlight 防止首登覆写）与非锁定自定义锁屏壁纸（WinRT `LockScreen::SetImageFileAsync`，无 `PersonalizationCSP` 锁定）；
  - 智能电源计划 `auto`：台式机 S3 自动启用卓越性能，笔记本 S0ix / AMD 双 CCD X3D 保持平衡；
  - 离线禁用 `Windows Recall`、禁用 `BitLocker` 自动设备加密、双端 `LabConfig` 硬件检查绕过、`OOBE\BypassNRO`、原生 `sudo inline` 模式；
  - 可选三态 **欧盟 / EEA 与 Edge 卸载模式**（`关闭` / `仅卸载 Edge 本体（不保留 EEA 权益）` / `完整欧盟 / EEA 合规模式`；仅写纯注册表 `DeviceRegion`，绝不篡改签名系统文件 `IntegratedServicesRegionPolicySet.json`），卸载 Edge 时严格保留 `EdgeWebView2`。

---

## 📦 内置预设对比

| 特性 | `pro-standard.yaml`（标准专业版） | `pro-ltsc-like.yaml`（类 LTSC 精简版） |
| :--- | :--- | :--- |
| **定位** | 日常主力 / 游戏 / 开发 | 长期稳定、精简克制的办公与生产力环境 |
| **默认代号** | `Standard` | `LTSC` |
| **预装 UWP 保留** | 31 项（保留商店、照片、画图、记事本、Xbox Game Bar 等） | 15 项（仅保留安全中心、Winget、终端、截图与编解码依赖；需要商店可运行 `wsreset -i`） |
| **功能更新锁定** | 关闭（跟随正常大版本更新） | **开启**（锁定当前 `DisplayVersion`，仅接收质量与安全更新） |
| **双卷账户选择** | `Admin`（直进桌面）+ `NewAccount`（继承自建账户） | `Admin`（直进桌面）+ `NewAccount`（继承自建账户） |
| **WSHub 部署面板** | **默认开启** | **默认开启** |
| **欧盟区域 / OutDate** | 默认关闭 | 默认关闭 |
| **安全与性能默认** | Defender 开启 · 防火墙关配置档（保 `mpssvc`）· 原生 `sudo inline` · `threads: auto` | Defender 开启 · 防火墙关配置档（保 `mpssvc`）· 原生 `sudo inline` · `threads: auto` |

---

## 🚀 快速开始

### 方式 A：下载开箱即用 Release 便携包（推荐）

1. 前往 [UUP dump](https://uupdump.net/) 下载原版 **Windows 10 / 11 x64** 镜像（ISO / WIM / ESD 均可）。
2. 从 GitHub Releases 下载并解压 `Windsys-For-You-<tag>-win-x64.zip`：
   - 根目录直接双击 **`Windsys Studio.exe`**（Release 版采用 MSVC 静态 CRT 与静态 WebView2Loader，无需额外 `WebView2Loader.dll` 或 `VCRUNTIME140.dll`，同目录附带 `windsys-cli.exe`；无需安装 Node.js / Rust）
   - `WSHub.exe` 已内置于 **`runtime/wshub/`**，默认开启，可在第 2 步按需关闭
   - *（可选）* 如需旧版 `DirectX 9.0c`、`Win32Calc` 或无法自动从互联网获取的离线/Legacy 工具箱组件（AIDA64 / DiskGenius / CCleaner / CPU-Z / GPU-Z 等），可一并下载 Release 附件 **`WindsysTools+.zip`**（无版本号，可跨版本复用），其目录层级与核心包完全一致，打开后直接解压至核心包根目录即可自动补全 `assets/`。
3. 在 **Windsys Studio** 中按 **`1 → 6`** 流水线完成定制：
   `源镜像与方案起点` → `镜像与部署` → `系统特性与调优` → `预装 UWP 应用` → `软件与工具箱（先点检查更新拉取运行库/工具）` → `核验并静默 UAC 构建`。

> 构建过程通过本地双单向 Windows 命名管道实时回传进度条、阶段耗时与 ETA，支持随时中止；即使关闭 Studio 界面，后台提权构建也不会被误杀。

### 方式 B：命令行构建（`windsys-cli.exe` / PowerShell 薄包装）

```powershell
# 1. 下载外部工具（7-Zip / wimlib）、核心软件与定制工具箱
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Update-Packs.ps1 -Target All
# 可选代理：-Proxy http://127.0.0.1:7890
# 仅使用本地缓存离线重打包工具箱：-Target Toolbox -SkipDownload

# 2. 免管理员 DryRun 演练检查
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Build.ps1 -Profile pro-standard -DryRun

# 3. 正式构建（推荐 Windows 11 原生 sudo；亦可用 -AutoElevate 自动提权）
sudo powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Build.ps1 `
    -Profile pro-standard `
    -IsoPath "D:\Downloads\Win11_25H2_zh-CN_x64.iso" `
    -OutputDir ".\output"
```

<details>
<summary><strong>方式 C：从源码编译、打包 Release 离线附件与运行测试</strong></summary>

<br />

环境要求：**Windows 11 x64**、**Node.js 22 LTS**、**Rust stable**（MSVC 或 MinGW-w64 UCRT）。可先运行 [`scripts/Install-DevToolchain.ps1`](scripts/Install-DevToolchain.ps1) 安装工具链。

```powershell
# 一键编译并暂存本仓自研运行时产物（windsys-cli.exe / WindsysTakeover.exe / WSHub.exe）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-RuntimeBinaries.ps1

# 或手动分别编译原生 Rust CLI 引擎
cargo build --release -p windsys-cli -p windsys-deploy

# 编译 Tauri v2 WSHub -> runtime\wshub\
cd apps\wshub; npm ci; npm run build; npx tauri build --no-bundle
Copy-Item src-tauri\target\release\wshub.exe ..\..\runtime\wshub\WSHub.exe -Force
if (Test-Path src-tauri\target\release\WebView2Loader.dll) {
    # 仅 MinGW GNU 工具链需要随附 WebView2Loader.dll；MSVC 静态构建无需该 DLL
    Copy-Item src-tauri\target\release\WebView2Loader.dll ..\..\runtime\wshub\WebView2Loader.dll -Force
} elseif (Test-Path ..\..\runtime\wshub\WebView2Loader.dll) {
    Remove-Item ..\..\runtime\wshub\WebView2Loader.dll -Force
}

# 编译 Windsys Studio（进程内直接嵌入 windsys-core）
cd ..\windsys-studio; npm ci; npm run build; npx tauri build --no-bundle
cd ..\..

# 可选：启动桌面端（优先探测根目录 Windsys Studio.exe，其次 target\release\）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Launch-Studio.ps1

# 可选：将离线工具、防抓取组件与 Legacy 资产打包为 WindsysTools+ 补充包（与核心包根目录层级一致）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Pack-WindsysToolsPlus.ps1
```

运行自动化测试：

```powershell
# 1. Rust 核心工作区单元测试
cargo test --workspace

# 2. 双 Tauri 应用前端单测、构建与默认特性 Rust 单元测试（干净克隆未构建 dist/ 可加 --no-default-features）
Push-Location apps\windsys-studio; npm ci; npm test; npm run build; Pop-Location
Push-Location apps\windsys-studio\src-tauri; cargo test --lib; Pop-Location
Push-Location apps\wshub; npm ci; npm run build; Pop-Location
Push-Location apps\wshub\src-tauri; cargo test --lib; Pop-Location

# 3. 非管理员双引擎回归测试（PS 5.1 / PS 7，含 CLI 集成、编码与卫生红线检查）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1

# 4. 真实提权合成 WIM + 离线注册表 + 多卷 wimlib ESD 管道自测（会触发 UAC，不触碰真实镜像）
sudo .\windsys-cli.exe test-elevated
```

</details>

---

## 🛠️ 技术栈与仓库架构

- **核心引擎**：Rust（`tokio`、`reqwest` + Windows SChannel、`quick-xml`、`serde_yaml_ng`、`windows-sys`、`windows` COM）
- **桌面端**：Tauri v2 · React 19 · TypeScript · Tailwind CSS v4 · Radix UI · Lucide（无外链 CDN，严格离线 CSP）
- **目标系统层**：100% 原生 Rust 离线注册表 + 透明可读 PowerShell 脚本（`deploy/*.ps1`）+ `WTDR`（`tis.exe` 已退役）

| 模块路径 | 职责说明 | 文档 |
| :--- | :--- | :--- |
| `crates/` | 原生 Rust 核心库 `windsys-core`（17 模块）、命令行入口 `windsys-cli` 与接管守护 `windsys-deploy` | [README](crates/README.md) · [AGENTS](crates/AGENTS.md) |
| `apps/windsys-studio/` | **子项目 #1**：Tauri v2 桌面配置器（6 步流水线 + 更新中心 + 自动代理 + 缺失补充包检测） | [README](apps/windsys-studio/README.md) · [AGENTS](apps/windsys-studio/AGENTS.md) |
| `apps/wshub/` | **子项目 #2**：Tauri v2 忠实复刻版 `WSHub.exe`（约 4.04 MB，零 VBS，部署期原生 Win32 + GDI+） | [README](apps/wshub/README.md) · [AGENTS](apps/wshub/AGENTS.md) |
| `deploy/` | 永久注入目标系统的部署/桌面优化脚本与开源 `Show-OutDateWarning.ps1` | [README](deploy/README.md) · [AGENTS](deploy/AGENTS.md) |
| `catalog/` | 单一数据源元数据目录（5 份 YAML：`appx` / `options-help` / `tweaks` / `packs` / `toolbox`） | [README](catalog/README.md) · [AGENTS](catalog/AGENTS.md) |
| `profiles/` | 只读内置预设（`pro-standard`、`pro-ltsc-like`）与本地分支说明 | [README](profiles/README.md) · [AGENTS](profiles/AGENTS.md) |
| `runtime/` | Git 跟踪的轻量第三方运行组件（共约 `7.19 MB`，最大单文件 `1.86 MB`；自研 `WSHub.exe` 与 `WindsysTakeover.exe` 由源码构建不入 Git） | [README](runtime/README.md) · [AGENTS](runtime/AGENTS.md) |
| `assets/` | 基础驱动/软件包/Legacy 资产（Git 跟踪约 `5.84 MB`）与本地下载缓存/自定义导入目录 | [README](assets/README.md) · [AGENTS](assets/AGENTS.md) |
| `scripts/` | 启动、工具链安装、自包含 ESD 迁移、同步版本号、Release 附件打包与提权自测脚本 | [README](scripts/README.md) · [AGENTS](scripts/AGENTS.md) |
| `tests/` | 非管理员双引擎（PS 5.1 / PS 7）回归测试套件 | [README](tests/README.md) · [AGENTS](tests/AGENTS.md) |
| `docs/` | 项目文档总导航（操作指南、UI/UX 设计规范、架构审计基线与预览图） | [README](docs/README.md) · [设计归档](docs/design/README.md) |
| `.github/` | GitHub Actions CI/CD（[ci.yml](.github/workflows/ci.yml) / [release.yml](.github/workflows/release.yml)）与 Issue/PR 模板 | [WORKFLOWS](.github/WORKFLOWS.md) · [AGENTS](.github/AGENTS.md) |

---

## ❓ 常见问题

<details>
<summary><strong>Q1：为什么不直接提供封装好的 Windows 10 / 11 镜像下载？</strong></summary>

出于版权合规、镜像安全与可追溯性考虑，**Windsys For You** 不分发任何微软系统镜像。所有用户都应自行从 [UUP dump](https://uupdump.net/) 或微软官方渠道获取原版镜像，并在本地透明地完成定制构建。

</details>

<details>
<summary><strong>Q2：什么是「类 LTSC（Like LTSC）」方案？</strong></summary>

这是 **Whatk** 在 2023 年 5 月提出的思路：在不更换 Enterprise LTSC SKU 的前提下，仅通过微软官方支持的途径移除低使用率 UWP 应用（仅保留核心依赖）并锁定当前 `DisplayVersion` 暂停功能更新（Feature Updates），同时继续接收每月质量与安全更新。

</details>

<details>
<summary><strong>Q3：为什么仓库里没有直接提交 `WindsysTool` 整包、Chrome 或旧版便携工具箱？</strong></summary>

GitHub 对单文件设有 `100 MB` 硬上限（`WindsysTool_Custom_X64_Pack.7z` 约 `237 MB`、`Chrome_Standalone_X64_Pack.7z` 约 `159 MB`）。因此：
- Git 源码树仅跟踪体积小且必需的基础资产（`runtime/` 第三方轻量组件约 `7.19 MB` + `assets/` 下约 `5.84 MB` 的 `Notepad_Open`、`UserDirChanger`、`Intel_RST_VMD_Legacy`、`DriveLetterNote.exe`、`DnsClear.bat`）；本仓自研 `WSHub.exe` / `WindsysTakeover.exe` 由源码构建，含微软版权文件的 `Win32Calc_X64_Pack.7z` 不入 Git 源码树；
- [`scripts/Pack-WindsysToolsPlus.ps1`](scripts/Pack-WindsysToolsPlus.ps1) 会将无法自动在线获取的离线工具、防抓取组件、Legacy 工具包以及 `DirectX 9` / `Win32Calc` 统一打包为 **`WindsysTools+`** `.zip` 补充包（默认包含全部 24 项本地离线工具，也可加 `-OfflineOnly` 仅打包 `esd_legacy` / `scrapeOnly: true` 条目）；解压到核心包根目录即可直接补全。

</details>

<details>
<summary><strong>Q4：为什么默认不禁用 Windows Defender、不关闭 Windows Update、不禁用 `defragsvc`？</strong></summary>

为了在日常主力机与最新 Win11 更新周期中保持长期稳定：Defender 保护基础安全，禁用防火墙仅关闭配置档而保留 `mpssvc` 服务以免影响商店/网络功能，`defragsvc` / `ScheduledDefrag` 则是 SSD 定期执行 TRIM 的关键服务。你可以在 Studio 中按需调整大多数安全与隐私开关，但高危破坏项在规则层被永久禁用。

</details>

<details>
<summary><strong>Q5：编译构建过程中 `wimlib` 报内存错误怎么办？</strong></summary>

请保持 `output.threads: auto`。构建引擎会实时检测可用物理内存并自动限制并发线程；若仍异常退出，引擎会自动降级 `--threads=2` 重试，最终失败时自动回退原生 `DISM /Compress:recovery`。

</details>

---

## 🛡️ 安全边界与使用须知

- ✅ 零遥测、零广告、零推广捆绑；网络请求仅在您主动检查或下载上游更新时发起
- ❌ 本项目为非盈利开源工具，不推荐完全没有重装系统经验的用户盲目修改底层策略；装机前请务必备份重要数据

更多安全与贡献规范请参阅 [SECURITY.md](SECURITY.md) 与 [CONTRIBUTING.md](CONTRIBUTING.md)。

---

## 💬 社区交流

欢迎加入 **ReWindsys Project** QQ 交流群（群号：`241179167`）一起交流定制思路、反馈兼容性问题与分享预设；涉及具体 Bug 或功能建议也欢迎提交至 [GitHub Issues](https://github.com/ReWindsys/Windsys4U/issues)。

<div align="center">
  <img src="docs/images/qq-group.jpg" width="240" alt="ReWindsys Project QQ 交流群二维码" />
  <br />
  <sub>ReWindsys Project · QQ 群号：<code>241179167</code></sub>
</div>

---

## 🙏 致谢与开源协议

特别致敬：
- **[Whatk](https://github.com/whatk233)** 与 **[Windsys Project](https://windsys.org/)（2015–2024）**：感谢你用八年青春与热爱，为中文 Windows 社区带来克制、干净、充满巧思的作品，以及 **WTDR** 与开源的 **TIS**。愿你在新的旅程中一切顺利，后期有缘再会！
- **上游社区与工具作者**：[WTDR-Docs](https://github.com/whatk233/WTDR-Docs) · [TIS](https://github.com/whatk233/tis) · [wimlib](https://wimlib.net/) · [7-Zip](https://github.com/ip7z/7zip) · [abbodi1406/vcredist](https://github.com/abbodi1406/vcredist) · [OpenHashTab](https://github.com/namazso/OpenHashTab) · [ImageGlass](https://github.com/d2phap/ImageGlass) · [UUP dump](https://uupdump.net/) · [Tauri](https://tauri.app/) · [Radix UI](https://www.radix-ui.com/) · [Lucide](https://lucide.dev/)

本项目原创代码采用 [MIT License](LICENSE) 开源协议；`runtime/` 内随附的轻量第三方组件及动态下载软件的许可说明请参阅 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

---

<div align="center">
  <sub>Made with ❤️ as a tribute to <strong>Windsys Project (2015–2024)</strong> &amp; <strong>Whatk</strong> · 由社区驱动</sub>
</div>
