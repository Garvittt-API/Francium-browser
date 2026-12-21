$ErrorActionPreference = 'Stop'

$projectDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$manifest = Join-Path $projectDir 'Cargo.toml'
$output = Join-Path $projectDir 'target\release\Francium.exe'
$destination = Join-Path $projectDir 'Francium.exe'

& cargo build --release --manifest-path $manifest
if ($LASTEXITCODE -ne 0) {
    throw "cargo build failed with exit code $LASTEXITCODE"
}
if (-not (Test-Path -LiteralPath $output -PathType Leaf)) {
    throw "Build output was not found: $output"
}

Copy-Item -LiteralPath $output -Destination $destination -Force
Write-Output ("Built: {0}" -f $destination)
