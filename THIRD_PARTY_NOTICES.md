# Third-Party Notices

**Windsys For You** contains MIT-licensed Rust core crates, workflow scripts, catalogs, `Windsys Studio`, and `WSHub`.

## Tracked Third-Party Binaries in `runtime/` (~11.86 MB total, every file < 5 MB)

| Component | Path | Upstream / License & Redistribution Note |
| :--- | :--- | :--- |
| **WTDR / WTDR.Pack** | `runtime/wtdr/` | Third-party deployment & package applier from the WTDR project ([`whatk233/WTDR-Docs`](https://github.com/whatk233/WTDR-Docs)). Distributed as-is solely for workflow compatibility; copyrights belong to its original author. |
| **Deploying_Helper** | `runtime/other/` | Third-party legacy helper binary from the original Windsys project. Copyrights belong to its original author. (The legacy `OutDate.exe` has been removed and replaced by open-source `deploy/Show-OutDateWarning.ps1`.) |
| **TIS (`tis.exe`)** | *(retired in Phase 3 M3)* | Previously bundled from [`https://github.com/whatk233/tis`](https://github.com/whatk233/tis) (GPLv3). Completely retired and no longer shipped in `runtime/`; all rules are now implemented natively in `crates/windsys-core/src/offline_reg.rs` and `deploy/*.ps1`, with read-only legacy INI import analysis provided by `windsys-cli import tis-ini`. |
| **O&O ShutUp10++** | `runtime/privacy/` | Proprietary freeware privacy utility (`OOSU10.exe`, 1.82 MB signed edition) by O&O Software GmbH ([`https://www.oo-software.com/en/shutup10`](https://www.oo-software.com/en/shutup10)). Optional and disabled by default (`runOOSU10: false`). Copyrights and redistribution terms belong to O&O Software GmbH; users or redistributors who prefer not to bundle third-party freeware may remove `runtime/privacy/OOSU10.exe` and obtain it directly from the official site. |

## Tracked Essential Assets in `assets/` (~5.84 MB total)

| Component | Path | Upstream / License Note |
| :--- | :--- | :--- |
| **Intel RST VMD Legacy Driver** | `assets/drivers/Intel_RST_VMD_Legacy/` | Intel Rapid Storage Technology VMD storage controller driver (`iaStorVD.inf/.sys/.cat`, `RstMwService.exe`, `RstMwEventLogMsg.dll`). Copyright © Intel Corporation; distributed unmodified for Windows PE/Setup NVMe disk visibility. |
| **Notepad_Open_Pack.7z** | `assets/packs/Notepad_Open_Pack.7z` | Lightweight registry context-menu WTDR.Pack ("Open with Notepad") from the original Windsys workflow. |
| **UserDirChanger_Pack.7z** | `assets/packs/UserDirChanger_Pack.7z` | Third-party first-desktop user directory migration utility WTDR.Pack (`UserDirChanger`). Copyrights belong to its original author. |
| **DriveLetterNote.exe** | `assets/toolbox-legacy/DriveLetterNote.exe` | Companion drive-letter recording helper for WTDR drive-letter restoration. Copyrights belong to its original author. |
| **DnsClear.bat** | `assets/toolbox-legacy/DnsClear.bat` | Simple batch script (`ipconfig /flushdns`) for flushing local DNS cache. |

> Note: `Win32Calc_X64_Pack.7z` contains copyrighted Microsoft calculator binaries and is **excluded from Git tracking** (see `.gitignore`). It can be extracted locally from an existing reference ESD via `scripts/Init-FromOldEsd.ps1` or packaged into the optional `WindsysTools+` Release attachment via `scripts/Pack-WindsysToolsPlus.ps1`.

## Dynamically Downloaded External Tools & Packages (NOT stored in Git)

- **wimlib-imagex** (`https://wimlib.net/`) — GPLv3 / LGPLv3
- **7-Zip** (`https://github.com/ip7z/7zip`) — LGPL / BSD
- **VisualCppRedist AIO** (`https://github.com/abbodi1406/vcredist`)
- **OpenHashTab** (`https://github.com/namazso/OpenHashTab`) — GPLv3
- **ImageGlass** (`https://github.com/d2phap/ImageGlass`) — GPLv3
- **Google Chrome** / **PotPlayer** (optional, disabled by default) — respective proprietary licenses
- Optional toolbox items listed in `catalog/toolbox-catalog.yaml` remain under their respective upstream licenses.

## Open-Source Libraries & Frameworks

Open-source crates and frontend dependencies used by `crates/`, `apps/windsys-studio/`, and `apps/wshub/` are distributed under their respective permissive licenses (MIT / Apache-2.0 / BSD), including `tauri`, `tokio`, `reqwest`, `serde`, `serde_json`, `serde_yaml_ng`, `quick-xml`, `clap`, `windows-sys`, `windows`, `react`, `@radix-ui/*`, `lucide-react`, `tailwindcss`, `vite`, and `typescript`.
