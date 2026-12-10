@echo off
rem Builds Kerosene.asi with LarpCity's fixes, with Visual Studio's C++ compiler, from the source fetch.sh prepared:
rem   bash mods\kerosene-larpcity\fetch.sh <folder>
rem   mods\kerosene-larpcity\build.bat <folder>
rem The same compiler line as Kerosene's own build.bat; the ViceHook import library is made from its SDK's export list.
setlocal
set "SRC=%~1"
if "%SRC%"=="" (echo Usage: build.bat ^<folder fetch.sh filled^> & goto fail)
if not exist "%SRC%\src\main.cpp" (echo %SRC% has no Kerosene source: run fetch.sh first. & goto fail)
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
set "OUT=%~dp0build"
if not exist "%OUT%\obj" mkdir "%OUT%\obj"
set "SDK=%SRC%\sdk\vicehook"
lib /nologo /machine:x64 /def:"%SDK%\ViceHook.def" /out:"%OUT%\obj\ViceHook.lib" >nul || goto fail
rem From the source folder, as Kerosene's build.bat runs it (src\*.cpp unquoted, so cl expands it).
pushd "%SRC%" || goto fail
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /W3 /D_CRT_SECURE_NO_WARNINGS /I"%SDK%\inc" /Isrc /Fo"%OUT%\obj\\" src\*.cpp /link /NOLOGO /LIBPATH:"%OUT%\obj" ViceHook.lib user32.lib gdi32.lib /OUT:"%OUT%\Kerosene.asi"
set "CL_FAILED=%ERRORLEVEL%"
popd
if not "%CL_FAILED%"=="0" goto fail
del "%OUT%\Kerosene.exp" "%OUT%\Kerosene.lib" 2>nul
rmdir /s /q "%OUT%\obj" 2>nul
echo Built %OUT%\Kerosene.asi
exit /b 0
:fail
echo Build stopped.
exit /b 1
