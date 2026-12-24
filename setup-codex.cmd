@echo off
setlocal EnableExtensions DisableDelayedExpansion
title mOne
cd /d "%~dp0" || exit /b 1
set "sys=%SystemRoot%\System32"
if not exist "linux\mOne" goto incomplete
if exist "linux\codex" if exist "linux\bwrap" if exist "linux\rg" goto ready
if exist "linux\codex" goto incomplete
if exist "linux\bwrap" goto incomplete
if exist "linux\rg" goto incomplete
echo mOne - optional isolated Codex setup for Windows x64
echo Requires WSL 2 with Ubuntu and a separate FON_OPENAI_API_KEY for model requests.
echo This downloads Codex 0.179.0, bwrap and rg from the official npm registry.
echo About 155 MiB will be downloaded. No global install or account changes.
"%sys%\choice.exe" /C YN /N /M "Continue? [Y/N] "
if not "%errorlevel%"=="1" exit /b 1

set "package=linux\codex-0.179.0-linux-x64.tgz"
if exist "%package%" goto incomplete
mkdir "linux\setup" || goto incomplete
"%sys%\curl.exe" --disable --fail --proto "=https" --max-time 900 --max-filesize 161972582 --output "%package%" "https://registry.npmjs.org/@openai/codex/-/codex-0.179.0-linux-x64.tgz"
if errorlevel 1 goto failed
echo Verifying SHA-512...
"%sys%\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $stream=[IO.File]::OpenRead([IO.Path]::GetFullPath($env:package)); try { $sum=[BitConverter]::ToString([Security.Cryptography.SHA512]::Create().ComputeHash($stream)).Replace('-','') } finally { $stream.Dispose() }; if ($sum -ne 'E3EDEC707B872F22E4C2F7AE20489F4EF05E349ABE3FAE98D52FDEFDBE83849D3B7A0A1BB34CA37CBA83B7878B82B287A868E364E6463C2EC3E84C6519604CA8') { exit 1 }"
if errorlevel 1 goto failed
set "vendor=package/vendor/x86_64-unknown-linux-musl"
"%sys%\tar.exe" -xf "%package%" -C linux\setup --strip-components 4 "%vendor%/bin/codex" "%vendor%/codex-resources/bwrap" "%vendor%/codex-path/rg"
if errorlevel 1 goto failed
"%sys%\tar.exe" -xf "%package%" -C linux\setup --strip-components 1 package/package.json package/README.md
if errorlevel 1 goto failed
for %%F in (package.json README.md bwrap rg codex) do (
    if exist "linux\%%F" goto incomplete
    move "linux\setup\%%F" "linux\%%F" >nul || goto failed
)
rmdir "linux\setup"
del /q "linux\codex-0.179.0-linux-x64.tgz"
:ready
echo Setup complete. Restart mOne to use isolated Codex.
pause
exit /b 0

:incomplete
echo Extract the whole mOne Windows archive before running this setup.
pause
exit /b 1

:failed
echo Download, verification or extraction failed. Extract mOne to a fresh folder and retry.
pause
exit /b 1
