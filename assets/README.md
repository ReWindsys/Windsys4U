# assets/ — 基础预置资产与本地离线工具目录

本目录存放构建阶段按需打包进目标镜像的基础驱动、预置软件包与工具箱资源。出于 GitHub 100 MB 单文件限制与版权合规考虑，Git 源码树仅跟踪约 **5.84 MB** 的必需基础资产；其余大体积、动态更新或含微软版权文件的离线资产由本地下载缓存或 `WindsysTools+.zip` 补充包提供。

## 子目录说明

| 子目录 | Git 跟踪 | 用途 |
| :--- | :--- | :--- |
| `drivers/` | **是**（`Intel_RST_VMD_Legacy/`） | 默认注入 `boot.wim` / `install.wim` 的基础存储控制器驱动 |
| `packs/` | **仅基础包**（`Notepad_Open_Pack.7z`、`UserDirChanger_Pack.7z`） | 预装核心与自定义 `WTDR.Pack` 软件包；其余运行库/应用包由 `Update-Packs.ps1`、`WindsysTools+.zip` 或本地导入填充并被 Git 忽略 |
| `toolbox-legacy/` | **仅轻量项**（`DriveLetterNote.exe`、`DnsClear.bat`） | 无法自动在线获取的经典便携工具目录；完整离线集合通过 `WindsysTools+.zip` 覆盖补充 |
| `toolbox-cache/` | **否**（Git 忽略） | `Update-Packs.ps1` / 更新中心拉取并缓存的在线工具箱解包目录与 `.versions.json` |
| `toolbox-custom/` | **否**（Git 忽略） | 用户通过三合一导入器添加的本地便携/手动工具及 `toolbox-user.json` 叠加清单 |

## `WindsysTools+.zip` 覆盖契约

- 离线补充包 `WindsysTools+.zip`（由 `scripts/Pack-WindsysToolsPlus.ps1` 生成，无版本号、可跨版本复用）与仓库根目录层级完全一致。
- 解压至工作流根目录即可直接补全 `assets/packs/` 与 `assets/toolbox-legacy/` 下的离线资产，无需手动调整子目录。
