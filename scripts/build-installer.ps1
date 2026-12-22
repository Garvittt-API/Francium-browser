$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'Cargo.toml'
$installerScript = Join-Path $root 'installer\Francium.iss'
$dist = Join-Path $root 'dist'

$cargoText = Get-Content -LiteralPath $manifest -Raw
if ($cargoText -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw 'Cargo.toml package version was not found.'
}
$version = $Matches[1]
$setupPath = Join-Path $dist "Francium-Setup-v$version-win-x64.exe"

Push-Location $root
try {
    & cargo fmt --check
    if ($LASTEXITCODE -ne 0) {
        throw "cargo fmt --check failed with exit code $LASTEXITCODE"
    }

    & cargo test --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) {
        throw "cargo test failed with exit code $LASTEXITCODE"
    }

    & (Join-Path $root 'build.ps1')
    if (-not $?) {
        throw 'build.ps1 failed.'
    }
} finally {
    Pop-Location
}

$exe = Join-Path $root 'Francium.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw "Francium.exe was not found: $exe"
}

$isccCandidates = @(
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
    'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
    'C:\Program Files\Inno Setup 6\ISCC.exe'
)
$iscc = $isccCandidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $iscc) {
    $iscc = Get-Command ISCC.exe -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty Source
}
if (-not $iscc) {
    throw 'Inno Setup ISCC.exe was not found. Install with winget install --id JRSoftware.InnoSetup -e.'
}

New-Item -ItemType Directory -Path $dist -Force | Out-Null
if (Test-Path -LiteralPath $setupPath -PathType Leaf) {
    Remove-Item -LiteralPath $setupPath -Force
}

& $iscc "/DAppVersion=$version" $installerScript
if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup compilation failed with exit code $LASTEXITCODE"
}
if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) {
    throw "Installer output was not found: $setupPath"
}

$size = (Get-Item -LiteralPath $setupPath).Length
if ($size -le 0) {
    throw "Installer output is empty: $setupPath"
}
$hash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash

Write-Output "Inno Setup compiler: $iscc"
Write-Output "Installer created: $setupPath"
Write-Output "Installer size: $size bytes"
Write-Output "Installer SHA-256: $hash"
