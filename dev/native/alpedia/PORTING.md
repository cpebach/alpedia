# Rust 化の進め方（作業中だけの文書。終わったら消す）

古い作り：`dev/native/alpedia_core`（PyO3。値を Python の dict・numpy で持つ）＋ `dev/native/alpedia_view`（PyO3 の画面）＋
`dev/main/*.py`・`dev/mods/*/code/*.py`（Python）。新しい作り：このクレート `dev/native/alpedia`（実行ファイル `alpedia.exe` とライブラリ）。
**ゲーム内のプログラム（コンピューターのスクリプト・ブロックプログラム）だけ Python のまま**（`src/script/` で CPython を埋め込む）。
ほかは全部 Rust。Python の互換（ursina・panda のまね、numpy の配列、dict の値、MOD の .py の読み込み）は持たない。

## 調べた資料（読んでよい）

- コアのデータの形：`C:\Users\akiomi\AppData\Local\Temp\claude\s\064457396843\scratchpad\inventory_core.md`
- MOD・道具・ムービー・テスト：`...\scratchpad\inventory_mods.md`
- 元のコード：`dev/native/alpedia_core/src/`（`game/` がゲーム本体）、`dev/native/alpedia_view/src/`、`dev/main/`、`dev/mods/`、`dev/tests/`

## 決まりごと

- **コメント・ログ・画面の文字は日本語**（元のコードと同じ、やさしい言い回し）。新しく書く Rust にも同じ調子でコメントを書く。
- **改行は LF**。ファイルは UTF-8。
- 後方互換は要らない（古いセーブの読み替えは書かない）。保存の形は元の JSON と同じキーにする（元のセーブがそのまま読めるとよい）。
- 動的な値（機器の state・world.json の settings・MOD の保存・通信）は `crate::util::Val`（= `serde_json::Value`、辞書は入れた順）と
  `crate::util::Dict`。読むのは `ValExt`（`v.f("k", 既定)` など）。
- ベクトルは `[f64; 3]`（`crate::util::v3` の add・sub・dot・cross…）。行列は `[[f64; 3]; 3]`（行が軸。numpy の `v @ m` は `v3::vm`）。
- 乱数：元が numpy の `default_rng(seed)` なら `crate::util::nprand::Rng`（random・uniform・integers・choice・permutation は numpy と同じ並び）。
  同じ種から同じ地形・街ができるように、元と同じ順に呼ぶ。
- ログは `log::info!(target: "world", "...")`。パスは `crate::util::paths`。設定は `crate::util::config`。
- エラーは `Result<T, String>`（日本語のメッセージ）。落とさない（`unwrap` はほんとうに起きない所だけ）。
- 物理の計算は `crate::phys`（numpy をやめた版。`shape_api.rs` の PlanetShape、`body_api.rs` の Body・ArtTopo・Proxy、`tickjob.rs`、
  `geom_api.rs`・`kern_api.rs`・`render_api.rs`）。
- 画面・音は `crate::view`（alpedia_view を写した物。`View`・`Audio`）。

## コアの型（`src/core/`。共有の型は先に決めてある）

| 型 | ファイル | 中身 |
|---|---|---|
| `World` | `core/world/mod.rs` | 構築物 `IndexMap<String, Construct>`・惑星 `Vec<Planet>`・プレイヤー `Vec<Player>`（0 番がこの PC の人、`actor` が今の操作の主）・`settings: Dict`・`addons: Vec<AddonRef>`・`runner`・`radio` |
| `Construct` | `core/construct/mod.rs` | 欄は元の Construct と同じ名前。機器は `devs: Vec<Option<Device>>`（`Device {def, dir, name, state: Dict}`） |
| `Planet` | `core/planet.rs` | 地形の計算は `terrain: PlanetTerrain`（担当が中身を決める） |
| `Player` | `core/player.rs` | |
| `Registry` | `core/registry.rs` | `Arc<Registry>` で共有（読み込んだ後は変えない） |
| `Addon` | `core/hooks.rs` | MOD の口。`Rc<RefCell<dyn Addon>>`。呼ぶときは `world.each_addon(...)` / `world.ask_addons(...)`。ほかの MOD は `world.addon::<T>("名前")` |

- 型の欄は、担当の中身の覚えを入れる「担当の型」（`PhysState`・`DevCache`・`PlanetTerrain`・`WorldCache`・`RadioBus`・`ScriptRunner`）に足す。
  共有の型（`Construct` など）そのものに欄を足すときは、元と同じ名前・意味の物だけにし、報告に書く。
- 1 つの型のメソッドは、担当のファイルに `impl Construct { ... }` のように分けて書く（Rust はどのファイルにも `impl` を書ける）。
- **ほかの担当のメソッドを使うとき**は、元のコード（Python の名前）と同じ名前・素直な Rust の引数で呼ぶ。まだ無ければ、
  **その担当のファイルに `todo!()` の本体のメソッドを足さず**、自分のファイルの中に `// 要る：Construct::xxx(...)` と書いて仮の実装
  （自分の担当の範囲で書ける物）を置くか、呼び出しを `todo!("担当名: Construct::xxx")` にする。報告の「ほかの担当に要る物」に並べる。

## 担当

| 担当 | 自分のファイル | 元 |
|---|---|---|
| 構築物 | `core/construct/*`（mod.rs の型は共有）・`core/shape.rs` | `game/construct*.rs`・`construct/*`・`shape.rs`・`shape_tables.rs` |
| ワールド | `core/world/*`・`core/player.rs`（型は共有）・`core/savefmt.rs` | `game/world*.rs`・`world/*`・`player.rs`・`savefmt.rs` |
| 惑星 | `core/planet.rs`・`core/scenery.rs`・`core/buildkit.rs` | `game/planet.rs`・`scenery.rs`・`buildkit.rs`・`main/terrain_earth.py` |
| 機器 | `core/registry.rs`・`devstate.rs`・`devices.rs`・`actuator.rs`・`airtight.rs`・`radio.rs`・`survival.rs`・`rail.rs`・`bedlift.rs` | `game/` の同じ名前・`src/devices.rs`（PyDict → Dict）・`main/rail.py`・`main/bedlift.py` |
| スクリプト | `script/*`・`core/objio.rs`・`modmeta.rs`・`content.rs`・`newworld.rs` | `game/control.rs`・`scripting.rs`・`blocks.rs`（＋`blocks_header.py.txt`・`main/blocks.py` の表）・`objio.rs`・`modmeta.rs`・`modcode.rs`・`misc.rs`（新しいワールド・チュートリアルの中身）・`main/content.py`・`main/tutorial*.py` |

## テスト

`dev/tests/*.py` の中で自分の担当の物は、`dev/native/alpedia/tests/<担当>_*.rs`（または `#[cfg(test)]`）に Rust のテストとして写す。
`cargo test` で通す。ビルドは `dev/native/alpedia` で `cargo build`（既定の msvc で通らなければ `cargo +stable-x86_64-pc-windows-gnu`）。

## 終わったら

自分の worktree のブランチにコミット（日本語のメッセージ。最後の行に `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`）。
報告：作った公開の関数・型（短く）、元から変えた所・直した不具合、ほかの担当に要る物、テストの結果、ブランチ名とコミット。

## 第 3 波（画面・通信・MOD）

- 遊ぶ画面の中身は `client::addon::PlayCtx`、遊ぶ画面の重なりは `Ui<PlayCtx>`。MOD の画面側は `client::addon::ClientAddon`
  （元の addon_hooks.ClientAddon と同じ口）。MOD は `src/mods/<id>/` に置き、`src/mods/mod.rs` の `ENTRIES` に 1 行足す。
- MOD のデータ（`dev/mods/<id>/` の mod.json・defs・textures・movies など）はそのまま。消すのはプログラム（`code/*.py`）だけ。
- ursina・panda のまね（Entity・Text・Button・NodePath）は作らない。HUD は `client::ui::Overlay`、画面は `Screen<PlayCtx>`、
  3D の物は `client::gfx`（節点・メッシュ）。

| 担当 | 自分のファイル | 元 |
|---|---|---|
| 遊ぶ画面 | `client/play/*`（新しく作る）・`client/addon.rs` の欄の追加 | `game/viewer.rs`・`client_play.rs`・`render.rs`・`scenery_view.rs`・`client_misc.rs`・`screens*.rs`・`panels.rs`・`camera_mode.rs`・`touch_ui.rs`・`import_ui.rs`・`block_editor.rs`・`script_panel.rs`・`ursina*.rs`（の使われ方）・`main/client/*.py`・`main/client_rs/*.py` |
| 通信 | `net/game.rs`・`net/sync.rs`（新しく作る） | `game/netgame.rs`・`netsync.rs`・`main/net*.py` |
| MOD（街・軌道都市） | `mods/city/*`・`mods/megalopolis/*` | `dev/mods/city/code`・`dev/mods/megalopolis/code` |
| MOD（物語） | `mods/story/*`・動画の再生 | `dev/mods/story/code` |
| MOD（小さい物） | `mods/{amatsu,lunaport,scenario_blocks,soredemo_cast,cute_motions,earth,skinmodel}/*` | 同じ名前の `dev/mods/*/code` |
