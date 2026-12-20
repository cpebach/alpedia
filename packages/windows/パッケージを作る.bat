@echo off
chcp 65001 > nul
rem 配布用のパッケージ（このフォルダの Alpedia）を dev から作り直す。Rust と Python 3.10 以上が要る。
rem 作ったあと、画面なしで起動のテストをする。
cd /d %~dp0..\..\dev
cargo build --release
if errorlevel 1 goto fail
"target\release\alpedia-tools.exe" package --test %*
if errorlevel 1 goto fail
echo.& echo できました: packages\windows\Alpedia\Alpedia.exe
pause
exit /b 0
:fail
echo.& echo 失敗しました。上のメッセージを確認してください。
pause
exit /b 1
