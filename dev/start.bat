@echo off
chcp 65001 > nul
cd /d %~dp0
rem Alpedia を起動する（無ければ先にビルドする。初回は数分かかります）
if not exist "target\release\alpedia.exe" (
  echo ビルドしています...
  cargo build --release
  if errorlevel 1 (pause & exit /b 1)
)
"target\release\alpedia.exe" %*
if errorlevel 1 pause
