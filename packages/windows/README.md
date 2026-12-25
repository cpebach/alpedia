# Alpedia の配布用 zip（Windows 64bit）

ほかの人に渡すための zip を作る所です。もらった人は、Rust や Python を入れずに遊べます。

**自分で遊ぶのは `alpedia/dev` の `start.bat`** です。セーブ・設定もそこだけにあります（前はここにも `Alpedia` フォルダを置いていましたが、`dev` にまとめました）。

## zip を作る

**`配布用zipを作る.bat` をダブルクリック** → `dist\Alpedia-win64.zip` ができます。

1. `dev` で `cargo build --release --locked`
2. `alpedia-tools package --test --zip`（中身は `dev/src/tools/package.rs`）
   - zip にする前の中身を `dev/target/package/Alpedia/` に作る（作るたびに作り直すので、ここでは遊ばない）
   - 画面なしで起動のテストをしてから、zip にする

**`sauce/`・`mods/` は、git に登録した物だけが入ります。** 自分で足した VRM など手元だけの物を、間違えて配らないためです。入れなかった物は、作るときに名前が出ます。
配りたい物は `git add` してから作ります。セーブ・ログ・設定も入りません。

## 同じ物を作る

クローンした人が、公開している zip と同じ中身を作れます。ゲームのデータ・絵・音・ムービーは全部リポジトリにあります。

| 要る物（Windows 64bit） | 版 | 決めている所 |
|---|---|---|
| git | どれでも | |
| Rust（[rustup](https://rustup.rs/)、MSVC 版） | 1.99.0。rustup が自動で入れる | `dev/rust-toolchain.toml` |
| Visual Studio Build Tools の「C++ によるデスクトップ開発」 | どれでも | |
| Python（[python.org](https://www.python.org/) の 64bit 版） | 3.13.7。`python` で動くように PATH に入れる | `dev/.python-version` |
| 使っている Rust の部品 | `Cargo.lock` のとおり。cargo が自動で取ってくる | `dev/Cargo.lock` |

```
git clone https://github.com/cpebach/alpedia.git
```

クローンしたら `配布用zipを作る.bat` をダブルクリックします。別の版の Python でも作れますが、同梱する Python が変わります（作るときに注意が出ます）。
`Alpedia.exe` は、作った PC のフォルダの場所や Windows の開発道具の版が中に入るので、バイト単位では同じになりません。動きは同じです。

## zip の中身

| 物 | 中身 |
|---|---|
| `Alpedia.exe` | ゲーム。ダブルクリックで起動 |
| `Alpedia-console.exe` | 同じゲームを、ログを画面に出しながら起動する（調べるとき用） |
| `python3XX.dll`・`Lib/`・`DLLs/` | ゲーム内のコンピューターのプログラムを動かす Python。ゲームをビルドした PC の Python から写す（tkinter・テストなど要らない物は入れない） |
| `sauce/`・`mods/` | ゲームのデータ（`dev` から） |
| `config/`・`saves/`・`logs/` | 空。遊ぶと増える |

## 配る（GitHub のリリース）

zip は git には入れません（GitHub は 1 ファイル 100MB まで・リポジトリも重くなるため）。GitHub の「Releases」に添付します（1 ファイル 2GB まで）。

1. `配布用zipを作る.bat` で zip を作る
2. GitHub のリポジトリのページ → 右側の「Releases」→「Draft a new release」
3. 「Choose a tag」に `v1.1` などの版を入れて「Create new tag」、タイトルと説明を書く
4. `Alpedia-win64.zip` をページ下の枠にドラッグして、「Publish release」

もらった人は zip を展開して `Alpedia.exe` を起動します。
