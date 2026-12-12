param(
    [switch]$Run,
    [switch]$RunProbe,
    [switch]$SkipCheck,
    [string]$Filter = ''
)

# 离线「门禁」编译脚本。
# 为什么不用 dotnet build:受限沙箱禁止命名管道,MSBuild 的 Roslyn 任务会失败。
# 这个脚本直接用 csc.dll + 参考程序集编译,用于快速验证语法/类型;
# 正式构建仍以 `dotnet build`(完整权限)为准。

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot

# 动态探测 SDK / 参考包:SDK 小版本会随更新变化,不能写死路径。
$dotnetRoot = $env:DOTNET_ROOT
if (-not $dotnetRoot -or -not (Test-Path (Join-Path $dotnetRoot 'sdk'))) {
    $dotnetRoot = 'C:\Program Files\dotnet'
}
$csc = Get-ChildItem (Join-Path $dotnetRoot 'sdk') -Directory -ErrorAction SilentlyContinue |
    Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'Roslyn\bincore\csc.dll' } |
    Where-Object { Test-Path $_ } |
    Select-Object -First 1
if (-not $csc) { throw "未找到 Roslyn 编译器(检查 $dotnetRoot\sdk)" }

$refPack = Get-ChildItem (Join-Path $dotnetRoot 'packs\Microsoft.NETCore.App.Ref') -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like '8.*' } |
    Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'ref\net8.0' } |
    Where-Object { Test-Path $_ } |
    Select-Object -First 1
if (-not $refPack) { throw "未找到 net8.0 参考包(检查 $dotnetRoot\packs)" }

$outDir = Join-Path $root 'build\gate-out'
Write-Host ("csc: {0}" -f $csc)
Write-Host ("ref: {0}" -f $refPack)

New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$utf8 = New-Object System.Text.UTF8Encoding($false)
$refs = @(Get-ChildItem $refPack -Filter *.dll | ForEach-Object { $_.FullName })

function Invoke-Compile {
    param(
        [string]$Name,
        [string[]]$Sources,
        [string[]]$ExtraRefs,
        [string]$Target,
        [string]$OutFile
    )

    $rsp = Join-Path $outDir ($Name + '.rsp')
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add('/nologo')
    $lines.Add("/target:$Target")
    $lines.Add("/out:$OutFile")
    $lines.Add('/langversion:12')
    $lines.Add('/nullable:enable')
    $lines.Add('/warn:4')
    $lines.Add('/warnaserror+')
    $lines.Add('/deterministic')
    $lines.Add('/optimize+')
    foreach ($r in $refs) { $lines.Add("/r:`"$r`"") }
    foreach ($r in $ExtraRefs) { $lines.Add("/r:`"$r`"") }
    foreach ($s in $Sources) { $lines.Add("`"$s`"") }
    [IO.File]::WriteAllLines($rsp, $lines, $utf8)

    Write-Host "== compiling $Name =="
    & dotnet exec $csc "@$rsp"
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED: $Name (exit $LASTEXITCODE)"
        exit 1
    }
}

function Write-RuntimeConfig {
    param([string]$AssemblyName)
    $path = Join-Path $outDir ($AssemblyName + '.runtimeconfig.json')
    $json = '{ "runtimeOptions": { "tfm": "net8.0", "framework": { "name": "Microsoft.NETCore.App", "version": "8.0.0" }, "configProperties": { "System.GC.Server": false } } }'
    [IO.File]::WriteAllText($path, $json, $utf8)
}

function Get-Sources([string]$relativePath) {
    return @(Get-ChildItem (Join-Path $root $relativePath) -Recurse -Filter *.cs |
        Where-Object { $_.FullName -notmatch '\\(bin|obj)\\' } |
        ForEach-Object { $_.FullName })
}

$coreSources = Get-Sources 'src\TccG15.Core'
$hwSources = Get-Sources 'src\TccG15.Hardware'
$appSources = Get-Sources 'src\TccG15.App'
$testSources = Get-Sources 'tests\TccG15.Tests'
$probeSources = Get-Sources 'tools\probe'

$coreDll = Join-Path $outDir 'TccG15.Core.dll'
$hwDll = Join-Path $outDir 'TccG15.Hardware.dll'
$appDll = Join-Path $outDir 'TccG15.App.dll'
$testsExe = Join-Path $outDir 'TccG15.Tests.exe'
$probeExe = Join-Path $outDir 'TccG15.Probe.exe'

Invoke-Compile -Name 'core' -Sources $coreSources -ExtraRefs @() -Target 'library' -OutFile $coreDll
Invoke-Compile -Name 'hardware' -Sources $hwSources -ExtraRefs @($coreDll) -Target 'library' -OutFile $hwDll
Invoke-Compile -Name 'app' -Sources $appSources -ExtraRefs @($coreDll, $hwDll) -Target 'library' -OutFile $appDll
Invoke-Compile -Name 'tests' -Sources $testSources -ExtraRefs @($coreDll, $hwDll, $appDll) -Target 'exe' -OutFile $testsExe
Invoke-Compile -Name 'probe' -Sources $probeSources -ExtraRefs @($coreDll, $hwDll) -Target 'exe' -OutFile $probeExe

Write-RuntimeConfig 'TccG15.Tests'
Write-RuntimeConfig 'TccG15.Probe'

Write-Host "== build ok =="

# 静态检查(主题键一致 / 零内联颜色 / 视图有 code-behind / 分层约束),几秒钟。
if (-not $SkipCheck) {
    & (Join-Path $PSScriptRoot 'check.ps1')
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}

if ($Run) {
    Push-Location $outDir
    try {
        if ($Filter) {
            & dotnet exec $testsExe $Filter
        } else {
            & dotnet exec $testsExe
        }
        $code = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    exit $code
}

if ($RunProbe) {
    Push-Location $outDir
    try {
        & dotnet exec $probeExe --simulate
        $code = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    exit $code
}
