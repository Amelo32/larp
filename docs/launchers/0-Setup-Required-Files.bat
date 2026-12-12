@echo off
setlocal
title LarpCity - download required NVIDIA and DirectX files
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"
rem Started from the scripts folder: the Larp folder is the one above.
if not exist "%LARP_ROOT%\bin\larp.exe" if exist "%LARP_ROOT%\..\bin\larp.exe" for %%I in ("%LARP_ROOT%\..") do set "LARP_ROOT=%%~fI"
echo Downloads NVIDIA DLSS 310.9.16, NVIDIA Streamline 2.14.16 and the DirectX 12 Agility SDK 1.621.0
echo from github.com/NVIDIA and nuget.org (about 410 MB), checks their signatures and puts them in bin\.
echo.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%LARP_ROOT%\setup-required-files.ps1" -Root "%LARP_ROOT%"
set "RC=%ERRORLEVEL%"
pause
exit /b %RC%
