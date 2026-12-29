# catalog/ — 单一数据源 YAML 元数据目录

`catalog/` 为构建引擎、`Update-Packs.ps1` 与 `Windsys Studio` 桌面端共用的元数据单一数据源（Single Source of Truth）。

## 文件清单

| 文件 | 内容说明 |
| :--- | :--- |
| `appx-catalog.yaml` | 预装 UWP 应用清单（按 `recommended_keep` / `system_inbox` / `bloat_and_ai` 分组），定义 `defaultKeepStandard` / `defaultKeepLtsc` |
| `options-help.yaml` | 非常见与底层选项的结构化中文说明（`title` / `what` / `recommended` / `notes`），驱动 `Windsys Studio` 的 `?` 详情浮层 |
| `tweaks-catalog.yaml` | 可配置调优/安全开关元数据，以及 `forcedDisabledTisKeys` 强制禁用危险规则列表 |
| `packs-catalog.yaml` | 核心 `WTDR.Pack` 软件包清单、下载来源（GitHub Release / 直链 / 本地迁移）、安装时机与模式（如 VC++ `modern_only` / `full_aio`） |
| `toolbox-catalog.yaml` | `WindsysTool` 工具箱清单（支持自动更新、内置脚本、轻量本地运行库 `local_runtime`、旧归档与 `WindsysTools+` 离线补充包回退，以及用户导入项 `user_imported`） |
