@echo off
rem One click: the newest pre-release becomes the stable release of its version
rem (fork-v1.6.0-pre.5 -> fork-v1.6.0), with its description. It asks you to type YES first.
rem promote-pre.bat -DryRun  checks everything and changes nothing.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0promote-pre.ps1" %*
pause
