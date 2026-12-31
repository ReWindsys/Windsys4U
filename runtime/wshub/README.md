# runtime/wshub/

本目录用于在本地工作区与 Release 发布包中放置从 [`apps/wshub/`](../../apps/wshub/) 编译生成的 `WSHub.exe`（本地 MinGW GNU 构建还会附带 `WebView2Loader.dll`；CI/Release 的 MSVC 静态构建直接内嵌 `WebView2LoaderStatic.lib`，无需该 DLL）。

为避免仓库体积膨胀及源码与预编译二进制漂移，`WSHub.exe` 与 `WebView2Loader.dll` 不再纳入 Git 跟踪。如需在本地构建，请运行：

```powershell
.\scripts\Build-RuntimeBinaries.ps1
```
