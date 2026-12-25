#Requires -Version 5.1
<#
.SYNOPSIS
    Open-source customizable OutDate warning dialog for Windsys For You.
    Replaces the closed-source legacy OutDate.exe with zero external dependencies (System.Windows.Forms).
    Reads settings from C:\Windsys_Setup\ModernOpt\config.json and build metadata from C:\Windows\Windsys.ini.
    Supports -Preview mode for live testing inside Windsys Studio.
#>
param(
    [switch]$Preview,
    [string]$ConfigPath = "$env:SystemDrive\Windsys_Setup\ModernOpt\config.json",
    [string]$WindsysIniPath = "$env:SystemDrive\Windows\Windsys.ini",
    [string]$Mode = '',
    [int]$ExpireDays = -1,
    [string]$FixedDate = '',
    [string]$Title = '',
    [string]$Message = '',
    [string]$ActionUrl = '',
    [string]$ActionButtonText = '',
    [int]$CountdownSeconds = -1,
    [string]$Code = 'Standard',
    [string]$Version = '',
    [string]$Website = ''
)

$ErrorActionPreference = 'Stop'

function Read-IniValue {
    param([string]$Path, [string]$Key)
    if ([string]::IsNullOrWhiteSpace($Path) -or -not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return ''
    }
    try {
        foreach ($line in [System.IO.File]::ReadAllLines($Path, [System.Text.Encoding]::UTF8)) {
            $t = $line.Trim()
            if ($t -match "^$([regex]::Escape($Key))\s*=\s*(.*)$") {
                return $Matches[1].Trim()
            }
        }
    } catch { }
    return ''
}

function Expand-OutDateTemplate {
    param(
        [string]$Text,
        [hashtable]$Vars
    )
    if ([string]::IsNullOrEmpty($Text)) { return '' }
    $out = $Text
    foreach ($k in $Vars.Keys) {
        $out = $out.Replace('${' + $k + '}', [string]$Vars[$k])
    }
    return $out
}

# Load config.json when running in deployment (or fill blanks in preview)
$cfg = $null
if (-not $Preview -and (Test-Path -LiteralPath $ConfigPath -PathType Leaf)) {
    try {
        $rawJson = [System.IO.File]::ReadAllText($ConfigPath, [System.Text.Encoding]::UTF8)
        $cfg = $rawJson | ConvertFrom-Json
    } catch {
        exit 0
    }
}

$outDateCfg = if ($null -ne $cfg -and $null -ne $cfg.outDate) { $cfg.outDate } else { $null }
if (-not $Preview) {
    if ($null -eq $outDateCfg -or -not [bool]$outDateCfg.enabled) {
        exit 0
    }
}

$effMode = if (-not [string]::IsNullOrWhiteSpace($Mode)) { $Mode } elseif ($outDateCfg -and $outDateCfg.mode) { [string]$outDateCfg.mode } else { 'days_after_build' }
$effDays = if ($ExpireDays -ge 0) { $ExpireDays } elseif ($outDateCfg -and $null -ne $outDateCfg.expireDays) { [int]$outDateCfg.expireDays } else { 180 }
$effFixedDate = if (-not [string]::IsNullOrWhiteSpace($FixedDate)) { $FixedDate } elseif ($outDateCfg -and $outDateCfg.fixedDate) { [string]$outDateCfg.fixedDate } else { '' }
$effTitle = if (-not [string]::IsNullOrWhiteSpace($Title)) { $Title } elseif ($outDateCfg -and $outDateCfg.title) { [string]$outDateCfg.title } else { '系统镜像版本提醒' }
$effMsg = if (-not [string]::IsNullOrWhiteSpace($Message)) { $Message } elseif ($outDateCfg -and $outDateCfg.message) { [string]$outDateCfg.message } else { '当前安装的系统镜像构建于 ${buildDate}（距今已 ${elapsedDays} 天），建议关注是否已有更新版本镜像。' }
$effActionUrl = if ($PSBoundParameters.ContainsKey('ActionUrl')) { $ActionUrl } elseif ($outDateCfg -and $outDateCfg.actionUrl) { [string]$outDateCfg.actionUrl } else { '' }
$effActionBtn = if (-not [string]::IsNullOrWhiteSpace($ActionButtonText)) { $ActionButtonText } elseif ($outDateCfg -and $outDateCfg.actionButtonText) { [string]$outDateCfg.actionButtonText } else { '访问发布页' }
$effCountdown = if ($CountdownSeconds -ge 0) { $CountdownSeconds } elseif ($outDateCfg -and $null -ne $outDateCfg.countdownSeconds) { [int]$outDateCfg.countdownSeconds } else { 0 }

# In -Preview mode, never read host machine's C:\Windows\Windsys.ini
$iniBuildTime = ''
$iniCode = ''
$iniVer = ''
$iniWeb = ''
if (-not $Preview) {
    $iniBuildTime = Read-IniValue -Path $WindsysIniPath -Key 'BuildTime'
    $iniCode = Read-IniValue -Path $WindsysIniPath -Key 'Code'
    $iniVer = Read-IniValue -Path $WindsysIniPath -Key 'Ver'
    $iniWeb = Read-IniValue -Path $WindsysIniPath -Key 'Website'
}

$effCode = if ($iniCode) { $iniCode } elseif ($cfg -and $cfg.meta -and $cfg.meta.code) { [string]$cfg.meta.code } else { $Code }
$effVer = if ($iniVer) { $iniVer } elseif ($cfg -and $cfg.meta -and $cfg.meta.version) { [string]$cfg.meta.version } else { $(if ($Version) { $Version } else { (Get-Date).ToString('yyMMdd') }) }
$effWeb = if ($iniWeb) { $iniWeb } else { $Website }

$buildDateObj = $null
if (-not [string]::IsNullOrWhiteSpace($iniBuildTime)) {
    try {
        $buildDateObj = [DateTime]::Parse($iniBuildTime, [System.Globalization.CultureInfo]::InvariantCulture).Date
    } catch { }
}
if ($null -eq $buildDateObj -and $cfg -and $cfg.meta -and $cfg.meta.buildDate) {
    try {
        $buildDateObj = [DateTime]::ParseExact([string]$cfg.meta.buildDate, 'yyyy-MM-dd', [System.Globalization.CultureInfo]::InvariantCulture).Date
    } catch { }
}
if ($null -eq $buildDateObj) {
    $buildDateObj = (Get-Date).Date
}

$today = (Get-Date).Date
$elapsedDays = [Math]::Max(0, [int]($today - $buildDateObj).TotalDays)

if (-not $Preview) {
    if ($effMode -eq 'fixed_date') {
        if ([string]::IsNullOrWhiteSpace($effFixedDate)) { exit 0 }
        $deadline = $null
        try {
            $deadline = [DateTime]::ParseExact($effFixedDate.Trim(), 'yyyy-MM-dd', [System.Globalization.CultureInfo]::InvariantCulture).Date
        } catch {
            exit 0
        }
        if ($today -le $deadline) { exit 0 }
    } else {
        if ($effDays -le 0 -or $elapsedDays -lt $effDays) { exit 0 }
    }
}

$vars = @{
    buildDate   = $buildDateObj.ToString('yyyy-MM-dd')
    elapsedDays = $(if ($Preview -and $elapsedDays -eq 0) { [Math]::Max(1, $effDays) } else { $elapsedDays })
    expireDays  = $effDays
    code        = $effCode
    version     = $effVer
    website     = $effWeb
}

$finalTitle = Expand-OutDateTemplate -Text $effTitle -Vars $vars
$finalMsg = Expand-OutDateTemplate -Text $effMsg -Vars $vars
$finalActionUrl = $effActionUrl.Trim()
if ($finalActionUrl -and $finalActionUrl -notmatch '^https?://') {
    $finalActionUrl = ''
}
if (-not $finalActionUrl -and $effWeb -match '^https?://') {
    $finalActionUrl = $effWeb
}

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()

$bgCanvas = [System.Drawing.Color]::FromArgb(20, 24, 31)
$bgPanel = [System.Drawing.Color]::FromArgb(27, 32, 42)
$borderCol = [System.Drawing.Color]::FromArgb(52, 61, 79)
$fgPrimary = [System.Drawing.Color]::FromArgb(238, 241, 246)
$fgSecondary = [System.Drawing.Color]::FromArgb(164, 174, 191)
$accentWarn = [System.Drawing.Color]::FromArgb(251, 191, 36)
$accentBlue = [System.Drawing.Color]::FromArgb(59, 130, 246)

$form = New-Object System.Windows.Forms.Form
$form.Text = if ($Preview) { "[预览] $finalTitle" } else { $finalTitle }
$form.ClientSize = New-Object System.Drawing.Size(500, 268)
$form.StartPosition = [System.Windows.Forms.FormStartPosition]::CenterScreen
$form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::FixedDialog
$form.MaximizeBox = $false
$form.MinimizeBox = $false
$form.TopMost = $true
$form.BackColor = $bgCanvas
$form.ForeColor = $fgPrimary
$form.AutoScaleMode = [System.Windows.Forms.AutoScaleMode]::Dpi
$form.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 9.5)

$accentBar = New-Object System.Windows.Forms.Panel
$accentBar.Dock = [System.Windows.Forms.DockStyle]::Top
$accentBar.Height = 4
$accentBar.BackColor = $accentWarn
$form.Controls.Add($accentBar)

$badgeLbl = New-Object System.Windows.Forms.Label
$badgeLbl.Text = if ($Preview) { 'OUTDATE 预览模式' } else { '镜像时效提醒' }
$badgeLbl.Location = New-Object System.Drawing.Point(24, 22)
$badgeLbl.AutoSize = $true
$badgeLbl.ForeColor = $accentWarn
$badgeLbl.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 8.5, [System.Drawing.FontStyle]::Bold)
$form.Controls.Add($badgeLbl)

$titleLbl = New-Object System.Windows.Forms.Label
$titleLbl.Text = $finalTitle
$titleLbl.Location = New-Object System.Drawing.Point(24, 44)
$titleLbl.Size = New-Object System.Drawing.Size(452, 28)
$titleLbl.ForeColor = $fgPrimary
$titleLbl.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 13, [System.Drawing.FontStyle]::Bold)
$form.Controls.Add($titleLbl)

$msgPanel = New-Object System.Windows.Forms.Panel
$msgPanel.Location = New-Object System.Drawing.Point(24, 80)
$msgPanel.Size = New-Object System.Drawing.Size(452, 92)
$msgPanel.BackColor = $bgPanel
$msgPanel.BorderStyle = [System.Windows.Forms.BorderStyle]::FixedSingle
$form.Controls.Add($msgPanel)

$msgBox = New-Object System.Windows.Forms.Label
$msgBox.Text = $finalMsg
$msgBox.Location = New-Object System.Drawing.Point(14, 12)
$msgBox.Size = New-Object System.Drawing.Size(422, 68)
$msgBox.ForeColor = $fgPrimary
$msgBox.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 9.5)
$msgPanel.Controls.Add($msgBox)

$metaText = "代号: $effCode   |   版本: $effVer   |   构建日期: $($vars.buildDate)"
if ($effMode -eq 'fixed_date' -and $effFixedDate) {
    $metaText += "   |   截止: $effFixedDate"
} else {
    $metaText += "   |   周期: $effDays 天"
}
$metaLbl = New-Object System.Windows.Forms.Label
$metaLbl.Text = $metaText
$metaLbl.Location = New-Object System.Drawing.Point(24, 182)
$metaLbl.Size = New-Object System.Drawing.Size(452, 20)
$metaLbl.ForeColor = $fgSecondary
$metaLbl.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 8.5)
$form.Controls.Add($metaLbl)

if (-not [string]::IsNullOrWhiteSpace($finalActionUrl)) {
    $linkBtn = New-Object System.Windows.Forms.Button
    $linkBtn.Text = $effActionBtn
    $linkBtn.Location = New-Object System.Drawing.Point(24, 214)
    $linkBtn.Size = New-Object System.Drawing.Size(132, 34)
    $linkBtn.FlatStyle = [System.Windows.Forms.FlatStyle]::Flat
    $linkBtn.BackColor = $bgPanel
    $linkBtn.ForeColor = $fgPrimary
    $linkBtn.FlatAppearance.BorderColor = $borderCol
    $linkBtn.Add_Click({
        try { Start-Process -FilePath $finalActionUrl | Out-Null } catch { }
    })
    $form.Controls.Add($linkBtn)
}

$okBaseText = if ($Preview) { '关闭预览' } else { '继续安装' }
$okBtn = New-Object System.Windows.Forms.Button
$okBtn.Text = if ($effCountdown -gt 0) { "$okBaseText ($effCountdown)" } else { $okBaseText }
$okBtn.Location = New-Object System.Drawing.Point(344, 214)
$okBtn.Size = New-Object System.Drawing.Size(132, 34)
$okBtn.FlatStyle = [System.Windows.Forms.FlatStyle]::Flat
$okBtn.BackColor = $accentBlue
$okBtn.ForeColor = [System.Drawing.Color]::White
$okBtn.FlatAppearance.BorderSize = 0
$okBtn.Add_Click({ $form.Close() })
$form.Controls.Add($okBtn)
$form.AcceptButton = $okBtn

$timer = $null
if ($effCountdown -gt 0) {
    $script:Remain = $effCountdown
    $timer = New-Object System.Windows.Forms.Timer
    $timer.Interval = 1000
    $timer.Add_Tick({
        $script:Remain--
        if ($script:Remain -le 0) {
            $timer.Stop()
            $form.Close()
        } else {
            $okBtn.Text = "$okBaseText ($($script:Remain))"
        }
    })
    $form.Add_Shown({ $timer.Start() })
}

try {
    [void]$form.ShowDialog()
} finally {
    if ($null -ne $timer) { $timer.Dispose() }
    $form.Dispose()
}
exit 0
