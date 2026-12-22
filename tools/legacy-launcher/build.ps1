$ErrorActionPreference = 'Stop'

$projectDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$manifest = Join-Path $projectDir 'Cargo.toml'
$binaryName = 'Francium.exe'
$buildRoot = Join-Path $env:TEMP ('francium-build-' + [guid]::NewGuid().ToString('N'))

try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'Rust Cargo was not found. Install the Rust Windows MSVC toolchain first.'
    }

    $env:CARGO_TARGET_DIR = Join-Path $buildRoot 'target'
    $oldRustFlags = $env:RUSTFLAGS
    if ([string]::IsNullOrWhiteSpace($oldRustFlags)) {
        $env:RUSTFLAGS = '-C target-feature=+crt-static'
    } else {
        $env:RUSTFLAGS = "$oldRustFlags -C target-feature=+crt-static"
    }

    & cargo build --release --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }

    $sourceBinary = Join-Path $env:CARGO_TARGET_DIR 'release\Francium.exe'
    if (-not (Test-Path -LiteralPath $sourceBinary -PathType Leaf)) {
        throw "Build output was not found: $sourceBinary"
    }

    Copy-Item -LiteralPath $sourceBinary -Destination (Join-Path $projectDir $binaryName) -Force
    Write-Output ("Built: {0}" -f (Join-Path $projectDir $binaryName))
}
catch {
    Write-Error $_
    exit 1
}
finally {
    if ($oldRustFlags -ne $null) {
        $env:RUSTFLAGS = $oldRustFlags
    } else {
        Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    }
    Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $buildRoot) {
        Remove-Item -LiteralPath $buildRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
