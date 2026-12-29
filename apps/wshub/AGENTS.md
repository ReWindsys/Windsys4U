# AGENTS.md — `apps/wshub/` 开发约定

修改 `WSHub` 前请同时遵循 [apps/AGENTS.md](../AGENTS.md) 与根目录 [AGENTS.md](../../AGENTS.md)。

1. **视觉与功能忠实度**：
   - 保持原版双窗口尺寸与无边框风格（`900×500` `关于系统`、`800×400` `-deploying`），右侧 7 项硬件行须在无滚动条、无裁切前提下完整显示；
   - 不要重新引入原版的 10 秒倒计时提示、隐藏彩蛋或冗余宣传文字。
2. **零 VBS 与部署期原生渲染**：
   - 严禁调用 `slmgr.vbs`、`cscript`、`wscript` 或任何 `.vbs`；激活状态、显卡与虚拟机探测统一使用 PowerShell CIM / 注册表；
   - `-deploying` / `--deploying` 部署监控窗口必须保持纯原生 Win32 + GDI+ 双缓冲渲染，不得回退依赖部署期 WebView2 COM（会触发 `0x80080005` 黑屏）；桌面「关于系统」窗口初始化 WebView2 前将 `WEBVIEW2_USER_DATA_FOLDER` 指向 `%TEMP%\WSHub_WebView2`（回退 `C:\Windows\Temp\WSHub_WebView2`）。
3. **版本独立**：`WSHub` 维护自身独立版本号，不纳入 `scripts/Set-AppVersion.ps1`。
4. **硬件探测健壮性（`sysinfo.rs`）**：
   - `read_windsys_ini` 必须用 `fs::read` + `from_utf8_lossy`，避免异常编码导致静默失败；
   - `reg_read_string` 必须同时支持 `REG_SZ` 与 `REG_EXPAND_SZ`；
   - 显卡枚举须过滤虚拟/间接显示适配器（`Virtual Desktop Monitor` 等），按“物理显卡优先 -> 显存降序”选出主显卡。
5. **部署状态文案**：切换 `HeyWP` 时必须写成 `(dm.heyWp && dm.wpMessage) ? dm.wpMessage : dm.message`，防止空 `wpMessage` 清空当前进度文字。
6. **发布与核验闭环**：每次修改并完成 `npx tauri build --no-bundle` 后，必须将 `wshub.exe`（重命名为 `WSHub.exe`，MinGW GNU 工具链需同时复制 `WebView2Loader.dll`；MSVC 静态构建无需该 DLL）同步复制到 `../../runtime/wshub/`，运行 `WSHub.exe --info` 校验 JSON，并对双模式实机窗口截图进行目视审查，最后确保 `tests/Test-Workflow.ps1` 的 `WSHub --info` 冒烟与体积校验通过。
