# AGENTS.md — `apps/` 共享开发约定

1. **Tauri v2 Release 嵌入铁律**：每个子项目的 `src-tauri/Cargo.toml` 必须声明：
   ```toml
   [features]
   default = ["custom-protocol"]
   custom-protocol = ["tauri/custom-protocol"]
   ```
   并使用 `npx tauri build --no-bundle` 构建，确保发布版加载嵌入式 `dist/` 而非尝试连接 `http://localhost:1420` / `1421`。
2. **`WebView2Loader.dll` 依赖差异**：MSVC 静态构建（含 GitHub Release，配置见 `.cargo/config.toml`）静态链接 `WebView2LoaderStatic.lib`，无需 `WebView2Loader.dll`；本地 MinGW GNU 工具链产物动态依赖该 DLL，分发或复制时必须同时携带同目录下的 `WebView2Loader.dll`（157 KB）。
3. **Modern Web Guidance 强制规范**：修改任一子项目的 HTML/CSS/TS 前端界面前，必须先按 `modern-web-guidance` 技能检索对应指南，使用原生 `<dialog>`、`popover="hint"` + CSS Anchor Positioning、`@layer`、`light-dark()` 与合理降级方案。
4. **安全与离线**：保持严格 CSP，禁止引入外部 CDN、遥测 SDK、或将凭据硬编码进前端/后端；每次改动后必须执行 `tsc --noEmit`、`cargo check`、实机窗口截图并目视检查。
5. **MinGW GNU 链接提示**：在 MinGW-w64 GNU 工具链下链接时若出现 `.rsrc merge failure: multiple non-default manifests` 警告，属于无害提示（源自 MinGW 内置 `default-manifest.o` 与 Tauri manifest 并存），不影响运行与 MSVC CI，不在仓库 `build.rs` 中做侵入式规避。
