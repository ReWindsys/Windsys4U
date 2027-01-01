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
    $appliedList.Add('disableWidgetsPolicy')
}

# 8. Explorer, Wallpaper, NumLock & Taskbar preferences
$null = Set-RegValue -Path 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name 'AutoRestartShell' -Type DWord -Value 1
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

Write-DeskLog ("Summary: applied={0} [{1}] skipped={2} [{3}]" -f $appliedList.Count, ($appliedList -join ','), $skippedList.Count, ($skippedList -join ','))
Write-DeskLog 'Apply-DesktopOpt.ps1 completed.'
exit 0
