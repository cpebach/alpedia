//! ゲーム同梱の文章（スクリプトの説明 README・チュートリアルの看板とスクリプト）。担当：スクリプト。
//! 元は main/content.py・main/tutorial_rod.py・main/tutorial_drone.py の文字の定数。

/// scripts/README.txt に書く、ゲーム内 Python スクリプトの説明
pub const SCRIPT_README: &str = r#"ゲーム内 Python スクリプト
========================

ここ（saves/<ワールド>/scripts/）に .py を置き、コンピューター機器の state.script に
ファイル名を設定すると、その構築物を制御できます（E キーで起動/停止）。
ゲーム内ではコンピューターを見て P キーを押すと、ファイルの選択・実行・停止と「エディタで開く」ができます。
編集はメモ帳や VS Code などのエディタで行い、保存するとゲームが自動で読み込み直します（実行中でも）。
コンピューターは電力を使います。電力が無いと停止します。

スクリプトには tick(api) 関数を書きます。一定間隔（既定 0.05 秒）で呼ばれます。
import できるのは math / random / statistics のみです。print() はゲーム画面とログに出ます。

api で使えるもの
----------------
api.time              ワールド時刻（秒）
api.position          重心位置 [x,y,z]
api.velocity          速度 [x,y,z]
api.speed             速さ
api.altitude          最寄り惑星の地表からの高度
api.vertical_speed    上下方向の速度
api.up                上方向ベクトル
api.gravity           重心の場所の重力加速度 [x,y,z] m/s²（近くのすべての天体の分の合計）
api.up_local          上方向（構築物ローカル座標。直立なら [0,1,0]）
api.angular_velocity_local  角速度（ローカル座標）
api.velocity_local    速度（ローカル座標）
api.mass              質量 kg
api.power             {"production", "demand", "stored", "capacity", "ratio"}
api.storage           構築物の精錬機・加工機の中にある物の合計
api.input             操縦席に座っている時に押されているキーの集合
api.seated            この構築物の操縦席に誰かが座っているか（True/False）
api.memory            スクリプト用の保存領域（dict、セーブされる）
api.orientation()     回転行列
api.cavities()        気密空洞の一覧と気圧
api.devices(type=None, name=None)   機器の一覧（type 例: "thruster"）
api.device(name)      名前で機器を取得
api.log(...)          メッセージ表示
api.display(text, face=None, width=None, color=None, background=None)
                      このコンピューターの表面に文字を表示（停止しても残るので看板になる）
                      face: "+X" "-X" "+Y" "-Y" "+Z" "-Z" "all"（省略時はブロックの向き）
                      width: 表示板の幅 m（省略時はブロックの大きさ）
                      color / background: (r,g,b) 0〜1 または 0〜255
api.clear_display()   表示を消す
api.show_arrow(vec, color=(1,0.85,0.15), scale=1)
                      矢印 vec [x,y,z]（ワールド座標）を、構築物の重心から伸びる3Dの矢印で見せる（約0.3秒で消える。
                      毎回呼ぶ。色ごとに1本）
api.stop()            このコンピューターを停止
api.planet()          最寄り惑星 {"name","center","radius","mu","surface_gravity"}
api.orbit()           軌道 {"altitude","apoapsis","periapsis","eccentricity","period",
                      "horizontal_speed","vertical_speed","orbital_speed","time_to_apoapsis"}

無線通信（構築物にアンテナが必要。アンテナが無い・電力が無い・OFF のときは使うとエラー）
------------------------------------------------------------------------------------
api.send(channel, data)     チャンネルに情報を送る。data は数値・文字・True/False/None と、
                            それらのリスト・辞書（4096 文字まで）。送ったものは 2 秒間届く
api.receive(channel)        前回呼んだ後に届いた情報のリスト（古い順）。各要素は
                            {"data": 情報, "from": 送った構築物の名前, "distance": 距離m, "age": 秒}
api.latest(channel, default=None, max_age=1.0)
                            届いている一番新しい情報（max_age 秒より古ければ default）。消えない
api.antenna                 アンテナが使えるか（True/False）
api.antenna_range           届く距離 m（送る側と受ける側の短いほうまで届く。基本のアンテナは 3000 m）
自分の構築物が送ったものは自分では受け取りません。遠隔操作の例は drone.py / drone_remote.py。

機器（devices() の要素）
------------------------
.name .type .kind .direction .state .cell .offset（重心からのローカル位置）
推進機:         .ignite()  点火（電気を少し使う。燃えていれば何もしない）
                .lit       燃えているか　.throttle  いまの出力 0〜1（読み取り）
                燃えている間は燃料を使って推力と電気を出す。タンクと直接つながっていると
                燃料が尽きるまで全開で燃え続ける（止められない）。止める・出力を変えるには、
                タンクとのあいだにバルブを入れて、バルブで（閉じると火が消える。開けたら点火し直す）
バルブ:         .open = 0.0〜1.0  開き具合（True/False も可）。最大流量 × 開き具合だけ燃料・物資を通す
太陽光パネル/精錬機/加工機/通気口: .enabled = True/False
精錬機・加工機: 原料は配管でつながった所（タンク・ほかの機械の作った物）から自動で受け取り、
                作った物は自分の中にためる。つながったタンクは、作った燃料などを受け取る
タンク:         .contents（読み取り）
バッテリー:     .charge（読み取り）
コンピューター: .display(text, ...) / .clear_display()（他のコンピューターに表示）
アクチュエーター（出力面の先の部分を動かす。ローター・ピストン・ヒンジの3種類）:
  ローター:  .rotate(角度, speed=度/秒)  相対回転      .rotate_to(角度, speed)   絶対角度へ
  ピストン:  .extend(量, speed=ブロック/秒)  押し出し（最大ブロック1つ分）
             .retract(量, speed)  引き込み      .extend_to(位置 0〜1, speed)
  （種類にない動作はエラー：ローターは押し出せない・ピストンは回せない）
  どれでも:  .detach()  分離          .attach()  出力面の先のブロックと結合
  .execute()                        P メニューで設定した動作を実行
  ヒンジ（機器「ヒンジ」）も同じ名前で使う：.rotate / .rotate_to で -90〜+90° 振る（ブロックの中心が軸。+ で倒れる側は置き方で決まる）
  .angle .extension .attached .busy（読み取り）
  .output_angle                     出力側ブロックの世界から見た向き（度・横軸なら真上が 0）
"#;

/// 棒の姿勢制御：揺らし役のスクリプト（sway.py）
pub const ROD_SWAY_SCRIPT: &str = r#""""揺らし役：揺らしモーターで台を左右に揺らし続ける（自動）

AMPLITUDE（揺れの大きさ・度）や SPEED（速さ）を変えると、制御の難しさが変わります。
"""
import math

AMPLITUDE = 20.0
SPEED = 0.8


def tick(api):
    a = api.device("揺らしモーター")
    a.rotate_to(AMPLITUDE * math.sin(api.time * SPEED), speed=90)
    api.display("揺らし役\n台を自動で揺らす", width=1.3, color=(1.0, 0.8, 0.5))
"#;

/// 棒の姿勢制御：看板
pub const ROD_SIGNS: [&str; 4] = [
    r#"■ 棒の向きを保とう（姿勢制御）

右の装置は、揺れる台の上に棒が立っています。
台は「揺らしモーター」で左右に揺れ続けます。
台の上の「姿勢モーター」を回して、台が揺れても
棒がいつも同じ向きを向くようにするのが目標です。
（カメラのジンバルや、ロケットの姿勢制御と同じ考え方）

まずはお手本：台が傾いても棒はまっすぐ上のまま。
右端の「お手本」コンピューター（緑の文字）を P で開くと
ブロックで作ったプログラムを見られます。ブロック数個だけ！"#,
    r#"■ ステップ1：手で回してみよう（右の課題装置）
姿勢モーターを見て P → 動作「回転」・量・速さを決めて閉じる → E で実行
→ 揺れに合わせて手で合わせ続けるのは大変…

■ ステップ2：棒の向きを測る
「課題」コンピューター（右端）を P で開くと、
棒の向きを表示するだけのブロックプログラムが入っています。
「姿勢モーター の 出力の向き」は世界から見た棒の角度
（真上が 0°、傾くと ±）。台が揺れると数字が変わります。"#,
    r#"■ ステップ3：自動でまっすぐに保つ（課題コンピューター）
考え方：ずれ（誤差）＝ 目標 − 今の向き。そのぶん反対に回せばよい。

1.「ずっと」の「＋ここに追加」を選び、変数の「□ を □ にする」を押す
　左の枠 → 誤差、右の枠 → 「□ − □」
　中身 a → 変数「目標」、b → 「機器の値…」
　　→ 機器を「姿勢モーター」に、種類 ⟳ で「出力の向き」に
2. アクチュエーターの「□ の角度を □ 度にする」を押す
　機器 → 姿勢モーター、角度 → 「□ + □」
　　a → 機器の値（姿勢モーター の 角度）、b → 変数「誤差」
　速さ → 180
3. Ctrl+R（保存して実行）→ 棒がまっすぐになれば成功！"#,
    r#"■ 姿勢制御の発展

・「起動したとき」の 目標 を 30 にすると、棒が 30° 傾いたまま保たれます
・課題装置の操縦席に座ると、キーが使えます：
　「キー up arrow を押したとき」→「目標 を 10 ずつ変える」
・誤差に × 0.3 をかけると、ゆっくり追いかける動きになります（比例制御）
・「Python をコピー」で、ブロックが Python でどう書かれるか見てみよう
・揺らし役（sway.py）の AMPLITUDE や SPEED を変えて、
　どこまで速い揺れについていけるか試そう

この考え方は、この先のロケットの誘導（orbit.py）でも使われています"#,
];

/// 無線とドローン：チャンネル
pub const DRONE_CHANNEL: &str = "drone";

/// 無線とドローン：看板
pub const DRONE_SIGNS: [&str; 2] = [
    r#"■ アンテナと無線通信

アンテナのある構築物どうしは、コンピューターで
情報をやり取りできます（電力が必要）。
　api.send("チャンネル", 情報)　送る
　api.receive("チャンネル")　　届いたものを受け取る
　api.latest("チャンネル")　　　いちばん新しいものを見る
アンテナがないと、この3つはエラーになります。
届く距離は 3000 m（相手のアンテナの距離の短いほう）。
ブロックプログラムでは「通信」のブロックを使います。"#,
    r#"■ ドローンを遠隔操作しよう

右の操縦台の操縦席に座ると（E）、押したキーが
無線でドローンに送られます。
　W/S：前・後　A/D：左・右（操縦台の向きが前）
　Space：上昇　Left Shift：下降
　X：自動で着陸／もう一度 X で離陸
操縦台の画面に、高度・速さ・燃料・電波が出ます。
電波が切れるとドローンはその場でゆっくり降ります。
仕組みは drone.py（ドローン）と drone_remote.py（操縦台）"#,
];

/// ドローンの操縦台（送信側）のスクリプト（drone_remote.py）
pub const DRONE_REMOTE_SCRIPT: &str = r#""""ドローンの操縦台（送信側）

操縦席に座っている間に押しているキーを、操縦台の向き（前・右）と一緒に
チャンネル "drone" で送ります。ドローンから届く状態（"drone/status"）を画面に表示します。
この構築物にアンテナが必要です（無いと api.send がエラーになります）。
"""
CH = "drone"


def tick(api):
    X, Y, Z = api.orientation()            # 操縦台のローカル軸（ワールド座標）：前 = Z、右 = X
    m = api.memory
    if not api.antenna:
        api.display("ドローン操縦台\nアンテナが使えません\n（アンテナが無い・OFF・電力不足）", width=2.2,
                    color=(1.0, 0.6, 0.5))
        return
    keys = sorted(api.input)
    # X は押すたびに「着陸 ⇔ 飛行」を切り替える
    down = "x" in keys
    if down and not m.get("x_prev"):
        m["land"] = not m.get("land", False)
    m["x_prev"] = down
    api.send(CH, {"keys": keys, "fwd": Z, "right": X, "land": m.get("land", False)})

    got = api.receive(CH + "/status")
    if got:
        m["st"] = got[-1]["data"]
        m["dist"] = got[-1]["distance"]
        m["t"] = api.time
    st = m.get("st")
    if st is None or api.time - m.get("t", -99) > 1.0:
        radio = "電波：ドローンが見つかりません"
        body = "（ドローンのコンピューターとアンテナを確認）"
    else:
        radio = "電波：良好（距離 %.0f m）" % m["dist"]
        body = "高度 %.1f m　速さ %.1f m/s\n燃料 %.0f kg　%s" % (st["alt"], st["speed"], st["fuel"], st["mode"])
    help_ = "W/S 前後  A/D 左右  Space 上昇  Shift 下降\nX 着陸/離陸（座ると操作できます）"
    api.display("ドローン操縦台\n" + radio + "\n" + body + "\n" + help_, width=2.2,
                color=(0.75, 1.0, 0.85))
"#;

/// 遠隔操作ドローン（受信側）のスクリプト（drone.py）
pub const DRONE_SCRIPT: &str = r#""""遠隔操作ドローン（受信側）

チャンネル "drone" で届くキー（操縦台から）に合わせて飛びます。
・前後左右のキー → その向きに進む（操縦台の向きが前）。離すとその場で止まる
・Space / Left Shift → 上昇・下降。何も押さなければ高さを保つ
・電波が切れたら、その場でゆっくり降りて着陸する
四隅の推進機の出力（真上のバルブの開き具合）に差をつけて機体を傾け、傾いた向きに進みます。
自分の状態はチャンネル "drone/status" で送り返します。
"""
import math

CH = "drone"
THRUST = 150000.0      # 推進機1つの最大推力 (N)
MAX_SPEED = 8.0        # 水平の最高速度 (m/s)
CLIMB = 3.0            # 上昇・下降の速さ (m/s)
MAX_LEAN = 0.45        # 最大の傾き（約 24°）
DT = 0.05              # コンピューターの実行間隔 (秒)
KEEP = 0.02            # 飛んでいる間のバルブのいちばん小さい開き具合（火を消さない）


def engines(api):
    """推進機と、その燃料を通すバルブ（いちばん近いもの）の組。推力はバルブの開き具合で変える。"""
    vs = api.devices("valve")
    out = []
    for t in api.devices("thruster"):
        to = t.offset
        best = min(vs, key=lambda v: sum((a - b) ** 2 for a, b in zip(v.offset, to)), default=None)
        out.append((t, best))
    return out


def set_power(t, v, x, keep=KEEP):
    """推進機 t の出力を x（0〜1）にする：バルブ v を開き、火が消えていれば点火し直す（点火は電気を少し使う）。
    keep：飛んでいる間は少しだけ開けておき、火が消えないようにする。"""
    x = min(keep + max(x, 0.0), 1.0)          # 少し足しておく（差をつける分は消さない）
    if v is not None:
        v.open = x
    if x > 0:
        t.ignite()


def stop_all(api):
    """すべてのバルブを閉じる（推進機の火が消える）。"""
    for v in api.devices("valve"):
        v.open = 0.0


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def flat(v, up):
    """上方向の成分を除いた水平のベクトル"""
    d = dot(v, up)
    return [v[0] - up[0] * d, v[1] - up[1] * d, v[2] - up[2] * d]


def unit(v):
    n = math.sqrt(dot(v, v)) or 1.0
    return [v[0] / n, v[1] / n, v[2] / n]


def tick(api):
    m = api.memory
    up = api.up
    alt = api.altitude
    if "ground" not in m:
        m["ground"] = alt                  # 起動したときの高さ＝地面に置いたときの高さ（地面からの重心の高さ）
        m["target"] = alt
    # アンテナが使えない（OFF・電力不足など）ときは、電波が切れたのと同じ扱い（その場で着陸）
    msg = api.latest(CH, max_age=0.5) if api.antenna else None
    link = msg is not None
    keys = set(msg["keys"]) if link else set()
    land = (not link) or bool(msg.get("land", False))   # 電波が切れたときも着陸する

    # --- 目標の高さ ---
    target = m["target"]
    vs = api.vertical_speed
    if "space" in keys and not land:
        target = alt + CLIMB * 1.3         # 少し上を目標にし続ける（＝ほぼ CLIMB の速さで上がる）
        m["climb"] = True
    elif "left shift" in keys or land:
        target = alt - (CLIMB if not land else 1.5) * 1.3   # 着陸・電波なしのときはゆっくり降りる
        m["climb"] = True
    elif m.get("climb"):
        target = alt + vs * 0.3            # キーを離したら、その辺りの高さで止まる
        m["climb"] = False
    target = max(target, m["ground"])
    m["target"] = target
    if alt < m["ground"] + 0.3 and target <= m["ground"] + 0.01:
        stop_all(api)                      # 地面に着いたら止める（バルブを閉じると火が消える）
        report(api, alt, "着陸中" if link else "電波なし（着陸）")
        return

    # --- 進みたい速度（操縦台の向きで） ---
    fwd = unit(flat(msg["fwd"], up)) if link else [0, 0, 0]
    right = unit(flat(msg["right"], up)) if link else [0, 0, 0]
    sx = (1 if "d" in keys else 0) - (1 if "a" in keys else 0)
    sz = (1 if "w" in keys else 0) - (1 if "s" in keys else 0)
    want = [(right[i] * sx + fwd[i] * sz) * MAX_SPEED for i in range(3)]
    v = api.velocity
    vh = flat(v, up)
    err = [want[i] - vh[i] for i in range(3)]
    lean = [e * 0.12 for e in err]
    n = math.sqrt(dot(lean, lean))
    if n > MAX_LEAN:
        lean = [x * MAX_LEAN / n for x in lean]
    d = unit([up[i] + lean[i] for i in range(3)])      # 推力を向けたい方向（ワールド）

    # --- 姿勢：機体の上（ローカル Y）を d に向ける ---
    X, Y, Z = api.orientation()
    ex, ez = dot(d, X), dot(d, Z)
    wx, wy, wz = api.angular_velocity_local
    tx = ez * 3.0 - wx * 1.5
    tz = -ex * 3.0 - wz * 1.5

    # --- 高さ：目標の高さに近づける（重さを支える推力＋ずれの分） ---
    acc = max(-4.0, min(4.0, (target - alt) * 1.5 - vs * 2.0))
    pl = api.planet()
    g = pl["mu"] / max(dot([api.position[i] - pl["center"][i] for i in range(3)],
                           [api.position[i] - pl["center"][i] for i in range(3)]), 1.0) if pl else 9.8
    thrusters = api.devices("thruster")
    tilt = max(dot(Y, up), 0.5)
    base = api.mass * (g + acc) / (len(thrusters) * THRUST * tilt) if thrusters else 0.0
    for t, v in engines(api):
        ox, oy, oz = t.offset
        set_power(t, v, base + (-oz * tx + ox * tz) * 0.4)
    report(api, alt, "飛行中" if link else "電波なし（降下中）")


def report(api, alt, mode):
    m = api.memory
    fuel = sum(t.contents.get("fuel", 0) for t in api.devices("tank"))
    if api.antenna:
        api.send(CH + "/status", {"alt": alt - m.get("ground", 0.0), "speed": api.speed, "fuel": fuel, "mode": mode})
    api.display("ドローン\n" + mode, width=1.0, color=(1.0, 0.85, 0.5))
"#;
