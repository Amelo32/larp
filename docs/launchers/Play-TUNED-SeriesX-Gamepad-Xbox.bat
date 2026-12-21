@echo off
setlocal
title LarpCity - Series X (Xbox Gamepad, TUNED profile)
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"
rem Started from the scripts folder: the Larp folder is the one above.
if not exist "%LARP_ROOT%\bin\larp.exe" if exist "%LARP_ROOT%\..\bin\larp.exe" for %%I in ("%LARP_ROOT%\..") do set "LARP_ROOT=%%~fI"

if not exist "%LARP_ROOT%\game-dir.txt" (
    echo ERROR: game-dir.txt not found!
    echo Please run 1-Select-Game-Folder.bat first to choose your game folder.
    pause
    exit /b 1
)

rem game-dir.txt is UTF-8 (written by 1-Select-Game-Folder.bat): read it with code page 65001, then restore.
set "LARP_OLD_CP="
for /f "tokens=2 delims=:." %%c in ('chcp') do set /a "LARP_OLD_CP=%%c"
chcp 65001 >nul
set /p "LARP_GAME_DIR="<"%LARP_ROOT%\game-dir.txt"
if defined LARP_OLD_CP chcp %LARP_OLD_CP% >nul
set "LARP_GAME_DIR=%LARP_GAME_DIR:"=%"
if "%LARP_GAME_DIR:~-1%"=="\" set "LARP_GAME_DIR=%LARP_GAME_DIR:~0,-1%"
set "LARP_GAME_EXE=%LARP_GAME_DIR%\game_scarlett_master.exe"

if not exist "%LARP_GAME_EXE%" (
    echo ERROR: game_scarlett_master.exe not found at:
    echo   %LARP_GAME_EXE%
    echo Please re-run 1-Select-Game-Folder.bat and pick the correct folder.
    pause
    exit /b 1
)

if not exist "%LARP_ROOT%\cache" mkdir "%LARP_ROOT%\cache"
if not exist "%LARP_ROOT%\data" mkdir "%LARP_ROOT%\data"
if not exist "%LARP_ROOT%\logs" mkdir "%LARP_ROOT%\logs"
if not exist "%LARP_ROOT%\mods" mkdir "%LARP_ROOT%\mods"

set "LARP_CACHE_DIR=%LARP_ROOT%\cache"
set "LARP_DATA_DIR=%LARP_ROOT%\data"
set "LARP_DLSS_PATH=%LARP_ROOT%\bin\dlss"
set "LARP_FSR_PATH=%LARP_ROOT%\bin\fsr"
set "LARP_SHADER_REPLACE=%LARP_ROOT%\bin\shader-replace"
set "LARP_CONTROLS=pad"
set "LARP_PROMPTS=xbox"
set "LARP_KEYBOARD_DRIVING=0"
set "LARP_DISPLAY_MODE=borderless"
set "LARP_PRELOAD_THREADS=high"
rem TUNED: the settings this fork was tuned with (profile\settings.ini), kept in data\<title>\settings-tuned.ini.
rem Change only the upscaler percentage in F10. NVIDIA App settings: see the README.
set "LARP_SETTINGS_SET=tuned"
set "LARP_PROFILE_DIR=%LARP_ROOT%\profile"
rem The game copies the profile only when settings-tuned.ini does not exist yet. When this fork's
rem profile changes (a new version below), the old tuned file is kept as a backup and replaced.
set "LARP_PROFILE_VERSION=2026-12-12c"
set "LARP_TUNED_DIR=%LARP_DATA_DIR%\7952987A"
set "LARP_TUNED_INI=%LARP_TUNED_DIR%\settings-tuned.ini"
set "LARP_OLD_PROFILE="
set "LARP_PROFILE_UPDATED="
if exist "%LARP_TUNED_DIR%\profile-version.txt" set /p "LARP_OLD_PROFILE="<"%LARP_TUNED_DIR%\profile-version.txt"
if not "%LARP_OLD_PROFILE%"=="%LARP_PROFILE_VERSION%" (
    if not exist "%LARP_TUNED_DIR%" mkdir "%LARP_TUNED_DIR%"
    if exist "%LARP_TUNED_INI%" (
        copy /y "%LARP_TUNED_INI%" "%LARP_TUNED_INI%.before-%LARP_PROFILE_VERSION%" >nul
        del "%LARP_TUNED_INI%"
        set "LARP_PROFILE_UPDATED=1"
    )
    >"%LARP_TUNED_DIR%\profile-version.txt" echo %LARP_PROFILE_VERSION%
)
if defined LARP_PROFILE_UPDATED echo Tuned settings updated to the %LARP_PROFILE_VERSION% profile. Your previous ones: "%LARP_TUNED_INI%.before-%LARP_PROFILE_VERSION%"
set "LARP_FG_BACKEND=streamline"
set "LARP_TRIGGER_LIFT=0.15"
set "LARP_DEPTH_OF_FIELD=0"
set "LARP_HEAT_HAZE=0"
set "LARP_ULTRAWIDE=1"
set "LARP_QUAD_PREWARM=1"
set "LARP_MIP_BIAS=auto-soft"
set "LARP_EVEN_PACING=1"

rem Your own LARP_* settings: env.ini, then user.env, in the Larp folder (one NAME=value
rem per line, no spaces around "="), read last so they win. Updates never replace them.
for %%F in (env.ini user.env) do if exist "%LARP_ROOT%\%%F" for /f "usebackq tokens=1,* delims==" %%A in (`findstr /b /i "LARP_" "%LARP_ROOT%\%%F"`) do set "%%A=%%B"

echo Starting Larp (Series X, Xbox Gamepad)...
echo Game:     %LARP_GAME_DIR%
echo Mode:     Xbox Gamepad (A/B/X/Y prompts, mouse cursor free)
echo Data:     %LARP_DATA_DIR%
echo Cache:    %LARP_CACHE_DIR%
echo In-game:  F10 = Settings, F9 = Overlay, F7 = 1st-Person, Alt+Enter = Fullscreen
echo.

pushd "%LARP_ROOT%"
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$log = Join-Path (Join-Path $env:LARP_ROOT 'logs') ('larp-seriesx-xbox-tuned-{0:yyyyMMdd-HHmmss}.log' -f (Get-Date)); Write-Host ('Log: ' + $log); & (Join-Path $env:LARP_ROOT 'bin\larp.exe') run $env:LARP_GAME_EXE --console series-x --execute 2>&1 | Tee-Object -LiteralPath $log; exit $LASTEXITCODE"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" (
    echo.
    echo Larp ended with code %RC%. Bundling the logs for a bug report:
    "%LARP_ROOT%\bin\larp.exe" zip-logs
    echo Attach the zip named above to your report. Review it for personal information first.
    pause
)
exit /b %RC%