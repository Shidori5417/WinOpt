@echo off
setlocal
if not "%~1"=="" goto cli
if exist "%~dp0src\WinOpt.App\bin\x64\Release\net10.0-windows10.0.19041.0\win-x64\WinOpt.exe" (
  start "" "%~dp0src\WinOpt.App\bin\x64\Release\net10.0-windows10.0.19041.0\win-x64\WinOpt.exe"
) else (
  start "" WinOpt.exe
)
exit /b
:cli
rem Kullanici-yerel .NET kurulumunu bulur ve winopt CLI'yi calistirir.
if not defined DOTNET_ROOT if exist "%LOCALAPPDATA%\Microsoft\dotnet\dotnet.exe" set "DOTNET_ROOT=%LOCALAPPDATA%\Microsoft\dotnet"
chcp 65001 >nul
"%~dp0src\WinOpt.Cli\bin\Debug\net10.0-windows10.0.19041.0\winopt.exe" %*
