@echo off
setlocal
title mOne
chcp 65001 >nul
cd /d "%~dp0"
if not defined FON_DEFAULT_LANG set "FON_DEFAULT_LANG=zh"
if exist "%~dp0mOne.exe" (
  "%~dp0mOne.exe" demo --choose
  if errorlevel 1 goto error
  goto done
)
if not exist "target\release\mOne.exe" call dev.cmd build --release
if not exist "target\release\mOne.exe" goto error
"target\release\mOne.exe" demo --choose
if errorlevel 1 goto error
:done
echo.
pause
exit /b 0

:error
echo.
echo Please check Git and see README.md. 请检查 Git 并参阅 README.zh-CN.md。
pause
exit /b 1
