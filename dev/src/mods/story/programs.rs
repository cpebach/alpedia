//! ストーリーの乗り物のブロックプログラム。
//!
//! ブロックの画面（コンピューターを P）で開いて、中身を見たり変えたりできる。
//! どれも同じ考え方：
//!   ・進みたい速さ − 今の速さ → 傾けたい角度（前・右）
//!   ・傾けたい角度 − 今の傾き → 前後・左右の推進機の出力の差（姿勢制御。棒の姿勢制御と同じ「ずれ × 係数」）
//!   ・浮きたい高さ − 今の高さ → 推進機みんなの出力（重さを支えるぶん ＋ ずれのぶん）
//!   ・推進機の出力は、それぞれの真上のバルブの開き具合で変える（後ろ左・後ろ右・前左・前右）

use serde_json::json;

use crate::script::blocks as b;
use crate::util::Val;

/// 推進機 4 つの最大推力 (N)
pub const THRUST4: f64 = 600000.0;
/// 飛んでいる間のバルブのいちばん小さい開き具合（火を消さない）
pub const KEEP: f64 = 0.02;
pub const VALVES: [&str; 4] = ["バルブ 後左", "バルブ 後右", "バルブ 前左", "バルブ 前右"];

// --- ブロックを作る道具 ---------------------------------------------------
fn n(v: f64) -> Val {
    json!({"type": "num", "v": v})
}
fn t(v: &str) -> Val {
    json!({"type": "text", "v": v})
}
fn v(name: &str) -> Val {
    json!({"type": "var", "name": name})
}
fn s(name: &str) -> Val {
    json!({"type": "sensor", "name": name})
}
fn op(o: &str, a: Val, b: Val) -> Val {
    json!({"type": "op", "op": o, "a": a, "b": b})
}
fn add(xs: Vec<Val>) -> Val {
    let mut it = xs.into_iter();
    let mut out = it.next().unwrap_or_else(|| n(0.0));
    for x in it {
        out = op("+", out, x);
    }
    out
}
fn sub(a: Val, b: Val) -> Val {
    op("-", a, b)
}
fn mul(a: Val, b: Val) -> Val {
    op("×", a, b)
}
fn div(a: Val, b: Val) -> Val {
    op("÷", a, b)
}
fn cmp(o: &str, a: Val, b: Val) -> Val {
    json!({"type": "cmp", "op": o, "a": a, "b": b})
}
fn both(a: Val, b: Val) -> Val {
    json!({"type": "logic", "op": "and", "a": a, "b": b})
}
fn either(a: Val, b: Val) -> Val {
    json!({"type": "logic", "op": "or", "a": a, "b": b})
}
fn key(k: &str) -> Val {
    json!({"type": "key", "key": k})
}
fn seated() -> Val {
    json!({"type": "bsensor", "name": "seated"})
}
fn rnd(a: Val) -> Val {
    json!({"type": "func", "fn": "四捨五入", "a": a})
}
fn join(parts: Vec<Val>) -> Val {
    let mut it = parts.into_iter().rev();
    let mut node = it.next().unwrap_or_else(|| t(""));
    for p in it {
        node = json!({"type": "join", "a": p, "b": node});
    }
    node
}
fn radio(ch: &str) -> Val {
    json!({"type": "radio_val", "ch": t(ch)})
}
fn radio_has(ch: &str) -> Val {
    json!({"type": "radio_has", "ch": t(ch)})
}
fn stmt(kind: &str, kw: Val) -> Val {
    let mut st = b::new_stmt(kind).unwrap_or_else(|_| json!({"type": kind}));
    if let (Some(o), Some(k)) = (st.as_object_mut(), kw.as_object()) {
        for (a, x) in k {
            o.insert(a.clone(), x.clone());
        }
    }
    st
}
fn setv(name: &str, value: Val) -> Val {
    stmt("set_var", json!({"var": name, "value": value}))
}
fn chg(name: &str, value: Val) -> Val {
    stmt("change_var", json!({"var": name, "value": value}))
}
fn iff(cond: Val, body: Vec<Val>) -> Val {
    stmt("if", json!({"cond": cond, "body": body}))
}
fn if_else(cond: Val, body: Vec<Val>, other: Vec<Val>) -> Val {
    stmt("if_else", json!({"cond": cond, "body": body, "else": other}))
}
/// 変数 name を lo〜hi に収める
fn clamp(name: &str, lo: f64, hi: f64) -> Vec<Val> {
    vec![iff(cmp(">", v(name), n(hi)), vec![setv(name, n(hi))]), iff(cmp("<", v(name), n(lo)), vec![setv(name, n(lo))])]
}
fn valve(name: &str, value: Val) -> Val {
    stmt("valve_flow", json!({"dev": name, "value": value}))
}
fn show(text: Val, width: f64) -> Val {
    stmt("display", json!({"text": text, "width": n(width)}))
}
fn say(text: &str) -> Val {
    stmt("print", json!({"text": t(text)}))
}
fn func(name: &str, a: Val) -> Val {
    json!({"type": "func", "fn": name, "a": a})
}
fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

// --- 矢印（ベクトル）のブロック ----------------------------------------------
fn vs(name: &str) -> Val {
    json!({"type": "vsensor", "name": name})
}
fn vv(name: &str) -> Val {
    json!({"type": "vvar", "name": name})
}
fn vec3(x: f64, y: f64, z: f64, frame: &str) -> Val {
    json!({"type": "vec", "frame": frame, "x": n(r3(x)), "y": n(r3(y)), "z": n(r3(z))})
}
pub fn vto(p: [f64; 3]) -> Val {
    json!({"type": "vto", "x": n(r3(p[0])), "y": n(r3(p[1])), "z": n(r3(p[2]))})
}
fn vadd(a: Val, b: Val) -> Val {
    json!({"type": "vop", "op": "+", "a": a, "b": b})
}
fn vsub(a: Val, b: Val) -> Val {
    json!({"type": "vop", "op": "-", "a": a, "b": b})
}
fn vmul(a: Val, k: Val) -> Val {
    json!({"type": "vscale", "op": "×", "a": a, "b": k})
}
fn vnorm(a: Val) -> Val {
    json!({"type": "vnorm", "a": a})
}
fn vclamp(a: Val, k: Val) -> Val {
    json!({"type": "vclamp", "a": a, "b": k})
}
fn vperp(a: Val, b: Val) -> Val {
    json!({"type": "vperp", "a": a, "b": b})
}
fn vtilt(a: Val, b: Val, deg: f64) -> Val {
    json!({"type": "vtilt", "a": a, "b": b, "n": n(deg)})
}
fn vlen(a: Val) -> Val {
    json!({"type": "vlen", "a": a})
}
fn vcomp(a: Val, axis: &str) -> Val {
    json!({"type": "vcomp", "axis": axis, "a": a})
}
fn vdot(a: Val, b: Val) -> Val {
    json!({"type": "vdot", "a": a, "b": b})
}
fn setvv(name: &str, value: Val) -> Val {
    stmt("set_vvar", json!({"var": name, "value": value}))
}
fn show_vec(value: Val, color: &str, scale: f64) -> Val {
    stmt("show_vec", json!({"value": value, "color": color, "scale": n(scale)}))
}

fn program(scripts: Vec<Val>) -> Val {
    let mut p = b::new_program();
    if let Some(a) = p["scripts"].as_array_mut() {
        a.extend(scripts);
    }
    p
}
fn handler(kind: &str, body: Vec<Val>) -> Val {
    stmt(kind, json!({"body": body}))
}

// --- 浮いて進む乗り物の制御（バイクとドローンで共通） ----------------------
/// 変数 前後目標・左右目標（m/秒）と 目標高さ（m）に向けて、4 つのバルブの開き具合を決めて点火する。
/// tilt：傾ける角度の上限（度。横への加速は 重力 × tan(角度) なので、月では大きく傾ける）
fn hover_control(thrust4: f64, valves: [&str; 4], tilt: f64) -> Vec<Val> {
    let mut out = vec![
        // 進みたい速さとのずれ → 傾けたい角度（度）
        setv("前傾き目標", mul(sub(v("前後目標"), s("fwd_speed")), n(6.0))),
        setv("右傾き目標", mul(sub(v("左右目標"), s("right_speed")), n(6.0))),
    ];
    out.extend(clamp("前傾き目標", -tilt, tilt));
    out.extend(clamp("右傾き目標", -tilt, tilt));
    out.extend([
        // 姿勢制御：傾きのずれ × 0.02 − 傾く速さ × 0.012（後ろを強くすると前へ、左を強くすると右へ傾く）
        setv("前後", sub(mul(sub(v("前傾き目標"), s("pitch")), n(0.02)), mul(s("pitch_rate"), n(0.012)))),
        setv("左右", sub(mul(sub(v("右傾き目標"), s("roll")), n(0.02)), mul(s("roll_rate"), n(0.012)))),
        // 高さ：ずれ × 1.8 − 上下の速さ × 2.2（加速は ±4 m/s² まで）
        setv("加速", sub(mul(sub(v("目標高さ"), s("altitude")), n(1.8)), mul(s("vspeed"), n(2.2)))),
    ]);
    out.extend(clamp("加速", -4.0, 4.0));
    out.extend([
        // 重さを支える出力 ＝ 質量 ×（重力 ＋ 加速）÷ 推進機 4 つの推力（火を消さないために足す分を引いておく）
        setv("出力", sub(div(mul(s("mass"), add(vec![s("gravity"), v("加速")])), n(thrust4)), n(KEEP))),
        valve(valves[0], add(vec![v("出力"), v("前後"), v("左右"), n(KEEP)])),
        valve(valves[1], add(vec![sub(add(vec![v("出力"), v("前後")]), v("左右")), n(KEEP)])),
        valve(valves[2], add(vec![sub(v("出力"), v("前後")), v("左右"), n(KEEP)])),
        valve(valves[3], add(vec![sub(sub(v("出力"), v("前後")), v("左右")), n(KEEP)])),
        stmt("ignite", json!({"dev": "*"})),
    ]);
    out
}

fn close_valves() -> Vec<Val> {
    vec![valve("*", n(0.0))]
}

fn with(mut a: Vec<Val>, b: Vec<Val>) -> Vec<Val> {
    a.extend(b);
    a
}

// --- ホバーバイク ----------------------------------------------------------
pub fn bike_program() -> Val {
    bike("ホバーバイク", 20.0, 1.2)
}
/// キンギの運搬車（vol.2。月の弱い重力でも、すぐに進んで止まれる）
pub fn moon_bike_program() -> Val {
    bike("運搬車", 36.0, 2.6)
}
/// tilt：傾ける角度の上限、hover：浮く高さ（大きく傾けるなら、前が地面をこすらない高さに）
fn bike(name: &str, tilt: f64, hover: f64) -> Val {
    let start = handler("on_start", vec![setv("地面", s("altitude")), setv("浮く高さ", n(hover))]);
    let tick = handler("on_tick", vec![
        if_else(seated(), vec![
            // 座っている：W/S で前・後、A/D で左・右（11 m/秒）、Space / Left Shift で高く・低く
            setv("前後目標", mul(sub(key("w"), key("s")), n(11.0))),
            setv("左右目標", mul(sub(key("d"), key("a")), n(11.0))),
            iff(key("space"), vec![chg("浮く高さ", n(0.15))]),
            iff(key("left shift"), vec![chg("浮く高さ", n(-0.15))]),
            iff(cmp("<", v("浮く高さ"), n(0.4)), vec![setv("浮く高さ", n(hover))]),
        ], vec![
            // 降りた：止まってから、ゆっくり降りる
            setv("前後目標", n(0.0)), setv("左右目標", n(0.0)),
            iff(cmp("<", s("speed"), n(1.5)), vec![chg("浮く高さ", n(-0.05))]),
        ]),
        iff(cmp(">", v("浮く高さ"), n(12.0)), vec![setv("浮く高さ", n(12.0))]),
        iff(cmp("<", v("浮く高さ"), n(0.0)), vec![setv("浮く高さ", n(0.0))]),
        setv("目標高さ", add(vec![v("地面"), v("浮く高さ")])),
        if_else(both(cmp("<", v("浮く高さ"), n(0.3)), cmp("<", s("altitude"), add(vec![v("地面"), n(0.35)]))),
                with(close_valves(), vec![show(t(&format!("{name}\n座ると動きます")), 1.1)]),
                with(hover_control(THRUST4, VALVES, tilt), vec![show(join(vec![t(&format!("{name}\n速さ ")), rnd(s("speed")), t(" m/s\n高さ "),
                                                                          rnd(sub(s("altitude"), v("地面"))), t(" m")]), 1.1)])),
    ]);
    program(vec![start, tick])
}

// --- ドローン（無線で操縦台のキーを受け取る） --------------------------------
pub fn drone_program() -> Val {
    let start = handler("on_start", vec![setv("地面", s("altitude")), setv("目標高さ", s("altitude"))]);
    let tick = handler("on_tick", vec![
        if_else(radio_has("drone/前後"), vec![
            // 操縦台から届いた向き（前後・左右・上下は -1〜1、着陸は 0 か 1）
            setv("前後目標", mul(radio("drone/前後"), n(8.0))),
            setv("左右目標", mul(radio("drone/左右"), n(8.0))),
            chg("目標高さ", mul(radio("drone/上下"), n(0.15))),
            iff(cmp(">", radio("drone/着陸"), n(0.5)), vec![chg("目標高さ", n(-0.075))]),
            setv("状態", n(1.0)),
        ], vec![
            // 電波が切れた：その場でゆっくり降りる
            setv("前後目標", n(0.0)), setv("左右目標", n(0.0)), chg("目標高さ", n(-0.075)), setv("状態", n(0.0)),
        ]),
        iff(cmp("<", v("目標高さ"), v("地面")), vec![setv("目標高さ", v("地面"))]),
        iff(cmp(">", v("目標高さ"), add(vec![s("altitude"), n(4.0)])), vec![setv("目標高さ", add(vec![s("altitude"), n(4.0)]))]),
        stmt("radio_send", json!({"ch": t("drone/高さ"), "value": sub(s("altitude"), v("地面"))})),
        if_else(both(cmp("<", s("altitude"), add(vec![v("地面"), n(0.3)])), cmp("<", v("目標高さ"), add(vec![v("地面"), n(0.05)]))),
                with(close_valves(), vec![show(t("ドローン\n着陸中"), 1.0)]),
                with(hover_control(THRUST4, VALVES, 20.0), vec![show(t("ドローン\n飛行中"), 1.0)])),
    ]);
    program(vec![start, tick])
}

pub fn remote_program() -> Val {
    let tick = handler("on_tick", vec![
        stmt("radio_send", json!({"ch": t("drone/前後"), "value": sub(key("w"), key("s"))})),
        stmt("radio_send", json!({"ch": t("drone/左右"), "value": sub(key("d"), key("a"))})),
        stmt("radio_send", json!({"ch": t("drone/上下"), "value": sub(key("space"), key("left shift"))})),
        stmt("radio_send", json!({"ch": t("drone/着陸"), "value": v("着陸")})),
        if_else(radio_has("drone/高さ"),
                vec![show(join(vec![t("ドローン 高さ "), rnd(radio("drone/高さ")), t(" m\nSpace 上昇・Shift 下降\nX 自動着陸")]), 1.2)],
                vec![show(t("ドローン操縦台\n電波なし"), 1.2)]),
    ]);
    let land = stmt("on_key_down", json!({"key": "x", "body": [setv("着陸", sub(n(1.0), v("着陸")))]}));
    program(vec![tick, land])
}

// --- ルミナス号の航法（月への自動飛行） ---------------------------------------
/// 5×5 の船の下の段：四隅と各辺の真ん中に推進機。それぞれの真上にバルブ（前 = +Z、右 = +X）
pub const SHIP_VALVE_NAMES: [((i64, i64), &str); 8] = [((0, 0), "バルブ 後左"), ((2, 0), "バルブ 後"), ((4, 0), "バルブ 後右"), ((0, 2), "バルブ 左"),
    ((4, 2), "バルブ 右"), ((0, 4), "バルブ 前左"), ((2, 4), "バルブ 前"), ((4, 4), "バルブ 前右")];
/// 船の下の段 (x, z) の推進機の真上のバルブの名前
pub fn ship_valve_name(x: i64, z: i64) -> &'static str {
    SHIP_VALVE_NAMES.iter().find(|(c, _)| *c == (x, z)).map(|(_, n)| *n).unwrap_or("バルブ")
}
/// 推進機 8 つの最大推力 (N)
pub const SHIP_THRUST: f64 = 150000.0 * 8.0;
/// ブースター 1 つ（推進機 2 つ）の最大推力 (N)
pub const BOOSTER_THRUST: f64 = 150000.0 * 2.0;
pub const SHIP_KEEP: f64 = 0.01;
/// 巡航の速さ (m/s)
pub const CRUISE: f64 = 70.0;
/// 減速の強さ (m/s²)
pub const BRAKE: f64 = 2.5;
/// 降下を始める、発着場の上の高さ (m)
pub const HOVER_ALT: f64 = 90.0;
/// 着陸したとみなす、発着場の上面からの重心の高さ (m)
pub const LAND_H: f64 = 1.5;
// 段階（TRANSFER：月までの間はシナリオが船を運ぶ。月は公転していて遠いので。A-01・L-08）
pub const WAIT: i64 = 0;
pub const COUNT: i64 = 1;
pub const ASCENT: i64 = 2;
pub const CRUISING: i64 = 3;
pub const DESCENT: i64 = 4;
pub const LANDED: i64 = 5;
pub const TRANSFER: i64 = 6;

fn attached(dev: &str) -> Val {
    json!({"type": "devbool", "dev": dev, "prop": "結合している"})
}
fn phase_is(k: i64) -> Val {
    cmp("=", v("段階"), n(k as f64))
}

/// 月の発着場 pad（ワールド座標）と、その上方向 pad_up に向けて飛ぶ。
/// 「行きたい速度 − 今の速度」の矢印のぶん加速する（重力のぶんも足す）。推力の向きに船の上を合わせる
pub fn moon_program(pad: [f64; 3], up: [f64; 3]) -> Val {
    let over = [pad[0] + up[0] * HOVER_ALT, pad[1] + up[1] * HOVER_ALT, pad[2] + up[2] * HOVER_ALT];
    let padup = || vec3(up[0], up[1], up[2], "ワールド");
    let start = handler("on_start", vec![setv("段階", n(WAIT as f64)), setv("時刻0", s("time"))]);
    let mut body = vec![
        // 誰も座っていなければ待つ
        iff(both(cmp("<", v("段階"), n(ASCENT as f64)), json!({"type": "not", "a": seated()})),
            vec![setv("段階", n(WAIT as f64)), setv("時刻0", s("time"))]),
        // 多段式：ブースター（前・後）がついていれば、その推進機の分も足す。燃料が無くなったら切り離す
        setv("推力", n(SHIP_THRUST)),
    ];
    for side in ["前", "後"] {
        body.push(iff(attached(&format!("ブースターの留め具 {side}")), vec![chg("推力", n(BOOSTER_THRUST))]));
    }
    body.extend([
        iff(both(attached("ブースターの留め具 前"), cmp("<", json!({"type": "devval", "dev": "ブースター前のタンク", "prop": "燃料"}), n(8.0))),
            vec![stmt("act_detach", json!({"dev": "ブースターの留め具 前"})), stmt("act_detach", json!({"dev": "ブースターの留め具 後"})),
                 say("ブースターを切り離しました（第1段 → 第2段）")]),
        setv("最大加速", div(v("推力"), s("mass"))),
        setvv("発着場へ", vto(pad)),
        setv("高さ", mul(vdot(vv("発着場へ"), padup()), n(-1.0))),
        setvv("行きたい速度", vec3(0.0, 0.0, 0.0, "ワールド")),
        iff(phase_is(WAIT), vec![iff(seated(), vec![setv("段階", n(COUNT as f64))])]),
        iff(phase_is(COUNT), vec![
            setv("残り", sub(n(3.0), sub(s("time"), v("時刻0")))),
            iff(cmp("<", v("残り"), n(0.001)), vec![setv("段階", n(ASCENT as f64)), stmt("act_detach", json!({"dev": "給油口"})),
                                                  say("給油口を切り離しました。発進！")]),
        ]),
        iff(phase_is(ASCENT), vec![
            // まっすぐ上へ 18 m/s
            setvv("行きたい速度", vmul(vs("up"), n(18.0))),
            iff(cmp(">", s("altitude"), n(35.0)), vec![setv("段階", n(CRUISING as f64)), say("巡航：月へ")]),
        ]),
        iff(phase_is(CRUISING), vec![
            // 降下を始める点（発着場の 90 m 上）へ。近づいたら止まれる速さ √(2×減速×距離) に落とす
            setvv("ずれ", vto(over)),
            setv("距離", vlen(vv("ずれ"))),
            setv("巡航の速さ", func("平方根", mul(n(2.0 * BRAKE), v("距離")))),
            iff(cmp(">", v("巡航の速さ"), n(CRUISE)), vec![setv("巡航の速さ", n(CRUISE))]),
            setvv("行きたい速度", vmul(vnorm(vv("ずれ")), v("巡航の速さ"))),
            iff(both(cmp("<", v("距離"), n(6.0)), cmp("<", s("speed"), n(4.0))), vec![setv("段階", n(DESCENT as f64)), say("降下")]),
        ]),
        iff(phase_is(DESCENT), with(vec![
            // 発着場への矢印のうち、発着場の上向きに垂直な部分 ＝ 横のずれ
            setvv("横のずれ", vperp(vv("発着場へ"), padup())),
            setv("降りる速さ", mul(sub(v("高さ"), n(LAND_H)), n(0.2))),
        ], with(clamp("降りる速さ", 0.6, 4.0), vec![
            setv("許すずれ", mul(v("高さ"), n(0.15))),
            iff(cmp("<", v("許すずれ"), n(1.0)), vec![setv("許すずれ", n(1.0))]),
            // ずれているときは高さを保って、真上に来てから降りる
            iff(cmp(">", vlen(vv("横のずれ")), v("許すずれ")), vec![setv("降りる速さ", n(0.0))]),
            setvv("行きたい速度", vadd(vmul(padup(), mul(v("降りる速さ"), n(-1.0))), vclamp(vmul(vv("横のずれ"), n(0.35)), n(3.0)))),
            iff(both(cmp("<", v("高さ"), n(LAND_H)), cmp("<", s("speed"), n(1.2))),
                vec![setv("段階", n(LANDED as f64)), say("着陸しました！ ようこそルナ・ポートへ")]),
        ]))),
    ]);
    // --- 推進機：行きたい加速 → 推力の向きと出力 ---
    let mut fly = vec![
        setvv("重力", vs("gravity")),
        // 加速 ＝（行きたい速度 − 速度）× 0.8 − 重力（重力に負けないぶんも出す）
        setvv("加速", vsub(vmul(vsub(vv("行きたい速度"), vs("velocity")), n(0.8)), vv("重力"))),
        iff(phase_is(COUNT), vec![setvv("加速", vec3(0.0, 0.0, 0.0, "ワールド"))]),
        iff(phase_is(TRANSFER), vec![setvv("加速", vec3(0.0, 0.0, 0.0, "ワールド"))]),
        iff(phase_is(LANDED), vec![setvv("加速", vec3(0.0, 0.0, 0.0, "ワールド"))]),
        setv("出力", div(vlen(vv("加速")), v("最大加速"))),
        iff(cmp(">", v("出力"), n(1.0)), vec![setv("出力", n(1.0))]),
        if_else(cmp(">", v("出力"), n(0.001)), vec![setvv("推力の向き", vnorm(vv("加速")))], vec![setvv("推力の向き", vs("up"))]),
        // 上昇・降下：重力の反対を「上」にして、傾きすぎないようにする
        iff(either(phase_is(ASCENT), phase_is(DESCENT)), vec![
            setvv("上", vnorm(vmul(vv("重力"), n(-1.0)))),
            setv("上への加速", vdot(vv("加速"), vv("上"))),
            if_else(cmp("<", v("上への加速"), n(0.05)), vec![
                // 下へ速めたいときはほとんど噴かさない（重力で落ちる）。横のずれだけ直す
                setvv("横の加速", vperp(vv("加速"), vv("上"))),
                setvv("推力の向き", vtilt(vnorm(vadd(vv("横の加速"), vv("上"))), vv("上"), 25.0)),
                setv("出力", div(vlen(vv("横の加速")), v("最大加速"))),
                iff(cmp(">", v("出力"), n(0.02)), vec![setv("出力", n(0.02))]),
            ], vec![
                setvv("推力の向き", vtilt(vv("推力の向き"), vv("上"), 30.0)),
                setv("出力", div(div(v("上への加速"), vdot(vv("推力の向き"), vv("上"))), v("最大加速"))),
                iff(cmp(">", v("出力"), n(1.0)), vec![setv("出力", n(1.0))]),
            ]),
        ]),
        // 姿勢：船の上を推力の向きに合わせる。推力の向きを船から見た 右・前 の成分に分ける
        setv("右へ", vcomp(vv("推力の向き"), "右")),
        setv("前へ", vcomp(vv("推力の向き"), "前")),
        iff(cmp("<", vcomp(vv("推力の向き"), "上"), n(0.3)), vec![
            // 大きくずれている時は、向きを変えるのを先に（横の向きだけ見て、出力を下げる）
            setvv("横", vnorm(vperp(vv("推力の向き"), vs("ship_up")))),
            setv("右へ", vcomp(vv("横"), "右")),
            setv("前へ", vcomp(vv("横"), "前")),
            iff(cmp(">", v("出力"), n(0.25)), vec![setv("出力", n(0.25))]),
        ]),
        // 前後・左右の出力の差（ずれ × 2 − 傾く速さ × 0.042）
        setv("前後", sub(mul(v("前へ"), n(2.0)), mul(s("pitch_rate"), n(0.0419)))),
        setv("左右", add(vec![mul(v("右へ"), n(-2.0)), mul(s("roll_rate"), n(0.0419))])),
    ];
    for ((x, z), name) in SHIP_VALVE_NAMES {
        let (ox, oz) = ((x - 2) as f64 * 0.5, (z - 2) as f64 * 0.5);
        let mut terms = vec![v("出力")];
        if oz != 0.0 {
            terms.push(mul(v("前後"), n(-oz * 0.5)));
        }
        if ox != 0.0 {
            terms.push(mul(v("左右"), n(ox * 0.5)));
        }
        fly.push(if_else(phase_is(LANDED), vec![valve(name, n(0.0))], // 着いたら火を消す
                         vec![valve(name, add(vec![func("マイナスなら0", add(terms)), n(SHIP_KEEP)]))]));
    }
    for side in ["前", "後"] {
        // ブースターは同じ出力で（前後に 1 つずつなので、傾きは変わらない）
        for k in [1, 2] {
            let vn = format!("バルブ ブースター{side}{k}");
            fly.push(if_else(attached(&format!("ブースターの留め具 {side}")),
                             vec![valve(&vn, add(vec![v("出力"), n(SHIP_KEEP)]))], vec![valve(&vn, n(0.0))]));
        }
    }
    fly.extend([
        stmt("ignite", json!({"dev": "*"})),
        // 矢印を見せる：緑＝行きたい速度、黄＝推力の向き、赤＝重力
        show_vec(vv("行きたい速度"), "緑", 0.5),
        show_vec(vv("推力の向き"), "黄", 6.0),
        show_vec(vv("重力"), "赤", 1.0),
    ]);
    body.push(if_else(either(phase_is(WAIT), phase_is(LANDED)), close_valves(), fly));
    let msg = |text: &str| show(join(vec![t(&format!("ルミナス号 航法\n{text}")), t("\n速さ "), rnd(s("speed")), t(" m/s")]), 1.3);
    body.extend([
        iff(phase_is(WAIT), vec![show(t("ルミナス号 航法\n操縦席に座ると発進します"), 1.3)]),
        iff(phase_is(COUNT), vec![show(join(vec![t("ルミナス号 航法\n発進まで "), rnd(v("残り"))]), 1.3)]),
        iff(phase_is(ASCENT), vec![msg("上昇")]),
        iff(phase_is(CRUISING), vec![show(join(vec![t("ルミナス号 航法\n巡航  月まで "), rnd(v("距離")), t(" m\n速さ "), rnd(s("speed")), t(" m/s")]), 1.3)]),
        iff(phase_is(DESCENT), vec![show(join(vec![t("ルミナス号 航法\n降下  高さ "), rnd(v("高さ")), t(" m\n速さ "), rnd(s("speed")), t(" m/s")]), 1.3)]),
        iff(phase_is(LANDED), vec![msg("着陸")]),
    ]);
    program(vec![start, handler("on_tick", body)])
}

// --- 第3章：搬入の手順（見本：扉の開け閉めだけ。クレーンの手順はプレイヤーが足す） -------------
fn rotate_to(dev: &str, angle: f64, speed: f64) -> Val {
    stmt("act_rotate_to", json!({"dev": dev, "angle": n(angle), "speed": n(speed)}))
}
fn wait(s: f64) -> Val {
    stmt("wait", json!({"n": n(s)}))
}

pub fn crane_starter() -> Val {
    let start = handler("on_start", vec![show(t("搬入の制御\n手順を動かしています"), 1.6)]);
    let tick = handler("on_tick", vec![rotate_to("扉のモーター", 90.0, 60.0), wait(2.0), rotate_to("扉のモーター", 0.0, 60.0), wait(2.0)]);
    program(vec![start, tick])
}

/// クレーンの手順を足したもの（テストと、ヒントの見本）。見本の扉の手順はそのまま、下に 4 つ足すだけ（速さはブロックの始めの値）
pub fn crane_solution() -> Val {
    let mut p = crane_starter();
    if let Some(b) = p["scripts"][1]["body"].as_array_mut() {
        b.extend([rotate_to("クレーンの旋回", 180.0, 45.0), wait(4.0), rotate_to("クレーンの旋回", 0.0, 45.0), wait(4.0)]);
    }
    p
}

// --- 第11章：迎撃（見本は砲塔を上に向けるだけ。ミサイルへの矢印と「撃つ」をプレイヤーが足す） --------
pub fn intercept_starter() -> Val {
    let tick = handler("on_tick", vec![
        stmt("turret_aim", json!({"dev": "*", "vec": vec3(0.0, 1.0, 0.0, "船から見た")})),
        if_else(cmp(">", s("missile_count"), n(0.0)),
                vec![show(join(vec![t("迎撃の制御\nミサイル "), s("missile_count"), t(" 発")]), 1.6)],
                vec![show(t("迎撃の制御\nミサイルなし"), 1.6)]),
    ]);
    program(vec![tick])
}

pub fn intercept_solution() -> Val {
    let mut p = intercept_starter();
    p["scripts"][0]["body"][0] = stmt("turret_aim", json!({"dev": "*", "vec": vs("nearest_missile")}));
    if let Some(a) = p["scripts"][0]["body"][1]["body"].as_array_mut() {
        a.insert(0, stmt("turret_fire", json!({"dev": "*"})));
    }
    p
}

// --- 第12章：ロボット（ホバーバイクと同じ浮き方。動いている間は腕を振る） -------------------------
pub const ROBOT_THRUST4: f64 = 160000.0;

pub fn robot_program() -> Val {
    let start = handler("on_start", vec![setv("地面", s("altitude")), setv("浮く高さ", n(0.8))]);
    let swing = || mul(func("sin", mul(s("time"), n(360.0))), n(35.0));
    let tick = handler("on_tick", vec![
        // コックピットの扉：座ると閉じる・降りると開く
        if_else(seated(), vec![rotate_to("コックピット", -90.0, 120.0)], vec![rotate_to("コックピット", 0.0, 120.0)]),
        if_else(seated(), vec![
            setv("前後目標", mul(sub(key("w"), key("s")), n(9.0))),
            setv("左右目標", mul(sub(key("d"), key("a")), n(9.0))),
            iff(key("space"), vec![chg("浮く高さ", n(0.12))]),
            iff(key("left shift"), vec![chg("浮く高さ", n(-0.12))]),
            iff(cmp("<", v("浮く高さ"), n(0.4)), vec![setv("浮く高さ", n(0.8))]),
        ], vec![
            setv("前後目標", n(0.0)), setv("左右目標", n(0.0)),
            iff(cmp("<", s("speed"), n(1.0)), vec![chg("浮く高さ", n(-0.04))]),
        ]),
        iff(cmp(">", v("浮く高さ"), n(6.0)), vec![setv("浮く高さ", n(6.0))]),
        iff(cmp("<", v("浮く高さ"), n(0.0)), vec![setv("浮く高さ", n(0.0))]),
        setv("目標高さ", add(vec![v("地面"), v("浮く高さ")])),
        // 腕：進んでいる間は前後に振る
        if_else(cmp(">", s("speed"), n(1.5)), vec![
            stmt("act_rotate_to", json!({"dev": "左腕", "angle": swing(), "speed": n(240.0)})),
            stmt("act_rotate_to", json!({"dev": "右腕", "angle": swing(), "speed": n(240.0)})),
        ], vec![rotate_to("左腕", 0.0, 90.0), rotate_to("右腕", 0.0, 90.0)]),
        if_else(both(cmp("<", v("浮く高さ"), n(0.3)), cmp("<", s("altitude"), add(vec![v("地面"), n(0.3)]))),
                with(close_valves(), vec![show(t("ロボット\n座ると動きます"), 1.0)]),
                with(hover_control(ROBOT_THRUST4, VALVES, 20.0), vec![show(join(vec![t("ロボット\n速さ "), rnd(s("speed")), t(" m/s")]), 1.0)])),
    ]);
    program(vec![start, tick])
}

// --- 終章：再加速の航法（看板の地点への矢印を入れる） ------------------------------------------
pub fn reaccel_starter() -> Val {
    let tick = handler("on_tick", vec![
        setvv("向き", vto([0.0, 0.0, 0.0])),
        show_vec(vv("向き"), "緑", 0.05),
        show(join(vec![t("再加速の航法\n目標までの距離 "), rnd(vlen(vv("向き"))), t(" m")]), 1.8),
    ]);
    program(vec![tick])
}

/// 看板の「目標の地点」を入れたもの（ヒントの見本）
pub fn reaccel_solution(target: [f64; 3]) -> Val {
    let mut p = reaccel_starter();
    p["scripts"][0]["body"][0] = setvv("向き", vto(target));
    p
}

/// 最初に書くプログラム（ファイルの名前の元 → 作る関数）
pub const PROGRAMS: [(&str, fn() -> Val); 7] = [("bike", bike_program), ("drone", drone_program), ("drone_remote", remote_program),
    ("crane", crane_starter), ("intercept", intercept_starter), ("robot", robot_program), ("reaccel", reaccel_starter)];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_compile() {
        for (name, f) in PROGRAMS {
            let p = f();
            let py = b::to_python(&p, &format!("{name}.blocks.json"));
            assert!(py.is_ok(), "{name}: {:?}", py.err());
        }
        let m = moon_program([0.0, 100.0, 0.0], [0.0, 1.0, 0.0]);
        assert!(b::to_python(&m, "moon.blocks.json").is_ok());
        assert!(b::has_wait(&crane_solution()["scripts"][1]["body"]));
        let s = serde_json::to_string(&intercept_solution()).unwrap();
        assert!(s.contains("nearest_missile") && s.contains("turret_fire") && s.contains("turret_aim"));
    }
}
