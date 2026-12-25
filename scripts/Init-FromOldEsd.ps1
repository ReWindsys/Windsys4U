#Requires -Version 5.1
<#
.SYNOPSIS
    One-time read-only asset migration from a legacy Windsys ESD image for Windsys For You (self-contained, no engine/ dependency).
    Extracts WTDR, WSHub, TIS, Deploying_Helper, kept legacy packs, modernized Win32Calc (zero VBS),
    preserved toolbox items (strictly filtering out all banned/obsolete/BSOD-risk tools),
    and fallback Intel RST-VMD driver.
#>
param(
    [string]$SourceEsd = (Join-Path (Split-Path -Path $PSScriptRoot -Parent) 'Windsys_Win11_X64_Pro_Owari_22631.3374_240401.esd'),
    [switch]$IncludeLegacyWshHub,
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent

function Initialize-InitCodePages {
    if ($PSVersionTable.PSVersion.Major -ge 6) {
        try {
            $pt = [System.Type]::GetType('System.Text.CodePagesEncodingProvider, System.Text.Encoding.CodePages')
            if ($null -eq $pt) {
                Add-Type -AssemblyName 'System.Text.Encoding.CodePages' -ErrorAction SilentlyContinue
                $pt = [System.Type]::GetType('System.Text.CodePagesEncodingProvider, System.Text.Encoding.CodePages')
            }
            if ($null -ne $pt) {
                $prop = $pt.GetProperty('Instance', [System.Reflection.BindingFlags]'Public, Static')
                if ($null -ne $prop) { [System.Text.Encoding]::RegisterProvider($prop.GetValue($null)) }
            }
        } catch { }
    }
}

function Write-InitTextGbk {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$Content)
    Initialize-InitCodePages
    $parent = Split-Path -Path $Path -Parent
    if ($parent -and -not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    $norm = $Content -replace "\r?\n", "`r`n"
    [System.IO.File]::WriteAllText($Path, $norm, [System.Text.Encoding]::GetEncoding(936))
}

function Find-InitSevenZip {
    param([string]$Root)
    $cmd = Get-Command '7z.exe' -ErrorAction SilentlyContinue
    foreach ($c in @(
        (Join-Path $Root 'tools\7zip\7z.exe'),
        $(if ($cmd) { $cmd.Source } else { $null }),
        'C:\Program Files\7-Zip\7z.exe',
        'C:\Program Files (x86)\7-Zip\7z.exe'
    )) {
        if (-not [string]::IsNullOrWhiteSpace($c) -and (Test-Path -LiteralPath $c -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $c).Path
        }
    }
    return $null
}

function New-InitWtdrPack {
    param(
        [Parameter(Mandatory)][string]$StageDir,
        [Parameter(Mandatory)][string]$OutputPackPath,
        [Parameter(Mandatory)][string]$Title,
        [Parameter(Mandatory)][string]$SevenZipPath,
        [string]$Sys = '',
        [string]$Arch = 'X64',
        [string]$ApplyPath = '',
        [string[]]$AfterTasks = @()
    )
    $metaDir = Join-Path $StageDir '@@Pack@@'
    New-Item -ItemType Directory -Path $metaDir -Force | Out-Null
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add('[Pack]')
    $lines.Add('ConfigVer=2')
    $lines.Add("Title=$Title")
    $lines.Add("Sys=$Sys")
    $lines.Add("Arch=$Arch")
    $lines.Add("Apply_Path=$ApplyPath")
    $lines.Add('RunTiming=')
    $lines.Add('SetupPath=')
    $lines.Add('[Pack.Before]')
    $lines.Add('[Pack.After]')
    $idx = 1
    foreach ($at in $AfterTasks) {
        if (-not [string]::IsNullOrWhiteSpace($at)) { $lines.Add("Task$idx=$at"); $idx++ }
    }
    Write-InitTextGbk -Path (Join-Path $metaDir 'Config.ini') -Content (($lines -join "`r`n") + "`r`n")
    if (Test-Path -LiteralPath $OutputPackPath) { Remove-Item -LiteralPath $OutputPackPath -Force }
    Push-Location -LiteralPath $StageDir
    try {
        & $SevenZipPath a -t7z -mx=5 -y "$OutputPackPath" '*' | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "7-Zip failed creating pack '$OutputPackPath' (exit $LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
}

$7z = Find-InitSevenZip -Root $RepoRoot
if (-not $7z) {
    throw '7z.exe not found! Install 7-Zip or place portable 7z.exe in tools\7zip\.'
}
if (-not (Test-Path -LiteralPath $SourceEsd -PathType Leaf)) {
    throw "Source ESD not found: $SourceEsd"
}

$assetsDir = Join-Path $RepoRoot 'assets'
$coreDir = Join-Path $assetsDir 'core'
$packsDir = Join-Path $assetsDir 'packs'
$legacyToolDir = Join-Path $assetsDir 'toolbox-legacy'
$driversDir = Join-Path $assetsDir 'drivers\Intel_RST_VMD_Legacy'
$customOverlayDir = Join-Path $assetsDir 'custom-overlay'
$tempDir = Join-Path $RepoRoot "work\_esd_migrate_$(Get-Date -Format 'yyyyMMdd_HHmmss')"

foreach ($d in @($packsDir, $legacyToolDir, $driversDir, $customOverlayDir, $tempDir)) {
    New-Item -ItemType Directory -Path $d -Force | Out-Null
}

# Banned items strictly excluded from migration
$BannedNames = @(
    'gugugu.7z',
    'OneDriveSetup.exe',
    'AnyDesk.exe',
    'winmaster.exe',
    'openIe.vbs',
    'Hrsword',
    'WDControl.exe',
    'WUControl.exe',
    'WPD',
    'WUMT',
    'EnableTelemetry.exe'
)

try {
    Write-Host '=== Windsys Legacy ESD Asset Migration (Read-Only) ===' -ForegroundColor Cyan
    Write-Host "Source ESD: $SourceEsd" -ForegroundColor Gray
    Write-Host "Using 7-Zip: $7z" -ForegroundColor Gray

    Write-Host "`n[1/4] Extracting core runtime files and packs from ESD..." -ForegroundColor Yellow
    $extractTargets = @(
        '1\Windsys_Setup\WTDR\WTDR.exe',
        '1\Windsys_Setup\WTDR\Wallpaper.jpg',
        '1\Windsys_Setup\WTDR\WTDR.Pack\WTDR.Pack.exe',
        '1\Windsys_Setup\tis\tis.exe',
        '1\Windsys_Setup\Other\Deploying_Helper.exe',
        '1\Windsys_Setup\Privacy\OOSU10.exe',
        '1\Windsys_Setup\Privacy\ooshutup10.cfg',
        '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\DirectX_Redist_(June 2010)_Pack.7z',
        '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\Notepad_Open_Pack.7z',
        '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\UserDirChanger_Pack.7z',
        '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\Win32Calc_X64_Pack.7z',
        '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\7Zip-2301_X64_Pack.7z',
        '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\WindsysTool_230507_Win11_X64_Pack.7z',
        '1\Windows\System32\DriverStore\FileRepository\iastorvd.inf_amd64_346bd04e375689ec\*'
    )
    if ($IncludeLegacyWshHub) {
        $extractTargets += '1\Program Files\WSHub\*'
    }
    & $7z x -y "-o$tempDir" "$SourceEsd" @extractTargets | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "7-Zip extraction from ESD failed (exit $LASTEXITCODE)" }

    Write-Host '[2/4] Populating runtime/ ...' -ForegroundColor Yellow
    $rtDir = Join-Path $RepoRoot 'runtime'
    foreach ($sub in @('wtdr', 'tis', 'other', 'privacy', 'reg', 'wshub')) {
        New-Item -ItemType Directory -Path (Join-Path $rtDir $sub) -Force | Out-Null
    }
    Copy-Item -LiteralPath (Join-Path $tempDir '1\Windsys_Setup\WTDR\WTDR.exe') -Destination (Join-Path $rtDir 'wtdr\WTDR.exe') -Force
    Copy-Item -LiteralPath (Join-Path $tempDir '1\Windsys_Setup\WTDR\Wallpaper.jpg') -Destination (Join-Path $rtDir 'wtdr\Wallpaper.jpg') -Force
    Copy-Item -LiteralPath (Join-Path $tempDir '1\Windsys_Setup\WTDR\WTDR.Pack\WTDR.Pack.exe') -Destination (Join-Path $rtDir 'wtdr\WTDR.Pack.exe') -Force
    Copy-Item -LiteralPath (Join-Path $tempDir '1\Windsys_Setup\tis\tis.exe') -Destination (Join-Path $rtDir 'tis\tis.exe') -Force
    Copy-Item -LiteralPath (Join-Path $tempDir '1\Windsys_Setup\Other\Deploying_Helper.exe') -Destination (Join-Path $rtDir 'other\Deploying_Helper.exe') -Force
    Copy-Item -LiteralPath (Join-Path $tempDir '1\Windsys_Setup\Privacy\OOSU10.exe') -Destination (Join-Path $rtDir 'privacy\OOSU10.exe') -Force
    Copy-Item -LiteralPath (Join-Path $tempDir '1\Windsys_Setup\Privacy\ooshutup10.cfg') -Destination (Join-Path $rtDir 'privacy\ooshutup10.cfg') -Force

    if ($IncludeLegacyWshHub -and (Test-Path -LiteralPath (Join-Path $tempDir '1\Program Files\WSHub'))) {
        New-Item -ItemType Directory -Path $coreDir -Force | Out-Null
        & robocopy.exe (Join-Path $tempDir '1\Program Files\WSHub') (Join-Path $coreDir 'WSHub') /E /NFL /NDL /NJH /NJS | Out-Null
        if ($LASTEXITCODE -ge 8) { throw 'Failed copying legacy WSHub' }
    }

    $rstSrc = Join-Path $tempDir '1\Windows\System32\DriverStore\FileRepository\iastorvd.inf_amd64_346bd04e375689ec'
    if (Test-Path -LiteralPath $rstSrc) {
        & robocopy.exe $rstSrc $driversDir /E /NFL /NDL /NJH /NJS | Out-Null
    }

    $old7zPack = Join-Path $tempDir '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\7Zip-2301_X64_Pack.7z'
    $extTmp = Join-Path $tempDir 'ext_7z'
    New-Item -ItemType Directory -Path $extTmp -Force | Out-Null
    & $7z e -y "-o$extTmp" "$old7zPack" 'ext.reg' -r | Out-Null
    if (Test-Path -LiteralPath (Join-Path $extTmp 'ext.reg')) {
        Copy-Item -LiteralPath (Join-Path $extTmp 'ext.reg') -Destination (Join-Path $RepoRoot 'runtime\reg\7zip_ext.reg') -Force
    }

    Write-Host '[3/4] Migrating legacy packs and modernizing Win32Calc (removing VBScript)...' -ForegroundColor Yellow
    foreach ($pk in @('DirectX_Redist_(June 2010)_Pack.7z', 'Notepad_Open_Pack.7z', 'UserDirChanger_Pack.7z')) {
        $srcPk = Join-Path $tempDir "1\Windsys_Setup\WTDR\WTDR.Pack\Pack\$pk"
        $dstPk = Join-Path $packsDir $pk
        if ((Test-Path -LiteralPath $srcPk) -and ($Force -or -not (Test-Path -LiteralPath $dstPk))) {
            Copy-Item -LiteralPath $srcPk -Destination $dstPk -Force
        }
    }

    $calcSrc = Join-Path $tempDir '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\Win32Calc_X64_Pack.7z'
    $calcStage = Join-Path $tempDir 'win32calc_stage'
    New-Item -ItemType Directory -Path $calcStage -Force | Out-Null
    & $7z x -y "-o$calcStage" "$calcSrc" | Out-Null
    Get-ChildItem -LiteralPath $calcStage -Recurse -Filter '*.vbs' -File | Remove-Item -Force
    $calcMeta = Join-Path $calcStage '@@Pack@@'
    New-Item -ItemType Directory -Path $calcMeta -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $RepoRoot 'deploy\Create-Win32CalcShortcut.ps1') -Destination (Join-Path $calcMeta 'Create-Win32CalcShortcut.ps1') -Force
    $calcCmdContent = "@echo off`r`npowershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"%~dp0Create-Win32CalcShortcut.ps1`"`r`n"
    Write-InitTextGbk -Path (Join-Path $calcMeta 'Create-Win32CalcShortcut.cmd') -Content $calcCmdContent
    $calcAfter = @('R|Create-Win32CalcShortcut.cmd||1')
    if (Test-Path -LiteralPath (Join-Path $calcMeta 'Win32Calc_x64.reg')) {
        $calcAfter += 'R|Win32Calc_x64.reg'
    }
    New-InitWtdrPack -StageDir $calcStage -OutputPackPath (Join-Path $packsDir 'Win32Calc_X64_Pack.7z') `
        -Title 'Win32 经典计算器 (无VBS)' -SevenZipPath $7z -Sys 'Win10,Win11' -Arch 'X64' `
        -ApplyPath '%SystemDrive%\' -AfterTasks $calcAfter

    Write-Host '[4/4] Extracting WindsysTool legacy archive (strictly filtering banned tools)...' -ForegroundColor Yellow
    $wtPack = Join-Path $tempDir '1\Windsys_Setup\WTDR\WTDR.Pack\Pack\WindsysTool_230507_Win11_X64_Pack.7z'
    $wtStage = Join-Path $tempDir 'wt_stage'
    New-Item -ItemType Directory -Path $wtStage -Force | Out-Null
    & $7z x -y "-o$wtStage" "$wtPack" 'Program Files\WindsysTool\*' | Out-Null

    if (Test-Path -LiteralPath $legacyToolDir) { Remove-Item -LiteralPath $legacyToolDir -Recurse -Force }
    New-Item -ItemType Directory -Path $legacyToolDir -Force | Out-Null

    $wtItems = Get-ChildItem -LiteralPath (Join-Path $wtStage 'Program Files\WindsysTool') -Force
    $kept = 0
    $dropped = New-Object System.Collections.Generic.List[string]
    foreach ($it in $wtItems) {
        if ($it.Name -eq 'desktop.ini' -or $it.Name -eq 'ico' -or $it.Name -eq 'SuperfetchSet.bat') {
            $dropped.Add($it.Name); continue
        }
        $isBanned = $false
        foreach ($bn in $BannedNames) {
            if ($it.Name -ieq $bn) { $isBanned = $true; break }
        }
        if ($isBanned) { $dropped.Add($it.Name); continue }
        Copy-Item -LiteralPath $it.FullName -Destination (Join-Path $legacyToolDir $it.Name) -Recurse -Force
        $kept++
    }

    $leaked = @($BannedNames | Where-Object { Test-Path -LiteralPath (Join-Path $legacyToolDir $_) })
    if ($leaked.Count -gt 0) {
        throw "Audit FAILED: banned items leaked into toolbox-legacy: $($leaked -join ', ')"
    }

    Write-Host "`n=== Migration Complete & Audited ===" -ForegroundColor Green
    Write-Host "  Runtime dir     -> $rtDir" -ForegroundColor Cyan
    Write-Host "  Legacy packs    -> $packsDir (Win32Calc rebuilt without VBS)" -ForegroundColor Cyan
    Write-Host "  Toolbox kept    -> $kept items in $legacyToolDir" -ForegroundColor Cyan
    Write-Host "  Toolbox dropped -> $($dropped -join ', ')" -ForegroundColor DarkGray
    Write-Host "  Fallback driver -> $driversDir" -ForegroundColor Cyan
    Write-Host "  Banned-item audit -> PASS (0 leaked)" -ForegroundColor Green
} finally {
    if (Test-Path -LiteralPath $tempDir) {
        Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
