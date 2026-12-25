# 旅の動画（ネムリとネコサの ぐるっとアルペディア）

ネムリとネコサが、列車・フェリー・徒歩だけで住宅地 → 大都市 → 鉱山 → 海岸 → 島と回って帰ってくる、ゆっくり実況風の動画（約 15 分・1080p・30 fps）。
画面はゲームそのもの（同じ世界・物理・描画）を、窓を出さずに 1 コマずつ撮っています。

| ファイル | 中身 |
| --- | --- |
| `script.py` | 台本。場面・カット・カメラ・立ち位置・台詞・読み。直すのは基本ここだけ |
| `build.py` | 声を作る・カットの長さを決める・地図のデータ・撮影 |
| `tts.ps1` | Windows に入っている声（Ayumi・Haruka）で読み上げる |
| `portrait.py` | 立ち絵。VRM の頭だけを描く（表情 7・口 3・まばたき 2） |
| `sound.py` | BGM（作曲も合成もここ）・列車や波の音・声の混ぜ合わせ |
| `compose.py` | 画面・立ち絵・字幕・地図・題字を重ねて mp4 にする |
| `../../dev/examples/travel_film.rs` | 撮影する本体 |
| `../../dev/examples/travel_scout.rs` | 種ごとの名所・町・線路・航路を書き出す（行き先選び用） |

## 作り方

```
cd dev && cargo build --profile ci --example travel_film
cp target/ci/examples/travel_film.exe target/ci/examples/tf.exe
cd ../movies/travel
python portrait.py work/face --size 640
python build.py voice
python build.py map
python build.py render --jobs 3        # 一部だけ：--only a1,a2　確認の静止画：--stills 0,-1
python sound.py
python compose.py --jobs 3 ../output/travel_guru_alpedia.mp4
```

- 途中の物は `work/`（環境変数 `TRAVEL_WORK` で変えられる）。コミットしない
- 街の計画の覚え（`work/world/cache`）は exe の大きさと時刻が鍵。exe を作り直すたびに数分かかるので、`tf.exe` の大きさと時刻をそろえて置くと使い回せる
- 台詞を変えたら `voice` からやり直す。カットの長さが変わるので、そのカットの `render` も要る

## 再放送版（ため口・ハプニング・現地の人・考察・字幕の演出）

台本は `rerun.py`、画面の演出は `rerun_compose.py`。`TRAVEL_SCRIPT=rerun` を付けると、声・撮影・音もこの台本で動く（途中の物は `work/rerun/`。世界・立ち絵・地図は最初の版と共用なので、上の `portrait.py` と `build.py map` は先に済ませておく）。

```
python portrait.py work/face --size 480 --who dabai,sakura,kingi,sirotsu,kensu,rutero,donachi,mikaga,omiku --faces normal,wow
export TRAVEL_SCRIPT=rerun
python build.py voice
python build.py render --jobs 3
python sound.py
python rerun_compose.py --jobs 4 ../output/travel_rerun_alpedia.mp4      # 確認の静止画：--still 秒,秒
```

台詞は `だれ 表情 字幕 | 飾り=… ; 飾り=…`。`*…*` は黄色く大きい字。飾り：

| 飾り | 中身 |
| --- | --- |
| `t` / `c` / `n` | 大きなテロップ（`考察` で始まると見出し） / 小さな※注 / 流れるコメント（`/` で区切る。すべて演出） |
| `big` / `fx` | 字幕の大きさ 1・2 / `zoom`・`shake`・`mono`・`flash`・`face`（顔の大写し） |
| `se` | `don`・`gan`・`tukkomi`・`tin`・`pon`・`pinpon`・`chime` |
| `bs` / `miss` | カットの `board` に描く黒板を何段目まで進めるか / 「やらかし」を 1 つ増やす |
| `r` / `g` / `dur` | 読み / 前の間（秒） / 声の無い台詞の長さ |

考察に出る年や距離は、`travel_film` の `history`・`npcs`・`times`・`ground` で書き出した、種 7 の星の値。

## 再々放送版（雑コラ・アイキャッチ・偽の CM・裁判・クイズ）

台本は `saisai.py`、絵は `saisai_compose.py`（`rerun_compose.py` の上に足している）。作り方は再放送版と同じで、`TRAVEL_SCRIPT=saisai` を付け、最後だけ `python saisai_compose.py --jobs 4 ../output/travel_saisai_alpedia.mp4`。

- 台詞は「、」と「…」を使わず、言い終わる前に次の言い訳が割り込む長い文のあとに、短い文を一つ落とす
- 長い台詞は `／` で字幕の頁を分ける。声は切れない（頁の変わる時刻は、読み上げの印から取る。`mark.cs` は `voice` のときに自動でコンパイルされる）。頁の頭の `{se=…,f=表情,pic=…}` が、その頁の飾り
- `漢字《よみ》`・`｜漢字かな《よみ》` で読みを付ける
- `pic`：雑コラ（`saisai_compose.PICS`）　`vx=big`：巨大な声（1 頁目に書く）　`se`：足した分は `sound.py` の `se`、`e_don`・`e_tin` は人力
- 撮影しないカットは `card(id, 絵の関数, 台詞)`。絵は `fn_…`
- 大きさの違う体は `BODY` の `{"id": …, "scale": …}`

## カットの書き方（travel_film の JSON）

- `frame`：座標の枠。`{"place": 名前, "to": 名前, "yaw": 度, "off": [右, 前]}`・`{"station": [線, 駅]}`・`{"rail": [線, m]}`・`{"port": 名前}`・`{"train": ["$RIDE", 両]}`・`{"ferry": "$RIDE"}`。座標は (右, 上, 前) m
- `when`：乗り物が来る時刻まで待つ。`{"train": 線, "dir": ±1, "s": 線路の m}`・`{…, "at": 駅, "after": 秒}`・`{"ferry": 航路, "dir": ±1, "s": m}`
- `cam`：`pos`・`look` は `[[秒, x, y, z], …]`。`fov`・`linear`・`sway`・`clear`（地面より上に保つ）
- `actors`：`path`・`yaw`・`sit`・`emote`（`[[始, 終, 身ぶりの名前]]`）・`probe`（足もとの床を探し始める高さ）
- 列車どうしが同じ所を通り抜ける区間がある（種 7 の線 76 の s=2770 m あたり、向き -1）。車内のカットは、撮った後に通しで確かめる
