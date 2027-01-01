# CONFIG_COMPATIBILITY_MATRIX — Windsys4U 配置兼容性矩阵

> **基线状态**：Phase 2A 专项基线文档（`dev` 分支；Phase 2B–2C 与 Phase 3 M1–M3 已完成，`catalog/tweaks-catalog.yaml` 保留 `legacyTisKey` 与 `forcedDisabledTisKeys` 专供只读 `import_legacy_tis_ini` 使用，`tisKey`/`target: tis` 已退役）。
> **编码规范**：UTF-8 without BOM。
> **原则**：**Behavior Preservation First（行为保留优先）** —— 任何重构、强类型化或前端组件重组，都不得静默丢弃未知字段、UI 未展示字段或历史合法值。

---

## 1. 六大配置兼容性场景与强制契约

| 场景 | 预期行为 | 当前实现核查 / Phase 2A 保障 |
| :--- | :--- | :--- |
| 旧配置缺少新增字段 | 使用经过定义的默认值 | Rust 侧 `get_bool`/`get_str`/`get_i64` 提供默认回退；`StudioPrefs` 使用 `#[serde(default)]`；TS 侧 `mergeProfileWithDefaults` 已对齐 `profiles/pro-standard.yaml` |
| 配置包含未知字段 | 不应静默丢弃 | Rust Profile 全链路使用保序 `serde_json::Value` 无损往返；`StudioPrefs` 新增 `#[serde(flatten, default)] pub extra: Map<String, Value>`；TS 侧 `mergeProfileWithDefaults` 与 `normalizeOutDateConfig` 改为先展开原对象再覆盖已知字段 |
| 字段名称发生变化 | 提供迁移机制 | `appx.removeList` 兼容旧模式；`packs.customPacks[].firstDesktop` 无 `runTiming` 时按兼容语义解释；`StudioPrefs` 无 `proxyMode` 且 `defaultProxy` 非空时自动迁移为 `manual`；`importer.rs` 暂留 PascalCase 供 CLI 与旧测试兼容 |
| 字段类型发生变化 | 明确报错或转换 | `targetReleaseVersion`、`hostname`、`volume.key`、`runTiming`、`deployOrderCustomize` 等在写入/渲染前校验或严格报错（Phase 2B 将补齐 Rust 侧 `targetReleaseVersion` 格式校验） |
| UI 不展示某个字段 | 保留其原始有效值 | 全部 4 项有意隐藏字段（`deployUi.wtdrTakeover` 与 `volumes[].{customUser,adminGroup,descTemplate}`）在 `profiles.rs`、`mergeProfileWithDefaults` 与 `DeployStep.tsx` 保存往返中无损保留；`meta.{registeredOwner,timeZone,workgroup}`、`appx.strict` 与 `output.optimizeWim` 已在 Studio UI 暴露；已修复 `DeployStep.tsx:247` 用 `nameTemplate` 静默覆盖 `descTemplate` 的缺陷 |
| 用户导入旧 Profile | 尽可能保持原有语义 | `read_external_profile` / `parse_profile_yaml` / `mergeProfileWithDefaults` 保留未知字段、旧 `customPacks` 结构与 `# Windsys-Base-Profile:` 血统注释 |

> **Rust Serde 强制规则**：凡是未来将 `serde_json::Value` 渐进替换为强类型结构体（如 `Profile`、`EeaRegion`、`PacksConfig`、`StudioPrefs`、`BuildRequest`），必须标注 `#[serde(flatten, default)] pub extra: serde_json::Map<String, serde_json::Value>` 并配合 `#[serde(default)]`，严禁因暂无 UI 控件或字段未列入当前结构体而在保存时丢弃键。

---

## 2. `profiles/*.yaml` 配置字段兼容性矩阵

| 所属模块 | 字段路径 | 默认值（以 `pro-standard.yaml` 为准） | 是否必填 | 是否允许为空 | 序列化与反序列化规则 | 是否向前兼容 | 是否向后兼容 | 是否属于 UI 可编辑字段 |
| :--- | :--- | :--- | :---: | :---: | :--- | :---: | :---: | :---: |
| `meta` | `meta.code` | `"Standard"` | 是 | 否（模板空值影响命名） | YAML 字符串 ↔ `serde_json::Value`（支持 `${date(...)}` 展开） | 是 | 是 | 是 |
| `meta` | `meta.version` | `"${date(YYMMDD)}"` | 是 | 否 | YAML 字符串（支持 `${date(...)}` 与 `${code}` 展开） | 是 | 是 | 是 |
| `meta` | `meta.website` | `""` | 否 | 是 | YAML 字符串，写入 `Windsys.ini Website=` | 是 | 是 | 是 |
| `meta` | `meta.registeredOrganization` | `"Windsys"` | 否 | 是 | YAML 字符串，写入 `unattend.xml` | 是 | 是 | 是 |
| `meta` | `meta.registeredOwner` | `"WindowsUser"` | 否 | 是 | YAML 字符串，写入 `unattend.xml` | 是 | 是 | 是（默认折叠高级项） |
| `meta` | `meta.timeZone` | `"China Standard Time"` | 否 | 是 | YAML 字符串，写入 `unattend.xml` | 是 | 是 | 是（默认折叠高级项） |
| `meta` | `meta.workgroup` | `"WORKGROUP"` | 否 | 是 | YAML 字符串，写入 `unattend.xml` | 是 | 是 | 是（默认折叠高级项） |
| `source` | `source.editionIndex` | `1` | 否 | 否（整数 ≥ 1） | YAML 整数，`wim_xml` 选卷参考 | 是 | 是 | 是 |
| `source` | `source.editionName` | `"Professional"` | 否 | 是 | YAML 字符串，`wim_xml` 按版本匹配 | 是 | 是 | 是 |
| `bypass` | `bypass.hardwareChecks` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `bypass` | `bypass.oobeBypassNro` | `true` | 否 | 否 | YAML 布尔（离线 + 部署期 + 当前 TIS 跨同步） | 是 | 是 | 是 |
| `bypass` | `bypass.preventBitLockerAutoEncrypt` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `bypass` | `bypass.hideUnsupportedHardwareWatermark` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `features` | `features.removeRecall` | `true` | 否 | 否 | YAML 布尔（DISM 离线禁用 Recall） | 是 | 是 | 是 |
| `features` | `features.builtinSudoMode` | `"inline"` | 否 | 是（空回退 `inline`） | YAML 枚举字符串（`off` / `inline` / `newWindow` / `disableInput`），大小写归一化，未知值原样透传 | 是 | 是 | 是 |
| `eeaRegion` | `eeaRegion.mode` | `"off"` | 否 | 是（缺失按旧 `enabled` 推算） | 三态枚举（`off` / `edge_only` / `eea`）；旧配置无 `mode` 时：`enabled=true`→`eea`，`enabled=false`（即使遗留 `uninstallEdge=true`）→`off` | 是 | 是 | 是 |
| `eeaRegion` | `eeaRegion.enabled` | `false` | 否 | 否 | YAML 布尔（由 `mode === 'eea'` 镜像保持兼容；仅 `eea` 模式联动锁定 6 项 `eea_benefits` 调优） | 是 | 是 | 派生同步 |
| `eeaRegion` | `eeaRegion.country` | `"IE"` | 否 | 否（无效回退 `IE`） | YAML ISO 2 位代码，支持 30 国 EEA，大小写归一化（`edge_only` 固定临时使用 `IE`/GeoID `68`） | 是 | 是 | 是 |
| `eeaRegion` | `eeaRegion.syncUserGeo` | `false` | 否 | 否 | YAML 布尔（兼容保留字段）；`mode === 'eea'` 时引擎强制视为 `true`（同步 `Oobe.xml` 与默认/当前用户 Geo），`off` / `edge_only` 时恒为 `false` | 是 | 是 | 否（完整 EEA 下强制锁定，UI 已移除冗余开关） |
| `eeaRegion` | `eeaRegion.uninstallEdge` | `false` | 否 | 否 | YAML 布尔；`edge_only` 恒执行卸载，`eea` 模式下按此开关决定，均严格保留 `EdgeWebView2` | 是 | 是 | 是 |
| `likeLtsc` | `likeLtsc.pauseFeatureUpdates` | `false` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `likeLtsc` | `likeLtsc.targetReleaseVersion` | `""` | 否 | 是（空则自动探测源镜像） | YAML 字符串（如 `24H2`/`25H2`/`26H2`，TS 校验 `/^\d{2}H[12]$/`，Phase 2B 补 Rust 校验） | 是 | 是 | 是 |
| `appx` | `appx.mode` | `"keep_selected"` | 否 | 是（默认 `keep_selected`） | YAML 枚举（`keep_selected` 反向差集 / 兼容旧 `remove_list`） | 是 | 是 | 是 |
| `appx` | `appx.strict` | `false` | 否 | 否 | YAML 布尔；`wim_engine/pipeline.rs` 真实生效 | 是 | 是 | 是（默认折叠高级项） |
| `appx` | `appx.keepList` | 预设 31 项数组 | 否 | 是（`[]`） | YAML 字符串数组；未知系统 Appx 默认安全保留 | 是 | 是 | 是 |
| `appx` | `appx.extraRemoveList` | `[]` | 否 | 是（`[]`） | YAML 字符串数组 | 是 | 是 | 是 |
| `appx` | `appx.removeList` | *(遗留可选)* | 否 | 是 | 兼容旧配置列表；原样保留 | 是 | 是（兼容） | 否（遗留兼容） |
| `deployUi` | `deployUi.wtdrTakeover` | `true` | 否 | 否 | YAML 布尔；`wim_engine/pipeline.rs` 控制 `Setup\CmdLine` 接管 | 是 | 是 | **否（隐藏，必须原值保留）** |
| `deployUi` | `deployUi.wshub` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDateWarning` | `false` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.mode` | `"days_after_build"` | 否 | 否 | 枚举：`days_after_build` / `fixed_date` | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.expireDays` | `180` | 否 | 否（数值） | 整数/数值，缺失回退 `180` | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.fixedDate` | `""` | 否 | 是 | 字符串（`YYYY-MM-DD`） | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.title` | `"系统镜像版本提醒"` | 否 | 是（空回退默认） | 字符串（支持模板变量） | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.message` | `"当前安装的系统镜像构建于 ${buildDate}（距今已 ${elapsedDays} 天），建议确认是否已有更新版本。"` | 否 | 是（空回退默认） | 字符串（支持模板变量） | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.actionUrl` | `""` | 否 | 是 | 字符串（URL） | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.actionButtonText` | `"访问发布页"` | 否 | 是（空回退默认） | 字符串 | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.countdownSeconds` | `0` | 否 | 否（≥ 0） | 整数，负值夹取至 `0` | 是 | 是 | 是 |
| `deployUi` | `deployUi.outDate.<unknown>` | *(无)* | 否 | 是 | `normalizeOutDateConfig` 先展开原对象，无损保留未知字段 | 是 | 是 | 否（保留） |
| `deployUi` | `deployUi.oobeBlackTheme` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `deployUi` | `deployUi.wallpaper` | `"runtime/wtdr/Wallpaper.jpg"` | 否 | 是 | YAML 相对/绝对路径字符串（`.jpg` / `.bmp`）；持久化至 `Windows\Web\Wallpaper\Windsys\` 并关闭 Spotlight | 是 | 是 | 是 |
| `deployUi` | `deployUi.lockScreenWallpaper` | `""` | 否 | 是 | YAML 相对/绝对路径字符串（`.jpg`）；持久化至 `Windows\Web\Screen\Windsys_LockScreen.jpg`，写入 WTDR `LockScreen=` 并在桌面期通过 WinRT `LockScreen::SetImageFileAsync` 非锁定设置 | 是 | 是 | 是 |
| `deployUi` | `deployUi.hostname.enabled` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `deployUi` | `deployUi.hostname.mode` | `3` | 否 | 否 | 整数：`1`（固定）/ `2`（自动）/ `3`（前缀+日期） | 是 | 是 | 是 |
| `deployUi` | `deployUi.hostname.name` | `"W11"` | 否 | 是（模式 2 可空） | ASCII `[A-Za-z0-9-]`，模式 1 ≤15 非纯数字，模式 3 ≤7 | 是 | 是 | 是 |
| `deployUi` | `deployUi.hostname.<unknown>` | *(无)* | 否 | 是 | `mergeProfileWithDefaults` 展开保留未知键 | 是 | 是 | 否（保留） |
| `deployUi` | `deployUi.uacLevel` | `2` | 否 | 否 | 整数 `1`–`4` | 是 | 是 | 是 |
| `deployUi` | `deployUi.driveLetterRestore` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `deployUi` | `deployUi.osUpdateHook` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `deployUi` | `deployUi.cleanupSetupDir` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `securityAndTweaks` | `securityAndTweaks.<id>`（74 项；已移除 `defender`，新增 `disablePca` 默认 `false`） | 见 `catalog/tweaks-catalog.yaml` | 否 | 是（缺失按 catalog 默认值） | 映射对象（`bool` / `string` 枚举）；重组为 9 个语义分组，10 项含 `minBuild: 22000` 在 Win10 源镜像下 UI 置灰折叠但原值无损保留；未知键及遗留 `defender` 原样保留于 YAML 但构建/离线注册表/部署脚本均忽略为 no-op（`DisableWD=` 恒留空）；`smartScreen: disabled` 仅写 Explorer/Edge/AppHost，不写 `Windows\System\EnableSmartScreen` 组策略锁定；`disablePca` 仅写 `AppCompat\DisablePCA=1` 且保持 `PcaSvc` 运行 | 是 | 是 | 是 |
| `packs` | `packs.<coreId>.enabled`（11 核心包） | 见 `catalog/packs-catalog.yaml` | 否 | 否 | 对象 `{ enabled: bool, mode?: string, ... }`；未知字段展开保留 | 是 | 是 | 是 |
| `packs` | `packs.vcredist.mode` | `"modern_only"` | 否 | 是 | 字符串（`modern_only` / `full_aio`），禁用 `/aiR` | 是 | 是 | 是 |
| `packs` | `packs.customPacks[]` | `[]` | 否 | 是 | 兼容纯字符串文件名或对象 `{ id?, file, title?, runTiming?, firstDesktop?, osUpdate? }`；无 `runTiming` 时按旧 `firstDesktop` 语义回退 | 是 | 是（兼容） | 是 |
| `packs` | `packs.packOrder` | *(可选未设)* | 否 | 是 | 可选字符串数组；未提供时保留基准值（不再误删） | 是 | 是 | 是 |
| `packs` | `packs.deployOrderCustomize` | *(可选未设/`""`)* | 否 | 是 | 可选枚举 `""` / `"BeforeTask"` / `"AfterTask"`；非法值报错 | 是 | 是 | 是 |
| `packs` | `packs.desktopOrderCustomize` | *(可选未设/`""`)* | 否 | 是 | 可选枚举 `""` / `"BeforeTask"` / `"AfterTask"`；非法值报错 | 是 | 是 | 是 |
| `drivers` | `drivers.injectToInstallWim` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `drivers` | `drivers.injectToBootWim` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `drivers` | `drivers.copyToIso` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `drivers` | `drivers.path` | `"assets/drivers"` | 否 | 是 | 相对/绝对路径字符串 | 是 | 是 | 是 |
| `volumes` | `volumes[].key` | `"Admin"` / `"NewAccount"` / `"Custom1"` | 是 | 否（禁止路径穿越） | 字符串，`validate_volume_key` 校验 | 是 | 是 | 是 |
| `volumes` | `volumes[].inherit` | 首卷 `false` / 次卷 `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `volumes` | `volumes[].enableAdminUser` | 首卷 `true` / 次卷 `false` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `volumes` | `volumes[].skipOobe` | 首卷 `true` / 次卷 `false` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `volumes` | `volumes[].customUser` | `""` | 否 | 是 | 字符串，写入 `WTDR_Config.ini [User] CustomUser=` | 是 | 是 | **否（隐藏，必须原值保留）** |
| `volumes` | `volumes[].adminGroup` | `false` | 否 | 否 | YAML 布尔，写入 `AdminGroup=` | 是 | 是 | **否（隐藏，必须原值保留）** |
| `volumes` | `volumes[].nameTemplate` | 预设卷名模板 | 否 | 是 | 字符串（支持 `${code}` / `${buildver}` / `${date(...)}`） | 是 | 是 | 是 |
| `volumes` | `volumes[].descTemplate` | 同 `nameTemplate` | 否 | 是 | 字符串；Phase 2A 已修复 `DeployStep.tsx` 改 `nameTemplate` 时不再覆写已自定义的 `descTemplate` | 是 | 是 | **否（隐藏，必须原值保留）** |
| `volumes` | `volumes[].<unknown>` | *(无)* | 否 | 是 | `mergeProfileWithDefaults` 展开保留未知卷键 | 是 | 是 | 否（保留） |
| `output` | `output.imageName` | `"Windsys_Win11_X64_Pro_${code}_${buildver}_${date(YYMMDD)}"` | 否 | 否（禁止路径字符） | 字符串模板；Phase 2A-5 增加文件名安全校验 | 是 | 是 | 是 |
| `output` | `output.iso` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `output` | `output.esd` | `true` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `output` | `output.wim` | `false` | 否 | 否 | YAML 布尔 | 是 | 是 | 是 |
| `output` | `output.compress` | `"max"` | 否 | 是 | 字符串（`max` / `fast` 等） | 是 | 是 | 是 |
| `output` | `output.threads` | `"auto"` | 否 | 是 | 字符串 `"auto"` 或正整数 | 是 | 是 | 是 |
| `output` | `output.isoLabel` | `"W11_X64_${buildver}_${code}"` | 否 | 否 | 字符串模板 | 是 | 是 | 是 |
| `output` | `output.optimizeWim` | `true` | 否 | 否 | YAML 布尔；`progress.rs:133` 与 `wim_engine/pipeline.rs` 真实生效 | 是 | 是 | 是 |
| `<root>` | `<unknown top-level keys>` | *(无)* | 否 | 是 | `profiles.rs` 保序 `Value` 无损往返；`mergeProfileWithDefaults` 顶层先展开 `...raw` | 是 | 是 | 否（保留） |

---

## 3. `catalog/*.yaml` 目录配置兼容性矩阵

| 所属模块 | 字段路径 | 默认值 | 是否必填 | 是否允许为空 | 序列化与反序列化规则 | 是否向前兼容 | 是否向后兼容 | 是否属于 UI 可编辑字段 |
| :--- | :--- | :--- | :---: | :---: | :--- | :---: | :---: | :---: |
| `appx-catalog` | `apps[].{id,name,group,description,defaultKeepStandard,defaultKeepLtsc}` | 见 YAML | 是 | `description` 可空 | 只读 `serde_yaml_ng` → `Value` | 是 | 是 | 否（只读目录） |
| `options-help` | `items[].{id,title,what,recommended,notes}` | 见 YAML | 是 | `notes` 可空 | 只读 `serde_yaml_ng` → `Value` | 是 | 是 | 否（只读帮助） |
| `tweaks-catalog` | `forcedDisabledTisKeys[]` | 28 项安全/过时强禁 | 是 | 否 | 只读字符串数组；Phase 3 前严禁移除安全强禁项 | 是 | 是 | 否（只读守卫） |
| `tweaks-catalog` | `tweaks[].{id,group,target,tisKey?,minBuild?,name,description,detail?,risk,type,options?,defaultValue}` | 74 项（9 分组；已移除 `defender`，新增 `disablePca`；10 项标 `minBuild: 22000`） | 是（`tisKey`/`minBuild`/`detail`/`options` 可选） | 可选键可空 | 只读 `serde_yaml_ng` → `Value`；保留 `legacyTisKey` 与 `forcedDisabledTisKeys` 供只读 `import_legacy_tis_ini` 使用 | 是 | 是 | 否（只读目录） |
| `packs-catalog` | `packs[].{id,name,category,packFilePattern,defaultPackFile,sourceType,firstDesktop,osUpdate,defaultEnabled,description,...}` | 11 项 | 核心键必填 | URL/模式/备注可选 | 只读 `serde_yaml_ng` → `Value`；按 `sourceType` 选填 `repo`/`assetRegex`/`downloadUrl`/`silentArgs`/`msiArgs` | 是 | 是 | 否（只读目录） |
| `toolbox-catalog` | `tools[].{id,name,shortcutName,category,enabled,sourceType,targetSubDir,targetExe,description,...}` | 见 YAML | 核心键必填 | `targetSubDir` 可空 | 只读 `serde_yaml_ng` → `Value`；用户修改写入 `assets/toolbox-custom/toolbox-user.json`，不污染跟踪目录 | 是 | 是 | 仅勾选状态与导入覆盖 |

---

## 4. 本地 JSON 覆盖、运行时配置与 IPC 结构体矩阵

| 所属模块 | 字段路径 | 默认值 | 是否必填 | 是否允许为空 | 序列化与反序列化规则 | 是否向前兼容 | 是否向后兼容 | 是否属于 UI 可编辑字段 |
| :--- | :--- | :--- | :---: | :---: | :--- | :---: | :---: | :---: |
| `toolbox-user.json` | `enabledOverrides.<id>` | `{}` | 否 | 是 | UTF-8 NoBOM JSON 对象（`id -> bool`） | 是 | 是 | 是（工具箱勾选） |
| `toolbox-user.json` | `customTools[]` | `[]` | 否 | 是 | JSON 数组，条目结构对齐 `toolbox-catalog.yaml` | 是 | 是 | 是（通过导入/移除） |
| `custom-packs-manifest.json` | `[].{id,file,title,description,sourceKind?,silentArgs,mainFile,runTiming?,hideWindow?,noWait?,hasVbsWarning?,packMeta?,firstDesktop,osUpdate,importedAt}` | `[]` | 核心键必填 | 可选元数据可空 | UTF-8 NoBOM JSON 数组；保留无 `runTiming` 的旧条目 | 是 | 是 | 是（通过导入/修改/移除） |
| `ModernOpt/config.json` | `meta.{code,version,buildDate}` | 展开后值 | 是 | `version` 可空 | UTF-8 NoBOM + CRLF JSON（Phase 2B 计划补 `eeaRegion.geoId`） | 是 | 是 | 派生生成（只读） |
| `ModernOpt/config.json` | `outDate.*`, `bypass.*`, `features.*`, `eeaRegion.*`, `likeLtsc.*`, `tweaks.*` | 与 Profile + Catalog 对齐 | 是 | 同源 Profile | 派生生成；PS1 读取缺字段须安全判空 | 是 | 是 | 派生生成（只读） |
| `StudioPrefs` | `theme` | `"system"` | 否 | 否 | `#[serde(rename_all = "camelCase", default)]` | 是 | 是 | 是 |
| `StudioPrefs` | `lastWorkspace` | `None` | 否 | 是 | `Option<String>`，启动时优先绑定有效工作区 | 是 | 是 | 是 |
| `StudioPrefs` | `sidebarCollapsed` / `inspectorOpen` / `notificationsEnabled` | `false` / `true` / `true` | 否 | 否 | 布尔 | 是 | 是 | 是 |
| `StudioPrefs` | `proxyMode` | `"auto"` | 否 | 否（无效回退 `auto`） | 旧版缺 `proxyMode` 但 `defaultProxy` 非空时自动迁移为 `"manual"` | 是 | 是 | 是 |
| `StudioPrefs` | `defaultProxy` | `""` | 否 | 是 | 字符串 | 是 | 是 | 是 |
| `StudioPrefs` | `saveProfileSidecar` / `embedProfileInImage` | `true` / `true` | 否 | 否 | 布尔 | 是 | 是 | 是 |
| `StudioPrefs` | `lastProfile` / `ignoredAppUpdateVersion` | `None` | 否 | 是 | `Option<String>` | 是 | 是 | 是 |
| `StudioPrefs` | `windowWidth` / `windowHeight` / `windowX` / `windowY` / `windowMaximized` | `None` / `false` | 否 | 是 | `Option<u32>` / `Option<i32>` / `bool` | 是 | 是 | 自动持久化 |
| `StudioPrefs` | `extra`（未知字段） | `{}` | 否 | 是 | `#[serde(flatten, default)] pub extra: Map<String, Value>`，无损保留未知偏好键 | 是 | 是 | 否（保留） |
| `BuildRequest` | `repoRoot`, `profile`, `isoPath`, `mountedDrive`, `wimPath`, `outputDir`, `workDir`, `dryRun`, `keepWorkDir`, `noProfileSidecar`, `noEmbedProfile`, `runId?` | CLI/Studio 组装 | 核心必填 | `runId`/未用源路径可空 | `#[serde(rename_all = "camelCase")]`；提权 Worker 校验 SHA-256 与 `expected_root`（Phase 2A-3） | 是 | 是（仅内部 IPC） | 派生生成（只读） |
