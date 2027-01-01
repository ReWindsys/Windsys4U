#Requires -Version 5.1
<#
.SYNOPSIS
    Windsys For You - First-Desktop per-user optimization script.
    Handles optional OOSU10++ pre-run, HKLM policy re-assertion, smart power plan,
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

$commonLib = Join-Path $PSScriptRoot 'Common-OptLib.ps1'
if (Test-Path -LiteralPath $commonLib) {
    . $commonLib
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

function Invoke-DesktopOOSU10 {
    if (-not $cfg.tweaks.runOOSU10) { return }
    if (-not $isElevated) {
        Write-DeskLog 'INFO: Skipping OOSU10++ (non-elevated token).'
        return
    }
    $ooExe = Join-Path $PrivacyDir 'OOSU10.exe'
    $ooCfg = Join-Path $PrivacyDir 'ooshutup10.cfg'
    if ((Test-Path -LiteralPath $ooExe) -and (Test-Path -LiteralPath $ooCfg)) {
        try {
            $proc = Start-Process -FilePath $ooExe -ArgumentList "`"$ooCfg`" /quiet" -Wait -PassThru -WindowStyle Hidden
            Write-DeskLog "Executed OOSU10++ before ModernOpt policies (exit=$($proc.ExitCode))"
        } catch {
            Write-DeskLog "WARN: OOSU10++ failed: $($_.Exception.Message)"
        }
    } else {
        Write-DeskLog "INFO: runOOSU10 requested but OOSU10.exe or cfg not found in $PrivacyDir, skipped."
    }
}

# PreTis Phase (kept for backward compatibility): run OOSU10++ only and exit
if ($Phase -eq 'PreTis') {
    Invoke-DesktopOOSU10
    Write-DeskLog 'Apply-DesktopOpt.ps1 (Phase=PreTis) completed.'
    exit 0
}

# Main Phase: if runOOSU10 is enabled, run OOSU10++ first, then re-assert HKLM policies so Studio choices always win
if ($cfg.tweaks.runOOSU10) {
    Invoke-DesktopOOSU10
    if ($isElevated) {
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
}

# Deterministic FirstLogon fallback: WTDR -FirstLogon often does not fire on Admin/SkipUserOOBE or OOBE handoff
if ($isElevated) {
    $flMarker = Join-Path $env:SystemRoot 'Temp\WindsysModernOpt_FirstLogon.done'
    if (-not (Test-Path -LiteralPath $flMarker)) {
        $deployOptScript = Join-Path $PSScriptRoot 'Apply-DeployOpt.ps1'
        if (Test-Path -LiteralPath $deployOptScript) {
            try {
                Write-DeskLog 'FirstLogon marker absent; triggering deterministic Apply-DeployOpt.ps1 -Phase FirstLogon fallback.'
                & $deployOptScript -ConfigPath $ConfigPath -Phase FirstLogon -PrivacyDir $PrivacyDir
            } catch {
                Write-DeskLog "WARN: FirstLogon fallback failed: $($_.Exception.Message)"
            }
        }
    }
}

$appliedList = New-Object 'System.Collections.Generic.List[string]'
$skippedList = New-Object 'System.Collections.Generic.List[string]'

# 1. Smart Power Plan (auto | ultimate | balanced) - elevated only
if ($isElevated) {
    $powerMode = [string]$cfg.tweaks.powerPlan
    Invoke-SmartPowerPlan -PowerMode $powerMode
    $appliedList.Add("powerPlan=$powerMode")
} else {
    Write-DeskLog 'INFO: Skipping powerPlan change (non-elevated token; handled during FirstLogon phase).'
    $skippedList.Add('powerPlan(non-elev)')
}

# 1b. Per-user unsupported hardware watermark suppression
if ($cfg.bypass -and $cfg.bypass.hideUnsupportedHardwareWatermark) {
    $null = Set-RegValue -Path 'HKCU:\Control Panel\UnsupportedHardwareNotificationCache' -Name 'SV2' -Type DWord -Value 0
    Write-DeskLog 'Hidden unsupported hardware watermark for current user (SV2 = 0)'
    $appliedList.Add('hideWatermark')
}

# 2. Security warnings, AutoPlay & SmartScreen per-user
if ($cfg.tweaks.disableExecuteRiskWarn) {
    if ($isElevated) {
        $assocKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Policies\Associations'
        Remove-ItemProperty -Path $assocKey -Name 'ModRiskFileTypes' -ErrorAction SilentlyContinue
        $null = Set-RegValue -Path $assocKey -Name 'LowRiskFileTypes' -Type String -Value '.exe;.msi;.bat;.cmd;.reg;.chm;.js;.7z;.zip'
        $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Policies\Attachments' -Name 'SaveZoneInformation' -Type DWord -Value 1
        Write-DeskLog 'Set LowRiskFileTypes & SaveZoneInformation=1'
        $appliedList.Add('disableExecuteRiskWarn')
    } else {
        Write-DeskLog 'INFO: Skipping HKCU Policies\Associations & Attachments (non-elevated token; pre-seeded in Default NTUSER.DAT).'
        $skippedList.Add('disableExecuteRiskWarn(non-elev)')
    }
}
if ($cfg.tweaks.disableAutoRun) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers' -Name 'DisableAutoplay' -Type DWord -Value 1
    $appliedList.Add('disableAutoRun')
}
$ssMode = [string]$cfg.tweaks.smartScreen
if ($ssMode -eq 'disabled') {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\AppHost' -Name 'EnableWebContentEvaluation' -Type DWord -Value 0
    $appliedList.Add('smartScreen=disabled')
} elseif ($ssMode -eq 'enabled') {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\AppHost' -Name 'EnableWebContentEvaluation' -Type DWord -Value 1
    $appliedList.Add('smartScreen=enabled')
}

# 3. Startup delay & Idle wait (Win11 Explorer reads HKCU\...\Serialize)
if ($cfg.tweaks.disableStartupDelay) {
    $ser = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize'
    $null = Set-RegValue -Path $ser -Name 'StartupDelayInMSec' -Type DWord -Value 0
    $null = Set-RegValue -Path $ser -Name 'WaitForIdleState' -Type DWord -Value 0
    $appliedList.Add('disableStartupDelay')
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
        $null = Set-RegValue -Path $cdm -Name $valName -Type DWord -Value 0
    }
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_IrisRecommendations' -Type DWord -Value 0
    $appliedList.Add('disableAdsAndTips')
} elseif ($cfg.tweaks.runOOSU10) {
    $cdm = 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'
    foreach ($valName in @('SystemPaneSuggestionsEnabled', 'SubscribedContent-338388Enabled', 'SubscribedContent-338389Enabled', 'SubscribedContent-338393Enabled', 'SilentInstalledAppsEnabled', 'SoftLandingEnabled', 'RotatingLockScreenOverlayEnabled')) {
        $null = Set-RegValue -Path $cdm -Name $valName -Type DWord -Value 1
    }
    foreach ($valName in @('SubscribedContent-338387Enabled', 'SubscribedContent-353694Enabled', 'SubscribedContent-353696Enabled')) {
        Remove-ItemProperty -LiteralPath $cdm -Name $valName -ErrorAction SilentlyContinue
    }
    Write-DeskLog 'Restored ContentDeliveryManager recommendations after OOSU10++ (disableAdsAndTips=false in profile)'
}
if ($cfg.tweaks.disableSiufFeedback) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Siuf\Rules' -Name 'NumberOfSIUFInPeriod' -Type DWord -Value 0
    $appliedList.Add('disableSiufFeedback')
} elseif ($cfg.tweaks.runOOSU10) {
    Remove-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Siuf\Rules' -Name 'NumberOfSIUFInPeriod' -ErrorAction SilentlyContinue
    Remove-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Siuf\Rules' -Name 'PeriodInNanoSeconds' -ErrorAction SilentlyContinue
    Write-DeskLog 'Restored HKCU SIUF feedback setting after OOSU10++ (disableSiufFeedback=false in profile)'
}

# 5. Personal Data Export Notice (KB5028723) per-user
if ($cfg.tweaks.disablePersonalDataExportNotice) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CloudExperienceHost\Intent\PersonalDataExport' -Name 'PDEShown' -Type DWord -Value 2
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Privacy' -Name 'TailoredExperiencesWithDiagnosticDataEnabled' -Type DWord -Value 0
    $null = Set-RegValue -Path 'HKCU:\Control Panel\International\User Profile' -Name 'HttpAcceptLanguageOptOut' -Type DWord -Value 1
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager' -Name 'SubscribedContent-310093Enabled' -Type DWord -Value 0
    $appliedList.Add('disablePersonalDataExportNotice')
} elseif ($cfg.tweaks.runOOSU10) {
    # Win11 26H2 stock value verified empirically on AllOffStock VM is 2
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Privacy' -Name 'TailoredExperiencesWithDiagnosticDataEnabled' -Type DWord -Value 2
    Write-DeskLog 'Restored TailoredExperiencesWithDiagnosticDataEnabled=2 after OOSU10++ (disablePersonalDataExportNotice=false in profile)'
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
    $appliedList.Add('disableOneDriveAutoInstall')
}

# 7. Search suggestions, Copilot & Widgets per-user keys
if ($cfg.tweaks.disableSearchBoxSuggestions) {
    if ($isElevated) {
        $null = Set-RegValue -Path 'HKCU:\Software\Policies\Microsoft\Windows\Explorer' -Name 'DisableSearchBoxSuggestions' -Type DWord -Value 1
        $appliedList.Add('disableSearchBoxSuggestions')
    } else {
        Write-DeskLog 'INFO: Skipping HKCU Policies\...\DisableSearchBoxSuggestions (non-elevated token).'
        $skippedList.Add('disableSearchBoxSuggestions(non-elev)')
    }
} elseif ($cfg.tweaks.runOOSU10 -and $isElevated) {
    Remove-ItemProperty -Path 'HKCU:\Software\Policies\Microsoft\Windows\Explorer' -Name 'DisableSearchBoxSuggestions' -ErrorAction SilentlyContinue
    Write-DeskLog 'Restored HKCU DisableSearchBoxSuggestions after OOSU10++ (disableSearchBoxSuggestions=false in profile)'
}
if ($cfg.tweaks.disableCopilot) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowCopilotButton' -Type DWord -Value 0
    if ($isElevated) {
        $null = Set-RegValue -Path 'HKCU:\Software\Policies\Microsoft\Windows\WindowsCopilot' -Name 'TurnOffWindowsCopilot' -Type DWord -Value 1
    }
    $appliedList.Add('disableCopilot')
} elseif ($cfg.tweaks.runOOSU10) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowCopilotButton' -Type DWord -Value 1
    if ($isElevated) {
        Remove-ItemProperty -Path 'HKCU:\Software\Policies\Microsoft\Windows\WindowsCopilot' -Name 'TurnOffWindowsCopilot' -ErrorAction SilentlyContinue
    }
    Write-DeskLog 'Restored HKCU Copilot button/policy after OOSU10++ (disableCopilot=false in profile)'
}
if ($cfg.tweaks.disableWidgetsPolicy) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'TaskbarDa' -Type DWord -Value 0
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Feeds' -Name 'ShellFeedsTaskbarViewMode' -Type DWord -Value 2
    $appliedList.Add('disableWidgetsPolicy')
} elseif ($cfg.tweaks.runOOSU10) {
    Remove-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Feeds' -Name 'ShellFeedsTaskbarViewMode' -ErrorAction SilentlyContinue
}

# 8. Explorer, Wallpaper, NumLock & Taskbar preferences
if ($cfg.tweaks.showFileExt) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'HideFileExt' -Type DWord -Value 0
    $appliedList.Add('showFileExt')
}
if ($cfg.tweaks.hideQuickAccessRecent) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'ShowRecent' -Type DWord -Value 0
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_TrackDocs' -Type DWord -Value 0
    $appliedList.Add('hideQuickAccessRecent')
}
if ($cfg.tweaks.hideQuickAccessFrequent) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'ShowFrequent' -Type DWord -Value 0
    $appliedList.Add('hideQuickAccessFrequent')
}
if ($cfg.tweaks.openExplorerThisPC) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'LaunchTo' -Type DWord -Value 1
    $appliedList.Add('openExplorerThisPC')
}
if ($cfg.tweaks.showThisPCIcon) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel' -Name '{20D04FE0-3AEA-1069-A2D8-08002B30309D}' -Type DWord -Value 0
    $appliedList.Add('showThisPCIcon')
}
if ($cfg.tweaks.showUserFolderIcon) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel' -Name '{59031a47-3f72-44a7-89c5-5595fe6b30ee}' -Type DWord -Value 0
    $appliedList.Add('showUserFolderIcon')
}
if ($cfg.tweaks.disableStartMenuNewAppHighlight) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_NotifyNewApps' -Type DWord -Value 0
    $appliedList.Add('disableStartMenuNewAppHighlight')
}
if ($cfg.tweaks.msPinyinDefaultEng) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\InputMethod\Settings\CHS' -Name 'Default Mode' -Type DWord -Value 1
    $appliedList.Add('msPinyinDefaultEng')
}
if ($cfg.tweaks.msPinyinAutoCorrection) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\InputMethod\Settings\CHS' -Name 'Enable Auto Correction' -Type DWord -Value 1
    $appliedList.Add('msPinyinAutoCorrection')
}
if ($cfg.tweaks.msPinyinFuzzyInput) {
    $chsKey = 'HKCU:\Software\Microsoft\InputMethod\Settings\CHS'
    $null = Set-RegValue -Path $chsKey -Name 'Enable Fuzzy Input' -Type DWord -Value 1
    $null = Set-RegValue -Path $chsKey -Name 'EnableSmartFuzzyPinyin' -Type DWord -Value 1
    $appliedList.Add('msPinyinFuzzyInput')
}
if ($cfg.tweaks.hideLangBarHelp) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\CTF\LangBar\ItemState\{ED9D5450-EBE6-4255-8289-F8A31E687228}' -Name 'DemoteLevel' -Type DWord -Value 3
    $appliedList.Add('hideLangBarHelp')
}
if ($cfg.tweaks.hideLangBarToTaskbar) {
    $lbKey = 'HKCU:\Software\Microsoft\CTF\LangBar'
    $null = Set-RegValue -Path $lbKey -Name 'ShowStatus' -Type DWord -Value 4
    $null = Set-RegValue -Path $lbKey -Name 'ExtraIconsOnMinimized' -Type DWord -Value 0
    $appliedList.Add('hideLangBarToTaskbar')
}
if ($cfg.tweaks.newShortcutNoSuffix) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'Link' -Type Binary -Value ([byte[]]@(0, 0, 0, 0))
    $appliedList.Add('newShortcutNoSuffix')
}
if ($cfg.tweaks.highQualityWallpaper) {
    $null = Set-RegValue -Path 'HKCU:\Control Panel\Desktop' -Name 'JPEGImportQuality' -Type DWord -Value 100
    $appliedList.Add('highQualityWallpaper')
}
if ($cfg.tweaks.numLockOnLogin) {
    $null = Set-RegValue -Path 'HKCU:\Control Panel\Keyboard' -Name 'InitialKeyboardIndicators' -Type String -Value '2'
    $appliedList.Add('numLockOnLogin')
}
if ($cfg.tweaks.disableCommDucking) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Multimedia\Audio' -Name 'UserDuckingPreference' -Type DWord -Value 3
    $appliedList.Add('disableCommDucking')
}

$taskbarAlign = [string]$cfg.tweaks.taskbarAlign
if ($taskbarAlign -eq 'left') {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'TaskbarAl' -Type DWord -Value 0
    $appliedList.Add('taskbarAlign=left')
} elseif ($taskbarAlign -eq 'center') {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'TaskbarAl' -Type DWord -Value 1
    $appliedList.Add('taskbarAlign=center')
}

$searchModeMap = @{
    'hide'         = 0
    'iconOnly'     = 1
    'bar'          = 2
    'iconAndLabel' = 3
}
$smKey = [string]$cfg.tweaks.taskbarSearchMode
if ($searchModeMap.ContainsKey($smKey)) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search' -Name 'SearchboxTaskbarMode' -Type DWord -Value $searchModeMap[$smKey]
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search' -Name 'SearchboxTaskbarModeCache' -Type DWord -Value 1
    $appliedList.Add("taskbarSearchMode=$smKey")
}

if ($cfg.tweaks.hideTaskView) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowTaskViewButton' -Type DWord -Value 0
    $appliedList.Add('hideTaskView')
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
    $null = Set-RegValue -Path $advPath -Name 'TaskbarGlomLevel' -Type DWord -Value $cv
    $null = Set-RegValue -Path $advPath -Name 'MMTaskbarGlomLevel' -Type DWord -Value $cv
    $appliedList.Add("taskbarCombine=$cbKey")
}
if ($cfg.tweaks.enableTaskbarEndTask) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings' -Name 'TaskbarEndTask' -Type DWord -Value 1
    $appliedList.Add('enableTaskbarEndTask')
}
if ($cfg.tweaks.disablePhoneLinkInStart) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Start\Companions\Microsoft.YourPhone_8wekyb3d8bbwe' -Name 'IsEnabled' -Type DWord -Value 0
    $appliedList.Add('disablePhoneLinkInStart')
}
if ($cfg.tweaks.disableGameDvr) {
    $null = Set-RegValue -Path 'HKCU:\System\GameConfigStore' -Name 'GameDVR_Enabled' -Type DWord -Value 0
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -Name 'AppCaptureEnabled' -Type DWord -Value 0
    $appliedList.Add('disableGameDvr')
} elseif ($cfg.tweaks.runOOSU10) {
    $null = Set-RegValue -Path 'HKCU:\System\GameConfigStore' -Name 'GameDVR_Enabled' -Type DWord -Value 1
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -Name 'AppCaptureEnabled' -Type DWord -Value 1
    Write-DeskLog 'Restored HKCU GameDVR settings after OOSU10++ (disableGameDvr=false in profile)'
}
if ($cfg.tweaks.disableStickyKeys) {
    $null = Set-RegValue -Path 'HKCU:\Control Panel\Accessibility\StickyKeys' -Name 'Flags' -Type String -Value '506'
    $appliedList.Add('disableStickyKeys')
}
if ($cfg.tweaks.disableMouseAcceleration) {
    $mouseKey = 'HKCU:\Control Panel\Mouse'
    $null = Set-RegValue -Path $mouseKey -Name 'MouseSpeed' -Type String -Value '0'
    $null = Set-RegValue -Path $mouseKey -Name 'MouseThreshold1' -Type String -Value '0'
    $null = Set-RegValue -Path $mouseKey -Name 'MouseThreshold2' -Type String -Value '0'
    $appliedList.Add('disableMouseAcceleration')
}
if ($cfg.tweaks.hideExplorerGallery) {
    $null = Set-RegValue -Path 'HKCU:\Software\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}' -Name 'System.IsPinnedToNameSpaceTree' -Type DWord -Value 0
    $appliedList.Add('hideExplorerGallery')
}
if ($cfg.tweaks.enableClipboardHistory) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Clipboard' -Name 'EnableClipboardHistory' -Type DWord -Value 1
    $appliedList.Add('enableClipboardHistory')
}
if ($cfg.tweaks.disableSearchHighlights) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\SearchSettings' -Name 'IsDynamicSearchBoxEnabled' -Type DWord -Value 0
    $appliedList.Add('disableSearchHighlights')
} elseif ($cfg.tweaks.runOOSU10 -and ((Get-EeaMode -Config $cfg) -ne 'eea')) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\SearchSettings' -Name 'IsDynamicSearchBoxEnabled' -Type DWord -Value 1
    Write-DeskLog 'Restored HKCU Search Highlights after OOSU10++ (disableSearchHighlights=false in profile)'
}
if ($cfg.tweaks.disableScoobe) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement' -Name 'ScoobeSystemSettingEnabled' -Type DWord -Value 0
    $appliedList.Add('disableScoobe')
} elseif ($cfg.tweaks.runOOSU10 -and ((Get-EeaMode -Config $cfg) -ne 'eea')) {
    Remove-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement' -Name 'ScoobeSystemSettingEnabled' -ErrorAction SilentlyContinue
    Write-DeskLog 'Restored HKCU ScoobeSystemSettingEnabled after OOSU10++ (disableScoobe=false in profile)'
}
if ($cfg.tweaks.disableStartAccountNotifications) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'Start_AccountNotifications' -Type DWord -Value 0
    $appliedList.Add('disableStartAccountNotifications')
}
if ($cfg.tweaks.hideExplorerCloudRecommendations) {
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'ShowCloudFilesInQuickAccess' -Type DWord -Value 0
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer' -Name 'ShowRecommendations' -Type DWord -Value 0
    $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name 'ShowSyncProviderNotifications' -Type DWord -Value 0
    $appliedList.Add('hideExplorerCloudRecommendations')
}

# 9. Optional Win11 Classic Context Menu
if ($cfg.tweaks.enableClassicContextMenu) {
    $clsidKey = 'HKCU:\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32'
    if (-not (Test-Path -LiteralPath $clsidKey)) {
        New-Item -Path $clsidKey -Force | Out-Null
    }
    Set-ItemProperty -Path $clsidKey -Name '(Default)' -Value '' -Force
    Write-DeskLog 'Enabled Win11 Classic Context Menu'
    $appliedList.Add('enableClassicContextMenu')
}

# 10. Post-OOBE EEA / EU DMA per-user Geo sync + elevated DeviceRegion re-assert & Edge fallback
$eeaMode = Get-EeaMode -Config $cfg
if ($eeaMode -eq 'eea') {
    $cfgGeoId = if ($null -ne $cfg.eeaRegion.PSObject.Properties['geoId']) { [int]$cfg.eeaRegion.geoId } else { 0 }
    $geoInfo = Get-EeaGeoInfo -CountryCode ([string]$cfg.eeaRegion.country) -ConfiguredGeoId $cfgGeoId

    if ($cfg.eeaRegion.syncUserGeo) {
        $null = Set-RegValue -Path 'HKCU:\Control Panel\International\Geo' -Name 'Nation' -Type String -Value $geoInfo.Nation
        $null = Set-RegValue -Path 'HKCU:\Control Panel\International\Geo' -Name 'Name' -Type String -Value $geoInfo.Name
        Write-DeskLog "Synced current user Geo to $($geoInfo.Name) ($($geoInfo.Nation)); UI language & timezone unchanged."
    }

    if ($isElevated) {
        $drPath = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion'
        $drOk = Set-RegValue -Path $drPath -Name 'DeviceRegion' -Type DWord -Value $geoInfo.Id
        if ($cfg.eeaRegion.syncUserGeo) {
            $null = Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\International\Geo' -Name 'Nation' -Type String -Value $geoInfo.Nation
            $null = Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\International\Geo' -Name 'Name' -Type String -Value $geoInfo.Name
        }
        if ($drOk) {
            Write-DeskLog "Re-asserted EEA DeviceRegion = $($geoInfo.Id) ($($geoInfo.Name))"
        } else {
            $curDr = '<ABSENT>'
            try {
                $exDr = Get-ItemProperty -LiteralPath $drPath -Name 'DeviceRegion' -ErrorAction SilentlyContinue
                if ($null -ne $exDr -and $null -ne $exDr.PSObject.Properties['DeviceRegion']) {
                    $curDr = [string]$exDr.DeviceRegion
                }
            } catch { }
            Write-DeskLog "INFO: EEA DeviceRegion remained $curDr (target $($geoInfo.Id) / $($geoInfo.Name)); online write was blocked or unchanged."
        }
    }

    if ($cfg.eeaRegion.uninstallEdge) {
        $edgeAppDir = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application'
        if ((Test-Path -LiteralPath (Join-Path $edgeAppDir 'msedge.exe')) -and $isElevated) {
            Invoke-EeaEdgeUninstall -ContextLabel 'post-OOBE'
        } elseif (Test-Path -LiteralPath (Join-Path $edgeAppDir 'msedge.exe')) {
            Write-DeskLog 'INFO: Skipping desktop-phase system-level Edge uninstall (non-elevated token; handled during SYSTEM deploy phase).'
        }
    }
} elseif ($eeaMode -eq 'edge_only') {
    # Skip DeviceRegion & Geo sync in edge_only mode; only retry Edge uninstall if msedge.exe is still present & elevated
    $edgeBin = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application\msedge.exe'
    if (Test-Path -LiteralPath $edgeBin) {
        if ($isElevated) {
            Invoke-EeaEdgeUninstall -ContextLabel 'post-OOBE (edge_only retry)'
        } else {
            Write-DeskLog 'INFO: Skipping desktop-phase edge_only Edge retry (non-elevated token; handled during SYSTEM deploy phase).'
        }
    } else {
        Write-DeskLog 'INFO: edge_only mode — msedge.exe already absent; DeviceRegion & user Geo left untouched.'
    }
}

function Get-SessionExplorerPids {
    param([Parameter(Mandatory)][int]$SessionId)
    $pids = @(Get-Process -Name 'explorer' -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $SessionId } |
        Select-Object -ExpandProperty Id)
    return [int[]]$pids
}

function Get-SessionShellState {
    param(
        [Parameter(Mandatory)][int]$SessionId,
        [Parameter(Mandatory)][bool]$HasNative
    )
    $animRunning = (@(Get-Process -Name 'FirstLogonAnim' -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $SessionId }).Count -gt 0)
    $expPids = Get-SessionExplorerPids -SessionId $SessionId
    $trayHwnd = [IntPtr]::Zero
    $trayPid = 0
    $shellReady = $false

    if ($HasNative) {
        try {
            $trayHwnd = [WindsysDesktopShellNative]::FindWindowW('Shell_TrayWnd', $null)
            if ($trayHwnd -ne [IntPtr]::Zero -and [WindsysDesktopShellNative]::IsWindow($trayHwnd)) {
                $pidOut = [uint32]0
                $null = [WindsysDesktopShellNative]::GetWindowThreadProcessId($trayHwnd, [ref]$pidOut)
                $trayPid = [int]$pidOut
                if ($trayPid -gt 0 -and ($expPids -contains $trayPid)) {
                    $shellReady = $true
                }
            }
        } catch {
            $trayHwnd = [IntPtr]::Zero
            $trayPid = 0
            $shellReady = $false
        }
    } else {
        $shellReady = ($expPids.Count -gt 0)
        if ($expPids.Count -gt 0) {
            $trayPid = [int]$expPids[0]
        }
    }

    return @{
        AnimRunning  = $animRunning
        ExplorerPids = $expPids
        TrayHwnd     = $trayHwnd
        TrayPid      = $trayPid
        ShellReady   = $shellReady
    }
}

function Start-ExplorerUnelevatedViaTask {
    param([Parameter(Mandatory)][string]$ExplorerPath)
    $taskName = "WindsysEnsureExplorer_${PID}_$(Get-Random -Maximum 999999)"
    $ts = $null
    $rootFolder = $null
    $registered = $false
    try {
        $ts = New-Object -ComObject 'Schedule.Service'
        $ts.Connect()
        $rootFolder = $ts.GetFolder('\')
        $td = $ts.NewTask(0)
        $currentUser = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
        $td.Principal.UserId = $currentUser
        $td.Principal.LogonType = 3 # TASK_LOGON_INTERACTIVE_TOKEN
        $td.Principal.RunLevel = 0  # TASK_RUNLEVEL_LUA (Medium IL)
        $td.Settings.Enabled = $true
        $td.Settings.AllowDemandStart = $true
        $td.Settings.DisallowStartIfOnBatteries = $false
        $td.Settings.StopIfGoingOnBatteries = $false
        $td.Settings.ExecutionTimeLimit = 'PT1M'
        $action = $td.Actions.Create(0)
        $action.Path = $ExplorerPath
        $regTask = $rootFolder.RegisterTaskDefinition($taskName, $td, 6, $currentUser, $null, 3, $null)
        $registered = $true
        $null = $regTask.Run($null)
        return $true
    } catch {
        Write-DeskLog "WARN: Scheduled task unelevated Explorer launch failed ($taskName): $($_.Exception.Message)"
        return $false
    } finally {
        if ($registered -and $null -ne $rootFolder) {
            Start-Sleep -Milliseconds 500
            try { $rootFolder.DeleteTask($taskName, 0) } catch { }
        }
    }
}

function Test-IsNewShellReady {
    param(
        [Parameter(Mandatory)]$State,
        [int[]]$ExcludedPids = @(),
        [Parameter(Mandatory)][bool]$HasNative
    )
    if ($HasNative) {
        return ($State.ShellReady -and ($State.TrayPid -gt 0) -and ($ExcludedPids -notcontains $State.TrayPid))
    }
    $newPids = @($State.ExplorerPids | Where-Object { $ExcludedPids -notcontains $_ })
    return ($newPids.Count -gt 0)
}

function Wait-ForNewShellReady {
    param(
        [Parameter(Mandatory)][int]$SessionId,
        [int[]]$ExcludedPids = @(),
        [Parameter(Mandatory)][bool]$HasNative,
        [Parameter(Mandatory)][int]$NoProcessTimeoutMs,
        [Parameter(Mandatory)][int]$ShellInitTimeoutMs
    )
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $cur = $null
    while ($true) {
        $cur = Get-SessionShellState -SessionId $SessionId -HasNative $HasNative
        if (Test-IsNewShellReady -State $cur -ExcludedPids $ExcludedPids -HasNative $HasNative) {
            return @{ Ready = $true; Reason = 'ready'; State = $cur; ElapsedMs = [int]$sw.ElapsedMilliseconds }
        }
        $newPids = @($cur.ExplorerPids | Where-Object { $ExcludedPids -notcontains $_ })
        if ($newPids.Count -eq 0 -and $sw.ElapsedMilliseconds -ge $NoProcessTimeoutMs) {
            return @{ Ready = $false; Reason = 'no-explorer-process'; State = $cur; ElapsedMs = [int]$sw.ElapsedMilliseconds }
        }
        if ($sw.ElapsedMilliseconds -ge $ShellInitTimeoutMs) {
            return @{ Ready = $false; Reason = 'tray-timeout'; State = $cur; ElapsedMs = [int]$sw.ElapsedMilliseconds }
        }
        Start-Sleep -Milliseconds 250
    }
}

function Test-ShellStable {
    param(
        [Parameter(Mandatory)][int]$SessionId,
        [int[]]$ExcludedPids = @(),
        [Parameter(Mandatory)][bool]$HasNative,
        [int]$StableMs = 2000
    )
    Start-Sleep -Milliseconds $StableMs
    $cur = Get-SessionShellState -SessionId $SessionId -HasNative $HasNative
    return @{
        Stable = (Test-IsNewShellReady -State $cur -ExcludedPids $ExcludedPids -HasNative $HasNative)
        State  = $cur
    }
}

function Ensure-DesktopShellNative {
    try {
        if (-not ('WindsysDesktopShellNative' -as [type])) {
            $nativeCode = @'
using System;
using System.Runtime.InteropServices;
public static class WindsysDesktopShellNative {
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr FindWindowW(string lpClassName, string lpWindowName);
    [DllImport("user32.dll", SetLastError = true)]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("user32.dll")]
    public static extern bool IsWindow(IntPtr hWnd);
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern bool SystemParametersInfoW(uint uiAction, uint uiParam, string pvParam, uint fWinIni);
}
'@
            Add-Type -TypeDefinition $nativeCode -ErrorAction Stop | Out-Null
        }
        return ($null -ne ('WindsysDesktopShellNative' -as [type]))
    } catch {
        Write-DeskLog "INFO: Win32 shell probe unavailable, falling back to process-only checks: $($_.Exception.Message)"
        return $false
    }
}

function Apply-CustomDesktopAndLockScreenWallpaper {
    param([switch]$SkipLockScreen)
    if ($null -eq $cfg.deployUi) { return }
    $wpFile = [string]$cfg.deployUi.wallpaperFile
    if (-not [string]::IsNullOrWhiteSpace($wpFile)) {
        $wpPath = Join-Path $env:SystemRoot ("Web\Wallpaper\Windsys\" + $wpFile.Trim())
        if (Test-Path -LiteralPath $wpPath) {
            # Keep Spotlight disabled on desktop so custom wallpaper is never overridden on Admin/NewAccount (remains unlocked)
            $spKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings'
            $null = Set-RegValue -Path $spKey -Name 'EnabledState' -Type DWord -Value 0
            $null = Set-RegValue -Path $spKey -Name 'OneTimeUpgrade' -Type DWord -Value 1
            $null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager' -Name 'SubscribedContent-338387Enabled' -Type DWord -Value 0
            $deskKey = 'HKCU:\Control Panel\Desktop'
            $null = Set-RegValue -Path $deskKey -Name 'WallPaper' -Type String -Value $wpPath
            $null = Set-RegValue -Path $deskKey -Name 'WallpaperStyle' -Type String -Value '10'
            $null = Set-RegValue -Path $deskKey -Name 'TileWallpaper' -Type String -Value '0'
            $hasSpi = Ensure-DesktopShellNative
            if ($hasSpi) {
                try {
                    $spiOk = [WindsysDesktopShellNative]::SystemParametersInfoW(0x0014, 0, $wpPath, 0x03)
                    Write-DeskLog "Applied custom desktop wallpaper via SystemParametersInfoW (ok=$spiOk, path=$wpPath)"
                } catch {
                    Write-DeskLog "WARN: SystemParametersInfoW failed for desktop wallpaper: $($_.Exception.Message)"
                }
            }
            if (-not $SkipLockScreen) { $appliedList.Add('customWallpaper') }
        } else {
            Write-DeskLog "INFO: Configured desktop wallpaper not found at $wpPath, skipping."
        }
    }

    if ($SkipLockScreen) { return }
    $lsFile = [string]$cfg.deployUi.lockScreenFile
    if (-not [string]::IsNullOrWhiteSpace($lsFile)) {
        $lsPath = Join-Path $env:SystemRoot ("Web\Screen\" + $lsFile.Trim())
        if (Test-Path -LiteralPath $lsPath) {
            $cdm = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'
            $null = Set-RegValue -Path $cdm -Name 'RotatingLockScreenEnabled' -Type DWord -Value 0
            $null = Set-RegValue -Path $cdm -Name 'RotatingLockScreenOverlayEnabled' -Type DWord -Value 0
            try {
                Add-Type -AssemblyName System.Runtime.WindowsRuntime -ErrorAction Stop
                $null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
                $null = [Windows.System.UserProfile.LockScreen, Windows.System.UserProfile, ContentType = WindowsRuntime]
                $asTaskOp = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
                    $_.Name -eq 'AsTask' -and
                    $_.GetParameters().Count -eq 1 -and
                    $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
                }) | Select-Object -First 1
                $asTaskAct = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
                    $_.Name -eq 'AsTask' -and
                    $_.GetParameters().Count -eq 1 -and
                    $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction'
                }) | Select-Object -First 1
                if ($null -eq $asTaskOp -or $null -eq $asTaskAct) {
                    throw 'WinRT AsTask bridge methods not found.'
                }
                $sfOp = [Windows.Storage.StorageFile]::GetFileFromPathAsync($lsPath)
                $sfTask = $asTaskOp.MakeGenericMethod([Windows.Storage.StorageFile]).Invoke($null, @($sfOp))
                if (-not $sfTask.Wait(15000)) {
                    throw 'Timed out loading lock screen StorageFile (15s).'
                }
                $storageFile = $sfTask.Result
                $lsAction = [Windows.System.UserProfile.LockScreen]::SetImageFileAsync($storageFile)
                $lsTask = $asTaskAct.Invoke($null, @($lsAction))
                if (-not $lsTask.Wait(15000)) {
                    throw 'Timed out applying lock screen image (15s).'
                }
                Write-DeskLog "Applied unlocked custom lock screen via WinRT LockScreen API (path=$lsPath)"
                $appliedList.Add('customLockScreen')
            } catch {
                Write-DeskLog "WARN: WinRT LockScreen::SetImageFileAsync failed (path=$lsPath): $($_.Exception.Message)"
            }
        } else {
            Write-DeskLog "INFO: Configured lock screen wallpaper not found at $lsPath, skipping."
        }
    }
}

function Invoke-SafeExplorerRestart {
    $mySessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
    if ($mySessionId -eq 0) {
        Write-DeskLog 'INFO: Non-interactive Session 0; skipping Explorer restart.'
        return
    }

    if ($isElevated) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name 'AutoRestartShell' -Type DWord -Value 1
    }

    $hasNative = Ensure-DesktopShellNative

    # Phase A: Wait until FirstLogonAnim exits and shell creates Shell_TrayWnd (avoid premature kill)
    $readySw = [System.Diagnostics.Stopwatch]::StartNew()
    $st = Get-SessionShellState -SessionId $mySessionId -HasNative $hasNative
    $waitedForReady = $false
    $readyWaitMs = 0
    if (-not ((-not $st.AnimRunning) -and $st.ShellReady)) {
        $waitedForReady = $true
        Write-DeskLog ("Waiting for desktop shell readiness before Explorer restart (session={0}, firstLogonAnim={1}, trayHwnd=0x{2}, explorerPids=[{3}])." -f $mySessionId, $st.AnimRunning, $st.TrayHwnd.ToString('X'), ($st.ExplorerPids -join ','))
        while ($readySw.ElapsedMilliseconds -lt 45000) {
            Start-Sleep -Milliseconds 500
            $st = Get-SessionShellState -SessionId $mySessionId -HasNative $hasNative
            if ((-not $st.AnimRunning) -and $st.ShellReady) {
                break
            }
        }
    }
    $readyWaitMs = [int]$readySw.ElapsedMilliseconds
    if ((-not $st.AnimRunning) -and $st.ShellReady) {
        if ($waitedForReady) {
            Start-Sleep -Milliseconds 1500
            $st = Get-SessionShellState -SessionId $mySessionId -HasNative $hasNative
            Write-DeskLog ("Desktop shell ready after {0}ms (trayHwnd=0x{1}, trayPid={2}, explorerPids=[{3}])." -f $readyWaitMs, $st.TrayHwnd.ToString('X'), $st.TrayPid, ($st.ExplorerPids -join ','))
        }
    } else {
        Write-DeskLog ("INFO: Shell readiness wait timed out after {0}ms (firstLogonAnim={1}, shellReady={2}, explorerPids=[{3}])." -f $readyWaitMs, $st.AnimRunning, $st.ShellReady, ($st.ExplorerPids -join ','))
    }

    # Phase B: Stop only current-session explorer.exe PIDs and wait for those PIDs to exit
    $oldPids = Get-SessionExplorerPids -SessionId $mySessionId
    $excludedPids = [int[]]@()
    $stopWaitMs = 0
    if ($oldPids.Count -gt 0) {
        $stopSw = [System.Diagnostics.Stopwatch]::StartNew()
        foreach ($opid in $oldPids) {
            Stop-Process -Id $opid -Force -ErrorAction SilentlyContinue
        }
        $remainingOld = [int[]]@($oldPids)
        while ($stopSw.ElapsedMilliseconds -lt 5000) {
            $alive = Get-SessionExplorerPids -SessionId $mySessionId
            $remainingOld = [int[]]@($oldPids | Where-Object { $alive -contains $_ })
            if ($remainingOld.Count -eq 0) { break }
            Start-Sleep -Milliseconds 200
        }
        $stopWaitMs = [int]$stopSw.ElapsedMilliseconds
        $excludedPids = $remainingOld
    } else {
        Write-DeskLog "INFO: No existing explorer.exe in session $mySessionId; skipping stop and proceeding directly to shell launch."
    }

    # Phase D: Wait for Winlogon auto-restart first, else launch (unelevated when elevated) up to 3 attempts
    $verified = $false
    $launchMethod = 'none'
    $finalState = Get-SessionShellState -SessionId $mySessionId -HasNative $hasNative
    $explorerExe = Join-Path $env:SystemRoot 'explorer.exe'

    if ($oldPids.Count -gt 0) {
        $wlWait = Wait-ForNewShellReady -SessionId $mySessionId -ExcludedPids $excludedPids -HasNative $hasNative -NoProcessTimeoutMs 4000 -ShellInitTimeoutMs 12000
        $finalState = $wlWait.State
        if ($wlWait.Ready) {
            $stab = Test-ShellStable -SessionId $mySessionId -ExcludedPids $excludedPids -HasNative $hasNative -StableMs 2000
            $finalState = $stab.State
            if ($stab.Stable) {
                $verified = $true
                $launchMethod = 'winlogon-autorestart'
            }
        }
    }

    if (-not $verified) {
        for ($attempt = 1; $attempt -le 3; $attempt++) {
            $preCheck = Get-SessionShellState -SessionId $mySessionId -HasNative $hasNative
            if (Test-IsNewShellReady -State $preCheck -ExcludedPids $excludedPids -HasNative $hasNative) {
                $stab = Test-ShellStable -SessionId $mySessionId -ExcludedPids $excludedPids -HasNative $hasNative -StableMs 2000
                $finalState = $stab.State
                if ($stab.Stable) {
                    $verified = $true
                    $launchMethod = 'winlogon-autorestart'
                    break
                }
            }

            if ($isElevated) {
                if (($attempt -eq 1 -or $attempt -eq 3) -and (Start-ExplorerUnelevatedViaTask -ExplorerPath $explorerExe)) {
                    $launchMethod = 'scheduled-task-unelevated'
                } else {
                    try { Start-Process -FilePath $explorerExe | Out-Null } catch { Write-DeskLog "WARN: Direct Explorer launch failed: $($_.Exception.Message)" }
                    $launchMethod = 'direct-launch-fallback'
                }
            } else {
                try { Start-Process -FilePath $explorerExe | Out-Null } catch { Write-DeskLog "WARN: Direct Explorer launch failed: $($_.Exception.Message)" }
                $launchMethod = 'direct-launch'
            }

            $waitRes = Wait-ForNewShellReady -SessionId $mySessionId -ExcludedPids $excludedPids -HasNative $hasNative -NoProcessTimeoutMs 5000 -ShellInitTimeoutMs 12000
            $finalState = $waitRes.State
            if ($waitRes.Ready) {
                $stab = Test-ShellStable -SessionId $mySessionId -ExcludedPids $excludedPids -HasNative $hasNative -StableMs 2000
                $finalState = $stab.State
                if ($stab.Stable) {
                    $verified = $true
                    break
                }
                Write-DeskLog ("WARN: Explorer launch attempt {0} ({1}) did not stabilize (reason=unstable-after-2000ms, currentPids=[{2}], trayHwnd=0x{3})." -f $attempt, $launchMethod, ($finalState.ExplorerPids -join ','), $finalState.TrayHwnd.ToString('X'))
            } else {
                Write-DeskLog ("WARN: Explorer launch attempt {0} ({1}) did not stabilize (reason={2}, currentPids=[{3}], trayHwnd=0x{4})." -f $attempt, $launchMethod, $waitRes.Reason, ($finalState.ExplorerPids -join ','), $finalState.TrayHwnd.ToString('X'))
            }
        }
    }

    # Phase E: Refresh icon cache & honest outcome logging
    if ($verified) {
        if ($hasNative) {
            try { [WindsysDesktopShellNative]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero) } catch { }
        }
        $ie4uinit = Join-Path $env:SystemRoot 'System32\ie4uinit.exe'
        if (Test-Path -LiteralPath $ie4uinit) {
            try {
                $ip = Start-Process -FilePath $ie4uinit -ArgumentList '-show' -WindowStyle Hidden -PassThru
                if ($null -ne $ip) { $null = $ip.WaitForExit(5000) }
            } catch { }
        }
        $newPidDisplay = if ($finalState.TrayPid -gt 0) {
            $finalState.TrayPid
        } else {
            $newPids = @($finalState.ExplorerPids | Where-Object { $excludedPids -notcontains $_ })
            if ($newPids.Count -gt 0) { $newPids[0] } else { 0 }
        }
        Write-DeskLog ("Restarted Explorer cleanly after applying desktop tweaks (method={0}, oldPids=[{1}], newPid={2}, trayHwnd=0x{3}, readyWaitMs={4}, stopWaitMs={5})." -f $launchMethod, ($oldPids -join ','), $newPidDisplay, $finalState.TrayHwnd.ToString('X'), $readyWaitMs, $stopWaitMs)
    } else {
        Write-DeskLog ("WARN: Explorer shell did not stabilize after restart attempts (session={0}, oldPids=[{1}], currentPids=[{2}], trayHwnd=0x{3})." -f $mySessionId, ($oldPids -join ','), ($finalState.ExplorerPids -join ','), $finalState.TrayHwnd.ToString('X'))
    }
}

# 11. Apply custom unlocked desktop/lockscreen wallpaper, refresh params, and run shell-readiness-gated Explorer restart
Apply-CustomDesktopAndLockScreenWallpaper

try {
    $paramProc = Start-Process -FilePath 'rundll32.exe' -ArgumentList 'user32.dll,UpdatePerUserSystemParameters' -WindowStyle Hidden -PassThru
    if ($null -ne $paramProc) { $null = $paramProc.WaitForExit(10000) }
} catch { }

if (-not $SkipExplorerRestart) {
    try {
        Invoke-SafeExplorerRestart
    } catch {
        Write-DeskLog "WARN: Explorer restart failed: $($_.Exception.Message)"
    }
    # Re-apply desktop wallpaper once after Explorer stabilizes so Spotlight/first-logon shell init cannot overwrite it
    Apply-CustomDesktopAndLockScreenWallpaper -SkipLockScreen
}

Write-DeskLog ("Summary: applied={0} [{1}] skipped={2} [{3}]" -f $appliedList.Count, ($appliedList -join ','), $skippedList.Count, ($skippedList -join ','))
Write-DeskLog 'Apply-DesktopOpt.ps1 completed.'
exit 0
