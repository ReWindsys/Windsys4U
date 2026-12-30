#Requires -Version 5.1
<#
.SYNOPSIS
    Packages Git-ignored offline, anti-scrape, and legacy tools plus DirectX 9 and Win32Calc
    into the versionless WindsysTools+ companion .zip archive (output\WindsysToolsPlus.zip).
    The ZIP preserves exact root-relative assets\... paths matching the core release archive
    hierarchy so users can extract it directly into the Windsys For You root directory.
#>
param(
    [string]$OutputPath = '',
    [switch]$OfflineOnly
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent
if ([string]::IsNullOrWhiteSpace($OutputPath)) {
    $OutputPath = Join-Path $RepoRoot 'output\WindsysToolsPlus.zip'
} elseif (-not [System.IO.Path]::IsPathRooted($OutputPath)) {
    $OutputPath = [System.IO.Path]::GetFullPath((Join-Path (Get-Location).Path $OutputPath))
}

function Get-SevenZipExe {
    $cmd = Get-Command '7z.exe' -ErrorAction SilentlyContinue
    foreach ($c in @(
        (Join-Path $RepoRoot 'tools\7zip\7z.exe'),
        $(if ($cmd) { $cmd.Source } else { $null }),
        'C:\Program Files\7-Zip\7z.exe',
        'C:\Program Files (x86)\7-Zip\7z.exe'
    )) {
        if (-not [string]::IsNullOrWhiteSpace($c) -and (Test-Path -LiteralPath $c -PathType Leaf)) { return $c }
    }
    throw '7z.exe not found! Install 7-Zip first.'
}

function Get-WindsysCliExe {
    $candidates = @(
        (Join-Path $RepoRoot 'target\release\windsys-cli.exe'),
        (Join-Path $RepoRoot 'windsys-cli.exe'),
        (Join-Path $RepoRoot 'bin\windsys-cli.exe'),
        (Join-Path $RepoRoot 'target\debug\windsys-cli.exe')
    )
    $existing = @($candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | ForEach-Object { Get-Item -LiteralPath $_ })
    if ($existing.Count -eq 0) {
        throw 'windsys-cli.exe not found! Build it with: cargo build --release -p windsys-cli'
    }
    $releasePool = @($existing | Where-Object { $_.FullName -notlike '*\target\debug\*' })
    $pool = if ($releasePool.Count -gt 0) { $releasePool } else { $existing }
    return ($pool | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1).FullName
}

$7z = Get-SevenZipExe
$cliExe = Get-WindsysCliExe
$manifestArgs = @('--repo-root', $RepoRoot, 'tools-plus-manifest', '--json')
if ($OfflineOnly) {
    $manifestArgs += '--offline-only'
}
$manifestRaw = & $cliExe @manifestArgs
if ($LASTEXITCODE -ne 0) {
    throw "windsys-cli tools-plus-manifest failed (exit $LASTEXITCODE)"
}
$manifest = ($manifestRaw | Select-Object -Last 1) | ConvertFrom-Json
$targets = New-Object 'System.Collections.Generic.List[string]'
foreach ($relPath in @($manifest.allPaths)) {
    if (-not [string]::IsNullOrWhiteSpace([string]$relPath)) {
        $targets.Add([string]$relPath)
    }
}

if ($targets.Count -eq 0) {
    throw 'No WindsysTools+ offline/legacy asset entries found to package.'
}

$outDir = Split-Path -Path $OutputPath -Parent
if ($outDir -and -not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}
if (Test-Path -LiteralPath $OutputPath) {
    Remove-Item -LiteralPath $OutputPath -Force
}

Write-Host "Packaging WindsysTools+ ($($targets.Count) entries) -> $OutputPath" -ForegroundColor Cyan
Push-Location -LiteralPath $RepoRoot
try {
    & $7z a -tzip -mcu=on -mx=5 -mmt=on "$OutputPath" @targets
    if ($LASTEXITCODE -ne 0) {
        throw "7-Zip packaging failed (exit $LASTEXITCODE)"
    }
} finally {
    Pop-Location
}

$fi = Get-Item -LiteralPath $OutputPath
$hash = (Get-FileHash -LiteralPath $OutputPath -Algorithm SHA256).Hash
Write-Host ("Done: {0} ({1:N2} MB, {2} bytes)" -f $fi.FullName, ($fi.Length / 1MB), $fi.Length) -ForegroundColor Green
Write-Host "SHA256=$hash" -ForegroundColor Green
