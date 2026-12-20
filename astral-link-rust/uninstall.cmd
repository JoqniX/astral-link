@echo off
setlocal
echo Exit Astral Link using its tray menu, then press any key.
pause >nul
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $p=Join-Path ([Environment]::GetFolderPath('Startup')) 'Astral Link.lnk'; if(Test-Path -LiteralPath $p){Remove-Item -LiteralPath $p}" || goto :failed
if exist "%LOCALAPPDATA%\AstralLink\astral-link.exe" (
  del "%LOCALAPPDATA%\AstralLink\astral-link.exe"
  if exist "%LOCALAPPDATA%\AstralLink\astral-link.exe" goto :failed
)
echo Removed startup shortcut and executable. Your config and logs are preserved.
pause
exit /b 0
:failed
echo Removal incomplete. Exit Astral Link and retry.
pause
exit /b 1
