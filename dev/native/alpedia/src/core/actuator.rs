//! アクチュエーター：回転・押し出し・引き込み・分離・結合。担当：機器。
//!
//! アクチュエーターは向き（出力面）を持つブロック。
//! - 回転   : 出力面の先につながったブロック（とその先の部分）を、向きを軸に回す
//!            ヒンジ（別の機器）は、ヒンジのブロックの中心を軸に -90〜+90° 振る（扉・腕の関節など。曲がる側は置き方で決まる）
//! - 押し出し: 自分が伸びて、出力面の先を押し出す（最大でブロック1つ分）
//! - 引き込み: 伸びた分を引き戻す
//! - 分離   : 出力面の結合を切り離す（先の部分は別の構築物になる）
//! - 結合   : 出力面の先にあるブロック（別の構築物でも可）とつなぐ
//!
//! 操作方法は2通り：コンピューターのスクリプト（actuator.rotate(90) など）か、P で動作を決めて E で実行。

use std::collections::{HashMap, HashSet};

use crate::core::construct::{joint_pairs, link_key, Cell, Construct, Device, DIRS, DIR_NAMES};
use crate::core::devices::{self, vox_center, vox_frame};
use crate::core::registry::Registry;
use crate::core::world::World;
use crate::util::v3::{self, M3, V3};
use crate::util::val::num;
use crate::util::{Dict, Val, ValExt};

/// ヒンジで曲げられる角度（-90〜+90°。0 がまっすぐ）
pub const HINGE_MAX: f64 = 90.0;
/// P メニューで選べる角度
pub const HINGE_AMOUNTS: [f64; 11] = [-90.0, -60.0, -45.0, -30.0, -15.0, 0.0, 15.0, 30.0, 45.0, 60.0, 90.0];
pub const ACTIONS: [&str; 6] = ["rotate", "extend", "retract", "detach", "attach", "none"];
pub const ACTION_NAMES: [(&str, &str); 6] =
    [("rotate", "回転"), ("extend", "押し出し"), ("retract", "引き込み"), ("detach", "分離"), ("attach", "結合"), ("none", "なし")];

fn corner_bit(c: usize, ax: usize) -> usize {
    (c >> ax) & 1
}

fn gf(st: &Dict, k: &str, d: f64) -> f64 {
    st.f(k, d)
}

/// 回転・ヒンジのトルクの上限（N·m。A-52）：状態の "torque"。無いか負なら上限なし（inf）、0 は自由に回る（力を出さない）
pub fn act_torque(st: &Dict) -> f64 {
    let t = st.f("torque", -1.0);
    if t < 0.0 || !t.is_finite() { f64::INFINITY } else { t }
}

/// アクチュエーターの種類："rotor" / "piston" / "hinge" / "both"
pub fn motion(dev: Option<&Device>, reg: Option<&Registry>) -> &'static str {
    let Some(dev) = dev else { return "both" };
    let dd = reg.and_then(|r| r.device(&dev.def));
    let p = dd.map(devices::params_of);
    let m = p.and_then(|p| p.get("motion")).and_then(|m| m.as_str());
    for k in ["rotor", "piston", "hinge", "both"] {
        if m == Some(k) {
            return k;
        }
    }
    if p.map_or(false, |p| p.b("hinge", false)) || dev.def == "hinge" {
        return "hinge";
    }
    if dev.def == "piston" {
        return "piston";
    }
    if dev.def == "actuator" && dd.is_none() {
        return "rotor";
    }
    "both"
}

/// その種類でできる動作
pub fn actions_for(m: &str) -> &'static [&'static str] {
    match m {
        "rotor" => &["rotate", "detach", "attach", "none"],
        "piston" => &["extend", "retract", "detach", "attach", "none"],
        "hinge" => &["rotate", "detach", "attach", "none"],
        _ => &["rotate", "extend", "retract", "detach", "attach", "none"],
    }
}

pub fn motion_name(m: &str) -> &'static str {
    match m {
        "rotor" => "ローター",
        "piston" => "ピストン",
        "hinge" => "ヒンジ",
        _ => "アクチュエーター",
    }
}

/// 既定の動作（P メニュー）
pub fn default_preset(dev: Option<&Device>, reg: Option<&Registry>) -> Val {
    if motion(dev, reg) == "piston" {
        serde_json::json!({"action": "extend", "amount": 1.0, "speed": 0.5})
    } else {
        serde_json::json!({"action": "rotate", "amount": 90.0, "speed": 90.0})
    }
}

/// その動作ができなければ Err（メッセージ）
pub fn act_check_action(c: &Construct, i: usize, action: &str) -> Result<(), String> {
    let d = c.devs.get(i).and_then(|d| d.as_ref());
    let m = motion(d, Some(&c.reg));
    if actions_for(m).contains(&action) {
        return Ok(());
    }
    let what = match action {
        "rotate" => "回せません",
        "extend" => "押し出せません",
        "retract" => "引き込めません",
        _ => "できません",
    };
    let hint = match m {
        "rotor" => "回転・分離・結合だけ。押し出すならピストンを使ってください",
        "piston" => "押し出し・引き込み・分離・結合だけ。回すならローターを使ってください",
        "hinge" => "曲げる・分離・結合だけ",
        _ => "",
    };
    let name = d.map(|d| d.name.as_str()).unwrap_or("");
    Err(format!("{name}（{}）は{what}（{hint}）", motion_name(m)))
}

// ---------------------------------------------------------------------------
// ヒンジ
// ---------------------------------------------------------------------------

/// 出力の軸に垂直な 4 つの向き
pub fn hinge_sides(d: usize) -> Vec<usize> {
    (0..6).filter(|k| k / 2 != d / 2).collect()
}

pub fn default_hinge_side(d: usize) -> usize {
    if d / 2 == 1 { 5 } else { 3 }
}

/// 出力面の4隅のうち、辺 side の側にある2つの番号
pub fn hinge_pair(d: usize, side: usize) -> Option<(usize, usize)> {
    let ax = side / 2;
    let want = if side % 2 == 0 { 1 } else { 0 };
    let jp = joint_pairs(d);
    let ks: Vec<usize> = (0..4).filter(|&k| corner_bit(jp[k].0, ax) == want).collect();
    if ks.len() == 2 { Some((ks[0], ks[1])) } else { None }
}

/// ヒンジの機器か
pub fn is_hinge_dev(dev: Option<&Device>, reg: Option<&Registry>) -> bool {
    let Some(dev) = dev else { return false };
    if dev.def == "hinge" {
        return true;
    }
    let Some(dd) = reg.and_then(|r| r.device(&dev.def)) else { return false };
    devices::params_of(dd).b("hinge", false)
}

/// ヒンジの曲がる側（向きの番号）。置いたときに決めた側、無ければ既定
pub fn hinge_side(dev: &Device) -> usize {
    let d = dev.dir;
    let h = dev.state.i("hinge", -1);
    let du = d % 6;
    if h >= 0 && hinge_sides(du).contains(&(h as usize)) && d < 6 {
        return h as usize;
    }
    default_hinge_side(du)
}

/// ヒンジなら、軸になる辺（出力面の4隅のうち2つの番号）。回転のアクチュエーターなら None
pub fn hinge_of(dev: Option<&Device>, reg: Option<&Registry>) -> Option<(usize, usize)> {
    if !is_hinge_dev(dev, reg) {
        return None;
    }
    let dev = dev?;
    hinge_pair(dev.dir % 6, hinge_side(dev))
}

/// 置くとき：出力の軸に垂直な4つの向きのうち、見ている向き look にいちばん近いもの（その側へ曲がる）
pub fn act_side_toward(frame_rows: &M3, d: usize, look: V3) -> usize {
    let d = d % 6;
    let (mut best, mut bk) = (-2.0, default_hinge_side(d));
    for k in hinge_sides(d) {
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        let dt = v3::dot(v3::scl(frame_rows[k / 2], s), look);
        if dt > best {
            best = dt;
            bk = k;
        }
    }
    bk
}

/// 動きの名前（P メニュー）
pub fn act_mode_name(dev: Option<&Device>) -> String {
    if let Some(d) = dev {
        if is_hinge_dev(Some(d), None) {
            return format!("ヒンジ（+ で {} 側へ倒れる）", DIR_NAMES[hinge_side(d)]);
        }
    }
    "回転".into()
}

pub fn act_is_actuator(c: &Construct, i: usize) -> bool {
    c.dev_type(i) == Some("actuator")
}

/// 押し出せる長さ（ブロック）
pub fn stroke(c: &Construct, i: usize) -> f64 {
    c.dev_def(i).map_or(1.0, |dd| devices::params_of(dd).f("stroke", 1.0))
}

/// 出力面の先のセル
pub fn output_cell(c: &Construct, i: usize) -> Cell {
    let d = c.devs[i].as_ref().map_or(0, |d| d.dir) % 6;
    let dt = DIRS[d];
    let cell = c.cells[i];
    [cell[0] + dt[0], cell[1] + dt[1], cell[2] + dt[2]]
}

/// 出力面が結合しているか
pub fn is_attached(c: &Construct, i: usize) -> bool {
    c.links.contains(&link_key(c.cells[i], output_cell(c, i)))
}

/// 角度・伸びが目標へ向かって動いているか
pub fn act_busy(st: &Dict) -> bool {
    (gf(st, "ext_target", 0.0) - gf(st, "ext", 0.0)).abs() > 1e-4 || (gf(st, "angle_target", 0.0) - gf(st, "angle", 0.0)).abs() > 1e-3
}

/// アクチュエーター i の両側（本体の部分と出力の先の部分）が、どちらもアンカーで固定されている（動かせない）か。
/// 要る：Construct::actuator_locked(i)（仮：部分の番号をここで数える）
pub fn actuator_locked(c: &Construct, i: usize) -> bool {
    let anc = devices::dev_ids(c, "anchor");
    if anc.is_empty() || c.devs.get(i).map_or(true, |d| d.is_none()) {
        return false;
    }
    let Some(&j) = c.index.get(&output_cell(c, i)) else { return false };
    let label = devices::part_roots(c);
    let fixed: HashSet<usize> = anc.iter().map(|&a| label[a]).collect();
    fixed.contains(&label[i]) && fixed.contains(&label[j])
}

// ---------------------------------------------------------------------------
// 命令
// ---------------------------------------------------------------------------

fn state_mut(c: &mut Construct, i: usize) -> Option<&mut Dict> {
    c.devs.get_mut(i)?.as_mut().map(|d| &mut d.state)
}

/// 回す（angle 度。absolute なら目標の角度そのもの）
pub fn act_cmd_rotate(c: &mut Construct, i: usize, angle: f64, speed: Option<f64>, absolute: bool) {
    let hinge = is_hinge_dev(c.devs.get(i).and_then(|d| d.as_ref()), Some(&c.reg));
    let Some(st) = state_mut(c, i) else { return };
    let mut t = if absolute { angle } else { gf(st, "angle_target", 0.0) + angle };
    if hinge {
        t = t.clamp(-HINGE_MAX, HINGE_MAX);
    }
    st.insert("angle_target".into(), num(t));
    if let Some(s) = speed {
        st.insert("rot_speed".into(), num(s.clamp(1.0, 3600.0)));
    }
    c.wake(true);
}

/// 押し出す（amount ブロック。無ければ 1。absolute なら目標の伸びそのもの）
pub fn act_cmd_extend(c: &mut Construct, i: usize, amount: Option<f64>, speed: Option<f64>, absolute: bool) {
    let mx = stroke(c, i);
    let Some(st) = state_mut(c, i) else { return };
    let a = amount.unwrap_or(1.0);
    let t = if absolute { a } else { gf(st, "ext_target", 0.0) + a };
    st.insert("ext_target".into(), num(t.max(0.0).min(mx)));
    if let Some(s) = speed {
        st.insert("ext_speed".into(), num(s.clamp(0.01, 10.0)));
    }
    c.wake(true);
}

/// 引き込む
pub fn act_cmd_retract(c: &mut Construct, i: usize, amount: f64, speed: Option<f64>) {
    act_cmd_extend(c, i, Some(-amount), speed, false)
}

/// 出力面の結合を外す。外れたら true（分かれた部分の処理はワールドで行う）
pub fn act_cmd_detach(c: &mut Construct, i: usize) -> bool {
    let cell = c.cells[i];
    let key = link_key(cell, output_cell(c, i));
    let mut found = c.links.remove(&key);
    found |= c.extras.remove(&key).is_some();
    // 出力面の頂点につながる追加結合も外す
    let d = c.devs[i].as_ref().map_or(0, |d| d.dir) % 6;
    let face: Vec<usize> = joint_pairs(d).iter().map(|p| p.0).collect();
    let keys: Vec<_> = c.extras.keys().copied().filter(|k| k.0 == cell || k.1 == cell).collect();
    for k in keys {
        let (k0, k1) = (k.0 == cell, k.1 == cell);
        let lst = c.extras.get(&k).cloned().unwrap_or_default();
        let keep: Vec<_> = lst.iter().copied().filter(|e| !((k0 && face.contains(&e.0)) || (k1 && face.contains(&e.1)))).collect();
        if keep.len() != lst.len() {
            found = true;
            if keep.is_empty() {
                c.extras.remove(&k);
            } else {
                c.extras.insert(k, keep);
            }
        }
    }
    if found {
        c.rebuild();
    }
    found
}

/// 出力面の中心・法線・4頂点の位置
pub fn face_info(c: &Construct, i: usize) -> (V3, V3, [V3; 4]) {
    let d = c.devs[i].as_ref().map_or(0, |d| d.dir) % 6;
    let jp = joint_pairs(d);
    let pos = &c.pos[8 * i..8 * i + 8];
    let mut pa = [[0.0; 3]; 4];
    let mut ctr = [0.0; 3];
    for k in 0..4 {
        pa[k] = pos[jp[k].0];
        ctr = v3::add(ctr, pa[k]);
    }
    let mut cen = [0.0; 3];
    for p in pos {
        cen = v3::add(cen, *p);
    }
    ctr = v3::scl(ctr, 0.25);
    cen = v3::scl(cen, 1.0 / 8.0);
    let n = v3::sub(ctr, cen);
    let l = v3::norm(n).max(1e-9);
    (ctr, v3::scl(n, 1.0 / l), pa)
}

/// 出力面とその先のブロックの、軸まわりのねじれ角（度）
pub fn measure_twist(c: &Construct, i: usize) -> Option<f64> {
    let j = *c.index.get(&output_cell(c, i))?;
    let d = c.devs[i].as_ref().map_or(0, |d| d.dir) % 6;
    let jp = joint_pairs(d);
    let pa: Vec<V3> = (0..4).map(|k| c.pos[8 * i + jp[k].0]).collect();
    let pb: Vec<V3> = (0..4).map(|k| c.pos[8 * j + jp[k].1]).collect();
    let (_, n, _) = face_info(c, i);
    let mut ma = [0.0; 3];
    let mut mb = [0.0; 3];
    for k in 0..4 {
        ma = v3::madd(ma, pa[k], 0.25);
        mb = v3::madd(mb, pb[k], 0.25);
    }
    let (mut s, mut co) = (0.0, 0.0);
    for k in 0..4 {
        let va = v3::sub(pa[k], ma);
        let vb = v3::sub(pb[k], mb);
        s += v3::dot(v3::cross(va, vb), n);
        co += v3::dot(va, vb);
    }
    Some(s.atan2(co).to_degrees())
}

/// 結合した直後に、今のねじれ角を回転角として取り込む（急に回らないように）
pub fn act_sync_angle(c: &mut Construct, i: usize) {
    if is_hinge_dev(c.devs.get(i).and_then(|d| d.as_ref()), Some(&c.reg)) {
        if let Some(st) = state_mut(c, i) {
            st.insert("angle".into(), num(0.0));
            st.insert("angle_target".into(), num(0.0));
        }
        return;
    }
    let Some(tw) = measure_twist(c, i) else { return };
    let Some(st) = state_mut(c, i) else { return };
    let cur = gf(st, "angle", 0.0);
    let ang = cur + ((tw - cur + 180.0).rem_euclid(360.0) - 180.0);
    st.insert("angle".into(), num(ang));
    st.insert("angle_target".into(), num(ang));
}

/// 出力側ブロックの向き（度）
pub fn act_output_angle(c: &Construct, i: usize, world: Option<&World>) -> f64 {
    let Some(&j) = c.index.get(&output_cell(c, i)) else { return 0.0 };
    if !is_attached(c, i) {
        return 0.0;
    }
    let Some(d) = c.devs[i].as_ref() else { return 0.0 };
    if is_hinge_dev(Some(d), Some(&c.reg)) {
        return gf(&d.state, "angle", 0.0);
    }
    let (ctr, n, _) = face_info(c, i);
    let fr = vox_frame(c, j);
    let axis = (d.dir % 6) / 2;
    let row = if axis == 1 { 2 } else { 1 };
    let mut r = fr[row];
    let mut up = [0.0, 1.0, 0.0];
    if let Some(w) = world {
        if let Some(pl) = w.nearest_planet(ctr) {
            up = w.planets[pl].up(ctr);
        }
    }
    let mut wv = up;
    if v3::dot(n, up).abs() > 0.7 {
        let (rm, _) = c.rigid_fit(None);
        wv = [rm[0][2], rm[1][2], rm[2][2]];
    }
    r = v3::sub(r, v3::scl(n, v3::dot(r, n)));
    wv = v3::sub(wv, v3::scl(n, v3::dot(wv, n)));
    if v3::norm(r) < 1e-6 || v3::norm(wv) < 1e-6 {
        return 0.0;
    }
    v3::dot(n, v3::cross(wv, r)).atan2(v3::dot(wv, r)).to_degrees()
}

/// 動作の量・速さ（P メニューの値）
fn pget(p: &Val, k: &str, d: f64) -> f64 {
    p.f(k, d)
}

/// P メニューで設定した動作を実行（E キー・操縦席のキー）
pub fn act_execute_preset(world: &mut World, cid: &str, i: usize) -> String {
    let Some(c) = world.constructs.get_mut(cid) else { return String::new() };
    let Some(dev) = c.devs.get(i).and_then(|d| d.as_ref()).cloned() else { return String::new() };
    let reg = c.reg.clone();
    let mut p = match dev.state.get("preset") {
        Some(v) if crate::util::val::truthy(v) => v.clone(),
        _ => default_preset(Some(&dev), Some(&reg)),
    };
    let mut a = crate::core::devstate::py_str(p.get("action").unwrap_or(&Val::from("rotate")));
    let m = motion(Some(&dev), Some(&reg));
    if !actions_for(m).contains(&a.as_str()) {
        p = default_preset(Some(&dev), Some(&reg));
        a = p.s("action", "rotate").to_string();
    }
    let name = dev.name.clone();
    let hinge = is_hinge_dev(Some(&dev), Some(&reg));
    let speed = p.get("speed").and_then(crate::util::val::as_f64);
    match a.as_str() {
        "none" => format!("{name}: 設定の動作は「なし」です（コンピューターのプログラムで動かします）"),
        "rotate" if hinge => {
            let mut to = pget(&p, "amount", 90.0);
            if (gf(&dev.state, "angle_target", 0.0) - to).abs() < 0.5 {
                to = 0.0;
            }
            act_cmd_rotate(c, i, to, speed, true);
            let at = c.devs[i].as_ref().map_or(0.0, |d| gf(&d.state, "angle_target", 0.0));
            format!("{name}: {at:+.0}° へ曲げる（{:.0}°/秒）", pget(&p, "speed", 90.0))
        }
        "rotate" => {
            let amt = pget(&p, "amount", 90.0);
            act_cmd_rotate(c, i, amt, speed, false);
            format!("{name}: {amt:+.0}° 回転（{:.0}°/秒）", pget(&p, "speed", 90.0))
        }
        "extend" | "retract" => {
            let before = dev.state.get("ext_target").cloned();
            let amt = pget(&p, "amount", 1.0);
            act_cmd_extend(c, i, Some(if a == "extend" { amt } else { -amt }), speed, false);
            let after = c.devs[i].as_ref().and_then(|d| d.state.get("ext_target").cloned());
            let same = match (&before, &after) {
                (Some(x), Some(y)) => crate::core::devstate::py_eq(x, y),
                (None, None) => true,
                _ => false,
            };
            if a == "extend" {
                if same {
                    return format!("{name}: これ以上押し出せません（最大 {:.1} ブロック）", stroke(c, i));
                }
                format!("{name}: {amt:.2} ブロック押し出し")
            } else {
                if same {
                    return format!("{name}: これ以上引き込めません");
                }
                format!("{name}: {amt:.2} ブロック引き込み")
            }
        }
        "detach" => {
            let ok = world.actuator_detach(cid, i);
            format!("{name}: {}", if ok { "分離しました" } else { "結合しているものがありません" })
        }
        "attach" => {
            let r = act_cmd_attach(world, cid, i);
            format!("{name}: {r}")
        }
        _ => format!("{name}: 不明な動作 {a}"),
    }
}

/// P メニューの表示
pub fn act_preset_text(st: &Dict, hinge: bool) -> String {
    let p = match st.get("preset") {
        Some(v) if crate::util::val::truthy(v) => v.clone(),
        _ => serde_json::json!({"action": "rotate", "amount": 90.0, "speed": 90.0}),
    };
    let an = crate::core::devstate::py_str(p.get("action").unwrap_or(&Val::from("rotate")));
    let name = ACTION_NAMES.iter().find(|x| x.0 == an).map(|x| x.1.to_string());
    if an == "rotate" {
        if hinge {
            return format!("{:+.0}° と 0° を行き来 / {:.0}°/秒", pget(&p, "amount", 90.0), pget(&p, "speed", 90.0));
        }
        return format!("回転 {:+.0}° / {:.0}°/秒", pget(&p, "amount", 90.0), pget(&p, "speed", 90.0));
    }
    if an == "extend" || an == "retract" {
        return format!("{} {:.2}ブロック / {:.2}ブロック/秒", name.unwrap_or_default(), pget(&p, "amount", 1.0), pget(&p, "speed", 0.5));
    }
    name.unwrap_or(an)
}

const LOCKED: &str = "両側ともアンカーで固定されていて動かせません";

/// 毎ティック：角度・伸びを目標へ進め、形（act_scale）に反映する
pub fn act_step(c: &mut Construct, i: usize, dd: &Val, dt: f64, powered: bool, ratio: f64) {
    let params = devices::params_of(dd).clone();
    let mut powered = powered;
    let locked = powered && devices::anchored(c) && actuator_locked(c, i);
    // 元は、止めた次のティックに（電気を使わなくなるので）すぐ知らせを消していた。固定が外れるまで残す
    let was_locked = c.devs[i].as_ref().map_or(false, |d| d.state.get("error").and_then(|v| v.as_str()) == Some(LOCKED));
    let still_locked = locked || (was_locked && devices::anchored(c) && actuator_locked(c, i));
    let attached = is_attached(c, i);
    let axis = c.devs[i].as_ref().map_or(0, |d| d.dir % 6) / 2;
    let Some(st) = state_mut(c, i) else { return };
    crate::core::devstate::fill("actuator", &params, st);
    let mut moving = false;
    if locked {
        let a = st.get("angle").cloned().unwrap_or(num(0.0));
        let e = st.get("ext").cloned().unwrap_or(num(0.0));
        st.insert("angle_target".into(), a);
        st.insert("ext_target".into(), e);
        if !st.get("error").map_or(false, crate::util::val::truthy) {
            st.insert("error".into(), Val::from(LOCKED));
        }
        powered = false;
    } else if !still_locked && was_locked {
        st.remove("error");
    }
    if powered {
        let (e, et) = (gf(st, "ext", 0.0), gf(st, "ext_target", 0.0));
        if (et - e).abs() > 1e-4 {
            let stp = gf(st, "ext_speed", 0.5) * dt * ratio;
            st.insert("ext".into(), num(e + (et - e).clamp(-stp, stp)));
            moving = true;
        }
        let (a, at) = (gf(st, "angle", 0.0), gf(st, "angle_target", 0.0));
        if (at - a).abs() > 1e-3 {
            let stp = gf(st, "rot_speed", 90.0) * dt * ratio;
            st.insert("angle".into(), num(a + (at - a).clamp(-stp, stp)));
            moving = true;
        }
    }
    let ext = gf(st, "ext", 0.0);
    st.insert("attached".into(), Val::Bool(attached));
    if moving {
        c.wake(true);
    }
    if c.act_scale.len() < c.n() {
        c.act_scale.resize(c.n(), [1.0; 3]);
    }
    let mut s = [1.0; 3];
    s[axis] = 1.0 + ext;
    c.act_scale[i] = s;
}

// ---------------------------------------------------------------- 結合（出力面の先のブロックとつなぐ）

/// 頂点の並べ替えと回転（くっつけるときに other のボクセルを c の格子に合わせる）
pub type XForm = HashMap<usize, crate::core::construct::edit::Reorient>;

/// other のセルを c の格子に対応させる：(cell_map, xform)。各ボクセルが c の格子に（90°単位の回転も含めて）揃っていれば
/// xform に頂点の並べ替えを入れて格子に合わせる。揃っていなければ離れたセル番号に置き、結合は頂点どうしで行う
pub fn act_merge_map(c: &Construct, other: &Construct) -> (HashMap<Cell, Cell>, XForm) {
    let (rm, t) = c.rigid_fit(None);
    let csize = c.size;
    let osize = other.size;
    let on = other.n();
    let cen: Vec<V3> = (0..on).map(|k| vox_center(other, k)).collect();
    // local = (cen - t) @ R / size - 0.5
    let local: Vec<V3> = cen.iter().map(|p| { let l = v3::vm(v3::sub(*p, t), &rm); [l[0] / csize - 0.5, l[1] / csize - 0.5, l[2] / csize - 0.5] }).collect();
    let rnd: Vec<V3> = local.iter().map(|l| [l[0].round_ties_even(), l[1].round_ties_even(), l[2].round_ties_even()]).collect();
    let dmax = local.iter().zip(&rnd).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0f64, f64::max);
    if (osize - csize).abs() < 1e-6 && dmax < 0.2 {
        let mut mm = vec![[[0.0; 3]; 3]; on];
        for q in 0..on {
            let fr = vox_frame(other, q);
            for i in 0..3 {
                for k in 0..3 {
                    // M[n,i,k] = Σ_j R[j,i] F[n,k,j]
                    mm[q][i][k] = (0..3).map(|j| rm[j][i] * fr[k][j]).sum();
                }
            }
        }
        let mr: Vec<M3> = mm.iter().map(|m| m.map(|r| r.map(|x| x.round_ties_even()))).collect();
        let dm = mm.iter().zip(&mr).flat_map(|(a, b)| (0..9).map(move |k| (a[k / 3][k % 3] - b[k / 3][k % 3]).abs())).fold(0.0f64, f64::max);
        if dm < 0.25 && mr.iter().all(|m| (v3::det(m) - 1.0).abs() < 1e-6) {
            let mut mp: HashMap<Cell, Cell> = HashMap::new();
            let mut vals = HashSet::new();
            let mut clash = false;
            for (cell, r) in other.cells.iter().zip(&rnd) {
                let v = [r[0] as i64, r[1] as i64, r[2] as i64];
                vals.insert(v);
                if c.index.contains_key(&v) {
                    clash = true;
                }
                mp.insert(*cell, v);
            }
            if vals.len() == mp.len() && !clash {
                let ok = other.links.iter().all(|l| {
                    let (a, b) = (mp[&l.0], mp[&l.1]);
                    DIRS.contains(&[b[0] - a[0], b[1] - a[1], b[2] - a[2]])
                });
                if ok {
                    let mut xf: XForm = HashMap::new();
                    let mut broke = false;
                    let eye = v3::eye();
                    for k in 0..on {
                        if (0..9).all(|q| (mr[k][q / 3][q % 3] - eye[q / 3][q % 3]).abs() <= 1e-8 + 1e-5 * eye[q / 3][q % 3].abs()) {
                            continue;
                        }
                        let p = &other.pos[8 * k..8 * k + 8];
                        let m = cen[k];
                        let mut perm = [0usize; 8];
                        for (q, x) in p.iter().enumerate() {
                            let l = v3::vm(v3::sub(*x, m), &rm);
                            perm[q] = (l[0] > 0.0) as usize + 2 * (l[1] > 0.0) as usize + 4 * (l[2] > 0.0) as usize;
                        }
                        let ps: HashSet<usize> = perm.iter().copied().collect();
                        if ps.len() != 8 {
                            broke = true;
                            break;
                        }
                        xf.insert(k, crate::core::construct::edit::Reorient { perm, m: mr[k] });
                    }
                    if !broke {
                        return (mp, xf);
                    }
                }
            }
        }
    }
    let span = |cs: &[Cell], a: usize, hi: bool| -> i64 {
        let it = cs.iter().map(|x| x[a]);
        if hi { it.max().unwrap_or(0) } else { it.min().unwrap_or(0) }
    };
    let off: Vec<i64> = (0..3).map(|a| span(&c.cells, a, true) - span(&other.cells, a, false) + 1000).collect();
    let mp = other.cells.iter().map(|o| (*o, [o[0] + off[0], o[1] + off[1], o[2] + off[2]])).collect();
    (mp, HashMap::new())
}

/// 出力面の先にあるブロックと結合する。メッセージを返す
pub fn act_cmd_attach(world: &mut World, cid: &str, i: usize) -> String {
    let Some(c) = world.constructs.get(cid) else { return String::new() };
    if is_attached(c, i) {
        return "既に結合しています".into();
    }
    let (ctr, n, _) = face_info(c, i);
    let size = c.size;
    let want = v3::madd(ctr, n, size * 0.5);
    let mut best: Option<(f64, String, usize)> = None;
    for (oid, other) in &world.constructs {
        if other.n() == 0 {
            continue;
        }
        let mut dist: Vec<f64> = (0..other.n()).map(|k| v3::dist(vox_center(other, k), want)).collect();
        if oid == cid {
            dist[i] = f64::INFINITY;
        }
        let mut k = 0;
        for q in 1..dist.len() {
            if dist[q] < dist[k] {
                k = q;
            }
        }
        let lim = size.max(other.size) * 0.75;
        if dist[k] < lim && best.as_ref().map_or(true, |b| dist[k] < b.0) {
            best = Some((dist[k], oid.clone(), k));
        }
    }
    let Some((_, oid, k)) = best else { return "出力面の先に結合できるブロックがありません".into() };
    let target = if oid != cid {
        let other = &world.constructs[&oid];
        let (cell_map, xform) = act_merge_map(&world.constructs[cid], other);
        let t = cell_map[&other.cells[k]];
        if let Err(e) = world.merge_constructs(cid, &oid, &cell_map, Some(&xform)) {
            return e;
        }
        t
    } else {
        world.constructs[cid].cells[k]
    };
    let Some(c) = world.constructs.get_mut(cid) else { return String::new() };
    let Some(&j) = c.index.get(&target) else { return "出力面の先に結合できるブロックがありません".into() };
    let out = output_cell(c, i);
    let d = c.devs[i].as_ref().map_or(0, |d| d.dir) % 6;
    let pairs = joint_pairs(d);
    let ci = c.cells[i];
    let adj = target == out;
    if adj {
        // 格子の隣どうし → 通常の結合（回転・押し出しも使える）
        c.links.insert(link_key(ci, out));
    } else {
        // 格子がずれている → 近い頂点どうしを結ぶ
        let mut lst: Vec<(usize, usize, f64)> = vec![];
        let mut used = HashSet::new();
        for (ca, _) in pairs {
            let dd: Vec<f64> = (0..8).map(|q| v3::dist(c.pos[8 * j + q], c.pos[8 * i + ca])).collect();
            let mut order: Vec<usize> = (0..8).collect();
            order.sort_by(|a, b| dd[*a].partial_cmp(&dd[*b]).unwrap_or(std::cmp::Ordering::Equal));
            for cb in order {
                if used.insert(cb) {
                    lst.push((ca, cb, if dd[cb] > 0.15 * size { dd[cb] } else { 0.0 }));
                    break;
                }
            }
        }
        let key = link_key(ci, target);
        if key.0 != ci {
            lst = lst.into_iter().map(|(a, b, r)| (b, a, r)).collect();
        }
        c.extras.insert(key, lst);
    }
    c.rebuild();
    if adj {
        act_sync_angle(c, i);
    }
    c.wake(true);
    format!("結合しました{}", if adj { "" } else { "（格子がずれているため回転・押し出しは伝わりません）" })
}

/// 足りない項目を既定値で埋める（形は devstate の表）
pub fn act_init_state(st: &mut Dict, params: &Val) {
    crate::core::devstate::fill("actuator", params, st)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(def: &str, dir: usize, st: Val) -> Device {
        Device { def: def.into(), dir, name: def.into(), state: st.as_object().cloned().unwrap_or_default() }
    }

    #[test]
    fn hinge_sides_and_pairs() {
        assert_eq!(hinge_sides(2), vec![0, 1, 4, 5]);
        assert_eq!(default_hinge_side(2), 5);
        assert_eq!(default_hinge_side(0), 3);
        for d in 0..6 {
            for s in hinge_sides(d) {
                assert!(hinge_pair(d, s).is_some(), "{d} {s}");
            }
        }
        let h = dev("hinge", 2, serde_json::json!({"hinge": 0}));
        assert_eq!(hinge_side(&h), 0);
        let h2 = dev("hinge", 2, serde_json::json!({"hinge": 3}));
        assert_eq!(hinge_side(&h2), 5, "軸と同じ向きは使えない");
        assert!(act_mode_name(Some(&h)).starts_with("ヒンジ"));
        assert_eq!(motion(Some(&h), None), "hinge");
        assert_eq!(motion(Some(&dev("actuator", 0, Val::Null)), None), "rotor");
        assert_eq!(motion(None, None), "both");
    }

    #[test]
    fn side_toward_look() {
        let f = v3::eye();
        assert_eq!(act_side_toward(&f, 2, [0.0, 0.0, -1.0]), 5);
        assert_eq!(act_side_toward(&f, 2, [1.0, 0.0, 0.1]), 0);
    }

    #[test]
    fn preset_text() {
        let st = serde_json::json!({"preset": {"action": "extend", "amount": 1, "speed": 0.5}});
        assert_eq!(act_preset_text(st.as_object().unwrap(), false), "押し出し 1.00ブロック / 0.50ブロック/秒");
        assert_eq!(act_preset_text(&Dict::new(), false), "回転 +90° / 90°/秒");
        assert_eq!(act_preset_text(&Dict::new(), true), "+90° と 0° を行き来 / 90°/秒");
        assert!(act_busy(serde_json::json!({"angle_target": 5.0}).as_object().unwrap()));
        assert_eq!(act_torque(&Dict::new()), f64::INFINITY);
        assert_eq!(act_torque(serde_json::json!({"torque": 0}).as_object().unwrap()), 0.0);
    }
}
