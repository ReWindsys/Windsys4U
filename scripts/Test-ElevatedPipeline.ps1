#Requires -Version 5.1
<#
.SYNOPSIS
    Delegates elevated synthetic WIM pipeline self-test to native Rust windsys-cli.exe test-elevated.
#>
param(
    [string]$LogPath = (Join-Path $env:TEMP 'windsys_elevated_test.log'),
    [string]$DoneMarker = ''
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    $msg = 'ERROR: Test-ElevatedPipeline.ps1 requires Administrator privileges. Run via: sudo powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Test-ElevatedPipeline.ps1'
    Write-Host $msg -ForegroundColor Red
    [System.IO.File]::WriteAllText($LogPath, $msg + "`r`n", (New-Object System.Text.UTF8Encoding($false)))
    if ($DoneMarker) { [System.IO.File]::WriteAllText($DoneMarker, '1') }
    exit 1
}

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
    throw "windsys-cli.exe not found! Build it with: cargo build --release -p windsys-cli"
}

$cliArgs = @('--repo-root', $RepoRoot, 'test-elevated', '--log-path', $LogPath)
if (-not [string]::IsNullOrWhiteSpace($DoneMarker)) {
    $cliArgs += @('--done-marker', $DoneMarker)
}

& $cliExe @cliArgs
exit $LASTEXITCODE
