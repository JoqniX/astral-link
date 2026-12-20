@echo off
setlocal
cd /d "%~dp0"
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust and the MSVC C++ Build Tools are required. See README.md.
  pause
  exit /b 1
)
cargo test || goto :failed
cargo build --release || goto :failed
echo Build complete: target\release\astral-link.exe
echo Run install.cmd to install and start it.
pause
exit /b 0
:failed
echo Rust build or tests failed. Send the complete output to troubleshoot.
pause
exit /b 1
