# profiles/ — 声明式构建预设

本目录存放 `Build.ps1` 与 `Windsys Studio` 直接读写的镜像构建预设文件（YAML 格式）。

## 内置预设（只读模板，永久不变）

| 文件 | 适用场景 | 核心差异 |
| :--- | :--- | :--- |
| `pro-standard.yaml` | 日常主力 / 游戏 / 开发（默认 `code: Standard`） | 保留应用商店、照片、画图、记事本、Xbox Game Bar（推荐双 CCD X3D 保留）等 31 项 UWP；默认开启 WSHub；默认关闭类 LTSC 功能更新锁定、欧盟区域与 OutDate |
| `pro-ltsc-like.yaml` | 追求长期稳定精简的办公/生产力环境（默认 `code: LTSC`） | 仅保留安全中心、Winget、终端、截图与 11 项扩展/依赖共 15 项核心 UWP；默认开启 WSHub 与类 LTSC 版本锁定（自动探测源镜像 `DisplayVersion`） |

## 自定义分支机制（Copy-on-Write）
- 内置预设 `pro-standard.yaml` 与 `pro-ltsc-like.yaml` 在 `Windsys Studio` 和 `windsys-core` 中均受只读保护，不可原地覆盖、重命名或删除。
- 当你在内置预设上作出修改并保存（`Ctrl+S`、点击「保存为新分支」或直接启动构建）时，系统会自动创建分支 `<base>-<YYMMDD>.yaml`（同名已存在则递增 `-2`、`-3`），并在首行写入 `# Windsys-Base-Profile: <base>` 记录来源血缘。
- 你也可以通过侧边栏菜单「另存为新分支…」、「重命名分支…」或「删除此分支」管理自定义分支；`.gitignore` 默认仅跟踪内置预设，自定义分支保留在本地不污染仓库。

## 模板变量
- `${os}`：系统主版本（`Win10` / `Win11`，由源镜像自动探测）
- `${osShort}`：系统短代号（`W10` / `W11`）
- `${code}`：取 `meta.code`
- `${buildver}`：源镜像版本（如 `26200.0000`）
- `${edition}`：源镜像版本 ID（如 `Professional`）
- `${editionShort}`：源镜像版本短名（如 `Pro`）
- `${arch}`：架构（`X64` / `ARM64`）
- `${date(YYMMDD)}`：构建日期（也支持 `YYYY` / `DD` 等常见格式）

自定义分支名称仅允许字母、数字、点、下划线和连字符（`^[A-Za-z0-9._-]+\.yaml$`）。
