# AGENTS.md — `assets/` 开发约定

1. **禁止提交大体积或版权受限资产**：仅保留当前约 `5.84 MB` 的必需 ESD 提取基础资产受 Git 跟踪；严禁将 `Win32Calc_X64_Pack.7z`、`DirectX 9`、浏览器离线包、`WindsysTool_Custom_X64_Pack.7z` 等大体积或版权受限归档加入 Git。
2. **零 `.vbs` 红线**：任何进入 `assets/packs/`、`assets/toolbox-legacy/`、`assets/toolbox-cache/` 或 `assets/toolbox-custom/` 的脚本或包内文件不得包含 `.vbs`。
3. **黑名单治理**：严禁重新放置已拉黑/弹窗/推广/高风险或失效的旧版便携工具（以 `catalog/toolbox-catalog.yaml` 与 `tests/Test-Workflow.ps1` 审计为准）。
4. **测试隔离**：自动化测试严禁直接向真实 `assets/packs/` 或 `assets/toolbox-custom/` 写入临时测试文件，必须在临时工作区目录（如 `work/_ws_cli_imp_<PID>/`）内执行并在 `finally` 中清理。
5. **发布剥离**：`.github/workflows/release.yml` 会在打包核心 ZIP 前自动移除所有 `AGENTS.md`，不会将其带入最终用户发行包。
