#Requires -Version 5.1
<#
.SYNOPSIS
    Shared helper library for Windsys For You deployment and first-desktop optimization scripts.
    Provides idempotent registry writes, SSOT EEA Geo lookup, smart power plan selection,
    and Edge uninstall with mandatory EdgeWebView2 integrity verification.
#>

function Write-CommonOptLog {
    param(
        [Parameter(Mandatory)][string]$Message,
        [scriptblock]$LogWriter = $null
    )
    if ($null -ne $LogWriter) {
        & $LogWriter $Message
    } elseif (Get-Command -Name 'Write-OptLog' -ErrorAction SilentlyContinue) {
        Write-OptLog $Message
    } elseif (Get-Command -Name 'Write-DeskLog' -ErrorAction SilentlyContinue) {
        Write-DeskLog $Message
    }
}

function Set-RegValue {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][ValidateSet('DWord', 'String', 'ExpandString', 'MultiString', 'Binary')][string]$Type,
        [Parameter(Mandatory)][AllowEmptyString()]$Value,
        [scriptblock]$LogWriter = $null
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
        Write-CommonOptLog -Message "INFO: $Path\$Name protected online by Windows UCPD (already pre-applied offline)." -LogWriter $LogWriter
    } catch {
        Write-CommonOptLog -Message "WARN: Failed to set $Path\$Name -> $($_.Exception.Message)" -LogWriter $LogWriter
    }
}

function Ensure-BlankShortcutIcon {
    param(
        [string]$TargetPath = (Join-Path $env:SystemRoot 'Blank.ico'),
        [scriptblock]$LogWriter = $null
    )
    if (Test-Path -LiteralPath $TargetPath) { return }
    try {
        $parent = Split-Path -Parent $TargetPath
        if ($parent -and -not (Test-Path -LiteralPath $parent)) {
            New-Item -ItemType Directory -Path $parent -Force | Out-Null
        }
        # Valid 1,150-byte 16x16 32bpp RGBA fully transparent Windows ICO
        $bytes = New-Object byte[] 1150
        # ICONDIR (6 bytes): reserved=0, type=1, count=1
        $bytes[2] = 1; $bytes[4] = 1
        # ICONDIRENTRY (16 bytes): 16x16, 0 colors, reserved=0, planes=1, bpp=32, bytesInRes=1128, offset=22
        $bytes[6] = 16; $bytes[7] = 16; $bytes[10] = 1; $bytes[12] = 32
        [Array]::Copy([BitConverter]::GetBytes([uint32]1128), 0, $bytes, 14, 4)
        [Array]::Copy([BitConverter]::GetBytes([uint32]22), 0, $bytes, 18, 4)
        # BITMAPINFOHEADER (40 bytes): biSize=40, width=16, height=32 (XOR+AND), planes=1, bpp=32
        [Array]::Copy([BitConverter]::GetBytes([uint32]40), 0, $bytes, 22, 4)
        [Array]::Copy([BitConverter]::GetBytes([int32]16), 0, $bytes, 26, 4)
        [Array]::Copy([BitConverter]::GetBytes([int32]32), 0, $bytes, 30, 4)
        [Array]::Copy([BitConverter]::GetBytes([uint16]1), 0, $bytes, 34, 2)
        [Array]::Copy([BitConverter]::GetBytes([uint16]32), 0, $bytes, 36, 2)
        # XOR mask [62..1085] stays 0x00 (alpha=0); AND mask [1086..1149] = 0xFF (transparent)
        for ($i = 1086; $i -lt 1150; $i++) { $bytes[$i] = 0xFF }
        [System.IO.File]::WriteAllBytes($TargetPath, $bytes)
        Write-CommonOptLog -Message "Wrote transparent shortcut mask icon -> $TargetPath" -LogWriter $LogWriter
    } catch {
        Write-CommonOptLog -Message "WARN: Failed writing $TargetPath -> $($_.Exception.Message)" -LogWriter $LogWriter
    }
}

function Get-EeaGeoInfo {
    param(
        [string]$CountryCode,
        [int]$ConfiguredGeoId = 0
    )
    $c = ([string]$CountryCode).Trim().ToUpper()
    if ($ConfiguredGeoId -gt 0 -and -not [string]::IsNullOrWhiteSpace($c)) {
        return @{
            Id     = $ConfiguredGeoId
            Nation = [string]$ConfiguredGeoId
            Name   = $c
        }
    }
    $geoMap = @{
        # EU 27
        'AT' = @{ Id = 14;  Nation = '14';  Name = 'AT' }
        'BE' = @{ Id = 21;  Nation = '21';  Name = 'BE' }
        'BG' = @{ Id = 35;  Nation = '35';  Name = 'BG' }
        'CY' = @{ Id = 59;  Nation = '59';  Name = 'CY' }
        'CZ' = @{ Id = 75;  Nation = '75';  Name = 'CZ' }
        'DE' = @{ Id = 94;  Nation = '94';  Name = 'DE' }
        'DK' = @{ Id = 61;  Nation = '61';  Name = 'DK' }
        'EE' = @{ Id = 70;  Nation = '70';  Name = 'EE' }
        'ES' = @{ Id = 217; Nation = '217'; Name = 'ES' }
        'FI' = @{ Id = 77;  Nation = '77';  Name = 'FI' }
        'FR' = @{ Id = 84;  Nation = '84';  Name = 'FR' }
        'GR' = @{ Id = 98;  Nation = '98';  Name = 'GR' }
        'HR' = @{ Id = 108; Nation = '108'; Name = 'HR' }
        'HU' = @{ Id = 109; Nation = '109'; Name = 'HU' }
        'IE' = @{ Id = 68;  Nation = '68';  Name = 'IE' }
        'IT' = @{ Id = 118; Nation = '118'; Name = 'IT' }
        'LT' = @{ Id = 141; Nation = '141'; Name = 'LT' }
        'LU' = @{ Id = 147; Nation = '147'; Name = 'LU' }
        'LV' = @{ Id = 140; Nation = '140'; Name = 'LV' }
        'MT' = @{ Id = 163; Nation = '163'; Name = 'MT' }
        'NL' = @{ Id = 176; Nation = '176'; Name = 'NL' }
        'PL' = @{ Id = 191; Nation = '191'; Name = 'PL' }
        'PT' = @{ Id = 193; Nation = '193'; Name = 'PT' }
        'RO' = @{ Id = 200; Nation = '200'; Name = 'RO' }
        'SE' = @{ Id = 221; Nation = '221'; Name = 'SE' }
        'SI' = @{ Id = 212; Nation = '212'; Name = 'SI' }
        'SK' = @{ Id = 143; Nation = '143'; Name = 'SK' }
        # EFTA-EEA 3
        'IS' = @{ Id = 110; Nation = '110'; Name = 'IS' }
        'LI' = @{ Id = 145; Nation = '145'; Name = 'LI' }
        'NO' = @{ Id = 177; Nation = '177'; Name = 'NO' }
    }
    if (-not $geoMap.ContainsKey($c)) { $c = 'IE' }
    return $geoMap[$c]
}

function Invoke-SmartPowerPlan {
    param(
        [string]$PowerMode = 'auto',
        [scriptblock]$LogWriter = $null
    )
    if ([string]::IsNullOrWhiteSpace($PowerMode)) { $PowerMode = 'auto' }
    $ultimateGuid = 'e9a42b02-d5df-448d-aa00-03f14749eb61'
    $balancedGuid = '381b4222-f694-41f0-9685-ff5bb260df2e'

    $applyUltimate = $false
    if ($PowerMode -eq 'ultimate') {
        $applyUltimate = $true
        Write-CommonOptLog -Message 'PowerPlan=ultimate (forced by user config).' -LogWriter $LogWriter
    } elseif ($PowerMode -eq 'balanced') {
        $applyUltimate = $false
        Write-CommonOptLog -Message 'PowerPlan=balanced (forced by user config).' -LogWriter $LogWriter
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
            Write-CommonOptLog -Message 'PowerPlan=auto -> Standard S3 desktop detected, activating Ultimate Performance.' -LogWriter $LogWriter
        } else {
            $applyUltimate = $false
            Write-CommonOptLog -Message ("PowerPlan=auto -> Keeping Balanced due to: " + ($reason -join ', ')) -LogWriter $LogWriter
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
            Write-CommonOptLog -Message "Activated Ultimate Performance scheme: $targetGuid (exit=$LASTEXITCODE)" -LogWriter $LogWriter
        } else {
            & powercfg.exe -setactive $balancedGuid | Out-Null
            Write-CommonOptLog -Message "Activated Balanced scheme: $balancedGuid (exit=$LASTEXITCODE)" -LogWriter $LogWriter
        }
    } catch {
        Write-CommonOptLog -Message "WARN: Power scheme switch failed: $($_.Exception.Message)" -LogWriter $LogWriter
    }
}

function Invoke-EeaEdgeUninstall {
    param(
        [string]$ContextLabel = 'SYSTEM-level',
        [scriptblock]$LogWriter = $null
    )
    $edgeAppDir = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application'
    if (Test-Path -LiteralPath $edgeAppDir) {
        Stop-Process -Name 'msedge' -Force -ErrorAction SilentlyContinue
        $setupCandidates = @(Get-ChildItem -Path $edgeAppDir -Recurse -Filter 'setup.exe' -ErrorAction SilentlyContinue |
            Where-Object { $_.Directory.Name -eq 'Installer' -and $_.FullName -notmatch 'EdgeWebView' } |
            Sort-Object LastWriteTime -Descending)
        if ($setupCandidates.Count -gt 0) {
            $edgeSetup = $setupCandidates[0].FullName
            Write-CommonOptLog -Message "Attempting $ContextLabel EEA Edge uninstall via: $edgeSetup" -LogWriter $LogWriter
            try {
                $proc = Start-Process -FilePath $edgeSetup -ArgumentList '--uninstall --msedge --system-level --verbose-logging --force-uninstall' -Wait -PassThru -WindowStyle Hidden
                $stillPresent = Test-Path -LiteralPath (Join-Path $edgeAppDir 'msedge.exe')
                Write-CommonOptLog -Message "Edge uninstall exited with code: $($proc.ExitCode); msedge.exe still present: $stillPresent" -LogWriter $LogWriter
            } catch {
                Write-CommonOptLog -Message "WARN: Edge uninstall failed: $($_.Exception.Message)" -LogWriter $LogWriter
            }

            # Mandatory post-uninstall EdgeWebView2 runtime integrity check (deploy/AGENTS.md rule 4)
            $wvBaseDir = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\EdgeWebView\Application'
            $wvBins = @()
            if (Test-Path -LiteralPath $wvBaseDir) {
                $wvBins = @(Get-ChildItem -Path $wvBaseDir -Recurse -Filter 'msedgewebview2.exe' -ErrorAction SilentlyContinue |
                    Sort-Object LastWriteTime -Descending)
            }
            $wvVer = ''
            try {
                $wvReg = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -Name 'pv' -ErrorAction SilentlyContinue
                if ($null -ne $wvReg -and $null -ne $wvReg.PSObject.Properties['pv']) {
                    $wvVer = [string]$wvReg.pv
                }
            } catch { }
            $wvPresent = ($wvBins.Count -gt 0) -or (-not [string]::IsNullOrWhiteSpace($wvVer))
            if ($wvPresent) {
                $wvPath = if ($wvBins.Count -gt 0) { $wvBins[0].FullName } else { $wvBaseDir }
                Write-CommonOptLog -Message "EdgeWebView2 integrity verified: present=True version=$wvVer path=$wvPath" -LogWriter $LogWriter
            } else {
                Write-CommonOptLog -Message "WARN: EdgeWebView2 integrity check failed after Edge uninstall (dir=$wvBaseDir, regVersion=$wvVer)" -LogWriter $LogWriter
            }
        } else {
            Write-CommonOptLog -Message 'INFO: Edge installer setup.exe not found; skipped.' -LogWriter $LogWriter
        }
    } else {
        Write-CommonOptLog -Message 'INFO: Microsoft Edge application directory not present.' -LogWriter $LogWriter
    }
}
