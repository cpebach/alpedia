//! 車両基地（X-100）：電車は屋根の太陽光で走るので、夜は路線沿いの車両基地で日の出を待つ。
//!
//! - 形：本線の横へ分かれ、また本線へ戻る 1 本の待避線（通り抜けられるので、どちら向きの電車もそのまま出ていける）と、
//!   止まる所を覆う車庫。複線では、始まり → 終わりの向きの線路の外側（右）に置き、その向きの電車だけが入る。
//! - 場所：本線が地上で、横の地面が平らで、駅・町・道・ほかの線路から離れた所（choose）。置けない路線は、終点の駅で夜を明かす。
//! - 分かれる所のレールは動かない。電車は、待避線を優先する印（rail の set_guide）で乗り分ける。

use std::collections::HashMap;

use serde_json::json;

use crate::core::buildkit::Vox;
use crate::core::paint::mats;
use crate::core::planet::Planet;
use crate::util::v3::{self, V3};

use super::build::{self, SEG_S, SINGLE_W};
use super::np;
use super::plan::{self as P, Plan, Town};
use super::trains::{self, Timeline, BERTH_GAP};
use super::transit::{self, Line};

/// 本線の真ん中から待避線の真ん中まで（m。単線・複線）
pub const OFF: (f64, f64) = (6.0, 8.0);
/// 本線から待避線へ寄っていく長さ（m）
pub const LEAD: f64 = 52.0;
/// 駅の真ん中から、待避線の端まで
const FROM_STATION: f64 = 110.0;
/// 本線の曲がりの半径の下限・横の地面までの深さの上限（m）
const MIN_R: f64 = 130.0;
const MAX_DROP: f64 = 8.0;
/// 続けて走ってよい時間の目安（秒）。これより間があくなら基地を増やす
const HOP: f64 = 1700.0;
/// 待避線の点の間（m）
const STEP: f64 = 6.0;

/// 車両基地 1 つ
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Yard {
    /// 路線の番号
    pub line: usize,
    pub id: String,
    /// 本線の、進む向きの右（+1）か左（-1）
    pub side: f64,
    /// 待避線の線路の始まりと終わりの、本線の点の番号
    pub a: usize,
    pub b: usize,
    /// 分かれ始める所・戻り終わる所・止まる所の真ん中（線路の始まりからの長さ m）
    pub s0: f64,
    pub s1: f64,
    pub mid: f64,
    /// 並べる編成の数
    pub slots: usize,
    /// 敷地の広さの段（depot.rs。0：車庫だけ、1：留置線・検修庫・事務所、2：さらに転車台と扇形庫）
    pub tier: u8,
}

/// 待避線の点（惑星ローカル。レールの上面の真ん中）・上・本線の線路からの横の距離（m）・本線に沿った長さ
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub p: Vec<V3>,
    pub u: Vec<V3>,
    pub w: Vec<f64>,
    pub s: Vec<f64>,
}

/// 本線の、待避線が分かれる線路の、真ん中からの横の距離
fn base(ln: &Line) -> f64 {
    if ln.single { 0.0 } else { P::TRACK_GAP }
}

fn off(ln: &Line) -> f64 {
    if ln.single { OFF.0 } else { OFF.1 }
}

/// 編成 n 本を並べる待避線の長さの半分（分かれ始める所から、止まる所の真ん中まで）
fn half(n: usize) -> f64 {
    LEAD + n as f64 * BERTH_GAP / 2.0
}

impl Yard {
    /// レールの優先の印（この文字が入った線路を優先する。路線の印 "-路線の id-" とは重ならない）
    pub fn guide(&self) -> String {
        format!("@{}@", self.id)
    }

    /// 待避線の点の並び
    pub fn path(&self, ln: &Line) -> Path {
        let s = np::cumlen(&ln.p);
        let t = np::gradient3(&ln.p);
        let right: Vec<V3> = (0..ln.p.len()).map(|i| np::unit(np::cross(ln.u[i], np::unit(t[i])))).collect();
        let (b, d) = (base(ln), off(ln));
        let mut out = Path::default();
        for i in self.a..=self.b {
            let n = if i == self.b { 1 } else { ((s[i + 1] - s[i]) / STEP).ceil().max(1.0) as usize };
            for k in 0..n {
                let f = k as f64 / n as f64;
                let j = (i + 1).min(self.b);
                let x = s[i] + (s[j] - s[i]) * f;
                let q = ((x - self.s0).min(self.s1 - x) / LEAD).clamp(0.0, 1.0);
                let w = (d - b) * 0.5 * (1.0 - (std::f64::consts::PI * q).cos());
                let r = np::unit(np::lerp(right[i], right[j], f));
                let q = np::madd(np::lerp(ln.p[i], ln.p[j], f), r, self.side * (b + w));
                out.p.push(q);
                out.u.push(np::unit(np::lerp(ln.u[i], ln.u[j], f)));
                out.w.push(w);
                out.s.push(x);
            }
        }
        out
    }

    /// 敷地の座標の枠：原点（待避線の道床の底。惑星ローカル）・外向き・上・線路に沿う向き（右手系）
    pub fn lot(&self, ln: &Line) -> (V3, V3, V3, V3) {
        let s = np::cumlen(&ln.p);
        let (p, t, _, r) = transit::frame_at(&ln.p, &ln.u, &s, self.mid);
        let q = np::madd(p, r, self.side * off(ln));
        let up = np::unit(q);
        let z = np::unit(np::madd(np::scl(t, self.side), up, -self.side * np::dot(t, up)));
        (np::madd(q, up, -build::RAIL_TOP), np::cross(up, z), up, z)
    }

    /// 点 k → k + 1 が車庫の中か
    pub fn shed(&self, q: &Path, k: usize) -> bool {
        (0.5 * (q.s[k] + q.s[k + 1]) - self.mid).abs() < self.slots as f64 * BERTH_GAP / 2.0
    }
}

/// 待避線の区切り 1 つの条件
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    /// 長さ（セル）
    pub n: i64,
    /// 区切りの始め・終わりの、本線の線路からの距離（m）
    pub w: (f64, f64),
    /// 本線の右（+1）か左（-1）・本線が 1 本か
    pub side: f64,
    pub single: bool,
    /// 地面までの深さ（m）
    pub drop: f64,
    pub shed: bool,
    /// 車庫のはしの区切りか（始め・終わり。妻の壁を付ける）
    pub end: (bool, bool),
    /// 案内の画面を付けるか
    pub sign: bool,
}

/// 車庫の案内の画面の名前と、車庫の屋根の段（セル）・外側の壁までの幅（セル）
pub const SIGN: &str = "車両基地の案内";
pub const ROOF: i64 = 14;
const WALK: i64 = 14;

/// 待避線の区切り 1 つのブロック（セル 0.5 m。並びは build::segment の単線と同じ。幅 SINGLE_W の真ん中が待避線）
pub fn piece(c: Piece) -> Vec<Vox> {
    let mut v: indexmap::IndexMap<[i64; 3], (String, Option<crate::util::Val>)> = Default::default();
    // 外側（本線の反対の側）を + とした列 → セルの x
    let col = |x: i64| if c.side > 0.0 { x } else { SINGLE_W - 1 - x };
    let base = if c.single { 0.0 } else { P::TRACK_GAP };
    let edge = if c.single { SINGLE_W } else { build::SEG_W } as f64 * SEG_S / 2.0;
    // 列 x の真ん中の、本線の真ん中からの距離（外側が +）
    let lat = |x: i64, z: i64| base + c.w.0 + (c.w.1 - c.w.0) * z as f64 / c.n.max(1) as f64 + (x as f64 + 0.5 - SINGLE_W as f64 / 2.0) * SEG_S;
    let main: &[f64] = if c.single { &[-0.75, 0.75] } else { &[-2.75, -1.25, 1.25, 2.75] };
    for z in 0..c.n {
        for x in 0..SINGLE_W {
            // 本線の道床・レールと重なる所は置かない
            if lat(x, z) > edge + 0.2 {
                v.insert([col(x), 0, z], ("rock".into(), None));
            }
            if (x == 3 || x == 6) && main.iter().all(|m| (lat(x, z) - m).abs() > 0.45) {
                v.insert([col(x), 2, z], ("steel".into(), Some(json!({"def": "rail", "dir": 4}))));
            }
            // 道床の外のレールの下の台
            if (x == 3 || x == 6) && v.contains_key(&[col(x), 2, z]) {
                v.insert([col(x), 1, z], ("steel".into(), None));
            }
        }
    }
    let deep = (c.drop / SEG_S).ceil().max(0.0) as i64;
    let leg = |v: &mut indexmap::IndexMap<[i64; 3], (String, Option<crate::util::Val>)>, x0: i64, x1: i64| {
        for y in 1..=deep {
            for x in x0..x1 {
                for z in 0..3.min(c.n) {
                    if lat(x, z) > edge + 0.2 {
                        v.insert([col(x), -y, z], ("concrete".into(), None));
                    }
                }
            }
        }
    };
    if deep > 0 {
        leg(&mut v, 3, 7);
    }
    if c.shed {
        if deep > 0 {
            leg(&mut v, WALK - 2, WALK + 1);
        }
        // 外側：電車の床と同じ高さの作業用のホームと、窓のある壁
        for z in 0..c.n {
            for x in SINGLE_W - 1..WALK {
                v.insert([col(x), 0, z], ("concrete".into(), None));
                v.insert([col(x), 4, z], ("concrete".into(), None));
            }
            for y in 0..5 {
                v.insert([col(SINGLE_W - 1), y, z], (if y == 4 { mats::ALU_YELLOW } else { "concrete" }.into(), None));
            }
            for y in 0..ROOF {
                let m = if y < 5 { "concrete#8d8a84" } else if (8..11).contains(&y) && z > 0 && z < c.n - 1 { "glass" } else if z % 2 == 0 { "aluminum#a9aaa4" } else { "aluminum#94958f" };
                v.insert([col(WALK), y, z], (m.into(), None));
            }
            // 切妻の屋根。棟に沿って、片側は明かり取り、片側は太陽光パネル
            for x in 0..=WALK {
                let q = x.min(WALK - x);
                let y = ROOF + q / 2;
                let inner = z > 0 && z < c.n - 1;
                let (m, d) = if inner && (3..=4).contains(&q) && x < WALK / 2 {
                    ("glass#9fd0dc", None)
                } else if inner && (3..=4).contains(&q) {
                    ("glass", Some(json!({"def": "solar_panel", "dir": 2})))
                } else {
                    ("aluminum#7f827f", None)
                };
                v.insert([col(x), y, z], (m.into(), d));
                if (c.end.0 && z == 0) || (c.end.1 && z == c.n - 1) {
                    for y in ROOF - 1..y {
                        v.insert([col(x), y, z], ("aluminum#a9aaa4".into(), None));
                    }
                }
            }
        }
        // 梁
        for x in 1..WALK {
            v.insert([col(x), ROOF - 1, 0], ("steel".into(), None));
        }
        // 本線の側は柱だけ（中が見える）
        for y in 0..ROOF {
            v.insert([col(0), y, 0], ("steel".into(), None));
        }
        // 屋根の太陽光パネルで昼に電池へためた電気で、明かりを点ける
        v.insert([col(WALK - 1), 5, 0], ("steel".into(), Some(json!({"def": "battery", "dir": 2, "name": "車庫のバッテリー", "state": {"charge": 1.0e7}}))));
        v.insert([col(8), ROOF - 1, 1], ("glass".into(), Some(json!({"def": "light", "dir": 3, "name": "車庫の明かり", "state": {"enabled": true}}))));
        if c.sign {
            v.insert([col(WALK - 1), 9, c.n / 2], ("steel".into(), Some(json!({"def": "computer", "dir": if c.side > 0.0 { 1 } else { 0 }, "name": SIGN}))));
        }
    }
    v.into_iter().map(|(k, (m, d))| (k, m, d)).collect()
}

/// よけるもの：点・そこから離す距離・持ち主の路線（その路線はよけない。NONE は誰でもよける）。40 m のマスに分けておく
struct Avoid {
    r: f64,
    cells: HashMap<[i32; 3], Vec<(V3, f64, usize)>>,
    big: Vec<(V3, f64)>,
}

const NONE: usize = usize::MAX;

const CELL: f64 = 40.0;

impl Avoid {
    fn key(&self, d: V3) -> [i32; 3] {
        d.map(|x| (x * self.r / CELL).floor() as i32)
    }
    fn add(&mut self, d: V3, m: f64, own: usize) {
        if m > CELL {
            self.big.push((d, m));
        } else {
            let k = self.key(d);
            self.cells.entry(k).or_default().push((d, m, own));
        }
    }
    /// 折れ線を 10 m おきの点にして足す
    fn line(&mut self, p: &[V3], m: f64, own: usize) {
        for w in p.windows(2) {
            let n = (P::angdist(w[0], w[1], self.r) / 10.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                self.add(np::unit(np::lerp(w[0], w[1], k as f64 / n as f64)), m, own);
            }
        }
    }
    fn hits(&self, d: V3, li: usize) -> bool {
        let k = self.key(d);
        self.big.iter().any(|x| P::angdist(x.0, d, self.r) < x.1)
            || (-1..=1).any(|x| (-1..=1).any(|y| (-1..=1).any(|z| {
                self.cells.get(&[k[0] + x, k[1] + y, k[2] + z]).map_or(false, |v| v.iter().any(|q| q.2 != li && P::angdist(q.0, d, self.r) < q.1))
            })))
    }
}

/// 路線 ln の 1 周の時刻表（昼夜なし）と、速さの上限
pub fn timeline(ln: &Line, r: f64) -> (Timeline, Vec<(f64, f64)>) {
    let stops: Vec<f64> = ln.stations.iter().map(|s| s.s).collect();
    let same: Vec<usize> = ln.stations.iter().enumerate().filter(|(_, s)| s.reverse).map(|(k, _)| k).collect();
    let lim = trains::limits(&ln.u, &ln.p, r, super::tier::of(ln.tier).vmax);
    (Timeline::new(stops, &same, &lim), lim)
}

/// 編成の数（単線は、すれ違えないので 1）
pub fn trains_of(ln: &Line) -> usize {
    if ln.single { 1 } else { trains::trains_for(ln.p.windows(2).map(|w| v3::dist(w[0], w[1])).sum()) as usize }
}

/// すべての路線の車両基地の場所を決める
pub fn choose(pl: &Planet, plan: &Plan, towns: &[Town]) -> Vec<Yard> {
    let r = pl.radius;
    let mut av = Avoid { r, cells: HashMap::new(), big: vec![] };
    for t in towns {
        av.add(np::unit(np::sub(t.x, pl.center)), P::town_edge(t).max(t.radius) + 20.0, NONE);
    }
    for s in &plan.sites {
        av.add(s.d, s.r + 20.0, NONE);
    }
    for x in &plan.roads {
        av.line(&x.d, x.half + 9.0, NONE);
    }
    for a in &plan.access {
        av.line(&a.p, 11.0, NONE);
    }
    for p in &plan.ports {
        av.add(p.d, 60.0, NONE);
    }
    // ほかの線路（同じ線路を分け合う所は除く）
    for (li, l) in plan.lines.iter().enumerate() {
        let d = np::units(&l.p);
        for (i, w) in d.windows(2).enumerate() {
            if l.kinds.get(i).map_or(true, |k| *k != transit::SHARED) {
                av.line(w, 20.0, li);
            }
        }
    }
    let mut out: Vec<Yard> = vec![];
    for (li, ln) in plan.lines.iter().enumerate() {
        if ln.stations.len() < 2 || ln.p.len() < 8 {
            continue;
        }
        let list = spots(pl, ln, li, &av);
        let got = pick(ln, li, r, &list);
        // 後の路線の基地と重ならないように
        for y in &got {
            av.line(&np::units(&y.path(ln).p), 25.0, NONE);
            let (o, x, _, z) = y.lot(ln);
            for i in 0..=(super::depot::X[y.tier as usize].1 / 12.0) as i64 {
                for k in -3..=3 {
                    av.add(np::unit(np::madd(np::madd(o, x, 12.0 * i as f64), z, 12.0 * k as f64)), 25.0, NONE);
                }
            }
        }
        out.extend(got);
    }
    out
}

/// 置ける場所：(止まる所の真ん中 s, 側, 始まりの点, 終わりの点, 悪さ, 敷地の段)
type Spot = (f64, f64, usize, usize, f64, u8);

fn spots(pl: &Planet, ln: &Line, li: usize, av: &Avoid) -> Vec<Spot> {
    let r = pl.radius;
    let n = ln.p.len();
    let s = np::cumlen(&ln.p);
    let bends = np::radii(&ln.u, r, 36.0);
    let su = np::cumarc(&ln.u, r);
    let mut out = vec![];
    let sides: &[f64] = if ln.single { &[1.0, -1.0] } else { &[1.0] };
    for &side in sides {
        let at = |x: f64| np::units(&P::offset_track(&ln.p, &ln.u, side * x));
        let d = off(ln);
        let mid = at(d);
        // 点ごとの、横の地面までの深さ（使えない所は無限大）
        let mut deep = vec![0.0f64; n];
        for x in [d - 2.5, d, d + 2.5, d + 5.0] {
            let (g, w) = P::ground(pl, &at(x));
            for i in 0..n {
                let top = np::norm(ln.p[i]);
                deep[i] = if w[i] > g[i] + 0.2 || g[i] > top - 0.3 { f64::INFINITY } else { deep[i].max(top - build::RAIL_TOP - g[i]) };
            }
        }
        for i in 0..n {
            let k = |j: usize| ln.kinds.get(j).map_or(false, |k| matches!(*k, transit::GROUND | transit::VIADUCT | transit::SHELF));
            let bad = !(k(i) || i == n - 1) || (i > 0 && !k(i - 1))
                || ln.stations.iter().any(|t| (t.s - s[i]).abs() < FROM_STATION)
                || deep[i] > MAX_DROP
                || av.hits(mid[i], li);
            if bad {
                deep[i] = f64::INFINITY;
            }
        }
        for (x, q) in &bends {
            if *q < MIN_R {
                let i = np::ss_right(&su, *x).clamp(1, n - 1);
                deep[i] = f64::INFINITY;
                deep[i - 1] = f64::INFINITY;
            }
        }
        let h = half(trains_of(ln));
        // 広い敷地：外側の地面が、敷地の上面より低く（埋もれない）、深すぎないか。よけるものも無いか
        let wide = |xs: &[f64], deepest: f64| -> Vec<bool> {
            let mut ok = vec![true; n];
            for x in xs {
                let q = at(d + x);
                let (g, w) = P::ground(pl, &q);
                for i in 0..n {
                    let low = np::norm(ln.p[i]) - build::RAIL_TOP + super::depot::TOP - g[i];
                    ok[i] &= low > 0.05 && low < deepest && w[i] <= g[i] + 0.2 && !av.hits(q[i], li);
                }
            }
            ok
        };
        let t1 = wide(&[6.0, 13.0, 20.0, 27.0, 34.0, 40.0], 6.0);
        let t2 = if t1.iter().any(|x| *x) { wide(&[48.0, 57.0, 66.0, 75.0, 84.0, 93.0], 9.0) } else { vec![false; n] };
        // 敷地は平らでまっすぐ：真ん中の接線からのずれが、横に 1.5 m・上下に 0.9 m まで
        let tier = |m: f64| -> u8 {
            let z = super::depot::Z + 2.0;
            let (i0, i1) = (np::ss_right(&s, m - z).max(1) - 1, np::ss_right(&s, m + z).min(n - 1));
            let (p, t, _, r) = transit::frame_at(&ln.p, &ln.u, &s, m);
            let up = np::unit(p);
            let flat = (i0..=i1).all(|i| {
                let q = np::sub(ln.p[i], p);
                np::dot(q, r).abs() < 1.5 && np::dot(q, up).abs() < 0.9 && np::dot(t, up).abs() < 0.03
            });
            if !flat || !t1[i0..=i1].iter().all(|x| *x) {
                0
            } else if t2[i0..=i1].iter().all(|x| *x) { 2 } else { 1 }
        };
        for a in 1..n {
            let m = s[a] + h + 1.0;
            let Some(b) = (a..n - 1).find(|&j| s[j] >= m + h + 1.0) else { break };
            let bad = deep[a - 1..=b + 1].iter().cloned().fold(0.0, f64::max);
            if bad.is_finite() {
                out.push((m, side, a, b, bad, tier(m)));
            }
        }
    }
    out
}

/// 置ける場所の中から、電車が続けて走る時間が HOP より短くなるように、1〜4 か所を選ぶ
fn pick(ln: &Line, li: usize, r: f64, list: &[Spot]) -> Vec<Yard> {
    if list.is_empty() {
        return vec![];
    }
    let (tl, _) = timeline(ln, r);
    let len = *np::cumlen(&ln.p).last().unwrap();
    // 広い敷地の取れる所を、1.5 km・2.5 km ほど遠くても選ぶ
    let cost = |x: &Spot, want: f64| (x.0 - want).abs() + 150.0 * x.4.min(4.0) - [0.0, 1500.0, 2500.0][x.5 as usize];
    let mut best: Option<(f64, Vec<Spot>)> = None;
    for n in 1..=4usize {
        let mut got: Vec<Spot> = vec![];
        for j in 0..n {
            let want = (j as f64 + 0.5) / n as f64 * len;
            let c = list.iter().filter(|x| got.iter().all(|g| (g.0 - x.0).abs() > 4.0 * half(trains_of(ln))))
                .min_by(|a, b| cost(a, want).total_cmp(&cost(b, want)));
            got.extend(c.copied());
        }
        // 続けて走るいちばん長い時間
        let mut t: Vec<f64> = got.iter().flat_map(|x| tl.passes(x.0)).filter(|p| ln.single || p.2 > 0).map(|p| p.0).collect();
        t.sort_by(f64::total_cmp);
        let gap = (0..t.len()).map(|i| if i + 1 < t.len() { t[i + 1] - t[i] } else { t[0] + tl.period - t[i] }).fold(0.0, f64::max);
        if !t.is_empty() && best.as_ref().map_or(true, |b| gap < b.0 - 60.0) {
            best = Some((gap, got));
        }
        if best.as_ref().map_or(false, |b| b.0 < HOP) {
            break;
        }
    }
    let mut got = best.map_or(vec![], |b| b.1);
    got.sort_by(|a, b| a.0.total_cmp(&b.0));
    let slots = trains_of(ln);
    got.into_iter().enumerate().map(|(k, (mid, side, a, b, _, tier))| {
        Yard { line: li, id: format!("{k}@{}", ln.id), side, a, b, s0: mid - half(slots), s1: mid + half(slots), mid, slots, tier }
    }).collect()
}
