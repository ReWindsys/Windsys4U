#Requires -Version 5.1
<#
.SYNOPSIS
    Builds first-party runtime binaries (windsys-cli.exe, WindsysTakeover.exe, and WSHub.exe)
    from source and stages WindsysTakeover.exe / WSHub.exe into runtime/ without tracking
    compiled binaries in Git.
#>
param(
    [switch]$SkipCli,
    [switch]$SkipTakeover,
    [switch]$SkipWshHub
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent

function Invoke-Checked {
    param(
        [Parameter(Mandatory)][string]$Label,
        [Parameter(Mandatory)][scriptblock]$Command
    )
    Write-Host "`n>> $Label" -ForegroundColor Cyan
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Label failed with exit code $LASTEXITCODE"
    }
}

Push-Location -LiteralPath $RepoRoot
try {
    $hostInfo = (& rustc -vV | Select-String '^host:' | Select-Object -First 1).ToString()
    $isMsvc = $hostInfo -match 'msvc'
    if ($isMsvc) {
        Write-Host "Toolchain: MSVC static CRT (+crt-static) & WebView2LoaderStatic.lib (no WebView2Loader.dll required)" -ForegroundColor Green
    } else {
        Write-Host "Toolchain: $hostInfo (MinGW GNU builds ship runtime\wshub\WebView2Loader.dll alongside WSHub.exe)" -ForegroundColor Yellow
    }

    if (-not $SkipCli) {
        Invoke-Checked 'Build windsys-cli (release)' {
            & cargo build --release -p windsys-cli
        }
    }

    if (-not $SkipTakeover) {
        Invoke-Checked 'Build windsys-deploy / WindsysTakeover (release)' {
            & cargo build --release -p windsys-deploy
        }
        $takeoverSrc = Join-Path $RepoRoot 'target\release\windsys-takeover.exe'
        $wtdrDir = Join-Path $RepoRoot 'runtime\wtdr'
        if (-not (Test-Path -LiteralPath $wtdrDir)) {
            New-Item -ItemType Directory -Path $wtdrDir -Force | Out-Null
        }
        Copy-Item -LiteralPath $takeoverSrc -Destination (Join-Path $wtdrDir 'WindsysTakeover.exe') -Force
        Write-Host "Staged runtime\wtdr\WindsysTakeover.exe" -ForegroundColor Green
    }

    if (-not $SkipWshHub) {
        $wshubAppDir = Join-Path $RepoRoot 'apps\wshub'
        Push-Location -LiteralPath $wshubAppDir
        try {
            if (-not (Test-Path -LiteralPath (Join-Path $wshubAppDir 'node_modules'))) {
                Invoke-Checked 'Install WSHub frontend dependencies (npm ci)' {
                    & npm.cmd ci
                }
            }
            Invoke-Checked 'Build WSHub frontend (npm run build)' {
                & npm.cmd run build
            }
            Invoke-Checked 'Build WSHub Tauri binary (npx tauri build --no-bundle)' {
                & npx.cmd tauri build --no-bundle
            }
        } finally {
            Pop-Location
        }

        $wshubReleaseDir = Join-Path $wshubAppDir 'src-tauri\target\release'
        $wshubExeSrc = Join-Path $wshubReleaseDir 'wshub.exe'
        $wshubDllSrc = Join-Path $wshubReleaseDir 'WebView2Loader.dll'
        $wshubDstDir = Join-Path $RepoRoot 'runtime\wshub'
        if (-not (Test-Path -LiteralPath $wshubDstDir)) {
            New-Item -ItemType Directory -Path $wshubDstDir -Force | Out-Null
        }
        Copy-Item -LiteralPath $wshubExeSrc -Destination (Join-Path $wshubDstDir 'WSHub.exe') -Force
        $wshubDllDst = Join-Path $wshubDstDir 'WebView2Loader.dll'
        if (Test-Path -LiteralPath $wshubDllSrc -PathType Leaf) {
            Copy-Item -LiteralPath $wshubDllSrc -Destination $wshubDllDst -Force
            Write-Host "Staged runtime\wshub\WSHub.exe + WebView2Loader.dll (GNU build)" -ForegroundColor Green
        } else {
            if (Test-Path -LiteralPath $wshubDllDst -PathType Leaf) {
                Remove-Item -LiteralPath $wshubDllDst -Force
            }
            Write-Host "Staged runtime\wshub\WSHub.exe (static MSVC build)" -ForegroundColor Green
        }
    }

    Write-Host "`nAll requested runtime binaries built successfully." -ForegroundColor Green
} finally {
    Pop-Location
}
