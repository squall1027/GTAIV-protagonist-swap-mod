@echo off
rem Installs the mod for VODKA: makes the "mods" folder next to vodka.exe if there is none and
rem copies the mod file into it. Drag your VODKA folder (or vodka.exe) onto this script, or run it
rem and paste the folder's path. Nothing else is changed. To remove the mod, delete that file again.
setlocal
set "MOD=protagonist-swap.dll"
set "FROM=%~dp0for-VODKA\%MOD%"
if not exist "%FROM%" goto nofile

set "WHERE=%~1"
if not defined WHERE goto ask
goto find

:ask
echo.
echo Where is VODKA? Paste the path of its folder (the one with vodka.exe) and press Enter.
echo You can also drag the folder onto this script instead.
echo.
set /p "WHERE=VODKA folder: "
if not defined WHERE goto nowhere

:find
set "WHERE=%WHERE:"=%"
set "TARGET="
if exist "%WHERE%\vodka.exe" set "TARGET=%WHERE%"
if not defined TARGET if /i "%~nx1"=="vodka.exe" if exist "%~1" set "TARGET=%~dp1"
if not defined TARGET goto nowhere
if "%TARGET:~-1%"=="\" set "TARGET=%TARGET:~0,-1%"
set "MODS=%TARGET%\mods"

if not exist "%MODS%" mkdir "%MODS%"
if not exist "%MODS%" goto nofolder
copy /y "%FROM%" "%MODS%\%MOD%" >nul
if errorlevel 1 goto nocopy

echo.
echo Installed:  %MODS%\%MOD%
if exist "%MODS%\vicki-mod.dll" echo.
if exist "%MODS%\vicki-mod.dll" echo NOTE: vicki-mod.dll is in that folder too. The two mods must not be used together: delete one of them.
if exist "%MODS%\vicky-swap.dll" echo.
if exist "%MODS%\vicky-swap.dll" echo NOTE: vicky-swap.dll is in that folder too. The two mods must not be used together: delete one of them.
echo.
echo Start VODKA as usual and press F4 in the game to open the menu (the menu key can be changed).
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

:nowhere
echo.
if defined WHERE echo No vodka.exe was found there:
if defined WHERE echo   %WHERE%
if not defined WHERE echo No folder was given.
echo Give the VODKA folder that holds vodka.exe.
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
