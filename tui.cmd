@echo off
setlocal
chcp 65001 >nul
title Fon OS - Save Point
cd /d "%~dp0"
if not defined FON_DEFAULT_LANG set "FON_DEFAULT_LANG=zh"
if exist "%~dp0.tools\cargo\bin\cargo.exe" (
  set "RUSTUP_HOME=%~dp0.tools\rustup"
  set "CARGO_HOME=%~dp0.tools\cargo"
  set "PATH=%~dp0.tools\cargo\bin;%PATH%"
)
set "FON_EXE=%~dp0fon.exe"
if exist "%FON_EXE%" goto launch
call dev.cmd build --release --locked
if errorlevel 1 goto error
set "FON_EXE=%~dp0target\release\fon.exe"
:launch
if "%~1"=="" (
  "%FON_EXE%" home
) else (
  "%FON_EXE%" home "%~1"
)
if not errorlevel 1 exit /b 0
:error
echo Please check Git and see README.md. 请检查 Git 并参阅 README.zh-CN.md。
pause
exit /b 1
