#Requires -Version 5.1
<#
.SYNOPSIS
    Creates Start Menu shortcut for classic Win32 Calculator (replaces legacy CreateWin32CalcShortcut.vbs).
#>
$ErrorActionPreference = 'SilentlyContinue'

$targetExe = Join-Path $env:SystemRoot 'System32\win32calc.exe'
if (-not (Test-Path -LiteralPath $targetExe)) {
    exit 0
}

$programsDir = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Accessories'
if (-not (Test-Path -LiteralPath $programsDir)) {
    New-Item -ItemType Directory -Path $programsDir -Force | Out-Null
}

$lnkPath = Join-Path $programsDir '计算器 (经典).lnk'
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($lnkPath)
$shortcut.TargetPath = $targetExe
$shortcut.WorkingDirectory = (Join-Path $env:SystemRoot 'System32')
$shortcut.IconLocation = "$targetExe,0"
$shortcut.Description = '经典 Win32 计算器'
$shortcut.Save()
[System.Runtime.InteropServices.Marshal]::ReleaseComObject($shell) | Out-Null
exit 0
