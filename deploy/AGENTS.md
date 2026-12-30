# AGENTS.md — `deploy/` 开发约定

1. **编码与零 VBS**：所有 `.ps1` 必须保存为 **UTF-8 with BOM**；严禁引入任何 `.vbs` / `wscript` / `cscript` 依赖。
2. **容错原则**：`Apply-DeployOpt.ps1` 与 `Apply-DesktopOpt.ps1` 运行在真实装机现场，顶部必须保持 `$ErrorActionPreference = 'Continue'`，单个注册表键或可选工具失败只写日志，不得中断 WTDR 部署流程。
3. **系统级与用户级分离**：
   - `HKLM`、`Registry::HKEY_USERS\.DEFAULT`、服务与计划任务写在 `Apply-DeployOpt.ps1`；
   - `HKCU`、电源计划切换、Shell 刷新与用户级 Edge 卸载处理写在 `Apply-DesktopOpt.ps1`。
4. **不可违反的安全约束**：
   - 绝不禁用 `defragsvc` / `ScheduledDefrag`（保护 SSD TRIM），绝不修改 `BootExecute`；
   - 禁用防火墙配置档时必须保证 `mpssvc` 服务启动类型为 `Automatic` 且运行中；
   - 可选卸载 Edge 本体时必须带上 `--msedge` 并结束残留进程，严格排除路径包含 `EdgeWebView` 的安装器，确保 `EdgeWebView2` 完好并输出校验日志；
   - 欧盟 DMA 逻辑仅写入 `DeviceRegion` / `Geo` 注册表，绝不修改 `IntegratedServicesRegionPolicySet.json`；
   - 不支持硬件水印必须写入 `UnsupportedHardwareNotificationCache\SV2 = 0`（`.DEFAULT` 与 `HKCU` 双写）。
5. **共享库与配置契约同步**：跨部署与桌面脚本复用的逻辑（含 `EdgeWebView2` 校验与欧盟 DMA `GeoID` 映射）统一维护在 `Common-OptLib.ps1`（`MODERNOPT_DEPLOY_SCRIPTS` 白名单会自动注入）；新增配置字段时，需同步更新 `catalog/tweaks-catalog.yaml`、`crates/windsys-core/src/template.rs`、`profiles/*.yaml` 与 `apps/windsys-studio/` 界面。
