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

function Set-RegValue {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][ValidateSet('DWord', 'String', 'ExpandString', 'MultiString', 'Binary')][string]$Type,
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
        New-ItemProperty -Path $Path -Name $Name -Value $Value -PropertyType $Type -Force -ErrorAction Stop | Out-Null
    } catch [System.UnauthorizedAccessException] {
        Write-OptLog "INFO: $Path\$Name protected online by Windows UCPD (already pre-applied offline)."
    } catch {
        Write-OptLog "WARN: Failed to set $Path\$Name -> $($_.Exception.Message)"
    }
}

function Get-EeaGeoInfo {
    param([string]$CountryCode)
    $geoMap = @{
        # EU 27
        'AT' = @{ Id = 14; Name = 'AT' }
        'BE' = @{ Id = 21; Name = 'BE' }
        'BG' = @{ Id = 35; Name = 'BG' }
        'CY' = @{ Id = 59; Name = 'CY' }
        'CZ' = @{ Id = 75; Name = 'CZ' }
        'DE' = @{ Id = 94; Name = 'DE' }
        'DK' = @{ Id = 61; Name = 'DK' }
        'EE' = @{ Id = 70; Name = 'EE' }
        'ES' = @{ Id = 217; Name = 'ES' }
        'FI' = @{ Id = 77; Name = 'FI' }
        'FR' = @{ Id = 84; Name = 'FR' }
        'GR' = @{ Id = 98; Name = 'GR' }
        'HR' = @{ Id = 108; Name = 'HR' }
        'HU' = @{ Id = 109; Name = 'HU' }
        'IE' = @{ Id = 68; Name = 'IE' }
        'IT' = @{ Id = 118; Name = 'IT' }
        'LT' = @{ Id = 141; Name = 'LT' }
        'LU' = @{ Id = 147; Name = 'LU' }
        'LV' = @{ Id = 140; Name = 'LV' }
        'MT' = @{ Id = 163; Name = 'MT' }
        'NL' = @{ Id = 176; Name = 'NL' }
        'PL' = @{ Id = 191; Name = 'PL' }
        'PT' = @{ Id = 193; Name = 'PT' }
        'RO' = @{ Id = 200; Name = 'RO' }
        'SE' = @{ Id = 221; Name = 'SE' }
        'SI' = @{ Id = 212; Name = 'SI' }
        'SK' = @{ Id = 143; Name = 'SK' }
        # EFTA-EEA 3
        'IS' = @{ Id = 110; Name = 'IS' }
        'LI' = @{ Id = 145; Name = 'LI' }
        'NO' = @{ Id = 177; Name = 'NO' }
    }
    $c = ([string]$CountryCode).Trim().ToUpper()
    if (-not $geoMap.ContainsKey($c)) { $c = 'IE' }
    return $geoMap[$c]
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
    if (-not ($cfg.eeaRegion -and $cfg.eeaRegion.enabled)) { return }
    $geo = Get-EeaGeoInfo -CountryCode ([string]$cfg.eeaRegion.country)
    Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion' -Name 'DeviceRegion' -Type DWord -Value $geo.Id
    Write-OptLog "Set EEA DeviceRegion = $($geo.Id) ($($geo.Name))"
    if ($cfg.eeaRegion.syncUserGeo) {
        $defGeo = 'Registry::HKEY_USERS\.DEFAULT\Control Panel\International\Geo'
        Set-RegValue -Path $defGeo -Name 'Nation' -Type String -Value ([string]$geo.Id)
        Set-RegValue -Path $defGeo -Name 'Name' -Type String -Value $geo.Name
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
    if (-not ($cfg.eeaRegion -and $cfg.eeaRegion.enabled -and $cfg.eeaRegion.uninstallEdge)) { return }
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

function Apply-PowerPlan {
    $powerMode = [string]$cfg.tweaks.powerPlan
    if ([string]::IsNullOrWhiteSpace($powerMode)) { $powerMode = 'auto' }
    $ultimateGuid = 'e9a42b02-d5df-448d-aa00-03f14749eb61'
    $balancedGuid = '381b4222-f694-41f0-9685-ff5bb260df2e'

    $applyUltimate = $false
    if ($powerMode -eq 'ultimate') {
        $applyUltimate = $true
        Write-OptLog 'PowerPlan=ultimate (forced by user config).'
    } elseif ($powerMode -eq 'balanced') {
        $applyUltimate = $false
        Write-OptLog 'PowerPlan=balanced (forced by user config).'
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
            Write-OptLog 'PowerPlan=auto -> Standard S3 desktop detected, activating Ultimate Performance.'
        } else {
            $applyUltimate = $false
            Write-OptLog ("PowerPlan=auto -> Keeping Balanced due to: " + ($reason -join ', '))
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
            Write-OptLog "Activated Ultimate Performance scheme: $targetGuid (exit=$LASTEXITCODE)"
        } else {
            & powercfg.exe -setactive $balancedGuid | Out-Null
            Write-OptLog "Activated Balanced scheme: $balancedGuid (exit=$LASTEXITCODE)"
        }
    } catch {
        Write-OptLog "WARN: Power scheme switch failed: $($_.Exception.Message)"
    }
}

function Apply-ReservedStorage {
    if (-not $cfg.tweaks.disableReservedStorage) { return }
    $rmPath = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\ReserveManager'
    Set-RegValue -Path $rmPath -Name 'ShippedWithReserves' -Type DWord -Value 0
    Set-RegValue -Path $rmPath -Name 'PassedPolicy' -Type DWord -Value 0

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
        'newwindow'    = 1
        'disableinput' = 2
        'inline'       = 3
    }
    $sudoKey = ([string]$cfg.features.builtinSudoMode).Trim().ToLower()
    if ($sudoMap.ContainsKey($sudoKey)) {
        $sudoVal = $sudoMap[$sudoKey]
        Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo' -Name 'Enabled' -Type DWord -Value $sudoVal
        Write-OptLog "Set native sudo Enabled = $sudoVal ($sudoKey)"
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
            Set-RegValue -Path "HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\$prof" -Name 'EnableFirewall' -Type DWord -Value 0
        }
        try {
            & netsh.exe advfirewall set allprofiles state off | Out-Null
        } catch { }
        Write-OptLog 'Disabled Firewall profiles (mpssvc service kept running)'
    } elseif ($fwMode -eq 'enabled') {
        foreach ($prof in @('DomainProfile', 'StandardProfile', 'PublicProfile')) {
            Set-RegValue -Path "HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\$prof" -Name 'EnableFirewall' -Type DWord -Value 1
        }
        try {
            & netsh.exe advfirewall set allprofiles state on | Out-Null
        } catch { }
        Write-OptLog 'Enabled Firewall profiles'
    }

    # 5. SmartScreen
    $ssMode = [string]$cfg.tweaks.smartScreen
    if ($ssMode -eq 'disabled') {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' -Name 'EnableSmartScreen' -Type DWord -Value 0
        Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' -Name 'SmartScreenEnabled' -Type String -Value 'Off'
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Edge' -Name 'SmartScreenEnabled' -Type DWord -Value 0
        Write-OptLog 'Disabled SmartScreen policies'
    } elseif ($ssMode -eq 'enabled') {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' -Name 'EnableSmartScreen' -ErrorAction SilentlyContinue
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Edge' -Name 'SmartScreenEnabled' -ErrorAction SilentlyContinue
        Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' -Name 'SmartScreenEnabled' -Type String -Value 'Warn'
        Write-OptLog 'Enabled SmartScreen (removed disable policies, SmartScreenEnabled=Warn)'
    }

    # 6. Windows Defender notification hygiene
    if ([string]$cfg.tweaks.defender -eq 'enabled') {
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender' -Name 'DisableAntiSpyware' -ErrorAction SilentlyContinue
        Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection' -Name 'DisableRealtimeMonitoring' -ErrorAction SilentlyContinue
        Write-OptLog 'Ensured Windows Defender remains enabled (removed disable policies)'
    } elseif ([string]$cfg.tweaks.defender -eq 'disabled') {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender' -Name 'DisableAntiSpyware' -Type DWord -Value 1
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection' -Name 'DisableRealtimeMonitoring' -Type DWord -Value 1
        Write-OptLog 'Applied Defender disable policy (note: Tamper Protection may restrict runtime override)'
    }

    # 6b. AutoRun / AutoPlay machine policy (CurrentVersion\Policies\Explorer + non-volume MTP/PTP)
    if ($cfg.tweaks.disableAutoRun) {
        $polExp = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer'
        Set-RegValue -Path $polExp -Name 'NoDriveTypeAutoRun' -Type DWord -Value 255
        Set-RegValue -Path $polExp -Name 'NoAutorun' -Type DWord -Value 1
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Explorer' -Name 'NoAutoplayfornonVolume' -Type DWord -Value 1
        Write-OptLog 'Disabled AutoRun via CurrentVersion\Policies\Explorer and non-volume AutoPlay policy'
    }

    # 6c. Search box web suggestions machine policy
    if ($cfg.tweaks.disableSearchBoxSuggestions) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Explorer' -Name 'DisableSearchBoxSuggestions' -Type DWord -Value 1
        Write-OptLog 'Disabled search box suggestions via HKLM policy'
    }

    # 6d. NumLock default on login screen (.DEFAULT hive)
    if ($cfg.tweaks.numLockOnLogin) {
        Set-RegValue -Path 'Registry::HKEY_USERS\.DEFAULT\Control Panel\Keyboard' -Name 'InitialKeyboardIndicators' -Type String -Value '2147483650'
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
            Set-RegValue -Path $item.P -Name $item.N -Type $item.T -Value $item.V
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
    }

    # 7b. Windows Error Reporting (independently controlled by disableWer, decoupled from disableTelemetry)
    if ($cfg.tweaks.disableWer) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting' -Name 'Disabled' -Type DWord -Value 1
        Write-OptLog 'Disabled Windows Error Reporting via policy'
    }

    # 7c. Machine-wide startup delay & SIUF feedback rules
    if ($cfg.tweaks.disableStartupDelay) {
        $ser = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Serialize'
        Set-RegValue -Path $ser -Name 'StartupDelayInMSec' -Type DWord -Value 0
        Set-RegValue -Path $ser -Name 'WaitForIdleState' -Type DWord -Value 0
        Write-OptLog 'Set HKLM Explorer\Serialize StartupDelayInMSec=0 & WaitForIdleState=0'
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

    # 12. Like LTSC Feature Update lock (re-enforce)
    if ($cfg.likeLtsc -and $cfg.likeLtsc.pauseFeatureUpdates -and -not [string]::IsNullOrWhiteSpace([string]$cfg.likeLtsc.targetReleaseVersion)) {
        $trv = ([string]$cfg.likeLtsc.targetReleaseVersion).Trim().ToUpper()
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'TargetReleaseVersion' -Type DWord -Value 1
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'ProductVersion' -Type String -Value 'Windows 11'
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'TargetReleaseVersionInfo' -Type String -Value $trv
        Write-OptLog "Enforced Like LTSC TargetReleaseVersionInfo = $trv"
    }

    # 13. Extended safe Win11 24H2-26H2 machine policies
    if ($cfg.tweaks.disableAppAiFeatures) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\WindowsNotepad' -Name 'DisableAIFeatures' -Type DWord -Value 1
        $paintKey = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint'
        foreach ($v in @('DisableCocreator', 'DisableGenerativeFill', 'DisableImageCreator', 'DisableGenerativeErase', 'DisableRemoveBackground')) {
            Set-RegValue -Path $paintKey -Name $v -Type DWord -Value 1
        }
        Write-OptLog 'Disabled Notepad & Paint AI features via policy'
    }
    if ($cfg.tweaks.disableSettingsHomeAndAds) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent' -Name 'DisableConsumerAccountStateContent' -Type DWord -Value 1
        Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer' -Name 'SettingsPageVisibility' -Type String -Value 'hide:home'
        Write-OptLog 'Hid Settings Home page & consumer account banners'
    }
    if ($cfg.tweaks.disableGameDvr) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\GameDVR' -Name 'AllowGameDVR' -Type DWord -Value 0
        Write-OptLog 'Disabled Game DVR policy (HKLM)'
    }
    if ($cfg.tweaks.disableFastStartup) {
        Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power' -Name 'HiberbootEnabled' -Type DWord -Value 0
        Write-OptLog 'Disabled Fast Startup (HiberbootEnabled = 0)'
    }
    if ($cfg.tweaks.disableModernStandbyNet) {
        $pwrKey = 'HKLM:\SOFTWARE\Policies\Microsoft\Power\PowerSettings\f15576e8-98b7-4186-b944-eafa664402d9'
        Set-RegValue -Path $pwrKey -Name 'ACSettingIndex' -Type DWord -Value 0
        Set-RegValue -Path $pwrKey -Name 'DCSettingIndex' -Type DWord -Value 0
        Write-OptLog 'Disabled Modern Standby (S0ix) networking on AC/DC'
    }
    if ($cfg.tweaks.enableLongPaths) {
        Set-RegValue -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' -Name 'LongPathsEnabled' -Type DWord -Value 1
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
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization' -Name 'DODownloadMode' -Type DWord -Value 0
        Write-OptLog 'Set Delivery Optimization DODownloadMode = 0 (HTTP only, DoSvc kept intact)'
    }
    if ($cfg.tweaks.excludeDriverUpdates) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate' -Name 'ExcludeWUDriversInQualityUpdate' -Type DWord -Value 1
        Write-OptLog 'Excluded driver updates from Windows quality updates'
    }
    if ($cfg.tweaks.disableLockScreenWidgets) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Dsh' -Name 'DisableWidgetsOnLockScreen' -Type DWord -Value 1
        Write-OptLog 'Disabled lock screen widgets via policy'
    }
    if ($cfg.tweaks.disableSearchHighlights) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Search' -Name 'EnableDynamicContentInWSB' -Type DWord -Value 0
        Write-OptLog 'Disabled taskbar Search Highlights via policy'
    }
    if ($cfg.tweaks.disableWindowsBackup) {
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\SettingSync' -Name 'EnableWindowsBackup' -Type DWord -Value 0
        Set-RegValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsBackupAndRestore\NodeValues' -Name 'EnableWindowsRestore' -Type DWord -Value 0
        Set-RegValue -Path 'HKLM:\SOFTWARE\Policies\Microsoft\OneDrive' -Name 'KFMBlockOptIn' -Type DWord -Value 1
        Write-OptLog 'Disabled Windows Backup/Restore and OneDrive KFM opt-in'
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
        # Post-OOBE enforcement (SystemSetupInProgress=0, defeats Chinese ISO OOBE region reset)
        Apply-EeaDeviceRegion
        Apply-ReservedStorage
        Apply-PowerPlan
        Apply-Hibernate
        Apply-EdgeUninstall
    }
    'ReassertPolicies' {
        # Re-assert HKLM policies after elevated desktop PreTis OOSU10++ run
        Apply-MachinePolicies
    }
}

Write-OptLog "Apply-DeployOpt.ps1 (Phase=$Phase) completed."
exit 0
