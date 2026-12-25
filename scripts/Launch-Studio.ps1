#Requires -Version 5.1
<#
.SYNOPSIS
    Launches Windsys Studio (Tauri v2 desktop configurator) and passes workflow root.
#>
param(
    [switch]$Dev
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent
$env:WINDSYS_FOR_YOU_ROOT = $RepoRoot
$env:WINDSYS_WORKFLOW_ROOT = $RepoRoot

$exeCandidates = @(
    (Join-Path $RepoRoot 'Windsys Studio.exe'),
    (Join-Path $RepoRoot 'windsys-studio.exe'),
    (Join-Path $RepoRoot 'apps\windsys-studio\src-tauri\target\release\windsys-studio.exe'),
    (Join-Path $RepoRoot 'apps\windsys-studio\dist-bin\Windsys Studio.exe'),
    (Join-Path $RepoRoot 'apps\windsys-studio\dist-bin\windsys-studio.exe'),
    (Join-Path $RepoRoot 'apps\windsys-studio\src-tauri\target\debug\windsys-studio.exe')
)

if ($Dev) {
    $studioDir = Join-Path $RepoRoot 'apps\windsys-studio'
    Push-Location -LiteralPath $studioDir
    try {
        & npm.cmd run tauri dev
    } finally {
        Pop-Location
    }
    exit $LASTEXITCODE
}

foreach ($exe in $exeCandidates) {
    if (Test-Path -LiteralPath $exe -PathType Leaf) {
        Write-Host "Starting Windsys Studio: $exe" -ForegroundColor Green
        Start-Process -FilePath $exe -WorkingDirectory $RepoRoot
        exit 0
    }
}

Write-Warning 'Compiled windsys-studio.exe not found yet!'
Write-Host 'To build locally:' -ForegroundColor Yellow
Write-Host '  1) Ensure Node.js LTS & Rust (+ MSVC or MinGW-w64) are installed (see scripts\Install-DevToolchain.ps1)'
Write-Host '  2) cd apps\windsys-studio; npm ci; npm run build; npx tauri build --no-bundle'
Write-Host 'Or download the prebuilt Windsys Studio release binary from GitHub Releases.'
exit 1
