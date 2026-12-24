# Alpedia パッケージ版（Windows 64bit）

Rust や Python のインストールなしで遊べる版です。

## 遊ぶ

`Alpedia` フォルダの **`Alpedia.exe` をダブルクリック**します。

- `Alpedia-console.exe` は、ログを画面に出しながら起動する調査用です（中身は同じゲーム）。
- ほかの PC に配るときは、`Alpedia` フォルダを丸ごと渡すか、`dist/Alpedia-win64.zip` を渡します（展開してから `Alpedia.exe` を起動）。

### セーブと設定

パッケージ版の保存先は `Alpedia/saves`、設定は `Alpedia/config/settings.json` です。開発版（`alpedia/dev`）の `saves` とは別なので、開発版のセーブには触れません。開発版のワールドで遊びたいときは、`alpedia/dev/saves/<ワールド名>` フォルダを `Alpedia/saves/` にコピーします。

## 中身

| 物 | 中身 |
|---|---|
| `Alpedia.exe`・`Alpedia-console.exe` | ゲーム（`dev` で `cargo build --release` した `alpedia.exe`。窓だけの物とコンソールつきの物） |
| `python3XX.dll`・`Lib/`・`DLLs/` | ゲーム内のコンピューターのプログラムを動かす Python。ゲームをビルドした PC の Python から写す（tkinter・テストなど要らない物は入れない） |
| `sauce/`・`mods/`・`config/` | ゲームのデータ（`dev` から） |
| `saves/`・`logs/` | 遊ぶと増える |

## パッケージを作り直す（ゲームを更新したとき）

開発版（`alpedia/dev`）でゲームを変えたら、このフォルダの **`パッケージを作る.bat` をダブルクリック**します。
`dev` で `cargo build --release` をしてから `alpedia-tools package --test` を動かし（中身は `dev/src/tools/package.rs`）、
作ったあとに画面なしで起動のテストをします。Rust と Python 3.10 以上（ゲームをビルドするのに要る物）が入っている PC で作ります。

作り直しても、パッケージ版の次のものは消しません。

- `saves`・`logs`
- `config/settings.json`
- `mods` に自分で足したもの（自分で足した MOD・VRM・曲など）

MOD は次のように入れ替えます。

- 本体の MOD（`mod.json` に `"builtin": true`。街・シナリオとその仲間）：開発版と同じ中身にそろえる（余分なファイルは消す）
- そのほかの同梱 MOD（VRM の見た目・モーション・BGM・例）：足りないファイルを足し、開発版のほうが新しいファイルは入れ替える
- 前は本体に入っていて今は無い MOD：消す

前の形のパッケージ（`game/`・`runtime/` に分けていた Python 版）を作り直すと、`game/` のセーブ・設定・MOD を新しい場所へ移し、古い物を消します。

## 配る（GitHub のリリース）

パッケージ本体（`Alpedia/`）は git には入れません（GitHub は 1 ファイル 100MB まで・リポジトリも重くなるため）。
配るときは zip にして、GitHub の「Releases」に添付します（1 ファイル 2GB まで）。

1. **`配布用zipを作る.bat` をダブルクリック** → `dist\Alpedia-win64.zip` ができる
   （パッケージを `dev` から作り直してから zip にします。セーブ・ログ・cache・`config/settings.json` は入りません）
2. GitHub のリポジトリのページ → 右側の「Releases」→「Draft a new release」
3. 「Choose a tag」に `v1.1` などの版を入れて「Create new tag」、タイトルと説明を書く
4. `Alpedia-win64.zip` をページ下の枠にドラッグして、「Publish release」

もらった人は zip を展開して `Alpedia.exe` を起動します。
