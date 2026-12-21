@echo off
rem Builds GG-Police.asi with Visual Studio's C++ compiler (double-click, or run from a prompt). Then copy
rem GG-Police.asi next to Kerosene.asi in LarpCity's Larp\mods folder (or add it from the launcher's Mods page).
rem It shares GG Extras' headers (..\gg-extras). `build.bat test` also builds and runs the tests (no game needed): the
rem addon against a fake ViceHook and a fake Kerosene, once as stock Kerosene and once with the LarpCity bridge.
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
lib /nologo /machine:x64 /def:..\gg-extras\third_party\ViceHook-imports.def /out:"%OUT%\ViceHook.lib" >nul || goto fail
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /W4 /D_CRT_SECURE_NO_WARNINGS /I..\gg-extras /I..\gg-extras\third_party /I..\..\include gg_police.cpp /Fo:"%OUT%\\" /Fe:"%OUT%\GG-Police.asi" /link /NOLOGO "%OUT%\ViceHook.lib"
if errorlevel 1 goto fail
del "%OUT%\gg_police.obj" "%OUT%\GG-Police.exp" "%OUT%\GG-Police.lib" "%OUT%\ViceHook.lib" "%OUT%\ViceHook.exp" 2>nul
echo Built %OUT%\GG-Police.asi
if /i not "%~1"=="test" goto done
set "T=%OUT%\test"
if exist "%T%" rmdir /s /q "%T%"
mkdir "%T%"
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 ..\gg-extras\test\fakehook.cpp /Fo:"%T%\\" /Fe:"%T%\ViceHook.dll" /link /NOLOGO || goto fail
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /I..\gg-extras /I..\gg-extras\third_party ..\gg-extras\test\fakekerosene.cpp /Fo:"%T%\\" /Fe:"%T%\Kerosene.asi" /link /NOLOGO || goto fail
cl /nologo /std:c++17 /O2 /EHsc /MT /utf-8 /D_CRT_SECURE_NO_WARNINGS /I..\gg-extras /I..\gg-extras\third_party /I..\..\include test\host.cpp /Fo:"%T%\\" /Fe:"%T%\host.exe" /link /NOLOGO || goto fail
"%T%\host.exe" "%T%" "%OUT%\GG-Police.asi" || goto fail
"%T%\host.exe" "%T%" "%OUT%\GG-Police.asi" bridge || goto fail
echo GG Police tests passed.
goto done
:fail
echo Build stopped.
set "FAILED=1"
:done
if defined PAUSE_AT_END pause
if defined FAILED exit /b 1
exit /b 0
