@echo off
chcp 65001 > nul
cd /d %~dp0
rem 開発中の Alpedia を起動する（配布用の zip は packages\windows で作る）。ソースが変わっていれば先に作り直す（変わっていなければ 1 秒。初回や大きな変更の後は数分かかります）
where cargo > nul 2> nul
if errorlevel 1 goto run
cargo build
if errorlevel 1 (pause & exit /b 1)
:run
"target\debug\alpedia.exe" %*
if errorlevel 1 pause
