@echo off
rem Builds FlairX and puts the packages into dist\VERSION.
rem
rem   build.cmd            the packages for Windows and Linux
rem   build.cmd windows    only those for Windows
rem   build.cmd linux      only the one for Linux
rem   build.cmd test       the tests, then all packages
rem   build.cmd publish    uploads the packages; publish-release.cmd asks for the rest
rem
rem What is missing for that is installed, after a question.
setlocal
cd /d "%~dp0"
set "WHAT=%~1"
if not defined WHAT set "WHAT=all"
for %%i in (all windows linux test publish) do if /i "%WHAT%"=="%%i" goto known
echo Use: build.cmd [all ^| windows ^| linux ^| test ^| publish]
exit /b 2

:known
rem The tools that make the packages need Visual Studio in any case.
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%;%ProgramFiles(x86)%\Microsoft Visual Studio\Installer"

call :find_vs
if defined VS goto has_vs
echo The C++ build tools of Visual Studio are missing (about 5 GB).
choice /m "Install them now"
if errorlevel 2 goto failed
winget install --id Microsoft.VisualStudio.BuildTools -e --accept-source-agreements --accept-package-agreements --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
call :find_vs
if not defined VS goto failed
:has_vs

rem The newest Visual Studio is used. It can have the linker and still not the
rem libraries for x64.
if defined LIBS goto has_libs
echo This Visual Studio has no C++ libraries for x64:
echo   "%VS%"
choice /m "Add them now"
if errorlevel 2 goto older
set "SETUP=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\setup.exe"
set "WORKLOAD=Microsoft.VisualStudio.Workload.NativeDesktop"
echo "%VS%" | find /i "BuildTools" >nul
if not errorlevel 1 set "WORKLOAD=Microsoft.VisualStudio.Workload.VCTools"
echo A few GB are downloaded now. The installer writes a long log here, which is
echo not an error. The build goes on by itself when it is done.
powershell -NoProfile -Command "$q = [char]34; Start-Process $env:SETUP -Verb RunAs -Wait -ArgumentList ('modify --installPath ' + $q + $env:VS + $q + ' --add ' + $env:WORKLOAD + ' --includeRecommended --passive --norestart')"
call :find_vs
if defined LIBS goto has_libs
echo They are still missing. Close Visual Studio, open the Visual Studio
echo Installer and add "Desktop development with C++" there, or choose Repair.
:older
if not defined OLDER goto failed
echo An older one has them.
choice /m "Use that one"
if errorlevel 2 goto failed
set "VS=%OLDER%"
:has_libs

rem So that Rust takes this one, too.
echo Using "%VS%"
call "%VS%\VC\Auxiliary\Build\vcvars64.bat" >nul
if errorlevel 1 goto failed
cd /d "%~dp0"

where rustup >nul 2>nul
if not errorlevel 1 goto has_rust
echo Rust is missing.
choice /m "Install it now"
if errorlevel 2 goto failed
winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements
where rustup >nul 2>nul
if errorlevel 1 goto failed
:has_rust

rem This one and not the default, which may be another.
set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc"
rustup toolchain install %RUSTUP_TOOLCHAIN% --profile minimal
if errorlevel 1 goto failed

if /i "%WHAT%"=="publish" goto publish
if /i not "%WHAT%"=="test" goto package
cargo test
if errorlevel 1 goto failed

:package
if /i "%WHAT%"=="linux" goto linux
cargo xtask package --target windows
if errorlevel 1 goto failed
if /i "%WHAT%"=="windows" goto done

:linux
rem Zig links the program for Linux, so no Linux is needed for that.
call :find_zig
if defined ZIG goto has_zig
echo Zig is missing. It makes the program for Linux.
choice /m "Install it now"
if errorlevel 2 goto no_linux
winget install --id zig.zig -e --accept-source-agreements --accept-package-agreements
call :find_zig
if not defined ZIG goto no_linux
:has_zig
set "CARGO_ZIGBUILD_ZIG_PATH=%ZIG%"
where cargo-zigbuild >nul 2>nul
if errorlevel 1 cargo install --locked cargo-zigbuild
if errorlevel 1 goto no_linux
rustup target add x86_64-unknown-linux-gnu
if errorlevel 1 goto no_linux
cargo xtask package --target linux
if errorlevel 1 goto no_linux

:done
echo.
set "OUT=%~dp0dist"
for /f "delims=" %%i in ('dir /b /ad /od "%~dp0dist"') do set "OUT=%~dp0dist\%%i"
echo Done. The packages are in "%OUT%":
dir /b "%OUT%"
if not defined CI start "" "%OUT%"
exit /b 0

rem What it is called with comes from publish-release.ps1.
:publish
cargo xtask publish %PUBLISH_ARGS%
exit /b %ERRORLEVEL%

:no_linux
echo.
echo There is no package for Linux. What went wrong is above.
if /i not "%WHAT%"=="linux" echo Those for Windows are ready in "%~dp0dist".
if not defined CI pause
exit /b 1

:failed
echo.
echo It did not work. What went wrong is above.
rem Started with a double click the window would be gone.
if not defined CI pause
exit /b 1

rem Right after winget it is not in the PATH of this window.
:find_zig
set "ZIG="
for %%i in (zig.exe) do set "ZIG=%%~$PATH:i"
if defined ZIG exit /b 0
for /f "delims=" %%i in ('dir /b /s "%LOCALAPPDATA%\Microsoft\WinGet\Packages\zig.exe" 2^>nul') do set "ZIG=%%i"
exit /b 0

:find_vs
rem VS: the newest one, LIBS: it has the libraries, OLDER: another that has them.
set "VS="
set "LIBS="
set "OLDER="
where vswhere >nul 2>nul
if errorlevel 1 exit /b 0
set "P=Microsoft.VisualStudio.Product"
for /f "usebackq delims=" %%i in (`vswhere -products %P%.Community %P%.Professional %P%.Enterprise %P%.BuildTools -sort -property installationPath`) do call :look_at "%%i"
exit /b 0

:look_at
set "HAS="
for /f "usebackq delims=" %%i in (`dir /b /ad "%~1\VC\Tools\MSVC" 2^>nul`) do if exist "%~1\VC\Tools\MSVC\%%i\lib\x64\libcmt.lib" set "HAS=1"
if not defined VS goto newest
if defined HAS if not defined OLDER set "OLDER=%~1"
exit /b 0
:newest
set "VS=%~1"
set "LIBS=%HAS%"
exit /b 0
