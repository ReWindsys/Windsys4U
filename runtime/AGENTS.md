# AGENTS.md — `runtime/` 开发约定

1. **GitHub 体积控制**：每个受跟踪文件必须远低于 GitHub 100 MB 上限（目标 < 5 MB/文件）。不要将新版 72 MB 自包含 `OOSU10.exe` 覆盖进 `runtime/privacy/`（保持 1.82 MB 轻量签名版）。
2. **本仓自编译产物不入 Git**：`runtime/wshub/WSHub.exe`、`runtime/wshub/WebView2Loader.dll` 与 `runtime/wtdr/WindsysTakeover.exe` 均已在 `.gitignore` 中排除，禁止强行 `git add -f`。更新 `apps/wshub/` 或 `crates/windsys-deploy/` 后，本地可通过 `.\scripts\Build-RuntimeBinaries.ps1` 重新编译暂存（MinGW GNU 构建会自动附带 `WebView2Loader.dll`，MSVC 静态构建自动清理旧 DLL）；CI 与 Release 会始终从当前源码现编现测。
3. **禁止空占位残留与退役组件回流**：目录非空时不要保留多余的 `.gitkeep`；`runtime/wshub/` 由 `README.md` 保持目录存在；不要重建已废弃的 `assets\core\` 或已退役的 `runtime\tis\`。
4. **合规要求**：新增或替换任何第三方二进制时，必须同步更新根目录 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)，不得放入无合法分发依据或未签名可疑程序。
