@echo off
setlocal
if not "%~1"=="" goto cli
start "" WinOpt.exe
exit /b
:cli
rem Kullanici-yerel .NET kurulumunu bulur ve winopt CLI'yi calistirir.
if not defined DOTNET_ROOT if exist "%LOCALAPPDATA%\Microsoft\dotnet\dotnet.exe" set "DOTNET_ROOT=%LOCALAPPDATA%\Microsoft\dotnet"
chcp 65001 >nul
if exist "%~dp0src\WinOpt.Cli\bin\Release\net10.0-windows10.0.19041.0\winopt.exe" (
  "%~dp0src\WinOpt.Cli\bin\Release\net10.0-windows10.0.19041.0\winopt.exe" %*
  exit /b
)
"%~dp0src\WinOpt.Cli\bin\Debug\net10.0-windows10.0.19041.0\winopt.exe" %*
