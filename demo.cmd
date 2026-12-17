@echo off
setlocal
chcp 65001 >nul
cd /d "%~dp0"
if not defined FON_LANG set "FON_LANG=zh"
if exist "%~dp0fon.exe" (
  "%~dp0fon.exe" demo --choose
  if errorlevel 1 goto error
  goto done
)
if not exist "target\release\fon.exe" call dev.cmd build --release
if not exist "target\release\fon.exe" goto error
"target\release\fon.exe" demo --choose
if errorlevel 1 goto error
:done
echo.
pause
exit /b 0

:error
echo.
echo Unable to start Fon. Please check Git and read README.md.
pause
exit /b 1
