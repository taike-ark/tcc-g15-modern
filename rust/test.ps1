$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location $root
try {
    Write-Host "==> cargo test --workspace" -ForegroundColor Cyan
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "tests failed" }

    Write-Host "==> cargo build --release" -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "release build failed" }

    $exe = Join-Path $root "target\release\tccg15.exe"
    Write-Host "==> smoke test (simulate)" -ForegroundColor Cyan
    $p = Start-Process -FilePath $exe -ArgumentList @("--simulate", "--smoke") -PassThru -Wait
    if ($p.ExitCode -ne 0) { throw "smoke test failed: $($p.ExitCode)" }
    Write-Host "==> OK" -ForegroundColor Green
}
finally {
    Pop-Location
}
