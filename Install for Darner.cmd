@echo off
rem Installs the mod for Darner: makes Darner's "mods" folder if there is none and copies the mod
rem file into it. Nothing else is changed. To remove the mod, delete that file again.
setlocal
set "MOD=protagonist-swap.dll"
set "OTHER=vicky-swap.dll"
set "FROM=%~dp0for-Darner\%MOD%"
set "MODS=%LOCALAPPDATA%\darner\mods"
if defined DARNER_HOME set "MODS=%DARNER_HOME%\mods"

if not exist "%FROM%" goto nofile
if not exist "%MODS%" mkdir "%MODS%"
if not exist "%MODS%" goto nofolder
copy /y "%FROM%" "%MODS%\%MOD%" >nul
if errorlevel 1 goto nocopy

echo.
echo Installed:  %MODS%\%MOD%
if exist "%MODS%\%OTHER%" echo.
if exist "%MODS%\%OTHER%" echo NOTE: %OTHER% is in that folder too. The two mods must not be used together: delete one of them.
echo.
echo Start Darner as usual and press F4 in the game to open the menu (the menu key can be changed).
echo.
pause
exit /b 0

:nofile
echo.
echo The mod file is not next to this script:
echo   %FROM%
echo Unzip the whole package first, then run this again from the unzipped folder.
echo.
pause
exit /b 1

:nofolder
echo.
echo Could not make the folder:
echo   %MODS%
echo.
pause
exit /b 1

:nocopy
echo.
echo Could not copy the mod to:
echo   %MODS%
echo If the game is running, close it and run this again.
echo.
pause
exit /b 1
