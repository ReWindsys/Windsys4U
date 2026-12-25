# 04 · 现有技术架构分析、分阶段实施计划与风险控制

本文档对应交付物 **9（现有技术架构分析）**、**10（分阶段实施计划）** 与 **11（验收标准与潜在风险）**。

---

## 1. 现有技术架构实查分析

基于对 `apps/windsys-studio/` 全部源码与配置的实查（共约 20 个核心源文件）：

### 1.1 现状清单与评估

| 层级 | 核心文件 | 当前实现 | 架构评估 |
| :--- | :--- | :--- | :--- |
| **构建与配置** | `package.json`、`vite.config.ts`、`tsconfig.json`、`tauri.conf.json`、`Cargo.toml` | Vite 6 + TS 5.7 + Tauri v2 + `serde_json` (`preserve_order`) + `serde_yaml_ng` | **良好**：无冗余重型依赖，Release 编译启用 `opt-level = "s"` + `lto = true` + `strip = true` |
| **Rust 后端** | `src-tauri/src/{lib.rs, runner.rs, workspace.rs}` | 14 个 IPC 命令、`task-log`/`task-done` 事件、异步 `spawn_blocking` 扫描、UAC `ShellExecuteW` 提权 | **强烈建议保留复用**：业务边界清晰、路径与 YAML 安全护栏扎实，重构期间无需推翻重写 |
| **前端通信桥** | `src/api/bridge.ts`、`src/types.ts` | 强类型 Tauri IPC 封装与业务数据结构 | **良好**：仅需随新功能增量补充类型与命令方法 |
| **前端渲染与状态** | `src/main.ts`（20 KB）+ `src/tabs/*.ts`（7 文件，约 73 KB）+ `src/components/*.ts` | 纯 Vanilla TS 类 + 全量 `innerHTML` 拼接 + 闭包局部状态 + 手工 DOM 事件重绑 | **核心瓶颈**：① 状态与视图耦合，重渲染易丢失滚动条/焦点/展开态；② `TabAppxAndEea.ts`（27 KB）与 `TabBasic.ts`（15 KB）过重；③ 无组件复用层，无法稳定支撑高密度主从联动、右键菜单与键盘无障碍 |
| **样式层** | `src/styles.css`（894 行单文件） | CSS `@layer` + `light-dark()` + 原生 `<dialog>` / `popover="hint"` / `base-select` | **部分过期**：主题和圆角仍偏网页卡片风；单文件维护难度随组件增加而攀升；原生 `base-select` 与 `popover="hint"` 在部分 WebView2 版本仍需维护手写回退 |

### 1.2 不适合继续沿用的设计与实现

1. **全量 `innerHTML` 模板拼接模式**：每次筛选、勾选、切换子面板都会销毁重建大片 DOM，直接破坏表格滚动位置、键盘焦点与动效连贯性。
2. **全局 `.option-card` 通用卡片化**：强行将 50+ 应用、30+ 调优项、11+ 软件包、29+ 工具压入同一套多行盒状卡片，无法满足桌面级扫视效率。
3. **顶部常驻多行状态堆叠**：原生标题栏 + 粘性网页顶栏 + 徽章条 + 横向 Tab 栏合计占用超过 `170px` 高度。
4. **底部常驻黑条日志框**：空闲态长期侵占视口底部，且缺乏任务历史、错误筛选与搜索能力。
5. **字符/Emoji 代替图标系统**：`🌓`、`✓`、`?`、`✕` 在不同字重与高 DPI 下基线漂移且视觉廉价。

---

## 2. 目标技术架构

### 2.1 选型结论

- **前端框架**：`React 19` + `TypeScript`（保留 Vite 6）
- **样式引擎**：`Tailwind CSS v4`（`@theme` 映射设计令牌，原生支持 CSS 变量深浅主题切换，零运行时 CSS-in-JS 开销）
- **无障碍组件基元**：`Radix UI`（`dialog` / `tabs` / `select` / `context-menu` / `dropdown-menu` / `popover` / `tooltip` / `checkbox` / `switch` / `radio-group` / `collapsible` / `separator`）+ `class-variance-authority` + `clsx` + `tailwind-merge`（shadcn/ui 同源体系，组件源码内置于仓库完全可控）
- **图标库**：`lucide-react`（统一 `1.75px` 线性描边，按需 tree-shaking）
- **预计体积影响**：因 Tauri 复用系统 WebView2，release `.exe` 预计仅增加约 `0.25–0.45 MB`（仍在 `~4.8–5.0 MB` 轻量区间）。

### 2.2 目标目录结构

```text
apps/windsys-studio/
├─ src/
│  ├─ styles/
│  │  ├─ tokens.css             # Design Tokens (浅/深语义变量、排印、动效、圆角)
│  │  └─ globals.css            # Tailwind v4 入口、滚动条、焦点环、Reduced Motion
│  ├─ lib/
│  │  └─ utils.ts               # cn() 类名合并、格式化、安全转义辅助
│  ├─ api/
│  │  └─ bridge.ts              # 复用现有强类型 Tauri IPC 桥 + 增量原生能力封装
│  ├─ types.ts                  # 复用现有类型 + 快照/任务历史/设置类型扩展
│  ├─ store/
│  │  └─ studioStore.tsx        # React Context + Reducer 集中状态（profile/dirty/source/scan/tasks/uiPrefs）
│  ├─ components/
│  │  ├─ ui/                    # 基础 shadcn/Radix 组件库 (Button/Table/Dialog/ContextMenu/...)
│  │  ├─ shell/                 # AppShell / Sidebar / WorkspaceHeader / InspectorPanel / StepFooter / StatusBar
│  │  └─ shared/                # ImportModal / DragDropOverlay / LogDrawer / SnapshotDiffDialog / HelpTip
│  ├─ features/
│  │  ├─ source/                # 步骤 1: 源镜像与方案起点
│  │  ├─ deploy/                # 步骤 2: 镜像与部署（3 个二级页签）
│  │  ├─ tweaks/                # 步骤 3: 系统特性与调优（3 个二级页签 + 检查器）
│  │  ├─ appx/                  # 步骤 4: 预装 UWP 应用（全高主从表 + 检查器）
│  │  ├─ software/              # 步骤 5: 软件与工具箱（2 个二级页签 + 检查器）
│  │  ├─ build/                 # 步骤 6: 核验与构建（核验清单 + 双轨快照 + 实时预览）
│  │  ├─ tasks/                 # 全局工具 1: 任务与日志（历史 + 全屏流式终端）
│  │  └─ settings/              # 全局工具 2: 环境与设置
│  ├─ App.tsx                   # 路由分发、全局快捷键、拖放事件与退出拦截
│  └─ main.tsx                  # React 入口
└─ src-tauri/                   # 复用现有 Rust 后端 + 下述最小增量扩展
```

### 2.3 最小后端增量扩展清单（均在后续阶段按需引入）

| 扩展项 | 归属 | 说明 | 风险等级 |
| :--- | :--- | :--- | :--- |
| 窗口主题同步与几何记忆 | `src-tauri` | `set_theme` 同步 Win11 DWM 标题栏；本地配置记忆窗口宽高、位置与上次工作区 | 低 |
| 关闭窗口未保存拦截 | `src-tauri` + 前端 | 监听窗口关闭请求，当 `dirty === true` 时委托前端弹窗确认 | 低 |
| 系统原生通知 | `tauri-plugin-notification` | 后台长任务结束且窗口未聚焦时发送完成/失败通知 | 低 |
| 在资源管理器中定位文件 | `src-tauri` (`reveal_in_explorer`) | 右键菜单调用 `explorer.exe /select,<path>`（校验路径规范性） | 低 |
| 任务取消能力 | `runner.rs` | 保存子进程句柄以支持在「任务与日志」页中止运行中的 `Update-Packs` / `Rebuild Toolbox`（同时移除 `dry_run` IPC 分支） | 中 |
| **双轨配置快照落盘与回读** | `Build.ps1` + `engine/ImageScanner.ps1` + `lib.rs` | 可选写出 `<镜像名>.profile.yaml` 与镜像内 `Windsys_Setup\Windsys_Profile.yaml`；扫描源镜像时顺带检测是否存在内嵌快照并暴露给第 1 步 | 中（须双引擎测试验证） |

> **关键边界**：所有涉及 `Build.ps1`、`engine/*.ps1`、`catalog/*.yaml` 的变更必须保持严格编码规范（`.ps1` UTF-8 BOM、`.yaml` UTF-8 NoBOM）并通过双引擎 `tests/Test-Workflow.ps1`。

---

## 3. 分阶段实施计划（严格按顺序推进）

批准后**禁止一次性重写全部页面**。每完成一个阶段均执行编译、运行与实机视觉验收，确认通过后再进入下一阶段。

### Phase 1：Design Tokens 与全局样式基座
- **目标**：建立 React + Tailwind v4 + Lucide 编译基线（过渡期内允许旧界面独立构建或单独切换入口验证），完成 `tokens.css` 与 `globals.css`（浅/深双主题、排印、圆角、动效、滚动条、Reduced Motion）。
- **主要工作**：配置 `package.json` 依赖与 `vite.config.ts`（Tailwind v4 插件）、建立 `src/styles/{tokens,globals}.css` 与 `src/lib/utils.ts`、制作独立的 Tokens 校对预览态（确认色阶/字体/对比度）。
- **验收标准**：
  - `npm run build`、`cargo check` 零错误通过；
  - 深浅两套主题切换瞬间生效且无对比度失衡，正文字号/等宽字体/`tabular-nums` 正常；
  - 未修改任何业务与后端逻辑。

### Phase 2：基础 UI 组件库（`src/components/ui/`）
- **目标**：完成全部 26+ 基础组件封装（含变体、状态、键盘导航与无障碍属性）。
- **主要工作**：按批实现布局、导航、表单、数据表、浮层（`Button`、`Input`/`PathInput`、`Checkbox`、`Switch`、`Select`、`RadioGroup`、`Badge`、`SegmentedTabs`、`DenseList`/`DataTable`、`Dialog`、`ContextMenu`、`DropdownMenu`、`Popover`、`Tooltip`、`AlertBanner`、`Toast`、`CodeBlock`、`EmptyState`、`ProgressBar`）。
- **验收标准**：
  - TypeScript 严格模式零报错；
  - 组件库支持纯键盘 `Tab` / `↑↓` / `Space` / `Esc` 操作，焦点环清晰可见；
  - 深浅双主题下所有控件状态（Default / Hover / Active / Focus / Selected / Disabled）一致。

### Phase 3：应用 Shell 与两级导航框架
- **目标**：搭建完整的五区桌面外壳（主题同步原生标题栏、可折叠左侧 6 步流水线 + 沉底全局工具区、单行工作区顶栏、可折叠右侧检查器、步骤底栏、`26px` 状态栏）以及集中状态层 `studioStore.tsx`。
- **主要工作**：接通 `bridge.ts` 启动探测、工作目录识别、`profiles/*.yaml` 读取/保存/另存为、未保存切换拦截、Win11 标题栏深浅同步与响应式断点（`960×640` 到 `1600+`）。
- **验收标准**：
  - 实机启动 `windsys-studio.exe`，`960×640`、`1120×720`、`1320×840` 三档尺寸下均无溢出、重叠或双顶栏；
  - 侧栏 `Ctrl+B` 折叠、检查器 `Ctrl+I` 开关、原生 Snap 分屏与标题栏主题同步正常；
  - 切换 `profiles/*.yaml` 准确触发未保存拦截，保存后 `YAML` 节顺序与 PS 引擎完全兼容。

### Phase 4：业务页面分批迁移（4 个子里程碑）
按低风险到高复杂度顺序逐批迁入，每迁完一批立即实机核验：
- **4A（步骤 1 & 步骤 2）**：`源镜像与方案起点`（含读取旧 `.profile.yaml`）与 `镜像与部署`（3 个二级页签 + 多卷紧凑表）。
- **4B（步骤 3 & 步骤 4）**：`系统特性与调优`（3 个二级页签 + 调优主从列表与检查器）与 `预装 UWP 应用`（全高主从数据表 + 扫描合并 + 新发现项与历史折叠 + 检查器）。
- **4C（步骤 5）**：`软件与工具箱`（核心包/自定义包主从表 + VC++ 安装方式选择器 + 工具箱分类列表 + 三合一本地导入弹窗迁移）。
- **4D（步骤 6 + 任务与日志 + 环境与设置）**：`核验与构建`（Pre-flight 清单、双轨快照开关、右侧摘要/YAML/CLI 预览、UAC 交接卡）、独立 `任务与日志` 页与临时底部抽屉、`环境与设置` 页。
- **验收标准**：
  - 原版全部 14 个 IPC 命令与业务功能 100% 等价回归（无功能回退）；
  - 彻底清除旧版 `src/tabs/*.ts` 遗留代码与无用旧样式；
  - 若启用双轨配置快照后端扩展，`Build.ps1 -DryRun` 与 `ImageScanner.ps1` 同步补齐双引擎回归测试。

### Phase 5：动效、右键菜单与桌面原生细节打磨
- **目标**：补齐商业桌面质感细节。
- **主要工作**：接入全局语义拖放蒙层（区分源镜像 / `.profile.yaml` / 软件安装包 / 未知文件）、全套快捷键、5 大视图行级右键菜单、`reveal_in_explorer`、窗口尺寸与上次工作区记忆、关闭窗口未保存拦截、长任务系统通知、任务中止按钮、统一 `120/160/200ms` 过渡动画与 `prefers-reduced-motion` 校验。
- **验收标准**：
  - 所有快捷键不与输入框打字冲突；右键菜单全部功能均存在显式等价入口；
  - 拖放 `.iso` / `.yaml` / `.exe` 经过窗口均精准切换对应语义蒙层且移出后无残留；
  - 后台运行 `Update-Packs` 或 `Rebuild Toolbox` 时最小化/失焦窗口能收到系统完成通知。

### Phase 6：视觉与功能全量回归及文档同步
- **目标**：达成开源可发布质量标准。
- **主要工作**：
  - 在 `1320×840` 与 `960×640`、**深色 + 浅色**两套主题下，对全部 6 个步骤 + `任务与日志` + `环境与设置` + 导入弹窗 + 右键菜单进行实机截图人工视觉检查；
  - 运行 `npm run build`、`cargo check`、`npx tauri build --no-bundle`；
  - 运行双引擎 `tests/Test-Workflow.ps1`（PS 5.1 & PS 7），校验零卫生扫描命中、零编码回归；
  - 同步更新 `apps/windsys-studio/README.md`、`apps/windsys-studio/AGENTS.md`（若双轨快照涉及根引擎则同步更新对应文档）。
- **验收标准**：
  - 双引擎测试 0 failed；`windsys-studio.exe` release 构建成功且体积控制在合理范围（预计 `~4.8–5.5 MB`）；
  - 深浅双主题所有核心截图无截断、溢出、低对比度或对齐瑕疵。

---

## 4. 潜在风险与缓解策略

| 风险 | 影响 | 缓解策略 |
| :--- | :--- | :--- |
| **React/Tailwind 引入后破坏既有 YAML 节顺序或字段名** | 保存的配置与 `Build.ps1` 失配 | 完全复用 `src/types.ts`、`src/api/bridge.ts` 与 Rust `preserve_order`；Phase 4 每次保存均与 `Test-Workflow.ps1` 交叉比对 |
| **MinGW release 编译或 `windows-sys` 特性冲突** | 本地 Tauri 打包失败 | 提前固定最小 `tauri-plugin-notification` 等插件版本并在 Phase 1 / Phase 5 独立执行 `cargo check` 验证（保留已知无害 `.rsrc merge failure` 提示识别） |
| **Win11 DWM 标题栏深浅色同步延迟或旧版 WebView2 兼容性** | 启动瞬间顶栏闪烁 | 在 `tauri.conf.json` 与 Rust `setup` 钩子中按持久化偏好预置窗口主题，并在 `index.html` 内联最小主题初始化脚本 |
| **50+ UWP / 30+ 调优列表在低端机滚动或勾选卡顿** | 切换卡顿、掉帧 | React 精细化组件 memoization + 独立行 `key`（杜绝旧版全量 `innerHTML` 重建），仅百行级数据无需强上重型虚拟滚动库 |
| **双轨配置快照写入镜像影响原有构建稳定性** | 镜像封装失败或旧 ESD 回读失败 | 保持默认开关可控、仅在 `output` 与 `Windsys_Setup/` 写入纯 UTF-8 NoBOM YAML；先在 `DryRun` 与只读测试中覆盖，再于真实 `sudo` 提权测试验收 |
| **MinGW/NSIS 打包后 CSP 拦截样式或图标** | 样式/图标丢失 | 全部资源（Tailwind CSS、Lucide 内联 SVG、系统字体）100% 离线打包，不引入任何外链资源，Phase 6 实机 exe 全流程核验 |
