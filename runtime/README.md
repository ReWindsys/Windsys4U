# runtime/ — 随仓库附带的轻量运行组件目录

本目录保存随 Git 跟踪的第三方轻量运行组件（合计约 **7.19 MB**，最大单文件 `1.86 MB`，均远低于 GitHub 100 MB 单文件限制），以及由本仓库源码编译生成的运行时暂存目录；许可说明详见根目录 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)。

## 目录清单与目标镜像注入位置

| 子目录 | 文件 | Git 跟踪 | 目标系统路径 | 用途 |
| :--- | :--- | :--- | :--- | :--- |
| `wtdr/` | `WTDR.exe`、`WTDR.Pack.exe`、`Wallpaper.jpg` | 是（第三方） | `C:\Windsys_Setup\WTDR\` | 核心部署调度器、软件包应用器与默认壁纸 |
| `wtdr/` | `WindsysTakeover.exe` | **否（源码构建）** | `C:\Windsys_Setup\WTDR\` | 由 `crates/windsys-deploy/` 编译的原生 Win32 GUI 接管守护启动器（无版本号） |
| `other/` | `Deploying_Helper.exe` | 是（第三方） | `C:\Windsys_Setup\Other\` | 部署辅助组件（原闭源 `OutDate.exe` 已移除并由开源 `deploy/Show-OutDateWarning.ps1` 替代） |
| `privacy/` | `OOSU10.exe`（v1.9.1435.396）、`ooshutup10.cfg` | 是（第三方） | `C:\Windsys_Setup\Privacy\` | 可选隐私工具（默认关闭 `runOOSU10: false`） |
| `reg/` | `7zip_ext.reg` | 是 | 由 `Update-Packs.ps1` 打入 `7Zip-*_Pack.7z` | 7-Zip 右键与关联配置 |
| `wshub/` | `WSHub.exe`（及本地 GNU 构建所需的 `WebView2Loader.dll`） | **否（源码构建）** | `C:\Program Files\WSHub\` | 由 `apps/wshub/` 编译的 Tauri v2 忠实复刻版（MSVC 静态 Release 无需 `WebView2Loader.dll`） |

> 原 `runtime/tis/tis.exe` 已于 Phase 3 M3 彻底退役移除，所有优化规则均已原生迁入 `crates/windsys-core/src/offline_reg.rs` 与 `deploy/*.ps1`。

本地工作区可通过一键脚本编译并暂存所有自研运行时产物：

```powershell
.\scripts\Build-RuntimeBinaries.ps1
```

启用 `deployUi.wtdrTakeover` 时，离线 `HKLM\SYSTEM\Setup\CmdLine` 指向 `crates/windsys-deploy` 编译的 `WindsysTakeover.exe`（无对外版本号，不随 Studio/CLI 滚动版本号）。它在 Windows 10 至 Windows 11 26H2+ 上无黑框拉起 `WTDR.exe -Deploy`，并通过事件监听处理部署完成后的卡死挂起，运行日志写入 `C:\Windows\Temp\WindsysTakeover.log`。
