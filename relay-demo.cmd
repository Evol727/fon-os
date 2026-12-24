@echo off
setlocal
chcp 65001 >nul
title mOne - Local collaboration demo
cd /d "%~dp0"
if not defined FON_DEFAULT_LANG set "FON_DEFAULT_LANG=zh"
set "MONE_EXE=%~dp0mOne.exe"
if exist "%MONE_EXE%" goto launch
call dev.cmd build --release --locked --offline
if errorlevel 1 goto error
set "MONE_EXE=%~dp0target\release\mOne.exe"
:launch
"%MONE_EXE%" --sandbox tui --demo
if not errorlevel 1 exit /b 0
:error
echo 请检查 Git 和沙箱权限。Check Git and sandbox access. See README.md.
pause
exit /b 1
