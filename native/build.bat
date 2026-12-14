@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

call "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
if errorlevel 1 exit /b 1

if not exist "app.ico" (
    python make_icon.py
    if errorlevel 1 exit /b 1
)

if not exist "..\dist" mkdir "..\dist"

rc.exe /nologo /c65001 app.rc
if errorlevel 1 exit /b 1

cl.exe /nologo /std:c++20 /utf-8 /EHsc /bigobj /O2 /Os /GL /Gy /MD /DNDEBUG ^
  /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX ^
  /I"src" ^
  src\main.cpp src\util.cpp src\pnp_discover.cpp src\protocol_aivs.cpp ^
  src\bt_link.cpp src\audio_wasapi.cpp src\smtc_ble.cpp src\ui_icons.cpp src\ui_glass.cpp ^
  app.res ^
  /link /LTCG /OPT:REF /OPT:ICF /SUBSYSTEM:WINDOWS /OUT:"..\dist\耳机控件.exe" ^
  user32.lib gdi32.lib shell32.lib advapi32.lib ole32.lib uuid.lib comctl32.lib ^
  dwmapi.lib d2d1.lib dwrite.lib windowscodecs.lib ws2_32.lib cfgmgr32.lib windowsapp.lib delayimp.lib /DELAYLOAD:d2d1.dll /DELAYLOAD:dwrite.dll
set "ERR=%errorlevel%"

del /q *.obj app.res 2>nul
exit /b %ERR%
