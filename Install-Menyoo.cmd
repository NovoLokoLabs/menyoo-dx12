@echo off
title Menyoo DX12 - Universal Installer
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install.ps1" -Interactive
if errorlevel 1 (
    echo.
    echo Installer stopped with an error. Check the message above.
)
echo.
pause
