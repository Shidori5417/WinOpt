@echo off
setlocal
set "WINOPT_DIR=%~dp0"
if not exist "%WINOPT_DIR%winopt-cli.exe" set "WINOPT_DIR=%~dp0target\release\"
if not exist "%WINOPT_DIR%winopt-cli.exe" set "WINOPT_DIR=%~dp0target\debug\"
if not exist "%WINOPT_DIR%winopt-cli.exe" (
  echo cargo build --manifest-path "%~dp0Cargo.toml" --bins
  exit /b 1
)
if /i "%~1"=="--ui" goto gui
if /i "%~1"=="--ui-preview" goto gui
if /i "%~1"=="--warp" goto gui
if not "%~1"=="" goto cli
:gui
start "" "%WINOPT_DIR%winopt.exe" %*
exit /b
:cli
chcp 65001 >nul
"%WINOPT_DIR%winopt-cli.exe" %*
exit /b %ERRORLEVEL%
