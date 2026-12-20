@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

call "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat" >nul
if errorlevel 1 exit /b 1

set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

if /i "%~1"=="test" (
    cargo test --offline
    exit /b %errorlevel%
)

cargo build --release --offline
if errorlevel 1 exit /b 1

if not exist "dist" mkdir "dist"
copy /y "target\release\headset-control.exe" "dist\耳机控件.exe" >nul
if errorlevel 1 exit /b 1

echo Built dist\耳机控件.exe
exit /b 0
