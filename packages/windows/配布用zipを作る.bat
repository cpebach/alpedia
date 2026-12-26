@echo off
chcp 65001 > nul
rem 配布用の zip（dist\Alpedia-win64.zip）を dev から作る。要る物は README.md の「同じ物を作る」。
rem 中身は dist\Alpedia に作り、画面なしで起動のテストをしてから zip にする。zip ができたら中身のフォルダは消す。
cd /d %~dp0..\..\dev
cargo build --release --locked
if errorlevel 1 goto fail
"target\release\alpedia-tools.exe" package --test --zip
if errorlevel 1 goto fail
echo.& echo できました: packages\windows\dist\Alpedia-win64.zip
pause
exit /b 0
:fail
echo.& echo 失敗しました。上のメッセージを確認してください。
pause
exit /b 1
