# 02 · Design System 设计规范、组件清单与主题体系

本文档对应交付物 **5（Design System 设计规范）**、**6（基础组件清单）** 与 **7（主题和颜色体系）**。

---

## 1. Design System 核心规范

### 1.1 视觉原则：精工桌面（Precision Desktop）

1. **中性骨架优先**：90% 以上面积由四级中性表面构成，彻底移除网页式大面积蓝紫渐变背景与霓虹按钮。
2. **克制描边 + 色调层级结合**：结构大区（侧栏、检查器、状态栏）依靠表面色调差与单侧 `1px` 分隔线划分；仅可交互控件、弹窗、输入区使用完整边框，减少“套娃框”。
3. **单一强调色纪律**：主强调色**钴蓝（Cobalt Blue）**仅用于主操作按钮、当前活动指示线/勾选态、键盘焦点环与关键交互链接；语义色（绿/琥珀/红/蓝灰）仅表达状态或风险级别。
4. **桌面级信息密度**：以鼠标/键盘精确操作为主，采用紧凑桌面高度（`28/32/36px`），避免移动端式的大留白与臃肿圆角。

### 1.2 字体与排印体系

延续 Windows 11 原生渲染优势，零外部网络字体请求（离线可用、符合 CSP）：

- **界面字体栈 (`--font-sans`)**：`"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif`
- **等宽字体栈 (`--font-mono`)**：`"Cascadia Mono", Consolas, ui-monospace, monospace`
- **数值对齐**：所有版本号、Build 号、文件大小（MB）、耗时（ms）、计数徽章统一启用 `font-variant-numeric: tabular-nums`。

| 层级令牌 | 字号 | 字重 | 行高 | 适用场景 |
| :--- | :--- | :--- | :--- | :--- |
| `--text-page-title` | `15px` | `600` | `1.35` | 工作区顶栏当前步骤标题 |
| `--text-section` | `13px` | `600` | `1.4` | 表单分组标题、检查器标题、对话框标题 |
| `--text-body` | `13px` | `400` | `1.45` | 表格主文本、表单输入、设置项正文（商业桌面紧凑基准） |
| `--text-body-sm` | `12px` | `400` | `1.45` | 检查器科普段落、次要说明、侧栏步骤摘要 |
| `--text-caption` | `11px` | `500` | `1.3` | 语义徽章、表格表头、底部 `26px` 状态栏 |
| `--text-mono` | `12px` | `400` | `1.5` | 包 ID、命令行预览、YAML 预览、流式日志 |

### 1.3 间距、圆角与密度规范

采用 **`4px` 基础网格**（辅以 `2px` 微调）：

- **间距令牌**：`--space-1: 4px`、`--space-2: 8px`、`--space-3: 12px`、`--space-4: 16px`、`--space-5: 20px`、`--space-6: 24px`。
- **圆角令牌（偏克制桌面锐利感）**：
  - `--radius-xs: 4px`（勾选框、行内 `code` 标签、快捷键 `kbd`）
  - `--radius-sm: 6px`（按钮、输入框、下拉框、导航项、Tooltip）
  - `--radius-md: 8px`（分区容器、拖拽区、内联 Banner、Popover）
  - `--radius-lg: 12px`（模态对话框）
  - `--radius-pill: 999px`（状态圆点、紧凑徽章）
- **控件与行高密度**：
  - 小按钮 / 工具条图标按钮：`28px`（`h-7`）
  - 默认按钮 / 输入框 / 选择器 / 分段页签：`32px`（`h-8`）
  - 强调型主操作按钮（如步骤底栏“下一步”、第 6 步“UAC 提权构建”）：`34px`
  - 表格紧凑数据行：`36px`（含可选单行副文本时 `44px`）
  - 左侧栏步骤项：`46px`（双行：标题 + 1 行状态摘要）；折叠态 `38px` 居中图标

### 1.4 阴影与层级（Elevation）

深色主题**禁用大模糊亮光阴影**，主要依赖表面色阶差与 `1px` 细描边；浅色主题仅对悬浮层使用极克制的双层投影：

| 层级 | 用途 | 深色处理 | 浅色处理 |
| :--- | :--- | :--- | :--- |
| **L0 Canvas** | 主工作区底色 | `#0c0e12` | `#f5f6f8` |
| **L1 Shell** | 侧栏、顶栏、底栏、状态栏 | `#11141a` + `1px` 细分隔线 | `#eef0f4` + `1px` 细分隔线 |
| **L2 Panel** | 表单分组面、数据表体、检查器 | `#161a22` | `#ffffff` + `1px` `#e2e5ec` |
| **L3 Elevated** | 悬停态、Popover、右键菜单、Toast、Dialog | `#1e232e` + `1px` `#2e3545` + 轻阴影 | `#ffffff` + `1px` `#d5dae3` + 轻投影 |

### 1.5 图标规范

全面淘汰当前界面中的 Emoji（`🌓`）与 ASCII 符号（`?` / `✓` / `!` / `✕`），统一使用 **`lucide-react`** 线性图标：

- **描边粗细**：全局固定 `strokeWidth={1.75}`（活动状态可用 `2.0` 强化识别）。
- **标准尺寸**：行内徽章与状态栏 `14px`；按钮与导航主图标 `16px`；拖拽蒙层/空状态装饰图标 `28–36px`。
- **关键映射示例**：
  - 步骤 1–6：`Disc3`（源镜像）、`Layers`（镜像与部署）、`SlidersHorizontal`（特性与调优）、`LayoutGrid`（UWP 应用）、`Package`（软件与工具箱）、`Rocket` / `ShieldCheck`（核验与构建）
  - 底部全局：`Terminal`（任务与日志）、`Settings`（环境与设置）、`PanelLeft` / `PanelRight`（侧栏与检查器开关）
  - 主题：`Sun` / `Moon` / `Monitor`
  - 语义：`CheckCircle2`、`AlertTriangle`、`XCircle`、`Info`、`HelpCircle`

---

## 2. 主题与颜色体系

### 2.1 中性表面与文字 Token

使用语义 CSS 自定义属性（在 Tailwind v4 `@theme` 中映射），支持 `:root[data-theme="light" | "dark"]` 与默认跟随系统，**深浅两套均满足 WCAG AA 正文对比度 ≥ 4.5:1**：

| Token 名称 | 浅色模式 (Light) | 深色模式 (Dark) | 用途 |
| :--- | :--- | :--- | :--- |
| `--color-bg-canvas` | `#f5f6f8` | `#0c0e12` | 主画布底色 |
| `--color-bg-shell` | `#eef0f4` | `#11141a` | 侧栏、状态栏、底部导航条 |
| `--color-bg-surface` | `#ffffff` | `#161a22` | 表单分组、表格容器、详情检查器 |
| `--color-bg-subtle` | `#f8f9fb` | `#1b202a` | 输入框底色、表头、次级内嵌条 |
| `--color-bg-hover` | `#e7eaf0` | `#222835` | 列表行 / 菜单 / 幽灵按钮悬停 |
| `--color-bg-selected` | `rgb(37 99 235 / 0.10)` | `rgb(59 130 246 / 0.14)` | 表格当前检查行、活动导航项 |
| `--color-bg-elevated` | `#ffffff` | `#1e232e` | Dialog、Popover、ContextMenu、Toast |
| `--color-border` | `#e1e5ec` | `#252b38` | 常规分割线、容器描边 |
| `--color-border-strong` | `#c7cedb` | `#343d4f` | 输入框悬停、浮层边框 |
| `--color-text-primary` | `#14181f` | `#eef1f6` | 主标题、表格主文案 |
| `--color-text-secondary` | `#475061` | `#a4aebf` | 副标题、标签、次要说明 |
| `--color-text-muted` | `#697386` | `#747f94` | 占位符、禁用文案、页脚元数据 |

### 2.2 品牌强调色与语义 Tonal 色（融合 MD3）

| 语义角色 | 浅色前景色 | 浅色 Tonal 底色 | 深色前景色 | 深色 Tonal 底色 | 使用约束 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Primary (Cobalt)** | `#2563eb`（hover `#1d4ed8`） | `rgb(37 99 235 / 0.10)` | `#3b82f6`（hover `#60a5fa`） | `rgb(59 130 246 / 0.15)` | 唯一主按钮（文字 `#ffffff`）、焦点环、选中态 |
| **Success (Emerald)** | `#15803d` | `rgb(21 128 61 / 0.10)` | `#4ade80` | `rgb(74 222 128 / 0.14)` | 已就绪、已扫描、安全规则、任务完成 |
| **Warning (Amber)** | `#b45309` | `rgb(180 83 9 / 0.11)` | `#fbbf24` | `rgb(251 191 36 / 0.14)` | 未打包、未保存、留意风险、Edge 联动提示 |
| **Danger (Rose/Red)** | `#b91c1c` | `rgb(185 28 28 / 0.10)` | `#f87171` | `rgb(248 113 113 / 0.14)` | 安全关键、删除导入项、UAC 提权构建确认、失败日志 |
| **Info (Slate Blue)** | `#0369a1` | `rgb(3 105 161 / 0.10)` | `#7dd3fc` | `rgb(125 211 252 / 0.13)` | 桌面期、镜像新发现、只读提示、内置脚本 |
| **Terminal Surface** | `#14181f`（文字 `#e2e8f0`） | — | `#090b0f`（文字 `#d8dee9`） | — | 日志终端与代码预览（确保高对比等宽可读性，错误行 `#fca5a5`） |

### 2.3 Win11 原生标题栏同步规范

- 浅色 / 深色切换时，前端同步调用 Tauri 原生窗口 API（`getCurrentWindow().setTheme('light' | 'dark' | null)`，并在 Rust 侧配合 Windows DWM 深色标题栏属性兜底）。
- 确保标题栏底色与侧栏 `--color-bg-shell` 视觉衔接自然，绝不出现“浅色窗口顶栏配纯黑应用界面”的割裂感。

---

## 3. 基础组件清单

全部组件基于 **Radix UI 无头基元 + Tailwind v4 Token + `class-variance-authority`** 封装在 `apps/windsys-studio/src/components/ui/` 下，确保键盘导航、焦点管理与屏幕阅读器语义完整：

### 3.1 布局与结构组件

| 组件 | 原语/实现 | 核心变体与属性 |
| :--- | :--- | :--- |
| `AppShell` | CSS Grid | 侧栏（展开/折叠）+ 主工作区 + 可折叠检查器 + `26px` 状态栏 |
| `Sidebar` | 自定义 + Radix `Tooltip` | 折叠态悬停提示步骤名与摘要；支持 `Ctrl+B` 切换 |
| `WorkspaceHeader` | Flex 容器 | `48px` 单行，左标题/副标题或分段页签，右操作槽 |
| `InspectorPanel` | Flex + 响应式抽屉 | `320px` 停靠态 / `< 1120px` 滑出覆层态；带空态提示与关闭按钮 |
| `StepFooter` | Flex 容器 | `上一步` / 脏状态提示 / `下一步` 主引导 |
| `StatusBar` | Flex 容器 | `26px` 固定底栏：工作区路径、保存状态、任务胶囊、抽屉开关 |
| `Separator` | `@radix-ui/react-separator` | 水平 / 垂直 `1px` 分割线 |
| `ScrollArea` | 原生滚动条美化（`scrollbar-color`）+ 可选 Radix | 保证长列表与侧栏独立顺滑滚动，不抖动布局 |
| `CollapsibleSection` | `@radix-ui/react-collapsible` | 用于 UWP 历史未包含项、调优分组、高级手动参数折叠 |

### 3.2 导航组件

| 组件 | 原语/实现 | 核心变体与说明 |
| :--- | :--- | :--- |
| `StepNavItem` | `<button>` | 状态：`default` / `active` / `completed` / `warning` / `disabled`；双行含动态摘要 |
| `SegmentedTabs` | `@radix-ui/react-tabs` | 用于步骤 2/3/5 页内二级切换与步骤 6 右侧预览切换；平滑移动指示器 |
| `BreadcrumbOrJump` | `<button>` 链接态 | 用于核验清单与 Edge 警告条的一键回跳步骤 |

### 3.3 数据展示组件

| 组件 | 原语/实现 | 核心变体与说明 |
| :--- | :--- | :--- |
| `DataTable` / `DenseList` | 语义 `<table>` / ARIA `listbox` | `36px` 行高、表头吸顶、单行选中高亮（联动检查器）、支持 `↑/↓/Space` 与行右键 |
| `Badge` | `<span>` + `cva` | `neutral` / `primary` / `success` / `warning` / `danger` / `info`（MD3 Tonal 风格） |
| `KpiTile` | `<div>` | 仅用于第 1 步源镜像摘要（Build / 卷数 / UWP 数 / 耗时），避免到处滥用 |
| `PreflightItem` | 行组件 | 第 6 步核验项（通过/警告/阻塞图标 + 说明 + 一键修复跳转） |
| `CodeBlock` | `<pre><code>` | 带右上角一键复制按钮、等宽字体、深浅协调底色 |
| `LogViewer` | 高性能虚拟/分段追加行 | 支持级别过滤、关键词高亮、自动滚底锁定、错误行醒目着色 |
| `EmptyState` | `<div>` | Lucide 线性图标 + 一句明确原因 + 单一主行动按钮 |

### 3.4 表单与输入组件

| 组件 | 原语/实现 | 核心变体与状态 |
| :--- | :--- | :--- |
| `Button` | `<button>` + `cva` | `primary` / `secondary` / `outline` / `ghost` / `danger` / `icon`；尺寸 `sm(28)` / `md(32)` / `lg(34)` |
| `Input` / `SearchInput` | `<input>` | 带前置搜索图标、一键清空按钮、错误态描边与 `aria-invalid` |
| `PathInput` | 复合组件 | 只读/可编辑路径 + 等宽显示 + 右侧“浏览…”或“定位”按钮 |
| `Textarea` | `<textarea>` | 等宽可选（如 `extraRemoveList`），支持垂直调整 |
| `Checkbox` | `@radix-ui/react-checkbox` | 清晰钴蓝勾选态与半选（`indeterminate`）态，支持批量分组全选 |
| `Switch` | `@radix-ui/react-switch` | 用于二元系统开关（如 EU 区域启用、双轨快照、自动滚动） |
| `Select` | `@radix-ui/react-select` | 解决现有原生 `<select>` 在窄列与深色系统下的截断/样式割裂问题 |
| `RadioGroup` | `@radix-ui/react-radio-group` | 用于三合一导入模式选择与配置起点选择 |
| `FormField` | 复合容器 | 统一标签、可选 `?` Toggletip、校验错误提示与辅助说明槽位 |

### 3.5 浮层与反馈组件

| 组件 | 原语/实现 | 核心行为与无障碍约束 |
| :--- | :--- | :--- |
| `Dialog` | `@radix-ui/react-dialog` | 模态焦点锁定、`Esc` 关闭、明确取消与主确认按钮（`autofocus` 指向安全项） |
| `ContextMenu` | `@radix-ui/react-context-menu` | 行级右键菜单，带图标、分隔线与快捷键提示 |
| `DropdownMenu` | `@radix-ui/react-dropdown-menu` | 用于预设快捷菜单、方案更多操作 |
| `Popover` / `HelpTip` | `@radix-ui/react-popover` | 承接表单页少数底层选项的 `?` 结构化三段说明 |
| `Tooltip` | `@radix-ui/react-tooltip` | 侧栏折叠图标提示、图标按钮说明（延迟 `250ms`） |
| `AlertBanner` | `role="status"` / `role="alert"` | `info` / `success` / `warning` / `danger` 内联提示条，支持带行动按钮 |
| `Toast` | 轻量通知栈（`sonner` 或自建精简栈） | 右下角底栏上方 `12px`，`2.8s` 自动消退，悬停暂停计时 |
| `ProgressBar` | 不确定/确定细条 | `2–3px` 高，用于状态栏与源镜像扫描等待态 |
