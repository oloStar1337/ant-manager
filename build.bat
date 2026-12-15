@echo off
chcp 65001 >nul
cd /d "%~dp0"
for /f "delims=" %%F in ('powershell -NoProfile -Command "('--remap-path-prefix=' + $env:USERPROFILE + '\.cargo\registry\src=/cargo') + [char]0x1f + ('--remap-path-prefix=' + (Get-Location).Path + '=/src')"') do set "CARGO_ENCODED_RUSTFLAGS=%%F"
cargo +stable-x86_64-pc-windows-gnu build --release || (pause & exit /b 1)
powershell -NoProfile -ExecutionPolicy Bypass -File "tools\embed-icon.ps1" || (pause & exit /b 1)
if /i "%~1"=="release" (
    if not exist "release" mkdir "release"
    copy /y "target\release\AntManager.exe" "release\AntManager.exe" >nul || (pause & exit /b 1)
    powershell -NoProfile -ExecutionPolicy Bypass -Command "Compress-Archive -Path 'target\release\AntManager.exe','README.md','README.ru.md','LICENSE' -DestinationPath 'release\AntManager-v0.6.1-win32-x64.zip' -Force" || (pause & exit /b 1)
    echo Готово: release\AntManager.exe и release\AntManager-v0.6.1-win32-x64.zip
)
