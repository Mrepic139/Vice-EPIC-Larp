@echo off
rem Builds GG-Extras.asi with Visual Studio's C++ compiler (double-click, or run from a prompt). Then copy
rem GG-Extras.asi next to Kerosene.asi in LarpCity's Larp\mods folder. Nothing else is needed: the ViceHook import
rem library is made here from third_party\ViceHook-imports.def.
setlocal
cd /d "%~dp0"
echo %CMDCMDLINE% | findstr /I /C:"/c " >nul && set "PAUSE_AT_END=1"
rem CI (GitHub Actions sets CI=true) never waits for a key.
if defined CI set "PAUSE_AT_END="
where cl >nul 2>&1 && goto have_cl
set "VCVARS="
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" goto no_vswhere
setlocal EnableDelayedExpansion
for /f "usebackq delims=" %%I in (`""!VSWHERE!" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath"`) do if exist "%%I\VC\Auxiliary\Build\vcvars64.bat" set "VCVARS=%%I\VC\Auxiliary\Build\vcvars64.bat"
endlocal & set "VCVARS=%VCVARS%"
:no_vswhere
if not defined VCVARS (echo Visual Studio's C++ compiler was not found: install "Desktop development with C++", or run this from an x64 Native Tools prompt. & goto fail)
call "%VCVARS%" >nul
where cl >nul 2>&1 || (echo cl.exe is still not available. & goto fail)
:have_cl
if "%OUT%"=="" set "OUT=%~dp0build"
if not exist "%OUT%" mkdir "%OUT%"
lib /nologo /machine:x64 /def:third_party\ViceHook-imports.def /out:"%OUT%\ViceHook.lib" >nul || goto fail
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /W4 /D_CRT_SECURE_NO_WARNINGS /Ithird_party /I..\..\include gg_extras.cpp /Fo:"%OUT%\\" /Fe:"%OUT%\GG-Extras.asi" /link /NOLOGO "%OUT%\ViceHook.lib" user32.lib
if errorlevel 1 goto fail
del "%OUT%\gg_extras.obj" "%OUT%\GG-Extras.exp" "%OUT%\GG-Extras.lib" "%OUT%\ViceHook.lib" "%OUT%\ViceHook.exp" 2>nul
echo Built %OUT%\GG-Extras.asi
goto done
:fail
echo Build stopped.
set "FAILED=1"
:done
if defined PAUSE_AT_END pause
if defined FAILED exit /b 1
exit /b 0
