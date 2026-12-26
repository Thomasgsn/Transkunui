@echo off
setlocal
cd /d "%~dp0"
if not exist target\release\transkunui.exe (
    call setup.cmd || goto failed
)
set "PATH=%CD%\.native\torch\lib;%PATH%"
if not defined TRANSKUN_HISTORY set "TRANSKUN_HISTORY=%CD%\history"
start "" "target\release\transkunui.exe"
if not errorlevel 1 exit /b 0
:failed
pause
exit /b 1
