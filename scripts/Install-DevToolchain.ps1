#Requires -Version 5.1
<#
.SYNOPSIS
    Installs development toolchains required to build Windsys Studio (Tauri v2) and WSHub (Rust).
    Uses winget (requires internet; MSVC Build Tools triggers UAC).
#>
$ErrorActionPreference = 'Stop'

Write-Host '=== Windsys For You Developer Toolchain Installer ===' -ForegroundColor Cyan
$pkgs = @(
    @{ Id = 'OpenJS.NodeJS.LTS'; Name = 'Node.js LTS'; Scope = 'user' },
    @{ Id = 'Rustlang.Rustup'; Name = 'Rustup (Rust toolchain)'; Scope = 'user' },
    @{ Id = 'Microsoft.VisualStudio.2022.BuildTools'; Name = 'Visual Studio 2022 C++ Build Tools (for MSVC/Tauri)'; Scope = '' }
)

foreach ($pkg in $pkgs) {
    Write-Host "`n>> Installing $($pkg.Name) ($($pkg.Id))..." -ForegroundColor Yellow
    $argsList = @('install', '--id', $pkg.Id, '--accept-package-agreements', '--accept-source-agreements')
    if ($pkg.Scope) { $argsList += @('--scope', $pkg.Scope) }
    if ($pkg.Id -eq 'Microsoft.VisualStudio.2022.BuildTools') {
        $argsList += @('--override', '--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
    }
    & winget @argsList
}

Write-Host "`nDone. Restart your terminal and verify with: node -v; rustc -V; cargo -V" -ForegroundColor Green
Write-Host "Note: MSVC builds statically link CRT (+crt-static) and WebView2LoaderStatic.lib (no WebView2Loader.dll or VCRUNTIME140.dll required)." -ForegroundColor Cyan
