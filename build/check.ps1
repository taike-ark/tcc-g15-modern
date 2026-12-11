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
