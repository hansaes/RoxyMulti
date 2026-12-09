@echo off
cd /d "%~dp0"
if exist "src-tauri\target\release\RoxyMulti.exe" (
  start "" "src-tauri\target\release\RoxyMulti.exe"
  exit /b
)
if not exist "node_modules\@tauri-apps\cli" call npm install
call npm start
