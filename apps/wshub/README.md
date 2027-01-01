# WSHub

**Windsys For You** 子项目：基于 **Tauri v2**（Rust + 原生 WebView2，兼容 Windows 10 / 11，不强依赖预装 WebView2 Runtime）忠实复刻的 `WSHub.exe`（约 **4.04 MB**，MSVC 静态 Release 无需 `WebView2Loader.dll`，本地 MinGW GNU 产物随附 `157 KB` `WebView2Loader.dll`；较原版 140 MB Electron 缩小 **35×**），彻底移除全部 `.vbs` / `node-regedit` / `slmgr.vbs` 依赖、反倒卖弹窗与隐藏彩蛋。

## 双窗口模式
- **关于系统**（无参启动，`900×500` 无边框）：使用 Tauri WebView2 复刻原版蓝色标题栏、Fluent Bloom 主视觉卡（系统版本、`Windsys.ini` 版本号、相对安装时间悬停详情、激活状态、可选项目链接）与右侧 7 项硬件/环境行（CPU、可用内存、显卡/显存、主机名、用户名、虚拟机、引导方式）。在未预装 WebView2 Runtime 的系统上（如精简 Windows 10 或卸载 Edge 后的镜像），自动平滑降级为纯原生 **Win32 + GDI** 系统信息视图（`native_about.rs`）。
- **部署监控**（`-deploying` / `--deploying`，`800×400` 无边框）：改用纯原生 **Win32 + GDI+** 双缓冲渲染并启用 Per-Monitor V2 DPI 感知与纯黑无边框衬底（防止高分屏白边，同时规避系统部署期 WebView2 COM `0x80080005` 启动失败），呈现 3 步部署时间线、轮询 `HKCU\SOFTWARE\WTDR`（`HeyWP` / `Message` / `WPMessage` / `Progress`）、实时 CPU/内存占用与已用时长。
- **CLI 诊断**：`WSHub.exe --version` 与 `WSHub.exe --info`（输出完整系统信息 JSON）。

## 构建与同步
```powershell
npm install
npm run build
npx tauri build --no-bundle
Copy-Item src-tauri\target\release\wshub.exe ..\..\runtime\wshub\WSHub.exe -Force
if (Test-Path src-tauri\target\release\WebView2Loader.dll) {
    # 仅 MinGW GNU 工具链需要随附 WebView2Loader.dll；MSVC 静态构建无需该 DLL
    Copy-Item src-tauri\target\release\WebView2Loader.dll ..\..\runtime\wshub\WebView2Loader.dll -Force
} elseif (Test-Path ..\..\runtime\wshub\WebView2Loader.dll) {
    Remove-Item ..\..\runtime\wshub\WebView2Loader.dll -Force
}
```

## License
MIT
