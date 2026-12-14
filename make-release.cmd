@echo off
setlocal EnableExtensions DisableDelayedExpansion
chcp 65001 >nul

rem ============================================================
rem  CONFIG - edit paths here if the layout changes
rem ============================================================
set "PROJECT_ROOT=%~dp0"

set "APP_PROJECT=%PROJECT_ROOT%FlairX-Mod-Manager\FlairX-Mod-Manager.csproj"
set "LAUNCHER_PROJECT=%PROJECT_ROOT%FlairX-Mod-Manager Launcher\FlairX Mod Manager Launcher.csproj"

rem Root that contains one or more release folders (net11.0-windows*).
set "APP_RELEASE_ROOT=%PROJECT_ROOT%FlairX-Mod-Manager\bin\x64\Release"
set "APP_TFM_GLOB=net11.0-windows*"

rem Latest launcher publish folder.
set "LAUNCHER_PUBLISH=%PROJECT_ROOT%FlairX-Mod-Manager Launcher\bin\Release\net11.0\win-x64\publish"
set "LAUNCHER_NAME=FlairX Mod Manager Launcher.exe"

rem Output files (created in the project root).
set "OUTPUT_ZIP=%PROJECT_ROOT%FlairX Mod Manager.zip"
set "OUTPUT_SHA=%PROJECT_ROOT%FlairX Mod Manager.zip.sha256"

rem Build tools.
set "DOTNET=dotnet"
set "NANAZIP=%LOCALAPPDATA%\Microsoft\WindowsApps\NanaZipC.exe"
rem ============================================================

"%DOTNET%" --version >nul 2>&1
if errorlevel 1 (
    echo [ERROR] dotnet was not found in PATH.
    goto :fail
)

if not exist "%APP_PROJECT%" (
    echo [ERROR] App project not found:
    echo         %APP_PROJECT%
    goto :fail
)
if not exist "%LAUNCHER_PROJECT%" (
    echo [ERROR] Launcher project not found:
    echo         %LAUNCHER_PROJECT%
    goto :fail
)

echo [1/6] Building application...
"%DOTNET%" build "%APP_PROJECT%" -c Release -p:Platform=x64 --nologo -v minimal
if errorlevel 1 (
    echo [ERROR] Application build failed.
    goto :fail
)

echo [2/6] Publishing launcher...
"%DOTNET%" publish "%LAUNCHER_PROJECT%" -c Release -p:PublishSingleFile=true -r win-x64 --self-contained true --nologo -v minimal
if errorlevel 1 (
    echo [ERROR] Launcher publish failed.
    goto :fail
)

set "APP_RELEASE="
for /f "delims=" %%D in ('dir /b /ad /o-d "%APP_RELEASE_ROOT%\%APP_TFM_GLOB%" 2^>nul') do (
    if exist "%APP_RELEASE_ROOT%\%%D\win-x64\FlairX Mod Manager.exe" (
        set "APP_RELEASE=%APP_RELEASE_ROOT%\%%D\win-x64"
        goto :app_found
    )
)
:app_found

if not defined APP_RELEASE (
    echo [ERROR] No release build found under:
    echo         %APP_RELEASE_ROOT%\%APP_TFM_GLOB%\win-x64
    goto :fail
)

set "LAUNCHER_EXE=%LAUNCHER_PUBLISH%\%LAUNCHER_NAME%"
if not exist "%LAUNCHER_EXE%" (
    echo [ERROR] Launcher not found:
    echo         %LAUNCHER_EXE%
    goto :fail
)

if not exist "%NANAZIP%" (
    for /f "delims=" %%N in ('where NanaZipC.exe 2^>nul') do set "NANAZIP=%%N"
)
if not exist "%NANAZIP%" (
    echo [ERROR] NanaZipC.exe not found.
    echo         Install NanaZip or set NANAZIP at the top of this file.
    goto :fail
)

echo [3/6] Release: %APP_RELEASE%
echo [3/6] Launcher: %LAUNCHER_EXE%

set "STAGING=%TEMP%\FlairX-Release-%RANDOM%%RANDOM%"
mkdir "%STAGING%\app" >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Cannot create staging directory: %STAGING%
    goto :fail
)

echo [4/6] Copying application files...
robocopy "%APP_RELEASE%" "%STAGING%\app" /E /XD "FlairX Mod Manager.exe.WebView2" /R:1 /W:1 /NFL /NDL /NJH /NJS /NP >nul
if errorlevel 8 (
    echo [ERROR] robocopy failed while copying application files.
    goto :fail
)

copy /Y "%LAUNCHER_EXE%" "%STAGING%\%LAUNCHER_NAME%" >nul
if errorlevel 1 (
    echo [ERROR] Could not copy launcher.
    goto :fail
)

if exist "%OUTPUT_ZIP%" del /f /q "%OUTPUT_ZIP%"
if exist "%OUTPUT_SHA%" del /f /q "%OUTPUT_SHA%"

echo [5/6] Creating ZIP with NanaZip ultra compression...
pushd "%STAGING%"
"%NANAZIP%" a -tzip -mx=9 -mmt=on "%OUTPUT_ZIP%" * >nul
set "ZIP_RC=%ERRORLEVEL%"
popd
if not "%ZIP_RC%"=="0" (
    echo [ERROR] NanaZip failed with exit code %ZIP_RC%.
    goto :fail
)
if not exist "%OUTPUT_ZIP%" (
    echo [ERROR] ZIP was not created.
    goto :fail
)

echo [6/6] Calculating SHA-256...
for /f "delims=" %%H in ('certutil -hashfile "%OUTPUT_ZIP%" SHA256 ^| findstr /r /c:"^[0-9a-fA-F][0-9a-fA-F]*$"') do set "SHA=%%H"
if not defined SHA (
    echo [ERROR] Could not calculate SHA-256.
    goto :fail
)
> "%OUTPUT_SHA%" echo %SHA%

"%NANAZIP%" t "%OUTPUT_ZIP%" >nul
if errorlevel 1 (
    echo [ERROR] ZIP integrity test failed.
    goto :fail
)

echo.
echo ============================================================
echo  DONE
echo ============================================================
echo  ZIP : %OUTPUT_ZIP%
echo  SHA : %OUTPUT_SHA%
echo  Hash: %SHA%
echo ============================================================
if defined STAGING if exist "%STAGING%" rmdir /s /q "%STAGING%"
endlocal
exit /b 0

:fail
if defined STAGING if exist "%STAGING%" rmdir /s /q "%STAGING%"
echo.
echo Release creation FAILED.
endlocal
exit /b 1
