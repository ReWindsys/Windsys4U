#Requires -Version 5.1
<#
.SYNOPSIS
    Windsys For You - Thin PowerShell wrapper delegating to native Rust windsys-cli.exe.
    Preserves all original parameters (-IsoPath / -MountedDrive / -WimPath / -Profile / -OutputDir / -WorkDir / -DryRun / -KeepWorkDir / -AutoElevate / -NoProfileSidecar / -NoEmbedProfile).
#>
param(
    [string]$IsoPath = '',
    [string]$MountedDrive = '',
    [string]$WimPath = '',
    [string]$Profile = 'pro-standard',
    [string]$OutputDir = (Join-Path $PSScriptRoot 'output'),
    [string]$WorkDir = '',
    [switch]$DryRun,
    [switch]$KeepWorkDir,
    [switch]$AutoElevate,
    [switch]$NoProfileSidecar,
    [switch]$NoEmbedProfile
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
    # Prefer whichever release binary (target\release vs root) was built most recently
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

$cliArgs = @(
    '--repo-root', $RepoRoot,
    'build',
    '--profile', $Profile,
    '--output-dir', $OutputDir
)
if (-not [string]::IsNullOrWhiteSpace($IsoPath)) { $cliArgs += @('--iso-path', $IsoPath) }
if (-not [string]::IsNullOrWhiteSpace($MountedDrive)) { $cliArgs += @('--mounted-drive', $MountedDrive) }
if (-not [string]::IsNullOrWhiteSpace($WimPath)) { $cliArgs += @('--wim-path', $WimPath) }
if (-not [string]::IsNullOrWhiteSpace($WorkDir)) { $cliArgs += @('--work-dir', $WorkDir) }
if ($DryRun) { $cliArgs += '--dry-run' }
if ($KeepWorkDir) { $cliArgs += '--keep-work-dir' }
if ($AutoElevate) { $cliArgs += '--auto-elevate' }
if ($NoProfileSidecar) { $cliArgs += '--no-profile-sidecar' }
if ($NoEmbedProfile) { $cliArgs += '--no-embed-profile' }

& $cliExe @cliArgs
exit $LASTEXITCODE
