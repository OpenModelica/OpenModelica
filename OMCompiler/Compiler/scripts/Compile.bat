@echo off
REM Builds the C code OpenModelica generated for a model, on Windows.
REM Called by CevalScript.compileModel and by OMEdit.
REM
REM Arguments
REM 1 fileprefix
REM 2 target (gcc|msvc|wsl)
REM 3 platform (ucrt64|mingw64|msvc64|msvc32)
REM 4 serial/parallel
REM 5 linkType (dynamic|static)
REM 6 number of processors
REM 7 LOGGING 0/1
REM
REM The target says which makefile dialect omc generated: "gcc" is a GNU
REM makefile for mingw32-make, "msvc" an nmake one, "wsl" a GNU makefile for
REM Linux that is built in WSL. Set OMC_TOOLCHAIN=clang-cl to build the msvc
REM target with clang-cl rather than cl. The gcc target of an MSVC omc
REM (platform msvc64) uses MinGW compilers for the UCRT: MSYS2 CLANG64 or
REM UCRT64, or llvm-mingw on the PATH. When a toolchain is missing, it lists
REM the ways to build that the installation has.
if not "%5"=="" (set LINK_TYPE=%5) else (set LINK_TYPE=dynamic)
if not "%6"=="" (set NUM_PROCS=%6) else (set NUM_PROCS=%NUMBER_OF_PROCESSORS%)
if not "%7"=="" (set LOGGING=%7) else (set LOGGING=1)
set OM_PLATFORM=%3
REM Clear all environment variables that may interfere during compile and link phases.
set GCC_EXEC_PREFIX=
set CPLUS_INCLUDE_PATH=
set C_INCLUDE_PATH=
set LIBRARY_PATH=
set OLD_PATH=%PATH%
set RESULT=1
set CC_OVERRIDE=
for %%I in ("%OPENMODELICAHOME%") do set OPENMODELICAHOME=%%~sI
for %%I in ("%CD%") do set CURRENT_DIR=%%~sI
REM The MinGW branch cd's away, so name the log absolutely.
set LOGFILE=%CURRENT_DIR%\%1.log
set MAKEFILE=%1.makefile
set USERSGUIDE=https://openmodelica.org/doc/OpenModelicaUsersGuide/latest
if exist "%~dp0usersguide-url.txt" set /p USERSGUIDE=<"%~dp0usersguide-url.txt"

if /I "%2"=="wsl"    goto :WSL
if /I "%2"=="msvc"   goto :MSVC
if /I "%2"=="msvc10" goto :MSVC
if /I "%2"=="msvc12" goto :MSVC
if /I "%2"=="msvc13" goto :MSVC
if /I "%2"=="msvc15" goto :MSVC
if /I "%2"=="msvc19" goto :MSVC
goto :MINGW

REM ---------------------------------------------------------------- MinGW ---
REM An OMDev or OpenModelica installation ships its toolchain under
REM tools\msys\<platform>; a stand-alone MSYS2 is used through the PATH.
:MINGW
if /I "%OM_PLATFORM:~0,4%"=="msvc" goto :MINGW_UCRT
set MINGW=%OPENMODELICAHOME%\tools\msys\%OM_PLATFORM%
if not "%OMDEV%"=="" set MINGW=%OMDEV%\tools\msys\%OM_PLATFORM%
set MINGW_MAKE=
if not exist "%MINGW%\bin\mingw32-make.exe" goto :MINGW_ON_PATH
cd /D "%MINGW%\bin"
set PATH=%CD%;%CD%\..\..\usr\bin;
cd /D "%CURRENT_DIR%"
set MINGW_MAKE=%MINGW%\bin\mingw32-make.exe
goto :MINGW_BUILD

:MINGW_ON_PATH
for %%I in (mingw32-make.exe) do set MINGW_MAKE=%%~$PATH:I
if "%MINGW_MAKE%"=="" for %%I in (make.exe) do set MINGW_MAKE=%%~$PATH:I
if "%MINGW_MAKE%"=="" goto :NO_MINGW

:MINGW_BUILD
set ADDITIONAL_ARGS=
if "%4"=="parallel" set ADDITIONAL_ARGS=-j%NUM_PROCS%
call :RUN "%MINGW_MAKE%" -w -f %MAKEFILE% OMC_LDFLAGS_LINK_TYPE=%LINK_TYPE% %CC_OVERRIDE% %ADDITIONAL_ARGS%
goto :Final

:NO_MINGW
call :FAIL No MinGW toolchain found: searched %MINGW%\bin\mingw32-make.exe and the PATH.
call :ALTERNATIVES
goto :Final

REM An MSVC omc links its own runtime, which uses the UCRT, as toolchain.txt
REM says. The compiler is the CC of the makefile, clang unless set otherwise;
REM gcc stands in for clang when there is none.
:MINGW_UCRT
set MAKE_CC=
for /f "tokens=2 delims== " %%A in ('findstr /B /C:"CC=" "%MAKEFILE%"') do if not defined MAKE_CC set MAKE_CC=%%~nA
if not defined MAKE_CC set MAKE_CC=clang
set CC_OVERRIDE=
call :FIND_MINGW_UCRT %MAKE_CC%
if not defined MINGW_BIN if /I "%MAKE_CC%"=="clang" (
  call :FIND_MINGW_UCRT gcc
  set CC_OVERRIDE=CC=gcc CXX=g++
)
if not defined MINGW_BIN goto :NO_MINGW_UCRT
set MINGW_MAKE=
if exist "%MINGW_BIN%\mingw32-make.exe" set "MINGW_MAKE=%MINGW_BIN%\mingw32-make.exe"
for %%I in (mingw32-make.exe make.exe) do if not defined MINGW_MAKE set "MINGW_MAKE=%%~$PATH:I"
if not defined MINGW_MAKE goto :NO_MINGW_UCRT_MAKE
set "PATH=%MINGW_BIN%;%PATH%"
goto :MINGW_BUILD

:NO_MINGW_UCRT
call :FAIL No MinGW compiler for the UCRT found: searched %MAKE_CC%.exe in MSYS2 CLANG64
call :FAIL and UCRT64 under %SystemDrive%\msys64 and OMDEV, and on the PATH.
call :ALTERNATIVES
goto :Final

:NO_MINGW_UCRT_MAKE
call :FAIL Found %MINGW_BIN%\%MAKE_CC%.exe, but no mingw32-make.exe there or on the PATH.
call :FAIL In MSYS2, install the make package of the environment, e.g.
call :FAIL pacman -S mingw-w64-ucrt-x86_64-make
call :ALTERNATIVES
goto :Final

REM ----------------------------------------------------------------- MSVC ---
:MSVC
call "%~dp0msvc_env.bat" %OM_PLATFORM% > NUL
if errorlevel 1 goto :NO_MSVC
set MAKE=
set MAKEFLAGS=
set OMC_CC=cl
if /I "%OMC_TOOLCHAIN%"=="clang-cl" set OMC_CC=clang-cl
call :RUN nmake /nologo /f %MAKEFILE% CC=%OMC_CC% CXX=%OMC_CC%
goto :Final

:NO_MSVC
call :FAIL No Visual Studio with the C++ toolset found.
call :ALTERNATIVES
goto :Final

REM ------------------------------------------------------------------ WSL ---
:WSL
where wsl.exe >nul 2>&1
if errorlevel 1 goto :NO_WSL
set ADDITIONAL_ARGS=1
if "%4"=="parallel" set ADDITIONAL_ARGS=%NUM_PROCS%
call :RUN wsl.exe --cd "%~dp0." --exec sh wsl-build.sh make "%CD%" %MAKEFILE% %ADDITIONAL_ARGS%
goto :Final

:NO_WSL
call :FAIL wsl.exe not found.
call :ALTERNATIVES
goto :Final

REM ------------------------------------------------------------------------
:Final
set PATH=%OLD_PATH%
set OLD_PATH=
@%COMSPEC% /C exit %RESULT%
EXIT /B %ERRORLEVEL%

REM Run the build, honouring LOGGING, and leave its exit code in RESULT.
:RUN
if "%LOGGING%"=="1" (
  %* >> "%LOGFILE%" 2>&1
) else (
  %*
)
set RESULT=%ERRORLEVEL%
if "%LOGGING%"=="1" echo RESULT: %RESULT% >> "%LOGFILE%"
EXIT /B 0

REM Set MINGW_BIN to the directory of the MinGW compiler %1 for the UCRT, or
REM clear it. The environments of MSYS2 that use the UCRT come first.
:FIND_MINGW_UCRT
set MINGW_BIN=
for %%R in ("%OMDEV%\tools\msys" "%SystemDrive%\msys64") do (
  for %%E in (clang64 ucrt64) do (
    if not defined MINGW_BIN if exist "%%~R\%%E\bin\%1.exe" set "MINGW_BIN=%%~R\%%E\bin"
  )
)
if defined MINGW_BIN EXIT /B 0
for %%I in (%1.exe) do set "MINGW_BIN=%%~dp$PATH:I"
if not defined MINGW_BIN EXIT /B 0
set "MINGW_BIN=%MINGW_BIN:~0,-1%"
REM A clang for MSVC, e.g. that of Visual Studio, does not take MinGW flags.
"%MINGW_BIN%\%1.exe" -dumpmachine 2>NUL | findstr /C:"-mingw32" /C:"-windows-gnu" >NUL || set MINGW_BIN=
EXIT /B 0

REM The ways to build that this installation has, and what each needs.
:ALTERNATIVES
set ALT_MSVC=
if /I "%OM_PLATFORM:~0,4%"=="msvc" set ALT_MSVC=1
set ALT_WSL=
if defined ALT_MSVC set ALT_WSL=missing
for %%A in (x86_64 aarch64) do if exist "%OPENMODELICAHOME%\lib\%%A-linux-gnu\omc\toolchain.txt" set ALT_WSL=installed
call :FAIL This OpenModelica can build the model in these ways. Select one with the omc flag,
call :FAIL or in OMEdit with Tools, Options, Simulation, Target Build:
if defined ALT_MSVC call :FAIL - --target=msvc: Visual Studio or the Build Tools for Visual Studio, with the workload Desktop development with C++.
if defined ALT_MSVC call :FAIL - --target=gcc: MSYS2 from https://www.msys2.org. In the MSYS2 UCRT64 shell: pacman -S mingw-w64-ucrt-x86_64-clang mingw-w64-ucrt-x86_64-make
if not defined ALT_MSVC call :FAIL - --target=gcc: the MinGW toolchain in tools\msys of the OpenModelica installation, or that of OMDEV.
if "%ALT_WSL%"=="installed" call :FAIL - --target=wsl: WSL with make and clang, and cmake for FMUs. In PowerShell: wsl --install Ubuntu. In Ubuntu: sudo apt install make clang cmake
if "%ALT_WSL%"=="missing" call :FAIL - --target=wsl: the component Linux runtime for WSL of the OpenModelica installer, and WSL with make and clang, and cmake for FMUs. In PowerShell: wsl --install Ubuntu. In Ubuntu: sudo apt install make clang cmake
if exist "%OPENMODELICAHOME%\lib\wasm32-wasip1" call :FAIL - --simCodeTarget=wasm-jit: no C compiler. In OMEdit: Target Language wasm-jit.
call :FAIL See %USERSGUIDE%/introduction.html#c-compilers-on-windows
EXIT /B 0

REM Report a setup problem where omc will find it: the model's .log file.
:FAIL
echo %*
if "%LOGGING%"=="1" echo %*>> "%LOGFILE%"
set RESULT=1
EXIT /B 0
