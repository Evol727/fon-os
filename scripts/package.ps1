#requires -Version 7.4
# Run after building and testing both release targets on Windows.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Path $dist -Force | Out-Null
$version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"$').Matches[0].Groups[1].Value
$windows = Join-Path $root 'target/release/fon.exe'
$linux = Join-Path $root 'target/x86_64-unknown-linux-musl/release/fon'
if ((& $windows --version) -ne "fon $version") { throw 'Rebuild the Windows executable.' }
if (!(Test-Path -LiteralPath $linux)) { throw 'Build the Linux executable first.' }

$docs = @('LICENSE','README.md','README.zh-CN.md','CHANGELOG.md')
$zipPath = Join-Path $dist "fon-v$version-windows-x86_64.zip"
$tarPath = Join-Path $dist "fon-v$version-linux-x86_64.tar.gz"

# Use a fresh staging directory so local files can never be swept into a release.
$stage = Join-Path $dist ([Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
foreach ($name in $docs + @('demo.cmd','tui.cmd','relay-demo.cmd')) {
    Copy-Item -LiteralPath (Join-Path $root $name) -Destination $stage
}
Copy-Item -LiteralPath $windows -Destination $stage
Copy-Item -LiteralPath (Join-Path $root 'docs') -Destination $stage -Recurse
Compress-Archive -Path "$stage/*" -DestinationPath $zipPath -Force

# Explicit modes keep the Linux CLI executable when extracted on Unix.
$stream = [IO.File]::Create($tarPath)
$gzip = [IO.Compression.GZipStream]::new($stream,[IO.Compression.CompressionLevel]::Optimal)
$writer = [System.Formats.Tar.TarWriter]::new($gzip,[System.Formats.Tar.TarEntryFormat]::Ustar,$true)
try {
    $guides = @(Get-ChildItem -LiteralPath (Join-Path $stage 'docs') -File | Where-Object { $_.Extension -in '.md','.png' } | ForEach-Object { "docs/$($_.Name)" })
    foreach ($name in $docs + @('fon') + $guides) {
        $src = if ($name -eq 'fon') { $linux } else { Join-Path $stage $name }
        $entry = [System.Formats.Tar.UstarTarEntry]::new([System.Formats.Tar.TarEntryType]::RegularFile,$name)
        $entry.Mode = if ($name -eq 'fon') { 493 } else { 420 }
        $entry.DataStream = [IO.File]::OpenRead($src)
        try { $writer.WriteEntry($entry) } finally { $entry.DataStream.Dispose() }
    }
} finally {
    $writer.Dispose()
    $gzip.Dispose()
    $stream.Dispose()
}

$lines = foreach ($file in $zipPath,$tarPath) {
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($file))"
}
[IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS'),($lines -join [char]10) + [char]10,[Text.UTF8Encoding]::new($false))
$lines
