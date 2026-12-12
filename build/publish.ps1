<#
.SYNOPSIS
    打包发布 TCC-G15 Modern(框架依赖发布,目标机需 .NET 8 Desktop Runtime)。

.DESCRIPTION
    1) dotnet publish → dist\app
    2) 复制 README / 许可证 / 诊断脚本说明
    3) 统计体积(目标 ≤ 5 MB,超出只警告不失败)
    4) 可选 -Zip 打成 dist\tcc-g15-modern-<版本>.zip

    注意:本仓库的构建需要创建命名管道(MSBuild/Roslyn),受限沙箱会拒绝;
    请在普通/管理员 PowerShell(完整权限)里运行本脚本。

.EXAMPLE
    .\build\publish.ps1 -Zip
#>
param(
    [string]$Configuration = 'Release',
    [string]$Output = 'dist',
    [string]$Runtime = 'win-x64',
    [string]$Version = '',
    [switch]$Zip,
    [switch]$SelfContained
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# 单一版本来源:Directory.Build.props;调用方仍可用 -Version 覆盖。
if (-not $Version) {
    $propsPath = Join-Path $root 'Directory.Build.props'
    $match = [regex]::Match((Get-Content -Raw -Encoding UTF8 $propsPath), '<Version>([^<]+)</Version>')
    if (-not $match.Success) { throw "Directory.Build.props 缺少 <Version>" }
    $Version = $match.Groups[1].Value.Trim()
}
$project = Join-Path $root 'src\TccG15.AppHost\TccG15.AppHost.csproj'
$appDir = Join-Path $root (Join-Path $Output 'app')

if (-not (Test-Path $project)) { throw "找不到工程:$project" }

Write-Host '== 1/4 清理旧的发布目录 =='
if (Test-Path $appDir) { Remove-Item -Recurse -Force $appDir }
New-Item -ItemType Directory -Force -Path $appDir | Out-Null

Write-Host "== 2/4 发布($Configuration / $Runtime / self-contained=$SelfContained) =="
$selfContainedValue = 'false'
if ($SelfContained) { $selfContainedValue = 'true' }
$publishArgs = @(
    'publish', $project,
    '-c', $Configuration,
    '-r', $Runtime,
    '--self-contained', $selfContainedValue,
    '-o', $appDir,
    '-p:DebugType=None',
    '-p:DebugSymbols=false',
    ('-p:Version=' + $Version)
)
& dotnet @publishArgs
if ($LASTEXITCODE -ne 0) { throw "dotnet publish 失败(exit $LASTEXITCODE)" }

Write-Host '== 3/4 复制文档与许可证 =='
$docsDir = Join-Path $appDir 'docs'
New-Item -ItemType Directory -Force -Path $docsDir | Out-Null
Copy-Item (Join-Path $root 'README.md') (Join-Path $appDir 'README.md') -Force
$license = Join-Path $root 'LICENSE'
if (-not (Test-Path $license)) { throw "仓库根目录缺少 LICENSE(GPL-3.0)" }
Copy-Item $license (Join-Path $appDir 'LICENSE') -Force
$notice = Join-Path $root 'NOTICE.md'
if (Test-Path $notice) { Copy-Item $notice (Join-Path $appDir 'NOTICE.md') -Force }
$readme59 = Join-Path $root 'docs\09-真机探测指引.md'
if (Test-Path $readme59) { Copy-Item $readme59 (Join-Path $docsDir '09-真机探测指引.md') -Force }

Write-Host '== 4/4 体积检查 =='
$files = Get-ChildItem $appDir -Recurse -File
$bytes = ($files | Measure-Object -Property Length -Sum).Sum
$mb = [math]::Round($bytes / 1MB, 2)
Write-Host ("发布目录:{0}" -f $appDir)
Write-Host ("文件数:{0} · 体积:{1} MB(目标 ≤ 5 MB)" -f $files.Count, $mb)
if ($mb -gt 5) {
    Write-Warning ("体积 {0} MB 超过 5 MB 目标;检查是否误带了 pdb/资源或改成了自包含发布。" -f $mb)
}

if ($Zip) {
    $zipPath = Join-Path $root (Join-Path $Output ("tcc-g15-modern-{0}-{1}.zip" -f $Version, $Runtime))
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path (Join-Path $appDir '*') -DestinationPath $zipPath -CompressionLevel Optimal
    Write-Host ("已打包:{0}" -f $zipPath)
}

Write-Host '完成。运行 dist\app\TccG15.exe --simulate 可在无 Dell 硬件的机器上演示。'
