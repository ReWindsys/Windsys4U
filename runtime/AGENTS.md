# AGENTS.md — `runtime/` 开发约定

1. **GitHub 体积控制**：每个文件必须远低于 GitHub 100 MB 上限（目标 < 5 MB/文件）。不要将新版 72 MB 自包含 `OOSU10.exe` 覆盖进 `runtime/privacy/`（保持 1.82 MB 轻量签名版）。
2. **WSHub 同步规则**：更新 `apps/wshub/` 后，必须同步复制 `wshub.exe`（重命名为 `WSHub.exe`）到 `runtime/wshub/`；MinGW GNU 构建需同时复制同目录 `WebView2Loader.dll`，MSVC 静态构建无需该 DLL（可删除旧的 GNU DLL）。`tests/Test-Workflow.ps1` 会通过 PE 导入表探测校验 `wshubBuilt` 并验证 `WSHub.exe --info` 正常输出。
3. **禁止空占位残留**：目录非空时不要保留多余的 `.gitkeep`；不要重建已废弃的 `assets\core\` 重复副本。
4. **合规要求**：新增或替换任何第三方二进制时，必须同步更新根目录 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)，不得放入无合法分发依据或未签名可疑程序。
