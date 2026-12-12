@echo off
rem Builds MissionSkipper.asi with Visual Studio's C++ compiler (double-click, or run from a prompt). Then copy it next
rem to Kerosene.asi in the Larp\mods folder. `build.bat test` also builds and runs the tests against a fake ViceHook.
setlocal
cd /d "%~dp0"
where cl >nul 2>&1 && goto have_cl
set "VCVARS="
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" goto no_vs
"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath > "%TEMP%\mission-skipper-vs.txt"
for /f "usebackq delims=" %%I in ("%TEMP%\mission-skipper-vs.txt") do set "VCVARS=%%I\VC\Auxiliary\Build\vcvars64.bat"
del "%TEMP%\mission-skipper-vs.txt" 2>nul
:no_vs
if not defined VCVARS echo Visual Studio's C++ compiler was not found: install "Desktop development with C++".& exit /b 1
call "%VCVARS%" >nul
where cl >nul 2>&1 || (echo cl.exe is still not available.& exit /b 1)
:have_cl
if "%OUT%"=="" set "OUT=%~dp0build"
if not exist "%OUT%" mkdir "%OUT%"
set "KERO=..\gg-extras\third_party"
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /W3 /I%KERO% /Ithird_party mission_skipper.cpp /Fo:"%OUT%\\" /Fe:"%OUT%\MissionSkipper.asi" /link /NOLOGO || exit /b 1
del "%OUT%\mission_skipper.obj" "%OUT%\MissionSkipper.exp" "%OUT%\MissionSkipper.lib" 2>nul
echo Built %OUT%\MissionSkipper.asi
if /i not "%~1"=="test" exit /b 0
set "T=%OUT%\test"
if exist "%T%" rmdir /s /q "%T%"
mkdir "%T%\larp\mods"
cl /nologo /std:c++17 /O2 /EHsc /MT /LD test\fakehook.cpp /Fo:"%T%\\" /Fe:"%T%\larp\mods\ViceHook.dll" /link /NOLOGO || exit /b 1
cl /nologo /std:c++17 /EHsc /MT /I%KERO% test\host.cpp /Fo:"%T%\\" /Fe:"%T%\host.exe" /link /NOLOGO || exit /b 1
"%T%\host.exe" "%T%\larp" "%OUT%\MissionSkipper.asi" || exit /b 1
powershell -NoProfile -ExecutionPolicy Bypass -File test\restore-test.ps1 -Work "%T%\restore" || exit /b 1
