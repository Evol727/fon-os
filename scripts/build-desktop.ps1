#requires -Version 7.4
param([Parameter(Mandatory)][string]$Stage)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$source = Join-Path $root 'desktop'
$out = Join-Path (Resolve-Path -LiteralPath $Stage).Path 'desktop'
New-Item -ItemType Directory -Path $out -Force | Out-Null
$version = '1.0.3537.50'
$name = "microsoft.web.webview2.$version.nupkg"
$sdk = Join-Path $root "target/$name"
$hash = '5EA526BBD728ADDA0DA4D31219267E96460494A427E4894C4E09D9F320F4B9AA'
if (!(Test-Path -LiteralPath $sdk)) {
    Invoke-WebRequest -Uri "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$version/$name" -OutFile $sdk
}
if ((Get-FileHash -LiteralPath $sdk -Algorithm SHA256).Hash -ne $hash) {
    throw "Expected Microsoft.Web.WebView2 $version."
}
$zip = [IO.Compression.ZipFile]::OpenRead($sdk)
try {
    foreach ($entry in @('lib/net462/Microsoft.Web.WebView2.Core.dll',
            'lib/net462/Microsoft.Web.WebView2.WinForms.dll','build/native/x64/WebView2Loader.dll',
            'LICENSE.txt','NOTICE.txt')) {
        $item = $zip.GetEntry($entry)
        [IO.Compression.ZipFileExtensions]::ExtractToFile($item,(Join-Path $out $item.Name),$true)
    }
} finally { $zip.Dispose() }

$compiler = Join-Path $env:SystemRoot 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$program = Join-Path $out 'mOne.Desktop.exe'
$argsList = @('/nologo','/target:winexe','/platform:x64','/optimize+','/codepage:65001',
    "/out:$program","/win32icon:$root\assets\mOne.ico","/win32manifest:$source\app.manifest",
    "/reference:$out\Microsoft.Web.WebView2.Core.dll","/reference:$out\Microsoft.Web.WebView2.WinForms.dll",
    '/reference:System.Web.Extensions.dll',"/resource:$source\index.html,index.html",
    "/resource:$source\style.css,style.css","/resource:$source\app.js,app.js",
    "/resource:$source\icons.js,icons.js","/resource:$root\docs\mOne.png,logo.png","$source\Window.cs")
& $compiler @argsList
if ($LASTEXITCODE -ne 0) { throw 'Desktop build failed.' }
