# runtime/ — 随仓库附带的轻量核心运行组件

本目录是 Git 跟踪的运行时**单一真源**（总计约 **11.86 MB**，最大单文件 `4.00 MB`，均远低于 GitHub 100 MB 单文件限制），许可说明详见根目录 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)。

## 目录清单与目标镜像注入位置

| 子目录 | 文件 | 目标系统路径 | 用途 |
| :--- | :--- | :--- | :--- |
| `wtdr/` | `WTDR.exe`、`WTDR.Pack.exe`、`Wallpaper.jpg` | `C:\Windsys_Setup\WTDR\` | 核心部署调度器、软件包应用器与默认壁纸 |
| `tis/` | `tis.exe` | `C:\Windsys_Setup\tis\` | 注册表调优应用器（读取渲染后的 `config.ini`） |
| `other/` | `Deploying_Helper.exe` | `C:\Windsys_Setup\Other\` | 部署辅助组件（原闭源 `OutDate.exe` 已移除并由开源 `deploy/Show-OutDateWarning.ps1` 替代） |
| `privacy/` | `OOSU10.exe`（v1.9.1435.396）、`ooshutup10.cfg` | `C:\Windsys_Setup\Privacy\` | 可选隐私工具（默认关闭 `runOOSU10: false`） |
| `reg/` | `7zip_ext.reg` | 由 `Update-Packs.ps1` 打入 `7Zip-*_Pack.7z` | 7-Zip 右键与关联配置 |
| `wshub/` | `WSHub.exe`（4.00 MB；仅 MinGW GNU 构建随附 157 KB `WebView2Loader.dll`，MSVC 静态 Release 无需） | `C:\Program Files\WSHub\` | 本仓库 `apps/wshub/` 构建的 Tauri v2 忠实复刻版（默认关闭） |
