> **分支提示**：日常变更与依赖升级 PR 请默认提交至 **`dev`** 分支（推荐 Squash Merge 合入 `dev`）；长期分支 `dev → main` 发版同步请使用 **Merge Commit（真合并）**，切勿使用 Squash Merge。

## 变更摘要
简要说明本次 PR 的目的与主要改动。

## 关联 Issue
Closes #

## 变更类型
- [ ] Bug 修复
- [ ] 新功能
- [ ] 目录数据更新（`catalog/`）
- [ ] UI / 桌面端优化（`apps/windsys-studio/` / `apps/wshub/`）
- [ ] 文档 / CI 维护

## 开源与安全自检清单
- [ ] 所有 `.ps1` 文件保持 **UTF-8 with BOM**；其他源码/配置/文档保持 **UTF-8 without BOM**；`Pack_Config.ini`/`install*.cmd` 保持 **GBK + CRLF**
- [ ] 未改动 `profiles/pro-standard.yaml`、`profiles/pro-ltsc-like.yaml` 基线安全性，未提交任何镜像/缓存/本地分支
- [ ] 未引入旧版危险优化（不禁用 `defragsvc`/`mpssvc`、不改 `IntegratedServicesRegionPolicySet.json`、不用 VC++ `/aiR`、零 `.vbs`）
- [ ] 已通过 `cargo test --workspace`、`apps/windsys-studio` 的 `npm test`、双 Tauri 应用 `src-tauri` 的 `cargo test --lib`（构建 `dist/` 后默认特性）以及 PS 5.1 / PS 7 双引擎 `tests/Test-Workflow.ps1`
- [ ] 若改动前端 UI，已附深色/浅色主题实机截图
