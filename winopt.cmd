@echo off
rem Kullanici-yerel .NET kurulumunu bulur ve winopt CLI'yi calistirir.
if not defined DOTNET_ROOT if exist "%LOCALAPPDATA%\Microsoft\dotnet\dotnet.exe" set "DOTNET_ROOT=%LOCALAPPDATA%\Microsoft\dotnet"
chcp 65001 >nul
"%~dp0src\WinOpt.Cli\bin\Debug\net10.0-windows10.0.19041.0\winopt.exe" %*
