$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$cargoToml = Join-Path $root 'Cargo.toml'
$cargoText = Get-Content -LiteralPath $cargoToml -Raw
if ($cargoText -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw 'Cargo.toml package version was not found.'
}
$version = $Matches[1]
$dist = Join-Path $root 'dist'
$name = "Francium-v$version-win-x64"
$package = Join-Path $dist $name
$zipPath = Join-Path $dist "$name.zip"
$setupPath = Join-Path $dist "Francium-Setup-v$version-win-x64.exe"

if (Test-Path -LiteralPath $dist) {
    Remove-Item -LiteralPath $dist -Recurse -Force
}
& (Join-Path $root 'scripts\build-installer.ps1')
if (-not $?) {
    throw 'build-installer.ps1 failed.'
}
if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) {
    throw "Installer output was not found: $setupPath"
}

New-Item -ItemType Directory -Path (Join-Path $package 'docs') -Force | Out-Null
foreach ($file in @('Francium.exe', 'README.md', 'LICENSE', 'NOTICE')) {
    $source = Join-Path $root $file
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
        throw "Required release file is missing: $source"
    }
    Copy-Item -LiteralPath $source -Destination (Join-Path $package $file)
}
Copy-Item -LiteralPath (Join-Path $root 'docs\logo.png') -Destination (Join-Path $package 'docs\logo.png')
$screenshot = Join-Path $root 'docs\screenshot.png'
if (Test-Path -LiteralPath $screenshot -PathType Leaf) {
    Copy-Item -LiteralPath $screenshot -Destination (Join-Path $package 'docs\screenshot.png')
}

Add-Type -AssemblyName System.IO.Compression
$stream = [System.IO.File]::Open($zipPath, [System.IO.FileMode]::CreateNew)
$archive = $null
try {
    $archive = [System.IO.Compression.ZipArchive]::new(
        $stream,
        [System.IO.Compression.ZipArchiveMode]::Create
    )
    $files = Get-ChildItem -LiteralPath $package -File -Recurse |
        Sort-Object { $_.FullName.Substring($package.Length + 1).Replace('\', '/') }
    foreach ($file in $files) {
        $relative = $file.FullName.Substring($package.Length + 1).Replace('\', '/')
        $entry = $archive.CreateEntry($relative, [System.IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = [DateTimeOffset]::new(1980, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
        $input = [System.IO.File]::OpenRead($file.FullName)
        $output = $entry.Open()
        try {
            $input.CopyTo($output)
        } finally {
            $output.Dispose()
            $input.Dispose()
        }
    }
} finally {
    if ($archive) {
        $archive.Dispose()
    } else {
        $stream.Dispose()
    }
}

Write-Output "Package created: $zipPath"
$zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash
$setupHash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash
Write-Output "Portable zip size: $((Get-Item -LiteralPath $zipPath).Length) bytes"
Write-Output "Portable zip SHA-256: $zipHash"
Write-Output "Installer size: $((Get-Item -LiteralPath $setupPath).Length) bytes"
Write-Output "Installer SHA-256: $setupHash"
