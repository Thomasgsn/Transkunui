@echo off
setlocal
cd /d "%~dp0"
if not exist target\release\transkunui.exe (
    call setup.cmd || goto failed
)
set "PATH=%CD%\.native\torch\lib;%PATH%"
target\release\transkunui.exe --open
if not errorlevel 1 exit /b 0
:failed
pause
exit /b 1
