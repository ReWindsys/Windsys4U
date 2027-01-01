#Requires -Version 5.1
<#
.SYNOPSIS
    Comprehensive non-admin verification suite for Windsys For You (Rust Core + PS wrappers).
    Tests PowerShell syntax/UTF-8 BOM, repo hygiene, runtime/ & WSHub, original ESD integrity,
    Rust unit tests (windsys-core & windsys-studio), windsys-cli scan/import/dry-run integration,
    and local pack/shortcut audits.
#>
param(
    [switch]$SkipCargoTests,
    [switch]$SkipNodeTests,
    [switch]$HygieneOnly
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Path $PSScriptRoot -Parent
$script:Passed = 0
$script:Failed = 0

function Assert-True {
    param(
        [Parameter(Mandatory)][bool]$Condition,
        [Parameter(Mandatory)][string]$Name,
        [string]$Detail = ''
    )
    if ($Condition) {
        $script:Passed++
        Write-Host "  [PASS] $Name" -ForegroundColor Green
    } else {
        $script:Failed++
        Write-Host "  [FAIL] $Name $(if($Detail){"-> $Detail"})" -ForegroundColor Red
    }
}

function Test-HasUtf8Bom {
    param([Parameter(Mandatory)][string]$Path)
    $b = [System.IO.File]::ReadAllBytes($Path)
    return ($b.Length -ge 3 -and $b[0] -eq 0xEF -and $b[1] -eq 0xBB -and $b[2] -eq 0xBF)
}

function Test-ValidGbk {
    param([Parameter(Mandatory)][string]$Path)
    $b = [System.IO.File]::ReadAllBytes($Path)
    if ($b.Length -ge 3 -and $b[0] -eq 0xEF -and $b[1] -eq 0xBB -and $b[2] -eq 0xBF) { return $false }
    if ($PSVersionTable.PSVersion.Major -ge 6) {
        try {
            $pt = [System.Type]::GetType('System.Text.CodePagesEncodingProvider, System.Text.Encoding.CodePages')
            if ($null -eq $pt) {
                Add-Type -AssemblyName 'System.Text.Encoding.CodePages' -ErrorAction SilentlyContinue
                $pt = [System.Type]::GetType('System.Text.CodePagesEncodingProvider, System.Text.Encoding.CodePages')
            }
            if ($null -ne $pt) {
                $prop = $pt.GetProperty('Instance', [System.Reflection.BindingFlags]'Public, Static')
                if ($null -ne $prop) { [System.Text.Encoding]::RegisterProvider($prop.GetValue($null)) }
            }
        } catch { }
    }
    try {
        $enc = [System.Text.Encoding]::GetEncoding(936, [System.Text.EncoderFallback]::ExceptionFallback, [System.Text.DecoderFallback]::ExceptionFallback)
        [void]$enc.GetString($b)
        return $true
    } catch { return $false }
}

function Get-SevenZipExe {
    $cmd = Get-Command '7z.exe' -ErrorAction SilentlyContinue
    foreach ($c in @(
        (Join-Path $RepoRoot 'tools\7zip\7z.exe'),
        $(if ($cmd) { $cmd.Source } else { $null }),
        'C:\Program Files\7-Zip\7z.exe',
        'C:\Program Files (x86)\7-Zip\7z.exe'
    )) {
        if (-not [string]::IsNullOrWhiteSpace($c) -and (Test-Path -LiteralPath $c -PathType Leaf)) { return $c }
    }
    return $null
}

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  Windsys For You Test Suite (PS $($PSVersionTable.PSVersion))" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

# 1. Syntax & UTF-8 BOM check on every active .ps1 file
Write-Host "`n[1] PowerShell Syntax & UTF-8 BOM Checks" -ForegroundColor Yellow
$psFiles = Get-ChildItem -LiteralPath $RepoRoot -Recurse -Filter '*.ps1' -File | Where-Object {
    $_.FullName -notmatch '[\\/](work|downloads|assets|node_modules|target|dist)[\\/]'
}
$parseErrors = 0
$missingBom = 0
foreach ($f in $psFiles) {
    $tokens = $null; $errs = $null
    [void][System.Management.Automation.Language.Parser]::ParseFile($f.FullName, [ref]$tokens, [ref]$errs)
    if ($errs -and $errs.Count -gt 0) {
        $parseErrors++
        Write-Host "    Parse error in $($f.FullName): $($errs[0].Message)" -ForegroundColor Red
    }
    if (-not (Test-HasUtf8Bom -Path $f.FullName)) {
        $missingBom++
        Write-Host "    Missing UTF-8 BOM in $($f.FullName)" -ForegroundColor Red
    }
}
Assert-True ($parseErrors -eq 0) "All $($psFiles.Count) .ps1 files parse cleanly" "errors=$parseErrors"
Assert-True ($missingBom -eq 0) "All $($psFiles.Count) .ps1 files have UTF-8 BOM" "missing=$missingBom"
$noBomExts = @('.rs', '.ts', '.tsx', '.yaml', '.yml', '.json', '.toml', '.md', '.css', '.html')
$textAuditFiles = Get-ChildItem -LiteralPath $RepoRoot -Recurse -File | Where-Object {
    $_.FullName -notmatch '[\\/](work|downloads|assets|tools|node_modules|target|dist|\.git|runtime|release_stage)[\\/]' -and
    $noBomExts -contains $_.Extension.ToLowerInvariant()
}
$strayBomFiles = @()
$mixedEolFiles = @()
foreach ($tf in $textAuditFiles) {
    if (Test-HasUtf8Bom -Path $tf.FullName) {
        $strayBomFiles += $tf.FullName.Substring($RepoRoot.Length + 1)
    }
    $rawText = [System.IO.File]::ReadAllText($tf.FullName, [System.Text.Encoding]::UTF8)
    $hasCrLf = $rawText.Contains("`r`n")
    $hasBareLf = ($rawText -replace "`r`n", '').Contains("`n")
    if ($hasCrLf -and $hasBareLf) {
        $mixedEolFiles += $tf.FullName.Substring($RepoRoot.Length + 1)
    }
}
Assert-True ($strayBomFiles.Count -eq 0) "All $($textAuditFiles.Count) non-.ps1 text files have no UTF-8 BOM" ($strayBomFiles -join ', ')
Assert-True ($mixedEolFiles.Count -eq 0) "All $($textAuditFiles.Count) non-.ps1 text files have consistent EOL (zero mixed CRLF/LF)" ($mixedEolFiles -join ', ')
Assert-True (-not (Test-Path -LiteralPath (Join-Path $RepoRoot 'engine'))) 'Legacy engine/ directory retired cleanly'

# 2. Locate windsys-cli.exe (prefer newer target\release build in dev workspaces)
$toolsObj = $null
$cliExe = $null
if (-not $HygieneOnly) {
Write-Host "`n[2] Rust Core Engine & CLI Checks" -ForegroundColor Yellow
$cliCandidates = @(
    (Join-Path $RepoRoot 'target\release\windsys-cli.exe'),
    (Join-Path $RepoRoot 'windsys-cli.exe'),
    (Join-Path $RepoRoot 'bin\windsys-cli.exe'),
    (Join-Path $RepoRoot 'target\debug\windsys-cli.exe')
)
$existingCli = @($cliCandidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | ForEach-Object { Get-Item -LiteralPath $_ })
$cliExe = $null
if ($existingCli.Count -gt 0) {
    $releasePool = @($existingCli | Where-Object { $_.FullName -notlike '*\target\debug\*' })
    $pool = if ($releasePool.Count -gt 0) { $releasePool } else { $existingCli }
    $cliExe = ($pool | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1).FullName
}
Assert-True (-not [string]::IsNullOrWhiteSpace($cliExe)) 'windsys-cli.exe binary present' "$cliExe"

$toolsObj = $null
if ($cliExe) {
    $toolsRaw = & $cliExe --repo-root $RepoRoot tools --json
    $toolsObj = ($toolsRaw | Select-Object -Last 1) | ConvertFrom-Json
    Assert-True ($toolsObj.rustEngine -eq $true -and $toolsObj.tools.sevenZipPath -ne $null) 'windsys-cli tools reports rustEngine=true and 7-Zip ready'
}
} else {
    Write-Host "`n[2] Rust Core Engine & CLI Checks [SKIP via -HygieneOnly]" -ForegroundColor DarkGray
}

# 3. Repository hygiene scan (zero banned legacy .NET 3.5 / codename tokens)
Write-Host "`n[3] NetFx3 & Legacy Codename Hygiene Check" -ForegroundColor Yellow
$netFxHits = @()
$codenameHits = @()
$scanFiles = Get-ChildItem -LiteralPath $RepoRoot -Recurse -File | Where-Object {
    $_.FullName -notmatch '[\\/](work|downloads|assets|tools|node_modules|target|dist|\.git|runtime)[\\/]' -and
    $_.Extension -in @('.ps1', '.yaml', '.yml', '.ts', '.tsx', '.css', '.html', '.rs', '.json', '.md', '.toml') -and
    $_.Name -notin @('Test-Workflow.ps1', 'Init-FromOldEsd.ps1')
}
foreach ($sf in $scanFiles) {
    $txt = [System.IO.File]::ReadAllText($sf.FullName, [System.Text.Encoding]::UTF8)
    if ($txt -match '(?i)\bnetfx3\b|featurename\s*:\s*netfx\b') {
        $netFxHits += $sf.FullName.Substring($RepoRoot.Length + 1)
    }
    if ($txt -match '(?i)\b(owari|owarimod|oatmod|defaultowari|defaultoat)\b') {
        $codenameHits += $sf.FullName.Substring($RepoRoot.Length + 1)
    }
}
Assert-True ($netFxHits.Count -eq 0) 'Zero NetFx3 references across active repo files' ($netFxHits -join ', ')
Assert-True ($codenameHits.Count -eq 0) 'Zero Owari/Oat legacy codenames across active repo files' ($codenameHits -join ', ')

# 4. Runtime directory, WSHub, built-in profiles & original ESD integrity
if (-not $HygieneOnly) {
Write-Host "`n[4] Runtime Directory, WSHub, Profiles & Source ESD Audit" -ForegroundColor Yellow
foreach ($req in @('wtdr\WTDR.exe', 'wtdr\WTDR.Pack.exe', 'wtdr\WindsysTakeover.exe', 'wtdr\Wallpaper.jpg', 'other\Deploying_Helper.exe', 'reg\7zip_ext.reg')) {
    $reqHint = if ($req -eq 'wtdr\WindsysTakeover.exe') { 'Run .\scripts\Build-RuntimeBinaries.ps1' } else { '' }
    Assert-True (Test-Path -LiteralPath (Join-Path $RepoRoot "runtime\$req")) "runtime\$req exists" $reqHint
}
Assert-True (-not (Test-Path -LiteralPath (Join-Path $RepoRoot 'runtime\tis\tis.exe'))) 'Legacy runtime\tis\tis.exe retired cleanly (Phase 3 M3)'
$takeoverExe = Join-Path $RepoRoot 'runtime\wtdr\WindsysTakeover.exe'
if (Test-Path -LiteralPath $takeoverExe) {
    $tkLen = (Get-Item -LiteralPath $takeoverExe).Length
    Assert-True ($tkLen -lt 2MB) "WindsysTakeover.exe is compact ($([math]::Round($tkLen/1KB,1)) KB)"
    $tkTmp = Join-Path $env:TEMP "wtk_check_$PID.json"
    if (Test-Path -LiteralPath $tkTmp) { Remove-Item -Force $tkTmp }
    $tkp = Start-Process -FilePath $takeoverExe -ArgumentList '--check' -RedirectStandardOutput $tkTmp -Wait -NoNewWindow -PassThru
    $tkOut = if (Test-Path -LiteralPath $tkTmp) { (Get-Content -LiteralPath $tkTmp -Raw -Encoding UTF8).Trim() } else { '' }
    Remove-Item -Force $tkTmp -ErrorAction SilentlyContinue
    $tkOk = $false
    try {
        $tkObj = $tkOut | ConvertFrom-Json
        $tkOk = ($tkp.ExitCode -eq 0 -and $tkObj.name -eq 'WindsysTakeover' -and ($null -eq $tkObj.PSObject.Properties['version']) -and -not [string]::IsNullOrWhiteSpace($tkObj.osVersion) -and $tkObj.shouldStop -eq $true)
    } catch { }
    Assert-True $tkOk 'WindsysTakeover.exe --check returns valid JSON with shouldStop=true' $tkOut
}
$oversized = @(Get-ChildItem -LiteralPath (Join-Path $RepoRoot 'runtime') -Recurse -File | Where-Object { $_.Length -gt 10MB })
Assert-True ($oversized.Count -eq 0) 'All runtime/ files < 10 MB (GitHub safe)' ($oversized.Name -join ', ')

$wshubExe = Join-Path $RepoRoot 'runtime\wshub\WSHub.exe'
$wshubExists = Test-Path -LiteralPath $wshubExe -PathType Leaf
Assert-True $wshubExists 'runtime\wshub\WSHub.exe built & present' 'Run .\scripts\Build-RuntimeBinaries.ps1'
if ($wshubExists) {
    $wshubLen = (Get-Item -LiteralPath $wshubExe).Length
    Assert-True ($wshubLen -lt 10MB) "Tauri v2 WSHub.exe is compact ($([math]::Round($wshubLen/1MB,2)) MB)"
    if ($toolsObj) {
        Assert-True ($toolsObj.tools.wshubBuilt -eq $true) 'WSHub runtime dependencies satisfied (static MSVC or GNU + WebView2Loader.dll)'
    }
    $wshubTmp = Join-Path $env:TEMP "wshub_info_$PID.json"
    if (Test-Path -LiteralPath $wshubTmp) { Remove-Item -Force $wshubTmp }
    $wp = Start-Process -FilePath $wshubExe -ArgumentList '--info' -RedirectStandardOutput $wshubTmp -Wait -NoNewWindow -PassThru
    $wshubOut = if (Test-Path -LiteralPath $wshubTmp) { (Get-Content -LiteralPath $wshubTmp -Raw -Encoding UTF8).Trim() } else { '' }
    Remove-Item -Force $wshubTmp -ErrorAction SilentlyContinue
    $wshubOk = $false
    try {
        $wshubObj = $wshubOut | ConvertFrom-Json
        $wshubOk = ($wp.ExitCode -eq 0 -and $wshubObj.name -eq 'WSHub' -and $null -ne $wshubObj.systemInfo.ver.release -and $null -ne $wshubObj.systemInfo.os.cpu -and $null -ne $wshubObj.systemInfo.os.active)
    } catch { }
    Assert-True $wshubOk 'WSHub.exe --info returns valid full SystemInfo JSON' $wshubOut
}

$origEsd = Join-Path $RepoRoot 'Windsys_Win11_X64_Pro_Owari_22631.3374_240401.esd'
if (Test-Path -LiteralPath $origEsd) {
    $esdLen = (Get-Item -LiteralPath $origEsd).Length
    Assert-True ($esdLen -eq 4894015096) 'Original ESD intact (4,894,015,096 bytes)' "got=$esdLen"
}

$gitignoreText = ([System.IO.File]::ReadAllText((Join-Path $RepoRoot '.gitignore'), [System.Text.Encoding]::UTF8)) -replace "`r`n", "`n"
Assert-True (
    $gitignoreText -match '(?m)^profiles/\*\.yaml$' -and
    $gitignoreText -match '(?m)^!profiles/pro-standard\.yaml$' -and
    $gitignoreText -match '(?m)^!profiles/pro-ltsc-like\.yaml$'
) '.gitignore ignores custom profile branches while tracking built-in presets'
Assert-True (
    $gitignoreText -notmatch '(?m)^!assets/packs/Win32Calc_X64_Pack\.7z$' -and
    $gitignoreText -match '(?m)^apps/\*/src-tauri/gen/schemas/$' -and
    $gitignoreText -match '(?m)^runtime/wshub/WSHub\.exe$' -and
    $gitignoreText -match '(?m)^runtime/wshub/WebView2Loader\.dll$' -and
    $gitignoreText -match '(?m)^runtime/wtdr/WindsysTakeover\.exe$'
) '.gitignore excludes Win32Calc_X64_Pack.7z, Tauri schemas, and first-party runtime binaries from Git'

function Get-YamlSectionText {
    param([Parameter(Mandatory)][string]$Text, [Parameter(Mandatory)][string]$Section)
    $m = [regex]::Match($Text + "`n", "(?ms)^$([regex]::Escape($Section)):[ \t]*\r?\n((?:(?:[ \t]+[^\r\n]*|[ \t]*)?\r?\n)*)")
    if ($m.Success) { return $m.Groups[1].Value }
    return ''
}

foreach ($baseProf in @('pro-standard', 'pro-ltsc-like')) {
    $pTxt = [System.IO.File]::ReadAllText((Join-Path $RepoRoot "profiles\$baseProf.yaml"), [System.Text.Encoding]::UTF8)
    $eeaSec = Get-YamlSectionText -Text $pTxt -Section 'eeaRegion'
    $uiSec  = Get-YamlSectionText -Text $pTxt -Section 'deployUi'
    $volSec = Get-YamlSectionText -Text $pTxt -Section 'volumes'
    $outSec = Get-YamlSectionText -Text $pTxt -Section 'output'
    $volCount = ([regex]::Matches($volSec, '(?m)^\s*-\s*key:\s*\S+')).Count
    Assert-True ($eeaSec -match '(?m)^\s*enabled:\s*false\s*$') "$baseProf baseline eeaRegion.enabled=false"
    Assert-True ($eeaSec -match '(?m)^\s*mode:\s*off\s*$') "$baseProf baseline eeaRegion.mode=off"
    Assert-True ($uiSec -match '(?m)^\s*wshub:\s*true\s*$' -and $uiSec -match '(?m)^\s*outDateWarning:\s*false\s*$') "$baseProf baseline wshub=true & outDateWarning=false"
    Assert-True ($volCount -eq 2) "$baseProf baseline has 2 volumes" "count=$volCount"
    Assert-True ($outSec -match '(?m)^\s*iso:\s*true\s*$' -and $outSec -match '(?m)^\s*esd:\s*true\s*$' -and $outSec -match '(?m)^\s*threads:\s*auto\s*$') "$baseProf baseline output iso/esd=true & threads=auto"
}

# 5. Rust windsys-cli scan & 3-in-1 CustomImporter lifecycle tests
Write-Host "`n[5] windsys-cli Scan & 3-in-1 Importer Integration Tests" -ForegroundColor Yellow
$7z = Get-SevenZipExe
if ($cliExe -and (Test-Path -LiteralPath $origEsd)) {
    $scanRaw = & $cliExe --repo-root $RepoRoot scan --source $origEsd --edition Professional --json
    $scanObj = ($scanRaw | Select-Object -Last 1) | ConvertFrom-Json
    Assert-True ($scanObj.ok -eq $true -and $scanObj.buildVer -eq '22631.3374') 'windsys-cli scan reads exact BuildVer 22631.3374'
    Assert-True (@($scanObj.editions).Count -eq 2) 'windsys-cli scan detects 2 editions/volumes in reference ESD'
    Assert-True ($scanObj.selectedEdition -eq 'Professional') 'windsys-cli scan selects Professional edition'
    Assert-True ($scanObj.frameworkCount -gt 0) 'windsys-cli scan filters system framework packages'
    $pkgIds = @($scanObj.packages | ForEach-Object { [string]$_.id })
    Assert-True ($pkgIds -contains 'Microsoft.WindowsStore' -and $pkgIds -contains 'Microsoft.WindowsTerminal') 'windsys-cli scan finds Store and Terminal in ESD'
    $fwLeaked = @($pkgIds | Where-Object { $_ -match '^Microsoft\.(VCLibs|UI\.Xaml)\.' })
    Assert-True ($fwLeaked.Count -eq 0) 'windsys-cli scan leaks zero VCLibs/UI.Xaml framework packages'
    Assert-True ($null -ne $scanObj.PSObject.Properties['hasEmbeddedProfile'] -and $null -ne $scanObj.PSObject.Properties['embeddedProfileYaml']) 'windsys-cli scan exposes embedded profile snapshot fields'
}

if ($cliExe) {
    $tmpImp = Join-Path $RepoRoot "work\_test_importer_cli_$PID"
    $tmpImpWs = Join-Path $tmpImp 'ws'
    if (Test-Path -LiteralPath $tmpImp) { Remove-Item -Recurse -Force $tmpImp }
    New-Item -ItemType Directory -Path $tmpImp -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $tmpImpWs 'catalog') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $tmpImpWs 'assets\packs') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $tmpImpWs 'assets\toolbox-custom') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $tmpImpWs 'profiles') -Force | Out-Null
    Copy-Item -Path (Join-Path $RepoRoot 'catalog\*.yaml') -Destination (Join-Path $tmpImpWs 'catalog') -Force
    if ($7z) {
        $szDir = Join-Path $tmpImpWs 'tools\7zip'
        New-Item -ItemType Directory -Path $szDir -Force | Out-Null
        $szParent = Split-Path -Parent $7z
        Copy-Item -LiteralPath $7z -Destination (Join-Path $szDir '7z.exe') -Force
        $szDll = Join-Path $szParent '7z.dll'
        if (Test-Path -LiteralPath $szDll) { Copy-Item -LiteralPath $szDll -Destination (Join-Path $szDir '7z.dll') -Force }
    }
    try {
        $dummyExe = Join-Path $tmpImp 'DemoTool.exe'
        [System.IO.File]::WriteAllBytes($dummyExe, [System.Text.Encoding]::ASCII.GetBytes('MZ' + (' ' * 64) + 'Inno Setup'))
        $inspObj = ((& $cliExe --repo-root $tmpImpWs import inspect --source $dummyExe --json) | Select-Object -Last 1) | ConvertFrom-Json
        Assert-True ($inspObj.Kind -eq 'exe_inno' -and $inspObj.SuggestedMode -eq 'silent_install') 'windsys-cli import inspect detects Inno Setup signature'

        $addSil = ((& $cliExe --repo-root $tmpImpWs import add --source $dummyExe --mode silent_install --name TestInnoApp --id _ut_inno --silent-args /VERYSILENT --first-desktop --json) | Select-Object -Last 1) | ConvertFrom-Json
        Assert-True ($addSil.Ok -eq $true -and (Test-Path -LiteralPath $addSil.Path)) 'windsys-cli import add creates silent_install WTDR.Pack'
        if ($7z) {
            $pkList = (& $7z l $addSil.Path) -join "`n"
            Assert-True ($pkList -match '_wfy_run\.cmd') 'Custom silent pack includes _wfy_run.cmd wrapper'
        }
        $rmSil = ((& $cliExe --repo-root $tmpImpWs import remove --id _ut_inno --kind pack --json) | Select-Object -Last 1) | ConvertFrom-Json
        Assert-True ($rmSil.Ok -eq $true -and -not (Test-Path -LiteralPath $addSil.Path)) 'windsys-cli import remove cleans up silent pack'

        $tbCatBefore = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'catalog\toolbox-catalog.yaml'), [System.Text.Encoding]::UTF8)
        $addPort = ((& $cliExe --repo-root $tmpImpWs import add --source $dummyExe --mode portable_toolbox --name TestPortable --id _ut_port --json) | Select-Object -Last 1) | ConvertFrom-Json
        Assert-True ($addPort.Ok -eq $true -and (Test-Path -LiteralPath $addPort.Path)) 'windsys-cli import add copies portable tool to toolbox-custom'
        $tbCatAfter = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'catalog\toolbox-catalog.yaml'), [System.Text.Encoding]::UTF8)
        Assert-True ($tbCatBefore -eq $tbCatAfter) 'toolbox import does not dirty Git-tracked catalog\toolbox-catalog.yaml'
        $invObj = ((& $cliExe --repo-root $tmpImpWs import list --json) | Select-Object -Last 1) | ConvertFrom-Json
        $invHit = @($invObj.ToolboxItems | Where-Object { $_.id -eq $addPort.Id })
        Assert-True ($invHit.Count -eq 1 -and $invHit[0].targetSubDir -eq "Custom\$($addPort.Id)") 'toolbox overlay records single-backslash Custom\<id>'
        $rmPort = ((& $cliExe --repo-root $tmpImpWs import remove --id _ut_port --kind toolbox --json) | Select-Object -Last 1) | ConvertFrom-Json
        Assert-True ($rmPort.Ok -eq $true -and -not (Test-Path -LiteralPath $addPort.Path)) 'windsys-cli import remove cleans up portable tool'
    } finally {
        if (Test-Path -LiteralPath $tmpImp) { Remove-Item -Recurse -Force $tmpImp -ErrorAction SilentlyContinue }
    }
}

# 6. Local pack, banned-item & toolbox shortcut audits
Write-Host "`n[6] Existing Pack, Banned-Item & Shortcut Audit" -ForegroundColor Yellow
$packsDir = Join-Path $RepoRoot 'assets\packs'
$packsCatTxt = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'catalog\packs-catalog.yaml'), [System.Text.Encoding]::UTF8)
$packBlocks = [regex]::Split($packsCatTxt, '(?m)^  - id:\s*') | Select-Object -Skip 1
$packPatterns = @()
$badPackDefaults = @()
foreach ($blk in $packBlocks) {
    $pidLine = ($blk -split "\r?\n")[0].Trim()
    $patM = [regex]::Match($blk, '(?m)^\s*packFilePattern:\s*"([^"]+)"')
    $defM = [regex]::Match($blk, '(?m)^\s*defaultPackFile:\s*"([^"]+)"')
    if ($patM.Success) {
        $pat = $patM.Groups[1].Value
        $packPatterns += $pat
        if ($defM.Success) {
            $def = $defM.Groups[1].Value
            $wc = New-Object System.Management.Automation.WildcardPattern($pat, [System.Management.Automation.WildcardOptions]::IgnoreCase)
            if (-not $wc.IsMatch($def)) { $badPackDefaults += "${pidLine}:$def!~$pat" }
        }
    }
}
Assert-True ($packPatterns.Count -gt 0 -and $badPackDefaults.Count -eq 0) 'All catalog defaultPackFile values match packFilePattern' ($badPackDefaults -join ', ')
if (Test-Path -LiteralPath $packsDir) {
    $localPacks = @(Get-ChildItem -LiteralPath $packsDir -Filter '*.7z' -File)
    $unmatchedPacks = @()
    foreach ($lp in $localPacks) {
        $matched = ($lp.Name -like 'Custom_*_Pack.7z')
        foreach ($pat in $packPatterns) {
            $wc = New-Object System.Management.Automation.WildcardPattern($pat, [System.Management.Automation.WildcardOptions]::IgnoreCase)
            if ($wc.IsMatch($lp.Name)) { $matched = $true; break }
        }
        if (-not $matched) { $unmatchedPacks += $lp.Name }
    }
    Assert-True ($unmatchedPacks.Count -eq 0) "All $($localPacks.Count) local core packs match packFilePattern" ($unmatchedPacks -join ', ')
}
$legacyDir = Join-Path $RepoRoot 'assets\toolbox-legacy'
if (Test-Path -LiteralPath $legacyDir) {
    $banned = @('gugugu.7z', 'OneDriveSetup.exe', 'AnyDesk.exe', 'winmaster.exe', 'openIe.vbs', 'Hrsword', 'WDControl.exe', 'WUControl.exe', 'WPD', 'WUMT', 'EnableTelemetry.exe')
    $leaked = @($banned | Where-Object { Test-Path -LiteralPath (Join-Path $legacyDir $_) })
    Assert-True ($leaked.Count -eq 0) 'No banned items in assets/toolbox-legacy/' ($leaked -join ', ')
}
$calcPack = Join-Path $packsDir 'Win32Calc_X64_Pack.7z'
if ((Test-Path -LiteralPath $calcPack) -and $7z) {
    $calcList = (& $7z l $calcPack) -join "`n"
    Assert-True ($calcList -notmatch '\.vbs\b') 'Win32Calc_X64_Pack.7z contains zero .vbs files'
    Assert-True ($calcList -match 'Create-Win32CalcShortcut\.cmd') 'Win32Calc_X64_Pack.7z contains Create-Win32CalcShortcut.cmd'
}
$tbPack = Join-Path $packsDir 'WindsysTool_Custom_X64_Pack.7z'
if ((Test-Path -LiteralPath $tbPack) -and $7z) {
    $tbRawList = & $7z l -ba $tbPack
    $tbPaths = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($ln in $tbRawList) { if ($ln.Length -gt 53) { [void]$tbPaths.Add($ln.Substring(53).Trim()) } }
    $tbTmp = Join-Path $env:TEMP "ws_tb_lnk_$PID"
    if (Test-Path -LiteralPath $tbTmp) { Remove-Item -LiteralPath $tbTmp -Recurse -Force }
    New-Item -ItemType Directory -Path $tbTmp -Force | Out-Null
    $wshObj = New-Object -ComObject WScript.Shell
    try {
        & $7z x -y "-o$tbTmp" $tbPack 'ProgramData\Microsoft\Windows\Start Menu\Programs\*' 2>$null | Out-Null
        $lnks = @(Get-ChildItem -LiteralPath $tbTmp -Recurse -Filter '*.lnk' -File)
        $badLnks = @()
        $lnkRefs = New-Object 'System.Collections.Generic.List[string]'
        foreach ($lk in $lnks) {
            $sc = $wshObj.CreateShortcut($lk.FullName)
            $tp = [string]$sc.TargetPath
            $arg = [string]$sc.Arguments
            $lnkRefs.Add("$tp $arg")
            $rel = $null
            if ($tp -like 'C:\Program Files\*') { $rel = $tp.Substring(3) }
            elseif ($arg -match '"C:\\([^"]+)"') { $rel = $Matches[1] }
            $ok = ($null -eq $rel) -or $tbPaths.Contains($rel)
            $execOk = ($tp -eq 'C:\Program Files\WindsysTool') -or ($tp -match '\.(exe|bat|cmd)$')
            if (-not $ok -or -not $execOk) { $badLnks += "$($lk.BaseName)->$tp" }
        }
        Assert-True ($lnks.Count -gt 0 -and $badLnks.Count -eq 0) "All $($lnks.Count) toolbox .lnk shortcuts resolve to valid executables" ($badLnks -join ', ')
        $joinedRefs = $lnkRefs -join "`n"
        Assert-True ($joinedRefs -match 'MemReduct\\64\\memreduct\.exe') 'Toolbox shortcut targets MemReduct\64\memreduct.exe'
        Assert-True ($joinedRefs -match 'ContextMenuManager\.NET\.4\.0\.exe') 'Toolbox shortcut targets ContextMenuManager.NET.4.0.exe'
    } finally {
        [System.Runtime.InteropServices.Marshal]::ReleaseComObject($wshObj) | Out-Null
        Remove-Item -LiteralPath $tbTmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# 7. Build.ps1 -DryRun E2E Tests for pro-standard & pro-ltsc-like
Write-Host "`n[7] Build.ps1 -DryRun End-to-End Artifact Tests" -ForegroundColor Yellow
foreach ($prof in @('pro-standard', 'pro-ltsc-like')) {
    & (Join-Path $RepoRoot 'Build.ps1') -Profile $prof -DryRun | Out-Null
    $stage = Join-Path $RepoRoot "work\dryrun_$prof"
    Assert-True (Test-Path -LiteralPath $stage) "DryRun stage dir created: $prof"

    $xmlPath = Join-Path $stage 'volumes\Admin\Windows\Panther\unattend.xml'
    $xmlOk = $false
    try { [void]([xml]([System.IO.File]::ReadAllText($xmlPath, [System.Text.Encoding]::UTF8))); $xmlOk = $true } catch { }
    Assert-True $xmlOk "$prof/Admin unattend.xml valid XML"
    Assert-True (-not (Test-HasUtf8Bom -Path $xmlPath)) "$prof/Admin unattend.xml is UTF-8 NoBOM"

    $packCfgPath = Join-Path $stage 'common\Windsys_Setup\WTDR\WTDR.Pack\Pack_Config.ini'
    Assert-True (Test-ValidGbk -Path $packCfgPath) "$prof Pack_Config.ini is valid GBK"
    $packCfgText = [System.Text.Encoding]::GetEncoding(936).GetString([System.IO.File]::ReadAllBytes($packCfgPath))
    Assert-True ($packCfgText -match '/ai9 /gm2' -and $packCfgText -notmatch '/aiR\b') "$prof VC++ uses /ai9 /gm2 (NOT /aiR)"

    $wtdrCfgPath = Join-Path $stage 'volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini'
    $wtdrCfgText = [System.IO.File]::ReadAllText($wtdrCfgPath, [System.Text.Encoding]::UTF8)
    Assert-True ($wtdrCfgText -notmatch '(?i)R\|powershell\.exe\|' -and $wtdrCfgText -match '(?i)R\|%SystemDrive%\\Windows\\System32\\WindowsPowerShell\\v1\.0\\powershell\.exe\|') "$prof WTDR_Config.ini uses full powershell.exe path"
    Assert-True ($wtdrCfgText -match '(?s)\[FirstLogon\].*?-Phase FirstLogon.*?\[FirstDesktop\]') "$prof WTDR_Config.ini [FirstLogon] runs -Phase FirstLogon"
    Assert-True ($wtdrCfgText -notmatch '(?i)tis\.exe' -and $wtdrCfgText -notmatch '(?i)RunDll32\.exe' -and $wtdrCfgText -notmatch '(?i)-Phase\s+PreTis') "$prof WTDR_Config.ini removes tis.exe, RunDll32.exe, and PreTis"
    Assert-True ($wtdrCfgText -match '(?s)\[Deploying\]\r?\n\[DeployOK\]\r?\nTask1=.*?Apply-DeployOpt\.ps1') "$prof WTDR_Config.ini [Deploying] is empty and [DeployOK] runs Apply-DeployOpt.ps1"
    Assert-True ($wtdrCfgText -match '(?s)\[FirstDesktop\]\r?\nTask1=C\|taskkill /f /im msedge\.exe\r?\nTask2=.*?Apply-DesktopOpt\.ps1"\|\d\r?\n\[OOBE_BG\]') "$prof WTDR_Config.ini [FirstDesktop] runs taskkill -> Apply-DesktopOpt.ps1 only"
    Assert-True ($wtdrCfgText -match '(?s)\[OSUpdate\].*?U_Task1=.*?Apply-DeployOpt\.ps1.*?UpdateDeskRun=1\r?\nD_Task1=.*?Apply-DesktopOpt\.ps1"\|\d\r?\nPack=1') "$prof WTDR_Config.ini [OSUpdate] runs native U_Task1 & D_Task1 only"

    $wtdrSysOptText = [System.IO.File]::ReadAllText((Join-Path $stage 'common\Windsys_Setup\WTDR\WTDR_SysOpt.ini'), [System.Text.Encoding]::UTF8)
    Assert-True ($wtdrSysOptText -match '(?m)^OffHiber=\r?$') "$prof WTDR_SysOpt.ini leaves OffHiber empty (owned by Apply-DeployOpt.ps1)"
    Assert-True ($wtdrSysOptText -match '(?m)^DisableWD=\r?$') "$prof WTDR_SysOpt.ini leaves DisableWD empty (Defender untouched)"
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $stage 'common\Windsys_Setup\tis'))) "$prof DryRun does not emit Windsys_Setup\tis"

    $moJson = [System.IO.File]::ReadAllText((Join-Path $stage 'common\Windsys_Setup\ModernOpt\config.json'), [System.Text.Encoding]::UTF8) | ConvertFrom-Json
    Assert-True ($moJson.meta.version -notmatch '\$\{date\(') "$prof ModernOpt meta.version expanded"
    Assert-True ($moJson.eeaRegion.mode -eq 'off' -and $moJson.eeaRegion.geoId -eq 68) "$prof ModernOpt eeaRegion defaults to mode=off & geoId=68 (IE)"
    Assert-True ($null -eq $moJson.tweaks.PSObject.Properties['defender'] -and $moJson.tweaks.firewall -eq 'disabled_profiles' -and $moJson.features.builtinSudoMode -eq 'inline') "$prof ModernOpt removes defender & preserves core defaults"
    Assert-True (
        $null -ne $moJson.tweaks.PSObject.Properties['disableExecuteRiskWarn'] -and
        $null -ne $moJson.tweaks.PSObject.Properties['disableAutoRun'] -and
        $null -ne $moJson.tweaks.PSObject.Properties['disableHibernate'] -and
        $null -ne $moJson.tweaks.PSObject.Properties['disableOneDriveAutoInstall'] -and
        $null -ne $moJson.tweaks.PSObject.Properties['disableSearchBoxSuggestions'] -and
        $null -ne $moJson.tweaks.PSObject.Properties['newShortcutNoSuffix'] -and
        $null -ne $moJson.tweaks.PSObject.Properties['highQualityWallpaper'] -and
        $null -ne $moJson.tweaks.PSObject.Properties['numLockOnLogin']
    ) "$prof ModernOpt includes all 8 newly-routed tweak keys"
    Assert-True (
        $moJson.tweaks.taskbarCombine -eq 'default' -and
        $moJson.tweaks.enableTaskbarEndTask -eq $true -and
        $moJson.tweaks.disableAppAiFeatures -eq $false -and
        $moJson.tweaks.disablePhoneLinkInStart -eq $false -and
        $moJson.tweaks.disableSettingsHomeAndAds -eq $false -and
        $moJson.tweaks.disableGameDvr -eq $false -and
        $moJson.tweaks.disableFastStartup -eq $false -and
        $moJson.tweaks.disableModernStandbyNet -eq $false -and
        $moJson.tweaks.enableLongPaths -eq $true -and
        $moJson.tweaks.disableStickyKeys -eq $true -and
        $moJson.tweaks.disableMouseAcceleration -eq $false -and
        $moJson.tweaks.hideExplorerGallery -eq $false -and
        $moJson.tweaks.hideDuplicateRemovableDrives -eq $true -and
        $moJson.tweaks.enableClipboardHistory -eq $false -and
        $moJson.tweaks.disableDeliveryOptimization -eq $true -and
        $moJson.tweaks.excludeDriverUpdates -eq $false -and
        $null -eq $moJson.tweaks.PSObject.Properties['disableBackgroundApps']
    ) "$prof ModernOpt includes all 16 new tweak keys (and excludes disableBackgroundApps)"
    Assert-True (
        $moJson.tweaks.disableLockScreenWidgets -eq $true -and
        $moJson.tweaks.disableSearchHighlights -eq $true -and
        $moJson.tweaks.disableWindowsBackup -eq $false -and
        $moJson.tweaks.disableScoobe -eq $true -and
        $moJson.tweaks.disableStartAccountNotifications -eq $true -and
        $moJson.tweaks.hideExplorerCloudRecommendations -eq $true
    ) "$prof ModernOpt includes all 6 EEA-inspired global tweak keys"
    if ($prof -eq 'pro-ltsc-like') {
        Assert-True ($moJson.likeLtsc.pauseFeatureUpdates -eq $true) 'pro-ltsc-like has pauseFeatureUpdates=true'
    }
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $stage 'common\Windows\System32\Oobe\Info\Oobe.xml'))) "$prof baseline DryRun does not emit Oobe.xml"
}

# 7b. 30-country EEA GeoID SSOT, Common-OptLib.ps1 delegation & Tools+ manifest check
$eeaCommonTxt = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'deploy\Common-OptLib.ps1'), [System.Text.Encoding]::UTF8)
$eeaDeployTxt = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'deploy\Apply-DeployOpt.ps1'), [System.Text.Encoding]::UTF8)
$eeaDeskTxt   = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'deploy\Apply-DesktopOpt.ps1'), [System.Text.Encoding]::UTF8)
$eeaRustTxt    = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'crates\windsys-core\src\schema.rs'), [System.Text.Encoding]::UTF8)
$offlineRegTxt = (Get-ChildItem -LiteralPath (Join-Path $RepoRoot 'crates\windsys-core\src\offline_reg') -Filter '*.rs' -File | Sort-Object Name | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName, [System.Text.Encoding]::UTF8) }) -join "`n"
$eeaTsTxt     = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'apps\windsys-studio\src\lib\validation.ts'), [System.Text.Encoding]::UTF8)
foreach ($sample in @('AT', 'NL', 'SE', 'IS', 'LI', 'NO')) {
    Assert-True ($eeaCommonTxt -match "'$sample'\s*=" -and $eeaRustTxt -match """$sample""" -and $eeaTsTxt -match "code:\s*'$sample'") "EEA country $sample synced across Common-OptLib/schema/studio"
}
Assert-True ($eeaCommonTxt -match "'SE'\s*=\s*@\{\s*Id\s*=\s*221;\s*Nation\s*=\s*'221';\s*Name\s*=\s*'SE'\s*\}" -and $eeaRustTxt -match '\("SE",\s*221\)' -and $eeaTsTxt -match "code:\s*'SE',\s*geoId:\s*221") 'EEA Sweden GeoID is 221 across all 3 SSOT layers'
Assert-True (
    $eeaDeployTxt -match 'Common-OptLib\.ps1' -and $eeaDeployTxt -match 'Invoke-SmartPowerPlan' -and $eeaDeployTxt -match 'Invoke-EeaEdgeUninstall' -and
    $eeaDeskTxt -match 'Common-OptLib\.ps1' -and $eeaDeskTxt -match 'Invoke-SmartPowerPlan' -and $eeaDeskTxt -match 'Invoke-EeaEdgeUninstall' -and
    $eeaCommonTxt -match 'EdgeWebView2 integrity' -and $eeaCommonTxt -match 'msedgewebview2\.exe'
) 'Deploy/Desktop scripts delegate to Common-OptLib.ps1 with EdgeWebView2 verification'
$packTpTxt = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'scripts\Pack-WindsysToolsPlus.ps1'), [System.Text.Encoding]::UTF8)
$tpManifestOk = $false
if ($cliExe) {
    $tpRaw = & $cliExe --repo-root $RepoRoot tools-plus-manifest --json
    if ($LASTEXITCODE -eq 0) {
        $tpObj = ($tpRaw | Select-Object -Last 1) | ConvertFrom-Json
        $tpManifestOk = ($null -ne $tpObj.allPaths -and @($tpObj.trackedLegacyFiles).Count -ge 2)
    }
}
Assert-True ($tpManifestOk -and $packTpTxt -match 'tools-plus-manifest' -and $packTpTxt -notmatch 'toolbox-catalog\.yaml') 'Pack-WindsysToolsPlus.ps1 uses windsys-cli tools-plus-manifest SSOT'
Assert-True ($eeaDeployTxt -match 'Oobe\.xml' -and $eeaDeployTxt -match 'WFY_DEFUSER_GEO' -and $eeaDeployTxt -match 'NTUSER\.DAT') 'Apply-DeployOpt.ps1 writes Oobe.xml and re-syncs Default NTUSER.DAT pre-OOBE'
$tweaksStepTxt = (Get-ChildItem -LiteralPath (Join-Path $RepoRoot 'apps\windsys-studio\src\features\tweaks') -File | Where-Object { $_.Extension -in '.ts', '.tsx' } | Sort-Object Name | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName, [System.Text.Encoding]::UTF8) }) -join "`n"
Assert-True (
    $eeaDeployTxt -match 'DisableWidgetsOnLockScreen' -and
    $eeaDeployTxt -match 'EnableDynamicContentInWSB' -and
    $eeaDeployTxt -match 'EnableWindowsBackup' -and
    $eeaDeployTxt -match 'KFMBlockOptIn' -and
    $eeaDeskTxt -match 'IsDynamicSearchBoxEnabled' -and
    $eeaDeskTxt -match 'ScoobeSystemSettingEnabled' -and
    $eeaDeskTxt -match 'ShowCloudFilesInQuickAccess' -and
    $eeaDeskTxt -match 'ShowRecommendations' -and
    $eeaDeskTxt -match 'ShowSyncProviderNotifications' -and
    $eeaDeskTxt -match 'Start_AccountNotifications' -and
    $offlineRegTxt -match 'DisableWidgetsOnLockScreen' -and
    $offlineRegTxt -match 'EnableDynamicContentInWSB' -and
    $offlineRegTxt -match 'EnableWindowsBackup' -and
    $offlineRegTxt -match 'KFMBlockOptIn' -and
    $offlineRegTxt -match 'ScoobeSystemSettingEnabled' -and
    $offlineRegTxt -match 'ShowCloudFilesInQuickAccess' -and
    $offlineRegTxt -match 'Start_AccountNotifications'
) 'All 6 EEA-inspired global tweaks are wired across deploy/desktop/offline_reg'
Assert-True ($tweaksStepTxt -match 'EEA_AUTO_BENEFITS') 'TweaksStep.tsx includes EEA_AUTO_BENEFITS checklist'
$tweaksCatTxt = [System.IO.File]::ReadAllText((Join-Path $RepoRoot 'catalog\tweaks-catalog.yaml'), [System.Text.Encoding]::UTF8)
$tmplRustTxt = (Get-ChildItem -LiteralPath (Join-Path $RepoRoot 'crates\windsys-core\src\template') -Filter '*.rs' -File | Sort-Object Name | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName, [System.Text.Encoding]::UTF8) }) -join "`n"
$eeaLinkedOk = $true
foreach ($lid in @('disableLockScreenWidgets', 'disableSearchHighlights', 'disableWindowsBackup', 'disableScoobe', 'disableStartAccountNotifications', 'hideExplorerCloudRecommendations')) {
    if ($tweaksCatTxt -notmatch "(?s)-\s+id:\s+$lid\r?\n\s+group:\s+eea_benefits\b") {
        $eeaLinkedOk = $false
    }
}
Assert-True $eeaLinkedOk 'All 6 EEA-related tweaks belong to group eea_benefits in catalog'
Assert-True ($eeaRustTxt -match 'EEA_LINKED_TWEAK_IDS' -and $eeaTsTxt -match 'EEA_LINKED_TWEAK_IDS' -and $tweaksStepTxt -match 'eea_benefits') 'EEA_LINKED_TWEAK_IDS and eea_benefits wired across Rust and Studio'

# Phase 3 M2/M3 native primary path & TIS retirement regression checks
$m1CommonTxt = Get-Content -LiteralPath (Join-Path $RepoRoot 'deploy\Common-OptLib.ps1') -Raw -Encoding UTF8
$m1DeployTxt = Get-Content -LiteralPath (Join-Path $RepoRoot 'deploy\Apply-DeployOpt.ps1') -Raw -Encoding UTF8
$m1DeskTxt   = Get-Content -LiteralPath (Join-Path $RepoRoot 'deploy\Apply-DesktopOpt.ps1') -Raw -Encoding UTF8
$m1CatTxt    = Get-Content -LiteralPath (Join-Path $RepoRoot 'catalog\tweaks-catalog.yaml') -Raw -Encoding UTF8
$pipelineTxt = Get-Content -LiteralPath (Join-Path $RepoRoot 'crates\windsys-core\src\wim_engine\pipeline.rs') -Raw -Encoding UTF8
$depPolTxt   = Get-Content -LiteralPath (Join-Path $RepoRoot 'crates\windsys-deploy\src\policy.rs') -Raw -Encoding UTF8
$depMainTxt  = Get-Content -LiteralPath (Join-Path $RepoRoot 'crates\windsys-deploy\src\main.rs') -Raw -Encoding UTF8
Assert-True ($m1CommonTxt -match '\[AllowEmptyString\(\)\]' -and $m1CommonTxt -match 'function Ensure-BlankShortcutIcon') 'Common-OptLib.ps1 supports empty REG_SZ and Ensure-BlankShortcutIcon'
Assert-True ($m1DeployTxt -match 'Shell Extensions\\Blocked' -and $m1DeployTxt -match 'HideRecentlyAddedApps' -and $m1DeployTxt -match 'AllowDevelopmentWithoutDevLicense' -and $m1DeployTxt -match 'DontOfferThroughWUAU' -and $m1DeployTxt -match 'elseif \(\$cfg\.tweaks\.runOOSU10\)') 'Apply-DeployOpt.ps1 covers native TIS rules and OOSU10 restore branches'
Assert-True ($m1DeskTxt -match 'ShowRecent' -and $m1DeskTxt -match 'ShowFrequent' -and $m1DeskTxt -match 'LaunchTo' -and $m1DeskTxt -match 'Default Mode' -and $m1DeskTxt -match 'ShowStatus' -and $m1DeskTxt -match 'elseif \(\$cfg\.tweaks\.runOOSU10\)' -and $m1DeskTxt -match 'function Invoke-DesktopOOSU10') 'Apply-DesktopOpt.ps1 covers native TIS rules, OOSU10 restore branches, and Invoke-DesktopOOSU10'
Assert-True ($m1CatTxt -notmatch '(?m)^\s*target:\s*tis\s*$' -and $m1CatTxt -notmatch '(?m)^\s*layers:\s*\[[^\]]*\btis\b[^\]]*\]' -and $m1CatTxt -notmatch '(?m)^\s*tisKey:\s*' -and $m1CatTxt -match '(?m)^\s*legacyTisKey:\s*') 'tweaks-catalog.yaml retired target/layers/tisKey while keeping legacyTisKey (M3)'
Assert-True ($pipelineTxt -notmatch 'Windsys_Setup\\tis') 'wim_engine pipeline does not inject Windsys_Setup\tis'
Assert-True ($depPolTxt -notmatch 'tis\.exe' -and $depMainTxt -notmatch 'tis\.exe') 'windsys-deploy removed legacy tis.exe process guard (M3)'
if ($cliExe) {
    $tmpTisIni = Join-Path $env:TEMP "ws_tis_smoke_$PID.ini"
    try {
        [System.IO.File]::WriteAllText($tmpTisIni, "[Optimize/DeleteScheduledDefrag]`r`napply=1`r`n[IE/SetStartPageBlank]`r`napply=1`r`n[Shell/Explorer/DismPP_OpenExplorerShowThisPC]`r`napply=1`r`n", [System.Text.Encoding]::UTF8)
        $tisRepRaw = & $cliExe --repo-root $RepoRoot import tis-ini --source $tmpTisIni --json
        $tisRep = ($tisRepRaw | Select-Object -Last 1) | ConvertFrom-Json
        $blkDefrag = @($tisRep.blocked | Where-Object { $_.tisKey -eq 'Optimize/DeleteScheduledDefrag' -and $_.category -eq 'unsafe' })
        $blkIe = @($tisRep.blocked | Where-Object { $_.tisKey -eq 'IE/SetStartPageBlank' -and $_.category -eq 'obsolete' })
        Assert-True ($blkDefrag.Count -eq 1 -and $blkIe.Count -eq 1 -and $tisRep.profilePatch.securityAndTweaks.openExplorerThisPC -eq $true) 'windsys-cli import tis-ini blocks unsafe/obsolete rules and maps safe keys'
    } finally {
        Remove-Item -LiteralPath $tmpTisIni -Force -ErrorAction SilentlyContinue
    }
}

# 8. Rust CLI WTDR.Pack / script import integration tests
Write-Host "`n[8] CLI WTDR.Pack & Script Import Integration Tests" -ForegroundColor Yellow
if ($cliExe -and $7z) {
    $impTmp = Join-Path $RepoRoot "work\_ws_cli_imp_$PID"
    $impWs = Join-Path $impTmp 'ws'
    $packId = "wfytestpack$PID"
    $cmdId = "wfytestcmd$PID"
    try {
        if (Test-Path -LiteralPath $impTmp) { Remove-Item -LiteralPath $impTmp -Recurse -Force }
        New-Item -ItemType Directory -Path (Join-Path $impWs 'catalog') -Force | Out-Null
        New-Item -ItemType Directory -Path (Join-Path $impWs 'assets\packs') -Force | Out-Null
        New-Item -ItemType Directory -Path (Join-Path $impWs 'assets\toolbox-custom') -Force | Out-Null
        New-Item -ItemType Directory -Path (Join-Path $impWs 'profiles') -Force | Out-Null
        Copy-Item -Path (Join-Path $RepoRoot 'catalog\*.yaml') -Destination (Join-Path $impWs 'catalog') -Force
        $szDir8 = Join-Path $impWs 'tools\7zip'
        New-Item -ItemType Directory -Path $szDir8 -Force | Out-Null
        $szParent8 = Split-Path -Parent $7z
        Copy-Item -LiteralPath $7z -Destination (Join-Path $szDir8 '7z.exe') -Force
        $szDll8 = Join-Path $szParent8 '7z.dll'
        if (Test-Path -LiteralPath $szDll8) { Copy-Item -LiteralPath $szDll8 -Destination (Join-Path $szDir8 '7z.dll') -Force }

        $stagePack = Join-Path $impTmp 'stage\@@Pack@@'
        New-Item -ItemType Directory -Path $stagePack -Force | Out-Null
        $gbk = [System.Text.Encoding]::GetEncoding(936)
        $iniBytes = $gbk.GetBytes("[Pack]`r`nConfigVer=2`r`nTitle=TestWTDRPack`r`nSys=Win11`r`nArch=X64`r`nApply_Path=`r`nRunTiming=2`r`n[Pack.Before]`r`n[Pack.After]`r`nTask1=R|demo.exe|/S|1`r`n")
        [System.IO.File]::WriteAllBytes((Join-Path $stagePack 'Config.ini'), $iniBytes)
        $samplePack = Join-Path $impTmp 'WfySmokeTest.Pack'
        Push-Location -LiteralPath (Join-Path $impTmp 'stage')
        & $7z a -t7z -mx=5 -y $samplePack '*' | Out-Null
        Pop-Location

        $inspPackRaw = & $cliExe --repo-root $impWs import inspect --source $samplePack --json
        $inspPack = ($inspPackRaw | Select-Object -Last 1) | ConvertFrom-Json
        Assert-True ($inspPack.IsWtdrPack -eq $true -and $inspPack.SuggestedMode -eq 'import_wtdr_pack') 'CLI detects .Pack archive as WTDR.Pack'

        & $cliExe --repo-root $impWs import add --source $samplePack --mode import_wtdr_pack --name 'WfySmokePack' --id $packId --run-timing pack_default --json | Out-Null
        Assert-True ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath (Join-Path $impWs 'assets\packs\WfySmokeTest.Pack'))) 'CLI imports .Pack preserving extension'

        & $cliExe --repo-root $impWs import remove --id $packId --kind pack --json | Out-Null
        Assert-True ($LASTEXITCODE -eq 0 -and -not (Test-Path -LiteralPath (Join-Path $impWs 'assets\packs\WfySmokeTest.Pack'))) 'CLI removes real .Pack filename from assets/packs'

        $sampleCmd = Join-Path $impTmp 'install.cmd'
        [System.IO.File]::WriteAllText($sampleCmd, "@echo off`r`necho TEST_MARKER`r`n", [System.Text.Encoding]::ASCII)
        $inspCmdRaw = & $cliExe --repo-root $impWs import inspect --source $sampleCmd --json
        $inspCmd = ($inspCmdRaw | Select-Object -Last 1) | ConvertFrom-Json
        Assert-True ($inspCmd.Kind -eq 'script_cmd' -and $inspCmd.SuggestedMode -eq 'silent_install') 'CLI inspects .cmd script for WTDR.Pack wrapping'

        $addCmdRaw = & $cliExe --repo-root $impWs import add --source $sampleCmd --mode silent_install --name 'WfySmokeCmd' --id $cmdId --run-timing deploy --hide-window true --no-wait false --json
        $addCmd = ($addCmdRaw | Select-Object -Last 1) | ConvertFrom-Json
        $cmdPackPath = Join-Path $impWs "assets\packs\$($addCmd.File)"
        Assert-True (Test-Path -LiteralPath $cmdPackPath) 'CLI wraps install.cmd into custom WTDR.Pack'
        $cmdEntries = (& $7z l -ba $cmdPackPath) -join "`n"
        Assert-True ($cmdEntries -match '_wfy_run\.cmd' -and $cmdEntries -match 'install\.cmd') 'Custom script pack preserves install.cmd alongside _wfy_run.cmd'

        & $cliExe --repo-root $impWs import remove --id $cmdId --kind pack --json | Out-Null
        Assert-True ($LASTEXITCODE -eq 0 -and -not (Test-Path -LiteralPath $cmdPackPath)) 'CLI removes custom script pack cleanly'

        $sampleVbs = Join-Path $impTmp 'blocked.vbs'
        [System.IO.File]::WriteAllText($sampleVbs, 'MsgBox 1', [System.Text.Encoding]::ASCII)
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            & $cliExe --repo-root $impWs import inspect --source $sampleVbs --json 2>&1 | Out-Null
            $vbsExit = $LASTEXITCODE
        } finally {
            $ErrorActionPreference = $prevEap
        }
        Assert-True ($vbsExit -ne 0) 'CLI rejects direct .vbs script import'
    } finally {
        $prevEapFinally = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            if ((Get-Location).Path -like "$impTmp*") { Pop-Location -ErrorAction SilentlyContinue }
            Remove-Item -LiteralPath $impTmp -Recurse -Force -ErrorAction SilentlyContinue
        } finally {
            $ErrorActionPreference = $prevEapFinally
        }
    }
}

# 9. Rust unit test suites
Write-Host "`n[9] Rust Workspace & Studio Unit Tests" -ForegroundColor Yellow
if ($SkipCargoTests) {
    Write-Host '  [SKIP] Rust cargo unit tests skipped via -SkipCargoTests (verified in dedicated CI job)' -ForegroundColor DarkGray
} else {
    $cargoCmd = Get-Command 'cargo.exe' -ErrorAction SilentlyContinue
    $cargoExe = if ($cargoCmd) { $cargoCmd.Source } else { '' }
    if ([string]::IsNullOrWhiteSpace($cargoExe)) {
        $candCargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
        if (Test-Path -LiteralPath $candCargo -PathType Leaf) { $cargoExe = $candCargo }
    }
    if (-not [string]::IsNullOrWhiteSpace($cargoExe)) {
        $prevPath = $env:PATH
        $prevEap = $ErrorActionPreference
        $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:LOCALAPPDATA\Programs\mingw64\bin;$env:LOCALAPPDATA\mingw64\bin;$env:PATH"
        $ErrorActionPreference = 'Continue'
        try {
            Push-Location -LiteralPath $RepoRoot
            & $cargoExe test --workspace --quiet 2>&1 | Out-Null
            $wsOk = ($LASTEXITCODE -eq 0)
            Pop-Location
            Assert-True $wsOk 'cargo test --workspace passes'

            Push-Location -LiteralPath (Join-Path $RepoRoot 'apps\windsys-studio\src-tauri')
            & $cargoExe test --lib --no-default-features --quiet 2>&1 | Out-Null
            $stOk = ($LASTEXITCODE -eq 0)
            Pop-Location
            Assert-True $stOk 'Studio cargo test --lib --no-default-features passes'
        } finally {
            $ErrorActionPreference = $prevEap
            $env:PATH = $prevPath
        }
    }
}
if ($SkipNodeTests) {
    Write-Host '  [SKIP] Node TypeScript unit tests skipped via -SkipNodeTests (verified in dedicated CI job)' -ForegroundColor DarkGray
} else {
    $nodeCmd = Get-Command 'node.exe' -ErrorAction SilentlyContinue
    $npmCmd = Get-Command 'npm.cmd' -ErrorAction SilentlyContinue
    if ($nodeCmd -and $npmCmd) {
        $nodeMajor = 0
        try {
            $nv = (& $nodeCmd.Source -v).Trim().TrimStart('v')
            $nodeMajor = [int](($nv -split '\.')[0])
        } catch { }
        if ($nodeMajor -ge 22) {
            $prevEapNode = $ErrorActionPreference
            $ErrorActionPreference = 'Continue'
            try {
                Push-Location -LiteralPath (Join-Path $RepoRoot 'apps\windsys-studio')
                & $npmCmd.Source test 2>&1 | Out-Null
                $tsOk = ($LASTEXITCODE -eq 0)
                Pop-Location
                Assert-True $tsOk 'Studio npm test (Node 22 TypeScript unit tests) passes'
            } finally {
                $ErrorActionPreference = $prevEapNode
            }
        }
    }
}

} else {
    Write-Host "`n[4]-[9] Runtime, Integration, DryRun & Unit Suites [SKIP via -HygieneOnly]" -ForegroundColor DarkGray
}

# 10. Subproject structure check
Write-Host "`n[10] Nested Subproject Artifacts Check" -ForegroundColor Yellow
Assert-True (Test-Path -LiteralPath (Join-Path $RepoRoot 'Cargo.toml')) 'Root Cargo.toml present'
Assert-True (Test-Path -LiteralPath (Join-Path $RepoRoot 'crates/windsys-core/Cargo.toml')) 'crates/windsys-core/Cargo.toml present'
Assert-True (Test-Path -LiteralPath (Join-Path $RepoRoot 'crates/windsys-cli/Cargo.toml')) 'crates/windsys-cli/Cargo.toml present'
Assert-True (Test-Path -LiteralPath (Join-Path $RepoRoot 'apps/windsys-studio/package.json')) 'apps/windsys-studio/package.json present'
Assert-True (Test-Path -LiteralPath (Join-Path $RepoRoot 'apps/wshub/src-tauri/Cargo.toml')) 'apps/wshub/src-tauri/Cargo.toml present'
$verScript = Join-Path $RepoRoot 'scripts/Set-AppVersion.ps1'
Assert-True (Test-Path -LiteralPath $verScript -PathType Leaf) 'scripts/Set-AppVersion.ps1 present'
if (Test-Path -LiteralPath $verScript -PathType Leaf) {
    $prevEapVer = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $verOut = (& $verScript -Check 2>&1 | Out-String).Trim()
        Assert-True ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($verOut)) 'Studio / CLI / Core SemVer manifests stay in sync' $verOut
    } finally {
        $ErrorActionPreference = $prevEapVer
    }
}

Write-Host "`n==========================================================" -ForegroundColor Cyan
Write-Host ("  TEST RESULT: {0} passed, {1} failed" -f $script:Passed, $script:Failed) -ForegroundColor $(if ($script:Failed -eq 0) { 'Green' } else { 'Red' })
Write-Host "==========================================================" -ForegroundColor Cyan
if ($script:Failed -gt 0) { exit 1 }
exit 0
