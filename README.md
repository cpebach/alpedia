# Alpedia

物理演算つきのボクセルサンドボックスゲーム（Minecraft × KSP）。このフォルダは次の3つに分かれています。

| フォルダ | 中身 | 使うとき |
|---|---|---|
| `docs/` | 方針・報告書・開発の進め方 | 何を作っているか・どう作るかを見るとき |
| `dev/` | ゲーム一式（Rust のソース・MOD・セーブ・テスト） | 開発するとき（`dev/start.bat` で起動して確かめる） |
| `packages/` | 配布用の zip を作る所（OS ごと） | 遊ぶ人に渡すとき（Rust も Python も無しで遊べる zip。GitHub の Releases に上げる） |
| `movies/` | シナリオのムービーを描く道具 | ムービーを作り直すとき（`movies/README.md`） |

- 遊び方・操作・仕組みの説明：`dev/README.md`
- MOD の作り方：`dev/mods/README.md`
- 開発の流れ（起動・テスト・Rust・パッケージ作り）：`docs/開発の進め方.md`
- クローンして、公開している物と同じゲームを作る：`packages/windows/README.md` の「同じ物を作る」

## docs/

| ファイル | 中身 |
|---|---|
| `方針.txt` | 最初に決めたゲームの方針 |
| `開発の進め方.md` | フォルダの役割、起動・テスト、配布用の zip の作り方 |
| `ストーリー台本.md` | シナリオモード「それでも」：章・目標と判定・セリフ・ムービー・舞台（移植・更新のときの見比べ用） |
| `キャラクター・勢力設定 ブラッシュアップ版.pdf` 等 | 登場人物・勢力の設定 |
| `Alpedia_Phase1_Report.pdf` | フェーズ1 報告書 |
| `Alpedia_Phase2_Interim_Report.pdf` | フェーズ2 中間報告書 |
| `Alpedia_Phase2_Final_Report.pdf` | フェーズ2 最終報告書 |
| `Alpedia_Phase3_Pre_Report.md` | フェーズ3 事前報告書（できること・問題点のまとめ。2026-11-14 時点） |
| `Alpedia_Phase3_問題点一覧.md` | 問題点の一覧表（直したら・見つけたらここに追記） |
| `ストーリー改訂案.md` | 前の案「黒鉄の艦隊」（今のシナリオの元になった提案。今の内容は `ストーリー台本.md`） |

## packages/

| フォルダ | 中身 |
|---|---|
| `windows/` | Windows 版。`windows/配布用zipを作る.bat` で `windows/dist/Alpedia-win64.zip` を作る（`windows/README.md`） |
| `linux/` | 予定地（まだありません） |
