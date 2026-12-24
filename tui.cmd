@echo off
setlocal
chcp 65001 >nul
title mOne
cd /d "%~dp0"
if not defined FON_DEFAULT_LANG set "FON_DEFAULT_LANG=zh"
if exist "%~dp0.tools\cargo\bin\cargo.exe" (
  set "RUSTUP_HOME=%~dp0.tools\rustup"
  set "CARGO_HOME=%~dp0.tools\cargo"
  set "PATH=%~dp0.tools\cargo\bin;%PATH%"
)
set "MONE_EXE=%~dp0mOne.exe"
if exist "%MONE_EXE%" goto launch
call dev.cmd build --release --locked
if errorlevel 1 goto error
set "MONE_EXE=%~dp0target\release\mOne.exe"
:launch
if "%~1"=="" (
  "%MONE_EXE%" home
) else (
  "%MONE_EXE%" home "%~1"
)
if not errorlevel 1 exit /b 0
:error
echo Please check Git and see README.md. 请检查 Git 并参阅 README.zh-CN.md。
pause
exit /b 1
