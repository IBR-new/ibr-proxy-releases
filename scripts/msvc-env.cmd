@echo off
setlocal EnableDelayedExpansion

for %%I in ("%~dp0..") do set "REPO_ROOT=%%~fI"
set "TC_ROOT=%REPO_ROOT%\.toolchain"
set "MSVC_DIR=%TC_ROOT%\msvc"

if not exist "%TC_ROOT%\cargo-home" mkdir "%TC_ROOT%\cargo-home"
if not exist "%TC_ROOT%\npm-cache" mkdir "%TC_ROOT%\npm-cache"
if not exist "%TC_ROOT%\temp" mkdir "%TC_ROOT%\temp"

set "CARGO_HOME=%TC_ROOT%\cargo-home"
set "RUSTUP_HOME=%USERPROFILE%\.rustup"
set "npm_config_cache=%TC_ROOT%\npm-cache"
set "TEMP=%TC_ROOT%\temp"
set "TMP=%TC_ROOT%\temp"

if exist "%MSVC_DIR%\devcmd.bat" (
    call "%MSVC_DIR%\devcmd.bat" >nul 2>&1
) else if exist "%MSVC_DIR%\setup_x64.bat" (
    call "%MSVC_DIR%\setup_x64.bat" >nul 2>&1
) else (
    echo [msvc-env] WARNING: Neither devcmd.bat nor setup_x64.bat found in "%MSVC_DIR%"
)

set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

%*
exit /b %ERRORLEVEL%
