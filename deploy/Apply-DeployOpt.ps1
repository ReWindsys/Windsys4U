#Requires -Version 5.1
<#
.SYNOPSIS
    Windsys For You - Deployment-phase optimization & privacy script (runs as SYSTEM or elevated).
    Replaces legacy WPD.exe (2021) and unsafe parts of SysOpt_Desktop.bat.
    NEVER disables defragsvc/ScheduledDefrag (preserves SSD TRIM) and NEVER clears BootExecute.
#>
param(
    [string]$ConfigPath = (Join-Path $PSScriptRoot 'config.json'),
    [ValidateSet('Deploy', 'FirstLogon', 'ReassertPolicies')][string]$Phase = 'Deploy',
    [string]$PrivacyDir = (Join-Path $env:SystemDrive 'Windsys_Setup\Privacy')
)

$ErrorActionPreference = 'Continue'
$LogPath = Join-Path $env:SystemRoot 'Temp\WindsysModernOpt.log'

function Write-OptLog {
    param([string]$Message)
    $ts = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    $line = "[$ts] [DEPLOY/$Phase] $Message"
    try {
        Add-Content -LiteralPath $LogPath -Value $line -Encoding UTF8
    } catch { }
}

$commonLib = Join-Path $PSScriptRoot 'Common-OptLib.ps1'
if (Test-Path -LiteralPath $commonLib) {
    . $commonLib
}

function Invoke-OOSU10 {
    if (-not $cfg.tweaks.runOOSU10) { return }
    $ooExe = Join-Path $PrivacyDir 'OOSU10.exe'
    $ooCfg = Join-Path $PrivacyDir 'ooshutup10.cfg'
    if ((Test-Path -LiteralPath $ooExe) -and (Test-Path -LiteralPath $ooCfg)) {
        try {
            $proc = Start-Process -FilePath $ooExe -ArgumentList "`"$ooCfg`" /quiet" -Wait -PassThru -WindowStyle Hidden
            Write-OptLog "Executed OOSU10++ before ModernOpt policies (exit=$($proc.ExitCode))"
        } catch {
            Write-OptLog "WARN: OOSU10++ failed: $($_.Exception.Message)"
        }
    } else {
        Write-OptLog "INFO: runOOSU10 requested but OOSU10.exe or cfg not found in $PrivacyDir, skipped."
    }
}

function Apply-EeaDeviceRegion {
    $eeaMode = Get-EeaMode -Config $cfg
    if ($eeaMode -ne 'eea') { return }
    $cfgGeoId = if ($null -ne $cfg.eeaRegion.PSObject.Properties['geoId']) { [int]$cfg.eeaRegion.geoId } else { 0 }
    $geo = Get-EeaGeoInfo -CountryCode ([string]$cfg.eeaRegion.country) -ConfiguredGeoId $cfgGeoId
    $drOk = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion' -Name 'DeviceRegion' -Type DWord -Value $geo.Id
    if ($drOk) {
        Write-OptLog "Set EEA DeviceRegion = $($geo.Id) ($($geo.Name))"
    } else {
        Write-OptLog "INFO: EEA DeviceRegion target $($geo.Id) ($($geo.Name)) was not applied online (see UCPD/WARN line above)."
    }
    if ($cfg.eeaRegion.syncUserGeo) {
        $defGeo = 'Registry::HKEY_USERS\.DEFAULT\Control Panel\International\Geo'
        $null = Set-RegValue -Path $defGeo -Name 'Nation' -Type String -Value ([string]$geo.Id)
        $null = Set-RegValue -Path $defGeo -Name 'Name' -Type String -Value $geo.Name
        Write-OptLog "Synced .DEFAULT Geo = $($geo.Name) ($($geo.Id))"

        if ($Phase -eq 'Deploy') {
            # Pre-OOBE reinforcement: write Oobe.xml and re-write Default NTUSER.DAT Geo to defeat zh-CN ISO specialize reset
            $oobeXml = "<?xml version=`"1.0`" encoding=`"utf-8`"?>`r`n<FirstExperience>`r`n  <oobe>`r`n    <defaults>`r`n      <location>$($geo.Id)</location>`r`n    </defaults>`r`n  </oobe>`r`n</FirstExperience>`r`n"
            $utf8NoBom = [System.Text.UTF8Encoding]::new($false)
            foreach ($rel in @('System32\Oobe\Info\Oobe.xml', 'System32\Oobe\Info\default\Oobe.xml')) {
                $oobePath = Join-Path $env:SystemRoot $rel
                try {
                    $parent = Split-Path -Parent $oobePath
                    if (-not (Test-Path -LiteralPath $parent)) {
                        New-Item -ItemType Directory -Path $parent -Force | Out-Null
                    }
                    [System.IO.File]::WriteAllText($oobePath, $oobeXml, $utf8NoBom)
                    Write-OptLog "Wrote Oobe.xml default location = $($geo.Id) ($($geo.Name)) -> $oobePath"
                } catch {
                    Write-OptLog "WARN: Failed writing $oobePath -> $($_.Exception.Message)"
                }
            }

            $ntuserPath = Join-Path $env:SystemDrive 'Users\Default\NTUSER.DAT'
            if (Test-Path -LiteralPath $ntuserPath) {
                $mountKey = 'HKLM\WFY_DEFUSER_GEO'
                $loaded = $false
                $prevEap = $ErrorActionPreference
                try {
                    $ErrorActionPreference = 'Continue'
                    $loadOut = (& reg.exe load $mountKey $ntuserPath 2>&1 | ForEach-Object { [string]$_ }) -join ' '
                    if ($LASTEXITCODE -eq 0) {
                        $loaded = $true
                        $defUserGeo = "$mountKey\Control Panel\International\Geo"
                        & reg.exe add $defUserGeo /v Nation /t REG_SZ /d ([string]$geo.Id) /f 2>&1 | Out-Null
                        & reg.exe add $defUserGeo /v Name /t REG_SZ /d $geo.Name /f 2>&1 | Out-Null
                        Write-OptLog "Synced Default NTUSER.DAT Geo = $($geo.Name) ($($geo.Id)) pre-OOBE"
                    } else {
                        Write-OptLog "WARN: reg load Default NTUSER.DAT skipped (exit=$LASTEXITCODE): $loadOut"
                    }
                } catch {
                    Write-OptLog "WARN: Failed updating Default NTUSER.DAT Geo -> $($_.Exception.Message)"
                } finally {
                    if ($loaded) {
                        [GC]::Collect()
                        [GC]::WaitForPendingFinalizers()
                        for ($attempt = 1; $attempt -le 5; $attempt++) {
                            & reg.exe unload $mountKey 2>&1 | Out-Null
                            if ($LASTEXITCODE -eq 0) {
                                $loaded = $false
                                break
                            }
                            Start-Sleep -Milliseconds (250 * $attempt)
                        }
                        if ($loaded) {
                            Write-OptLog "WARN: Failed to unload $mountKey after 5 attempts."
                        }
                    }
                    $ErrorActionPreference = $prevEap
                }
            }
        }
    }
}

function Apply-EdgeUninstall {
    $eeaMode = Get-EeaMode -Config $cfg
    $shouldUninstall = ($eeaMode -eq 'edge_only') -or ($eeaMode -eq 'eea' -and $cfg.eeaRegion.uninstallEdge)
    if (-not $shouldUninstall) { return }
    $edgeBin = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application\msedge.exe'
    if ($eeaMode -eq 'edge_only' -and $Phase -eq 'FirstLogon') {
        if (Test-Path -LiteralPath $edgeBin) {
            Invoke-EeaEdgeUninstall -ContextLabel 'SYSTEM-level (edge_only retry)'
        } else {
            Write-OptLog 'INFO: edge_only FirstLogon check — msedge.exe already absent.'
        }
        $null = Invoke-RevertTempEeaDeviceRegion
        return
    }
    Invoke-EeaEdgeUninstall -ContextLabel $(if ($eeaMode -eq 'edge_only') { 'SYSTEM-level (edge_only)' } else { 'SYSTEM-level' })
    if ($eeaMode -eq 'edge_only' -and $Phase -eq 'Deploy') {
        $null = Invoke-RevertTempEeaDeviceRegion
    }
}

function Apply-PowerPlan {
    $powerMode = [string]$cfg.tweaks.powerPlan
    Invoke-SmartPowerPlan -PowerMode $powerMode
}

function Apply-ReservedStorage {
    if (-not $cfg.tweaks.disableReservedStorage) { return }
    $rmPath = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\ReserveManager'
    $null = Set-RegValue -Path $rmPath -Name 'ShippedWithReserves' -Type DWord -Value 0
    $null = Set-RegValue -Path $rmPath -Name 'PassedPolicy' -Type DWord -Value 0

    $setupInProgress = 0
    try {
        $setupVal = Get-ItemPropertyValue -Path 'HKLM:\SYSTEM\Setup' -Name 'SystemSetupInProgress' -ErrorAction Stop
        $setupInProgress = [int]$setupVal
    } catch { }
    if ($setupInProgress -eq 1 -and $Phase -eq 'Deploy') {
        Write-OptLog 'INFO: SystemSetupInProgress=1; wrote ReserveManager=0 and deferred DISM reserved storage toggle to FirstLogon phase.'
        return
    }

    try {
        $setOut = (& dism.exe /Online /Set-ReservedStorageState /State:Disabled 2>&1) -join ' '
        $setExit = $LASTEXITCODE
        Write-OptLog "DISM /Set-ReservedStorageState /State:Disabled exit=$setExit ($($setOut.Trim()))"
        $getOut = (& dism.exe /Online /Get-ReservedStorageState /English 2>&1) -join ' '
        $getExit = $LASTEXITCODE
        $stillEnabled = ($getOut -match '(?i)Reserved storage is enabled|已启用保留的存储')
        if ($setExit -ne 0 -or $getExit -ne 0 -or $stillEnabled) {
            if (Get-Command -Name 'Set-WindowsReservedStorageState' -ErrorAction SilentlyContinue) {
                try {
                    Set-WindowsReservedStorageState -State Disabled -ErrorAction Stop | Out-Null
                    $getOut = (& dism.exe /Online /Get-ReservedStorageState /English 2>&1) -join ' '
                    $stillEnabled = ($getOut -match '(?i)Reserved storage is enabled|已启用保留的存储')
                    Write-OptLog "Fallback Set-WindowsReservedStorageState -State Disabled executed; stillEnabled=$stillEnabled"
                } catch {
                    Write-OptLog "WARN: Set-WindowsReservedStorageState fallback failed: $($_.Exception.Message)"
                }
            }
        }
        Write-OptLog "Reserved storage verification: exit=$getExit stillEnabled=$stillEnabled ($($getOut.Trim()))"
    } catch {
        Write-OptLog "WARN: Reserved storage toggle failed: $($_.Exception.Message)"
    }
}

function Apply-Hibernate {
    if (-not $cfg.tweaks.disableHibernate) { return }
    try {
        $out = (& powercfg.exe /hibernate off 2>&1) -join ' '
        Write-OptLog "powercfg /hibernate off exit=$LASTEXITCODE ($($out.Trim()))"
    } catch {
        Write-OptLog "WARN: Disable hibernate failed: $($_.Exception.Message)"
    }
}

function Apply-MachinePolicies {
    $osBuild = Get-CurrentOsBuild
    $isWin11 = ($osBuild -ge 22000)

    # 1. Re-enforce critical bypass & BitLocker protection (Win11-only items gated by build >= 22000)
    if ($isWin11 -and $cfg.bypass.oobeBypassNro) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE' -Name 'BypassNRO' -Type DWord -Value 1
        Write-OptLog 'Enforced OOBE\BypassNRO = 1'
    }
    if ($cfg.bypass.preventBitLockerAutoEncrypt) {
        $null = Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\BitLocker' -Name 'PreventDeviceEncryption' -Type DWord -Value 1
        Write-OptLog 'Enforced BitLocker\PreventDeviceEncryption = 1'
    }
    if ($isWin11 -and $cfg.bypass.hideUnsupportedHardwareWatermark) {
        $null = Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\UnsupportedHardwareNotificationCache' -Name 'SV2' -Type DWord -Value 0
        Write-OptLog 'Hidden unsupported hardware watermark for .DEFAULT profile (SV2 = 0)'
    }

    # 2. Native Windows 11 sudo mode (0=disabled, 1=forceNewWindow, 2=disableInput, 3=normal/inline)
    if ($isWin11) {
        $sudoMap = @{
            'off'          = 0
            'newwindow'    = 1
            'disableinput' = 2
            'inline'       = 3
        }
        $sudoKey = ([string]$cfg.features.builtinSudoMode).Trim().ToLower()
        if ($sudoMap.ContainsKey($sudoKey)) {
            $sudoVal = $sudoMap[$sudoKey]
            $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo' -Name 'Enabled' -Type DWord -Value $sudoVal
            Write-OptLog "Set native sudo Enabled = $sudoVal ($sudoKey)"
        }
    }

    # 3. EEA / EU DMA Region (pure safe registry, NEVER touches IntegratedServicesRegionPolicySet.json)
    Apply-EeaDeviceRegion

    # 4. Firewall profiles (keep mpssvc service running so Store/WSL2/Network stay healthy!)
    $fwMode = [string]$cfg.tweaks.firewall
    if ($fwMode -eq 'disabled_profiles') {
        try {
            Set-Service -Name 'mpssvc' -StartupType Automatic -ErrorAction SilentlyContinue
            Start-Service -Name 'mpssvc' -ErrorAction SilentlyContinue
        } catch { }
        foreach ($prof in @('DomainProfile', 'StandardProfile', 'PublicProfile')) {
            $null = Set-RegValue -Path "HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\$prof" -Name 'EnableFirewall' -Type DWord -Value 0
        }
        try {
            & netsh.exe advfirewall set allprofiles state off | Out-Null
        } catch { }
        Write-OptLog 'Disabled Firewall profiles (mpssvc service kept running)'
    } elseif ($fwMode -eq 'enabled') {
        foreach ($prof in @('DomainProfile', 'StandardProfile', 'PublicProfile')) {
            $null = Set-RegValue -Path "HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\$prof" -Name 'EnableFirewall' -Type DWord -Value 1
        }
        try {
            & netsh.exe advfirewall set allprofiles state on | Out-Null
        } catch { }
        Write-OptLog 'Enabled Firewall profiles'
    }

    # 5. SmartScreen (Explorer/Edge only; intentionally no Windows\System\EnableSmartScreen GPO lock)
    $ssMode = [string]$cfg.tweaks.smartScreen
    if ($ssMode -eq 'disabled') {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' -Name 'SmartScreenEnabled' -Type String -Value 'Off'
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Edge' -Name 'SmartScreenEnabled' -Type DWord -Value 0
        Write-OptLog 'Disabled SmartScreen (Explorer=Off, Edge policy=0; no Windows\System GPO lock)'
    } elseif ($ssMode -eq 'enabled') {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' -Name 'EnableSmartScreen' -ErrorAction SilentlyContinue
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Edge' -Name 'SmartScreenEnabled' -ErrorAction SilentlyContinue
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' -Name 'SmartScreenEnabled' -Type String -Value 'Warn'
        Write-OptLog 'Enabled SmartScreen (removed disable policies, SmartScreenEnabled=Warn)'
    }

    # 6. Windows Defender is intentionally left untouched (legacy securityAndTweaks.defender ignored as no-op).

    # 6a. Built-in Administrator approval mode (required for Store/modern apps under Admin)
    if ($cfg.tweaks.filterAdminToken) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' -Name 'FilterAdministratorToken' -Type DWord -Value 1
        Write-OptLog 'Enforced FilterAdministratorToken = 1'
    }

    # 6b. RemoteRegistry hardening
    if ($cfg.tweaks.disableRemoteRegistry) {
        $null = Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\SecurePipeServers\winreg' -Name 'RemoteRegAccess' -Type DWord -Value 1
        try {
            Stop-Service -Name 'RemoteRegistry' -Force -ErrorAction SilentlyContinue
            Set-Service -Name 'RemoteRegistry' -StartupType Disabled -ErrorAction SilentlyContinue
        } catch { }
        $null = Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Services\RemoteRegistry' -Name 'Start' -Type DWord -Value 4
        Write-OptLog 'Disabled RemoteRegistry service and restricted winreg access'
    }

    # 6c. AutoRun / AutoPlay machine policy (CurrentVersion\Policies\Explorer + non-volume MTP/PTP)
    if ($cfg.tweaks.disableAutoRun) {
        $polExp = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer'
        $null = Set-RegValue -Path $polExp -Name 'NoDriveTypeAutoRun' -Type DWord -Value 255
        $null = Set-RegValue -Path $polExp -Name 'NoAutorun' -Type DWord -Value 1
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Explorer' -Name 'NoAutoplayfornonVolume' -Type DWord -Value 1
        Write-OptLog 'Disabled AutoRun via CurrentVersion\Policies\Explorer and non-volume AutoPlay policy'
    }

    # 6d. Search box web suggestions machine policy
    if ($cfg.tweaks.disableSearchBoxSuggestions) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Explorer' -Name 'DisableSearchBoxSuggestions' -Type DWord -Value 1
        Write-OptLog 'Disabled search box suggestions via HKLM policy'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Explorer' -Name 'DisableSearchBoxSuggestions' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored SearchBoxSuggestions policy after OOSU10++ (disabled in profile)'
    }

    # 6d. NumLock default on login screen (.DEFAULT hive)
    if ($cfg.tweaks.numLockOnLogin) {
        $null = Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\Keyboard' -Name 'InitialKeyboardIndicators' -Type String -Value '2147483650'
        Write-OptLog 'Set .DEFAULT InitialKeyboardIndicators = 2147483650'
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
            $null = Set-RegValue -Path $item.P -Name $item.N -Type $item.T -Value $item.V
        }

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
    } elseif ($cfg.tweaks.runOOSU10) {
        $toRemove = @(
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; N = 'AllowTelemetry' },
            @{ P = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection'; R = 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection'; N = 'AllowTelemetry' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; N = 'DoNotShowFeedbackNotifications' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; N = 'DisableOneSettingsDownloads' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; N = 'LimitDiagnosticLogCollection' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppCompat'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\AppCompat'; N = 'AITEnable' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppCompat'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\AppCompat'; N = 'DisableInventory' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\TabletPC'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\TabletPC'; N = 'PreventHandwritingDataSharing' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\HandwritingErrorReports'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\HandwritingErrorReports'; N = 'PreventHandwritingErrorReports' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\SQMClient\Windows'; R = 'HKLM\SOFTWARE\Policies\Microsoft\SQMClient\Windows'; N = 'CEIPEnable' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo'; N = 'DisabledByGroupPolicy' },
            @{ P = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent'; R = 'HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent'; N = 'DisableWindowsConsumerFeatures' }
        )
        foreach ($rm in $toRemove) {
            Remove-ItemProperty -LiteralPath $rm.P -Name $rm.N -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $rm.P) {
                $chk = Get-ItemProperty -LiteralPath $rm.P -Name $rm.N -ErrorAction SilentlyContinue
                if ($null -ne $chk -and $null -ne $chk.PSObject.Properties[$rm.N]) {
                    $prevEap = $ErrorActionPreference
                    $ErrorActionPreference = 'Continue'
                    & reg.exe delete $rm.R /v $rm.N /f 2>&1 | Out-Null
                    $drc = $LASTEXITCODE
                    $ErrorActionPreference = $prevEap
                    $chk2 = Get-ItemProperty -LiteralPath $rm.P -Name $rm.N -ErrorAction SilentlyContinue
                    if ($null -ne $chk2 -and $null -ne $chk2.PSObject.Properties[$rm.N]) {
                        if ($rm.R -eq 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection' -and $rm.N -eq 'AllowTelemetry') {
                            Write-OptLog 'INFO: HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection\AllowTelemetry retained online by active DiagTrack (authoritative Policies\...\DataCollection removed).'
                        } else {
                            Write-OptLog "WARN: Failed to remove $($rm.R)\$($rm.N) after OOSU10++ (reg exit=$drc)"
                        }
                    }
                }
            }
        }
        try {
            Set-Service -Name 'DiagTrack' -StartupType Automatic -ErrorAction SilentlyContinue
        } catch { }
        Write-OptLog 'Restored telemetry policies after OOSU10++ (disableTelemetry=false in profile)'
    }

    # 7b. Windows Error Reporting (independently controlled by disableWer, decoupled from disableTelemetry)
    if ($cfg.tweaks.disableWer) {
        $werPol = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting'
        $null = Set-RegValue -Path $werPol -Name 'Disabled' -Type DWord -Value 1
        $null = Set-RegValue -Path $werPol -Name 'LoggingDisabled' -Type DWord -Value 1
        Write-OptLog 'Disabled Windows Error Reporting via policy'
    } elseif ($cfg.tweaks.runOOSU10) {
        $werPol = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting'
        Remove-ItemProperty -Path $werPol -Name 'Disabled' -ErrorAction SilentlyContinue
        Remove-ItemProperty -Path $werPol -Name 'LoggingDisabled' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored Windows Error Reporting policy after OOSU10++ (disableWer=false in profile)'
    }

    # 7c. Machine-wide startup delay & SIUF feedback rules
    if ($cfg.tweaks.disableStartupDelay) {
        $ser = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Serialize'
        $null = Set-RegValue -Path $ser -Name 'StartupDelayInMSec' -Type DWord -Value 0
        $null = Set-RegValue -Path $ser -Name 'WaitForIdleState' -Type DWord -Value 0
        Write-OptLog 'Set HKLM Explorer\Serialize StartupDelayInMSec=0 & WaitForIdleState=0'
    }
    if ($cfg.tweaks.disableSiufFeedback) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Siuf\Rules' -Name 'NumberOfSIUFInPeriod' -Type DWord -Value 0
        Write-OptLog 'Set HKLM Siuf\Rules\NumberOfSIUFInPeriod = 0'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Siuf\Rules' -Name 'NumberOfSIUFInPeriod' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored HKLM SIUF feedback policy after OOSU10++ (disableSiufFeedback=false in profile)'
    }

    # 8. Privacy experience suppression
    if ($cfg.tweaks.disablePrivacyExperience) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE' -Name 'DisablePrivacyExperience' -Type DWord -Value 1
        if (-not $isWin11) {
            $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Search' -Name 'AllowCortana' -Type DWord -Value 0
        }
        Write-OptLog 'Disabled OOBE privacy experience prompt'
    }

    # 9. Copilot, Recall & Widgets Policies
    if ($cfg.tweaks.disableCopilot) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot' -Name 'TurnOffWindowsCopilot' -Type DWord -Value 1
        Write-OptLog 'Disabled Windows Copilot via policy'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot' -Name 'TurnOffWindowsCopilot' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored Windows Copilot policy after OOSU10++ (disableCopilot=false in profile)'
    }
    if ($isWin11) {
        if ($cfg.tweaks.disableRecall) {
            $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsAI' -Name 'DisableAIDataAnalysis' -Type DWord -Value 1
            $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsAI' -Name 'AllowRecallEnablement' -Type DWord -Value 0
            Write-OptLog 'Disabled Windows Recall / AI Data Analysis via policy'
        } elseif ($cfg.tweaks.runOOSU10) {
            Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsAI' -Name 'DisableAIDataAnalysis' -ErrorAction SilentlyContinue
            Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsAI' -Name 'AllowRecallEnablement' -ErrorAction SilentlyContinue
            Write-OptLog 'Restored Windows Recall policy after OOSU10++ (disableRecall=false in profile)'
        }
    }
    if ($cfg.tweaks.disableWidgetsPolicy) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Dsh' -Name 'AllowNewsAndInterests' -Type DWord -Value 0
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Feeds' -Name 'EnableFeeds' -Type DWord -Value 0
        Write-OptLog 'Disabled Widgets / Win10 News & Interests via policy'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Dsh' -Name 'AllowNewsAndInterests' -ErrorAction SilentlyContinue
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Feeds' -Name 'EnableFeeds' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored Widgets / Feeds policies after OOSU10++ (disableWidgetsPolicy=false in profile)'
    }
    if ($cfg.tweaks.disablePca) {
        # Safe Group Policy only: suppresses PCA prompts without stopping PcaSvc service
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppCompat' -Name 'DisablePCA' -Type DWord -Value 1
        Write-OptLog 'Disabled Program Compatibility Assistant via policy (DisablePCA=1, PcaSvc kept intact)'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppCompat' -Name 'DisablePCA' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored PCA policy after OOSU10++ (disablePca=false in profile)'
    }

    # 10. KB5028723 Personal Data Export Notice suppression
    if ($cfg.tweaks.disablePersonalDataExportNotice) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection' -Name 'PersonalDataExportedNoticeShown' -Type DWord -Value 1
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE' -Name 'DisableVoice' -Type DWord -Value 1
    }

    # 11. CrashControl sane defaults (keep dump & auto-reboot on BSOD; NEVER touch BootExecute!)
    $null = Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CrashControl' -Name 'LogEvent' -Type DWord -Value 1
    $null = Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CrashControl' -Name 'AutoReboot' -Type DWord -Value 1
    # Winlogon reads AutoRestartShell from HKLM (NOT HKCU)
    $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name 'AutoRestartShell' -Type DWord -Value 1

    # 12. Like LTSC Feature Update lock (re-enforce; auto-detect Windows 10 vs Windows 11 ProductVersion)
    if ($cfg.likeLtsc -and $cfg.likeLtsc.pauseFeatureUpdates -and -not [string]::IsNullOrWhiteSpace([string]$cfg.likeLtsc.targetReleaseVersion)) {
        $trv = ([string]$cfg.likeLtsc.targetReleaseVersion).Trim().ToUpper()
        $productVer = if ($isWin11) { 'Windows 11' } else { 'Windows 10' }
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'TargetReleaseVersion' -Type DWord -Value 1
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'ProductVersion' -Type String -Value $productVer
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'TargetReleaseVersionInfo' -Type String -Value $trv
        Write-OptLog "Enforced Like LTSC ProductVersion=$productVer TargetReleaseVersionInfo=$trv (build=$osBuild)"
    }

    # 13. Extended safe machine policies (Win11-only items gated by build >= 22000)
    if ($isWin11 -and $cfg.tweaks.disableAppAiFeatures) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\WindowsNotepad' -Name 'DisableAIFeatures' -Type DWord -Value 1
        $paintKey = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint'
        foreach ($v in @('DisableCocreator', 'DisableGenerativeFill', 'DisableImageCreator', 'DisableGenerativeErase', 'DisableRemoveBackground')) {
            $null = Set-RegValue -Path $paintKey -Name $v -Type DWord -Value 1
        }
        Write-OptLog 'Disabled Notepad & Paint AI features via policy'
    }
    if ($isWin11 -and $cfg.tweaks.disableSettingsHomeAndAds) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent' -Name 'DisableConsumerAccountStateContent' -Type DWord -Value 1
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer' -Name 'SettingsPageVisibility' -Type String -Value 'hide:home'
        Write-OptLog 'Hid Settings Home page & consumer account banners'
    }
    if ($cfg.tweaks.disableGameDvr) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\GameDVR' -Name 'AllowGameDVR' -Type DWord -Value 0
        Write-OptLog 'Disabled Game DVR policy (HKLM)'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\GameDVR' -Name 'AllowGameDVR' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored HKLM GameDVR policy after OOSU10++ (disableGameDvr=false in profile)'
    }
    if ($cfg.tweaks.disableFastStartup) {
        $null = Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power' -Name 'HiberbootEnabled' -Type DWord -Value 0
        Write-OptLog 'Disabled Fast Startup (HiberbootEnabled = 0)'
    }
    if ($cfg.tweaks.disableModernStandbyNet) {
        $pwrKey = 'HKLM:\SOFTWARE\Policies\Microsoft\Power\PowerSettings\f15576e8-98b7-4186-b944-eafa664402d9'
        $null = Set-RegValue -Path $pwrKey -Name 'ACSettingIndex' -Type DWord -Value 0
        $null = Set-RegValue -Path $pwrKey -Name 'DCSettingIndex' -Type DWord -Value 0
        Write-OptLog 'Disabled Modern Standby (S0ix) networking on AC/DC'
    }
    if ($cfg.tweaks.enableLongPaths) {
        $null = Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' -Name 'LongPathsEnabled' -Type DWord -Value 1
        Write-OptLog 'Enabled NTFS LongPathsEnabled = 1'
    }
    if ($cfg.tweaks.hideDuplicateRemovableDrives) {
        foreach ($dfPath in @(
            'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}',
            'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}'
        )) {
            if (Test-Path -LiteralPath $dfPath) {
                Remove-Item -LiteralPath $dfPath -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
        Write-OptLog 'Removed duplicate removable drive DelegateFolders entries'
    }
    if ($cfg.tweaks.disableDeliveryOptimization) {
        # HTTP-only Delivery Optimization; NEVER disable DoSvc service (required by Store/WinGet)
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization' -Name 'DODownloadMode' -Type DWord -Value 0
        Write-OptLog 'Set Delivery Optimization DODownloadMode = 0 (HTTP only, DoSvc kept intact)'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization' -Name 'DODownloadMode' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored Delivery Optimization policy after OOSU10++ (disableDeliveryOptimization=false in profile)'
    }
    if ($cfg.tweaks.excludeDriverUpdates) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'ExcludeWUDriversInQualityUpdate' -Type DWord -Value 1
        Write-OptLog 'Excluded driver updates from Windows quality updates'
    } elseif ($cfg.tweaks.runOOSU10) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'ExcludeWUDriversInQualityUpdate' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored WU driver update policy after OOSU10++ (excludeDriverUpdates=false in profile)'
    }
    if ($isWin11 -and $cfg.tweaks.disableLockScreenWidgets) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Dsh' -Name 'DisableWidgetsOnLockScreen' -Type DWord -Value 1
        Write-OptLog 'Disabled lock screen widgets via policy'
    }
    if ($cfg.tweaks.disableSearchHighlights) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Search' -Name 'EnableDynamicContentInWSB' -Type DWord -Value 0
        Write-OptLog 'Disabled taskbar Search Highlights via policy'
    } elseif ($cfg.tweaks.runOOSU10 -and ((Get-EeaMode -Config $cfg) -ne 'eea')) {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Search' -Name 'EnableDynamicContentInWSB' -ErrorAction SilentlyContinue
        Write-OptLog 'Restored Search Highlights policy after OOSU10++ (disableSearchHighlights=false in profile)'
    }
    if ($cfg.tweaks.disableWindowsBackup) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\SettingSync' -Name 'EnableWindowsBackup' -Type DWord -Value 0
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsBackupAndRestore\NodeValues' -Name 'EnableWindowsRestore' -Type DWord -Value 0
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\OneDrive' -Name 'KFMBlockOptIn' -Type DWord -Value 1
        Write-OptLog 'Disabled Windows Backup/Restore and OneDrive KFM opt-in'
    }

    # 14. Native machine-level system, shell & Windows Update policies (migrated from TIS)
    if ($cfg.tweaks.disableBandwidthLimit) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Psched' -Name 'NonBestEffortLimit' -Type DWord -Value 0
        Write-OptLog 'Disabled QoS NonBestEffortLimit (0%)'
    }
    if ($cfg.tweaks.showThisPCIcon) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel' -Name '{20D04FE0-3AEA-1069-A2D8-08002B30309D}' -Type DWord -Value 0
    }
    if ($cfg.tweaks.showUserFolderIcon) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel' -Name '{59031a47-3f72-44a7-89c5-5595fe6b30ee}' -Type DWord -Value 0
    }
    if ($cfg.tweaks.removeShortcutArrow) {
        Ensure-BlankShortcutIcon
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons' -Name '29' -Type ExpandString -Value '%SystemRoot%\Blank.ico,0'
        Write-OptLog 'Applied transparent shortcut arrow overlay via Shell Icons\29'
    }
    if ($cfg.tweaks.disableStartMenuNewAppHighlight) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Explorer' -Name 'HideRecentlyAddedApps' -Type DWord -Value 1
    }
    if ($cfg.tweaks.enablePhotoViewer) {
        $pvAssoc = 'HKLM:\SOFTWARE\Microsoft\Windows Photo Viewer\Capabilities\FileAssociations'
        foreach ($ext in @('.bmp', '.dib', '.gif', '.jfif', '.jpe', '.jpeg', '.jpg', '.jxr', '.png', '.tif')) {
            $null = Set-RegValue -Path $pvAssoc -Name $ext -Type String -Value 'PhotoViewer.FileAssoc.Tiff'
        }
        Write-OptLog 'Registered classic Windows Photo Viewer file associations'
    }
    if ($cfg.tweaks.enableDeveloperMode) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -Name 'AllowDevelopmentWithoutDevLicense' -Type DWord -Value 1
        Write-OptLog 'Enabled Windows Developer Mode policy'
    }
    if ($cfg.tweaks.disableOfflineFilesMenu) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked' -Name '{474C98EE-CF3D-41f5-80E3-4AAB0AB04301}' -Type String -Value ''
    }
    if ($cfg.tweaks.disableSharingMenu) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked' -Name '{f81e9010-6ea4-11ce-a7ff-00aa003ca9f6}' -Type String -Value ''
    }
    if ($cfg.tweaks.wuAutoInstallMinor) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU' -Name 'AutoInstallMinorUpdates' -Type DWord -Value 1
    }
    if ($cfg.tweaks.wuNoAutoRebootLoggedOn) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU' -Name 'NoAutoRebootWithLoggedOnUsers' -Type DWord -Value 1
    }
    if ($cfg.tweaks.wuSkipMsrt) {
        $null = Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\MRT' -Name 'DontOfferThroughWUAU' -Type DWord -Value 1
    }
    if ($cfg.tweaks.disableOneDriveAutoInstall) {
        foreach ($odLnk in @(
            (Join-Path $env:SystemDrive 'Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\OneDrive.lnk'),
            (Join-Path $env:PUBLIC 'Desktop\OneDrive.lnk'),
            (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\OneDrive.lnk')
        )) {
            if (Test-Path -LiteralPath $odLnk) {
                Remove-Item -LiteralPath $odLnk -Force -ErrorAction SilentlyContinue
            }
        }
    }
}

Write-OptLog "Starting Apply-DeployOpt.ps1 (Phase=$Phase) with config: $ConfigPath"
if (-not (Test-Path -LiteralPath $ConfigPath)) {
    Write-OptLog 'ERROR: config.json not found, aborting.'
    exit 0
}

try {
    $cfg = Get-Content -LiteralPath $ConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
} catch {
    Write-OptLog "ERROR: Failed to parse config.json: $($_.Exception.Message)"
    exit 0
}

switch ($Phase) {
    'Deploy' {
        # Plan A: run OOSU10++ FIRST so ModernOpt / Studio choices strictly override any conflicting rules
        Invoke-OOSU10
        Apply-MachinePolicies
        Apply-EdgeUninstall
        Apply-ReservedStorage
        Apply-Hibernate
    }
    'FirstLogon' {
        # Idempotent cross-process guard: runs once whether invoked by WTDR -FirstLogon or Apply-DesktopOpt fallback
        $doneMarker = Join-Path $env:SystemRoot 'Temp\WindsysModernOpt_FirstLogon.done'
        $mutex = $null
        $acquired = $false
        try {
            $mutex = New-Object System.Threading.Mutex($false, 'Global\WindsysModernOptFirstLogon')
            try {
                $acquired = $mutex.WaitOne(60000)
            } catch [System.Threading.AbandonedMutexException] {
                $acquired = $true
                Write-OptLog 'INFO: Acquired abandoned FirstLogon mutex; continuing safely.'
            }
            if (-not $acquired) {
                Write-OptLog 'WARN: Timed out waiting for Global\WindsysModernOptFirstLogon mutex (60s).'
            } elseif (Test-Path -LiteralPath $doneMarker) {
                Write-OptLog 'INFO: FirstLogon phase already completed; skipping duplicate invocation.'
            } else {
                # Post-OOBE enforcement (SystemSetupInProgress=0, defeats Chinese ISO OOBE region reset)
                Apply-EeaDeviceRegion
                Apply-ReservedStorage
                Apply-PowerPlan
                Apply-Hibernate
                Apply-EdgeUninstall
                try {
                    $markerDir = Split-Path -Parent $doneMarker
                    if (-not (Test-Path -LiteralPath $markerDir)) {
                        New-Item -ItemType Directory -Path $markerDir -Force | Out-Null
                    }
                    Set-Content -LiteralPath $doneMarker -Value (Get-Date).ToString('o') -Encoding UTF8 -ErrorAction Stop
                    Write-OptLog "Wrote FirstLogon completion marker: $doneMarker"
                } catch {
                    Write-OptLog "WARN: Failed writing FirstLogon completion marker: $($_.Exception.Message)"
                }
            }
        } finally {
            if ($acquired -and $null -ne $mutex) {
                try { $mutex.ReleaseMutex() } catch { }
            }
            if ($null -ne $mutex) {
                try { $mutex.Dispose() } catch { }
            }
        }
    }
    'ReassertPolicies' {
        # Re-assert HKLM policies after elevated desktop OOSU10++ run
        Apply-MachinePolicies
    }
}

Write-OptLog "Apply-DeployOpt.ps1 (Phase=$Phase) completed."
exit 0
