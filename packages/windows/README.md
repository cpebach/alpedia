# Alpedia パッケージ版（Windows 64bit）

Python やライブラリのインストールなしで遊べる版です。

## 遊ぶ

`Alpedia` フォルダの **`Alpedia.exe` をダブルクリック**します。

- `Alpedia-console.exe` は、ログを画面に出しながら起動する調査用です。
- ほかの PC に配るときは、`Alpedia` フォルダを丸ごと渡すか、`dist/Alpedia-win64.zip` を渡します（展開してから `Alpedia.exe` を起動）。

### セーブと設定

パッケージ版の保存先は `Alpedia/game/saves`、設定は `Alpedia/game/config/settings.json` です。開発版（`alpedia/dev`）の `saves` とは別なので、開発版のセーブには触れません。開発版のワールドで遊びたいときは、`alpedia/dev/saves/<ワールド名>` フォルダを `Alpedia/game/saves/` にコピーします。

## 画面と物理（Rust）

画面は `game/lib/alpedia_view.pyd`（Rust・wgpu。音も Rust）、物理の重い部分は `game/lib/alpedia_core.pyd`（Rust）です。
どちらも開発版と同じ abi3 の物で、同梱の Python の `python3.dll` で読みます。
開発版の `alpedia\dev\native\build_windows.bat` をダブルクリックすると両方を `dev/lib` に作り、`パッケージを作る.bat` がそれを入れます
（名前に `cp312` などの版が付いた古い物は入れず、残っていれば消します。それが先に読まれて起動で落ちたため。A-32）
（最初に Rust を入れる必要があります。`dev/native/README.md`）。
どちらも無いとパッケージを作れません。ストーリーのムービーは PyAV（`av`）で読み解きます。

## パッケージを作り直す（ゲームを更新したとき）

開発版（`alpedia/dev`）でゲームを変えたら、このフォルダの **`パッケージを作る.bat` をダブルクリック**します（`dev` の中身から作り直します）。PC に Python 3.8 以上が必要です。

- `build/build_package.py` を実行するので、Windows 以外の OS でも作れます。
- `python build_package.py --skip-runtime` は、ゲーム部分だけを更新します（速い）。
- `python build_package.py --zip` は、配布用の zip も作ります。
- `python build_package.py --test` は、作ったあとに描画なしで起動テストをします（Windows のみ）。

作り直しても、パッケージ版の次のものは消しません。

- `game/saves`
- `game/logs`
- `game/config/settings.json`
- `game/mods` に自分で足したもの（自分で足した MOD・VRM・曲など）

MOD は次のように入れ替えます。

- 本体の MOD（`mod.json` に `"builtin": true`。街・シナリオとその仲間）：開発版と同じ中身にそろえる（余分なファイルは消す）
- そのほかの同梱 MOD（VRM の見た目・モーション・BGM・例）：足りないファイルを足し、開発版のほうが新しいファイルは入れ替える
  （自分で足したファイルは残る。同梱のファイルを書き換えていた場合は、開発版のほうが新しければ上書きされます）
- 前は本体に入っていて今は無い MOD（前の版のサバイバルの MOD など）：消す

### 使っているもの

| 部品 | 中身 |
|---|---|
| Python 3.12 | 次の2つのどちらか。どちらを使ったかは `Alpedia/runtime/RUNTIME.txt` に書かれます。<br>・python.org の「埋め込み用 Python」<br>・取れないネット環境では、Panda3D の Windows 用 wheel に入っている `python312.dll` と、`build/runtime_fallback/python312.zip`（標準ライブラリ。`make_stdlib.py` で作成）<br>Panda3D の wheel は、この予備と C++ のランタイム（`MSVCP140.dll`）を取り出すためだけにダウンロードします（`build/cache/parts`）。ゲームは Panda3D を使わず、同梱もしません。 |
| ライブラリ | `build/requirements-windows.txt` の版（動作確認した版に固定。numpy・pillow・av）。PyPI から Windows 用の wheel を取って入れます。毎回、今の requirements に要る物だけを集め直すので、外したライブラリは同梱されません。 |
| ランチャー | `build/launcher/launcher.c`（C 言語）。`runtime/python312.dll` を読み込んで `boot.py` を実行します。<br>`pip install ziglang` が入っていれば、作り直すたびに zig の C コンパイラで exe も作り直します（なければ同梱の exe を使います）。 |

`build/cache` はダウンロードしたものの置き場です。消してもかまいません（次に作るときにもう一度ダウンロードします）。

## 配る（GitHub のリリース）

パッケージ本体（`Alpedia/`、約 800MB）は git には入れません（GitHub は 1 ファイル 100MB まで・リポジトリも重くなるため）。
配るときは zip にして、GitHub の「Releases」に添付します（1 ファイル 2GB まで）。

1. **`配布用zipを作る.bat` をダブルクリック** → `dist\Alpedia-win64.zip` ができる
   （ゲーム部分を `dev` から入れ直してから zip にします。セーブ・ログ・cache は入りません）
2. GitHub のリポジトリのページ → 右側の「Releases」→「Draft a new release」
3. 「Choose a tag」に `v1.1` などの版を入れて「Create new tag」、タイトルと説明を書く
4. `Alpedia-win64.zip` をページ下の枠にドラッグして、「Publish release」

もらった人は zip を展開して `Alpedia.exe` を起動します。
