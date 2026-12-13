@echo off
rem Installs the mod for CNF (larp): copies the mod file, as winmm.dll, next to larp.exe.
rem Drag your CNF folder (or larp.exe) onto this script, or run it and paste the folder's path.
rem Nothing else is changed. To remove the mod, delete that winmm.dll again.
setlocal
set "FROM=%~dp0for-CNF\winmm.dll"
if not exist "%FROM%" goto nofile

set "WHERE=%~1"
if not defined WHERE goto ask
goto find

:ask
echo.
echo Where is CNF? Paste the path of its folder (the one with series-x.cmd, or its bin folder)
echo and press Enter. You can also drag the folder onto this script instead.
echo.
set /p "WHERE=CNF folder: "
if not defined WHERE goto nowhere

:find
set "WHERE=%WHERE:"=%"
set "TARGET="
if exist "%WHERE%\bin\larp.exe" set "TARGET=%WHERE%\bin"
if not defined TARGET if exist "%WHERE%\larp.exe" set "TARGET=%WHERE%"
if not defined TARGET if /i "%~nx1"=="larp.exe" if exist "%~1" set "TARGET=%~dp1"
if not defined TARGET goto nowhere
if "%TARGET:~-1%"=="\" set "TARGET=%TARGET:~0,-1%"

copy /y "%FROM%" "%TARGET%\winmm.dll" >nul
if errorlevel 1 goto nocopy

echo.
echo Installed:  %TARGET%\winmm.dll
echo.
echo Only one mod can be there as winmm.dll: this replaced any that was there before.
echo Start CNF as usual and press F4 in the game to open the menu (the menu key can be changed).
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
if defined WHERE echo No larp.exe was found there:
if defined WHERE echo   %WHERE%
if not defined WHERE echo No folder was given.
echo Give the CNF folder that holds series-x.cmd, or its bin folder.
echo.
pause
exit /b 1

:nocopy
echo.
echo Could not copy the mod to:
echo   %TARGET%
echo If the game is running, close it and run this again.
echo.
pause
exit /b 1
