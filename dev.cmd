@echo off
setlocal
cd /d "%~dp0"
set "tools=%~dp0.tools"
set "project="
set "copy="
rem A mOne copy contains the tracked source, but not the ignored Rust toolchain.
rem Reuse the original's tools only inside its .fon\tasks\NAME\work directory.
if not exist "%tools%\cargo\bin\cargo.exe" if exist "..\base" (
  for %%D in ("..") do set "copy=%%~nxD"
  for %%D in ("..\..\..\..") do set "project=%%~fD"
)
if defined project if defined copy if /i "%~dp0"=="%project%\.fon\tasks\%copy%\work\" set "tools=%project%\.tools"
if exist "%tools%\cargo\bin\cargo.exe" (
  set "RUSTUP_HOME=%tools%\rustup"
  set "CARGO_HOME=%tools%\cargo"
  set "PATH=%tools%\cargo\bin;%PATH%"
)
cargo %*
exit /b %errorlevel%
