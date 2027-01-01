#Requires -Version 5.1
<#
.SYNOPSIS
    Enables or disables the shared repository Git hooks located in .githooks/.
#>
param(
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent

Push-Location -LiteralPath $RepoRoot
try {
    if ($Uninstall) {
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            & git config --local --unset core.hooksPath 2>&1 | Out-Null
        } finally {
            $ErrorActionPreference = $prevEap
        }
        Write-Host 'Disabled repository Git hooks (unset core.hooksPath).' -ForegroundColor Yellow
        exit 0
    }

    & git config --local core.hooksPath .githooks
    if ($LASTEXITCODE -ne 0) {
        throw "git config --local core.hooksPath .githooks failed (exit $LASTEXITCODE)"
    }
    Write-Host 'Enabled repository Git hooks from .githooks/:' -ForegroundColor Green
    Write-Host '  - pre-commit : blocks direct main commits, stray/missing BOMs, forbidden extensions (.iso/.esd/.wim/.vhd/.vbs), and files > 5 MB'
    Write-Host '  - commit-msg : validates Conventional Commits title format'
    Write-Host 'To uninstall: .\scripts\Install-GitHooks.ps1 -Uninstall' -ForegroundColor Cyan
} finally {
    Pop-Location
}
