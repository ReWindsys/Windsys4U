#Requires -Version 5.1
<#
.SYNOPSIS
    Windsys For You - Deployment-phase optimization & privacy script (runs as SYSTEM).
    Replaces legacy WPD.exe (2021) and unsafe parts of SysOpt_Desktop.bat.
    NEVER disables defragsvc/ScheduledDefrag (preserves SSD TRIM) and NEVER clears BootExecute.
#>
param(
    [string]$ConfigPath = (Join-Path $PSScriptRoot 'config.json')
)

$ErrorActionPreference = 'Continue'
$LogPath = Join-Path $env:SystemRoot 'Temp\WindsysModernOpt.log'

function Write-OptLog {
    param([string]$Message)
    $ts = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    $line = "[$ts] [DEPLOY] $Message"
    try {
        Add-Content -LiteralPath $LogPath -Value $line -Encoding UTF8
    } catch { }
}

function Set-RegValue {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][ValidateSet('DWord', 'String', 'ExpandString', 'MultiString')][string]$Type,
        [Parameter(Mandatory)]$Value
    )
    try {
        if (-not (Test-Path -LiteralPath $Path)) {
            New-Item -Path $Path -Force | Out-Null
        }
        New-ItemProperty -Path $Path -Name $Name -Value $Value -PropertyType $Type -Force | Out-Null
    } catch {
        Write-OptLog "WARN: Failed to set $Path\$Name -> $($_.Exception.Message)"
    }
}

Write-OptLog "Starting Apply-DeployOpt.ps1 with config: $ConfigPath"
if (-not (Test-Path -LiteralPath $ConfigPath)) {
    Write-OptLog "ERROR: config.json not found, aborting."
    exit 0
}

try {
    $cfg = Get-Content -LiteralPath $ConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
} catch {
    Write-OptLog "ERROR: Failed to parse config.json: $($_.Exception.Message)"
    exit 0
}

# 1. Re-enforce critical Win11 24H2-26H2 bypass & BitLocker protection
if ($cfg.bypass.oobeBypassNro) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE' -Name 'BypassNRO' -Type DWord -Value 1
    Write-OptLog 'Enforced OOBE\BypassNRO = 1'
}
if ($cfg.bypass.preventBitLockerAutoEncrypt) {
    Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\BitLocker' -Name 'PreventDeviceEncryption' -Type DWord -Value 1
    Write-OptLog 'Enforced BitLocker\PreventDeviceEncryption = 1'
}
if ($cfg.bypass.hideUnsupportedHardwareWatermark) {
    Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\UnsupportedHardwareNotificationCache' -Name 'SV2' -Type DWord -Value 0
    Write-OptLog 'Hidden unsupported hardware watermark for .DEFAULT profile (SV2 = 0)'
}

# 2. Native Windows 11 sudo mode (0=disabled, 1=forceNewWindow, 2=disableInput, 3=normal/inline)
$sudoMap = @{
    'off'          = 0
    'newWindow'    = 1
    'disableInput' = 2
    'inline'       = 3
}
$sudoKey = [string]$cfg.features.builtinSudoMode
if ($sudoMap.ContainsKey($sudoKey)) {
    $sudoVal = $sudoMap[$sudoKey]
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo' -Name 'Enabled' -Type DWord -Value $sudoVal
    Write-OptLog "Set native sudo Enabled = $sudoVal ($sudoKey)"
}

# 3. EEA / EU DMA Region (pure safe registry, NEVER touches IntegratedServicesRegionPolicySet.json)
if ($cfg.eeaRegion -and $cfg.eeaRegion.enabled) {
    $geoMap = @{ 'IE' = 68; 'DE' = 94; 'FR' = 84 }
    $country = ([string]$cfg.eeaRegion.country).ToUpper()
    if (-not $geoMap.ContainsKey($country)) { $country = 'IE' }
    $geoId = $geoMap[$country]
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion' -Name 'DeviceRegion' -Type DWord -Value $geoId
    Write-OptLog "Set EEA DeviceRegion = $geoId ($country)"

    # Optional safe system-level uninstall of Edge browser ONLY (runs as SYSTEM; strictly preserves EdgeWebView2!)
    if ($cfg.eeaRegion.uninstallEdge) {
        $edgeAppDir = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application'
        if (Test-Path -LiteralPath $edgeAppDir) {
            Stop-Process -Name 'msedge' -Force -ErrorAction SilentlyContinue
            $setupCandidates = Get-ChildItem -Path $edgeAppDir -Recurse -Filter 'setup.exe' -ErrorAction SilentlyContinue |
                Where-Object { $_.Directory.Name -eq 'Installer' -and $_.FullName -notmatch 'EdgeWebView' } |
                Sort-Object LastWriteTime -Descending
            if ($setupCandidates -and $setupCandidates.Count -gt 0) {
                $edgeSetup = $setupCandidates[0].FullName
                Write-OptLog "Attempting SYSTEM-level EEA Edge uninstall via: $edgeSetup"
                try {
                    $proc = Start-Process -FilePath $edgeSetup -ArgumentList '--uninstall --msedge --system-level --verbose-logging --force-uninstall' -Wait -PassThru -WindowStyle Hidden
                    $stillPresent = Test-Path -LiteralPath (Join-Path $edgeAppDir 'msedge.exe')
                    Write-OptLog "Edge uninstall exited with code: $($proc.ExitCode); msedge.exe still present: $stillPresent"
                } catch {
                    Write-OptLog "WARN: Edge uninstall failed: $($_.Exception.Message)"
                }
            } else {
                Write-OptLog 'INFO: Edge installer setup.exe not found; skipped.'
            }
        } else {
            Write-OptLog 'INFO: Microsoft Edge application directory not present.'
        }
    }
}

# 4. Firewall profiles (keep mpssvc service running so Store/WSL2/Network stay healthy!)
if ([string]$cfg.tweaks.firewall -eq 'disabled_profiles') {
    try {
        Set-Service -Name 'mpssvc' -StartupType Automatic -ErrorAction SilentlyContinue
        Start-Service -Name 'mpssvc' -ErrorAction SilentlyContinue
    } catch { }
    foreach ($prof in @('DomainProfile', 'StandardProfile', 'PublicProfile')) {
        Set-RegValue -Path "HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\$prof" -Name 'EnableFirewall' -Type DWord -Value 0
    }
    try {
        & netsh.exe advfirewall set allprofiles state off | Out-Null
    } catch { }
    Write-OptLog 'Disabled Firewall profiles (mpssvc service kept running)'
}

# 5. SmartScreen
if ([string]$cfg.tweaks.smartScreen -eq 'disabled') {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' -Name 'EnableSmartScreen' -Type DWord -Value 0
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' -Name 'SmartScreenEnabled' -Type String -Value 'Off'
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Edge' -Name 'SmartScreenEnabled' -Type DWord -Value 0
    Write-OptLog 'Disabled SmartScreen policies'
}

# 6. Windows Defender notification hygiene
if ([string]$cfg.tweaks.defender -eq 'enabled') {
    # Ensure Defender is NOT accidentally disabled by legacy policies
    Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender' -Name 'DisableAntiSpyware' -ErrorAction SilentlyContinue
    Write-OptLog 'Ensured Windows Defender remains enabled'
} elseif ([string]$cfg.tweaks.defender -eq 'disabled') {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender' -Name 'DisableAntiSpyware' -Type DWord -Value 1
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection' -Name 'DisableRealtimeMonitoring' -Type DWord -Value 1
    Write-OptLog 'Applied Defender disable policy (note: Tamper Protection may restrict runtime override)'
}

# 7. Modern Telemetry & Privacy (replaces WPD.exe 2021)
if ($cfg.tweaks.disableTelemetry) {
    $regItems = @(
        @{ P = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection'; N = 'AllowTelemetry'; T = 'DWord'; V = 0 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; N = 'AllowTelemetry'; T = 'DWord'; V = 0 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; N = 'DoNotShowFeedbackNotifications'; T = 'DWord'; V = 1 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\SQMClient\Windows'; N = 'CEIPEnable'; T = 'DWord'; V = 0 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppCompat'; N = 'AITEnable'; T = 'DWord'; V = 0 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppCompat'; N = 'DisableInventory'; T = 'DWord'; V = 1 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppCompat'; N = 'DisableUAR'; T = 'DWord'; V = 1 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\TabletPC'; N = 'PreventHandwritingDataSharing'; T = 'DWord'; V = 1 },
        @{ P = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\TextInput'; N = 'AllowLinguisticDataCollection'; T = 'DWord'; V = 0 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo'; N = 'DisabledByGroupPolicy'; T = 'DWord'; V = 1 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\CurrentVersion\Software Protection Platform'; N = 'NoGenTicket'; T = 'DWord'; V = 1 },
        @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent'; N = 'DisableWindowsConsumerFeatures'; T = 'DWord'; V = 1 }
    )
    foreach ($item in $regItems) {
        Set-RegValue -Path $item.P -Name $item.N -Type $item.T -Value $item.V
    }

    # Disable DiagTrack service cleanly
    try {
        Stop-Service -Name 'DiagTrack' -Force -ErrorAction SilentlyContinue
        Set-Service -Name 'DiagTrack' -StartupType Disabled -ErrorAction SilentlyContinue
    } catch { }

    # Disable safe telemetry scheduled tasks ONLY (NEVER touch Defrag / SSD TRIM!)
    $safeTasks = @(
        '\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser',
        '\Microsoft\Windows\Application Experience\ProgramDataUpdater',
        '\Microsoft\Windows\Application Experience\StartupAppTask',
        '\Microsoft\Windows\Autochk\Proxy',
        '\Microsoft\Windows\Customer Experience Improvement Program\Consolidator',
        '\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip',
        '\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector',
        '\Microsoft\Windows\Feedback\Siuf\DmClient',
        '\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload'
    )
    foreach ($tn in $safeTasks) {
        try {
            & schtasks.exe /Change /DISABLE /TN $tn 2>&1 | Out-Null
        } catch { }
    }
    Write-OptLog 'Applied modern telemetry & privacy settings (SSD TRIM & BootExecute preserved)'
}

# 7b. Windows Error Reporting (independently controlled by disableWer, decoupled from disableTelemetry)
if ($cfg.tweaks.disableWer) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting' -Name 'Disabled' -Type DWord -Value 1
    Write-OptLog 'Disabled Windows Error Reporting via policy'
}

# 7c. Machine-wide startup delay & SIUF feedback rules (HKLM belongs in SYSTEM deploy script)
if ($cfg.tweaks.disableStartupDelay) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Serialize' -Name 'StartupDelayInMSec' -Type DWord -Value 0
    Write-OptLog 'Set Explorer\Serialize\StartupDelayInMSec = 0'
}
if ($cfg.tweaks.disableSiufFeedback) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Siuf\Rules' -Name 'NumberOfSIUFInPeriod' -Type DWord -Value 0
    Write-OptLog 'Set HKLM Siuf\Rules\NumberOfSIUFInPeriod = 0'
}

# 8. Privacy experience suppression
if ($cfg.tweaks.disablePrivacyExperience) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE' -Name 'DisablePrivacyExperience' -Type DWord -Value 1
    Write-OptLog 'Disabled OOBE privacy experience prompt'
}

# 9. Copilot, Recall & Widgets Policies (Win11 24H2-26H2)
if ($cfg.tweaks.disableCopilot) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot' -Name 'TurnOffWindowsCopilot' -Type DWord -Value 1
    Write-OptLog 'Disabled Windows Copilot via policy'
}
if ($cfg.tweaks.disableRecall) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsAI' -Name 'DisableAIDataAnalysis' -Type DWord -Value 1
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsAI' -Name 'AllowRecallEnablement' -Type DWord -Value 0
    Write-OptLog 'Disabled Windows Recall / AI Data Analysis via policy'
}
if ($cfg.tweaks.disableWidgetsPolicy) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Dsh' -Name 'AllowNewsAndInterests' -Type DWord -Value 0
    Write-OptLog 'Disabled Widgets / NewsAndInterests via policy'
}

# 10. KB5028723 Personal Data Export Notice suppression
if ($cfg.tweaks.disablePersonalDataExportNotice) {
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection' -Name 'PersonalDataExportedNoticeShown' -Type DWord -Value 1
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE' -Name 'DisableVoice' -Type DWord -Value 1
}

# 11. CrashControl sane defaults (keep dump & auto-reboot on BSOD; NEVER touch BootExecute!)
Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CrashControl' -Name 'LogEvent' -Type DWord -Value 1
Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CrashControl' -Name 'AutoReboot' -Type DWord -Value 1

# 12. Reserved Storage (optional)
if ($cfg.tweaks.disableReservedStorage) {
    try {
        & dism.exe /Online /Set-ReservedStorageState /State:Disabled 2>&1 | Out-Null
        Write-OptLog 'Disabled Windows Reserved Storage'
    } catch {
        Write-OptLog "WARN: Reserved storage toggle failed: $($_.Exception.Message)"
    }
}

# 13. Like LTSC Feature Update lock (re-enforce)
if ($cfg.likeLtsc -and $cfg.likeLtsc.pauseFeatureUpdates -and -not [string]::IsNullOrWhiteSpace([string]$cfg.likeLtsc.targetReleaseVersion)) {
    $trv = [string]$cfg.likeLtsc.targetReleaseVersion
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'TargetReleaseVersion' -Type DWord -Value 1
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'ProductVersion' -Type String -Value 'Windows 11'
    Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'TargetReleaseVersionInfo' -Type String -Value $trv
    Write-OptLog "Enforced Like LTSC TargetReleaseVersionInfo = $trv"
}

# 14. Optional OOSU10++ silent invocation
if ($cfg.tweaks.runOOSU10) {
    $ooExe = Join-Path $env:SystemDrive 'Windsys_Setup\Privacy\OOSU10.exe'
    $ooCfg = Join-Path $env:SystemDrive 'Windsys_Setup\Privacy\ooshutup10.cfg'
    if ((Test-Path -LiteralPath $ooExe) -and (Test-Path -LiteralPath $ooCfg)) {
        try {
            Start-Process -FilePath $ooExe -ArgumentList "`"$ooCfg`" /quiet" -Wait -WindowStyle Hidden
            Write-OptLog 'Executed OOSU10++ with ooshutup10.cfg'
        } catch {
            Write-OptLog "WARN: OOSU10++ failed: $($_.Exception.Message)"
        }
    } else {
        Write-OptLog 'INFO: runOOSU10 requested but OOSU10.exe or cfg not found, skipped.'
    }
}

Write-OptLog 'Apply-DeployOpt.ps1 completed.'
exit 0
