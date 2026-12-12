<#
.SYNOPSIS
    用 Inno Setup 编译安装包(需要先运行 build\publish.ps1)。

.EXAMPLE
    .\build\setup.ps1
    .\build\setup.ps1 -Iscc "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
#>
param(
    [string]$Iscc = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$appDir = Join-Path $root 'dist\app'
$iss = Join-Path $root 'installer\tcc-g15-modern.iss'

# 先重新发布，避免把上一次的 dist\app 打进安装包（本次踩过：setup 先于 publish 运行）。
& (Join-Path $PSScriptRoot 'publish.ps1')

if (-not (Test-Path (Join-Path $appDir 'TccG15.exe'))) {
    throw "发布目录不完整:$appDir。请先运行 build\publish.ps1。"
}

if (-not $Iscc) {
    $candidates = @(
        "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    foreach ($candidate in $candidates) {
        if (Test-Path $candidate) { $Iscc = $candidate; break }
    }
}

if (-not $Iscc -or -not (Test-Path $Iscc)) {
    Write-Warning '没有找到 Inno Setup 的 ISCC.exe。'
    Write-Host '安装 Inno Setup 6 后重试:https://jrsoftware.org/isdl.php'
    Write-Host '或在 Inno Setup IDE 里打开 installer\tcc-g15-modern.iss 手动编译。'
    exit 1
}

# 版本单一来源:Directory.Build.props
$propsPath = Join-Path $root 'Directory.Build.props'
$match = [regex]::Match((Get-Content -Raw -Encoding UTF8 $propsPath), '<Version>([^<]+)</Version>')
if (-not $match.Success) { throw "Directory.Build.props 缺少 <Version>" }
$version = $match.Groups[1].Value.Trim()

Write-Host "使用编译器:$Iscc"
& $Iscc "/DMyAppVersion=$version" $iss
if ($LASTEXITCODE -ne 0) { throw "Inno Setup 编译失败(exit $LASTEXITCODE)" }

$setup = Get-ChildItem (Join-Path $root 'dist') -Filter 'tcc-g15-modern-setup-*.exe' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($setup) {
    Write-Host ("安装包:{0}({1:N1} MB)" -f $setup.FullName, ($setup.Length / 1MB))
}
