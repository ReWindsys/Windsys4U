#Requires -Version 5.1
<#
.SYNOPSIS
    Windsys For You - First-Desktop per-user optimization script.
    Handles optional Plan A OOSU10++ PreTis run, HKLM policy re-assertion, smart power plan,
    Win11 Explorer/Taskbar/Ad/Security tweaks, post-OOBE EEA sync, optional Edge uninstall fallback
    (strictly preserving WebView2), and single clean Explorer restart.
#>
param(
    [string]$ConfigPath = (Join-Path $PSScriptRoot 'config.json'),
    [ValidateSet('Main', 'PreTis')][string]$Phase = 'Main',
    [string]$PrivacyDir = (Join-Path $env:SystemDrive 'Windsys_Setup\Privacy'),
    [switch]$SkipExplorerRestart
)

$ErrorActionPreference = 'Continue'
$LogPath = Join-Path $env:TEMP 'WindsysModernOpt_Desktop.log'

function Write-DeskLog {
    param([string]$Message)
    $ts = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    $line = "[$ts] [DESKTOP/$Phase] $Message"
    try {
        Add-Content -LiteralPath $LogPath -Value $line -Encoding UTF8
    } catch { }
}

function Set-RegValue {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][ValidateSet('DWord', 'String', 'ExpandString', 'Binary')][string]$Type,
        [Parameter(Mandatory)]$Value
    )
    try {
        if ($Type -ne 'Binary' -and (Test-Path -LiteralPath $Path)) {
            $existing = Get-ItemProperty -LiteralPath $Path -Name $Name -ErrorAction SilentlyContinue
            if ($null -ne $existing -and $null -ne $existing.PSObject.Properties[$Name]) {
                $curVal = $existing.$Name
                if ($Type -eq 'DWord' -and [int]$curVal -eq [int]$Value) {
                    return
                } elseif (($Type -eq 'String' -or $Type -eq 'ExpandString') -and ([string]$curVal -ceq [string]$Value)) {
                    return
                }
            }
        }
        if (-not (Test-Path -LiteralPath $Path)) {
            New-Item -Path $Path -Force -ErrorAction Stop | Out-Null
        }
        if ($Type -eq 'Binary') {
            New-ItemProperty -Path $Path -Name $Name -Value ([byte[]]$Value) -PropertyType Binary -Force -ErrorAction Stop | Out-Null
        } else {
            New-ItemProperty -Path $Path -Name $Name -Value $Value -PropertyType $Type -Force -ErrorAction Stop | Out-Null
        }
    } catch [System.UnauthorizedAccessException] {
        Write-DeskLog "INFO: $Path\$Name protected online by Windows UCPD (already pre-applied offline)."
    } catch {
        Write-DeskLog "WARN: Failed to set $Path\$Name -> $($_.Exception.Message)"
    }
}

$isElevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

Write-DeskLog "Starting Apply-DesktopOpt.ps1 (Phase=$Phase, Elevated=$isElevated) with config: $ConfigPath"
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

# PreTis Phase (Plan A): run OOSU10++ in user context BEFORE tis.exe and ModernOpt Main
if ($Phase -eq 'PreTis') {
    if ($cfg.tweaks.runOOSU10) {
        if (-not $isElevated) {
            Write-DeskLog 'INFO: Skipping OOSU10++ in PreTis (non-elevated token).'
        } else {
            $ooExe = Join-Path $PrivacyDir 'OOSU10.exe'
            $ooCfg = Join-Path $PrivacyDir 'ooshutup10.cfg'
            if ((Test-Path -LiteralPath $ooExe) -and (Test-Path -LiteralPath $ooCfg)) {
                try {
                    $proc = Start-Process -FilePath $ooExe -ArgumentList "`"$ooCfg`" /quiet" -Wait -PassThru -WindowStyle Hidden
                    Write-DeskLog "Executed PreTis OOSU10++ (exit=$($proc.ExitCode))"
                } catch {
                    Write-DeskLog "WARN: PreTis OOSU10++ failed: $($_.Exception.Message)"
                }
            } else {
                Write-DeskLog "INFO: runOOSU10 requested but OOSU10.exe or cfg not found in $PrivacyDir, skipped."
            }
        }
    }
    Write-DeskLog 'Apply-DesktopOpt.ps1 (Phase=PreTis) completed.'
    exit 0
}

# Main Phase: if runOOSU10 ran in PreTis with elevation, re-assert HKLM policies so Studio choices always win
if ($cfg.tweaks.runOOSU10 -and $isElevated) {
    $deployOptScript = Join-Path $PSScriptRoot 'Apply-DeployOpt.ps1'
    if (Test-Path -LiteralPath $deployOptScript) {
        try {
            & $deployOptScript -ConfigPath $ConfigPath -Phase ReassertPolicies -PrivacyDir $PrivacyDir
            Write-DeskLog 'Re-asserted HKLM policies via Apply-DeployOpt.ps1 -Phase ReassertPolicies'
        } catch {
            Write-DeskLog "WARN: Failed to re-assert HKLM policies: $($_.Exception.Message)"
        }
    }
}

# 1. Smart Power Plan (auto | ultimate | balanced) - elevated only
if ($isElevated) {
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
            Write-DeskLog "Activated Ultimate Performance scheme: $targetGuid (exit=$LASTEXITCODE)"
        } else {
            & powercfg.exe -setactive $balancedGuid | Out-Null
            Write-DeskLog "Activated Balanced scheme: $balancedGuid (exit=$LASTEXITCODE)"
        }
    } catch {
        Write-DeskLog "WARN: Power scheme switch failed: $($_.Exception.Message)"
    }
} else {
    Write-DeskLog 'INFO: Skipping powerPlan change (non-elevated token; handled during FirstLogon phase).'
}

# 1b. Per-user unsupported hardware watermark suppression
if ($cfg.bypass -and $cfg.bypass.hideUnsupportedHardwareWatermark) {
    Set-RegValue -Path 'HKCU:\Control Panel\UnsupportedHardwareNotificationCache' -Name 'SV2' -Type DWord -Value 0
    Write-DeskLog 'Hidden unsupported hardware watermark for current user (SV2 = 0)'
}

# 2. Security warnings, AutoPlay & SmartScreen per-user
if ($cfg.tweaks.disableExecuteRiskWarn) {
    if ($isElevated) {
        $assocKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Policies\Associations'
        Remove-ItemProperty -Path $assocKey -Name 'ModRiskFileTypes' -ErrorAction SilentlyContinue
        Set-RegValue -Path $assocKey -Name 'LowRiskFileTypes' -Type String -Value '.exe;.msi;.bat;.cmd;.reg;.chm;.js;.7z;.zip'
        Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Policies\Attachments' -Name 'SaveZoneInformation' -Type DWord -Value 1
        Write-DeskLog 'Set LowRiskFileTypes & SaveZoneInformation=1'
    } else {
        Write-DeskLog 'INFO: Skipping HKCU Policies\Associations & Attachments (non-elevated token; pre-seeded in Default NTUSER.DAT).'
    }
}
if ($cfg.tweaks.disableAutoRun) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers' -Name 'DisableAutoplay' -Type DWord -Value 1
}
$ssMode = [string]$cfg.tweaks.smartScreen
if ($ssMode -eq 'disabled') {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\AppHost' -Name 'EnableWebContentEvaluation' -Type DWord -Value 0
} elseif ($ssMode -eq 'enabled') {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\AppHost' -Name 'EnableWebContentEvaluation' -Type DWord -Value 1
}

# 3. Startup delay & Idle wait (Win11 Explorer reads HKCU\...\Serialize)
if ($cfg.tweaks.disableStartupDelay) {
    $ser = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize'
    Set-RegValue -Path $ser -Name 'StartupDelayInMSec' -Type DWord -Value 0
    Set-RegValue -Path $ser -Name 'WaitForIdleState' -Type DWord -Value 0
}

# 4. Ads, Start Menu suggestions & SIUF Feedback suppression (all 12 CDM keys)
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
        'RotatingLockScreenEnabled',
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

# 5. Personal Data Export Notice (KB5028723) per-user
if ($cfg.tweaks.disablePersonalDataExportNotice) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CloudExperienceHost\Intent\PersonalDataExport' -Name 'PDEShown' -Type DWord -Value 2
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Privacy' -Name 'TailoredExperiencesWithDiagnosticDataEnabled' -Type DWord -Value 0
    Set-RegValue -Path 'HKCU:\Control Panel\International\User Profile' -Name 'HttpAcceptLanguageOptOut' -Type DWord -Value 1
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager' -Name 'SubscribedContent-310093Enabled' -Type DWord -Value 0
}

# 6. OneDrive auto-install Run entry & shortcut cleanup
if ($cfg.tweaks.disableOneDriveAutoInstall) {
    Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'OneDriveSetup' -ErrorAction SilentlyContinue
    foreach ($lnk in @(
        (Join-Path $env:USERPROFILE 'Desktop\OneDrive.lnk'),
        (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\OneDrive.lnk')
    )) {
        if (Test-Path -LiteralPath $lnk) {
            Remove-Item -LiteralPath $lnk -Force -ErrorAction SilentlyContinue
        }
    }
}

# 7. Search suggestions, Copilot & Widgets per-user keys
if ($cfg.tweaks.disableSearchBoxSuggestions) {
    if ($isElevated) {
        Set-RegValue -Path 'HKCU:\Software\Policies\Microsoft\Windows\Explorer' -Name 'DisableSearchBoxSuggestions' -Type DWord -Value 1
    } else {
        Write-DeskLog 'INFO: Skipping HKCU Policies\...\DisableSearchBoxSuggestions (non-elevated token).'
    }
}
if ($cfg.tweaks.disableCopilot) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowCopilotButton' -Type DWord -Value 0
    if ($isElevated) {
        Set-RegValue -Path 'HKCU:\Software\Policies\Microsoft\Windows\WindowsCopilot' -Name 'TurnOffWindowsCopilot' -Type DWord -Value 1
    }
}
if ($cfg.tweaks.disableWidgetsPolicy) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'TaskbarDa' -Type DWord -Value 0
}

# 8. Explorer, Wallpaper, NumLock & Taskbar preferences
Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name 'AutoRestartShell' -Type DWord -Value 1
if ($cfg.tweaks.hideQuickAccessRecent) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_TrackDocs' -Type DWord -Value 0
}
if ($cfg.tweaks.newShortcutNoSuffix) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'Link' -Type Binary -Value ([byte[]]@(0, 0, 0, 0))
}
if ($cfg.tweaks.highQualityWallpaper) {
    Set-RegValue -Path 'HKCU:\Control Panel\Desktop' -Name 'JPEGImportQuality' -Type DWord -Value 100
}
if ($cfg.tweaks.numLockOnLogin) {
    Set-RegValue -Path 'HKCU:\Control Panel\Keyboard' -Name 'InitialKeyboardIndicators' -Type String -Value '2'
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

$combineMap = @{
    'always'   = 0
    'whenFull' = 1
    'never'    = 2
}
$cbKey = [string]$cfg.tweaks.taskbarCombine
if ($combineMap.ContainsKey($cbKey)) {
    $cv = $combineMap[$cbKey]
    $advPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
    Set-RegValue -Path $advPath -Name 'TaskbarGlomLevel' -Type DWord -Value $cv
    Set-RegValue -Path $advPath -Name 'MMTaskbarGlomLevel' -Type DWord -Value $cv
}
if ($cfg.tweaks.enableTaskbarEndTask) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings' -Name 'TaskbarEndTask' -Type DWord -Value 1
}
if ($cfg.tweaks.disablePhoneLinkInStart) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Start\Companions\Microsoft.YourPhone_8wekyb3d8bbwe' -Name 'IsEnabled' -Type DWord -Value 0
}
if ($cfg.tweaks.disableGameDvr) {
    Set-RegValue -Path 'HKCU:\System\GameConfigStore' -Name 'GameDVR_Enabled' -Type DWord -Value 0
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -Name 'AppCaptureEnabled' -Type DWord -Value 0
}
if ($cfg.tweaks.disableStickyKeys) {
    Set-RegValue -Path 'HKCU:\Control Panel\Accessibility\StickyKeys' -Name 'Flags' -Type String -Value '506'
}
if ($cfg.tweaks.disableMouseAcceleration) {
    $mouseKey = 'HKCU:\Control Panel\Mouse'
    Set-RegValue -Path $mouseKey -Name 'MouseSpeed' -Type String -Value '0'
    Set-RegValue -Path $mouseKey -Name 'MouseThreshold1' -Type String -Value '0'
    Set-RegValue -Path $mouseKey -Name 'MouseThreshold2' -Type String -Value '0'
}
if ($cfg.tweaks.hideExplorerGallery) {
    Set-RegValue -Path 'HKCU:\Software\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}' -Name 'System.IsPinnedToNameSpaceTree' -Type DWord -Value 0
}
if ($cfg.tweaks.enableClipboardHistory) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Clipboard' -Name 'EnableClipboardHistory' -Type DWord -Value 1
}
if ($cfg.tweaks.disableSearchHighlights) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\SearchSettings' -Name 'IsDynamicSearchBoxEnabled' -Type DWord -Value 0
}
if ($cfg.tweaks.disableScoobe) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement' -Name 'ScoobeSystemSettingEnabled' -Type DWord -Value 0
}
if ($cfg.tweaks.disableStartAccountNotifications) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_AccountNotifications' -Type DWord -Value 0
}
if ($cfg.tweaks.hideExplorerCloudRecommendations) {
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'ShowCloudFilesInQuickAccess' -Type DWord -Value 0
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'ShowRecommendations' -Type DWord -Value 0
    Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowSyncProviderNotifications' -Type DWord -Value 0
}

# 9. Optional Win11 Classic Context Menu
if ($cfg.tweaks.enableClassicContextMenu) {
    $clsidKey = 'HKCU:\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32'
    if (-not (Test-Path -LiteralPath $clsidKey)) {
        New-Item -Path $clsidKey -Force | Out-Null
    }
    Set-ItemProperty -Path $clsidKey -Name '(Default)' -Value '' -Force
    Write-DeskLog 'Enabled Win11 Classic Context Menu'
}

# 10. Post-OOBE EEA / EU DMA per-user Geo sync + elevated DeviceRegion re-assert & Edge fallback
if ($cfg.eeaRegion -and $cfg.eeaRegion.enabled) {
    $geoMap = @{
        # EU 27
        'AT' = @{ Nation = '14'; Name = 'AT'; Id = 14 }
        'BE' = @{ Nation = '21'; Name = 'BE'; Id = 21 }
        'BG' = @{ Nation = '35'; Name = 'BG'; Id = 35 }
        'CY' = @{ Nation = '59'; Name = 'CY'; Id = 59 }
        'CZ' = @{ Nation = '75'; Name = 'CZ'; Id = 75 }
        'DE' = @{ Nation = '94'; Name = 'DE'; Id = 94 }
        'DK' = @{ Nation = '61'; Name = 'DK'; Id = 61 }
        'EE' = @{ Nation = '70'; Name = 'EE'; Id = 70 }
        'ES' = @{ Nation = '217'; Name = 'ES'; Id = 217 }
        'FI' = @{ Nation = '77'; Name = 'FI'; Id = 77 }
        'FR' = @{ Nation = '84'; Name = 'FR'; Id = 84 }
        'GR' = @{ Nation = '98'; Name = 'GR'; Id = 98 }
        'HR' = @{ Nation = '108'; Name = 'HR'; Id = 108 }
        'HU' = @{ Nation = '109'; Name = 'HU'; Id = 109 }
        'IE' = @{ Nation = '68'; Name = 'IE'; Id = 68 }
        'IT' = @{ Nation = '118'; Name = 'IT'; Id = 118 }
        'LT' = @{ Nation = '141'; Name = 'LT'; Id = 141 }
        'LU' = @{ Nation = '147'; Name = 'LU'; Id = 147 }
        'LV' = @{ Nation = '140'; Name = 'LV'; Id = 140 }
        'MT' = @{ Nation = '163'; Name = 'MT'; Id = 163 }
        'NL' = @{ Nation = '176'; Name = 'NL'; Id = 176 }
        'PL' = @{ Nation = '191'; Name = 'PL'; Id = 191 }
        'PT' = @{ Nation = '193'; Name = 'PT'; Id = 193 }
        'RO' = @{ Nation = '200'; Name = 'RO'; Id = 200 }
        'SE' = @{ Nation = '221'; Name = 'SE'; Id = 221 }
        'SI' = @{ Nation = '212'; Name = 'SI'; Id = 212 }
        'SK' = @{ Nation = '143'; Name = 'SK'; Id = 143 }
        # EFTA-EEA 3
        'IS' = @{ Nation = '110'; Name = 'IS'; Id = 110 }
        'LI' = @{ Nation = '145'; Name = 'LI'; Id = 145 }
        'NO' = @{ Nation = '177'; Name = 'NO'; Id = 177 }
    }
    $country = ([string]$cfg.eeaRegion.country).Trim().ToUpper()
    if (-not $geoMap.ContainsKey($country)) { $country = 'IE' }
    $geoInfo = $geoMap[$country]

    if ($cfg.eeaRegion.syncUserGeo) {
        Set-RegValue -Path 'HKCU:\Control Panel\International\Geo' -Name 'Nation' -Type String -Value $geoInfo.Nation
        Set-RegValue -Path 'HKCU:\Control Panel\International\Geo' -Name 'Name' -Type String -Value $geoInfo.Name
        Write-DeskLog "Synced current user Geo to $($geoInfo.Name) ($($geoInfo.Nation)); UI language & timezone unchanged."
    }

    if ($isElevated) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion' -Name 'DeviceRegion' -Type DWord -Value $geoInfo.Id
        if ($cfg.eeaRegion.syncUserGeo) {
            Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\International\Geo' -Name 'Nation' -Type String -Value $geoInfo.Nation
            Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\International\Geo' -Name 'Name' -Type String -Value $geoInfo.Name
        }
        Write-DeskLog "Re-asserted EEA DeviceRegion = $($geoInfo.Id) ($($geoInfo.Name))"
    }

    if ($cfg.eeaRegion.uninstallEdge) {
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

# 11. Trigger user parameter refresh & clean single Explorer restart
try {
    Start-Process -FilePath 'rundll32.exe' -ArgumentList 'user32.dll,UpdatePerUserSystemParameters' -WindowStyle Hidden -Wait
} catch { }

if (-not $SkipExplorerRestart) {
    try {
        Stop-Process -Name 'explorer' -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 600
        if (-not (Get-Process -Name 'explorer' -ErrorAction SilentlyContinue)) {
            Start-Process -FilePath 'explorer.exe'
        }
        Write-DeskLog 'Restarted Explorer cleanly after applying desktop tweaks.'
    } catch {
        Write-DeskLog "WARN: Explorer restart failed: $($_.Exception.Message)"
    }
}

Write-DeskLog 'Apply-DesktopOpt.ps1 completed.'
exit 0
