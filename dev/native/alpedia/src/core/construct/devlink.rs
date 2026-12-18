//! 構築物から使う、機器・定義の小さな読み取り（担当：構築物）。
//!
//! 機器の担当（`crate::core::actuator`・`devstate`・`registry`）に同じ働きの物ができたら、そちらを呼ぶように直す。
//! ここにあるのは、構築物の計算（形・関節・保存）に要る分だけの写し。
//! - 要る：`actuator::act_torque` / `act_busy` / `act_hinge_of` / `is_hinge_dev` / `hinge_side` / `hinge_pair`
//! - 要る：`devstate::normalize`（置いた機器の状態を表のとおりにそろえる）・`devstate::to_saved`（保存する項目だけ）
//! - 要る：`Registry::material`（無い素材は rock）

use super::{joint_pairs, Device, DIRS};
use crate::core::registry::{MaterialDef, Registry};
use crate::util::val::{as_f64, as_i64};
use crate::util::{Dict, Val, ValExt};

/// 素材の物理の値（無ければ rock、それも無ければ定義の既定値）
pub fn mat_of(reg: &Registry, id: &str) -> MaterialDef {
    if let Some(m) = reg.mats.get(id).or_else(|| reg.mats.get("rock")) {
        return m.clone();
    }
    // 要る：Registry の既定値。定義が読めないときは registry の既定値（DEFAULTS）と同じ値
    MaterialDef {
        stiffness: 0.8,
        joint_stiffness: 0.8,
        break_distance: 0.05,
        yield_strain: 0.1,
        plasticity: 0.0,
        density: 1000.0,
        damping: 0.02,
        friction: 0.6,
        rebond: false,
        rebond_distance: 0.2,
    }
}

/// 素材の定義（無ければ rock）
pub fn mat_def<'a>(reg: &'a Registry, id: &str) -> Option<&'a Val> {
    reg.get("materials", id).filter(|v| crate::util::val::truthy(v)).or_else(|| reg.get("materials", "rock"))
}

/// 機器の定義の type（無ければ None）
pub fn dev_kind<'a>(reg: &'a Registry, d: &Device) -> Option<&'a str> {
    reg.get("devices", &d.def).and_then(|x| x.get("type")).and_then(|t| t.as_str())
}

/// 状態の数（無い・数でなければ既定値）
pub fn st_f(st: &Dict, k: &str, d: f64) -> f64 {
    st.get(k).and_then(as_f64).unwrap_or(d)
}

/// トルクの上限（N·m。負・無しは上限なし = inf。A-52）
pub fn act_torque(st: &Dict) -> f64 {
    let t = st_f(st, "torque", -1.0);
    if t < 0.0 || !t.is_finite() {
        f64::INFINITY
    } else {
        t
    }
}

/// アクチュエーターが目標へ動いている途中か
pub fn act_busy(st: &Dict) -> bool {
    (st_f(st, "ext_target", 0.0) - st_f(st, "ext", 0.0)).abs() > 1e-4 || (st_f(st, "angle_target", 0.0) - st_f(st, "angle", 0.0)).abs() > 1e-3
}

/// ヒンジか（def が hinge、または定義の params.hinge）
pub fn is_hinge_dev(reg: &Registry, d: &Device) -> bool {
    if d.def == "hinge" {
        return true;
    }
    reg.get("devices", &d.def).and_then(|x| x.get("params")).map_or(false, |p| p.b("hinge", false))
}

fn hinge_sides(d: usize) -> Vec<usize> {
    (0..6).filter(|k| k / 2 != d / 2).collect()
}

fn default_hinge_side(d: usize) -> usize {
    if d / 2 == 1 {
        5
    } else {
        3
    }
}

/// 出力面の 4 隅のうち、辺 side の側にある 2 つの番号
pub fn hinge_pair(d: usize, side: usize) -> Option<(usize, usize)> {
    let ax = side / 2;
    let want = if side % 2 == 0 { 1 } else { 0 };
    let jp = joint_pairs(d);
    let ks: Vec<usize> = (0..4).filter(|&k| (jp[k].0 >> ax) & 1 == want).collect();
    if ks.len() == 2 {
        Some((ks[0], ks[1]))
    } else {
        None
    }
}

/// ヒンジの曲がる側（置いたときに決めた側、無ければ既定）
pub fn hinge_side(d: &Device) -> usize {
    let du = d.dir % 6;
    let h = d.state.get("hinge").and_then(as_i64).unwrap_or(-1);
    if h >= 0 && hinge_sides(du).contains(&(h as usize)) {
        return h as usize;
    }
    default_hinge_side(du)
}

/// ヒンジなら軸になる辺（出力面の 4 隅のうち 2 つ）。回転なら None
pub fn act_hinge_of(reg: &Registry, d: &Device) -> Option<(usize, usize)> {
    if !is_hinge_dev(reg, d) {
        return None;
    }
    hinge_pair(d.dir % 6, hinge_side(d))
}

/// 機器の出力のセル（ボクセルのセル + 向き）
pub fn output_cell(cell: super::Cell, d: &Device) -> super::Cell {
    let du = DIRS[d.dir % 6];
    [cell[0] + du[0], cell[1] + du[1], cell[2] + du[2]]
}

/// 置く機器の情報を決まった形にする。名前が無ければ定義の名前、それも無ければ def。
/// 要る：devstate::normalize（状態を表のとおりにそろえる）。今は渡された状態をそのまま使う
pub fn init_device(reg: &Registry, def: &str, dir: Option<i64>, name: Option<&str>, state: Option<&Dict>) -> Device {
    let dd = reg.get("devices", def);
    let nm = match name.filter(|s| !s.is_empty()) {
        Some(n) => n.to_string(),
        None => dd.and_then(|x| x.get("name")).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).unwrap_or(def).to_string(),
    };
    Device { def: def.to_string(), dir: dir.unwrap_or(2).rem_euclid(6) as usize, name: nm, state: state.cloned().unwrap_or_default() }
}

/// 保存する形の機器（計算中だけの `_` で始まる項目は除く）。要る：devstate::to_saved
pub fn clean_dev(d: &Device) -> Val {
    let st: Dict = d.state.iter().filter(|(k, _)| !k.starts_with('_')).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut o = Dict::new();
    o.insert("def".into(), Val::from(d.def.clone()));
    o.insert("dir".into(), Val::from(d.dir as i64));
    o.insert("name".into(), Val::from(d.name.clone()));
    o.insert("state".into(), Val::Object(st));
    Val::Object(o)
}
