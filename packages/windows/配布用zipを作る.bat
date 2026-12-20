@echo off
chcp 65001 > nul
rem 配布用の zip（dist\Alpedia-win64.zip）を作る。パッケージを dev から作り直してから zip にする（saves・logs は入れない）。
cd /d %~dp0..\..\dev
cargo build --release
if errorlevel 1 goto fail
"target\release\alpedia-tools.exe" package --zip %*
if errorlevel 1 goto fail
echo.& echo できました: packages\windows\dist\Alpedia-win64.zip
pause
exit /b 0
:fail
echo.& echo 失敗しました。上のメッセージを確認してください。
pause
exit /b 1
