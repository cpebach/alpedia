@echo off
chcp 65001 >nul
rem Alpedia の物理コアと画面（Rust）を Windows 用にビルドして lib に置く。
rem   lib\alpedia_core.pyd・alpedia_view.pyd（Python 3.10 以上で使える abi3 の形。パッケージ版もこれを使う）
rem   パッケージ版へは packages\windows\パッケージを作る.bat で入れる（前の Python 3.12 専用の物は作らない。A-32）
rem ビルドの途中のファイルは %LOCALAPPDATA%\alpedia_build に置く（OneDrive で同期されないように）。
rem 記録は native\build_log.txt に残る。
setlocal EnableExtensions
set "HERE=%~dp0"
set "ROOT=%~dp0.."
set "LOG=%HERE%build_log.txt"
set "WORK=%LOCALAPPDATA%\alpedia_build"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "TC=stable-x86_64-pc-windows-gnu"
cd /d "%HERE%alpedia_core"
echo Alpedia 物理コアのビルド %date% %time% > "%LOG%"
where rustup >nul 2>nul
if errorlevel 1 goto norust
if not exist "%WORK%" mkdir "%WORK%"
if not exist "%ROOT%\lib" mkdir "%ROOT%\lib"

echo [1/2] Rust（Windows 用 GNU ツールチェーン）を準備しています...
rustup toolchain install %TC% --profile minimal >> "%LOG%" 2>&1
if errorlevel 1 goto fail
set BUILT=0

rem ---------------------------------------------------------------- 元のフォルダ用（PC の Python）
set "PYDIR="
for /f "delims=" %%i in ('python -c "import sys,os;print(os.path.dirname(sys.executable))" 2^>nul') do set "PYDIR=%%i"
if not defined PYDIR for /f "delims=" %%i in ('py -3 -c "import sys,os;print(os.path.dirname(sys.executable))" 2^>nul') do set "PYDIR=%%i"
if defined PYDIR if not exist "%PYDIR%\python3.dll" for /f "delims=" %%i in ('py -3 -c "import sys,os;print(os.path.dirname(sys.executable))" 2^>nul') do set "PYDIR=%%i"
echo Python: %PYDIR% >> "%LOG%"
if not defined PYDIR goto skip_abi3
rem Python の取り込みライブラリ（libs\python3.lib）につなぐ。DLL に直接つなぐと、読み込みで落ちることがある（X-07）
if not exist "%PYDIR%\libs\python3.lib" goto skip_abi3
echo [2/2] ビルドしています（初回は数分かかります）...
set "CFG=%WORK%\pyo3_abi3.txt"
> "%CFG%" echo implementation=CPython
>> "%CFG%" echo version=3.10
>> "%CFG%" echo shared=true
>> "%CFG%" echo abi3=true
>> "%CFG%" echo lib_name=python3
>> "%CFG%" echo lib_dir=%PYDIR%\libs
>> "%CFG%" echo pointer_width=64
>> "%CFG%" echo suppress_build_script_link_lines=false
set "PYO3_CONFIG_FILE=%CFG%"
echo ==== abi3 ==== >> "%LOG%"
cargo +%TC% build --release --features abi3 --target-dir "%WORK%\abi3" >> "%LOG%" 2>&1
if errorlevel 1 goto fail
copy /Y "%WORK%\abi3\release\alpedia_core.dll" "%ROOT%\lib\alpedia_core.pyd" >nul
if errorlevel 1 goto fail
rem 前の版で作った Python 3.12 専用の物（名前に版が付いていると先に読まれる）は消す
del /Q "%ROOT%\lib\alpedia_core.cp3*.pyd" "%ROOT%\lib\alpedia_view.cp3*.pyd" 2>nul
echo     できました: lib\alpedia_core.pyd
rem 画面（Rust。ゲームを動かすのに必要）
echo ==== abi3 view ==== >> "%LOG%"
pushd "%HERE%alpedia_view"
cargo +%TC% build --release --features abi3 --target-dir "%WORK%\abi3_view" >> "%LOG%" 2>&1
set "VERR=%errorlevel%"
popd
if "%VERR%"=="0" copy /Y "%WORK%\abi3_view\release\alpedia_view.dll" "%ROOT%\lib\alpedia_view.pyd" >nul
if "%VERR%"=="0" echo     できました: lib\alpedia_view.pyd（画面）
if not "%VERR%"=="0" goto fail
set BUILT=1
goto after_abi3
:skip_abi3
echo この PC の Python が見つからないので、作れません
echo python が見つからない、または libs\python3.lib がありません（python.org の Python を入れてください） >> "%LOG%"
:after_abi3

:done
if "%BUILT%"=="0" goto fail
echo.
echo 完了しました。start.bat（または python run.py）でゲームを起動できます。パッケージ版は packages\windows\パッケージを作る.bat で作り直します。
echo 完了 >> "%LOG%"
pause
exit /b 0

:norust
echo.
echo Rust が見つかりません。https://rustup.rs の rustup-init.exe で入れてから、もう一度実行してください。
echo Rust が見つかりません >> "%LOG%"
pause
exit /b 1

:fail
echo.
echo ビルドに失敗しました。くわしくは native\build_log.txt を見てください。
echo 失敗 >> "%LOG%"
pause
exit /b 1
