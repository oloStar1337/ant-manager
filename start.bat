@echo off
chcp 65001 >nul
cd /d "%~dp0"
if not exist "target\release\AntManager.exe" (
    echo AntManager.exe не найден. Соберите проект: cargo build --release
    pause
    exit /b 1
)
start "" "target\release\AntManager.exe"
