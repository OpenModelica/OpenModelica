@echo off
REM Puts a MinGW compiler for the UCRT and its make first on the PATH, for the
REM clang target of an MSVC omc: MSYS2 CLANG64 or UCRT64 under OMDEV or
REM %SystemDrive%\msys64, else a compiler on the PATH such as llvm-mingw.
REM Called by Compile.bat, and by omc before running cmake for an FMU.
REM
REM Arguments
REM 1 compiler (clang|gcc), clang if omitted; gcc stands in for a missing clang
REM 2 cmake, to also need cmake and mingw32-make
REM
REM Sets MINGW_BIN, CC to the compiler it found and MINGW_MAKE. Exits with 1,
REM 2 or 3, saying so, when it finds no compiler, make or cmake.
set CC=%~1
if not defined CC set CC=clang
set SEARCHED=%CC%.exe
call :FIND %CC%
if not defined MINGW_BIN if /I "%CC%"=="clang" (
  set CC=gcc
  set SEARCHED=clang.exe and gcc.exe
  call :FIND gcc
)
set PKG=mingw-w64-ucrt-x86_64
if /I "%MINGW_BIN:~-11%"=="clang64\bin" set PKG=mingw-w64-clang-x86_64
set USERSGUIDE=https://openmodelica.org/doc/OpenModelicaUsersGuide/latest
if exist "%~dp0usersguide-url.txt" set /p USERSGUIDE=<"%~dp0usersguide-url.txt"
if not defined MINGW_BIN goto :NO_COMPILER
set MAKES=mingw32-make.exe make.exe
if /I "%~2"=="cmake" set MAKES=mingw32-make.exe
set MINGW_MAKE=
if exist "%MINGW_BIN%\mingw32-make.exe" set "MINGW_MAKE=%MINGW_BIN%\mingw32-make.exe"
for %%I in (%MAKES%) do if not defined MINGW_MAKE set "MINGW_MAKE=%%~$PATH:I"
if not defined MINGW_MAKE goto :NO_MAKE
set "PATH=%MINGW_BIN%;%PATH%"
if /I not "%~2"=="cmake" exit /b 0
where cmake.exe >NUL 2>&1 || goto :NO_CMAKE
exit /b 0

:NO_COMPILER
echo No MinGW compiler for the UCRT found: searched %SEARCHED% in MSYS2 CLANG64 and UCRT64
echo under %SystemDrive%\msys64 and OMDEV, and on the PATH. Install MSYS2 from https://www.msys2.org,
echo and in the MSYS2 UCRT64 shell: pacman -S %PKG%-clang %PKG%-make %PKG%-cmake
echo See %USERSGUIDE%/introduction.html#c-compilers-on-windows
exit /b 1

:NO_MAKE
echo Found %MINGW_BIN%\%CC%.exe, but no mingw32-make.exe there or on the PATH.
echo In MSYS2: pacman -S %PKG%-make
echo See %USERSGUIDE%/introduction.html#c-compilers-on-windows
exit /b 2

:NO_CMAKE
echo Found %MINGW_BIN%\%CC%.exe, but no cmake.exe there or on the PATH.
echo In MSYS2: pacman -S %PKG%-cmake
echo See %USERSGUIDE%/introduction.html#c-compilers-on-windows
exit /b 3

REM Set MINGW_BIN to the directory of the MinGW compiler %1 for the UCRT, or
REM clear it. The environments of MSYS2 that use the UCRT come first.
:FIND
set MINGW_BIN=
for %%R in ("%OMDEV%\tools\msys" "%SystemDrive%\msys64") do (
  for %%E in (clang64 ucrt64) do (
    if not defined MINGW_BIN if exist "%%~R\%%E\bin\%1.exe" set "MINGW_BIN=%%~R\%%E\bin"
  )
)
if defined MINGW_BIN exit /b 0
for %%I in (%1.exe) do set "MINGW_BIN=%%~dp$PATH:I"
if not defined MINGW_BIN exit /b 0
set "MINGW_BIN=%MINGW_BIN:~0,-1%"
REM A clang for MSVC, e.g. that of Visual Studio, does not take MinGW flags.
"%MINGW_BIN%\%1.exe" -dumpmachine 2>NUL | findstr /C:"-mingw32" /C:"-windows-gnu" >NUL || set MINGW_BIN=
exit /b 0
