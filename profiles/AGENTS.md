# AGENTS.md — `profiles/` 开发约定

1. **编码与兼容性**：UTF-8 without BOM；须通过 Rust `serde_yaml_ng` 与 `crates/windsys-core/src/profiles.rs` 解析。
2. **品牌与卫生**：使用中性品牌代号（如 `Standard`、`LTSC`），禁止写回旧版发行代号或旧版 .NET Framework 3.5 配置项。
3. **安全默认值**：内置预设必须保持以下基线：`defender: enabled`、`firewall: disabled_profiles`（保留 `mpssvc`）、`builtinSudoMode: inline`、`filterAdminToken: true`、`preventBitLockerAutoEncrypt: true`、`removeRecall: true`、`vcredist.mode: modern_only`、`wshub: true`、`outDateWarning: false`、`eeaRegion.enabled: false`、`output.threads: auto`。
4. **UWP 策略**：始终使用 `appx.mode: keep_selected` + `keepList` + `extraRemoveList`；不要回退到旧式全量黑名单模式，以免误删未来 Win11 新系统依赖。
5. **命名规范**：文件名须满足 `^[A-Za-z0-9._-]+\.yaml$`（与 `Windsys Studio` 的 `is_safe_profile_name` 一致）。
6. **内置模板不可变与自动建分支**：`pro-standard.yaml` 与 `pro-ltsc-like.yaml` 为永久只读内置预设，严禁通过 `Windsys Studio`、`windsys-core` 或其他自动化逻辑原地修改、重命名或删除。用户基于内置预设修改并保存时，自动分叉为 `<base>-<YYMMDD>[-N].yaml` 自定义分支，并在文件首行写入 `# Windsys-Base-Profile: <base>` 记录血缘。`.gitignore` 仅跟踪内置预设，自定义分支仅保留在本地。
