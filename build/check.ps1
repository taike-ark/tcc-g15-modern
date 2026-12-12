# 静态检查:把「肉眼走查」换成脚本(验收矩阵 A6 / A8 的一部分)。
# 用法:build\check.ps1
# 返回码:0 = 全部通过;1 = 有失败项。
param(
    [switch]$Quiet
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$uiRoot = Join-Path $root 'src\TccG15.Ui'
$failures = New-Object System.Collections.Generic.List[string]

function Write-Check([string]$name, [bool]$ok, [string]$detail = '') {
    if ($ok) {
        if (-not $Quiet) { Write-Host ("  PASS  " + $name) }
    } else {
        $script:failures.Add($name + $(if ($detail) { " -> $detail" } else { '' }))
        Write-Host ("  FAIL  " + $name + $(if ($detail) { " -> $detail" } else { '' }))
    }
}

function Read-TextFile([string]$path) {
    return [IO.File]::ReadAllText($path, [Text.Encoding]::UTF8)
}

Write-Host '== 静态检查 =='

# ── A6:两套主题的键必须完全一致(否则切换时会漏颜色) ──────────────
$darkPath = Join-Path $uiRoot 'Themes\Dark.xaml'
$lightPath = Join-Path $uiRoot 'Themes\Light.xaml'
$keyPattern = 'x:Key="([^"]+)"'
$darkKeys = [regex]::Matches((Read-TextFile $darkPath), $keyPattern) | ForEach-Object { $_.Groups[1].Value }
$lightKeys = [regex]::Matches((Read-TextFile $lightPath), $keyPattern) | ForEach-Object { $_.Groups[1].Value }
$missingInLight = @($darkKeys | Where-Object { $lightKeys -notcontains $_ })
$missingInDark = @($lightKeys | Where-Object { $darkKeys -notcontains $_ })
Write-Check 'A6 主题键一致(Dark → Light)' ($missingInLight.Count -eq 0) ($missingInLight -join ', ')
Write-Check 'A6 主题键一致(Light → Dark)' ($missingInDark.Count -eq 0) ($missingInDark -join ', ')

# ── A8:XAML 里不允许出现颜色字面量(颜色只能来自主题字典) ──────────
$colorLiteral = '(?i)(Background|Foreground|BorderBrush|Fill|Stroke|Shadow)=\s*"(#[0-9A-F]{3,8}|Red|Green|Blue|White|Black|Gray|Yellow|Orange|Lime|Gold|Tomato|Crimson)"'
$xamlFiles = Get-ChildItem $uiRoot -Recurse -Filter *.xaml | Where-Object {
    $_.Name -ne 'Dark.xaml' -and $_.Name -ne 'Light.xaml'
}
$violations = @()
foreach ($file in $xamlFiles) {
    $text = Read-TextFile $file.FullName
    $lineNumber = 0
    foreach ($line in $text -split "`r?`n") {
        $lineNumber++
        if ($line -match $colorLiteral) {
            $violations += ("{0}:{1}" -f $file.Name, $lineNumber)
        }
    }
}
Write-Check 'A8 无内联颜色(XAML)' ($violations.Count -eq 0) ($violations -join ', ')

# ── 视图必须有 code-behind(否则 DataTemplate 实例化时缺无参构造,页面静默空白) ──
$missingCodeBehind = @()
foreach ($file in Get-ChildItem $uiRoot -Recurse -Filter *.xaml) {
    $text = Read-TextFile $file.FullName
    if ($text -notmatch 'x:Class="([^"]+)"') { continue }
    if ($file.Name -in @('Dark.xaml', 'Light.xaml', 'Metrics.xaml', 'Common.xaml', 'SharedResources.xaml')) { continue }
    $codeBehind = $file.FullName + '.cs'
    if (-not (Test-Path $codeBehind)) {
        $missingCodeBehind += $file.Name
    }
}
Write-Check '视图 XAML 均有 code-behind' ($missingCodeBehind.Count -eq 0) ($missingCodeBehind -join ', ')

# ── Core 不依赖 UI / WMI / 文件系统(分层铁律) ─────────────────────
$corePath = Join-Path $root 'src\TccG15.Core'
$coreBadUsings = @()
foreach ($file in Get-ChildItem $corePath -Recurse -Filter *.cs) {
    $text = Read-TextFile $file.FullName
    foreach ($pattern in @('using System.Windows', 'using System.Management', 'using Microsoft.Win32', 'using TccG15.Ui', 'using TccG15.App', 'using TccG15.Hardware')) {
        if ($text.Contains($pattern)) {
            $coreBadUsings += ($file.Name + ':' + $pattern)
        }
    }
}
Write-Check '分层:Core 不引用 UI/WMI/注册表' ($coreBadUsings.Count -eq 0) ($coreBadUsings -join ', ')

# ── 版本单一来源:AppHost 不得自带 <Version> ─────────────────────
$appHostProj = Join-Path $root 'src\TccG15.AppHost\TccG15.AppHost.csproj'
$propsPath = Join-Path $root 'Directory.Build.props'
$propsText = Read-TextFile $propsPath
$hasCentralVersion = $propsText -match '<Version>[^<]+</Version>'
$appHostText = Read-TextFile $appHostProj
$appHostHasVersion = $appHostText -match '<Version>'
Write-Check '版本单一来源(props 有版本,AppHost 不覆盖)' ($hasCentralVersion -and -not $appHostHasVersion) 'AppHost 不应写 <Version>,统一放 Directory.Build.props'

# ── 安装脚本的版本回退必须与 props 一致(实际构建会用 /DMyAppVersion 覆盖) ──
$propsVersion = [regex]::Match($propsText, '<Version>([^<]+)</Version>').Groups[1].Value.Trim()
$issText = Read-TextFile (Join-Path $root 'installer\tcc-g15-modern.iss')
$issVersion = [regex]::Match($issText, '#define\s+MyAppVersion\s+"([^"]+)"').Groups[1].Value.Trim()
Write-Check '版本:props 与 iss 回退一致' ($propsVersion -ne '' -and $propsVersion -eq $issVersion) ("props=$propsVersion iss=$issVersion")

# ── 工程依赖矩阵(编译期约束,不靠 using 字符串) ─────────────
function Get-ProjectReferences([string]$projectPath) {
    $text = Read-TextFile $projectPath
    return [regex]::Matches($text, '<ProjectReference\s+Include="([^"]+)"') | ForEach-Object { $_.Groups[1].Value }
}
$coreProj = Join-Path $root 'src\TccG15.Core\TccG15.Core.csproj'
$uiProj = Join-Path $root 'src\TccG15.Ui\TccG15.Ui.csproj'
$appProj = Join-Path $root 'src\TccG15.App\TccG15.App.csproj'
$coreRefs = @(Get-ProjectReferences $coreProj)
$uiRefs = @(Get-ProjectReferences $uiProj)
$appRefs = @(Get-ProjectReferences $appProj)
$coreText = Read-TextFile $coreProj
$matrixOk =
    ($coreRefs.Count -eq 0) -and
    ($coreText -notmatch '<UseWPF>|<UseWindowsForms>') -and
    ($uiRefs.Count -eq 1 -and $uiRefs[0] -match 'TccG15\.Core') -and
    ($appRefs.Count -ge 1 -and (@($appRefs | Where-Object { $_ -notmatch 'TccG15\.(Core|Hardware)' }).Count -eq 0))
Write-Check '工程依赖矩阵(Core 零引用/UI 仅 Core/App 仅 Core)' $matrixOk ("coreRefs=$($coreRefs.Count) uiRefs=$($uiRefs.Count) appRefs=$($appRefs.Count)")

# ── IShellHost 契约:真实实现与设计时伪实现都必须覆盖全部成员 ──
$ifacePath = Join-Path $root 'src\TccG15.Ui\IShellHost.cs'
$ifaceText = Read-TextFile $ifacePath
$memberNames = [regex]::Matches($ifaceText,
    '(?m)^\s{4}(?:void|bool|string\?|string|int|AppSettings|DiagnosticsModel|ShellViewModel)\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:\(|\{)') |
    ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique
$hostFiles = @(Get-ChildItem (Join-Path $root 'src\TccG15.AppHost') -Filter 'HostRuntime*.cs')
$hostText = ($hostFiles | ForEach-Object { Read-TextFile $_.FullName }) -join "`n"
$designText = Read-TextFile (Join-Path $root 'src\TccG15.Ui\DesignData.cs')
$missingMembers = @()
foreach ($name in $memberNames) {
    if ($hostText -notmatch ('\b' + [regex]::Escape($name) + '\b')) { $missingMembers += ('HostRuntime.' + $name) }
    if ($designText -notmatch ('\b' + [regex]::Escape($name) + '\b')) { $missingMembers += ('DesignData.' + $name) }
}
Write-Check 'IShellHost 契约(真实+设计时实现)' ($memberNames.Count -gt 10 -and $missingMembers.Count -eq 0) ($missingMembers -join ', ')

# ── 采样路径禁止分配:Session/History 关键文件里不能出现 new List/LINQ ──
$samplingFiles = @(
    (Join-Path $root 'src\TccG15.Core\Session\ThermalSession.cs'),
    (Join-Path $root 'src\TccG15.Core\Session\FanSpeedWriter.cs')
)
$allocHits = @()
foreach ($file in $samplingFiles) {
    if (-not (Test-Path $file)) { continue }
    $text = Read-TextFile $file
    if ($text -match 'new List<|\.ToList\(\)|\.Select\(|\.Where\(') {
        $allocHits += (Split-Path -Leaf $file)
    }
}
Write-Check '采样路径无 LINQ/List 分配' ($allocHits.Count -eq 0) ($allocHits -join ', ')

Write-Host ''
if ($failures.Count -gt 0) {
    Write-Host ("静态检查失败:{0} 项" -f $failures.Count)
    exit 1
}

Write-Host '静态检查通过。'
exit 0
