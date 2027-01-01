# deploy/ — 目标系统部署与桌面优化脚本

本目录中的脚本会在构建阶段被完整复制至目标镜像 `C:\Windsys_Setup\ModernOpt\`，由 `WTDR.exe` 在系统部署与首次进入桌面阶段透明调用（替代旧版闭源优化程序与 VBScript）。

## 文件清单与执行时机

| 文件 | 执行时机 / 权限 | 职责 |
| :--- | :--- | :--- |
| `Common-OptLib.ps1` | 被 `Apply-DeployOpt.ps1` 与 `Apply-DesktopOpt.ps1` 点源引入 | 跨部署/桌面期复用的共享辅助库（注册表读写与空 `REG_SZ` 支持、30 国欧盟 DMA `GeoID` 映射、智能电源计划、`EdgeWebView2` 完好性校验与空白快捷方式图标生成） |
| `Apply-DeployOpt.ps1` | `[DeployOK]` / `[FirstLogon]` / `[OSUpdate]`（`SYSTEM` 或提权；`FirstLogon` 含跨进程互斥锁 `Global\WindsysModernOptFirstLogon` 与 `WindsysModernOpt_FirstLogon.done` 完成标记） | 读取 `config.json`，应用 `BypassNRO`、BitLocker 自动加密禁用、不支持硬件水印（`.DEFAULT` `SV2=0`）、原生 `sudo`、三态欧盟 / Edge 卸载策略（`off` / `edge_only` / `eea`；`edge_only` 卸载后尝试移除临时 `DeviceRegion`）、防火墙配置档（保 `mpssvc`）、SmartScreen（仅写 Explorer/Edge 开关，不写 `Windows\System\EnableSmartScreen` 组策略锁定）、遥测与安全计划任务、Copilot/Recall/Widgets 策略（含 Win10 `Windows Feeds\EnableFeeds=0`）、禁用程序兼容性助手弹出提示（`AppCompat\DisablePCA=1`，保持 `PcaSvc` 服务运行）、KB5028723 弹窗抑制、类 LTSC `TargetReleaseVersion`（按 `CurrentBuildNumber` 动态写入 `Windows 10` 或 `Windows 11`）、可选 `OOSU10++`；绝不修改 Windows Defender |
| `Apply-DesktopOpt.ps1` | `[FirstDesktop]` / `[OSUpdate]`（当前登录用户） | 若检测到 `WindsysModernOpt_FirstLogon.done` 缺失且当前为提权令牌，先执行幂等的 `Apply-DeployOpt.ps1 -Phase FirstLogon` 兜底（覆盖 `Admin` 卷跳过 `WTDR -FirstLogon` 的场景）；随后执行智能电源计划（S3 台式机启卓越性能，S0ix/电池/AMD 双 CCD X3D 保持平衡）、当前用户硬件水印 `SV2=0`、禁用开机延迟、关闭广告与反馈弹窗、资源管理器/任务栏/Win10 `Feeds\ShellFeedsTaskbarViewMode=2`/经典右键菜单、欧盟区域复写（如实记录 UCPD 拦截与当前值）、可选安全卸载 Edge（严格保留 `EdgeWebView2`）、自定义桌面壁纸（关闭 Spotlight 并于 Explorer 重启前后调用 `SystemParametersInfoW`）与非锁定锁屏壁纸（关闭 `RotatingLockScreen` 并在用户会话调用 WinRT `LockScreen::SetImageFileAsync`，不写 `PersonalizationCSP`），以及等待桌面壳就绪后的单次安全 Explorer 重启（含低权限计划任务回退与图标缓存刷新） |
| `Show-OutDateWarning.ps1` | `[ReadyDeploy]` / Studio 实时预览 | 零依赖开源 `System.Windows.Forms` 镜像时效提醒窗（替代旧闭源 `OutDate.exe`），支持按构建后天数或指定日期触发及自定义标题/正文/链接/倒计时 |
| `Create-Win32CalcShortcut.ps1` | 由 `Win32Calc_X64_Pack.7z` 内 `.cmd` 调用 | 纯 PowerShell 为经典 `win32calc.exe` 创建开始菜单快捷方式（替代原 `.vbs`） |
| `SuperfetchSet.ps1` | 工具箱内置脚本（按需手动运行，自动提权） | 纯 PowerShell 开关 `SysMain`（Superfetch）预读服务（替代原 `.bat` + `.vbs` 提权） |

## 排错日志与状态标记路径
- 部署期（`SYSTEM`）：`C:\Windows\Temp\WindsysModernOpt.log`
- `FirstLogon` 幂等完成标记：`C:\Windows\Temp\WindsysModernOpt_FirstLogon.done`
- 桌面期（当前用户）：`%TEMP%\WindsysModernOpt_Desktop.log`
