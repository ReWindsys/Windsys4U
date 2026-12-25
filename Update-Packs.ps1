#Requires -Version 5.1
<#
.SYNOPSIS
    Windsys For You - Thin PowerShell wrapper delegating package/tool updates to native Rust windsys-cli.exe.
#>
param(
    [ValidateSet('All', 'Tools', 'CorePacks', 'Toolbox')][string]$Target = 'All',
    [string[]]$Only = @(),
    [string]$Proxy = '',
    [switch]$Force,
    [switch]$SkipDownload
)

$ErrorActionPreference = 'Stop'
$RepoRoot = $PSScriptRoot
Set-Location -LiteralPath $RepoRoot

$candidates = @(
    (Join-Path $RepoRoot 'target\release\windsys-cli.exe'),
    (Join-Path $RepoRoot 'windsys-cli.exe'),
    (Join-Path $RepoRoot 'bin\windsys-cli.exe'),
    (Join-Path $RepoRoot 'target\debug\windsys-cli.exe')
)
$existingCli = @($candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | ForEach-Object { Get-Item -LiteralPath $_ })
$cliExe = $null
if ($existingCli.Count -gt 0) {
    $releasePair = @($existingCli | Where-Object { $_.FullName -notlike '*\target\debug\*' })
    $pool = if ($releasePair.Count -gt 0) { $releasePair } else { $existingCli }
    $cliExe = ($pool | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1).FullName
}
if (-not $cliExe) {
    $cmd = Get-Command 'windsys-cli.exe' -ErrorAction SilentlyContinue
    if ($cmd) { $cliExe = $cmd.Source }
}
if (-not $cliExe) {
    throw "windsys-cli.exe not found! Build it with: cargo build --release -p windsys-cli"
}

$mappedTarget = switch ($Target) {
    'CorePacks' { 'core-packs' }
    'Tools'     { 'tools' }
    'Toolbox'   { 'toolbox' }
    default     { 'all' }
}

$cliArgs = @(
    '--repo-root', $RepoRoot,
    'update',
    '--target', $mappedTarget
)
foreach ($entry in @($Only)) {
    if (-not [string]::IsNullOrWhiteSpace($entry)) {
        foreach ($part in ($entry -split ',')) {
            $trimmed = $part.Trim()
            if ($trimmed -ne '') { $cliArgs += @('--only', $trimmed) }
        }
    }
}
if (-not [string]::IsNullOrWhiteSpace($Proxy)) { $cliArgs += @('--proxy', $Proxy) }
if ($Force) { $cliArgs += '--force' }
if ($SkipDownload) { $cliArgs += '--skip-download' }

& $cliExe @cliArgs
exit $LASTEXITCODE
