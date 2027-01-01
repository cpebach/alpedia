# MOD の作り方

`mods/<MOD名>/` にフォルダを作り、次の構成でファイルを置きます。

```
mods/<MOD名>/
  mod.json            {"id", "name", "version", "description"}
  materials/*.json    素材
  devices/*.json      機器
  planets/*.json      惑星
  players/*.json      プレイヤーの見た目・性能
  resources/*.json    資源
  textures/*.png      テクスチャ（定義から相対パスで参照）
  models/*.obj        プレイヤーモデルなど
```

ワールドで使うには、メニューの新規作成／ワールド設定の MOD 選択で選びます（`saves/<ワールド>/mods.json` の `"enabled"`）。
シナリオの MOD（`mod.json` の `"type": "scenario"`）は MOD 選択には出ず、メニューの「シナリオ」で選んで始めます。
本体に入っている MOD：
`story`（シナリオ「ストーリー vol.1」。台本は `docs/ストーリー台本.md`）、
`story2`（シナリオ「ストーリー vol.2」。台本は `docs/ストーリー台本 vol2.md`）、
`story3`（シナリオ「ストーリー vol.3」。台本は `docs/ストーリー台本 vol3.md`）、
`scenario_blocks`（シナリオ再現ブロック）、`soredemo_cast`（登場人物）、`lunaport`・`amatsu`（場所）、`cute_motions`（かわいいモーション）。

## mod.json

```json
{"id": "story", "name": "シナリオモード（ストーリー vol.1）", "version": "2.0", "type": "scenario",
 "requires": ["scenario_blocks", "soredemo_cast", "lunaport", "amatsu"],
 "description": "…",
 "world": {"note": "…", "main": "earth", "main_override": {"relief": 0.0}, "settings": {"story": {"built": false}}}}
```

| 項目 | 意味 |
|---|---|
| type | MOD の種類。`"scenario"`（シナリオ：メニューの「シナリオ」→ シナリオの選択に出て、選ぶと新しいワールドで始まる。MOD の選択には出ない）か `"addon"`（要素を足す MOD：新規作成・ワールド設定の「MOD を選ぶ…」に出る）。省略すると `"addon"` |
| requires | 一緒に読み込む必要がある MOD。MOD の画面で入れると一緒に入り、読み込みのときに足りなければ足す（依存する方が先に読み込まれる） |
| world | 新しいワールドを作るときにこの MOD を選ぶと、ワールドをこの形で作る（惑星 `planets` か `main`・`main_override`、world.json に足す `settings`） |
| category | MOD の画面での分類の表示 |

設計図（F8 の読み込みメニューに最初から並ぶ構築物）は、本体の `sauce/blueprints/*.alp.json` と、MOD の `blueprints/` に置けます
（`.alp.json` に `"requires": [MOD]` を書くと、その MOD が入っていないワールドでは置けない）。

## MOD の機器（"type": "custom"）

推進機・タンクなど決まった種類のほかに、`"type": "custom", "behavior": "<名前>"` の機器を作り、ふるまいを MOD のプログラムで書けます。
コアは電力（`power_use`、`state["active"]`）と保存（`state["enabled"]`・`state["data"]`）だけ受け持ちます。
ふるまい（ゲーム内のスクリプト・ブロックプログラムから使う値・命令・ブロック）は、本体に組み込む MOD のプログラム
（下の「プログラムを持つ MOD」）の `Addon` の `device_prop` / `device_method` / `api_func` と、ブロックの表への追加で書きます。
機器を動かす文は `cat="actuator"`（パレットの「アクチュエーター」）に入れます（`group` に自分の分類名を書いておくと、シナリオなどが絞り込みに使えます）。
例は `src/mods/scenario_blocks/`（迎撃砲塔・レーダー・ミサイル発射機と、燃料ポンプ `fuel_pump`：ON の間、後ろの面の配管の区画のタンクから、
向きの面の区画のタンクへ燃料などを送る。E で ON/OFF）。
読み込み結果やエラーは `logs/latest.log` に出ます。

## 読み込みのタイミングとエラー（大事）

- MOD は **ワールドを始めるときに一括で** 読み込みます。定義（JSON）・テクスチャをこのとき読み、本体に組み込んだ MOD のプログラムを作ります。
- エラーがあれば、このときにまとめて一覧を出し、**ワールドは始めません**（セーブは変わりません）。
  エラーにはファイル名と行が付きます。全文は `logs/latest.log` にあります。
- **プレイ中に MOD のファイルを読みに行くことはありません。** プレイ中に MOD を書き換えても反映されません。
  ワールドを抜けて、もう一度始めると読み直します。
- ワールドが使っている MOD を外す（または素材・機器の ID を変える）と、そのワールドは始められなくなります
  （どの構築物のどの素材・機器が足りないかを一覧にします）。
- MOD はこの自由度と引き換えのリスクがあるものです。**新しい MOD を作るとき・ワールドに MOD を入れる／外すときは、
  先にワールドのフォルダ（`saves/<ワールド名>/`）をコピーしてバックアップを取ってください。**
- ゲームはすべて Rust で動きます。Python を使うのは、ゲーム内のコンピューターのプログラム（スクリプト・ブロックプログラム）だけです。

## 書き方

各 JSON は定義1つ（オブジェクト）か、定義の配列です。`"extends"` に既存の ID を書くと、
その定義を引き継いで書いた項目だけ上書きした「派生」になります。

```json
{"id": "titanium", "extends": "steel", "name": "チタン", "density": 4500, "break_distance": 0.2}
```

既存 ID を丸ごと置き換えたい場合は `"override": true` を付けます。

## 素材 (materials)

| 項目 | 意味 |
|---|---|
| density | 密度 kg/m³ |
| stiffness | 0〜1。ボクセルが形を保とうとする強さ（硬度） |
| joint_stiffness | 0〜1。隣のボクセルとの頂点結合の強さ（動きにくさ） |
| break_distance | 結合した頂点がこの距離（ボクセルサイズ比）以上離れるとちぎれる |
| yield_strain / plasticity | 変形がこれを超えると塑性変形（曲がったまま戻らない）。plasticity は 0〜1 |
| damping | 速度減衰 |
| friction | 地面との摩擦 0〜1 |
| rebond / rebond_distance | 離れた頂点が近づくと再結合する（液体・粘土向け） |
| color / texture | 見た目 |
| opacity | 0〜1。1 未満なら半透明に描く（ガラスは 0.32。宇宙船の窓から外・中が見える） |
| cost | サバイバル時の設置コスト {資源ID: 量}。`extends` で引き継いでも、書いた cost は足さずに置き換わる |

液体は「stiffness と joint_stiffness が低い・break_distance が大きい・rebond が true」、
硬くて脆い素材は「stiffness が高い・break_distance が小さい」で表現します。

## 機器 (devices)

`type` は次のいずれか。`params` は type ごとに異なります（`sauce/base/devices/base.json` 参照）。

thruster（推進機：thrust・fuel_rate・ignite_energy＝点火の電気 J・power_output＝燃えている間の発電 W）, tank,
pipe, valve（max_flow＝最大流量 kg/秒）, battery, generator（太陽光パネルなど燃料を使わない発電。output W。solar が true なら日の当たる分だけ発電）, crank（手回し発電機）, computer,
actuator（配管と同じく燃料・物資を通す。結合している出力面の先へも通り、分離すると止まる）, processor（精錬機・加工機。
recipes で入出力、capacity で中にためられる量。pipe_port で配管につながる）, seat, air_vent

共通: `material`（外側の素材）, `power`（none / manual / electric）, `power_use`（W）,
`pipe_port`（配管に繋がるか）, `directional`（向きを持つか）, `cost`

## 惑星 (planets)

radius, surface_gravity, noise_amp, noise_freq, seed, color, texture, dig_resource, atmosphere_pressure

ワールドへの配置は `saves/<ワールド>/world.json` の `"planets"` に
`{"def": "<惑星ID>", "position": [x, y, z]}` を追加します。

惑星（月ではない物）を足すときは、**太陽のまわりを回らせます**：`"orbit": {"around": "sun"}` を付け、`planets` の中で太陽
（`{"def": "sun", …}`）より後に並べます。アースは座標の原点に置いてあるだけなので、アースから見るとトロコイド的な軌道になります
（`"around"` を省くとアースのまわりの円軌道＝月の動きになるので、惑星には使いません。くわしくは本体の README の「座標の考え方」）。
恒星は定義に `"star": true`（光を出す。`surface_gravity` は 0）。

## プレイヤー (players)

color, model（.obj）, height, radius, walk_speed, jump_speed, jetpack_accel, reach。
ゲーム中の Esc（一時停止）の「見た目 ◀ ▶」で、ワールドに入っている MOD の見た目から選べます（プレイヤーごと。`player.json` の `"def"`）。
VRM のモデル（.vrm）を使うときは `skinmodel(dummy)` MOD（VRM の見た目）を参照してください。

## プログラムを持つ MOD

MOD のプログラムは本体（Rust）に組み込みます。`src/mods/<MOD名>/mod.rs` を作り、`src/mods/mod.rs` の `ENTRIES` に 1 行足します
（例は `src/mods/lunaport`。MOD のデータは今までどおり `mods/<MOD名>/` に置きます）。

```rust
pub fn world_addon() -> Result<AddonRef, String> {      // ワールド側：crate::core::hooks::Addon を実装した物
    Ok(Rc::new(RefCell::new(MyRules::new())))
}
pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {  // 画面側（任意）
    Ok(Box::new(MyClient::new(cx)))
}
```

- `Addon` の口（必要なものだけ上書き）：
  - 読み込み・保存：`on_load` / `on_save`（`settings_keys` に world.json に書く項目名）
  - 物理：`before_physics`（物理で動かさない構築物の ID を返す）/ `colliders`（当たり判定の箱）/ `after_physics`
  - 視線・プレイヤー・操作：`raycast` / `push_sphere` / `interact`（機器以外）/ `interact_device`（機器。コアより先）/ `on_placed`
  - 資源のルール：`resource_rules = True` にするとクリエイティブでなくなる。`pay` / `refund` / `on_device_placed` / `on_dig` / `on_water` / `jetpack`
  - 人物・景色：`on_npc_talk`（NPC に話しかけた）/ `on_scenery_talk`（場所の MOD の触れる物）
  - プログラム編集のヒント：`block_hint(world, ファイル名)` で見本（完成形のブロックプログラム）を返すと、1 分たっても完成しないとき、
    次に置くブロック・入れる式・入力する数字を光らせる（シナリオの課題が使う。済んだら None を返す）
- 画面側 `ClientAddon` の口：`on_key` / `interact` / `aim`（視線の先の説明）/ `update`（毎フレームの描画）/ `destroy` と `help_text`、
  `on_camera(on)`（カメラモードに入った・出た）/ `on_photo(path)`（カメラモードで写真を保存した）、
  `player_body(player)`（プレイヤーの体の見た目を引き受けるとき。自分にもマルチプレイのほかの人にも呼ばれる。例は `skinmodel(dummy)`）。

## マルチプレイ（LAN）で動くようにする

ホストの PC が世界を動かし、参加者の PC は結果を受け取って描きます。MOD のデータは参加する人に自動で届きます（プログラムは本体に入っている物を使います）。

- 参加者の PC では、ティックごとの口（`before_physics` / `after_physics` など）は呼ばれません。`on_load` は呼ばれます
  （ホストから受け取ったセーブで、同じ物ができるように作ってください）。
- `world.player` は「いま操作している人」です。参加者の操作をホストで行う間はその人になるので、
  支払い（`pay`）・持ち物・メッセージはそのまま参加者ごとになります。
- `Addon` の口：
  - `on_player_join(world, player)`：参加者が入った（最初の資材を渡すなど。サバイバル・街が使っています）
  - `net_state(world)` → `net_apply(world, state)`：ホストの状態を参加者へ（変わったときだけ、1秒に10回まで）。動く物・壊れ具合・経済など
  - `net_client_tick(world, dt)`：参加者の PC で毎フレーム。次の状態が届くまで動く物を進めておく
  - `net_ref_of(obj)` / `net_ref(world, kind, id)`：下の `addon_call` の引数（街・部屋など）を ID でやり取りする
- 画面から MOD の状態を変える操作（売り買いなど）は `world.addon_call("MOD の名前", "economy.buy", 引数…)` で呼びます。
  参加者の PC でもすぐに行い（画面にすぐ出すため）、ホストでも行います（ホストの結果が正しく、`net_state` で揃います）。
  例は `src/land/city/ui.rs`（街は本体の一部だが、同じ口を使う）。
- `mod.json` の `"builtin": true` は本体に入っている MOD の印です（パッケージを作り直すと上書きされます）。


## モーション（カメラモードで選ぶ動き）

画面側の拡張（`ClientAddon`）の `emotes()` で `{表示名: pose}` を返すと、カメラモードの「モーション」に並びます
（例は `mods/cute_motions`）。`pose(t)` は動きを始めてからの秒 `t` を受け取り、骨の向きの辞書を返す関数です。
向きは体の向きで表し、腕・脚は `(外, 上, 前)`（左右とも「外」が体の外側）、胴・顔は `(右, 上, 前)` です。長さはそろえなくてよく、
書いていない骨はふだんの立ち姿のままです。

| キー | 意味 |
|---|---|
| `arm_l` / `arm_r`、`fore_l` / `fore_r` | 上腕・前腕の向き（例：下ろす `(0.25, -1, 0.05)`、真横 `(1, 0, 0)`、真上 `(0.2, 1, 0)`） |
| `thigh_l` / `thigh_r`、`shin_l` / `shin_r` | 太もも・すねの向き（足先は地面と平行に保つ） |
| `spine` / `chest` | 胴の上の向き（前にかがむ `(0, 1, 0.7)`） |
| `head` / `tilt` | 顔の向き／首をかしげる角度（右へ +、ラジアン） |
| `twist` / `bob` / `face` | 腰のひねり（ラジアン）／腰の上下（m）／体全体の向き（左回り +、ラジアン） |
| `blink` | 目を閉じる（0〜1） |
| `hand_l` / `hand_r` | 手の形：`"relax"`（力を抜く。書かないときもこれ）・`"open"`（開く）・`"flat"`（そろえて伸ばす）・`"fist"`（にぎる）・`"grip"`（物を持つ）・`"point"`（指さす）・`"peace"`（ピース）・`"paw"`（うさぎの手）・`"pinch"`（つまむ）。`{"Index": (曲げ, 開き), …}` の辞書でも書ける（指は Thumb・Index・Middle・Ring・Little、角度は rad。親指は (寄せる量, 曲げ)） |
| `palm_l` / `palm_r` | 手のひらを向ける向き（腕と同じ (外, 上, 前)）。腕（`arm_*`）を書いたときだけ。手首と前腕をひねって向ける |

動きをつけた体を描くのは、見た目の MOD（`skinmodel(dummy)` の VRM の体）です。始めと終わりは自動でなめらかにつながります。
マルチプレイでは、選んだモーションはほかの人の画面でも動きます（その人も同じモーションの MOD を持っていれば）。
