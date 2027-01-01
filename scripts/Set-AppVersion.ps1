#Requires -Version 5.1
<#
.SYNOPSIS
    Checks or updates the synchronized SemVer version across windsys-core, windsys-cli,
    and Windsys Studio manifests (independent from GitHub Release CalVer tags, WSHub,
    and WindsysTakeover).
#>
param(
    [string]$Version = '',
    [switch]$Check
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent
$SemVerRegex = '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$'
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

$TomlTargets = @(
    'crates\windsys-core\Cargo.toml',
    'crates\windsys-cli\Cargo.toml',
    'apps\windsys-studio\src-tauri\Cargo.toml'
)
$JsonTargets = @(
    'apps\windsys-studio\src-tauri\tauri.conf.json',
    'apps\windsys-studio\package.json'
)
$LockTarget = 'apps\windsys-studio\package-lock.json'
$CargoLockTargets = @(
    @{ Path = 'Cargo.lock'; Packages = @('windsys-core', 'windsys-cli') },
    @{ Path = 'apps\windsys-studio\src-tauri\Cargo.lock'; Packages = @('windsys-core', 'windsys-studio') }
)

function Get-TomlPackageVersion {
    param([Parameter(Mandatory)][string]$Path)
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    $inPkg = $false
    foreach ($line in ($text -split "`r?`n")) {
        $trim = $line.Trim()
        if ($trim -match '^\[([^\]]+)\]$') {
            $inPkg = ($Matches[1].Trim() -eq 'package')
            continue
        }
        if ($inPkg -and $trim -match '^version\s*=\s*"([^"]+)"') {
            return $Matches[1]
        }
    }
    throw "Could not find [package] version in $Path"
}

function Set-TomlPackageVersion {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$NewVersion)
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    $newline = if ($text.Contains("`r`n")) { "`r`n" } else { "`n" }
    $lines = $text -split "`r?`n", -1
    $inPkg = $false
    $updated = $false
    for ($i = 0; $i -lt $lines.Count; $i++) {
        $trim = $lines[$i].Trim()
        if ($trim -match '^\[([^\]]+)\]$') {
            $inPkg = ($Matches[1].Trim() -eq 'package')
            continue
        }
        if ($inPkg -and -not $updated -and $lines[$i] -match '^(\s*version\s*=\s*")([^"]+)(".*)$') {
            $lines[$i] = "$($Matches[1])$NewVersion$($Matches[3])"
            $updated = $true
        }
    }
    if (-not $updated) {
        throw "Could not update [package] version in $Path"
    }
    [System.IO.File]::WriteAllText($Path, ($lines -join $newline), $Utf8NoBom)
}

function Get-TopJsonVersion {
    param([Parameter(Mandatory)][string]$Path)
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    if ($text -match '(?s)\A\s*\{.*?"version"\s*:\s*"([^"]+)"') {
        return $Matches[1]
    }
    throw "Could not find top-level version in $Path"
}

function Set-TopJsonVersion {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$NewVersion)
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    $re = New-Object System.Text.RegularExpressions.Regex('(?s)(\A\s*\{.*?"version"\s*:\s*")([^"]+)(")')
    if (-not $re.IsMatch($text)) {
        throw "Could not update top-level version in $Path"
    }
    $next = $re.Replace($text, ('${1}' + $NewVersion + '${3}'), 1)
    [System.IO.File]::WriteAllText($Path, $next, $Utf8NoBom)
}

function Get-LockfileVersions {
    param([Parameter(Mandatory)][string]$Path)
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    $top = $null
    $pkg = $null
    if ($text -match '(?s)\A\s*\{.*?"version"\s*:\s*"([^"]+)"') { $top = $Matches[1] }
    if ($text -match '(?s)"packages"\s*:\s*\{\s*""\s*:\s*\{[^{}]*?"version"\s*:\s*"([^"]+)"') { $pkg = $Matches[1] }
    if (-not $top -or -not $pkg) {
        throw "Could not locate root or packages[''] version in $Path"
    }
    return @($top, $pkg)
}

function Set-LockfileVersions {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$NewVersion)
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    $reTop = New-Object System.Text.RegularExpressions.Regex('(?s)(\A\s*\{.*?"version"\s*:\s*")([^"]+)(")')
    $rePkg = New-Object System.Text.RegularExpressions.Regex('(?s)("packages"\s*:\s*\{\s*""\s*:\s*\{[^{}]*?"version"\s*:\s*")([^"]+)(")')
    if (-not $reTop.IsMatch($text) -or -not $rePkg.IsMatch($text)) {
        throw "Could not update root or packages[''] version in $Path"
    }
    $next = $reTop.Replace($text, ('${1}' + $NewVersion + '${3}'), 1)
    $next = $rePkg.Replace($next, ('${1}' + $NewVersion + '${3}'), 1)
    [System.IO.File]::WriteAllText($Path, $next, $Utf8NoBom)
}

function Get-CargoLockLocalVersions {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string[]]$Packages
    )
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    $blocks = $text -split '(?m)(?=^\[\[package\]\]\s*$)'
    $result = @{}
    foreach ($blk in $blocks) {
        if ($blk -notmatch '(?m)^\[\[package\]\]\s*$') { continue }
        # Skip registry/git dependencies; only check local workspace/path crates without source = ...
        if ($blk -match '(?m)^source\s*=') { continue }
        if ($blk -match '(?m)^name\s*=\s*"([^"]+)"') {
            $pkgName = $Matches[1]
            if ($Packages -contains $pkgName -and $blk -match '(?m)^version\s*=\s*"([^"]+)"') {
                $result[$pkgName] = $Matches[1]
            }
        }
    }
    foreach ($p in $Packages) {
        if (-not $result.ContainsKey($p)) {
            throw "Could not find local [[package]] entry '$p' in $Path"
        }
    }
    return $result
}

function Set-CargoLockLocalVersions {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string[]]$Packages,
        [Parameter(Mandatory)][string]$NewVersion
    )
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    $newline = if ($text.Contains("`r`n")) { "`r`n" } else { "`n" }
    $blocks = $text -split '(?m)(?=^\[\[package\]\]\s*$)'
    $updatedCount = 0
    for ($i = 0; $i -lt $blocks.Count; $i++) {
        $blk = $blocks[$i]
        if ($blk -notmatch '(?m)^\[\[package\]\]\s*$') { continue }
        if ($blk -match '(?m)^source\s*=') { continue }
        if ($blk -match '(?m)^name\s*=\s*"([^"]+)"') {
            $pkgName = $Matches[1]
            if ($Packages -contains $pkgName) {
                $reVer = New-Object System.Text.RegularExpressions.Regex('(?m)^(version\s*=\s*")([^"]+)(")')
                if (-not $reVer.IsMatch($blk)) {
                    throw "Could not update version for local [[package]] '$pkgName' in $Path"
                }
                $blocks[$i] = $reVer.Replace($blk, ('${1}' + $NewVersion + '${3}'), 1)
                $updatedCount++
            }
        }
    }
    if ($updatedCount -ne $Packages.Count) {
        throw "Expected to update $($Packages.Count) local packages in $Path, updated $updatedCount"
    }
    $joined = $blocks -join ''
    $joined = ($joined -replace "`r`n", "`n") -replace "`n", $newline
    [System.IO.File]::WriteAllText($Path, $joined, $Utf8NoBom)
}

if (-not [string]::IsNullOrWhiteSpace($Version)) {
    $clean = $Version.Trim()
    if ($clean -notmatch $SemVerRegex) {
        throw "Invalid SemVer '$clean'. Expected MAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH-prerelease."
    }
    foreach ($rel in $TomlTargets) { Set-TomlPackageVersion -Path (Join-Path $RepoRoot $rel) -NewVersion $clean }
    foreach ($rel in $JsonTargets) { Set-TopJsonVersion -Path (Join-Path $RepoRoot $rel) -NewVersion $clean }
    Set-LockfileVersions -Path (Join-Path $RepoRoot $LockTarget) -NewVersion $clean
    foreach ($cl in $CargoLockTargets) {
        Set-CargoLockLocalVersions -Path (Join-Path $RepoRoot $cl.Path) -Packages $cl.Packages -NewVersion $clean
    }
}

$found = New-Object System.Collections.Generic.List[object]
foreach ($rel in $TomlTargets) {
    $found.Add([pscustomobject]@{ File = $rel; Version = (Get-TomlPackageVersion -Path (Join-Path $RepoRoot $rel)) })
}
foreach ($rel in $JsonTargets) {
    $found.Add([pscustomobject]@{ File = $rel; Version = (Get-TopJsonVersion -Path (Join-Path $RepoRoot $rel)) })
}
$lockVers = Get-LockfileVersions -Path (Join-Path $RepoRoot $LockTarget)
$found.Add([pscustomobject]@{ File = "$LockTarget (root)"; Version = $lockVers[0] })
$found.Add([pscustomobject]@{ File = "$LockTarget (packages[''])"; Version = $lockVers[1] })
foreach ($cl in $CargoLockTargets) {
    $clVers = Get-CargoLockLocalVersions -Path (Join-Path $RepoRoot $cl.Path) -Packages $cl.Packages
    foreach ($pkg in $cl.Packages) {
        $found.Add([pscustomobject]@{ File = "$($cl.Path) ($pkg)"; Version = $clVers[$pkg] })
    }
}

$unique = @($found | Select-Object -ExpandProperty Version -Unique)
if ($unique.Count -ne 1 -or $unique[0] -notmatch $SemVerRegex) {
    Write-Host 'Version mismatch or invalid SemVer detected:' -ForegroundColor Red
    foreach ($item in $found) {
        Write-Host ("  {0}: {1}" -f $item.File, $item.Version) -ForegroundColor Red
    }
    Write-Host 'Hint: Run .\scripts\Set-AppVersion.ps1 -Version <X.Y.Z> (or refresh Cargo.lock via cargo metadata --no-deps).' -ForegroundColor Yellow
    exit 1
}

if ($Check -or [string]::IsNullOrWhiteSpace($Version)) {
    Write-Output $unique[0]
} else {
    Write-Output "Synchronized Windsys Studio, windsys-cli, and windsys-core to $($unique[0])"
}
exit 0