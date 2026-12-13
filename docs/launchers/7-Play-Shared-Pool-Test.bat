@echo off
setlocal
title LarpCity - shared render-target memory test
rem The game's temporary render targets share memory as on the console (LARP_ALIAS_SHARE=1):
rem about 2 GB less video memory on a 16 GB card, so far textures are not thinned when other
rem programs hold part of the card. Also logs the GPU's time by pass (LARP_CARD_TIMES=1).
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"
rem Started from the scripts folder: the Larp folder is the one above.
if not exist "%LARP_ROOT%\LarpLauncher.exe" if exist "%LARP_ROOT%\..\LarpLauncher.exe" for %%I in ("%LARP_ROOT%\..") do set "LARP_ROOT=%%~fI"
set "LARP_ALIAS_SHARE=1"
set "LARP_CARD_TIMES=1"
start "" "%LARP_ROOT%\LarpLauncher.exe"
