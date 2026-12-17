@echo off
setlocal
chcp 65001 >nul
title Fon OS - Workspaces
cd /d "%~dp0"
if not defined FON_LANG set "FON_LANG=zh"
if exist "%~dp0.tools\cargo\bin\cargo.exe" (
  set "RUSTUP_HOME=%~dp0.tools\rustup"
  set "CARGO_HOME=%~dp0.tools\cargo"
  set "PATH=%~dp0.tools\cargo\bin;%PATH%"
)
if exist "%~dp0fon.exe" (
  "%~dp0fon.exe" tui --demo
) else (
  if not exist "target\release\fon.exe" call dev.cmd build --release --locked
  if not exist "target\release\fon.exe" goto error
  "target\release\fon.exe" tui --demo
)
if not errorlevel 1 exit /b 0
:error
echo Please check Git and Rust, then see README.zh-CN.md.
pause
exit /b 1
