@echo off
setlocal
cd /d "%~dp0"
set "DEST=%LOCALAPPDATA%\AstralLink"
set "EXE=%~dp0astral-link.exe"
if not exist "%EXE%" set "EXE=%~dp0target\release\astral-link.exe"
if not exist "%EXE%" (
  echo No compiled astral-link.exe was found. Build the project first, or use the Windows CI artifact.
  pause
  exit /b 1
)
echo If Astral Link is already running, exit from its tray menu before continuing.
if not exist "%DEST%" mkdir "%DEST%"
copy /y "%EXE%" "%DEST%\astral-link.exe" >nul || goto :failed
if not exist "%DEST%\config.json" (
  copy /y "%~dp0config.json" "%DEST%\config.json" >nul || goto :failed
)
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $w=New-Object -ComObject WScript.Shell; $link=$w.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Startup')) 'Astral Link.lnk')); $link.TargetPath=Join-Path $env:LOCALAPPDATA 'AstralLink\astral-link.exe'; $link.WorkingDirectory=Join-Path $env:LOCALAPPDATA 'AstralLink'; $link.Description='JoqniX Astral Link Discord companion'; $link.Save()" || goto :failed
start "" "%DEST%\astral-link.exe"
echo Installed for this Windows user and enabled at sign-in.
echo Existing configuration was preserved. Check the system tray.
pause
exit /b 0
:failed
echo Installation failed. Exit the tray app, then retry.
pause
exit /b 1
