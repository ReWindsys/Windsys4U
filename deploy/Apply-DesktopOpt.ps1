#Requires -Version 5.1
<#
.SYNOPSIS
    Windsys For You - First-Desktop per-user optimization script.
    Handles smart power plan (auto / ultimate / balanced), Win11 Explorer/Taskbar/Ad tweaks,
    post-OOBE EEA DeviceRegion re-enforcement, optional safe Edge uninstall (preserving WebView2),
    and shell refresh.
#>
param(
    [string]$ConfigPath = (Join-Path $PSScriptRoot 'config.json')
)

$ErrorActionPreference = 'Continue'
$LogPath = Join-Path $env:TEMP 'WindsysModernOpt_Desktop.log'

function Write-DeskLog {
    param([string]$Message)
    $ts = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    $line = "[$ts] [DESKTOP] $Message"
    try {
        Add-Content -LiteralPath $LogPath -Value $line -Encoding UTF8
    } catch { }
}

function Set-RegValue {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][ValidateSet('DWord', 'String', 'ExpandString')][string]$Type,
        [Parameter(Mandatory)]$Value
    )
    try {
        if (-not (Test-Path -LiteralPath $Path)) {
            New-Item -Path $Path -Force | Out-Null
        }
        New-ItemProperty -Path $Path -Name $Name -Value $Value -PropertyType $Type -Force | Out-Null
    } catch {
        Write-DeskLog "WARN: Failed to set $Path\$Name -> $($_.Exception.Message)"
    }
}

Write-DeskLog "Starting Apply-DesktopOpt.ps1 with config: $ConfigPath"
if (-not (Test-Path -LiteralPath $ConfigPath)) {
    Write-DeskLog 'ERROR: config.json not found, aborting.'
    exit 0
}

try {
    $cfg = Get-Content -LiteralPath $ConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
} catch {
    Write-DeskLog "ERROR: Failed to parse config.json: $($_.Exception.Message)"
    exit 0
}

# 1. Smart Power Plan (auto | ultimate | balanced)
$powerMode = [string]$cfg.tweaks.powerPlan
if ([string]::IsNullOrWhiteSpace($powerMode)) { $powerMode = 'auto' }
$ultimateGuid = 'e9a42b02-d5df-448d-aa00-03f14749eb61'
$balancedGuid = '381b4222-f694-41f0-9685-ff5bb260df2e'

$applyUltimate = $false
if ($powerMode -eq 'ultimate') {
    $applyUltimate = $true
    Write-DeskLog 'PowerPlan=ultimate (forced by user config).'
} elseif ($powerMode -eq 'balanced') {
    $applyUltimate = $false
    Write-DeskLog 'PowerPlan=balanced (forced by user config).'
} else {
    $reason = @()
    try {
        # Parse ONLY the first non-empty section (available sleep states) before the blank-line
        # separator so unavailable states ("not available on this system" / "此系统上没有以下睡眠状态")
        # are never matched, and detect S0 Modern Standby in a locale-independent way.
        $pwrLines = @(& powercfg.exe /a 2>&1 | ForEach-Object { [string]$_ })
        $availLines = New-Object 'System.Collections.Generic.List[string]'
        $inFirstBlock = $false
        foreach ($ln in $pwrLines) {
            if ([string]::IsNullOrWhiteSpace($ln)) {
                if ($inFirstBlock) { break }
                continue
            }
            if (-not $inFirstBlock) {
                $inFirstBlock = $true
                # Skip the section header line ("The following sleep states are available...")
                continue
            }
            $availLines.Add($ln)
        }
        $availBlock = $availLines -join "`n"
        if ($availBlock -match '(?i)(?<![A-Z0-9])S0(?![A-Z0-9])') {
            $reason += 'ModernStandby(S0ix)'
        }
    } catch { }
    try {
        $bats = Get-CimInstance -ClassName Win32_Battery -ErrorAction SilentlyContinue
        if ($bats) {
            $reason += 'BatteryPresent'
        }
    } catch { }
    try {
        $cpus = Get-CimInstance -ClassName Win32_Processor -ErrorAction SilentlyContinue
        foreach ($cpu in $cpus) {
            if ($cpu.Name -match '(7900|7950|9900|9950)X3D') {
                $reason += "DualCcdX3D($($cpu.Name.Trim()))"
            }
        }
    } catch { }

    if ($reason.Count -eq 0) {
        $applyUltimate = $true
        Write-DeskLog 'PowerPlan=auto -> Standard S3 desktop detected, activating Ultimate Performance.'
    } else {
        $applyUltimate = $false
        Write-DeskLog ("PowerPlan=auto -> Keeping Balanced due to: " + ($reason -join ', '))
    }
}

try {
    if ($applyUltimate) {
        $targetGuid = $null
        $listLines = @(& powercfg.exe /list 2>&1 | ForEach-Object { [string]$_ })
        foreach ($ln in $listLines) {
            if ($ln -match [regex]::Escape($ultimateGuid)) {
                $targetGuid = $ultimateGuid
                break
            }
        }
        if (-not $targetGuid) {
            foreach ($ln in $listLines) {
                if ($ln -match '(?i)([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}).*\((?:Ultimate Performance|卓越性能)\)') {
                    $targetGuid = $Matches[1]
                    break
                }
            }
        }
        if (-not $targetGuid) {
            $dupOut = (& powercfg.exe -duplicatescheme $ultimateGuid 2>&1) -join ' '
            $m = [regex]::Match($dupOut, '([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})')
            $targetGuid = if ($m.Success) { $m.Groups[1].Value } else { $ultimateGuid }
        }
        & powercfg.exe -setactive $targetGuid | Out-Null
        Write-DeskLog "Activated Ultimate Performance scheme: $targetGuid"
    } else {
        & powercfg.exe -setactive $balancedGuid | Out-Null
    }
} catch {
    Write-DeskLog "WARN: Power scheme switch failed: $($_.Exception.Message)"
}

# 1b. Per-user unsupported hardware watermark suppression
if ($cfg.bypass -and $cfg.bypass.hideUnsupportedHardwareWatermark) {
    Set-RegValue -Path 'HKCU:\Control Panel\UnsupportedHardwareNotificationCache' -Name 'SV2' -Type DWord -Value 0
    Write-DeskLog 'Hidden unsupported hardware watermark for current user (SV2 = 0)'
}

# 2. Ads, Start Menu suggestions & SIUF Feedback suppression (HKCU only; HKLM handled in Apply-DeployOpt.ps1)
if ($cfg.tweaks.disableAdsAndTips) {
    $cdm = 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'
    foreach ($valName in @(
        'SystemPaneSuggestionsEnabled',
        'SubscribedContent-338388Enabled',
        'SubscribedContent-338389Enabled',
        'SubscribedContent-338393Enabled',
        'SubscribedContent-353694Enabled',
        'SubscribedContent-353696Enabled',
        'SilentInstalledAppsEnabled',
        'SoftLandingEnabled',
        'RotatingLockScreenOverlayEnabled',
        'OemPreInstalledAppsEnabled',
        'PreInstalledAppsEnabled'
    )) {
        Set-RegValue -Path $cdm -Name $valName -Type DWord -Value 0
    }
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_IrisRecommendations' -Type DWord -Value 0
}
if ($cfg.tweaks.disableSiufFeedback) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Siuf\Rules' -Name 'NumberOfSIUFInPeriod' -Type DWord -Value 0
}

# 4. Personal Data Export Notice (KB5028723) per-user
if ($cfg.tweaks.disablePersonalDataExportNotice) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Privacy' -Name 'TailoredExperiencesWithDiagnosticDataEnabled' -Type DWord -Value 0
    Set-RegValue -Path 'HKCU:\Control Panel\International\User Profile' -Name 'HttpAcceptLanguageOptOut' -Type DWord -Value 1
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager' -Name 'SubscribedContent-310093Enabled' -Type DWord -Value 0
}

# 5. Copilot & Widgets per-user keys
if ($cfg.tweaks.disableCopilot) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowCopilotButton' -Type DWord -Value 0
    Set-RegValue -Path 'HKCU:\Software\Policies\Microsoft\Windows\WindowsCopilot' -Name 'TurnOffWindowsCopilot' -Type DWord -Value 1
}
if ($cfg.tweaks.disableWidgetsPolicy) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'TaskbarDa' -Type DWord -Value 0
}

# 6. Explorer & Taskbar preferences
Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name 'AutoRestartShell' -Type DWord -Value 1
if ($cfg.tweaks.hideQuickAccessRecent) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_TrackDocs' -Type DWord -Value 0
}

if ($cfg.tweaks.disableCommDucking) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Multimedia\Audio' -Name 'UserDuckingPreference' -Type DWord -Value 3
}

$taskbarAlign = [string]$cfg.tweaks.taskbarAlign
if ($taskbarAlign -eq 'left') {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'TaskbarAl' -Type DWord -Value 0
} elseif ($taskbarAlign -eq 'center') {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'TaskbarAl' -Type DWord -Value 1
}

$searchModeMap = @{
    'hide'         = 0
    'iconOnly'     = 1
    'bar'          = 2
    'iconAndLabel' = 3
}
$smKey = [string]$cfg.tweaks.taskbarSearchMode
if ($searchModeMap.ContainsKey($smKey)) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search' -Name 'SearchboxTaskbarMode' -Type DWord -Value $searchModeMap[$smKey]
}

if ($cfg.tweaks.hideTaskView) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowTaskViewButton' -Type DWord -Value 0
}

# 7. Optional Win11 Classic Context Menu
if ($cfg.tweaks.enableClassicContextMenu) {
    $clsidKey = 'HKCU:\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32'
    if (-not (Test-Path -LiteralPath $clsidKey)) {
        New-Item -Path $clsidKey -Force | Out-Null
    }
    Set-ItemProperty -Path $clsidKey -Name '(Default)' -Value '' -Force
    Write-DeskLog 'Enabled Win11 Classic Context Menu'
}

# 8. Post-OOBE EEA / EU DMA per-user Geo sync (HKLM DeviceRegion is written in SYSTEM Apply-DeployOpt.ps1)
if ($cfg.eeaRegion -and $cfg.eeaRegion.enabled) {
    $geoMap = @{
        'IE' = @{ Nation = '68'; Name = 'IE' }
        'DE' = @{ Nation = '94'; Name = 'DE' }
        'FR' = @{ Nation = '84'; Name = 'FR' }
    }
    $country = ([string]$cfg.eeaRegion.country).ToUpper()
    if (-not $geoMap.ContainsKey($country)) { $country = 'IE' }
    $geoInfo = $geoMap[$country]

    if ($cfg.eeaRegion.syncUserGeo) {
        Set-RegValue -Path 'HKCU:\Control Panel\International\Geo' -Name 'Nation' -Type String -Value $geoInfo.Nation
        Set-RegValue -Path 'HKCU:\Control Panel\International\Geo' -Name 'Name' -Type String -Value $geoInfo.Name
        Write-DeskLog "Synced current user Geo to $($geoInfo.Name) ($($geoInfo.Nation)); UI language & timezone unchanged."
    }

    # Fallback post-OOBE Edge uninstall ONLY if still present AND current token is elevated
    # (primary system-level uninstall runs as SYSTEM in Apply-DeployOpt.ps1; strictly preserves EdgeWebView2)
    if ($cfg.eeaRegion.uninstallEdge) {
        $isElevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        $edgeAppDir = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application'
        if ((Test-Path -LiteralPath $edgeAppDir) -and $isElevated) {
            Stop-Process -Name 'msedge' -Force -ErrorAction SilentlyContinue
            $setupCandidates = Get-ChildItem -Path $edgeAppDir -Recurse -Filter 'setup.exe' -ErrorAction SilentlyContinue |
                Where-Object { $_.Directory.Name -eq 'Installer' -and $_.FullName -notmatch 'EdgeWebView' } |
                Sort-Object LastWriteTime -Descending
            if ($setupCandidates -and $setupCandidates.Count -gt 0) {
                $edgeSetup = $setupCandidates[0].FullName
                Write-DeskLog "Attempting post-OOBE EEA Edge uninstall via: $edgeSetup"
                try {
                    $proc = Start-Process -FilePath $edgeSetup -ArgumentList '--uninstall --msedge --system-level --verbose-logging --force-uninstall' -Wait -PassThru -WindowStyle Hidden
                    $stillPresent = Test-Path -LiteralPath (Join-Path $edgeAppDir 'msedge.exe')
                    Write-DeskLog "Edge uninstall exited with code: $($proc.ExitCode); msedge.exe still present: $stillPresent"
                } catch {
                    Write-DeskLog "WARN: Edge uninstall failed: $($_.Exception.Message)"
                }
            }
        } elseif (Test-Path -LiteralPath $edgeAppDir) {
            Write-DeskLog 'INFO: Skipping desktop-phase system-level Edge uninstall (non-elevated token; handled during SYSTEM deploy phase).'
        }
    }
}

# 9. Trigger user parameter refresh
try {
    Start-Process -FilePath 'rundll32.exe' -ArgumentList 'user32.dll,UpdatePerUserSystemParameters' -WindowStyle Hidden -Wait
} catch { }

Write-DeskLog 'Apply-DesktopOpt.ps1 completed.'
exit 0
