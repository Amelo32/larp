@echo off
rem Performance advisor: a window beside the game with live advice on which setting to change.
rem It only reads the log in logs\ (no effect on the game). Needs Python 3 for Windows.
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"
rem Started from the scripts folder: the Larp folder is the one above.
if not exist "%LARP_ROOT%\bin\larp.exe" if exist "%LARP_ROOT%\..\bin\larp.exe" for %%I in ("%LARP_ROOT%\..") do set "LARP_ROOT=%%~fI"
set "ADVISOR=%LARP_ROOT%\tools\perf-advisor\perf_advisor.py"
where pythonw >nul 2>nul
if not errorlevel 1 (
    start "" pythonw -I "%ADVISOR%"
    exit /b 0
)
where pyw >nul 2>nul
if not errorlevel 1 (
    start "" pyw -3 -I "%ADVISOR%"
    exit /b 0
)
echo The performance advisor needs Python 3 for Windows: https://www.python.org/downloads/windows/
echo Tick "Add python.exe to PATH" while installing, then start this file again.
pause
exit /b 1
