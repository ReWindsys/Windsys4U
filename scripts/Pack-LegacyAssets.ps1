#Requires -Version 5.1
<#
.SYNOPSIS
    Packages Git-ignored ESD-extracted legacy assets for optional GitHub Release attachment.
    Outputs output\Windsys-For-You-Legacy-Assets.7z preserving relative assets\... paths so
    users can extract directly into the Windsys For You root directory.
#>
param(
    [string]$OutputPath = '',
    [switch]$IncludeAllLegacy
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent
if ([string]::IsNullOrWhiteSpace($OutputPath)) {
    $OutputPath = Join-Path $RepoRoot 'output\Windsys-For-You-Legacy-Assets.7z'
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

$7z = Get-SevenZipExe
$targets = New-Object 'System.Collections.Generic.List[string]'

# Git-ignored ESD-extracted core packs (DirectX 9 & Win32Calc)
foreach ($packRel in @(
    'assets\packs\DirectX_Redist_(June 2010)_Pack.7z',
    'assets\packs\Win32Calc_X64_Pack.7z'
)) {
    $packFull = Join-Path $RepoRoot $packRel
    if (Test-Path -LiteralPath $packFull -PathType Leaf) {
        $targets.Add($packRel)
    }
}

# Filter assets/toolbox-legacy/ by catalog/toolbox-catalog.yaml so only offline (esd_legacy)
# and anti-scrape (scrapeOnly: true) tools are packaged, excluding Git-tracked essentials
# and online-updatable tools (which are fetched fresh by Update-Packs / Studio Update Center).
$trackedLegacy = @('DriveLetterNote.exe', 'DnsClear.bat')
$legacyDir = Join-Path $RepoRoot 'assets\toolbox-legacy'
$allowedLegacyNames = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)

if (-not $IncludeAllLegacy) {
    $catPath = Join-Path $RepoRoot 'catalog\toolbox-catalog.yaml'
    if (-not (Test-Path -LiteralPath $catPath -PathType Leaf)) {
        throw "Catalog not found: $catPath"
    }
    $catText = [System.IO.File]::ReadAllText($catPath, [System.Text.Encoding]::UTF8)
    $blocks = [regex]::Split($catText, '(?m)^-\s+id:\s*') | Select-Object -Skip 1
    foreach ($blk in $blocks) {
        $srcM = [regex]::Match($blk, '(?m)^\s*sourceType:\s*([^\r\n#]+)')
        $scrM = [regex]::Match($blk, '(?m)^\s*scrapeOnly:\s*true\b')
        $relM = [regex]::Match($blk, '(?m)^\s*legacyRelPath:\s*([^\r\n#]+)')
        $srcType = if ($srcM.Success) { $srcM.Groups[1].Value.Trim().Trim("'", '"') } else { '' }
        $isOfflineOrScrapeOnly = ($srcType -eq 'esd_legacy') -or $scrM.Success
        if ($isOfflineOrScrapeOnly -and $relM.Success) {
            $relVal = $relM.Groups[1].Value.Trim().Trim("'", '"')
            if (-not [string]::IsNullOrWhiteSpace($relVal) -and ($relVal -notin $trackedLegacy)) {
                [void]$allowedLegacyNames.Add($relVal)
            }
        }
    }
}

if (Test-Path -LiteralPath $legacyDir -PathType Container) {
    Get-ChildItem -LiteralPath $legacyDir -Force | Where-Object {
        ($_.Name -notin $trackedLegacy) -and ($IncludeAllLegacy -or $allowedLegacyNames.Contains($_.Name))
    } | Sort-Object Name | ForEach-Object {
        $targets.Add("assets\toolbox-legacy\$($_.Name)")
    }
}

if ($targets.Count -eq 0) {
    throw 'No Git-ignored legacy assets found to package.'
}

$outDir = Split-Path -Path $OutputPath -Parent
if ($outDir -and -not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}
if (Test-Path -LiteralPath $OutputPath) {
    Remove-Item -LiteralPath $OutputPath -Force
}

Write-Host "Packaging $($targets.Count) legacy asset entries -> $OutputPath" -ForegroundColor Cyan
Push-Location -LiteralPath $RepoRoot
try {
    & $7z a -t7z -mx=5 -mmt=on "$OutputPath" @targets
    if ($LASTEXITCODE -ne 0) {
        throw "7-Zip packaging failed (exit $LASTEXITCODE)"
    }
} finally {
    Pop-Location
}

$fi = Get-Item -LiteralPath $OutputPath
Write-Host ("Done: {0} ({1:N2} MB)" -f $fi.FullName, ($fi.Length / 1MB)) -ForegroundColor Green