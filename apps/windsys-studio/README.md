# Windsys Studio

面向 **Windsys For You** 的现代化 **Tauri v2**（Rust + React 19 + Tailwind CSS v4 + Radix UI + Lucide）原生桌面配置器，进程内直接嵌入 `windsys-core` 引擎，可独立开发、构建与开源发布（MIT License）。设计归档见根目录 `docs/design/`。

## 核心架构（6 步构建流水线 + 2 个全局工具视图）
- **应用外壳**：主题同步 Windows 11 原生标题栏（100% 保留 Snap 分屏）、可折叠左侧流水线导航栏（`248px` / `60px`）、单行工作区顶栏、可折叠右侧详情检查器（`320px`，`< 1120px` 自动降级覆层抽屉）、步骤引导底栏与 `26px` 全局状态栏。
- **构建流水线**：
  1. **1. 源镜像与方案起点**：免管理员 / 免挂载拖拽或选择 `.iso` / `.wim` / `.esd` / 盘符 `G:`，支持读取历史 `.profile.yaml` 与源镜像内嵌配置快照 `Windsys_Profile.yaml`
  2. **2. 镜像与部署**：二级分段页签（`元信息与多卷` / `部署视觉与交互` / `输出格式与驱动`），支持自适应 `wimlib` 压缩线程（`auto` / 预设 / 自定义）与 `Show-OutDateWarning.ps1` 实时预览
  3. **3. 系统特性与调优**：二级分段页签（`现代特性与硬件绕过` / `欧盟 / EEA 区域` / `安全、隐私与调优` 主从列表 + 详情检查器 + 右键菜单）
  4. **4. 预装 UWP 应用**：全高主从数据表格（反向差集勾选 = 保留、新发现置顶、历史折叠、预设下拉、行右键菜单、详情检查器）
  5. **5. 软件与工具箱**：二级分段页签（`预装软件与运行库` / `WindsysTool 工具箱`），并发软件更新中心（支持即时中止与勾选同步）、本地手动替换、合并「导入可执行文件」与「导入自定义 WTDR.Pack」入口、按部署期/桌面期分组的拖拽与上下调序、缺失 `WindsysTools+` 检测与离线工具置灰锁定、定位本地 `.7z` 与一键离线重打包
  6. **6. 核验与构建**：实时 Pre-flight 核验清单（含 `WindsysTools+` 非阻塞提示）、双轨配置快照开关（旁路 `.profile.yaml` + 镜像内 `Windsys_Profile.yaml`）、静默 UAC 命名管道构建（实时进度条 / ETA / 中止）与右侧摘要/YAML/CLI 预览（底层 `windsys-cli.exe build --dry-run` / `Build.ps1 -DryRun` 仅保留给命令行/CI 回归）
- **全局工具**：
  - **任务与日志**：会话任务历史列表 + 全屏流式终端（级别筛选、搜索、中止运行中任务、自动滚底、复制/清空）+ 状态栏临时底部抽屉（`Ctrl+J`）
  - **环境与设置**：工作区根目录切换与记忆、工具链健康检查（含 `WindsysTools+` 离线补充包状态与一键跳转）、主题（跟随系统/深色/浅色同步标题栏）、系统通知、自动代理检测（自动检测 / 手动指定 / 直连 + 实时诊断与端口快捷填入）与双轨快照偏好

## 快捷键
- `Ctrl+S` / `Ctrl+Shift+S`：保存 / 另存为新配置
- `Ctrl+1` ~ `Ctrl+6`：跳转流水线步骤
- `Ctrl+B` / `Ctrl+I` / `Ctrl+J`：切换左侧栏 / 右侧详情检查器 / 临时日志抽屉
- `Ctrl+F`：聚焦当前列表或日志搜索框；列表内 `↑`/`↓` 切换行、`Space` 切换勾选

## 开发与构建
```powershell
npm install
npm run tauri dev           # 开发调试

npm run build               # tsc --noEmit && vite build
npx tauri build --no-bundle # 编译嵌入式发布版（输出至 src-tauri/target/release/）
```
本应用与 `windsys-core`、`windsys-cli` 通过 `scripts/Set-AppVersion.ps1` 保持 SemVer 同步（独立于 GitHub Release CalVer 标签、`WSHub` 与无版本号的 `WindsysTakeover`）。使用本地 MinGW GNU 工具链分发独立可执行文件时请同时携带同目录下的 `WebView2Loader.dll`；MSVC 静态构建（含 `.github/workflows/release.yml`）静态链接 CRT 与 `WebView2LoaderStatic.lib`，无需额外 `WebView2Loader.dll`，Release 工作流会自动将 `Windsys Studio.exe` 与 `windsys-cli.exe` 置于压缩包根目录（`WSHub.exe` 置于 `runtime/wshub/`），实现解压即用。

## License
MIT
