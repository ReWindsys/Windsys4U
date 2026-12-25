# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `1.x` (`main`) | Yes |

## Security Boundaries & Design Principles

**Windsys For You** operates strictly on offline Windows images and local software packages you supply:

- Source `.iso` / `.wim` / `.esd` files are mounted read-only or extracted to an isolated `work\` folder; originals are never modified.
- Built-in system optimizations never disable `defragsvc` / `ScheduledDefrag` (SSD TRIM), never clear `BootExecute`, never disable the `mpssvc` service, and never patch signed OS files such as `IntegratedServicesRegionPolicySet.json`.
- Target images carry zero `.vbs` scripts; `Show-OutDateWarning.ps1` and `Apply-*Opt.ps1` are plain, auditable PowerShell scripts.
- Elevated builds communicate strictly over local per-run dual unidirectional Windows Named Pipes; closing **Windsys Studio** does not abort or hijack the elevated worker.
- No telemetry, analytics, or credentials are collected or transmitted. Online requests occur only when you explicitly check or download updates from configured upstream URLs in `catalog/`.

## Reporting a Vulnerability

If you discover a security issue (e.g., path traversal in profile/archive handling, unsafe privilege escalation, supply-chain URL mismatch, or arbitrary command injection):

1. **Do not** open a public issue with exploit details.
2. Report privately via GitHub Security Advisories (or contact the repository maintainer directly once published).
3. Include a minimal reproduction, affected version/commit, and expected vs. actual behavior.
