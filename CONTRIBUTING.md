# Contributing to Windsys For You

Thank you for helping keep this Windows 11 offline image customization workflow transparent, modular, and up to date!

## Repository Layout
- `crates/windsys-core/` — Native Rust core engine (15 modules: encoding, tools, profiles, appx, wim_xml, scanner, template, pack_builder, toolbox_builder, importer, pack_manager, offline_reg, progress, wim_engine, ipc).
- `crates/windsys-cli/` — Native Rust CLI (`windsys-cli.exe`), wrapped by `Build.ps1` and `Update-Packs.ps1`.
- `deploy/` — PowerShell scripts copied into target images (`C:\Windsys_Setup\ModernOpt\`), including `Show-OutDateWarning.ps1`.
- `catalog/` — Single source of truth YAML metadata (`appx`, `options-help`, `tweaks`, `packs`, `toolbox`).
- `profiles/` — Read-only built-in YAML presets (`pro-standard.yaml`, `pro-ltsc-like.yaml`).
- `runtime/` — Tracked compact runtime binaries (~11.86 MB total, every file < 5 MB).
- `apps/windsys-studio/` — Independent nested open-source Tauri v2 desktop configurator (embeds `windsys-core`).
- `apps/wshub/` — Independent nested open-source Tauri v2 faithful WSHub replacement (~4 MB, zero VBS; static MSVC Release needs no `WebView2Loader.dll`, local MinGW GNU builds ship it).

## Engineering Rules
1. **Encoding discipline**:
   - All `.ps1` files must be **UTF-8 with BOM** (Windows PowerShell 5.1 Chinese parsing requirement).
   - Generated `WTDR_Config.ini`, `WTDR_SysOpt.ini`, `tis\config.ini`, `Windsys.ini`, `unattend.xml`, `.yaml`, `.json`, `.md`, `.rs`, `.ts`, `.tsx`, `.toml` must be **UTF-8 without BOM**.
   - `Pack_Config.ini`, `@@Pack@@\Config.ini`, and `install*.cmd` wrappers must be **GBK (CodePage 936) + CRLF**.
2. **Safety invariants**:
   - Never disable `defragsvc` / `ScheduledDefrag` (preserves SSD TRIM) or clear `BootExecute`.
   - Never disable the `mpssvc` service (only firewall profiles).
   - Never modify `IntegratedServicesRegionPolicySet.json` (use pure registry `DeviceRegion`).
   - Never use `/aiR` with `VisualCppRedist_AIO`.
   - Keep zero VBScript (`.vbs`) dependencies in deployed images.
   - Keep built-in presets `profiles/pro-standard.yaml` and `profiles/pro-ltsc-like.yaml` immutable.
3. **Never commit large/local images, caches, or user imports**: keep `downloads/`, `work/`, `output/`, `tools/`, `target/`, `*.iso`, `*.esd`, `*.wim`, custom `profiles/*.yaml`, `apps/*/src-tauri/gen/schemas/`, and everything in `assets/` (except the ~5.84 MB of essential tracked base assets listed in `.gitignore` and `THIRD_PARTY_NOTICES.md`) ignored.
4. **No hardcoded developer paths in tests or code**: resolve workspace paths via `env!("CARGO_MANIFEST_DIR")` or runtime workspace detection.

## Running Checks Before Opening a PR
```powershell
# Rust core workspace tests
cargo test --workspace

# Windsys Studio Rust backend tests (works on clean clones before building dist/)
Push-Location apps\windsys-studio\src-tauri; cargo test --lib --no-default-features; Pop-Location

# Dual-engine PowerShell + CLI integration + hygiene suite
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1
pwsh -NoProfile -ExecutionPolicy Bypass -File .\tests\Test-Workflow.ps1
```
When editing `apps/windsys-studio/` or `apps/wshub/` frontend code, also verify `npm run build` and `npx tauri build --no-bundle` and inspect rendered UI screenshots in both dark and light themes.
