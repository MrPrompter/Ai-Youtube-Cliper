@echo off
setlocal
title AI YouTube Cliper (Tauri v2 Dev)
cd /d "%~dp0"

set "PATH=C:\Program Files\nodejs;%USERPROFILE%\.cargo\bin;%PATH%"

if not exist "node_modules" (
    echo Installing frontend dependencies...
    call npm install
    if errorlevel 1 (
        pause
        exit /b %errorlevel%
    )
)

REM Stop any previous AI YouTube Cliper instance or stale Vite server holding port 1420
taskkill /F /IM yttcliper.exe >nul 2>&1
for /f "tokens=5" %%a in ('netstat -ano ^| findstr ":1420 " ^| findstr "LISTENING"') do (
    taskkill /F /PID %%a >nul 2>&1
)

REM Clear Vite pre-bundle cache so UI changes always load fresh
if exist "node_modules\.vite" rmdir /s /q "node_modules\.vite" >nul 2>&1

echo Launching AI YouTube Cliper in Tauri v2 dev mode...
call npm run tauri dev
if errorlevel 1 pause
