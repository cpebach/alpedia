//! レールと車輪（本体の機能。MOD ではない）。担当：機器。
//!
//! - 線路（Track）：惑星ローカルの点の並び（レールの上面）。長さ s で位置・向きを引ける。
//!   プレイヤーが置いたレールのブロック（機器 "rail"）からも作るし、MOD（大都市圏など）が add_track で足すこともできる。
//! - 車輪（機器 "wheel"）は大きな円盤。物理で地面・レールの上を転がる（RailAddon の説明。A-53）。
//!   ローターの出力面の先に付けると駆動輪。レールの上ではレールに沿って走る（端と端がつながっている線路へは乗り継ぐ）。
//! - ローターの無い車輪のモーターの駆動には電気を使う（構築物のバッテリーから。力 × 速さ）。

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::core::construct::{Construct, Mode};
use crate::core::devices::{self, vox_center, vox_frame};
use crate::core::hooks::Addon;
use crate::core::planet::Planet;
use crate::core::world::World;
use crate::util::v3::{self, M3, V3};
use crate::util::val::num;
use crate::util::{Dict, ValExt};

/// 車輪の円盤の半径（ブロック。A-53）
pub const WHEEL_R: f64 = 1.0;
const TWO_PI: f64 = 2.0 * std::f64::consts::PI;
/// 地面・レールが支えるばね・減衰（1 kg あたり。3 Hz）
pub const K_N: f64 = (TWO_PI * 3.0) * (TWO_PI * 3.0);
pub const C_N: f64 = 2.0 * 0.7 * (TWO_PI * 3.0);
/// すべりの摩擦（地面・レール）
pub const MU_GROUND: f64 = 0.9;
pub const MU_RAIL: f64 = 0.35;
/// すべりを止める速さ（秒）
pub const TAU: f64 = 0.06;
/// レールの真上へ引き寄せる（フランジ。4 Hz）
pub const K_RAIL: f64 = (TWO_PI * 4.0) * (TWO_PI * 4.0);
pub const C_RAIL: f64 = 2.0 * 0.8 * (TWO_PI * 4.0);
/// 車軸をレールと直角にそろえる
pub const K_ALIGN: f64 = (TWO_PI * 2.0) * (TWO_PI * 2.0);
pub const C_ALIGN: f64 = 6.0;
/// 車輪の下がレールの上面からこの高さ（m）までならレールに乗る
pub const RAIL_CATCH_UP: f64 = 0.6;
/// 車輪がレールから浮いても、この高さ（m）まではフランジが横へ外れるのを止める。
/// 坂が急に下りへ変わる所では車輪が一瞬浮く。そこが曲線だと、案内が無ければ横へ流れて外れる
pub const RAIL_HOLD_UP: f64 = 0.4;
/// レールを選ぶ点（m²。小さい方に乗る）：今までの向きとの角度の sin² × これ。平面交差で、交わる線へ乗り移らない
const PICK_TURN: f64 = 4.0;
/// 同じく、高さの差の 2 乗 × これ
const PICK_H: f64 = 0.1;
/// 同じく、決められた路線（guide）でないレールに足す
const PICK_OTHER: f64 = 0.15;
/// 横のずれ（m）
pub const RAIL_CATCH_SIDE: f64 = 0.45;
/// 車止め（端から m・ばね・減衰）
pub const BUF: f64 = 0.3;
pub const K_BUF: f64 = 400.0;
pub const C_BUF: f64 = 45.0;
/// 転がり抵抗（重さ × 重力 × これ）
pub const ROLL: f64 = 0.003;
/// 何も押さずに走っているときのブレーキ（m/s²）
pub const BRAKE_A: f64 = 3.0;
/// 何も押していないとき、これより遅ければ止める（m/s）
pub const HOLD_V: f64 = 0.4;
/// 端と端がこれより近い線路は、つながっているとみなす（m）
pub const LINK: f64 = 1.2;
/// 乗れる構築物・レールのブロックを調べる間隔（秒）
pub const SCAN: f64 = 0.5;
/// 剛体の部分へ力を配る頂点の数の上限（A-55）
pub const SPREAD_MAX: usize = 512;

fn unit(v: V3) -> V3 {
    v3::scl(v, 1.0 / v3::norm(v).max(1e-12))
}

fn sign(x: f64) -> f64 {
    if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }
}

/// 線路 1 本。p：惑星ローカルのレールの上面の点、u：上向き（無ければ惑星の中心から外向き）
#[derive(Clone, Debug)]
pub struct Track {
    pub key: String,
    /// 惑星の番号
    pub planet: usize,
    pub name: String,
    pub p: Vec<V3>,
    pub u: Vec<V3>,
    /// 点ごとの始まりからの長さ
    pub s: Vec<f64>,
    pub length: f64,
    /// 区間ごとの向き
    pub t: Vec<V3>,
    /// 点の箱（惑星ローカル）
    pub lo: V3,
    pub hi: V3,
}

impl Track {
    pub fn new(key: &str, planet: usize, pts: Vec<V3>, ups: Option<Vec<V3>>, name: &str) -> Result<Track, String> {
        if pts.len() < 2 {
            return Err("線路には 2 点以上が要ります".into());
        }
        let u: Vec<V3> = ups.filter(|u| u.len() == pts.len()).unwrap_or_else(|| pts.clone()).into_iter().map(unit).collect();
        let mut s = vec![0.0];
        for k in 1..pts.len() {
            s.push(s[k - 1] + v3::dist(pts[k], pts[k - 1]));
        }
        let t: Vec<V3> = (1..pts.len()).map(|k| unit(v3::sub(pts[k], pts[k - 1]))).collect();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &pts {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        Ok(Track { key: key.into(), planet, name: name.into(), length: *s.last().unwrap(), p: pts, u, s, t, lo, hi })
    }

    fn seg(&self, s: f64) -> (usize, f64) {
        let s = s.clamp(0.0, self.length);
        // searchsorted(side="right") - 1
        let idx = self.s.partition_point(|x| *x <= s) as i64 - 1;
        let i = idx.clamp(0, self.p.len() as i64 - 2) as usize;
        let l = (self.s[i + 1] - self.s[i]).max(1e-9);
        (i, (s - self.s[i]) / l)
    }

    /// 長さ s の所の (点, 向き, 上向き)（惑星ローカル）
    pub fn at(&self, s: f64) -> (V3, V3, V3) {
        let (i, f) = self.seg(s);
        let p = v3::lerp(self.p[i], self.p[i + 1], f);
        let u = v3::lerp(self.u[i], self.u[i + 1], f);
        // 向き：区間のつなぎ目の近く（前後 3 m）はなめらかに
        let mut t = self.t[i];
        let l = self.s[i + 1] - self.s[i];
        let (d0, d1) = (f * l, (1.0 - f) * l);
        if d0 < 3.0 && i > 0 {
            let k = 0.5 + 0.5 * d0 / 3.0;
            t = unit(v3::add(v3::scl(self.t[i - 1], 1.0 - k), v3::scl(t, k)));
        } else if d1 < 3.0 && i < self.t.len() - 1 {
            let k = 0.5 + 0.5 * d1 / 3.0;
            t = unit(v3::add(v3::scl(self.t[i + 1], 1.0 - k), v3::scl(t, k)));
        }
        let u = unit(v3::sub(u, v3::scl(t, v3::dot(u, t))));
        (p, t, u)
    }

    /// 長さ s の所の (向き R（列が 右・上・前）, 点（世界）, 向き t（世界）)
    pub fn frame(&self, center: V3, s: f64) -> (M3, V3, V3) {
        let (p, t, u) = self.at(s);
        let r = unit(v3::cross(u, t));
        let m = [[r[0], u[0], t[0]], [r[1], u[1], t[1]], [r[2], u[2], t[2]]];
        (m, v3::add(center, p), t)
    }

    /// 世界の点 q にいちばん近い所の (s, 上へのずれ, 横のずれ)
    pub fn nearest(&self, center: V3, q: V3) -> (f64, f64, f64) {
        let ql = v3::sub(q, center);
        let mut best = (f64::INFINITY, 0usize, 0.0, [0.0; 3]);
        for i in 0..self.p.len() - 1 {
            let a = self.p[i];
            let ab = v3::sub(self.p[i + 1], a);
            let t = (v3::dot(v3::sub(ql, a), ab) / v3::dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
            let c = v3::madd(a, ab, t);
            let d = v3::dist(ql, c);
            if d < best.0 {
                best = (d, i, t, c);
            }
        }
        let (_, i, t, c) = best;
        let s = self.s[i] + t * (self.s[i + 1] - self.s[i]);
        let (_, tt, u) = self.at(s);
        let off = v3::sub(ql, c);
        let up = v3::dot(off, u);
        let side = v3::norm(v3::sub(v3::sub(off, v3::scl(u, up)), v3::scl(tt, v3::dot(off, tt))));
        (s, up, side)
    }

    /// 両端（世界）
    pub fn ends(&self, center: V3) -> (V3, V3) {
        (v3::add(center, self.p[0]), v3::add(center, *self.p.last().unwrap()))
    }
}

/// 構築物 c のレールのブロック（番号 rail_ids）→ 線路の点の並び（世界）のリスト。
///
/// 隣り合うレール（26 近傍）は、どちらかのレールの向きの軸に沿ってずれていればつながる（曲がり角・段もつながる）。
/// 枝分かれ（3 本以上）の所で切る。
pub fn tracks_from_voxels(c: &Construct, pc: V3, rail_ids: &[usize]) -> Vec<Vec<V3>> {
    let cells: Vec<[i64; 3]> = rail_ids.iter().map(|&i| c.cells[i]).collect();
    if cells.is_empty() {
        return vec![];
    }
    let cen: Vec<V3> = rail_ids.iter().map(|&i| vox_center(c, i)).collect();
    let fr: Vec<M3> = rail_ids.iter().map(|&i| vox_frame(c, i)).collect();
    let s = c.size;
    let axis: Vec<usize> = rail_ids.iter().map(|&i| (c.devs[i].as_ref().map_or(0, |d| d.dir) / 2).min(2)).collect();
    let at: HashMap<[i64; 3], usize> = cells.iter().enumerate().map(|(k, c)| (*c, k)).collect();
    let mut nb: Vec<Vec<usize>> = vec![vec![]; cells.len()];
    for (k, cell) in cells.iter().enumerate() {
        for dx in -1..=1i64 {
            for dy in -1..=1i64 {
                for dz in -1..=1i64 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let Some(&j) = at.get(&[cell[0] + dx, cell[1] + dy, cell[2] + dz]) else { continue };
                    if j <= k {
                        continue;
                    }
                    let dd = [dx, dy, dz];
                    if dd[axis[k]] != 0 || dd[axis[j]] != 0 {
                        // 同じ軸の真横に並んだ 2 本（複線）はつながない
                        let diag = dd.iter().map(|v| v.abs()).sum::<i64>() > 1;
                        if diag && dd[axis[k]] == 0 && dd[axis[j]] == 0 {
                            continue;
                        }
                        // 斜めでも、間の角にレールがあればそちらを通る（元は角のブロックと三角につながり、枝分かれとして切れていた）
                        if diag && (0..3).any(|a| {
                            if dd[a] == 0 {
                                return false;
                            }
                            let mut m = *cell;
                            m[a] += dd[a];
                            at.contains_key(&m) || {
                                let mut m2 = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                                m2[a] -= dd[a];
                                at.contains_key(&m2)
                            }
                        }) {
                            continue;
                        }
                        nb[k].push(j);
                        nb[j].push(k);
                    }
                }
            }
        }
    }
    let top = |k: usize| v3::madd(cen[k], unit(v3::sub(cen[k], pc)), s / 2.0);
    let mut seen_e: HashSet<(usize, usize)> = HashSet::new();
    let mut out = vec![];
    let ekey = |a: usize, b: usize| (a.min(b), a.max(b));
    let starts: Vec<usize> = (0..cells.len()).filter(|&k| nb[k].len() != 2).chain(0..cells.len()).collect();
    for a in starts {
        for bi in 0..nb[a].len() {
            let b = nb[a][bi];
            if seen_e.contains(&ekey(a, b)) {
                continue;
            }
            let mut path = vec![a, b];
            seen_e.insert(ekey(a, b));
            while nb[*path.last().unwrap()].len() == 2 {
                let last = *path.last().unwrap();
                let prev = path[path.len() - 2];
                let Some(&nxt) = nb[last].iter().find(|&&x| x != prev) else { break };
                let e = ekey(last, nxt);
                if seen_e.contains(&e) {
                    break;
                }
                seen_e.insert(e);
                path.push(nxt);
            }
            let mut pts: Vec<V3> = path.iter().map(|&k| top(k)).collect();
            // 端のブロックの外側の面まで延ばす
            let n = pts.len();
            let d0 = unit(v3::sub(pts[0], pts[1]));
            let d1 = unit(v3::sub(pts[n - 1], pts[n - 2]));
            let first = v3::madd(pts[0], d0, s / 2.0);
            let last = v3::madd(pts[n - 1], d1, s / 2.0);
            pts.insert(0, first);
            pts.push(last);
            out.push(pts);
        }
    }
    for k in 0..cells.len() {
        if nb[k].is_empty() {
            let a = fr[k][axis[k]];
            let p = top(k);
            out.push(vec![v3::madd(p, a, -s / 2.0), v3::madd(p, a, s / 2.0)]);
        }
    }
    out
}

/// 車輪の情報
#[derive(Clone, Debug)]
pub struct WheelInfo {
    pub i: usize,
    /// 車軸の向き（dir）
    pub wdir: usize,
    /// ローターの番号と、ローターの軸の向き（dir）
    pub rot: Option<usize>,
    pub rdir: Option<usize>,
    pub drive: f64,
    pub vmax: f64,
    pub power: f64,
}

/// 車輪の下のレール
#[derive(Clone, Debug)]
struct OnRail {
    track: usize,
    s: f64,
    h: f64,
    side: f64,
    tt: V3,
    n: V3,
    rr: V3,
}

/// レールに乗っている構築物の線路（いちばん前の車輪）
#[derive(Clone, Debug)]
pub struct Riding {
    pub key: String,
    pub s: f64,
    pub v: f64,
}

/// 部分ごとにかける力：(点と力, 回す力, 車軸)
type Load = (Vec<(V3, V3)>, V3, Option<V3>);

/// 車輪の物理（A-53）：車輪のブロックは大きな円盤（半径 WHEEL_R ブロック）。毎ティック、車輪ごとに地面かレールとの
/// 当たりを調べ、支える力（ばね）・前後の力（駆動・ブレーキ・転がり）・横すべりを止める力を、車輪のブロックにかける。
/// - ローターの出力面の先の車輪は駆動輪：ローターが回る速さで回り、地面（レール）との間のすべりで車を押す（トルクの上限まで）。
///   座って W/S を押すと、駆動輪のローターを前（操縦席の向き）へ回す。離すとローターが止まり、車輪も止まる（ブレーキ）。
/// - ローターの無い車輪は、パラメーター drive の力のモーターつき（座って W/S）か、自由に転がる。
/// - レールのブロック（と MOD の線路）の上では、レールを優先して通る：車輪をレールの真上に引き寄せ、車軸をレールと直角に保つ。
///   端がつながっていないレールの端では止まる（車止め）。車輪を E で触ると、レールに乗らない／また乗る。
#[derive(Default)]
pub struct RailAddon {
    /// MOD が足した線路
    pub ext: IndexMap<String, Track>,
    /// レールのブロックから作った線路
    pub vox: IndexMap<String, Track>,
    vox_ver: HashMap<String, u64>,
    /// アクチュエーターのある構築物のレールの置き場所（5 cm 単位の和）：動いたら線路を作り直す（分岐器。A-57）
    vox_pose: HashMap<String, i64>,
    /// レールに乗っている車輪のある構築物 ID → 線路
    pub riding: HashMap<String, Riding>,
    t: f64,
    cache: HashMap<String, (u64, Vec<WheelInfo>)>,
    gcache: HashMap<String, (u64, Option<Vec<usize>>)>,
    vcache: HashMap<String, (u64, Mode, HashMap<usize, Vec<usize>>)>,
    links: HashMap<(String, usize), Option<(String, f64, bool)>>,
    prev: HashMap<(String, usize), f64>,
    scanned: bool,
    /// 構築物 ID → 車輪ごとの、前のティックに乗っていたレール（key）と向き（世界）
    ahead: HashMap<String, Vec<Option<(String, V3)>>>,
    /// 構築物 ID → 優先して乗るレールの key に入っている文字（MOD が決める。電車の路線）
    guide: HashMap<String, String>,
    driving: HashSet<(String, usize)>,
    /// 構築物 ID → (前の向き（世界）, 速さ m/s（符号つき）, 時刻)：MOD が決める走り方（電車。A-55）
    cruise: HashMap<String, (V3, f64, f64)>,
}

fn center_of(planets: &[Planet], k: usize) -> V3 {
    planets.get(k).map_or([0.0; 3], |p| p.center)
}

fn rotor_busy(c: &Construct, rot: usize) -> bool {
    c.devs[rot].as_ref().map_or(false, |d| (d.state.f("angle_target", 0.0) - d.state.f("angle", 0.0)).abs() > 1e-6)
}

impl RailAddon {
    pub fn new() -> RailAddon {
        RailAddon::default()
    }

    // ------------------------------------------------------------------ 線路
    /// 線路を足す（pts は惑星ローカル）。同じ key は置き換える
    pub fn add_track(&mut self, key: &str, planet: usize, pts: Vec<V3>, ups: Option<Vec<V3>>, name: &str) -> Result<&Track, String> {
        let tr = Track::new(key, planet, pts, ups, name)?;
        self.ext.insert(key.to_string(), tr);
        self.links.clear();
        Ok(&self.ext[key])
    }

    pub fn remove_track(&mut self, key: &str) {
        self.ext.shift_remove(key);
        self.links.clear();
    }

    pub fn tracks(&self) -> Vec<&Track> {
        self.ext.values().chain(self.vox.values()).collect()
    }

    pub fn track(&self, key: &str) -> Option<&Track> {
        self.ext.get(key).or_else(|| self.vox.get(key))
    }

    /// レールのブロックのある構築物から線路を作り直す（形が変わった物だけ）
    fn scan_rails(&mut self, world: &World) {
        let mut seen = HashSet::new();
        for (cid, c) in &world.constructs {
            let ids = devices::dev_ids(c, "rail");
            if ids.is_empty() {
                continue;
            }
            seen.insert(cid.clone());
            // アクチュエーターで動くレール（ヒンジで振る分岐器など）は、置き場所が変わったときも作り直す
            let pose = if devices::dev_ids(c, "actuator").is_empty() {
                None
            } else {
                Some(ids.iter().map(|&i| {
                    let q = vox_center(c, i);
                    q.iter().map(|x| (x * 20.0).round() as i64).sum::<i64>()
                }).fold(0i64, |a, b| a.wrapping_add(b)))
            };
            if self.vox_ver.get(cid) == Some(&c.version) && pose.map_or(true, |p| self.vox_pose.get(cid) == Some(&p)) {
                continue;
            }
            self.vox_ver.insert(cid.clone(), c.version);
            if let Some(p) = pose {
                self.vox_pose.insert(cid.clone(), p);
            }
            self.links.clear();
            let pre = format!("v:{cid}:");
            self.vox.retain(|k, _| !k.starts_with(&pre));
            let Some(pl) = world.nearest_planet(vox_center(c, ids[0])) else { continue };
            let pc = world.planets[pl].center;
            for (n, pts) in tracks_from_voxels(c, pc, &ids).into_iter().enumerate() {
                let key = format!("v:{cid}:{n}");
                let local = pts.iter().map(|p| v3::sub(*p, pc)).collect();
                if let Ok(t) = Track::new(&key, pl, local, None, "") {
                    self.vox.insert(key, t);
                }
            }
        }
        let gone: Vec<String> = self.vox_ver.keys().filter(|k| !seen.contains(*k)).cloned().collect();
        for cid in gone {
            self.vox_ver.remove(&cid);
            self.vox_pose.remove(&cid);
            self.links.clear();
            let pre = format!("v:{cid}:");
            self.vox.retain(|k, _| !k.starts_with(&pre));
        }
    }

    /// 車輪の情報（形が変わったときだけ作り直す）
    fn wheels(&mut self, c: &Construct) -> Vec<WheelInfo> {
        if let Some((v, w)) = self.cache.get(&c.id) {
            if *v == c.version {
                return w.clone();
            }
        }
        let by_b: HashMap<usize, (usize, usize)> = c.rotors.iter().map(|r| (r.b, (r.a, r.d))).collect();
        let mut out = vec![];
        for i in devices::dev_ids(c, "wheel") {
            let p = c.dev_def(i).map(devices::params_of).cloned().unwrap_or_default();
            let ra = by_b.get(&i).copied();
            // ローターの先の車輪の軸はローターの軸（見た目の円盤も同じ）
            let wd = ra.map(|r| r.1).unwrap_or_else(|| c.devs[i].as_ref().map_or(4, |d| d.dir));
            out.push(WheelInfo {
                i,
                wdir: wd,
                rot: ra.map(|r| r.0),
                rdir: ra.map(|r| r.1),
                drive: p.f("drive", 30000.0),
                vmax: p.f("max_speed", 30.0),
                power: p.f("power", 120000.0),
            });
        }
        self.cache.insert(c.id.clone(), (c.version, out.clone()));
        out
    }

    /// 点 x（世界。線路の真ん中・レールの上面）の横 side m・上下 up m の中にレールのブロックの線路があるか（A-55）
    pub fn rail_near(&self, world: &World, x: V3, side: f64, up: f64) -> bool {
        for tr in self.vox.values() {
            let pc = center_of(&world.planets, tr.planet);
            let lo = v3::add(pc, v3::sub(tr.lo, [2.0; 3]));
            let hi = v3::add(pc, v3::add(tr.hi, [2.0; 3]));
            if (0..3).any(|a| x[a] < lo[a] || x[a] > hi[a]) {
                continue;
            }
            let (s, h, sd) = tr.nearest(pc, x);
            if sd < side && h.abs() < up && -0.2 <= s && s <= tr.length + 0.2 {
                return true;
            }
        }
        false
    }

    /// 車輪のまわり（8 m）に箱が重なる線路（自分のレールは除く）
    fn near_tracks(&self, planets: &[Planet], cid: &str, cen: &[V3]) -> Vec<&Track> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in cen {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        let mine = format!("v:{cid}:");
        self.tracks()
            .into_iter()
            .filter(|t| {
                let c = center_of(planets, t.planet);
                let hit = !(0..3).any(|a| hi[a] - c[a] + 8.0 < t.lo[a] || lo[a] - c[a] - 8.0 > t.hi[a]);
                hit && !t.key.starts_with(&mine)
            })
            .collect()
    }

    /// 車輪の真ん中 X ごとの下のレール。当てはまる線分のうち、横に一番近く、今までの向き ahead に沿う物。
    /// 向きを見ないと、平面交差で交わる線のレールへ乗り移って外れる。guide：優先するレールの key に入っている文字
    fn on_rails(tracks: &[&Track], planets: &[Planet], xs: &[V3], r: f64, ahead: &[Option<(String, V3)>], guide: Option<&str>) -> Vec<Option<OnRail>> {
        let mut best: Vec<Option<(f64, OnRail)>> = vec![None; xs.len()];
        for (k, x) in xs.iter().enumerate() {
            for (j, tr) in tracks.iter().enumerate() {
                let c = center_of(planets, tr.planet);
                let other = if guide.map_or(false, |g| !tr.key.contains(g)) { PICK_OTHER } else { 0.0 };
                // 同じ線路・自分の路線の中の曲がり角では、向きが変わってよい
                let own = guide.map_or(false, |g| tr.key.contains(g));
                let from = ahead.get(k).and_then(|x| x.as_ref()).filter(|x| !own && x.0 != tr.key).map(|x| x.1);
                for g in 0..tr.p.len() - 1 {
                    let a = tr.p[g];
                    let ab = v3::sub(tr.p[g + 1], a);
                    let l2 = v3::dot(ab, ab).max(1e-12);
                    let mw = v3::add(v3::madd(a, ab, 0.5), c);
                    let reach = (l2.sqrt() * 0.5 + 3.0).powi(2);
                    let dd = v3::sub(*x, mw);
                    if v3::dot(dd, dd) >= reach {
                        continue;
                    }
                    let q = v3::sub(*x, c);
                    let rel = v3::sub(q, a);
                    let t = (v3::dot(rel, ab) / l2).clamp(0.0, 1.0);
                    let off = v3::sub(rel, v3::scl(ab, t));
                    let s = tr.s[g] + t * (tr.s[g + 1] - tr.s[g]);
                    let tj = tr.t[g];
                    let mut u = v3::lerp(tr.u[g], tr.u[g + 1], t);
                    u = v3::sub(u, v3::scl(tj, v3::dot(u, tj)));
                    u = v3::scl(u, 1.0 / v3::norm(u).max(1e-12));
                    let h = v3::dot(off, u);
                    let lat = v3::sub(v3::sub(off, v3::scl(u, h)), v3::scl(tj, v3::dot(off, tj)));
                    let side = v3::norm(lat);
                    let ok = -0.3 * r < h && h < r + RAIL_CATCH_UP && side <= RAIL_CATCH_SIDE && s >= -0.2 && s <= tr.length + 0.2;
                    if !ok {
                        continue;
                    }
                    let turn = from.map_or(0.0, |d| 1.0 - v3::dot(d, tj).powi(2));
                    let along = v3::dot(off, tj);
                    let sc = side * side + along * along + PICK_H * (h - r).powi(2) + PICK_TURN * turn + other;
                    if best[k].as_ref().map_or(true, |b| sc < b.0) {
                        let rv = unit(v3::cross(u, tj));
                        best[k] = Some((sc, OnRail { track: j, s, h, side: v3::dot(off, rv), tt: tj, n: u, rr: rv }));
                    }
                }
            }
        }
        best.into_iter().map(|b| b.map(|x| x.1)).collect()
    }

    /// 線路 key の端（0：始まり・1：終わり）につながる線路：(線路, 乗る所の s, 向きが逆か) か None。
    /// 線路が変わるまで覚えておく
    fn next(&mut self, planets: &[Planet], key: &str, end: usize) -> Option<(String, f64, bool)> {
        let k = (key.to_string(), end);
        if let Some(r) = self.links.get(&k) {
            return r.clone();
        }
        let r = self.next_find(planets, key, end);
        self.links.insert(k, r.clone());
        r
    }

    fn next_find(&self, planets: &[Planet], key: &str, end: usize) -> Option<(String, f64, bool)> {
        let tr = self.track(key)?;
        let e = tr.ends(center_of(planets, tr.planet));
        let p = if end == 0 { e.0 } else { e.1 };
        for o in self.tracks() {
            if o.key == tr.key {
                continue;
            }
            let (a, b) = o.ends(center_of(planets, o.planet));
            if v3::dist(a, p) < LINK {
                return Some((o.key.clone(), 0.0, end == 0));
            }
            if v3::dist(b, p) < LINK {
                return Some((o.key.clone(), o.length, end == 1));
            }
        }
        None
    }

    /// つながっていない端の車止め：端から BUF m より先へ出ようとすると押し戻す（加速度）
    fn buffer(&mut self, planets: &[Planet], key: &str, length: f64, s: f64, v: f64) -> f64 {
        let mut a = 0.0;
        // 減衰は両向き（跳ね返らない）
        if s < BUF && self.next(planets, key, 0).is_none() {
            a += K_BUF * (BUF - s) - C_BUF * v;
        }
        if s > length - BUF && self.next(planets, key, 1).is_none() {
            a -= K_BUF * (s - (length - BUF)) + C_BUF * v;
        }
        a
    }

    // ------------------------------------------------------------------ ローター
    /// ローターの回る速さ（rad/s。前のティックからの角度の変化）
    fn rotor_rate(&mut self, cid: &str, rot: usize, rs: &Dict, dt: f64) -> f64 {
        let a = rs.f("angle", 0.0);
        let key = (cid.to_string(), rot);
        let a0 = self.prev.get(&key).copied().unwrap_or(a);
        self.prev.insert(key, a);
        (a - a0).to_radians() / dt.max(1e-6)
    }

    /// MOD が構築物 cid の駆動輪で走らせる（電車。A-55）：前の向き fwd（世界）へ速さ v m/s（負なら後ろへ。0 は止める）。
    /// 時刻 t（ワールドの時刻）。1 秒より古い指示は使わない（毎ティック呼ぶ）
    pub fn cruise(&mut self, cid: &str, fwd: V3, v: f64, t: f64) {
        self.cruise.insert(cid.to_string(), (fwd, v, t));
    }

    /// 構築物 cid の車輪が優先して乗るレール：key に part を含む物（電車の路線）。平面交差・合流で、ほかの路線へ入らない
    pub fn set_guide(&mut self, cid: &str, part: &str) {
        if self.guide.get(cid).map_or(true, |g| g != part) {
            self.guide.insert(cid.to_string(), part.to_string());
        }
    }

    /// cruise の指示：駆動輪のローターを、速さ v で fwd へ進む回り方で回し続ける（0 なら止める）
    #[allow(clippy::too_many_arguments)]
    fn cruise_rotor(&mut self, c: &mut Construct, rot: usize, ax: V3, n: V3, fwd: V3, v: f64, rdir: usize, r: f64) {
        let key = (c.id.clone(), rot);
        let m = v3::scl(vox_frame(c, rot)[rdir / 2], if rdir % 2 == 0 { 1.0 } else { -1.0 });
        let Some(rs) = c.devs[rot].as_mut().map(|d| &mut d.state) else { return };
        if v.abs() < 0.05 {
            if self.driving.contains(&key) {
                let a = rs.f("angle", 0.0);
                rs.insert("angle_target".into(), num(a));
                self.driving.remove(&key);
            }
            return;
        }
        let fw = v3::cross(ax, n);
        let sg = (if v3::dot(fw, fwd) >= 0.0 { 1.0 } else { -1.0 }) * (if v3::dot(m, ax) >= 0.0 { 1.0 } else { -1.0 });
        let spd = (v.abs() / r.max(1e-6)).to_degrees();
        rs.insert("rot_speed".into(), num(spd));
        let a = rs.f("angle", 0.0);
        rs.insert("angle_target".into(), num(a + sign(v) * sg * (spd * 0.25).max(10.0)));
        self.driving.insert(key);
    }

    /// 座って W/S：駆動輪のローターを、車が操縦席の前（後ろ）へ進む向きに回し続ける。離すと止める
    #[allow(clippy::too_many_arguments)]
    fn drive_rotor(&mut self, c: &mut Construct, rot: usize, thr: f64, ax: V3, n: V3, sfwd: V3, rdir: usize) {
        let key = (c.id.clone(), rot);
        let m = v3::scl(vox_frame(c, rot)[rdir / 2], if rdir % 2 == 0 { 1.0 } else { -1.0 });
        let Some(rs) = c.devs[rot].as_mut().map(|d| &mut d.state) else { return };
        if thr == 0.0 {
            if self.driving.contains(&key) {
                let a = rs.f("angle", 0.0);
                rs.insert("angle_target".into(), num(a));
                self.driving.remove(&key);
            }
            return;
        }
        let fw = v3::cross(ax, n);
        // 車が前へ進むには、車輪は軸のまわりに (ax×n)·前 の符号で回る。ローターの軸と車輪の軸の向きの違いも入れる
        let sg = (if v3::dot(fw, sfwd) >= 0.0 { 1.0 } else { -1.0 }) * (if v3::dot(m, ax) >= 0.0 { 1.0 } else { -1.0 });
        let spd = rs.f("rot_speed", 90.0);
        let a = rs.f("angle", 0.0);
        rs.insert("angle_target".into(), num(a + thr * sg * (spd * 0.25).max(10.0)));
        self.driving.insert(key);
        c.wake(false);
    }

    // ------------------------------------------------------------------ 電気
    fn has_power(c: &Construct) -> bool {
        let bats = devices::dev_ids(c, "battery");
        if !bats.is_empty() {
            return bats.iter().any(|&i| c.devs[i].as_ref().map_or(false, |d| d.state.f("charge", 0.0) > 1.0));
        }
        c.powered
    }

    fn use_power(c: &mut Construct, mut joules: f64) {
        for i in devices::dev_ids(c, "battery") {
            let Some(d) = c.devs[i].as_mut() else { continue };
            let ch = d.state.f("charge", 0.0);
            let take = ch.min(joules);
            d.state.insert("charge".into(), num(ch - take));
            joules -= take;
            if joules <= 0.0 {
                break;
            }
        }
    }

    /// ボクセルごとの部分の番号（アクチュエーターで分かれる）か None（1 つ）
    fn groups(&mut self, c: &Construct) -> Option<Vec<usize>> {
        if c.rotors.is_empty() {
            return None;
        }
        if let Some((v, g)) = self.gcache.get(&c.id) {
            if *v == c.version {
                return g.clone();
            }
        }
        let g = Some(c.art_groups());
        self.gcache.insert(c.id.clone(), (c.version, g.clone()));
        g
    }

    /// 部分ごとに、点にかかる力と回す力を、その部分の頂点へ剛体と同じように分けてかける（推進機と同じ。A-53）。
    /// 車軸をそろえる回す力には、その部分の回り（車輪の軸のまわり以外）を止める減衰も入れる
    fn apply(&mut self, c: &mut Construct, groups: &Option<Vec<usize>>, loads: &IndexMap<usize, Load>) {
        use nalgebra::{Matrix3, Vector3};
        let fresh = self.vcache.get(&c.id).map_or(true, |e| e.0 != c.version || e.1 != c.mode);
        if fresh {
            self.vcache.insert(c.id.clone(), (c.version, c.mode, HashMap::new()));
        }
        let parts = &mut self.vcache.get_mut(&c.id).unwrap().2;
        if c.force.len() < c.pos.len() {
            c.force.resize(c.pos.len(), [0.0; 3]);
        }
        let nvox = c.pos.len() / 8;
        let vec3 = |a: V3| Vector3::new(a[0], a[1], a[2]);
        for (part, (pts, tau_al, axle)) in loads {
            let vs = parts.entry(*part).or_insert_with(|| {
                let mut vs: Vec<usize> = match groups {
                    None => (0..c.pos.len()).collect(),
                    Some(g) => (0..nvox).filter(|&v| g.get(v) == Some(part)).flat_map(|v| (0..8).map(move |k| 8 * v + k)).collect(),
                };
                if matches!(c.mode, Mode::Art | Mode::Rigid) && vs.len() > SPREAD_MAX {
                    // 剛体の部分は、同じ合力と回す力なら どの頂点に配っても同じ（大きな車体で重かった。A-55）
                    let n = vs.len();
                    vs = (0..SPREAD_MAX).map(|k| vs[((k as f64) * (n - 1) as f64 / (SPREAD_MAX - 1) as f64) as usize]).collect();
                }
                vs
            });
            if vs.is_empty() {
                continue;
            }
            let m: Vec<f64> = vs.iter().map(|&v| c.mass.get(v).copied().unwrap_or(0.0)).collect();
            let mt: f64 = m.iter().sum();
            if mt <= 0.0 {
                continue;
            }
            let mut com = [0.0; 3];
            for (q, &v) in vs.iter().enumerate() {
                com = v3::madd(com, c.pos[v], m[q]);
            }
            com = v3::scl(com, 1.0 / mt);
            let r: Vec<Vector3<f64>> = vs.iter().map(|&v| vec3(v3::sub(c.pos[v], com))).collect();
            let mut sm = Matrix3::zeros();
            for (q, x) in r.iter().enumerate() {
                sm += x * x.transpose() * m[q];
            }
            let inertia = Matrix3::identity() * (sm.trace() + 1e-6) - sm;
            let iinv = inertia.pseudo_inverse(1e-15).unwrap_or_else(|_| Matrix3::zeros());
            let mut fs = Vector3::zeros();
            let mut tau = vec3(*tau_al);
            if let Some(ax) = axle {
                let axv = vec3(*ax);
                let mut l = Vector3::zeros();
                for (q, &v) in vs.iter().enumerate() {
                    l += r[q].cross(&vec3(c.vel.get(v).copied().unwrap_or([0.0; 3]))) * m[q];
                }
                let mut w = iinv * l;
                w -= axv * w.dot(&axv); // 車輪の軸のまわり（坂の上り下り）は止めない
                tau -= inertia * w * C_ALIGN; // 回りの減衰
            }
            for (p, f) in pts {
                fs += vec3(*f);
                tau += vec3(v3::sub(*p, com)).cross(&vec3(*f));
            }
            let alpha = iinv * tau;
            for (q, &v) in vs.iter().enumerate() {
                let a = fs / mt + alpha.cross(&r[q]);
                for k in 0..3 {
                    c.force[v][k] += m[q] * a[k];
                }
            }
        }
    }

    /// 構築物 1 つの車輪の 1 ティック
    fn step(&mut self, world: &mut World, cid: &str, info: &[WheelInfo], dt: f64, riding: &mut HashMap<String, Riding>) {
        // ---- ワールドを読む所（構築物を変える前に） ----
        let seated = world.seated_in(cid);
        let keys = if seated { world.keys_for(cid) } else { HashSet::new() };
        let thr = if seated { (if keys.contains("w") { 1.0 } else { 0.0 }) - (if keys.contains("s") { 1.0 } else { 0.0 }) } else { 0.0 };
        let mut cr = self.cruise.get(cid).copied();
        if let Some(x) = cr {
            if (world.time - x.2).abs() > 1.0 {
                self.cruise.remove(cid); // 決めてもらえなくなった
                cr = None;
            }
        }
        {
            let c = world.constructs.get_mut(cid).unwrap();
            if let Some(x) = cr {
                if x.1.abs() > 0.05 && c.asleep {
                    c.wake(true);
                }
            }
            let busy = info.iter().any(|w| w.rot.map_or(false, |r| rotor_busy(c, r)));
            if c.asleep && thr == 0.0 && !busy {
                return; // 止まって眠っている（起こさない）
            }
        }
        let c = &world.constructs[cid];
        let sfwd = if seated {
            devices::dev_ids(c, "seat").first().map(|&i| {
                let d = c.devs[i].as_ref().map_or(4, |d| d.dir);
                v3::scl(vox_frame(c, i)[d / 2], if d % 2 == 0 { 1.0 } else { -1.0 })
            })
        } else {
            None
        };
        let cen: Vec<V3> = info.iter().map(|w| vox_center(c, w.i)).collect();
        let vw: Vec<V3> = info.iter().map(|w| {
            let mut s = [0.0; 3];
            for k in 0..8 {
                s = v3::add(s, c.vel.get(8 * w.i + k).copied().unwrap_or([0.0; 3]));
            }
            v3::scl(s, 1.0 / 8.0)
        }).collect();
        let Some(pl) = world.nearest_planet(cen[0]) else { return };
        let r = WHEEL_R * c.size;
        let g: Vec<V3> = cen.iter().map(|p| world.gravity(*p)).collect();
        let up: Vec<V3> = g.iter().map(|x| v3::neg(unit(*x))).collect();
        let m_w = c.mass.iter().sum::<f64>().max(1.0) / info.len() as f64;
        // 地面：真ん中と横 2 か所の距離から、面の向きを出す
        let t1: Vec<V3> = up.iter().map(|u| unit(v3::cross(*u, if u[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }))).collect();
        let t2: Vec<V3> = up.iter().zip(&t1).map(|(u, t)| v3::cross(*u, *t)).collect();
        let hh = 0.3;
        let mut q: Vec<V3> = cen.clone();
        q.extend(cen.iter().zip(&t1).map(|(p, t)| v3::madd(*p, *t, hh)));
        q.extend(cen.iter().zip(&t2).map(|(p, t)| v3::madd(*p, *t, hh)));
        let sd = world.planets[pl].sdf(&q);
        let nw = info.len();
        let all_off = info.iter().all(|w| c.devs[w.i].as_ref().map_or(false, |d| d.state.b("off", false)));
        let rails: Vec<Option<(String, f64, OnRail)>> = {
            let tracks = if all_off { vec![] } else { self.near_tracks(&world.planets, cid, &cen) };
            let no = vec![];
            Self::on_rails(&tracks, &world.planets, &cen, r, self.ahead.get(cid).unwrap_or(&no), self.guide.get(cid).map(|s| s.as_str()))
                .into_iter()
                .map(|o| o.map(|o| (tracks[o.track].key.clone(), tracks[o.track].length, o)))
                .collect()
        };
        self.ahead.insert(cid.to_string(), rails.iter().map(|o| o.as_ref().map(|x| (x.0.clone(), x.2.tt))).collect());
        let groups = self.groups(c);
        // ---- 構築物を変える所 ----
        let World { constructs, planets, .. } = world;
        let c = constructs.get_mut(cid).unwrap();
        let mut loads: IndexMap<usize, Load> = IndexMap::new();
        let mut used_j = 0.0;
        let mut has_power: Option<bool> = None;
        for (k, w) in info.iter().enumerate() {
            let ax = unit(vox_frame(c, w.i)[w.wdir / 2]);
            let off = c.devs[w.i].as_ref().map_or(false, |d| d.state.b("off", false));
            // ---- 当たり：レールか地面 ----
            let rail = if off { None } else { rails[k].as_ref() };
            let (pen, mu, n) = match rail {
                Some((_, _, o)) => (r - o.h, MU_RAIL, o.n),
                None => {
                    let (d0, d1, d2) = (sd[k], sd[nw + k], sd[2 * nw + k]);
                    let n = unit(v3::sub(v3::sub(up[k], v3::scl(t1[k], (d1 - d0) / hh)), v3::scl(t2[k], (d2 - d0) / hh)));
                    (r - d0, MU_GROUND, n)
                }
            };
            if let (Some(rot), Some(rdir)) = (w.rot, w.rdir) {
                if let Some(x) = cr {
                    self.cruise_rotor(c, rot, ax, n, x.0, x.1, rdir, r);
                } else if seated {
                    if let Some(sf) = sfwd {
                        self.drive_rotor(c, rot, thr, ax, n, sf, rdir);
                    }
                }
            }
            // 浮いている車輪は支えも前後の力も無いが、レールのすぐ上なら横の案内だけは残る
            let hop = pen <= 0.0 && rail.is_some() && pen > -RAIL_HOLD_UP;
            if (pen <= 0.0 && !hop) || pen > 2.5 * r {
                continue;
            }
            let part = groups.as_ref().map_or(0, |g| g.get(w.rot.unwrap_or(w.i)).copied().unwrap_or(0));
            let ld = loads.entry(part).or_insert_with(|| (vec![], [0.0; 3], None));
            let mut f = [0.0; 3];
            let vn = v3::dot(vw[k], n);
            let fn_ = if hop { 0.0 } else { (m_w * (K_N * pen - C_N * vn)).max(0.0) };
            f = v3::madd(f, n, fn_);
            let fw = v3::cross(ax, n);
            if v3::dot(fw, fw) < 1e-12 {
                ld.0.push((cen[k], f));
                continue;
            }
            let fw = unit(fw); // 前（車軸と面に直角）
            let lat = unit(v3::sub(ax, v3::scl(n, v3::dot(ax, n)))); // 横（車軸の向き）
            let v_f = v3::dot(vw[k], fw);
            let v_l = v3::dot(vw[k], lat);
            let fmax = mu * fn_;
            // ---- 前後の力 ----
            let f_long = if let (Some(rot), Some(rdir)) = (w.rot, w.rdir) {
                let rs = c.devs[rot].as_ref().map(|d| d.state.clone()).unwrap_or_default();
                let tq = crate::core::actuator::act_torque(&rs);
                if tq == 0.0 {
                    -sign(v_f) * ROLL * fn_ // トルク 0：自由に転がる
                } else {
                    let w_rot = self.rotor_rate(cid, rot, &rs, dt); // rad/s（ローターの軸のまわり）
                    let m_ax = v3::scl(vox_frame(c, rot)[rdir / 2], if rdir % 2 == 0 { 1.0 } else { -1.0 });
                    let w_w = w_rot * if v3::dot(m_ax, ax) >= 0.0 { 1.0 } else { -1.0 }; // 車輪の軸のまわり
                    let slip = v_f - w_w * r; // 接地点のすべり（ω×(-Rn) = -ωR (ax×n)）
                    let lim = if tq.is_finite() { fmax.min(tq / r) } else { fmax };
                    (-slip * m_w / TAU).clamp(-lim, lim)
                }
            } else {
                let mut fl = -sign(v_f) * ROLL * fn_;
                if thr != 0.0 && sfwd.is_some() {
                    if has_power.is_none() {
                        has_power = Some(Self::has_power(c));
                    }
                    if has_power == Some(true) {
                        let sg = if v3::dot(fw, sfwd.unwrap()) >= 0.0 { 1.0 } else { -1.0 };
                        let mut fd = thr * sg * w.drive;
                        if v_f.abs() > 0.5 && fd * v_f > 0.0 {
                            fd = sign(fd) * fd.abs().min(w.power / v_f.abs());
                        }
                        if v_f.abs() >= w.vmax && fd * v_f > 0.0 {
                            fd = 0.0;
                        }
                        fd = fd.clamp(-fmax, fmax);
                        fl += fd;
                        used_j += (fd * v_f).abs() * dt + 50.0 * dt / nw as f64;
                    }
                } else if thr == 0.0 && (!seated || v_f.abs() < HOLD_V) {
                    // 止める（降りている・何も押さずにゆっくり）：止まっている車は坂でも動かない
                    fl = (-v_f * m_w / TAU - v3::dot(g[k], fw) * m_w).clamp(-fmax, fmax);
                } else if thr == 0.0 {
                    // 何も押さずに走っている：ゆっくりブレーキ（BRAKE_A m/s² まで）
                    let lim = fmax.min(BRAKE_A * m_w);
                    fl = (-v_f * m_w / TAU).clamp(-lim, lim);
                }
                fl
            };
            f = v3::madd(f, fw, f_long);
            // ---- 横 ----
            if let Some((key, length, o)) = rail {
                // レールに引き寄せる（フランジ）・車軸をレールと直角に・つながっていない端の車止め
                f = v3::madd(f, o.rr, (-K_RAIL * o.side - C_RAIL * v3::dot(vw[k], o.rr)) * m_w);
                let tgt = v3::scl(o.rr, if v3::dot(ax, o.rr) >= 0.0 { 1.0 } else { -1.0 });
                ld.1 = v3::madd(ld.1, v3::cross(ax, tgt), K_ALIGN * m_w * r * r);
                ld.2 = Some(ax);
                let vt = v3::dot(vw[k], o.tt);
                let b = self.buffer(planets, key, *length, o.s, vt);
                f = v3::madd(f, o.tt, b * m_w);
                if !riding.contains_key(cid) || k == 0 {
                    riding.insert(cid.to_string(), Riding { key: key.clone(), s: o.s, v: vt });
                }
            } else {
                f = v3::madd(f, lat, (-v_l * m_w / TAU).clamp(-fmax, fmax));
            }
            ld.0.push((cen[k], f));
        }
        if used_j > 0.0 {
            Self::use_power(c, used_j);
        }
        if !loads.is_empty() {
            self.apply(c, &groups, &loads);
        }
    }
}

impl Addon for RailAddon {
    fn name(&self) -> &str {
        "rail"
    }
    crate::addon_any!();

    fn interact_device(&mut self, world: &mut World, cid: &str, i: usize) -> Option<String> {
        let c = world.constructs.get_mut(cid)?;
        let t = c.dev_type(i)?.to_string();
        let name = c.devs[i].as_ref().map(|d| d.name.clone()).unwrap_or_default();
        if t == "rail" {
            let nm = if name.is_empty() { "レール".to_string() } else { name };
            let pre = format!("v:{cid}:");
            let p = vox_center(c, i);
            for (k, tr) in &self.vox {
                if k.starts_with(&pre) {
                    let (_, up, side) = tr.nearest(center_of(&world.planets, tr.planet), p);
                    if side < 1.0 && up.abs() < 1.0 {
                        return Some(format!("{nm}: 線路 {:.0} m", tr.length));
                    }
                }
            }
            return Some(format!("{nm}: つながっていません（向きの矢印の方へ並べてください）"));
        }
        if t != "wheel" {
            return None;
        }
        // 構築物の車輪をまとめて切り替える（1 つだけ乗っていても車はレールから外れないので）
        let on = c.devs[i].as_ref().map_or(false, |d| d.state.b("off", false));
        for j in devices::dev_ids(c, "wheel") {
            if let Some(d) = c.devs[j].as_mut() {
                if on {
                    d.state.remove("off");
                } else {
                    d.state.insert("off".into(), serde_json::Value::Bool(true));
                }
            }
        }
        c.wake(true); // 止まって眠っていても、すぐ乗る
        if on {
            return Some("車輪: レールに乗ります（レールの上ではレールに沿って走る）".into());
        }
        self.riding.remove(cid);
        Some("車輪: レールに乗りません（E でまた乗る）".into())
    }

    fn before_physics(&mut self, world: &mut World, dt: f64) -> HashSet<String> {
        self.t += dt;
        if self.t >= SCAN || !self.scanned {
            self.t = 0.0;
            self.scanned = true;
            self.scan_rails(world);
            self.ahead.retain(|k, _| world.constructs.contains_key(k));
            self.guide.retain(|k, _| world.constructs.contains_key(k));
            // 車輪・つながりの記録：同じ ID で別の形の物が作り直されたとき、古い記録を使うと車輪がレールから外れる
            self.cache.retain(|k, _| world.constructs.contains_key(k));
            self.gcache.retain(|k, _| world.constructs.contains_key(k));
            self.vcache.retain(|k, _| world.constructs.contains_key(k));
        }
        let mut riding = HashMap::new();
        let ids: Vec<String> = world.constructs.keys().cloned().collect();
        for cid in ids {
            let Some(c) = world.constructs.get(&cid) else { continue };
            if devices::anchored(c) {
                continue;
            }
            let info = self.wheels(c);
            if info.is_empty() {
                continue;
            }
            self.step(world, &cid, &info, dt, &mut riding);
        }
        self.riding = riding;
        HashSet::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_at_and_nearest() {
        let t = Track::new("a", 0, vec![[0.0, 10.0, 0.0], [10.0, 10.0, 0.0], [20.0, 10.0, 0.0]], None, "").unwrap();
        assert!((t.length - 20.0).abs() < 1e-9);
        let (p, d, u) = t.at(5.0);
        assert!(v3::dist(p, [5.0, 10.0, 0.0]) < 1e-9);
        assert!(v3::dist(d, [1.0, 0.0, 0.0]) < 1e-9);
        assert!(v3::dist(u, [0.0, 1.0, 0.0]) < 1e-6);
        let (s, up, side) = t.nearest([0.0; 3], [12.0, 10.5, 0.3]);
        assert!((s - 12.0).abs() < 1e-9);
        assert!((up - 0.5).abs() < 1e-6);
        assert!((side - 0.3).abs() < 1e-6);
        let (m, w, _) = t.frame([1.0, 0.0, 0.0], 0.0);
        assert!(v3::dist(w, [1.0, 10.0, 0.0]) < 1e-9);
        assert!((v3::det(&m) - 1.0).abs() < 1e-6);
        assert!(Track::new("b", 0, vec![[0.0; 3]], None, "").is_err());
    }

    #[test]
    fn links_and_buffer() {
        let mut r = RailAddon::new();
        r.add_track("a", 0, vec![[0.0, 10.0, 0.0], [10.0, 10.0, 0.0]], None, "").unwrap();
        r.add_track("b", 0, vec![[10.5, 10.0, 0.0], [20.0, 10.0, 0.0]], None, "").unwrap();
        let pls: Vec<Planet> = vec![];
        assert_eq!(r.next(&pls, "a", 1).map(|x| x.0), Some("b".to_string()));
        assert!(r.next(&pls, "a", 0).is_none());
        // つながっていない端は押し戻す・つながっている端は何もしない
        assert!(r.buffer(&pls, "a", 10.0, 0.1, 0.0) > 0.0);
        assert_eq!(r.buffer(&pls, "a", 10.0, 9.9, 0.0), 0.0);
        r.remove_track("b");
        assert!(r.next(&pls, "a", 1).is_none());
    }
}
