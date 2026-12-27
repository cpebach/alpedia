//! 大都市圏：計画（plan）を作り、近くの建物・線路・駅をブロックで置き、電車を時刻表どおりに走らせる。
//!
//! - 建物（NEAR_B）・線路の区間と駅（NEAR_T）：プレイヤーが近づいたら少しずつ置き（固定）、離れたら片付ける。
//!   手を加えた物は残し、壊されて無くなった物は作り直さない（settings["megalopolis"] に保存）。
//! - 線路：各線は複線。2 本ともレールの機能（core::rail）の線路の形として持つ。
//! - 電車：路線を各駅に止まりながら往復する（trains の Timeline）。プレイヤーの近く（NEAR_C）では車輪で走る 1 つの構築物にする（A-55）。
//! - フェリー：どの港からも、別の島の港へ時刻表どおりに行き来する（乗れる。X-68）。長い航路は何隻かで走らせる。
//! - 船と長距離列車には個室・売店・展望デッキがある（X-69）。

use std::collections::{HashMap, HashSet};

use serde_json::json;

use crate::core::buildkit::{self, Vox};
use crate::core::construct::Construct;
use crate::core::hooks::{Addon, MapPlace, MapRoute};
use crate::core::rail::{RailAddon, Track};
use crate::core::world::World;
use crate::script::runner::{display_payload, Face};
use crate::util::v3::{self, M3, V3};
use crate::util::Val;

use crate::land::region::{self, chronicle};
use crate::land::city::citylife;
use super::build;
use super::district;
use super::np;
use super::pave;
use super::plan::{self as P, Plan, Seed, Site, Town};
use super::trains::{self, Timeline};
use super::transit;
use super::{depot, yard};

pub const NEAR_B: f64 = 320.0;
pub const FAR_B: f64 = 450.0;
/// 低い建物（高さ m 未満）と、その距離。そこから高いほど遠くまで置く（中層のビルは数が多い）
pub const LOW: f64 = 10.0;
pub const NEAR_L: f64 = 240.0;
/// まとめた戸建て・町家と城壁は数が多いので、近くだけ
pub const NEAR_H: f64 = 200.0;
pub const NEAR_T: f64 = 520.0;
pub const FAR_T: f64 = 680.0;
pub const NEAR_C: f64 = 450.0;
/// 線路の区間がある所（NEAR_T）から、編成の長さの半分と少しを引いた所まで。これより遠くまで残すと、先頭がレールの端を越えて外れる（X-101）
pub const FAR_C: f64 = NEAR_T - 35.0;
pub const TRAIN_KP: f64 = 0.3;
pub const TRAIN_CORR: f64 = 4.0;
pub const TRAIN_STOP_TOL: f64 = 0.5;
pub const TRAIN_LOST_M: f64 = 60.0;
pub const LOST_SEC: f64 = 5.0;
/// 終点を出た電車が分岐器を通り過ぎるまで、分岐器を出発の線に向けておく距離（m）
pub const SWITCH_CLEAR: f64 = 240.0;
pub const CHECK: f64 = 1.0;
pub const CHECK_BUSY: f64 = 0.15;
pub const PER_CHECK: usize = 4;
pub const VOX_BUDGET: i64 = 4500;
pub const VMAX: f64 = 33.0;
pub const ACC: f64 = 0.7;
pub const DWELL: f64 = 25.0;
pub const CARS: i64 = 3;
pub const STOP: f64 = district::STOP;
pub const NEAR_P: f64 = 700.0;
pub const FAR_P: f64 = 900.0;
pub const NEAR_F: f64 = 1500.0;
pub const FAR_F: f64 = 1800.0;
pub const FERRY_VMAX: f64 = 14.0;
pub const FERRY_ACC: f64 = 0.25;
pub const FERRY_DWELL: f64 = 45.0;
/// 船の間隔の目安（秒）と、1 つの航路の船の数の上限
pub const FERRY_EVERY: f64 = 600.0;
pub const FERRY_MAX: i64 = 6;
/// 出てから、右へ寄り終わるまでの長さ（m）
const LANE_IN: f64 = 250.0;
/// 売店の品物と、もとの値段（citylife::BASE）に掛ける倍率
pub const KIOSK_ITEMS: [&str; 5] = ["fuel", "water", "iron", "parts", "electronics"];
pub const KIOSK_MARKUP: f64 = 1.5;
/// 売店で買える、乗り物の中の人までの距離（m）
const KIOSK_REACH: f64 = 6.0;
/// 電車が踏切にかかる何秒前に遮断機を下ろすか・通ってから何秒で上げるか
pub const GATE_BEFORE: f64 = 16.0;
pub const GATE_AFTER: f64 = 2.0;
pub const FERRY_STOP: f64 = 1.0;
/// 桟橋の先から、着いている船の真ん中まで（m）
pub const SHIP_STOP: f64 = FERRY_STOP + build::FERRY_LEN / 2.0;

/// 距離 ln を走る (加速の時間, 全部の時間, いちばん速いときの速さ)
fn run_of(ln: f64, vmax: f64, acc: f64) -> (f64, f64, f64) {
    let d_acc = vmax * vmax / (2.0 * acc);
    if ln < 2.0 * d_acc {
        let ta = (ln / acc).sqrt();
        (ta, 2.0 * ta, acc * ta)
    } else {
        let ta = vmax / acc;
        (ta, 2.0 * ta + (ln - 2.0 * d_acc) / vmax, vmax)
    }
}

/// schedule の物が次に着く・出るまでの秒 (着くまで。止まっている間は 0, 出るまで)。end：終わりの端なら true
#[allow(clippy::too_many_arguments)]
pub fn next_call(length: f64, t: f64, phase: f64, vmax: f64, acc: f64, dwell: f64, stop: f64, end: bool) -> (f64, f64) {
    let t_run = run_of((length - stop).max(stop + 1.0) - stop, vmax, acc).1;
    let period = 2.0 * (t_run + dwell);
    let tt = (t + phase * period - if end { dwell + t_run } else { 0.0 }).rem_euclid(period);
    if tt < dwell { (0.0, dwell - tt) } else { (period - tt, period - tt + dwell) }
}

/// 線路の長さ length の端と端（stop）の間を行き来する物の (真ん中の s, 速さ)
pub fn schedule(length: f64, t: f64, phase: f64, vmax: f64, acc: f64, dwell: f64, stop: f64) -> (f64, f64) {
    let (sa, sb) = (stop, (length - stop).max(stop + 1.0));
    let ln = sb - sa;
    let (t_acc, t_run, vpk) = run_of(ln, vmax, acc);
    let run = |tt: f64| -> (f64, f64) {
        if tt < t_acc {
            (0.5 * acc * tt * tt, acc * tt)
        } else if tt > t_run - t_acc {
            let r = t_run - tt;
            (ln - 0.5 * acc * r * r, acc * r)
        } else {
            (0.5 * acc * t_acc * t_acc + vpk * (tt - t_acc), vpk)
        }
    };
    let period = 2.0 * (t_run + dwell);
    let mut tt = (t + phase * period).rem_euclid(period);
    if tt < dwell {
        return (sa, 0.0);
    }
    tt -= dwell;
    if tt < t_run {
        let (d, v) = run(tt);
        return (sa + d, v);
    }
    tt -= t_run;
    if tt < dwell {
        return (sb, 0.0);
    }
    tt -= dwell;
    let (d, v) = run(tt.min(t_run));
    (sb - d, -v)
}

/// 売店の看板
fn kiosk_sign(d: &mut crate::core::construct::Device, width: f64) {
    if let Ok(Some(p)) = display_payload(d.dir, Some("売店\nE で買い物"), Face::Default, Some(width), Some(vec![1.0, 1.0, 1.0]), Some(vec![0.6, 0.12, 0.1])) {
        d.state.insert("display".into(), p);
    }
}

/// 置く物の種類
#[derive(Clone, Debug)]
pub enum ObjKind {
    /// 建物（plan.buildings の番号）
    Building(usize),
    /// 線路の区間
    Segment { line: usize, i: usize, pier: f64, seg: &'static str, portal: (bool, bool), shelf: Option<(i64, f64, f64)>, lay: build::Lay, fill: Vec<(i64, i64)> },
    /// 駅
    Station { p: V3, u: V3, t: V3, line: usize, si: usize, shape: build::StationShape },
    /// 終点の分岐器（A-57）：路線・端（0 始まり・1 終わり）・区間
    Switch { line: usize, end: usize, i: usize },
    /// 駅の階段
    Stair { base: V3, u: V3, out: V3, run: f64, legs: Vec<(i64, i64)>, name: String },
    /// 港の桟橋（plan.ports の番号）
    Port(usize),
    /// 街道の橋（plan.roads の番号・橋の番号・区切りの番号）
    RoadBridge { road: usize, br: usize, i: usize },
    /// 踏切の坂（plan.roads の番号・踏切の番号・坂の番号・区切りの番号）
    Ramp { road: usize, x: usize, k: usize, i: usize },
    /// 踏切の遮断機
    Gate { road: usize, x: usize, k: usize },
    /// 地下街の 5×5 区画・地上への階段（plan.malls の番号）
    Hall { m: usize, k: (usize, usize) },
    Shaft { m: usize, k: usize },
    /// 車両基地の待避線の区切り（plan.yards の番号。端の点は世界。X-100）
    Yard { y: usize, p0: V3, p1: V3, u: V3, c: yard::Piece },
    /// 車両基地の敷地の建物（セル (0, 0, 0) の隅（世界）・軸・セルの大きさ）
    Depot { y: usize, at: V3, x: V3, u: V3, z: V3, kind: depot::Kind, s: f64 },
}

#[derive(Clone, Debug)]
pub struct Obj {
    pub id: String,
    pub kind: ObjKind,
    pub near: f64,
    pub far: f64,
    /// 世界の点
    pub p: V3,
    pub skip: bool,
}

/// 路線ごとの (線路 0, 線路 1, 時刻表, 真ん中の長さ)
pub struct RouteTracks {
    pub tr0: Track,
    pub tr1: Track,
    /// 1 本目の編成の時刻表（どの編成のかは MegaSystem::state）
    pub tl: Timeline,
    pub len: f64,
    /// 車両基地の待避線
    pub yards: Vec<YardTrack>,
}

/// 車両基地の待避線：線路と、線路の始まり・終わりの、本線に沿った長さ（X-100）
pub struct YardTrack {
    /// plan.yards の番号
    pub no: usize,
    pub tr: Track,
    pub s: (f64, f64),
}

/// 車両ごとの (向き R, 点（世界）, 速度（世界）)
pub type Pose = (M3, V3, V3);

#[derive(Default)]
pub struct MegaSystem {
    pub planet: Option<usize>,
    pub plan: Option<Plan>,
    pub seed: Option<Seed>,
    pub objs: Vec<Obj>,
    pub by_id: HashMap<String, usize>,
    /// ID → 作ったときの版（None：次の確認で覚える）
    pub made: HashMap<String, Option<u64>>,
    pub kept: HashSet<String>,
    pub gone: HashSet<String>,
    /// 編成の構築物の ID → 編成の番号
    pub cars: HashMap<String, usize>,
    lost: HashMap<String, f64>,
    /// 編成：(路線の番号, 時刻のずれ)
    pub trains: Vec<(usize, f64)>,
    /// 編成ごとの時刻表（昼は走り、夜は車両基地か終点の駅で休む。X-100）
    pub tls: Vec<Timeline>,
    /// 今 rail に足してある待避線（plan.yards の番号）
    yard_rails: HashSet<usize>,
    pub route_tracks: Vec<RouteTracks>,
    dt_disp: f64,
    swt: f64,
    /// (航路の番号, 線路)
    pub ferries: Vec<(usize, Track)>,
    /// 船：(ferries の番号, 時刻のずれ（1 往復を 1 として）, その航路の何隻目か)
    pub ships: Vec<(usize, f64, i64)>,
    pub boats: HashMap<String, usize>,
    ft: f64,
    /// 置いた建物の組が変わったら増える（画面側の遠景を作り直す）
    pub version: u64,
    last: Option<f64>,
    busy: bool,
    ct: f64,
    inside: HashMap<usize, Option<String>>,
    mt: f64,
    dist_done: bool,
    dt: f64,
    pub at_node: HashMap<String, Vec<usize>>,
    pub sites: HashMap<String, usize>,
    map_places: Option<Vec<MapPlace>>,
    map_routes: Option<Vec<MapRoute>>,
}

/// 建物をブロックで置く距離（m）。低い物（城壁・社・碑・平屋）は遠くからは見えないので、近くだけ
pub fn near_b(b: &P::Building) -> f64 {
    if !b.houses.is_empty() || b.style == "wall" { NEAR_H } else if b.h < LOW { NEAR_L } else { (NEAR_L + (b.h - LOW) * 2.7).min(NEAR_B + b.h * 0.3) }
}

fn pc_of(world: &World, pi: usize) -> V3 {
    world.planets[pi].center
}

/// 線路の s m の所の車両の姿勢（速さ v）。前後の車軸が線路に乗るように置く
/// （真ん中の点と接線で置くと、急なカーブや坂の変わり目で車輪が初めから線路の外に出る）
fn axle_pose(tr: &Track, pc: V3, s: f64, v: f64) -> Pose {
    let (_, _, up) = tr.at(s);
    let (a, b) = (tr.at(s - build::AXLE_HALF).0, tr.at(s + build::AXLE_HALF).0);
    let f = v3::unit(v3::sub(b, a));
    let r = v3::unit(v3::cross(up, f));
    (build::cols(r, v3::cross(f, r), f), v3::add(pc, v3::scl(v3::add(a, b), 0.5)), v3::scl(f, v))
}

impl MegaSystem {
    pub fn new() -> MegaSystem {
        MegaSystem { dt: 1.0 / 60.0, ..Default::default() }
    }

    pub fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref()
    }

    fn site(&self, id: &str) -> Option<&Site> {
        let k = *self.sites.get(id)?;
        self.plan.as_ref().map(|p| &p.sites[k])
    }

    fn objects(&mut self, world: &World) {
        let pi = self.planet.unwrap();
        let pl = &world.planets[pi];
        let pc = pl.center;
        let plan = self.plan.as_ref().unwrap();
        let mut objs = vec![];
        for (k, b) in plan.buildings.iter().enumerate() {
            let p = v3::add(pc, v3::scl(b.dir, b.g + b.h / 2.0));
            objs.push(Obj { id: b.id.clone(), kind: ObjKind::Building(k), near: near_b(b), far: near_b(b) + FAR_B - NEAR_B, p, skip: false });
        }
        for (li, ln) in plan.lines.iter().enumerate() {
            let (pm, u, g) = (&ln.p, &ln.u, &ln.ground);
            let sl = np::cumlen(pm);
            // 踏切の板の範囲（線路の始まりからの長さ）
            let plates: Vec<(f64, f64)> = plan.roads.iter().flat_map(|r| r.cross.iter()).filter(|c| c.line == li).map(|c| (c.s - c.fill, c.s + c.fill)).collect();
            let ks = &ln.kinds;
            let lay_of = |i: usize| -> build::Lay {
                if ln.single {
                    return build::Lay::Single;
                }
                match ln.sw {
                    [Some(a), _] if i == a || i == a + 1 => build::Lay::Empty,
                    [_, Some(b)] if i == b || i == b + 1 => build::Lay::Empty,
                    [Some(a), _] if i < a => build::Lay::Center,
                    [_, Some(b)] if i > b + 1 => build::Lay::Center,
                    _ => build::Lay::Double,
                }
            };
            for (end, sw) in ln.sw.iter().enumerate() {
                if let Some(i) = *sw {
                    objs.push(Obj { id: format!("msw-{}-{end}", ln.id), kind: ObjKind::Switch { line: li, end, i }, near: NEAR_T, far: FAR_T,
                                    p: v3::add(pc, pm[i]), skip: false });
                }
            }
            for i in 0..pm.len() - 1 {
                let k = ks.get(i).copied().unwrap_or(transit::GROUND);
                if k == transit::SHARED {
                    continue;
                }
                let pier = if k != transit::CUT && k != transit::TUNNEL { v3::norm(pm[i]) - g[i] - build::RAIL_TOP } else { 0.0 };
                let portal = (k == transit::TUNNEL && (i == 0 || ks[i - 1] != transit::TUNNEL),
                              k == transit::TUNNEL && (i == ks.len() - 1 || ks[i + 1] != transit::TUNNEL));
                let mut shelf = None;
                let lay = lay_of(i);
                if k == transit::SHELF && i < ln.side.len() {
                    let gs = ln.side[i];
                    let rr = v3::norm(pm[i]);
                    let down = if gs[0] < gs[1] { 1 } else { -1 };
                    let f_ = (lay.width() as f64 * build::SEG_S / 2.0) / transit::BENCH_SIDE;
                    let drop = (rr - gs[0].min(gs[1])) * f_ - build::RAIL_TOP;
                    let wall = (gs[0].max(gs[1]) - rr) * f_ + build::RAIL_TOP;
                    shelf = Some((down, drop, wall));
                }
                let fill = plates.iter().filter(|f| f.0 < sl[i + 1] && f.1 > sl[i])
                    .map(|f| (((f.0 - sl[i]) / build::SEG_S).round() as i64, ((f.1 - sl[i]) / build::SEG_S).round() as i64)).collect();
                objs.push(Obj { id: format!("ms-{}-{i}", ln.id), kind: ObjKind::Segment { line: li, i, pier, seg: k, portal, shelf, lay, fill },
                                near: NEAR_T, far: FAR_T, p: v3::add(pc, pm[i]), skip: false });
            }
            let s = np::cumlen(pm);
            for (si, st) in ln.stations.iter().enumerate() {
                if st.alias {
                    continue;
                }
                let (p, t, uu, r) = transit::frame_at(pm, u, &s, st.s);
                let big = self.sites.get(&st.node).map_or(false, |&k| matches!(plan.sites[k].kind, "tokyo" | "newyork"));
                let (len, near) = transit::station_shape(ln, si);
                let shape = build::StationShape { enclosed: big, near, len, ledge: st.ledge };
                objs.push(Obj { id: format!("mst-{}-{si}", ln.id), kind: ObjKind::Station { p, u: uu, t, line: li, si, shape }, near: NEAR_T, far: FAR_T,
                                p: v3::add(pc, p), skip: false });
                for (side, run, legs) in &st.down {
                    let base = v3::add(v3::add(p, v3::scl(r, side * (transit::STAIR_X + run))), v3::scl(uu, 1.0 - transit::STAIR_RISE * run));
                    objs.push(Obj {
                        id: format!("mus-{}-{si}-d{}", ln.id, if *side > 0.0 { "r" } else { "l" }),
                        kind: ObjKind::Stair { base, u: uu, out: v3::scl(r, -side), run: *run, legs: legs.clone(), name: st.name.clone() },
                        near: NEAR_T, far: FAR_T, p: v3::add(pc, base), skip: false,
                    });
                }
            }
        }
        for (yi, y) in plan.yards.iter().enumerate() {
            let ln = &plan.lines[y.line];
            let q = y.path(ln);
            let t = np::gradient3(&q.p);
            // 車庫の外側の縁までの地面の低さ
            let drop: Vec<f64> = [-2.0, 0.0, 2.0, 5.0].iter().fold(vec![0.0; q.p.len()], |a, x| {
                let d: Vec<V3> = (0..q.p.len()).map(|i| v3::unit(v3::madd(q.p[i], v3::unit(v3::cross(q.u[i], v3::unit(t[i]))), y.side * x))).collect();
                let g = P::ground(pl, &d).0;
                (0..a.len()).map(|i| f64::max(a[i], v3::norm(q.p[i]) - build::RAIL_TOP - g[i])).collect()
            });
            let inside: Vec<usize> = (0..q.p.len() - 1).filter(|&i| y.shed(&q, i)).collect();
            for i in 0..q.p.len() - 1 {
                if q.w[i].max(q.w[i + 1]) < 0.4 {
                    continue; // まだ本線のレールの上
                }
                let (p0, p1) = (v3::add(pc, q.p[i]), v3::add(pc, q.p[i + 1]));
                let c = yard::Piece {
                    n: build::segment_place(p0, p1, q.u[i], build::SINGLE_W).2, w: (q.w[i], q.w[i + 1]), side: y.side, single: ln.single,
                    drop: drop[i].max(drop[i + 1]), shed: inside.contains(&i), end: (inside.first() == Some(&i), inside.last() == Some(&i)), sign: inside.get(inside.len() / 2) == Some(&i),
                };
                objs.push(Obj { id: format!("my-{}{i}", y.guide()), kind: ObjKind::Yard { y: yi, p0, p1, u: q.u[i], c }, near: NEAR_T, far: FAR_T, p: p0, skip: false });
            }
            // 敷地と建物（depot.rs）
            let (o, x, u, z) = y.lot(ln);
            let deep = |a: f64, b: f64| -> f64 {
                let q = v3::madd(v3::madd(v3::madd(o, x, a), z, b), u, depot::TOP);
                v3::norm(q) - P::ground1(pl, v3::unit(q)).0
            };
            for (k, part) in depot::parts(y.tier, &deep).into_iter().enumerate() {
                let (r, f) = depot::axes(part.yaw);
                let at = v3::add(pc, v3::madd(v3::madd(v3::madd(o, x, part.at[0]), u, part.at[1]), z, part.at[2]));
                let ax = |q: [f64; 2]| v3::madd(v3::scl(x, q[0]), z, q[1]);
                objs.push(Obj { id: format!("myb-{}{k}", y.guide()), kind: ObjKind::Depot { y: yi, at, x: ax(r), u, z: ax(f), kind: part.kind, s: part.s },
                                near: NEAR_T, far: FAR_T, p: at, skip: false });
            }
        }
        for (k, po) in plan.ports.iter().enumerate() {
            let (_, w) = P::ground1(pl, po.d);
            let p = v3::add(pc, v3::scl(po.d, w));
            objs.push(Obj { id: format!("mp-{}", po.id), kind: ObjKind::Port(k), near: NEAR_P, far: FAR_P, p, skip: false });
        }
        for (ri, rd) in plan.roads.iter().enumerate() {
            for (bi, b) in rd.bridges.iter().enumerate() {
                for i in 0..b.p.len() - 1 {
                    objs.push(Obj { id: format!("mrb-{}-{bi}-{i}", rd.id), kind: ObjKind::RoadBridge { road: ri, br: bi, i }, near: NEAR_T, far: FAR_T,
                                    p: v3::add(pc, b.p[i]), skip: false });
                }
            }
        }
        for (ri, rd) in plan.roads.iter().enumerate() {
            for (xi, c) in rd.cross.iter().enumerate() {
                let p = v3::add(pc, c.p);
                for (k, b) in c.ramps.iter().enumerate() {
                    for i in 0..b.p.len() - 1 {
                        objs.push(Obj { id: format!("mrx-{}-{xi}-{k}-{i}", rd.id), kind: ObjKind::Ramp { road: ri, x: xi, k, i }, near: NEAR_T, far: FAR_T, p, skip: false });
                    }
                }
                for k in 0..c.gates.len() {
                    objs.push(Obj { id: format!("mrg-{}-{xi}-{k}", rd.id), kind: ObjKind::Gate { road: ri, x: xi, k }, near: NEAR_T, far: FAR_T, p, skip: false });
                }
            }
        }
        for (mi, m) in plan.malls.iter().enumerate() {
            for k in m.clusters() {
                objs.push(Obj { id: format!("mum-{}-{}-{}", m.id, k.0, k.1), kind: ObjKind::Hall { m: mi, k }, near: NEAR_H, far: NEAR_H + FAR_B - NEAR_B,
                                p: v3::add(pc, m.center(k, pl.radius)), skip: false });
            }
            for (k, s) in m.shafts.iter().enumerate() {
                objs.push(Obj { id: format!("mum-{}-s{k}", m.id), kind: ObjKind::Shaft { m: mi, k }, near: NEAR_T, far: FAR_T, p: v3::add(pc, m.spot(s.cell, pl.radius).0), skip: false });
            }
        }
        self.by_id = objs.iter().enumerate().map(|(k, o)| (o.id.clone(), k)).collect();
        self.objs = objs;
    }

    fn players(world: &World) -> Vec<V3> {
        world.players.iter().map(|p| p.pos).collect()
    }

    fn ensure_districts(&mut self, world: &mut World) {
        if self.dist_done || self.plan.is_none() {
            return;
        }
        let Some(mut ca) = world.city_mut() else { return };
        if !ca.cities.enabled {
            return; // 街の読み込みがまだ（次のティックで）
        }
        self.dist_done = true;
        let pi = self.planet.unwrap();
        let plan = self.plan.as_ref().unwrap();
        let seed = self.seed.as_ref().unwrap();
        let mut n = 0;
        let mut made = vec![];
        for s in &plan.sites {
            if let Some(c) = district::build(&world.planets[pi], pi, s, plan, seed) {
                made.push(c);
            }
        }
        for c in made {
            ca.cities.add_city(c, &world.settings);
            n += 1;
        }
        log::info!(target: "megalopolis", "大都市圏：街の暮らし {n} か所");
    }

    // ------------------------------------------------------------------ 置く・片付ける
    fn stream(&mut self, world: &mut World) {
        let wait = if self.busy { CHECK_BUSY } else { CHECK };
        if self.last.map_or(false, |l| world.time - l < wait) {
            return;
        }
        self.last = Some(world.time);
        let pp = Self::players(world);
        if pp.is_empty() || self.objs.is_empty() {
            return;
        }
        let mut changed = false;
        let ids: Vec<(String, Option<u64>)> = self.made.iter().map(|(k, v)| (k.clone(), *v)).collect();
        for (cid, ver) in ids {
            match world.constructs.get(&cid) {
                None => {
                    self.gone.insert(cid.clone());
                    self.made.remove(&cid);
                    changed = true;
                }
                Some(c) => match ver {
                    None => {
                        self.made.insert(cid, Some(c.version));
                    }
                    Some(v) if v != c.version => {
                        self.kept.insert(cid.clone());
                        self.made.remove(&cid);
                    }
                    _ => {}
                },
            }
        }
        let dist: Vec<f64> = self.objs.iter().map(|o| pp.iter().map(|p| v3::dist(o.p, *p)).fold(f64::INFINITY, f64::min)).collect();
        // 遠くなった物を片付ける（手を加えていない物だけ）
        let ids: Vec<String> = self.made.keys().cloned().collect();
        for cid in ids {
            let Some(&i) = self.by_id.get(&cid) else { continue };
            let ver = self.made[&cid];
            if dist[i] > self.objs[i].far && world.constructs.get(&cid).map_or(false, |c| ver.map_or(true, |v| v == c.version)) {
                world.constructs.shift_remove(&cid);
                self.made.remove(&cid);
                changed = true;
            }
        }
        // 近い物から少しずつ置く
        let mut near: Vec<usize> = (0..self.objs.len()).filter(|&i| dist[i] < self.objs[i].near).collect();
        near.sort_by(|a, b| dist[*a].partial_cmp(&dist[*b]).unwrap_or(std::cmp::Ordering::Equal));
        let (mut left, mut budget, mut busy) = (PER_CHECK, VOX_BUDGET, false);
        for i in near {
            let cid = self.objs[i].id.clone();
            if world.constructs.contains_key(&cid) || self.gone.contains(&cid) || self.kept.contains(&cid) || self.objs[i].skip {
                continue;
            }
            if left == 0 || budget <= 0 {
                busy = true;
                break;
            }
            let Some(c) = self.make(world, i) else {
                self.objs[i].skip = true;
                continue;
            };
            budget -= c.cells.len() as i64;
            world.add_construct(c);
            self.made.insert(cid, None);
            left -= 1;
            changed = true;
        }
        self.busy = busy;
        if changed {
            self.version += 1;
        }
    }

    fn make(&self, world: &World, i: usize) -> Option<Construct> {
        let pi = self.planet?;
        let pl = &world.planets[pi];
        let pc = pl.center;
        let plan = self.plan.as_ref()?;
        let o = &self.objs[i];
        let reg = &world.registry;
        let mk = |v: &[Vox], org: V3, rot: &M3, s: f64, name: &str| buildkit::construct_from_voxels(reg, v, org, rot, s, name, Some(&o.id)).ok();
        match &o.kind {
            ObjKind::Building(k) => {
                let b = &plan.buildings[*k];
                let site = self.site(&b.site)?;
                let (v, org, rot, s, name) = build::realize(b, site, pl)?;
                mk(&v, org, &rot, s, &format!("{}の{}", site.name, name))
            }
            ObjKind::Segment { line, i, pier, seg, portal, shelf, lay, fill } => {
                let ln = &plan.lines[*line];
                let (p0, p1) = (v3::add(pc, ln.p[*i]), v3::add(pc, ln.p[*i + 1]));
                let (org, rot, n) = build::segment_place(p0, p1, ln.u[*i], lay.width());
                let mut v = build::segment(n, *pier, "rock", seg, *portal, *shelf, *lay);
                if !fill.is_empty() {
                    build::crossing_fill(&mut v, n, *lay, fill);
                }
                let v = buildkit::anchored(&v, 4);
                mk(&v, org, &rot, build::SEG_S, &format!("{}の線路", ln.name))
            }
            ObjKind::Station { p, u, t, line, si, shape } => {
                let (org, rot) = build::station_place(v3::add(pc, *p), *u, *t, shape.len);
                let v = buildkit::anchored(&build::station(*shape), 3);
                let name = format!("{}駅", plan.lines[*line].stations[*si].name);
                mk(&v, org, &rot, 1.0, &format!("{name}{}", if shape.enclosed { "ビル" } else { "" }))
            }
            ObjKind::Switch { line, end, i } => {
                let ln = &plan.lines[*line];
                let (a, b) = (v3::add(pc, ln.p[*i]), v3::add(pc, ln.p[*i + 2]));
                // かかと（ホームの側）から先（複線の側）へ
                let (heel, toe) = if *end == 0 { (a, b) } else { (b, a) };
                let (org, rot, n) = build::segment_place(heel, toe, ln.u[*i + 1], build::SEG_W);
                let ang = self.switch_angle(world, *line, *end, n);
                let v = build::switch(n, ang);
                // 振れるレールの底は地面より低い。地面との当たりを調べると、先が 40 cm 押し上げられて電車が外れる
                mk(&v, org, &rot, build::SEG_S, &format!("{}の分岐器", ln.name)).map(|mut c| { c.no_contact = true; c })
            }
            ObjKind::Stair { base, u, out, run, legs, name } => {
                let (org, rot) = build::stair_place(v3::add(pc, *base), *u, *out);
                let v = buildkit::anchored(&build::stair(*run, legs), 2);
                mk(&v, org, &rot, build::STAIR_S, &format!("{name}駅の階段"))
            }
            ObjKind::RoadBridge { road, br, i } => {
                let rd = &plan.roads[*road];
                let b = &rd.bridges[*br];
                let (org, rot, n) = build::road_bridge_place(v3::add(pc, b.p[*i]), v3::add(pc, b.p[*i + 1]), v3::unit(b.p[*i]), rd.half);
                let pier = if *i > 0 { b.drop[*i] } else { 0.0 };
                let v = buildkit::anchored(&build::road_bridge(n, rd.half, pier, rd.half < region::road::HALF.0, true), 3);
                mk(&v, org, &rot, build::SEG_S, if rd.id.starts_with('H') { "高速道路の高架" } else { "街道の橋" })
            }
            ObjKind::Ramp { road, x, k, i } => {
                let rd = &plan.roads[*road];
                let b = &rd.cross[*x].ramps[*k];
                let (org, rot, n) = build::road_bridge_place(v3::add(pc, b.p[*i]), v3::add(pc, b.p[*i + 1]), v3::unit(b.p[*i]), rd.half);
                let v = buildkit::anchored(&build::road_bridge(n, rd.half, b.drop[*i], false, b.drop[*i].max(b.drop[*i + 1]) > 1.5), 3);
                mk(&v, org, &rot, build::SEG_S, "踏切の坂")
            }
            ObjKind::Gate { road, x, k } => {
                let rd = &plan.roads[*road];
                let c = &rd.cross[*x];
                let (foot, across, depth) = c.gates[*k];
                let (org, rot) = build::gate_place(v3::add(pc, foot), v3::unit(foot), across);
                let v = build::gate(2.0 * rd.half + 1.0, depth, self.gate_closed(c, world.time));
                mk(&v, org, &rot, build::GATE_S, "踏切の遮断機")
            }
            ObjKind::Hall { m, k } => {
                let m = &plan.malls[*m];
                let (v, org, f) = super::under::hall(m, *k, pl.radius);
                mk(&v, v3::add(pc, org), &build::cols(f[0], f[1], f[2]), 1.0, &m.name)
            }
            ObjKind::Shaft { m, k } => {
                let m = &plan.malls[*m];
                let (v, org, f) = super::under::shaft(m, &m.shafts[*k], pl.radius);
                mk(&v, v3::add(pc, org), &build::cols(f[0], f[1], f[2]), 0.5, &format!("{}の{}番出口", m.name, k + 1))
            }
            ObjKind::Yard { y, p0, p1, u, c } => {
                let (org, rot, _) = build::segment_place(*p0, *p1, *u, build::SINGLE_W);
                mk(&buildkit::anchored(&yard::piece(*c), 4), org, &rot, build::SEG_S, &format!("{}の車両基地", plan.lines[plan.yards[*y].line].name))
            }
            ObjKind::Depot { y, at, x, u, z, kind, s } => {
                mk(&depot::voxels(kind), *at, &build::cols(*x, *u, *z), *s, &format!("{}の車両基地", plan.lines[plan.yards[*y].line].name))
            }
            ObjKind::Port(k) => {
                let po = &plan.ports[*k];
                let n = (transit::PIER_LEN / build::PORT_S) as i64;
                let dirs: Vec<V3> = (0..=n).step_by(6).map(|j| v3::unit(v3::add(v3::scl(po.d, pl.radius), v3::scl(po.out, j as f64 * build::PORT_S)))).collect();
                let (g, wv) = P::ground(pl, &dirs);
                let depths: Vec<f64> = g.iter().zip(&wv).map(|(g, w)| (w - g).max(0.0) + build::PIER_TOP + 1.0).collect();
                let (org, rot) = build::pier_place(o.p, po.d, po.out);
                let right = v3::cross(po.d, po.out);
                let tips: Vec<V3> = (po.berths.0..=po.berths.1).map(|b| {
                    v3::unit(v3::add(v3::add(v3::scl(po.d, pl.radius), v3::scl(po.out, transit::PIER_LEN)), v3::scl(right, b as f64 * transit::BERTH)))
                }).collect();
                let (g, wv) = P::ground(pl, &tips);
                let tip = g.iter().zip(&wv).map(|(g, w)| w - g).fold(0.0, f64::max) + build::PIER_TOP + 1.0;
                let v = buildkit::anchored(&build::pier(n, &depths, po.berths, tip), 3);
                mk(&v, org, &rot, build::PORT_S, &format!("{}の桟橋", po.name))
            }
        }
    }

    // ------------------------------------------------------------------ 電車（A-25）
    /// 編成 k の時刻 t の様子（時刻表）
    pub fn state(&self, k: usize, t: f64) -> trains::State {
        self.tls[k].state(t + self.trains[k].1)
    }

    /// 編成が入っている待避線（本線を走っているときは None）
    fn siding(&self, li: usize, st: &trains::State) -> Option<&YardTrack> {
        let y = &self.route_tracks[li].yards[st.yard?];
        let half = 0.5 * CARS as f64 * (build::CAR_LEN + build::CAR_GAP);
        (st.s > y.s.0 - half && st.s < y.s.1 + half).then_some(y)
    }

    /// 時刻表の様子 st の編成の、s m の所の (線路, 線路の上の長さ)
    fn rail_at(&self, li: usize, st: &trains::State, s: f64) -> (&Track, f64) {
        let rt = &self.route_tracks[li];
        if let Some(y) = self.siding(li, st).filter(|y| s > y.s.0 + build::AXLE_HALF && s < y.s.1 - build::AXLE_HALF) {
            return (&y.tr, (s - y.s.0) * y.tr.length / (y.s.1 - y.s.0));
        }
        let tr = if st.dir > 0 { &rt.tr0 } else { &rt.tr1 };
        (tr, s * tr.length / rt.len)
    }

    /// 編成 k の車両ごとの姿勢と、編成の状態 (路線, 向き, 止まっている駅, 次の駅)
    pub fn car_poses(&self, world: &World, k: usize, t: f64) -> (Vec<Pose>, (usize, i64, Option<usize>, i64)) {
        let li = self.trains[k].0;
        let pc = pc_of(world, self.planet.unwrap());
        let st = self.state(k, t);
        let step = build::CAR_LEN + build::CAR_GAP;
        let mut out = vec![];
        for j in 0..CARS {
            let sc = st.s + (j as f64 - (CARS - 1) as f64 / 2.0) * step * st.dir as f64;
            let (tr, x) = self.rail_at(li, &st, sc);
            out.push(axle_pose(tr, pc, x, st.v));
        }
        (out, (li, st.dir, st.at, st.next))
    }

    fn poses_ok(&self, world: &World, li: usize, poses: &[Pose], st: &trains::State) -> bool {
        let Some(ra) = world.addon_ref::<RailAddon>("rail") else { return false };
        let rt = &self.route_tracks[li];
        let tr = if st.dir > 0 { &rt.tr0 } else { &rt.tr1 };
        let side = self.siding(li, st).map(|y| &y.tr);
        // 待避線の分かれ目には、本線のレールに重なってレールを置いていない所がある
        let reach = if side.is_some() { 1.3 } else { 1.0 };
        let pc = pc_of(world, self.planet.unwrap());
        poses.iter().all(|(r, x, _)| {
            let f = [r[0][2], r[1][2], r[2][2]];
            [-build::AXLE_HALF, build::AXLE_HALF].iter().all(|a| {
                let q = v3::madd(*x, f, *a);
                (tr.nearest(pc, q).2 < 0.3 || side.map_or(false, |t| t.nearest(pc, q).2 < 0.3)) && ra.rail_near(world, q, reach, 1.0)
            })
        })
    }

    /// 路線 li の置いてある分岐器が、どれも振り終わっているか。分岐器はまっすぐに作ってから約 2 秒で振れるので、
    /// その途中に電車を置くと外れる（セーブを読んだ直後・終点へ急に近づいた時）
    pub fn switches_set(&self, world: &World, li: usize) -> bool {
        let id = &self.plan.as_ref().unwrap().lines[li].id;
        (0..2).filter_map(|end| world.constructs.get(&format!("msw-{id}-{end}"))).all(|c| {
            c.devs.iter().flatten().filter(|d| d.def == "hinge").all(|d| {
                let f = |k: &str| d.state.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                (f("angle") - f("angle_target")).abs() < 0.05
            })
        })
    }

    fn drop_train(&mut self, world: &mut World, cid: &str) {
        world.constructs.shift_remove(cid);
        self.cars.remove(cid);
        self.lost.remove(cid);
    }

    /// 路線 li は長距離列車か（X-69）
    pub fn is_long(&self, li: usize) -> bool {
        trains::is_long(self.route_tracks[li].len, self.plan.as_ref().unwrap().lines[li].tier)
    }

    /// 編成を作る：まっすぐに作ってから、車両ごとに線路の上の姿勢へ置き直す
    fn make_train(&self, world: &mut World, cid: &str, li: usize, poses: &[Pose]) {
        let color = build::LINE_COLORS[li % build::LINE_COLORS.len()];
        let long = self.is_long(li);
        let v = if long { build::long_train(color) } else { build::train(color, CARS) };
        let mid = (CARS / 2) as usize;
        let (rm, xm, _) = poses[mid];
        let org = v3::add(xm, v3::mv(&rm, build::car_origin_local(mid as i64)));
        let name = format!("{}の{}", self.plan.as_ref().unwrap().lines[li].name, if long { "長距離列車" } else { "電車" });
        let Ok(mut c) = buildkit::construct_from_voxels(&world.registry, &v, org, &rm, build::CAR_S, &name, Some(cid)) else { return };
        let mut pos = c.pos.clone();
        let mut vel = vec![[0.0; 3]; pos.len()];
        for (j, (r, x, vv)) in poses.iter().enumerate() {
            let cj = v3::sub(org, v3::mv(&rm, build::car_origin_local(j as i64)));
            for (vi, cell) in c.cells.iter().enumerate() {
                if build::car_of_z(cell[2], CARS) != j as i64 {
                    continue;
                }
                for q in 0..8 {
                    let k = vi * 8 + q;
                    if k >= pos.len() {
                        continue;
                    }
                    let local = v3::vm(v3::sub(pos[k], cj), &rm);
                    pos[k] = v3::add(*x, v3::mv(r, local));
                    vel[k] = *vv;
                }
            }
        }
        c.pos = pos;
        c.vel = vel;
        c.no_contact = true;
        world.add_construct(c);
    }

    fn trains_make(&mut self, world: &mut World, dt: f64) {
        self.ct += dt;
        if self.ct < 0.5 {
            return;
        }
        self.ct = 0.0;
        let pp = Self::players(world);
        let t = world.time;
        let pc = pc_of(world, self.planet.unwrap());
        for k in 0..self.trains.len() {
            let li = self.trains[k].0;
            let cid = format!("mt-{li}-{k}");
            if let Some(c) = world.constructs.get(&cid) {
                let com = c.center_of_mass();
                let d = pp.iter().map(|p| v3::dist(com, *p)).fold(1e9, f64::min);
                if world.seated_in(&cid) {
                    continue;
                }
                if d > FAR_C || self.lost.get(&cid).copied().unwrap_or(0.0) > LOST_SEC {
                    self.drop_train(world, &cid);
                }
                continue;
            }
            let rt = &self.route_tracks[li];
            let st = self.state(k, t);
            let sc = st.s;
            let (_, xc, _) = rt.tr0.frame(pc, sc * rt.tr0.length / rt.len);
            if pp.is_empty() || pp.iter().map(|p| v3::dist(xc, *p)).fold(f64::INFINITY, f64::min) > NEAR_C {
                continue;
            }
            let (poses, (_, d, _, _)) = self.car_poses(world, k, t);
            if !self.poses_ok(world, li, &poses, &st) || !self.switches_set(world, li) {
                continue;
            }
            let ps: Vec<Pose> = if d > 0 { poses } else { poses.into_iter().rev().collect() };
            self.make_train(world, &cid, li, &ps);
            self.cars.insert(cid, k);
        }
    }

    /// 編成を時刻表どおりに走らせる（A-55）。電気は屋根の太陽光パネルと電池だけ（X-96）
    fn trains_move(&mut self, world: &mut World) {
        let t = world.time;
        let dt = self.dt;
        let pc = pc_of(world, self.planet.unwrap());
        let list: Vec<(String, usize)> = self.cars.iter().map(|(k, v)| (k.clone(), *v)).collect();
        let mut cmds: Vec<(String, V3, f64, String)> = vec![];
        let mut open: HashSet<usize> = HashSet::new();
        for (cid, k) in list {
            let Some(c) = world.constructs.get(&cid) else {
                self.drop_train(world, &cid);
                continue;
            };
            let li = self.trains[k].0;
            let rt = &self.route_tracks[li];
            let st = self.state(k, t);
            let main = if st.dir > 0 { &rt.tr0 } else { &rt.tr1 };
            let xm = c.center_of_mass();
            let yd = self.siding(li, &st);
            // 今いる所：待避線の範囲の中なら待避線に沿って、外なら本線に沿って測る
            let (mut tr, (mut sa, mut h, mut side)) = (main, main.nearest(pc, xm));
            let mut here = sa * rt.len / tr.length;
            if let Some(y) = yd.filter(|y| here > y.s.0 && here < y.s.1) {
                tr = &y.tr;
                (sa, h, side) = tr.nearest(pc, xm);
                here = y.s.0 + sa * (y.s.1 - y.s.0) / tr.length;
            }
            let e = st.s - here;
            let mut v_cmd = st.v + (TRAIN_KP * e).clamp(-TRAIN_CORR, TRAIN_CORR);
            if st.v == 0.0 && e.abs() < TRAIN_STOP_TOL {
                v_cmd = 0.0;
            }
            let (_, _, tv) = tr.frame(pc, sa.clamp(0.0, tr.length));
            // 線路の区間・分岐器の構築物の ID に入っている路線の ID
            let Some(plan) = self.plan.as_ref() else { continue };
            let own = match yd {
                Some(y) => {
                    open.insert(y.no);
                    plan.yards[y.no].guide()
                }
                None => format!("-{}-", plan.lines[li].id),
            };
            cmds.push((cid.clone(), tv, v_cmd.clamp(-VMAX, VMAX), own));
            let far = e.abs() > TRAIN_LOST_M || side > 3.0 || h > 5.0 || h < -1.0;
            let l = if far { self.lost.get(&cid).copied().unwrap_or(0.0) + dt } else { 0.0 };
            self.lost.insert(cid, l);
        }
        self.open_yards(world, open);
        if let Some(mut ra) = world.addon::<RailAddon>("rail") {
            for (cid, tv, v, own) in cmds {
                ra.set_guide(&cid, &own);
                ra.cruise(&cid, tv, v, t);
            }
        }
    }

    /// 電車が使っている待避線だけ、左右 2 本のレールの線路を rail に足す。
    /// 分かれ目は本線のレールと重なるのでブロックを置かない所があり、そこも車輪がこの線路に乗って通る
    fn open_yards(&mut self, world: &World, want: HashSet<usize>) {
        if want == self.yard_rails {
            return;
        }
        let (Some(plan), Some(mut ra)) = (self.plan.as_ref(), world.addon::<RailAddon>("rail")) else { return };
        for rt in &self.route_tracks {
            for y in &rt.yards {
                let on = want.contains(&y.no);
                if on == self.yard_rails.contains(&y.no) {
                    continue;
                }
                for (n, x) in [(0, -0.75), (1, 0.75)] {
                    let key = format!("mega:{}:{n}", plan.yards[y.no].guide());
                    if on {
                        let _ = ra.add_track(&key, y.tr.planet, P::offset_track(&y.tr.p, &y.tr.u, x), Some(y.tr.u.clone()), "");
                    } else {
                        ra.remove_track(&key);
                    }
                }
            }
        }
        drop(ra);
        self.yard_rails = want;
    }

    // ------------------------------------------------------------------ 終点の分岐器（A-57）
    /// 路線 li の端 end の分岐器を向ける線路（0：tr0・1：tr1）。
    /// いちばん近い電車が終点に止まっているか出ていくところなら出発の線、そうでなければ着く線
    pub fn switch_track(&self, li: usize, end: usize, t: f64) -> usize {
        let Some(rt) = self.route_tracks.get(li) else { return 0 };
        let k_end = if end == 0 { 0 } else { rt.tl.stops.len() - 1 };
        let s_end = rt.tl.stops[k_end];
        let (arrive, depart) = if end == 0 { (1, 0) } else { (0, 1) };
        let away = if end == 0 { 1 } else { -1 };
        let mut best: Option<(f64, trains::State)> = None;
        for k in 0..self.trains.len() {
            if self.trains[k].0 != li {
                continue;
            }
            let st = self.state(k, t);
            let d = (st.s - s_end).abs();
            if best.as_ref().map_or(true, |b| d < b.0) {
                best = Some((d, st));
            }
        }
        let Some((d, st)) = best else { return arrive };
        if st.at == Some(k_end) || (st.dir == away && d < SWITCH_CLEAR) {
            depart
        } else {
            arrive
        }
    }

    /// 分岐器のヒンジの角度（度）：今向ける線路の側へレールの先を寄せる
    fn switch_angle(&self, world: &World, li: usize, end: usize, n_len: i64) -> f64 {
        let ti = self.switch_track(li, end, world.time);
        // tr0 は路線の右（+）。終わりの端の分岐器は路線と逆向きに置くので左右が入れ替わる
        let side = if ti == 0 { 1.0 } else { -1.0 } * if end == 0 { 1.0 } else { -1.0 };
        build::switch_angle(n_len, side * P::TRACK_GAP)
    }

    /// 踏切を閉めるか：少し前から少し後までに、電車が踏切にかかる
    pub fn gate_closed(&self, c: &region::cross::Crossing, t: f64) -> bool {
        let half = 0.5 * CARS as f64 * (build::CAR_LEN + build::CAR_GAP) + c.fill;
        (0..self.trains.len()).filter(|&k| self.trains[k].0 == c.line).any(|k| {
            let s: Vec<f64> = [-GATE_AFTER, 0.0, 0.5 * GATE_BEFORE, GATE_BEFORE].iter().map(|dt| self.state(k, t + dt).s).collect();
            let (a, b) = (s.iter().cloned().fold(f64::MAX, f64::min), s.iter().cloned().fold(f64::MIN, f64::max));
            c.s > a - half && c.s < b + half
        })
    }

    /// 置いてある遮断機を、時刻表に合わせて動かす
    fn gates(&mut self, world: &mut World) {
        let Some(plan) = self.plan.as_ref() else { return };
        let mut set = vec![];
        for cid in self.made.keys().filter(|k| k.starts_with("mrg-")) {
            let Some(&oi) = self.by_id.get(cid) else { continue };
            if let ObjKind::Gate { road, x, .. } = self.objs[oi].kind {
                set.push((cid.clone(), self.gate_closed(&plan.roads[road].cross[x], world.time)));
            }
        }
        for (cid, closed) in set {
            let Some(c) = world.constructs.get_mut(&cid) else { continue };
            let ang = if closed { 0.0 } else { build::GATE_OPEN };
            let mut moved = false;
            for d in c.devs.iter_mut().flatten() {
                match d.def.as_str() {
                    "battery" => {
                        d.state.insert("charge".into(), json!(1.0e7));
                    }
                    "light" => {
                        d.state.insert("enabled".into(), json!(closed));
                    }
                    "hinge" => {
                        let cur = d.state.get("angle_target").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        if (cur - ang).abs() > 0.01 {
                            d.state.insert("angle_target".into(), json!(ang));
                            moved = true;
                        }
                    }
                    _ => {}
                }
            }
            if moved {
                c.wake(true);
            }
        }
    }

    /// 置いてある分岐器を、時刻表に合わせて切り替える（電池も満たす）
    fn switches(&mut self, world: &mut World, dt: f64) {
        self.swt += dt;
        if self.swt < 0.25 {
            return;
        }
        self.swt = 0.0;
        self.gates(world);
        let ids: Vec<(String, usize, usize, usize)> = self.objs.iter().filter_map(|o| match o.kind {
            ObjKind::Switch { line, end, i } if world.constructs.contains_key(&o.id) => Some((o.id.clone(), line, end, i)),
            _ => None,
        }).collect();
        for (cid, li, end, i) in ids {
            let Some(plan) = self.plan.as_ref() else { return };
            let ln = &plan.lines[li];
            let n = (v3::dist(ln.p[i], ln.p[i + 2]) / build::SEG_S).ceil() as i64 + 1;
            let ang = self.switch_angle(world, li, end, n);
            let Some(c) = world.constructs.get_mut(&cid) else { continue };
            let mut moved = false;
            for d in c.devs.iter_mut().flatten() {
                if d.def == "battery" {
                    d.state.insert("charge".into(), json!(1.0e7));
                }
                if d.def == "hinge" {
                    let cur = d.state.get("angle_target").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    if (cur - ang).abs() > 0.01 {
                        d.state.insert("angle_target".into(), json!(ang));
                        moved = true;
                    }
                }
            }
            if moved {
                c.wake(true);
            }
        }
    }

    /// 画面・テスト用：[(路線の名前, 世界の点, 速さ)]（編成の真ん中）
    pub fn train_positions(&self, world: &World) -> Vec<(String, V3, f64)> {
        let t = world.time;
        let plan = self.plan.as_ref().unwrap();
        (0..self.trains.len()).map(|k| {
            let (poses, _) = self.car_poses(world, k, t);
            let (_, x, vel) = poses[(CARS / 2) as usize];
            (plan.lines[self.trains[k].0].name.clone(), x, v3::norm(vel))
        }).collect()
    }

    // ------------------------------------------------------------------ 案内の表示（A-25）
    /// 路線 li の si 番目の駅で乗り換えられる路線の名前
    pub fn transfers(&self, li: usize, si: usize) -> Vec<String> {
        let plan = self.plan.as_ref().unwrap();
        let node = &plan.lines[li].stations[si].node;
        self.at_node.get(node).map_or(vec![], |v| v.iter().filter(|&&x| x != li).map(|&x| plan.lines[x].name.clone()).collect())
    }

    pub fn dest(&self, li: usize, d: i64) -> String {
        let st = &self.plan.as_ref().unwrap().lines[li].stations;
        if d > 0 { st[st.len() - 1].name.clone() } else { st[0].name.clone() }
    }

    /// 車内の案内：止まっている駅か次の駅・行き先・乗り換え
    pub fn car_text(&self, world: &World, k: usize, t: f64) -> String {
        let (_, (li, d, at, nxt)) = self.car_poses(world, k, t);
        let st = &self.plan.as_ref().unwrap().lines[li].stations;
        if let Some(w) = self.tls[k].wakes_in(t + self.trains[k].1) {
            return format!("車両基地で休んでいます\n発車まで {}分{:02}秒\n{}行き", (w / 60.0) as i64, (w % 60.0) as i64, self.dest(li, d));
        }
        let here = at.unwrap_or(nxt.max(0) as usize);
        let head = match at {
            Some(a) => st[a].name.clone(),
            None => format!("次は {}", st[nxt.max(0) as usize].name),
        };
        let k_end = st.len() - 1;
        let dest = if at.map_or(false, |a| (a == 0 || a == k_end) && (a == k_end) == (d < 0)) {
            format!("{}行き（折り返し）", self.dest(li, d))
        } else {
            format!("{}行き", self.dest(li, d))
        };
        let mut lines = vec![head, dest];
        let tf = self.transfers(li, here);
        if !tf.is_empty() {
            lines.push(format!("乗り換え：{}", tf.join("・")));
        }
        lines.join("\n")
    }

    /// 駅のホーム（向き d の線路）の発車案内
    pub fn station_text(&self, li: usize, si: usize, d: i64, t: f64) -> String {
        let mut arr: Vec<(f64, i64)> = vec![];
        for (k, &(lk, off)) in self.trains.iter().enumerate() {
            if lk != li {
                continue;
            }
            arr.extend(self.tls[k].next_arrivals(si, d, t + off));
        }
        arr.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let st = &self.plan.as_ref().unwrap().lines[li].stations;
        let mut lines = vec![format!("{}駅　{}方面", st[si].name, self.dest(li, d))];
        for &(w, out_d) in arr.iter().take(2) {
            let (m, sec) = ((w / 60.0).floor() as i64, (w % 60.0).floor() as i64);
            let when = if w < 30.0 { "まもなく".to_string() } else { format!("{m}分{sec:02}秒後") };
            lines.push(format!("{when}　{}行き{}", self.dest(li, out_d), if out_d != d { "（当駅で折り返し）" } else { "" }));
        }
        let tf = self.transfers(li, si);
        if !tf.is_empty() {
            lines.push(format!("乗り換え：{}", tf.join("・")));
        }
        lines.join("\n")
    }

    /// まだブロックで置いていない車庫の箱（pc：惑星の中心。惑星ローカルの 中心・軸 x y z・半分の大きさ・色）：壁と屋根
    pub fn far_sheds(&self, pc: V3) -> Vec<(V3, V3, V3, V3, V3, V3)> {
        let mut out = vec![];
        for o in &self.objs {
            if let ObjKind::Depot { at, x, u, z, kind, .. } = &o.kind {
                let Some((c, e, col)) = depot::boxes(kind) else { continue };
                if self.made.contains_key(&o.id) || self.gone.contains(&o.id) || self.kept.contains(&o.id) {
                    continue;
                }
                let c = v3::madd(v3::madd(v3::madd(v3::sub(*at, pc), *x, c[0]), *u, c[1]), *z, c[2]);
                out.push((c, *x, *u, *z, e, col));
                continue;
            }
            let ObjKind::Yard { p0, p1, u, c, .. } = &o.kind else { continue };
            if !c.shed || self.made.contains_key(&o.id) || self.gone.contains(&o.id) || self.kept.contains(&o.id) {
                continue;
            }
            let z = v3::unit(v3::sub(*p1, *p0));
            let x = v3::unit(v3::cross(*u, z));
            let mid = v3::sub(v3::scl(v3::add(*p0, *p1), 0.5), pc);
            let half = 0.5 * v3::dist(*p0, *p1);
            let at = |side: f64, up: f64| v3::madd(v3::madd(mid, x, side * c.side), *u, up - build::RAIL_TOP);
            let s = build::SEG_S;
            out.push((at(4.75, 3.5), x, *u, z, [s / 2.0, 3.5, half], [0.80, 0.78, 0.70]));
            out.push((at(1.25, 7.25), x, *u, z, [3.75, s / 2.0, half], [0.24, 0.25, 0.28]));
        }
        out
    }

    /// 車両基地の案内：休んでいる電車の数と、次に出る時間
    pub fn yard_text(&self, y: usize, t: f64) -> String {
        let plan = self.plan.as_ref().unwrap();
        let li = plan.yards[y].line;
        let no = self.route_tracks[li].yards.iter().position(|x| x.no == y);
        let w: Vec<f64> = (0..self.trains.len()).filter(|&k| self.trains[k].0 == li && self.state(k, t).yard == no)
            .filter_map(|k| self.tls[k].wakes_in(t + self.trains[k].1)).collect();
        let head = format!("{}　車両基地", plan.lines[li].name);
        match w.iter().cloned().reduce(f64::min) {
            Some(x) => format!("{head}\n休んでいる電車 {} 本\n発車まで {}分{:02}秒", w.len(), (x / 60.0) as i64, (x % 60.0) as i64),
            None => format!("{head}\n夜のあいだ、電車がここで休みます"),
        }
    }

    /// 航路 k の端 end に次の船が (着く・出る) までの秒。いちばん早い船
    pub fn next_ship(&self, k: usize, end: bool, t: f64) -> (f64, f64) {
        let tr = &self.ferries[k].1;
        self.ships.iter().filter(|x| x.0 == k).map(|x| next_call(tr.length, t, x.1, FERRY_VMAX, FERRY_ACC, FERRY_DWELL, SHIP_STOP, end))
            .min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f64::MAX, f64::MAX))
    }

    /// 桟橋の掲示板：次に着くフェリーの時間と行き先（X-65）。航路ごとに 1 行（どの港にも便がある。X-68）
    pub fn port_text(&self, port: usize, t: f64) -> String {
        let plan = self.plan.as_ref().unwrap();
        let po = &plan.ports[port];
        let mut v: Vec<((f64, f64), &str)> = self.ferries.iter().enumerate().filter_map(|(k, (fi, _))| {
            let f = &plan.ferries[*fi];
            let end = f.b == po.id;
            if !end && f.a != po.id {
                return None;
            }
            Some((self.next_ship(k, end, t), self.port_name(if end { &f.a } else { &f.b })))
        }).collect();
        v.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
        let mut lines = vec![format!("{}　フェリーのりば", po.name)];
        for ((come, go), to) in v {
            let when = if come <= 0.0 {
                format!("停船中（あと{}秒で出航）", go.ceil() as i64)
            } else if come < 30.0 {
                "まもなく".into()
            } else {
                format!("{}分{:02}秒後", (come / 60.0).floor() as i64, (come % 60.0).floor() as i64)
            };
            lines.push(format!("{when}　{to}行き"));
        }
        lines.join("\n")
    }

    fn port_name(&self, id: &str) -> &str {
        self.plan.as_ref().unwrap().ports.iter().find(|p| p.id == id).map_or("", |p| p.name.as_str())
    }

    /// 船内の案内：次の港と着くまでの時間（X-69）
    pub fn ship_text(&self, n: usize, t: f64) -> String {
        let (k, ph, _) = self.ships[n];
        let (fi, tr) = &self.ferries[k];
        let f = &self.plan.as_ref().unwrap().ferries[*fi];
        let (s, v) = self.ferry_s(n, t);
        let far = s > tr.length / 2.0;
        let call = |end: bool| next_call(tr.length, t, ph, FERRY_VMAX, FERRY_ACC, FERRY_DWELL, SHIP_STOP, end);
        if v == 0.0 {
            let (here, to) = if far { (&f.b, &f.a) } else { (&f.a, &f.b) };
            return format!("{}に停船中\n{}行き　あと{}秒で出航", self.port_name(here), self.port_name(to), call(far).1.ceil() as i64);
        }
        let come = call(v > 0.0).0;
        format!("次は{}\n到着まで {}分{:02}秒", self.port_name(if v > 0.0 { &f.b } else { &f.a }), (come / 60.0).floor() as i64, (come % 60.0).floor() as i64)
    }

    fn displays(&mut self, world: &mut World, dt: f64) {
        self.dt_disp += dt;
        if self.dt_disp < 1.0 {
            return;
        }
        self.dt_disp = 0.0;
        let t = world.time;
        let col = Some(vec![0.95, 0.85, 0.3]);
        let bg = Some(vec![0.05, 0.05, 0.08]);
        let mut texts: HashMap<usize, String> = HashMap::new();
        let cars: Vec<(String, usize)> = self.cars.iter().map(|(a, b)| (a.clone(), *b)).collect();
        for (cid, k) in cars {
            if !world.constructs.contains_key(&cid) {
                continue;
            }
            if !texts.contains_key(&k) {
                let s = self.car_text(world, k, t);
                texts.insert(k, s);
            }
            let text = texts[&k].clone();
            let c = world.constructs.get_mut(&cid).unwrap();
            for d in c.devs.iter_mut().flatten() {
                if d.def == "computer" {
                    if d.name == build::KIOSK {
                        kiosk_sign(d, 0.7);
                        continue;
                    }
                    if let Ok(Some(p)) = display_payload(d.dir, Some(&text), Face::Default, Some(1.6), col.clone(), bg.clone()) {
                        d.state.insert("display".into(), p);
                    }
                }
            }
        }
        // 船の案内・売店・明かりの電池
        let boats: Vec<(String, usize)> = self.boats.iter().map(|(a, b)| (a.clone(), *b)).collect();
        for (cid, n) in boats {
            let text = self.ship_text(n, t);
            let Some(c) = world.constructs.get_mut(&cid) else { continue };
            for d in c.devs.iter_mut().flatten() {
                if d.def == "battery" {
                    d.state.insert("charge".into(), json!(1.0e7));
                } else if d.def == "computer" && d.name == build::KIOSK {
                    kiosk_sign(d, 1.1);
                } else if d.def == "computer" {
                    let s = if d.name.starts_with("展望") { format!("展望デッキ\n{text}") } else { text.clone() };
                    if let Ok(Some(p)) = display_payload(d.dir, Some(&s), Face::Default, Some(3.0), col.clone(), bg.clone()) {
                        d.state.insert("display".into(), p);
                    }
                }
            }
        }
        let ids: Vec<String> = self.made.keys().filter(|c| c.starts_with("mp-")).cloned().collect();
        for cid in ids {
            let Some(&oi) = self.by_id.get(&cid) else { continue };
            let ObjKind::Port(k) = self.objs[oi].kind else { continue };
            let text = self.port_text(k, t);
            let Some(c) = world.constructs.get_mut(&cid) else { continue };
            for d in c.devs.iter_mut().flatten().filter(|d| d.def == "computer") {
                if let Ok(Some(p)) = display_payload(d.dir, Some(&text), Face::Default, Some(3.2), col.clone(), bg.clone()) {
                    d.state.insert("display".into(), p);
                }
            }
        }
        let ids: Vec<String> = self.made.keys().filter(|c| c.starts_with("my-")).cloned().collect();
        for cid in ids {
            let Some(&oi) = self.by_id.get(&cid) else { continue };
            let ObjKind::Yard { y, c: yard::Piece { sign: true, .. }, .. } = self.objs[oi].kind else { continue };
            let text = self.yard_text(y, t);
            let Some(c) = world.constructs.get_mut(&cid) else { continue };
            for d in c.devs.iter_mut().flatten().filter(|d| d.name == yard::SIGN) {
                if let Ok(Some(p)) = display_payload(d.dir, Some(&text), Face::Default, Some(3.2), col.clone(), bg.clone()) {
                    d.state.insert("display".into(), p);
                }
            }
        }
        let ids: Vec<String> = self.made.keys().filter(|c| c.starts_with("mst-")).cloned().collect();
        for cid in ids {
            let Some(&oi) = self.by_id.get(&cid) else { continue };
            let ObjKind::Station { line, si, .. } = self.objs[oi].kind else { continue };
            let Some(c) = world.constructs.get(&cid) else { continue };
            let dirs: Vec<(usize, i64)> = (0..c.devs.len())
                .filter(|&i| c.devs[i].as_ref().map_or(false, |d| d.def == "computer"))
                .map(|i| (i, if c.cells[i][0] > 0 { 1 } else { -1 }))
                .collect();
            let texts: Vec<(usize, String)> = dirs.iter().map(|&(i, d)| (i, self.station_text(line, si, d, t))).collect();
            let c = world.constructs.get_mut(&cid).unwrap();
            for (i, text) in texts {
                if let Some(d) = c.devs[i].as_mut() {
                    if let Ok(Some(p)) = display_payload(d.dir, Some(&text), Face::Default, Some(3.2), col.clone(), bg.clone()) {
                        d.state.insert("display".into(), p);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ フェリー（A-24・X-68）
    /// 航路 list（計画の ferries）と、その船の時刻表を作る
    pub fn set_ferries(&mut self, pi: usize, list: &[transit::Ferry]) {
        for (fi, fr) in list.iter().enumerate() {
            if let Ok(tr) = Track::new(&format!("mega:{}", fr.id), pi, fr.p.clone(), Some(fr.u.clone()), &fr.name) {
                let period = 2.0 * (run_of(tr.length - 2.0 * SHIP_STOP, FERRY_VMAX, FERRY_ACC).1 + FERRY_DWELL);
                // すれ違えない狭い航路は 1 隻
                let n = if fr.wide { ((period / FERRY_EVERY) as i64).clamp(1, FERRY_MAX) } else { 1 };
                for j in 0..n {
                    self.ships.push((self.ferries.len(), 0.37 * fi as f64 + j as f64 / n as f64, j));
                }
                self.ferries.push((fi, tr));
            }
        }
    }

    /// 船 n の (船の真ん中の s, 速さ)
    pub fn ferry_s(&self, n: usize, t: f64) -> (f64, f64) {
        let (k, ph, _) = self.ships[n];
        schedule(self.ferries[k].1.length, t, ph, FERRY_VMAX, FERRY_ACC, FERRY_DWELL, SHIP_STOP)
    }

    /// 船 n の (向き, 真ん中の点)。向かい合う船とすれ違えるように、進む向きの右へ寄る
    fn ferry_place(&self, pc: V3, n: usize, t: f64) -> (M3, V3) {
        let (s, v) = self.ferry_s(n, t);
        let (k, _, _) = self.ships[n];
        let (fi, tr) = &self.ferries[k];
        let up = tr.at(s).2;
        // 折れ線の角で急に向きと速度が変わらないように、船の前と後ろの点から向きと場所を決める
        let (bow, stern) = (tr.at(s + build::FERRY_LEN / 2.0).0, tr.at(s - build::FERRY_LEN / 2.0).0);
        let f = v3::unit(v3::sub(bow, stern));
        let p = v3::scl(v3::add(bow, stern), 0.5);
        let r = v3::unit(v3::cross(up, f));
        let q = ((s - SHIP_STOP).min(tr.length - SHIP_STOP - s) / LANE_IN).clamp(0.0, 1.0);
        let side = if self.plan.as_ref().unwrap().ferries[*fi].wide { transit::LANE * q * q * (3.0 - 2.0 * q) * v.signum() } else { 0.0 };
        (build::cols(r, up, v3::cross(r, up)), v3::add(pc, v3::madd(p, r, side)))
    }

    /// 船 n の (向き, 点, 速度, 角速度)。甲板の上の人が船と一緒に動くように、曲がる速さも入れる
    pub fn ferry_pose(&self, pc: V3, n: usize, t: f64) -> (M3, V3, V3, V3) {
        const H: f64 = 0.05;
        let (r, x) = self.ferry_place(pc, n, t);
        if self.ferry_s(n, t).1 == 0.0 {
            return (r, x, [0.0; 3], [0.0; 3]);
        }
        let ((r0, x0), (r1, x1)) = (self.ferry_place(pc, n, t - H), self.ferry_place(pc, n, t + H));
        let col = |m: &M3, k: usize| [m[0][k], m[1][k], m[2][k]];
        // w = Σ e × e' / 2（e：3 本の軸）
        let w = (0..3).fold([0.0; 3], |a, k| v3::madd(a, v3::cross(col(&r, k), v3::sub(col(&r1, k), col(&r0, k))), 0.5 / (2.0 * H)));
        (r, x, v3::scl(v3::sub(x1, x0), 0.5 / H), w)
    }

    fn ferries_make(&mut self, world: &mut World, dt: f64) {
        self.ft += dt;
        if self.ft < 0.5 {
            return;
        }
        self.ft = 0.0;
        let pp = Self::players(world);
        let pc = pc_of(world, self.planet.unwrap());
        for n in 0..self.ships.len() {
            let (r, x, v, w) = self.ferry_pose(pc, n, world.time);
            let fi = self.ferries[self.ships[n].0].0;
            let cid = format!("mf-{fi}-{}", self.ships[n].2);
            let d = pp.iter().map(|p| v3::dist(x, *p)).fold(1e9, f64::min);
            if world.constructs.contains_key(&cid) {
                if d > FAR_F && !world.seated_in(&cid) {
                    world.constructs.shift_remove(&cid);
                    self.boats.remove(&cid);
                }
                continue;
            }
            if d > NEAR_F {
                continue;
            }
            let org = v3::add(x, v3::mv(&r, build::ferry_origin_local()));
            let name = self.plan.as_ref().unwrap().ferries[fi].name.clone();
            let Ok(mut c) = buildkit::construct_from_voxels(&world.registry, &build::ferry(), org, &r, build::PORT_S, &name, Some(&cid)) else { continue };
            c.hold_in_frame(r, x, v, w);
            world.add_construct(c);
            self.boats.insert(cid, n);
        }
    }

    fn ferries_move(&mut self, world: &mut World) -> HashSet<String> {
        let mut out = HashSet::new();
        let pc = pc_of(world, self.planet.unwrap());
        let list: Vec<(String, usize)> = self.boats.iter().map(|(a, b)| (a.clone(), *b)).collect();
        for (cid, n) in list {
            let (r, x, v, w) = self.ferry_pose(pc, n, world.time);
            let Some(c) = world.constructs.get_mut(&cid) else {
                self.boats.remove(&cid);
                continue;
            };
            c.move_with_frame(r, x, v, w);
            out.insert(cid);
        }
        out
    }

    /// 画面・テスト用：[(航路の名前, 世界の点, 速さ)]
    pub fn ferry_positions(&self, world: &World) -> Vec<(String, V3, f64)> {
        let pc = pc_of(world, self.planet.unwrap());
        (0..self.ships.len()).map(|n| {
            let fi = self.ferries[self.ships[n].0].0;
            (self.plan.as_ref().unwrap().ferries[fi].name.clone(), self.ferry_place(pc, n, world.time).1, self.ferry_s(n, world.time).1)
        }).collect()
    }

    // ------------------------------------------------------------------ 売店（X-69）
    /// 売店の品物 [(資源, 1 単位の値段)]
    pub fn kiosk_prices() -> Vec<(&'static str, f64)> {
        KIOSK_ITEMS.iter().filter_map(|r| citylife::BASE.iter().find(|b| b.0 == *r).map(|b| (*r, citylife::round2(b.1 * KIOSK_MARKUP)))).collect()
    }

    /// 売店のある乗り物（船・電車）の ID か
    pub fn kiosk_id(cid: &str) -> bool {
        cid.starts_with("mf-") || cid.starts_with("mt-")
    }

    /// 乗り物 cid の売店のブロックの番号
    pub fn kiosk_in(world: &World, cid: &str) -> Option<usize> {
        if !Self::kiosk_id(cid) {
            return None;
        }
        world.constructs.get(cid)?.devs.iter().position(|d| d.as_ref().map_or(false, |d| d.def == "computer" && d.name == build::KIOSK))
    }

    fn kiosk_buy(world: &mut World, cid: &str, res: &str, amount: f64) -> String {
        if world.creative() {
            return "クリエイティブでは取引はありません".into();
        }
        let near = Self::kiosk_in(world, cid).map_or(false, |i| v3::dist(world.constructs[cid].voxel_center(i), world.player().pos) < KIOSK_REACH);
        if !near {
            return "売店から離れています".into();
        }
        let Some((_, price)) = Self::kiosk_prices().into_iter().find(|p| p.0 == res) else { return "その品物は扱っていません".into() };
        let amount = amount.min(citylife::credits(world) / price).floor();
        if !(amount > 0.0) {
            return "クレジットが足りません".into();
        }
        let cost = citylife::round2(price * amount);
        citylife::add_credits(world, -cost);
        *world.player_mut().inventory.entry(res.to_string()).or_insert(0.0) += amount;
        format!("{} {:.0} を {:.1} クレジットで買いました", world.registry.res_name(res), amount, cost)
    }

    fn where_(&mut self, world: &mut World, dt: f64) {
        self.mt += dt;
        if self.mt < 1.0 {
            return;
        }
        self.mt = 0.0;
        let pi = self.planet.unwrap();
        let (pc, r) = (world.planets[pi].center, world.planets[pi].radius);
        let plan = self.plan.as_ref().unwrap();
        let mut msgs = vec![];
        for (k, p) in world.players.iter().enumerate() {
            let q = v3::unit(v3::sub(p.pos, pc));
            let here = plan.sites.iter().find(|s| P::angdist(q, s.d, r) < s.r).map(|s| s.name.clone());
            if self.inside.get(&k).cloned().flatten() != here {
                self.inside.insert(k, here.clone());
                if let (Some(h), 0) = (here, k) {
                    msgs.push(format!("{h}に入りました"));
                }
            }
        }
        for m in msgs {
            world.message(&m);
        }
    }

    /// 点 node（"t:町の id"・大都市の id）に来ている線路・フェリー・幹線道路（年表のもと）
    pub fn links(&self, node: &str) -> chronicle::Links {
        let Some(plan) = &self.plan else { return Default::default() };
        let site = plan.sites.iter().position(|s| s.id == node);
        let port = format!("p:{}", node.trim_start_matches("t:"));
        chronicle::Links {
            rails: plan.lines.iter().filter(|l| l.stations.iter().any(|s| s.node == node)).map(|l| (l.id.to_string(), l.name.clone())).collect(),
            ferries: plan.ferries.iter().filter(|f| f.a == port || f.b == port).map(|f| f.name.clone()).collect(),
            bypass: plan.roads.iter().find(|x| x.id.strip_prefix('B') == Some(node)).map(|x| x.id.clone()),
            highways: plan.highways.iter().filter(|h| site == Some(h.2) || site == Some(h.3)).map(|h| (plan.roads[h.0].id.clone(), h.1.clone())).collect(),
        }
    }

    fn node_place(node: &str) -> String {
        if let Some(rest) = node.strip_prefix("harbor:") {
            return format!("port:{rest}");
        }
        match node.strip_prefix("t:") {
            Some(rest) => format!("city:{rest}"),
            None => format!("mega:{node}"),
        }
    }
}

impl Addon for MegaSystem {
    fn name(&self) -> &str {
        "megalopolis"
    }
    fn settings_keys(&self) -> &[&'static str] {
        &["megalopolis"]
    }
    crate::addon_any!();

    fn on_load(&mut self, world: &mut World) {
        let st = world.settings.get("megalopolis").cloned().unwrap_or(Val::Null);
        let set = |k: &str| -> HashSet<String> {
            st.get(k).and_then(|v| v.as_array()).map_or(HashSet::new(), |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        };
        self.kept = set("kept");
        self.gone = set("gone");
        let Some(pl) = world.planets.first() else { return };
        let atm = pl.defn.get("atmosphere_pressure").and_then(crate::util::val::as_f64).unwrap_or(101.3);
        if pl.radius < 8000.0 || atm <= 0.0 {
            log::info!(target: "megalopolis", "大都市圏：主な惑星に空気が無い・小さいので作りません");
            return;
        }
        let pi = 0usize;
        self.planet = Some(pi);
        let mut avoid = vec![];
        let mut towns = vec![];
        if let Some(ca) = world.city() {
            for c in &ca.cities.cities {
                if c.host == pi && c.kind == "surface" {
                    let d = v3::unit(v3::sub(c.x, world.planets[pi].center));
                    avoid.push((d, c.radius));
                    towns.push(Town { id: c.id.clone(), name: c.name.clone(), x: c.x, radius: c.radius, stype: c.stype.clone(), f: c.f });
                }
            }
        }
        let seed = Seed::of(&world.planets[pi]);
        let t0 = std::time::Instant::now();
        let pl = &world.planets[pi];
        let plan = super::store::plan(&world.dir, pl, &towns, || P::generate(pl, &seed, &avoid, &towns));
        log::info!(target: "megalopolis", "大都市圏：計画 {:.1} 秒", t0.elapsed().as_secs_f64());
        pave::apply(&mut world.planets[pi], &plan, &seed);
        let (mut a, mut b, mut r) = transit::bores_of(&plan.lines).unwrap_or_default();
        // 街の坑道・崖の階段のくり抜き（X-64）
        let town = world.city().map(|ca| ca.cities.bores(pi)).unwrap_or_default();
        let platform = transit::platform_bores(&world.planets[pi], &plan.lines);
        for x in plan.malls.iter().flat_map(|m| m.bores(world.planets[pi].radius)).chain(town).chain(platform) {
            a.push(x.0);
            b.push(x.1);
            r.push(x.2);
        }
        let _ = world.planets[pi].set_bores(&a, &b, &r);
        self.sites = plan.sites.iter().enumerate().map(|(k, s)| (s.id.clone(), k)).collect();
        self.plan = Some(plan);
        self.seed = Some(seed);
        self.objects(world);
        let plan = self.plan.as_ref().unwrap();
        for (li, ln) in plan.lines.iter().enumerate() {
            let mk = |ti: usize| Track::new(&format!("mega:{}:{ti}", ln.id), pi, ln.tracks[ti].clone(), Some(ln.u.clone()), &ln.name);
            let (Ok(tr0), Ok(tr1)) = (mk(0), mk(1)) else { continue };
            let lc: f64 = ln.p.windows(2).map(|w| v3::dist(w[0], w[1])).sum();
            let (mut tl, lim) = yard::timeline(ln, world.planets[pi].radius);
            // 車両基地の待避線（X-100）
            let sl = np::cumlen(&ln.p);
            let yards: Vec<YardTrack> = plan.yards.iter().enumerate().filter(|y| y.1.line == li).filter_map(|(no, y)| {
                let q = y.path(ln);
                Some(YardTrack { no, tr: Track::new(&format!("mega:yard:{}", y.id), pi, q.p, Some(q.u), &ln.name).ok()?, s: (sl[y.a], sl[y.b]) })
            }).collect();
            let day = |s: f64| world.day_of(pi, v3::unit(transit::frame_at(&ln.p, &ln.u, &sl, s).0));
            let n = yard::trains_of(ln);
            // 太陽のあるワールドでは昼だけ走る。無ければ休みなく走る
            let daily = |k: usize| -> Option<(Timeline, f64)> {
                let berths: Option<Vec<trains::Berth>> = yards.iter().map(|x| {
                    let y = &plan.yards[x.no];
                    day(y.mid).map(|d| trains::Berth { s: y.mid, span: (y.s0, y.s1), both: ln.single, day: (d.0, d.1) })
                }).collect();
                let (a, b) = (day(tl.stops[0])?, day(*tl.stops.last()?)?);
                tl.daily(&lim, &berths?, [(a.0, a.1), (b.0, b.1)], a.2, k, n)
            };
            let own: Vec<(Timeline, f64)> = (0..n).map(|k| {
                daily(k).map_or_else(|| (tl.clone(), tl.period * k as f64 / n as f64 + 37.0 * li as f64), |x| (x.0, -x.1))
            }).collect();
            tl = own[0].0.clone();
            for (x, off) in own {
                self.trains.push((li, off));
                self.tls.push(x);
            }
            self.route_tracks.push(RouteTracks { tr0, tr1, tl, len: lc, yards });
        }
        for (li, ln) in plan.lines.iter().enumerate() {
            for st in &ln.stations {
                self.at_node.entry(st.node.clone()).or_default().push(li);
            }
        }
        let ferries = plan.ferries.clone();
        self.set_ferries(pi, &ferries);
        // 保存されていた車両・船は作り直す（位置は時刻で決まる）
        world.constructs.retain(|k, _| !(k.starts_with("mt-") || k.starts_with("mf-")));
        // 保存されていた建物・線路（手を加えていない物）：これからも出し入れする
        let ids: Vec<String> = world.constructs.keys().cloned().collect();
        for cid in ids {
            if ["mb-", "ms-", "mst-", "mus-", "my-", "myb-", "mp-", "mrb-", "mrx-", "mrg-", "mum-"].iter().any(|p| cid.starts_with(p)) && !self.kept.contains(&cid) {
                if !self.by_id.contains_key(&cid) || cid.starts_with("mst-") || cid.starts_with("msw-") {
                    world.constructs.shift_remove(&cid);
                    continue;
                }
                let v = world.constructs[&cid].version;
                self.made.insert(cid, Some(v));
            }
        }
        self.ensure_districts(world);
        let plan = self.plan.as_ref().unwrap();
        log::info!(target: "megalopolis", "大都市圏：{} か所・建物 {}・線 {}（街・村などへ {}）・港 {}・フェリー {}", plan.sites.len(), plan.buildings.len(),
                   plan.lines.len(), plan.lines.iter().filter(|l| l.town).count(), plan.ports.len(), plan.ferries.len());
        log::info!(target: "megalopolis", "街道：{} 本・橋 {}・高速道路 {}", plan.roads.len(), plan.roads.iter().map(|r| r.bridges.len()).sum::<usize>(), plan.highways.len());
    }

    fn on_save(&mut self, world: &mut World) {
        let mut kept: Vec<&String> = self.kept.iter().collect();
        kept.sort();
        let mut gone: Vec<&String> = self.gone.iter().collect();
        gone.sort();
        world.settings.insert("megalopolis".into(), json!({"kept": kept, "gone": gone}));
    }

    fn save_skip(&mut self, world: &mut World) -> HashSet<String> {
        let mut out: HashSet<String> = self.made.iter()
            .filter(|(cid, ver)| world.constructs.get(*cid).map_or(false, |c| ver.map_or(true, |v| v == c.version)))
            .map(|(k, _)| k.clone()).collect();
        out.extend(world.constructs.keys().filter(|k| k.starts_with("mt-") || k.starts_with("mf-")).cloned());
        out
    }

    /// 画面からの操作（参加者の操作はホストへ送られてここで動く）
    fn call(&mut self, world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        let s = |k: usize| args.get(k).and_then(|v| v.as_str()).unwrap_or("");
        match path {
            "kiosk.buy" => Some(Val::from(Self::kiosk_buy(world, s(0), s(1), args.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0)))),
            _ => None,
        }
    }

    fn before_physics(&mut self, world: &mut World, dt: f64) -> HashSet<String> {
        if self.plan.is_none() {
            return HashSet::new();
        }
        self.ensure_districts(world);
        self.dt = dt;
        self.where_(world, dt);
        self.trains_move(world);
        self.ferries_move(world)
    }

    fn after_physics(&mut self, world: &mut World, _cons: &[String]) {
        if self.plan.is_none() || crate::net::sync::is_client(world) {
            return;
        }
        let dt = self.dt;
        self.stream(world);
        self.switches(world, dt);
        self.trains_make(world, dt);
        self.ferries_make(world, dt);
        self.displays(world, dt);
    }

    fn map_places(&mut self, world: &World) -> Vec<MapPlace> {
        let (Some(plan), Some(pi)) = (self.plan.as_ref(), self.planet) else { return vec![] };
        if self.map_places.is_none() {
            let pl = &world.planets[pi];
            let mut out = vec![];
            for s in &plan.sites {
                out.push(MapPlace { id: format!("mega:{}", s.id), name: s.name.clone(), kind: if s.kind == "industrial" { "industrial" } else { "megacity" }.into(),
                                    planet: pi, pos: v3::add(pl.center, v3::scl(s.d, pl.radius)), radius: s.r + 150.0 });
            }
            for p in &plan.ports {
                out.push(MapPlace { id: format!("port:{}", p.id), name: p.name.clone(), kind: "port".into(), planet: pi,
                                    pos: v3::add(pl.center, v3::scl(p.d, pl.radius)), radius: 200.0 });
            }
            self.map_places = Some(out);
        }
        self.map_places.clone().unwrap()
    }

    fn map_routes(&mut self, world: &World) -> Vec<MapRoute> {
        let (Some(plan), Some(pi)) = (self.plan.as_ref(), self.planet) else { return vec![] };
        if self.map_routes.is_none() {
            let pc = world.planets[pi].center;
            let thin = |pts: &[V3]| -> Vec<V3> {
                let step = if pts.len() > 300 { (pts.len() as f64 / 300.0).ceil() as usize } else { 1 };
                pts.iter().step_by(step).map(|p| v3::add(pc, *p)).collect()
            };
            let mut out = vec![];
            for ln in &plan.lines {
                let s = np::cumlen(&ln.p);
                let mut sts: Vec<&transit::Station> = ln.stations.iter().collect();
                sts.sort_by(|a, b| a.s.partial_cmp(&b.s).unwrap_or(std::cmp::Ordering::Equal));
                for k in 0..sts.len().saturating_sub(1) {
                    let (a, b) = (sts[k], sts[k + 1]);
                    if a.node == b.node {
                        continue;
                    }
                    let i0 = np::ss_left(&s, a.s).saturating_sub(1);
                    let i1 = (np::ss_left(&s, b.s) + 1).min(ln.p.len());
                    out.push(MapRoute { id: format!("rail:{}:{k}", ln.id), name: ln.name.clone(), kind: "rail".into(), a: Self::node_place(&a.node),
                                        b: Self::node_place(&b.node), planet: pi, pts: thin(&ln.p[i0..i1]) });
                }
            }
            for f in &plan.ferries {
                out.push(MapRoute { id: format!("ferry:{}", f.id), name: f.name.clone(), kind: "ferry".into(), a: format!("port:{}", f.a), b: format!("port:{}", f.b),
                                    planet: pi, pts: thin(&f.p) });
            }
            self.map_routes = Some(out);
        }
        self.map_routes.clone().unwrap()
    }

    fn map_detail(&mut self, _world: &World, place_id: &str) -> Option<Vec<String>> {
        let plan = self.plan.as_ref()?;
        let (mut lines, mut more) = (vec![], vec![]);
        if let Some(node) = place_id.strip_prefix("mega:") {
            let mut names: Vec<String> = plan.lines.iter().filter(|ln| ln.stations.iter().any(|st| st.node == node)).map(|ln| ln.name.clone()).collect();
            names.sort();
            names.dedup();
            if let Some(s) = plan.sites.iter().find(|s| s.id == node) {
                more = chronicle::lines(&chronicle::of_site(&s.id, s.kind, s.origin, &self.links(node), s.dock.is_some(), s.town.as_ref()));
            }
            for m in plan.malls.iter().filter(|m| m.site == node) {
                lines.push(format!("{}（出口 {}・店 {}）", m.name, m.shafts.len(), m.role.iter().filter(|u| **u == crate::land::region::decks::Use::House).count()));
            }
            if !names.is_empty() {
                let shown: Vec<&str> = names.iter().take(4).filter(|n| !n.is_empty()).map(|s| s.as_str()).collect();
                lines.push(format!("駅のある路線：{}{}", shown.join("、"), if names.len() > 4 { "ほか" } else { "" }));
            }
        } else if place_id.starts_with("port:") {
            let fs: Vec<String> = plan.ferries.iter().filter(|f| format!("port:{}", f.a) == place_id || format!("port:{}", f.b) == place_id).map(|f| f.name.clone()).collect();
            if !fs.is_empty() {
                lines.push(format!("フェリー：{}", fs.join("、")));
            }
        } else {
            return None;
        }
        lines.extend(more);
        Some(lines)
    }
}
