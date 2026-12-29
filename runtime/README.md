# runtime/ — 随仓库附带的轻量核心运行组件

本目录是 Git 跟踪的运行时**单一真源**（总计约 **12.18 MB**，最大单文件 `4.04 MB`，均远低于 GitHub 100 MB 单文件限制），许可说明详见根目录 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)。

## 目录清单与目标镜像注入位置

| 子目录 | 文件 | 目标系统路径 | 用途 |
| :--- | :--- | :--- | :--- |
| `wtdr/` | `WTDR.exe`、`WTDR.Pack.exe`、`WindsysTakeover.exe`、`Wallpaper.jpg` | `C:\Windsys_Setup\WTDR\` | 核心部署调度器、软件包应用器、多版本重启守护启动器与默认壁纸 |
| `tis/` | `tis.exe` | `C:\Windsys_Setup\tis\` | 注册表调优应用器（读取渲染后的 `config.ini`） |
| `other/` | `Deploying_Helper.exe` | `C:\Windsys_Setup\Other\` | 部署辅助组件（原闭源 `OutDate.exe` 已移除并由开源 `deploy/Show-OutDateWarning.ps1` 替代） |
| `privacy/` | `OOSU10.exe`（v1.9.1435.396）、`ooshutup10.cfg` | `C:\Windsys_Setup\Privacy\` | 可选隐私工具（默认关闭 `runOOSU10: false`） |
| `reg/` | `7zip_ext.reg` | 由 `Update-Packs.ps1` 打入 `7Zip-*_Pack.7z` | 7-Zip 右键与关联配置 |
| `wshub/` | `WSHub.exe`（4.04 MB；仅 MinGW GNU 构建随附 157 KB `WebView2Loader.dll`，MSVC 静态 Release 无需） | `C:\Program Files\WSHub\` | 本仓库 `apps/wshub/` 构建的 Tauri v2 忠实复刻版（部署期原生 Win32 + GDI+，默认开启） |

启用 `deployUi.wtdrTakeover` 时，离线 `HKLM\SYSTEM\Setup\CmdLine` 指向 `crates/windsys-deploy` 编译的原生 Win32 GUI 守护启动器 `WindsysTakeover.exe`（无对外版本号，不随 Studio/CLI 滚动版本号）。它在 Windows 10 至 Windows 11 26H2+ 上无黑框拉起 `WTDR.exe -Deploy`，并通过事件监听处理部署完成后的卡死挂起：先交还 `winlogon.exe` 原生重启，必要时再刷新注册表并调用系统重启接口兜底，运行日志写入 `C:\Windows\Temp\WindsysTakeover.log`。
