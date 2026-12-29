# apps/ — 独立嵌套开源桌面应用

本目录托管两个可单独开发、构建、发版与拆分开源的 **Tauri v2**（Rust + Windows 11 原生 Evergreen WebView2）桌面子项目：

| 子项目 | 说明 | 输出产物 |
| :--- | :--- | :--- |
| [windsys-studio/](windsys-studio/) | 现代化桌面配置器（进程内嵌入 `windsys-core` Rust 引擎） | Release 分发时置于根目录 `Windsys Studio.exe`（约 7.3 MB；MSVC 静态 Release 无需 `WebView2Loader.dll`，本地 MinGW GNU 产物随附该 DLL） |
| [wshub/](wshub/) | 忠实复刻原版界面的轻量部署监控（原生 Win32 + GDI+）与「关于系统」助手（替代 140 MB Electron 版） | `WSHub.exe`（约 4.04 MB，同步至 `runtime/wshub/`；MSVC 静态构建无需 `WebView2Loader.dll`，本地 MinGW GNU 产物附带） |

## 共享工具链要求
- Node.js 22 LTS + npm
- Rust `stable`（支持 `x86_64-pc-windows-msvc` 与 `x86_64-pc-windows-gnu` MinGW-w64 UCRT）
- Windows 11 系统自带 Evergreen WebView2 Runtime（无需打包 Chromium）
