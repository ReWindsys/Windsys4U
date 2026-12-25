#Requires -Version 5.1
<#
.SYNOPSIS
    SysMain (Superfetch) 预读服务管理脚本（纯 PowerShell 版，无 VBScript 提权依赖）。
#>

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Start-Process -FilePath 'powershell.exe' -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`"" -Verb RunAs
    exit 0
}

$Host.UI.RawUI.WindowTitle = 'SysMain (Superfetch) 预读服务管理'

function Show-CurrentStatus {
    $svc = Get-Service -Name 'SysMain' -ErrorAction SilentlyContinue
    if ($null -eq $svc) {
        Write-Host '未检测到 SysMain 服务。' -ForegroundColor Red
        return
    }
    $startType = (Get-CimInstance -ClassName Win32_Service -Filter "Name='SysMain'" -ErrorAction SilentlyContinue).StartMode
    Write-Host "当前状态: $($svc.Status)  |  启动类型: $startType" -ForegroundColor Cyan
}

while ($true) {
    Clear-Host
    Write-Host '=================================================' -ForegroundColor DarkCyan
    Write-Host '  SysMain (Superfetch) 内存预读服务管理 (无VBS)' -ForegroundColor White
    Write-Host '=================================================' -ForegroundColor DarkCyan
    Show-CurrentStatus
    Write-Host ''
    Write-Host '说明：大内存/SSD 平台通常建议保持开启；' -ForegroundColor Gray
    Write-Host '      若低内存或老旧机械硬盘出现高磁盘占用，可尝试禁用。' -ForegroundColor Gray
    Write-Host ''
    Write-Host '  1. 启用并启动 SysMain (自动)' -ForegroundColor Green
    Write-Host '  2. 禁用并停止 SysMain' -ForegroundColor Yellow
    Write-Host '  0. 退出' -ForegroundColor Gray
    Write-Host '=================================================' -ForegroundColor DarkCyan
    $choice = Read-Host '请输入数字并按回车'

    switch ($choice) {
        '1' {
            try {
                Set-Service -Name 'SysMain' -StartupType Automatic -ErrorAction Stop
                Start-Service -Name 'SysMain' -ErrorAction Stop
                Write-Host '已启用并启动 SysMain 服务！' -ForegroundColor Green
            } catch {
                Write-Host "操作失败: $($_.Exception.Message)" -ForegroundColor Red
            }
            Pause
        }
        '2' {
            try {
                Stop-Service -Name 'SysMain' -Force -ErrorAction SilentlyContinue
                Set-Service -Name 'SysMain' -StartupType Disabled -ErrorAction Stop
                Write-Host '已停止并禁用 SysMain 服务！' -ForegroundColor Yellow
            } catch {
                Write-Host "操作失败: $($_.Exception.Message)" -ForegroundColor Red
            }
            Pause
        }
        '0' {
            exit 0
        }
    }
}
