#requires -Version 7.4
# Use -Preview for a fresh local Windows build. Packaging both targets still
# requires building and testing the release binaries first.
param([switch]$Preview, [string]$CodexArchive)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Path $dist -Force | Out-Null
$version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"$').Matches[0].Groups[1].Value
$windows = Join-Path $root 'target/release/mOne.exe'
$linux = Join-Path $root 'target/x86_64-unknown-linux-musl/release/mOne'
if ($CodexArchive) {
    if (!$Preview) { throw 'The optional Codex bundle is for local previews only.' }
    # Only extract the pinned official npm package. Do not execute package scripts.
    $archive = (Resolve-Path -LiteralPath $CodexArchive).Path
    $digest = 'E3EDEC707B872F22E4C2F7AE20489F4EF05E349ABE3FAE98D52FDEFDBE83849D3B7A0A1BB34CA37CBA83B7878B82B287A868E364E6463C2EC3E84C6519604CA8'
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA512).Hash -ne $digest) {
        throw 'Expected the original @openai/codex@0.179.0-linux-x64 archive.'
    }
    $oldLinker = $env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER
    try {
        $env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER = 'rust-lld'
        & (Join-Path $root 'dev.cmd') build --release --locked --target x86_64-unknown-linux-musl
        if ($LASTEXITCODE -ne 0) { throw 'Build failed. Check the x86_64-unknown-linux-musl Rust target.' }
    } finally {
        $env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER = $oldLinker
    }
}
if ($Preview) {
    & (Join-Path $root 'dev.cmd') build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Preview build failed.' }
}
if ((& $windows --version) -ne "mOne $version") { throw 'Rebuild the Windows executable.' }
if (!$Preview -and !(Test-Path -LiteralPath $linux)) { throw 'Build the Linux executable first.' }

$docs = @('LICENSE','README.md','README.zh-CN.md','CHANGELOG.md')
$zipPath = Join-Path $dist "mOne-v$version-windows-x86_64.zip"
$tarPath = Join-Path $dist "mOne-v$version-linux-x86_64.tar.gz"

# Use a fresh staging directory so local files can never be swept into a release.
$id = [Guid]::NewGuid().ToString('N')
$stage = if ($Preview) {
    Join-Path $dist "mOne-v$version-local-$($id.Substring(0,8))"
} else {
    Join-Path $dist $id
}
New-Item -ItemType Directory -Path $stage | Out-Null
foreach ($name in $docs + @('demo.cmd','tui.cmd','relay-demo.cmd')) {
    Copy-Item -LiteralPath (Join-Path $root $name) -Destination $stage
}
if (!$Preview) {
    $kit = Join-Path $stage 'linux'
    New-Item -ItemType Directory -Path $kit | Out-Null
    Copy-Item -LiteralPath $linux -Destination $kit
    Copy-Item -LiteralPath (Join-Path $root 'setup-codex.cmd') -Destination $stage
}
Copy-Item -LiteralPath $windows -Destination $stage
Copy-Item -LiteralPath (Join-Path $root 'docs') -Destination $stage -Recurse
$exe = Join-Path $stage 'mOne.exe'
if ((Get-FileHash -LiteralPath $windows).Hash -ne (Get-FileHash -LiteralPath $exe).Hash) {
    throw 'The staged program differs from the build.'
}
& (Join-Path $PSScriptRoot 'set-icon.ps1') -Executable $exe
& (Join-Path $PSScriptRoot 'build-desktop.ps1') -Stage $stage
if ((& $exe --version) -cne "mOne $version") { throw 'Invalid packaged program.' }
$help = & $exe --help
foreach ($command in 'studio','share','context') {
    if (!($help -match "^\s*mOne $command\s")) { throw "Missing command in staged build: $command" }
}
if ($Preview) {
    if ($CodexArchive) {
        $kit = Join-Path $stage 'linux'
        New-Item -ItemType Directory -Path $kit | Out-Null
        Copy-Item -LiteralPath $linux -Destination $kit
        $vendor = 'package/vendor/x86_64-unknown-linux-musl'
        & tar.exe -xf $archive -C $kit --strip-components 4 "$vendor/bin/codex" "$vendor/codex-resources/bwrap" "$vendor/codex-path/rg"
        if ($LASTEXITCODE -ne 0) { throw 'Failed to extract Codex tools.' }
        foreach ($tool in @('codex','bwrap','rg','mOne')) {
            if (!(Test-Path -LiteralPath (Join-Path $kit $tool) -PathType Leaf)) { throw "Missing $tool" }
        }
        & tar.exe -xf $archive -C $kit --strip-components 1 package/package.json package/README.md
        if ($LASTEXITCODE -ne 0) { throw 'Failed to extract package metadata.' }
    }
    Write-Output $stage
    return
}
Compress-Archive -Path "$stage/*" -DestinationPath $zipPath -Force

# Explicit modes keep the Linux CLI executable when extracted on Unix.
$stream = [IO.File]::Create($tarPath)
$gzip = [IO.Compression.GZipStream]::new($stream,[IO.Compression.CompressionLevel]::Optimal)
$writer = [System.Formats.Tar.TarWriter]::new($gzip,[System.Formats.Tar.TarEntryFormat]::Ustar,$true)
try {
    $guides = @(Get-ChildItem -LiteralPath (Join-Path $stage 'docs') -File | Where-Object { $_.Extension -in '.md','.png' } | ForEach-Object { "docs/$($_.Name)" })
    foreach ($name in $docs + @('mOne') + $guides) {
        $src = if ($name -eq 'mOne') { $linux } else { Join-Path $stage $name }
        $entry = [System.Formats.Tar.UstarTarEntry]::new([System.Formats.Tar.TarEntryType]::RegularFile,$name)
        $entry.Mode = if ($name -eq 'mOne') { 493 } else { 420 }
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
