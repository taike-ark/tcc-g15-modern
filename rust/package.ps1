param(
    [switch]$SkipBuild,
    [string]$Iscc = "C:\Program Files\Inno Setup 7\ISCC.exe"
)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$cargo = Join-Path $root "Cargo.toml"
$version = ([regex]::Match((Get-Content $cargo -Raw), '(?m)^version\s*=\s*"([^"]+)"')).Groups[1].Value
if (-not $version) { throw "Cannot read workspace version from $cargo" }

Push-Location $root
try {
    if (-not $SkipBuild) {
        cargo build --release -p tccg15-host
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    }

    $exe = Join-Path $root "target\release\tccg15.exe"
    if (-not (Test-Path $exe)) { throw "Missing $exe" }

    $dist = Join-Path $root "dist"
    if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
    $package = Join-Path $dist "package"
    New-Item -ItemType Directory -Path $package -Force | Out-Null

    Copy-Item $exe $package
    Copy-Item (Join-Path $root "QUICKSTART.md") $package
    Copy-Item (Join-Path $root "README.md") $package
    Copy-Item (Join-Path $root "..\LICENSE") $package
    Copy-Item (Join-Path $root "..\NOTICE.md") $package
    Copy-Item (Join-Path $root "crates\tccg15-host\assets\app.ico") $package

    $portableName = "TCC-G15-Modern-Rust-v$version-win-x64"
    $portable = Join-Path $dist $portableName
    New-Item -ItemType Directory -Path (Join-Path $portable "docs") -Force | Out-Null
    Copy-Item (Join-Path $package "*") $portable -Force
    $docs = @(
        "01-architecture.md", "02-parity.md", "03-performance.md",
        "04-visual-system.md", "05-verification.md", "06-diagnostics.md",
        "RELEASE_NOTES-v$version.md"
    )
    foreach ($doc in $docs) {
        $src = Join-Path $root "docs\$doc"
        if (Test-Path $src) { Copy-Item $src (Join-Path $portable "docs") }
    }
    Copy-Item (Join-Path $root "docs\shot-*.png") (Join-Path $portable "docs") -Force

    $zip = Join-Path $dist "$portableName.zip"
    Compress-Archive -Path $portable -DestinationPath $zip -CompressionLevel Optimal

    if (-not (Test-Path $Iscc)) {
        throw "ISCC.exe not found at '$Iscc'. Install Inno Setup 6.3+ or pass -Iscc <path>."
    }
    $iss = Join-Path $root "installer\tcc-g15-modern-rust.iss"
    & $Iscc "/DMyAppVersion=$version" $iss
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup compile failed with exit code $LASTEXITCODE" }

    $setup = Join-Path $dist "TCC-G15-Modern-Rust-Setup-$version.exe"
    if (-not (Test-Path $setup)) { throw "Missing $setup after ISCC" }

    $files = @($zip, $setup)
    $sums = foreach ($f in $files) {
        $h = (Get-FileHash $f -Algorithm SHA256).Hash.ToLower()
        "$h  $(Split-Path $f -Leaf)"
    }
    $sums | Set-Content (Join-Path $dist "SHA256SUMS.txt") -Encoding ascii

    Get-Item $files | Select-Object Name, Length
    Get-Content (Join-Path $dist "SHA256SUMS.txt")
} finally {
    Pop-Location
}
