param(
    [switch]$Zip,
    [switch]$Docs
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location $root
try {
    Write-Host "==> cargo build --release" -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Force $dist | Out-Null
    Copy-Item "target\release\tccg15.exe" $dist -Force
    Copy-Item "README.md" $dist -Force
    Copy-Item "..\LICENSE" $dist -Force

    $exe = Get-Item (Join-Path $dist "tccg15.exe")
    Write-Host ("==> {0}  {1:N0} bytes" -f $exe.Name, $exe.Length) -ForegroundColor Green

    if ($Docs) {
        $shot = Join-Path $root "docs"
        & (Join-Path $dist "tccg15.exe") --shot-all $shot --simulate
    }

    if ($Zip) {
        $zip = Join-Path $dist "tccg15-modern-rust-win-x64.zip"
        Remove-Item $zip -ErrorAction SilentlyContinue
        Compress-Archive -Path (Join-Path $dist "tccg15.exe"), (Join-Path $dist "README.md"), (Join-Path $dist "LICENSE") -DestinationPath $zip
        $z = Get-Item $zip
        Write-Host ("==> {0}  {1:N0} bytes" -f $z.Name, $z.Length) -ForegroundColor Green
    }
}
finally {
    Pop-Location
}
