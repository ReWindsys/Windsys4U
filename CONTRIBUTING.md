# Contributing to Windsys For You

Thank you for helping keep this Windows 10/11 offline image customization workflow transparent, modular, and up to date!

## Repository Layout
- `crates/windsys-core/` — Native Rust core engine (`schema`, encoding, tools, profiles, appx, wim_xml, scanner, template, pack_builder, toolbox_builder, importer, offline_reg, progress, proxy, ipc, `pack_manager/` submodules, `wim_engine/` submodules).
- `crates/windsys-cli/` — Native Rust CLI (`windsys-cli.exe`), wrapped by `Build.ps1` and `Update-Packs.ps1`.
- `crates/windsys-deploy/` — Native Win32 GUI takeover launcher (`windsys-takeover`), staged to `runtime/wtdr/WindsysTakeover.exe` (untracked in Git).
- `deploy/` — PowerShell scripts copied into target images (`C:\Windsys_Setup\ModernOpt\`), including `Common-OptLib.ps1`, `Apply-DeployOpt.ps1`, `Apply-DesktopOpt.ps1`, and `Show-OutDateWarning.ps1`.
- `catalog/` — Single source of truth YAML metadata (`appx`, `options-help`, `tweaks`, `packs`, `toolbox`).
- `profiles/` — Read-only built-in YAML presets (`pro-standard.yaml`, `pro-ltsc-like.yaml`).
- `runtime/` — Tracked compact third-party runtime binaries (~7.19 MB total, every file < 2 MB). First-party binaries (`WSHub.exe`, `WebView2Loader.dll`, `WindsysTakeover.exe`) are excluded from Git and built via `scripts/Build-RuntimeBinaries.ps1` or CI/Release.
- `apps/windsys-studio/` — Independent nested open-source Tauri v2 desktop configurator (embeds `windsys-core`).
- `apps/wshub/` — Independent nested open-source Tauri v2 faithful WSHub replacement (~4 MB, zero VBS; static MSVC Release needs no `WebView2Loader.dll`, local MinGW GNU builds ship it).

## Git Workflow & Optional Hooks
See [docs/guides/GIT_WORKFLOW_AND_RELEASE_GUIDE.md](docs/guides/GIT_WORKFLOW_AND_RELEASE_GUIDE.md) for branch strategy, merge policy, Conventional Commits, immutable CalVer tag releases, Dependabot grouping, and GitHub Ruleset status.

- Open all feature, fix, docs, and dependency PRs against **`dev`** (short-lived branches should use **Squash Merge** into `dev`).
- `main` is protected by Ruleset `Protect main` (no direct pushes, force pushes, or branch deletion). Long-lived `dev -> main` release sync PRs **must use a Merge Commit (`--no-ff`)**, never Squash Merge or fast-forward overwrites. Keep `delete_branch_on_merge = false`.

Enable optional local hooks (`.githooks/pre-commit` and `.githooks/commit-msg`):
```powershell
.\scripts\Install-GitHooks.ps1
```

## Engineering Rules
1. **Encoding & EOL discipline** (enforced by `.gitattributes`, `.editorconfig`, and `tests/Test-Workflow.ps1`):
   - All `.ps1` files must be **UTF-8 with BOM** and LF line endings (Windows PowerShell 5.1 Chinese parsing requirement).
   - Generated `WTDR_Config.ini`, `WTDR_SysOpt.ini`, `Windsys.ini`, `unattend.xml`, `.yaml`, `.json`, `.md`, `.rs`, `.ts`, `.tsx`, `.toml`, `.css`, `.html` must be **UTF-8 without BOM** and LF line endings.
   - `Pack_Config.ini`, `@@Pack@@\Config.ini`, and `install*.cmd` wrappers must be **GBK (CodePage 936) + CRLF**; `.bat`/`.cmd` stay CRLF.
2. **Safety invariants**:
   - Never disable `defragsvc` / `ScheduledDefrag` (preserves SSD TRIM) or clear `BootExecute`.
   - Never disable the `mpssvc` service (only firewall profiles).
   - Never modify `IntegratedServicesRegionPolicySet.json` (use pure registry `DeviceRegion`).
   - Never use `/aiR` with `VisualCppRedist_AIO`.
   - Keep zero VBScript (`.vbs`) dependencies in deployed images.
   - Keep built-in presets `profiles/pro-standard.yaml` and `profiles/pro-ltsc-like.yaml` immutable.
3. **Never commit large/local images, virtual disks, secrets, caches, or first-party binaries**: keep `downloads/`, `work/`, `output/`, `tools/`, `target/`, `release_stage/`, `*.iso`, `*.esd`, `*.wim`, `*.vhd*`, `.env*`, custom `profiles/*.yaml`, `apps/*/src-tauri/gen/schemas/`, `runtime/wshub/WSHub.exe`, `runtime/wshub/WebView2Loader.dll`, `runtime/wtdr/WindsysTakeover.exe`, and ignored `assets/` items out of Git.
4. **No hardcoded developer paths in tests or code**: resolve workspace paths via `env!("CARGO_MANIFEST_DIR")` or runtime workspace detection.

## Running Checks Before Opening a PR
```powershell
# Build local first-party runtime binaries (CLI, WindsysTakeover, WSHub)
.\scripts\Build-RuntimeBinaries.ps1

# Static analysis & Rust unit tests
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build frontends first (dist/) so Rust checks run with default features matching CI
Push-Location apps\windsys-studio
npm ci
npm test
npm run build
Pop-Location

Push-Location apps\windsys-studio\src-tauri
cargo clippy --lib -- -D warnings
cargo test --lib
Pop-Location

Push-Location apps\wshub
npm ci
npm run build
Pop-Location

Push-Location apps\wshub\src-tauri
cargo clippy --lib -- -D warnings
cargo test --lib
Pop-Location
# (If running on a clean clone without building dist/ first, pass --no-default-features.)

# Dual-engine PowerShell + CLI integration + hygiene suite
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1

# Version manifest + Cargo.lock consistency
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Set-AppVersion.ps1 -Check
```
When editing `apps/windsys-studio/` or `apps/wshub/` frontend code, also verify `npm run build` and `npx tauri build --no-bundle` and inspect rendered UI screenshots in both dark and light themes.
