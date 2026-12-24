//! 交通網の計画：大都市圏の場所と、街・村・農場・港・鉱山・工業地帯・住宅地を線路と道路で結び、
//! ほかの大陸とは港どうしをフェリーで結ぶ。惑星と seed から毎回同じ結果になる（セーブには入れない）。
//!
//! - 計画の格子：惑星の表面にほぼ等間隔（GRID m）の点を並べ、となり合う点を結ぶ（pairs_within）。
//! - 陸の道筋：格子の上で、建設費の一番安い道（A*）を探し、なめらかにして STEP m ごとの点にする（カーブ）。
//!   高さは地形をならして坂の上限で抑え、区間ごとに 地面・高架・橋（水の上）・切り通し・トンネル・張り出した線路 に分ける。
//! - 大陸：陸の点だけでつながったまとまり。違う大陸の間は線路を引かず、港どうしをフェリーでつなぐ。
//!
//! 線の網（network）は network.rs。

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use crate::core::planet::Planet;
use crate::util::val::Name;
use crate::util::v3::{self, M3, V3};

use super::build;
use super::np::{self, acos_c, add, ang, cross, dot, madd, norm, scl, sub, unit};
use super::plan::{self as P, Site, Town};
use super::tier;

pub const GRID: f64 = 420.0;
pub const BRIDGE_MAX: f64 = 900.0;
pub const FERRY_DEPTH: f64 = 4.0;
pub const SEA_STEP: f64 = 40.0;
pub const TOWN_GAP: f64 = 14.0;
pub const TOWN_COST: f64 = 25.0;
pub const CLIMB_COST: f64 = 22.0;
pub const WATER_COST: f64 = 6.0;
pub const SMOOTH_ITERS: usize = 80;
pub const BENCH_SIDE: f64 = 7.0;
pub const HIGH_SPAN: f64 = 600.0;
pub const HIGH_MAX: f64 = 220.0;
pub const VIADUCT_MAX: f64 = 50.0;
pub const MAX_DEPTH: f64 = 260.0;
pub const EARTH_SCALE: f64 = 14.0;
pub const STEEP_COST: f64 = 150.0;
pub const GRADE_SLACK: f64 = 1.3;
pub const ALT_COST: f64 = 1.0 / 500.0;
pub const GROUND: &str = "ground";
pub const VIADUCT: &str = "viaduct";
pub const BRIDGE: &str = "bridge";
pub const CUT: &str = "cut";
pub const TUNNEL: &str = "tunnel";
pub const SHELF: &str = "shelf";
pub const SHARED: &str = "shared";
pub const SHELF_SLOPE: f64 = 0.12;
pub const SHELF_DEV: f64 = 9.0;
pub const BRIDGE_REACH: f64 = 600.0;
pub const BRIDGE_MIN: f64 = 60.0;
pub const BRIDGE_STEP: f64 = 10.0;
pub const BRIDGE_GAP: f64 = 20.0;
pub const BRIDGE_GRADE: f64 = 0.7;
pub const BRIDGE_LAND: f64 = 60.0;
pub const BRIDGE_BEARINGS: usize = 48;
pub const BRIDGE_APART: f64 = 30.0;
pub const BRIDGE_TRIES: usize = 4;
pub const BRIDGE_TARGETS: usize = 3;
pub const DESC_STEP: f64 = 12.0;
pub const DESC_TURN: f64 = 6.0;
pub const DESC_TURNS: usize = 9;
pub const DESC_PURSUE: f64 = 250.0;
pub const DESC_GRADE: f64 = 0.9;
pub const DESC_RIM: f64 = 15.0;
pub const DESC_IN: f64 = 4.0;
pub const DESC_AIR: f64 = 40.0;
pub const DESC_DEEP: f64 = 90.0;
pub const DESC_BAD: usize = 30;
pub const DESC_FIND: f64 = 1200.0;
pub const DESC_MAX: f64 = 30000.0;
pub const DESC_LAND: f64 = 4.0;
pub const DESC_BELOW: f64 = 40.0;
pub const DESC_DONE: f64 = 12.0;
pub const DESC_GRID: f64 = 1500.0;
pub const DESC_WIN: i64 = 60;
pub const DESC_WIN_USE: f64 = 30.0;
pub const DESC_GRIDS: usize = 16;
pub const DESC_GRID_SNAP: f64 = 1000.0;
pub const DESC_CELL: f64 = 12.0;
pub const DESC_BIN: f64 = 10.0;
pub const DESC_REACH: f64 = 150.0;
pub const BORE_R: f64 = 5.2;
pub const BORE_UP: f64 = 2.6;
pub const VIADUCT_CLEAR: f64 = 3.0;
pub const TUNNEL_COVER: f64 = 7.5;
pub const CUT_ABOVE: f64 = 0.3;

pub const FINE: f64 = 30.0;
pub const FINE_MAX: f64 = 30000.0;
pub const FINE_GREED: f64 = 1.2;
pub const FINE_MARGIN: f64 = 1500.0;
pub const FINE_SIDE: f64 = 2500.0;
pub const FINE_STEEP: f64 = 400.0;
pub const FINE_GRADE: f64 = 0.85;
pub const FINE_REACH: f64 = 120.0;
pub const FINE_RELAX: usize = 12;
pub const UNKINK_BEND: f64 = 4.5;
pub const UNKINK_ITERS: usize = 300;
pub const LANDMARK_MIN: usize = 3;
pub const TALL_FROM: f64 = 30.0;
pub const TALL_COST: f64 = 5.0;

pub const STOP_END: f64 = 62.0;
/// これより急に折れる所（折り返し）は点を抜いてなくす（度）
pub const SPIKE_BEND: f64 = 30.0;
/// 駅の前後で線路を地面の高さにそろえる長さ（m。駅の真ん中から）
pub const STATION_FLAT: f64 = 70.0;
/// 駅の両側の地面の差がこれより大きければ、駅は谷側へ張り出す（m）
pub const STATION_LEDGE: f64 = 2.5;
pub const BEND_WINDOW: f64 = 250.0;
pub const MERGE_BEND: f64 = 14.0;
pub const MERGE_DOT: f64 = 0.5;
pub const ACCESS_MIN: f64 = 40.0;
pub const ACCESS_GRID: f64 = 500.0;
pub const ACCESS_STEP: f64 = 6.0;
pub const ACCESS_OUT: f64 = 11.0;
pub const DOWN_MIN: f64 = 2.0;
pub const DOWN_MAX: f64 = 200.0;
pub const DOWN_LEG: i64 = 16;
pub const STATION_GUIDE: f64 = 70.0;
pub const STATION_CUT_R: f64 = 7.0;
pub const STATION_CUT_UP: f64 = 4.0;
pub const STATION_CUT_X: f64 = 4.0;
pub const STAIR_W: f64 = 3.0;
pub const STAIR_X: f64 = 9.0;
pub const STAIR_RISE: f64 = 0.5;
pub const PIER_LEN: f64 = 70.0;
pub const TOWN_PIER_Z: f64 = 30.0;

/// 駅
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Station {
    pub node: String,
    pub name: String,
    /// 線路の真ん中に沿った長さ
    pub s: f64,
    pub terminal: bool,
    /// スイッチバックで折り返す駅（A-41）
    pub reverse: bool,
    /// 折り返した後の同じ駅（建物は 1 つ）
    pub alias: bool,
    /// 掘る所 (a, b, 半径)（惑星ローカル）
    pub cavern: Vec<(V3, V3, f64)>,
    /// 地上・高架の駅から地面へ下りる階段：(向き ±1, 長さ m, 柱 [(セル, 下へのセルの数)])（A-45）
    pub down: Vec<(f64, f64, Vec<(i64, i64)>)>,
    /// 斜面の駅：谷側（右 +1・左 -1）へホームを張り出す。0 は平らな所
    pub ledge: i64,
}

/// 路線
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Line {
    pub id: String,
    pub a: String,
    pub b: String,
    pub name: String,
    pub nodes: Vec<String>,
    pub stations: Vec<Station>,
    /// レールの真ん中の点（惑星ローカル）
    pub p: Vec<V3>,
    /// 点ごとの上（地表の向き）
    pub u: Vec<V3>,
    pub ground: Vec<f64>,
    pub water: Vec<f64>,
    #[serde(deserialize_with = "crate::util::val::names")]
    pub kinds: Vec<Name>,
    pub side: Vec<[f64; 2]>,
    pub fine: bool,
    pub town: bool,
    /// 谷を渡る橋の点・崖に沿って下る棚の点（A-56。無ければ空）
    pub span: Vec<bool>,
    pub ledge: Vec<bool>,
    pub bridge: bool,
    pub via: bool,
    /// 直線と曲線の組に直した線（駅の所はまっすぐ）
    pub fit: bool,
    pub tracks: [Vec<V3>; 2],
    pub switchback: Vec<usize>,
    /// 規格（tier：1 高速幹線・2 地方線・3 軽便鉄道）
    pub tier: u8,
    /// 単線（街・村などへの線）。電車は 1 編成で、終点ではその場で折り返す
    pub single: bool,
    /// 複線の終点の分岐器（始まりの側・終わりの側。A-57）：Some(a) は点 a → a + 2 の 2 区間
    pub sw: [Option<usize>; 2],
}

/// 終点の駅の真ん中から分岐器のかかとまでの最短（m）：電車（約 60 m）が全部ホームの 1 本の線に入る
pub const TERM_CLEAR: f64 = 36.0;
/// 複線の終点の駅の真ん中から、平らでまっすぐに残す長さ（m）。分岐器（TERM_CLEAR の先の点から約 24 m）の先まで。
/// 分岐器の途中で坂や曲線が始まると、レールの先が合わず、電車が外れる。先頭が曲線に入る前に、
/// 最後の車両が分岐器を抜けるように、編成（約 60 m）の分も足す
pub const TERM_LEVEL: f64 = 130.0;

/// 1 点でこれより折れる角（度）は丸める。24 m おきの点で半径 160 m なら 8.6 度
const CORNER: f64 = 9.0;
/// 丸めた後の 1 点の折れの目安（度）
const CORNER_STEP: f64 = 6.0;

/// 線路の角を、短い区間の曲線に丸める。半径は前後 36 m で測るので、1 点だけの 27 度の折れは「半径 76 m」として通ってしまい、
/// そこで車輪がレールを横切って外れた。駅の前後 40 m は動かさない
pub fn round_corners(pl: &Planet, ln: &mut Line) {
    let n = ln.p.len();
    if n < 3 {
        return;
    }
    let s = np::cumlen(&ln.p);
    let bend = np::bends_deg(&ln.p);
    let sharp = |i: usize| i > 0 && i < n - 1 && bend[i - 1] > CORNER && ln.stations.iter().all(|t| (t.s - s[i]).abs() > 40.0);
    if !(0..n).any(sharp) {
        return;
    }
    // 点・もとの点の番号・角ごとに縮んだ長さ
    let (mut p, mut src, mut cut) = (vec![], vec![], vec![]);
    for i in 0..n {
        if !sharp(i) {
            p.push(ln.p[i]);
            src.push(i);
            continue;
        }
        let (l0, l1) = (s[i] - s[i - 1], s[i + 1] - s[i]);
        let t = 0.45 * l0.min(l1);
        let c = ln.p[i];
        let a = v3::lerp(c, ln.p[i - 1], t / l0);
        let b = v3::lerp(c, ln.p[i + 1], t / l1);
        let m = (bend[i - 1] / CORNER_STEP).ceil().max(2.0) as usize;
        let from = p.len();
        for k in 0..=m {
            let x = k as f64 / m as f64;
            p.push(v3::lerp(v3::lerp(a, c, x), v3::lerp(c, b, x), x));
            src.push(i);
        }
        cut.push((s[i], 2.0 * t - np::cumlen(&p[from..]).last().unwrap()));
    }
    for st in &mut ln.stations {
        st.s -= cut.iter().filter(|c| c.0 < st.s).map(|c| c.1).sum::<f64>();
    }
    ln.u = p.iter().map(|x| unit(*x)).collect();
    (ln.ground, ln.water) = P::ground(pl, &ln.u);
    ln.side = side_ground(pl, &ln.u);
    for f in [&mut ln.span, &mut ln.ledge] {
        if !f.is_empty() {
            *f = src.iter().map(|&i| f[i]).collect();
        }
    }
    // 橋の端の角では、足した点が崖の縁の中に入ることがある。そこは橋でなく、切り通し・トンネルとして掘る
    for (i, x) in ln.span.iter_mut().enumerate() {
        *x &= ln.ground[i] <= norm(p[i]) + CUT_ABOVE;
    }
    let some = |f: &[bool]| (!f.is_empty()).then(|| f.to_vec());
    ln.kinds = kinds(&p, &ln.ground, &ln.water, build::RAIL_TOP, Some(&ln.side), some(&ln.span).as_deref(), some(&ln.ledge).as_deref());
    ln.p = p;
}

/// 複線の終点（A-57）：ホームの所は 1 本の線（真ん中）にし、その先の区間に分岐器を置く。
/// 着いた電車は分岐器で 1 本の線に入って止まり、分岐器を出発の線へ切り替えてから、来た方へ戻る（横へずらさない）。
/// 単線は 2 本とも真ん中
pub fn terminal_switches(ln: &mut Line) {
    ln.sw = [None, None];
    let n = ln.p.len();
    if ln.single {
        let t = P::offset_track(&ln.p, &ln.u, 0.0);
        ln.tracks = [t.clone(), t];
        return;
    }
    if ln.stations.len() < 2 || n < 4 {
        return;
    }
    let s = np::cumlen(&ln.p);
    let (s0, s1) = (ln.stations[0].s, ln.stations.last().unwrap().s);
    let i = (0..n.saturating_sub(2)).find(|&i| s[i] >= s0 + TERM_CLEAR);
    let j = (2..n).rev().find(|&j| s[j] <= s1 - TERM_CLEAR).map(|j| j - 2);
    let (Some(i), Some(j)) = (i, j) else { return };
    if i + 3 > j {
        return;
    }
    // 分岐器の 2 区間は、振れるレールのまっすぐな向きに合わせて横へ寄せていく
    let ramp = |a: usize, x: f64| ((x - s[a]) / (s[a + 2] - s[a]).max(1e-9)).clamp(0.0, 1.0);
    let w: Vec<f64> = (0..n).map(|k| P::TRACK_GAP * ramp(i, s[k]).min(1.0 - ramp(j, s[k]))).collect();
    let wm: Vec<f64> = w.iter().map(|x| -x).collect();
    ln.tracks = [P::offset_track_w(&ln.p, &ln.u, &w), P::offset_track_w(&ln.p, &ln.u, &wm)];
    ln.sw = [Some(i), Some(j)];
}

/// 駅の長さ（m）と、線路が真ん中の 1 本か
pub fn station_shape(ln: &Line, si: usize) -> (i64, bool) {
    let full = build::STATION_LEN;
    if ln.single {
        return (full, true);
    }
    let s = np::cumlen(&ln.p);
    let st = &ln.stations[si];
    let heel = if si == 0 { ln.sw[0].map(|i| s[i]) } else if si == ln.stations.len() - 1 { ln.sw[1].map(|j| s[j + 2]) } else { None };
    match heel {
        Some(h) => {
            let l = ((2.0 * ((h - st.s).abs() - 3.0)) as i64 / 2 * 2).clamp(64, full);
            (l, true)
        }
        None => (full, false),
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Port {
    pub id: String,
    pub name: String,
    pub d: V3,
    pub out: V3,
    pub cont: i64,
    pub deep: usize,
    pub town: bool,
    /// 使っている着く所の番号の範囲（桟橋の先の横木の長さ）
    pub berths: (i32, i32),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Ferry {
    pub id: String,
    pub a: String,
    pub b: String,
    pub name: String,
    pub p: Vec<V3>,
    pub u: Vec<V3>,
    /// 向かい合う船が右へ寄ってすれ違える広さがあるか
    pub wide: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Access {
    pub node: String,
    pub line: String,
    pub p: Vec<V3>,
}

/// 結ぶ所（大都市圏の場所・街）
#[derive(Clone, Debug)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub d: V3,
    pub r: f64,
    pub kind: String,
    pub mega: bool,
    /// 規模（人口・資源の目安。路線の規格を決める）
    pub size: f64,
    /// 駅を置く、中心からの距離（m）。鉄道が来た頃の町の縁の外（docs/都市と交通の生成アルゴリズム.md の 5.3）
    pub sta: f64,
    /// 駅前通りを引く先（中心からの距離 m。町の中の道が始まる所）
    pub edge: f64,
}

/// 鉄道が来た頃の町の半径（今の半径に対する割合）と、その縁から駅までの距離（m）：小さな村・いちばん大きい町
pub const OLD_TOWN: f64 = 0.5;
pub const STATION_OUT: (f64, f64) = (100.0, 180.0);

// ---------------------------------------------------------------------------
// 計画の格子
// ---------------------------------------------------------------------------
pub struct Grid {
    pub r: f64,
    pub d: Vec<V3>,
    pub h: Vec<f64>,
    pub wl: Vec<f64>,
    pub water: Vec<bool>,
    pub depth: Vec<f64>,
    pub nb_a: Vec<usize>,
    pub nb_b: Vec<usize>,
    pub start: Vec<usize>,
    pub length: Vec<f64>,
    land: std::sync::OnceLock<Vec<i64>>,
    pub earth: Vec<f64>,
    pub wet_mid: Vec<bool>,
    pub depth_mid: Vec<f64>,
}

#[derive(PartialEq)]
struct Q(f64, usize);
impl Eq for Q {}
impl PartialOrd for Q {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Q {
    /// 小さい (重み, 番号) から出す（heapq と同じ）
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal).then(o.1.cmp(&self.1))
    }
}

impl Grid {
    pub fn new(pl: &Planet) -> Grid {
        let r = pl.radius;
        let n = (4.0 * std::f64::consts::PI * r * r / (GRID * GRID)).clamp(2000.0, 90000.0) as usize;
        let mut d = Vec::with_capacity(n);
        for i in 0..n {
            let k = i as f64 + 0.5;
            let phi = acos_c(1.0 - 2.0 * k / n as f64);
            let th = std::f64::consts::PI * (1.0 + 5f64.sqrt()) * k;
            d.push([th.cos() * phi.sin(), phi.cos(), th.sin() * phi.sin()]);
        }
        let (g, w) = P::ground(pl, &d);
        let h: Vec<f64> = g.iter().map(|x| x - r).collect();
        let wl: Vec<f64> = w.iter().map(|x| x - r).collect();
        let wet = P::has_water(pl);
        let water: Vec<bool> = (0..n).map(|i| wet && wl[i] > h[i] + 0.2).collect();
        let depth: Vec<f64> = (0..n).map(|i| if water[i] { wl[i] - h[i] } else { 0.0 }).collect();
        let pts: Vec<V3> = d.iter().map(|x| scl(*x, r)).collect();
        let pairs = crate::phys::pairs_within(&pts, GRID * 1.75);
        let mut ab: Vec<(usize, usize)> = pairs.iter().map(|&(a, b)| (a, b)).chain(pairs.iter().map(|&(a, b)| (b, a))).collect();
        ab.sort_by_key(|x| x.0); // 安定な並べ替え（argsort kind="stable"）
        let nb_a: Vec<usize> = ab.iter().map(|x| x.0).collect();
        let nb_b: Vec<usize> = ab.iter().map(|x| x.1).collect();
        let start: Vec<usize> = (0..=n).map(|i| nb_a.partition_point(|&x| x < i)).collect();
        let length: Vec<f64> = (0..nb_a.len()).map(|e| norm(sub(d[nb_a[e]], d[nb_b[e]])) * r).collect();
        let mut gr = Grid { r, d, h, wl, water, depth, nb_a, nb_b, start, length, land: Default::default(), earth: vec![], wet_mid: vec![], depth_mid: vec![] };
        gr.edge_terrain(pl);
        gr
    }

    /// 辺の途中の地面（A-35）：両端を結ぶ線からのずれ、途中に水があるか、途中の水深
    fn edge_terrain(&mut self, pl: &Planet) {
        let mut idx: HashMap<(usize, usize), usize> = HashMap::new();
        let mut mids = vec![];
        let mut ends = vec![];
        for e in 0..self.nb_a.len() {
            let (a, b) = (self.nb_a[e], self.nb_b[e]);
            if a < b {
                idx.insert((a, b), mids.len());
                mids.push(unit(add(scl(self.d[a], 1.0 - 0.5), scl(self.d[b], 0.5))));
                ends.push((a, b));
            }
        }
        let (g, w) = P::ground(pl, &mids);
        let wet_on = P::has_water(pl);
        let mut dev = vec![0.0; mids.len()];
        let mut wet = vec![false; mids.len()];
        let mut dep = vec![0.0; mids.len()];
        for k in 0..mids.len() {
            let (a, b) = ends[k];
            let line = self.h[a] * (1.0 - 0.5) + self.h[b] * 0.5;
            dev[k] = ((g[k] - self.r) - line).abs();
            if wet_on {
                wet[k] = w[k] > g[k] + 0.2;
                dep[k] = (w[k] - g[k]).max(0.0);
            }
        }
        let n = self.nb_a.len();
        self.earth = Vec::with_capacity(n);
        self.wet_mid = Vec::with_capacity(n);
        self.depth_mid = Vec::with_capacity(n);
        for e in 0..n {
            let (a, b) = (self.nb_a[e], self.nb_b[e]);
            let k = idx[&(a.min(b), a.max(b))];
            self.earth.push(dev[k]);
            self.wet_mid.push(wet[k]);
            self.depth_mid.push(dep[k]);
        }
    }

    pub fn neighbors(&self, i: usize) -> std::ops::Range<usize> {
        self.start[i]..self.start[i + 1]
    }

    pub fn nearest(&self, d: V3, mask: Option<&[bool]>) -> usize {
        let mut best = (f64::MIN, 0usize);
        for (i, x) in self.d.iter().enumerate() {
            let v = if mask.map_or(true, |m| m[i]) { dot(*x, d) } else { -2.0 };
            if v > best.0 {
                best = (v, i);
            }
        }
        best.1
    }

    pub fn land_mask(&self) -> Vec<bool> {
        self.water.iter().map(|w| !w).collect()
    }

    /// 陸の点ごとの大陸の番号（水は -1）
    pub fn land_labels(&self) -> Vec<i64> {
        self.land.get_or_init(|| self.find_lands()).clone()
    }

    fn find_lands(&self) -> Vec<i64> {
        let n = self.d.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(p: &mut [usize], mut x: usize) -> usize {
            while p[x] != x {
                p[x] = p[p[x]];
                x = p[x];
            }
            x
        }
        for e in 0..self.nb_a.len() {
            let (a, b) = (self.nb_a[e], self.nb_b[e]);
            if !self.water[a] && !self.water[b] && a < b {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent[ra] = rb;
                }
            }
        }
        let mut lab = vec![-1i64; n];
        for i in 0..n {
            if !self.water[i] {
                lab[i] = find(&mut parent, i) as i64;
            }
        }
        lab
    }

    /// 格子の点 s → t の一番安い道（点の番号のリスト）。届かなければ None
    pub fn astar(&self, s: usize, t: usize, mut cost: impl FnMut(usize, usize, f64, usize) -> f64, ok: Option<&dyn Fn(usize) -> bool>) -> Option<Vec<usize>> {
        let hv: Vec<f64> = self.d.iter().map(|x| acos_c(dot(*x, self.d[t])) * self.r).collect();
        let mut dist: HashMap<usize, f64> = HashMap::new();
        let mut prev: HashMap<usize, usize> = HashMap::new();
        dist.insert(s, 0.0);
        let mut heap = BinaryHeap::new();
        heap.push(Q(0.0, s));
        let mut seen = std::collections::HashSet::new();
        while let Some(Q(_, i)) = heap.pop() {
            if i == t {
                break;
            }
            if !seen.insert(i) {
                continue;
            }
            let di = dist[&i];
            for e in self.start[i]..self.start[i + 1] {
                let j = self.nb_b[e];
                if let Some(okf) = ok {
                    if j != t && !okf(j) {
                        continue;
                    }
                }
                let c = di + cost(i, j, self.length[e], e);
                if c < *dist.get(&j).unwrap_or(&f64::INFINITY) {
                    dist.insert(j, c);
                    prev.insert(j, i);
                    heap.push(Q(c + hv[j], j));
                }
            }
            if seen.len() > 60000 {
                return None;
            }
        }
        if !dist.contains_key(&t) {
            return None;
        }
        let mut out = vec![t];
        while *out.last().unwrap() != s {
            out.push(prev[out.last().unwrap()]);
        }
        out.reverse();
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// 道筋（なめらかにして、等間隔の点に）
// ---------------------------------------------------------------------------

/// 向きの折れ線 → なめらかな曲線（両端は動かさない）を step m ごとの向きに
pub fn smooth_path(dirs: &[V3], r: f64, step: f64, iters: usize) -> Vec<V3> {
    let dd = densify(dirs, r, GRID / 4.0);
    let dd = relax(&dd, iters);
    let dd = relax(&resample(&dd, r, step), iters * 2);
    densify(&resample(&dd, r, step), r, step)
}

fn renorm(d: &mut [V3]) {
    for x in d.iter_mut() {
        let n = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
        *x = [x[0] / n, x[1] / n, x[2] / n];
    }
}

/// となりの点の真ん中に寄せる（両端は動かさない）
pub fn relax(d: &[V3], iters: usize) -> Vec<V3> {
    let mut dd = d.to_vec();
    if dd.len() < 3 {
        return dd;
    }
    let n = dd.len();
    for _ in 0..iters {
        let old = dd.clone();
        for i in 1..n - 1 {
            dd[i] = add(scl(old[i], 0.5), scl(add(old[i - 1], old[i + 1]), 0.25));
        }
        renorm(&mut dd);
    }
    dd
}

/// 向きの並びの長さ（m）
pub fn length(d: &[V3], r: f64) -> f64 {
    if d.len() < 2 {
        return 0.0;
    }
    (1..d.len()).map(|k| ang(d[k], d[k - 1])).sum::<f64>() * r
}

/// 折り返すような折れ（limit° より急な所）を、点を抜いてなくす（両端は動かさない）。
/// 崖を下る道の終わりから、格子の上の道が来た方へ戻っていた所（とがった折れ）
pub fn despike(d: &[V3], r: f64, step: f64, limit: f64) -> Vec<V3> {
    let mut dd = d.to_vec();
    let mut changed = false;
    for _ in 0..2000 {
        let n = dd.len();
        if n < 3 {
            break;
        }
        let pts: Vec<V3> = dd.iter().map(|x| scl(*x, r)).collect();
        let b = np::bends_deg(&pts);
        let (mut bm, mut bi) = (0.0f64, 0usize);
        for (k, x) in b.iter().enumerate() {
            if *x > bm {
                bm = *x;
                bi = k;
            }
        }
        if bm <= limit {
            break;
        }
        dd.remove(bi + 1);
        changed = true;
    }
    if !changed {
        return d.to_vec();
    }
    densify(&resample(&dd, r, step), r, step)
}

/// 急に折れる所だけをならす（両端は動かさない。A-41）
pub fn unkink(d: &[V3], r: f64, step: f64) -> Vec<V3> {
    let mut dd = resample(d, r, step);
    let cmax = UNKINK_BEND.to_radians().cos();
    for it in 0..UNKINK_ITERS {
        let n = dd.len();
        if n < 3 {
            break;
        }
        let t: Vec<V3> = (0..n - 1).map(|k| { let v = sub(dd[k + 1], dd[k]); scl(v, 1.0 / norm(v).max(1e-15)) }).collect();
        let bad: Vec<bool> = (0..n - 2).map(|k| dot(t[k], t[k + 1]) < cmax).collect();
        if !bad.iter().any(|b| *b) {
            break;
        }
        let mut m0 = vec![false; n];
        for k in 0..n - 2 {
            m0[k + 1] = bad[k];
        }
        let mut m = m0.clone();
        for i in 1..n - 1 {
            m[i] = m0[i] || m0[i - 1] || m0[i + 1];
        }
        m[0] = false;
        m[n - 1] = false;
        let old = dd.clone();
        for i in 0..n {
            if m[i] {
                let pv = old[(i + n - 1) % n];
                let nx = old[(i + 1) % n];
                dd[i] = add(scl(old[i], 0.5), scl(add(pv, nx), 0.25));
            }
        }
        renorm(&mut dd);
        if it % 4 == 3 {
            dd = resample(&dd, r, step);
        }
    }
    densify(&resample(&dd, r, step), r, step)
}

/// 点 pts を向き tans で通る、なめらかな曲線（区間ごとの 3 次エルミート）→ step m ごとの向き
pub fn hermite(pts: &[V3], tans: &[V3], r: f64, step: f64, scale: f64) -> Vec<V3> {
    let mut out = vec![unit(pts[0])];
    for k in 0..pts.len() - 1 {
        let (a, b) = (scl(pts[k], r), scl(pts[k + 1], r));
        let l = norm(sub(b, a));
        let n = ((l / (step / 3.0)).ceil() as usize).max(2);
        let u = np::linspace(0.0, 1.0, n + 1);
        for &uu in &u[1..] {
            let (u2, u3) = (uu * uu, uu * uu * uu);
            let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
            let h10 = u3 - 2.0 * u2 + uu;
            let h01 = -2.0 * u3 + 3.0 * u2;
            let h11 = u3 - u2;
            let q = add(add(add(scl(a, h00), scl(tans[k], l * scale * h10)), scl(b, h01)), scl(tans[k + 1], l * scale * h11));
            out.push(unit(q));
        }
    }
    densify(&resample(&out, r, step), r, step)
}

/// 折れ線の区間を step m 以下の間隔に分ける
pub fn densify(d: &[V3], r: f64, step: f64) -> Vec<V3> {
    if d.len() < 2 {
        return d.to_vec();
    }
    let mut out = vec![d[0]];
    for k in 0..d.len() - 1 {
        let (a, b) = (d[k], d[k + 1]);
        let an = acos_c(dot(a, b));
        let n = ((an * r / step).ceil() as i64).max(1);
        for j in 1..=n {
            let f = j as f64 / n as f64;
            out.push(unit(add(scl(a, 1.0 - f), scl(b, f))));
        }
    }
    out
}

pub fn resample(d: &[V3], r: f64, step: f64) -> Vec<V3> {
    let seg: Vec<f64> = (0..d.len() - 1).map(|k| acos_c(dot(d[k], d[k + 1])) * r).collect();
    let mut s = vec![0.0];
    let mut acc = 0.0;
    for x in &seg {
        acc += x;
        s.push(acc);
    }
    let total = *s.last().unwrap();
    let n = (crate::land::city::util::round_i(total / step).max(2)) as usize;
    let ss = np::linspace(0.0, total, n + 1);
    ss.iter()
        .map(|&sv| {
            let i = (np::ss_right(&s, sv) as i64 - 1).clamp(0, d.len() as i64 - 2) as usize;
            let f = (sv - s[i]) / seg[i].max(1e-9);
            unit(add(scl(d[i], 1.0 - f), scl(d[i + 1], f)))
        })
        .collect()
}

/// p0 → p1 の、坂の上限を守って地面に沿う道（A-39）。届かなければ None
pub fn fine_path(pl: &Planet, p0: V3, p1: V3, avoid: &[(V3, f64)]) -> Option<Vec<V3>> {
    let r = pl.radius;
    let l = acos_c(dot(p0, p1)) * r;
    let (gab, _) = P::ground(pl, &[p0, p1]);
    let need = ((gab[0] - r) - (gab[1] - r)).abs() / (P::GRADE * FINE_GRADE);
    let d = grade_leg(pl, p0, p1, avoid, l / 2.0 + FINE_MARGIN.max(need / 5.0), FINE_SIDE.max(0.6 * l).max(need / 5.0), FINE)?;
    let d = relax(&resample(&densify(&d, r, P::STEP), r, P::STEP), FINE_RELAX);
    Some(densify(&resample(&d, r, P::STEP), r, P::STEP))
}

fn grade_leg(pl: &Planet, p0: V3, p1: V3, avoid: &[(V3, f64)], uu: f64, ww: f64, sp_min: f64) -> Option<Vec<V3>> {
    let r = pl.radius;
    let m = unit(add(p0, p1));
    let e1 = sub(p1, p0);
    let e1 = unit(sub(e1, scl(m, dot(e1, m))));
    let e2 = cross(m, e1);
    let sp = sp_min.max((4.0 * uu * ww / FINE_MAX).sqrt());
    let nu = (2.0 * uu / sp) as usize + 1;
    let nv = (2.0 * ww / sp) as usize + 1;
    let mut dg = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let a = -uu + i as f64 * sp;
        for j in 0..nv {
            let b = -ww + j as f64 * sp;
            dg.push(unit(add(add(scl(m, r), scl(e1, a)), scl(e2, b))));
        }
    }
    let (g, w) = P::ground(pl, &dg);
    let wet_on = P::has_water(pl);
    let mut extra: Vec<f64> = (0..dg.len()).map(|k| 1.0 + if wet_on && w[k] > g[k] + 0.2 { WATER_COST } else { 0.0 }).collect();
    let mut town = vec![false; dg.len()];
    for (d_, r_) in avoid {
        let c = (r_ / r).cos();
        for k in 0..dg.len() {
            if dot(dg[k], *d_) > c {
                town[k] = true;
            }
        }
    }
    let idx = |p: V3| -> usize {
        let q = sub(scl(p, r), scl(m, r * dot(p, m)));
        let i = crate::land::city::util::round_i((dot(q, e1) + uu) / sp).clamp(0, nu as i64 - 1) as usize;
        let j = crate::land::city::util::round_i((dot(q, e2) + ww) / sp).clamp(0, nv as i64 - 1) as usize;
        i * nv + j
    };
    let (s0, t0) = (idx(p0), idx(p1));
    town[s0] = false;
    town[t0] = false;
    for k in 0..dg.len() {
        if town[k] {
            extra[k] += TOWN_COST;
        }
    }
    let h: Vec<f64> = g.iter().map(|x| x - r).collect();
    let cost = crate::phys::GradeCost { climb: CLIMB_COST, steep: FINE_STEEP, grade: P::GRADE * FINE_GRADE, greed: FINE_GREED,
                                        reach: 3.max(crate::land::city::util::round_i(FINE_REACH / sp)), earth: EARTH_SCALE };
    let path = crate::phys::grade_path(&h, &extra, nu, nv, sp, s0, t0, &cost).ok()?;
    if path.is_empty() {
        return None;
    }
    let mut out = vec![p0];
    if path.len() > 2 {
        out.extend(path[1..path.len() - 1].iter().map(|&k| dg[k]));
    }
    out.push(p1);
    Some(out)
}

// ---------------------------------------------------------------------------
// 線路の高さと区間の種類
// ---------------------------------------------------------------------------

/// 向き D の点が地形の名所の範囲の中か
pub fn landmark_mask(pl: &Planet, d: &[V3]) -> Vec<bool> {
    let fs: Vec<(V3, f64)> = pl.landmarks().iter().map(|f| (f.dir, (f.radius / pl.radius).cos())).collect();
    d.iter().map(|q| fs.iter().any(|f| dot(*q, f.0) > f.1)).collect()
}

/// 道筋の向き D → (レールの真ん中の点 P, 地表の半径 g, 水面の半径 w)。作れなければ None。
/// fixed_h：高さの決まった所（谷を渡る橋・崖に沿って下る棚）のレールの高さ（標高 m。ほかは NaN。A-56）
pub fn profile(pl: &Planet, d: &[V3], fixed_h: Option<&[f64]>) -> Option<(Vec<V3>, Vec<f64>, Vec<f64>)> {
    profile_g(pl, d, fixed_h, P::GRADE, 3, None)
}

/// 坂の上限 grade・高さのならし（前後 k 点）を決めた profile。hard の点（駅の前後）は fixed_h の高さから変えない
/// （ほかの fixed_h の点は、坂の上限に合うようにならす）
pub fn profile_g(pl: &Planet, d: &[V3], fixed_h: Option<&[f64]>, grade: f64, k: usize, hard: Option<&[bool]>) -> Option<(Vec<V3>, Vec<f64>, Vec<f64>)> {
    let r = pl.radius;
    let n = d.len();
    let (g, w) = P::ground(pl, d);
    let h: Vec<f64> = g.iter().map(|x| x - r).collect();
    let wl: Vec<f64> = w.iter().map(|x| x - r).collect();
    let wet: Vec<bool> = (0..n).map(|i| wl[i] > h[i] + 0.2).collect();
    let mut tgt: Vec<f64> = (0..n).map(|i| if wet[i] { wl[i] + 6.0 } else { h[i] + 0.6 }).collect();
    let inside = landmark_mask(pl, d);
    if inside.iter().any(|x| *x) {
        let m = LANDMARK_MIN;
        let mut pad = vec![f64::INFINITY; m];
        pad.extend_from_slice(&tgt);
        pad.extend(std::iter::repeat(f64::INFINITY).take(m));
        let low: Vec<f64> = (0..n).map(|i| (0..2 * m + 1).map(|j| pad[i + j]).fold(f64::INFINITY, f64::min)).collect();
        for i in 0..n {
            if inside[i] && !wet[i] {
                tgt[i] = low[i];
            }
        }
    }
    let mut pad = vec![tgt[0]; k];
    pad.extend_from_slice(&tgt);
    pad.extend(std::iter::repeat(tgt[n - 1]).take(k));
    let kw = 1.0 / (2 * k + 1) as f64;
    let mut sm: Vec<f64> = (0..n).map(|i| (0..2 * k + 1).map(|j| pad[i + j] * kw).sum()).collect();
    for i in 0..n {
        let lo = if wet[i] { wl[i] + 6.0 } else { -1e9 };
        sm[i] = sm[i].max(lo);
    }
    let span: Option<Vec<bool>> = fixed_h.map(|f| f.iter().map(|x| !x.is_nan()).collect());
    if let (Some(sp), Some(f)) = (&span, fixed_h) {
        for i in 0..n {
            if sp[i] {
                sm[i] = f[i];
            }
        }
    }
    let ds = if n > 1 { (1..n).map(|k| ang(d[k - 1], d[k])).sum::<f64>() / (n - 1) as f64 * r } else { P::STEP };
    // 点の間は同じとは限らないので、坂の上限は区間ごとの長さで決める（lim[i]：点 i - 1 → i）
    let lim: Vec<f64> = (0..n).map(|k| if k == 0 { 0.0 } else { grade * ang(d[k - 1], d[k]) * r }).collect();
    let fixed: Vec<bool> = (0..n).map(|i| hard.map_or(false, |h| h[i]) && fixed_h.map_or(false, |f| !f[i].is_nan())).collect();
    let top: Vec<f64> = (0..n).map(|i| h[i].max(if wet[i] { wl[i] } else { h[i] })).collect();
    let clamp = |v: &[f64], back_first: bool| -> Vec<f64> {
        let mut v = v.to_vec();
        let nn = v.len();
        let pass = |fw: bool, v: &mut Vec<f64>| {
            if fw {
                for i in 1..nn {
                    if fixed[i] {
                        continue;
                    }
                    let (lo, hi) = (v[i - 1] - lim[i], v[i - 1] + lim[i]);
                    v[i] = if v[i] < lo { lo } else if v[i] > hi { hi } else { v[i] };
                }
            } else if nn >= 2 {
                for i in (0..nn - 1).rev() {
                    if fixed[i] {
                        continue;
                    }
                    let (lo, hi) = (v[i + 1] - lim[i + 1], v[i + 1] + lim[i + 1]);
                    v[i] = if v[i] < lo { lo } else if v[i] > hi { hi } else { v[i] };
                }
            }
        };
        for _ in 0..2 {
            if back_first {
                pass(false, &mut v);
                pass(true, &mut v);
            } else {
                pass(true, &mut v);
                pass(false, &mut v);
            }
        }
        v
    };
    let why = |s: &[f64]| -> (bool, f64) {
        let dep = (0..n).map(|i| h[i] - s[i]).fold(f64::MIN, f64::max);
        let clr: Vec<f64> = (0..n).map(|i| s[i] - top[i]).collect();
        let bad = (0..n).map(|i| (h[i] - s[i]).max(0.0)).sum::<f64>() + TALL_COST * clr.iter().map(|c| (c - TALL_FROM).max(0.0)).sum::<f64>();
        if dep > MAX_DEPTH {
            return (false, bad);
        }
        let hi: Vec<bool> = (0..n).map(|i| clr[i] > VIADUCT_MAX && !span.as_ref().map_or(false, |sp| sp[i])).collect();
        if hi.iter().any(|x| *x) {
            let (mut run, mut best) = (0usize, 0usize);
            for x in &hi {
                run = if *x { run + 1 } else { 0 };
                best = best.max(run);
            }
            let cmax = clr.iter().cloned().fold(f64::MIN, f64::max);
            if best as f64 * ds > HIGH_SPAN || cmax > HIGH_MAX {
                return (false, bad);
            }
        }
        (true, bad)
    };
    let (c1, c2) = (clamp(&sm, false), clamp(&sm, true));
    let ((y1, b1), (y2, b2)) = (why(&c1), why(&c2));
    let sm = if !y1 && !y2 {
        return None;
    } else if y1 && y2 {
        if b1 < b2 - 1e-6 {
            c1
        } else if b2 < b1 - 1e-6 {
            c2
        } else {
            (0..n).map(|i| (c1[i] + c2[i]) / 2.0).collect()
        }
    } else if y1 {
        c1
    } else {
        c2
    };
    let p: Vec<V3> = (0..n).map(|i| scl(d[i], r + sm[i])).collect();
    Some((p, g, w))
}

/// 最後の手：高架の高さ・トンネルの深さの上限なしで、坂だけを守る高さ（どうしても線が来ない町へ）
pub fn profile_free(pl: &Planet, d: &[V3], fixed_h: Option<&[f64]>, grade: f64) -> Option<(Vec<V3>, Vec<f64>, Vec<f64>)> {
    let r = pl.radius;
    let n = d.len();
    if n < 2 {
        return None;
    }
    let (g, w) = P::ground(pl, d);
    let mut v: Vec<f64> = (0..n).map(|i| if w[i] > g[i] + 0.2 { w[i] - r + 6.0 } else { g[i] - r + 0.6 }).collect();
    let fixed: Vec<bool> = (0..n).map(|i| fixed_h.map_or(false, |f| !f[i].is_nan())).collect();
    if let Some(f) = fixed_h {
        for i in 0..n {
            if fixed[i] {
                v[i] = f[i];
            }
        }
    }
    // 点の間は同じとは限らないので、坂の上限は区間ごとの長さで決める（lim[i]：点 i - 1 → i）
    let lim: Vec<f64> = (0..n).map(|k| if k == 0 { 0.0 } else { grade * ang(d[k - 1], d[k]) * r }).collect();
    for _ in 0..3 {
        for i in 1..n {
            if !fixed[i] {
                v[i] = v[i].clamp(v[i - 1] - lim[i], v[i - 1] + lim[i]);
            }
        }
        for i in (0..n - 1).rev() {
            if !fixed[i] {
                v[i] = v[i].clamp(v[i + 1] - lim[i + 1], v[i + 1] + lim[i + 1]);
            }
        }
    }
    let p: Vec<V3> = (0..n).map(|i| scl(d[i], r + v[i])).collect();
    Some((p, g, w))
}

/// 線路の右・左 BENCH_SIDE m の地面の半径（右 = 上 × 前）
pub fn side_ground(pl: &Planet, d: &[V3]) -> Vec<[f64; 2]> {
    let r = pl.radius;
    if d.len() < 2 {
        let (g, _) = P::ground(pl, d);
        return g.iter().map(|x| [*x, *x]).collect();
    }
    let t = np::gradient3(d);
    let mut q = Vec::with_capacity(d.len() * 2);
    let sd: Vec<V3> = (0..d.len()).map(|i| { let c = cross(d[i], t[i]); scl(c, 1.0 / norm(c).max(1e-12)) }).collect();
    for i in 0..d.len() {
        q.push(unit(madd(scl(d[i], r), sd[i], BENCH_SIDE)));
    }
    for i in 0..d.len() {
        q.push(unit(madd(scl(d[i], r), sd[i], -BENCH_SIDE)));
    }
    let (gs, _) = P::ground(pl, &q);
    (0..d.len()).map(|i| [gs[i], gs[d.len() + i]]).collect()
}

/// 点ごとに、横に傾いた（平らでない）所か
pub fn steep_mask(gs: &[[f64; 2]]) -> Vec<bool> {
    gs.iter().map(|g| (g[0] - g[1]).abs() / (2.0 * BENCH_SIDE) > SHELF_SLOPE).collect()
}

/// 区間（点 i → i+1）ごとの種類
pub fn kinds(p: &[V3], g: &[f64], w: &[f64], rail_top: f64, gs: Option<&[[f64; 2]]>, span: Option<&[bool]>, ledge: Option<&[bool]>) -> Vec<&'static str> {
    let n = p.len();
    let r: Vec<f64> = p.iter().map(|x| norm(*x)).collect();
    let wet: Vec<bool> = (0..n).map(|i| w[i] > g[i] + 0.2).collect();
    let st = gs.map(steep_mask).unwrap_or_else(|| vec![false; n]);
    let sp = |i: usize| span.map_or(false, |s| s[i]);
    let lg = |i: usize| ledge.map_or(false, |s| s[i]);
    let mut out = Vec::with_capacity(n.saturating_sub(1));
    for i in 0..n.saturating_sub(1) {
        let rr = r[i].min(r[i + 1]);
        let gg = g[i].max(g[i + 1]);
        if wet[i] || wet[i + 1] {
            out.push(BRIDGE);
        } else if sp(i) && sp(i + 1) {
            out.push(if rr - rail_top - g[i].min(g[i + 1]) > VIADUCT_CLEAR { VIADUCT } else { GROUND });
        } else if (lg(i) && lg(i + 1) && (st[i] || st[i + 1] || (gg - rr).abs() > CUT_ABOVE + 1.0))
            || ((st[i] || st[i + 1]) && (r[i] - g[i]).abs().max((r[i + 1] - g[i + 1]).abs()) > SHELF_DEV)
        {
            // 横に傾いた所でも、地面から大きく離れるなら棚にはしない（山の中はトンネル・谷の上は高架）
            let (smin, smax) = match gs {
                Some(gs) => {
                    let v = [gs[i][0], gs[i][1], gs[i + 1][0], gs[i + 1][1]];
                    (v.iter().cloned().fold(f64::MAX, f64::min), v.iter().cloned().fold(f64::MIN, f64::max))
                }
                None => (g[i].min(g[i + 1]), g[i].max(g[i + 1])),
            };
            if g[i].min(g[i + 1]).min(smin) - rr > TUNNEL_COVER {
                out.push(TUNNEL);
            } else if rr - rail_top - g[i].max(g[i + 1]).max(smax) > VIADUCT_CLEAR {
                out.push(VIADUCT);
            } else {
                out.push(SHELF);
            }
        } else if st[i] || st[i + 1] {
            out.push(SHELF);
        } else if gg - rr > TUNNEL_COVER {
            out.push(TUNNEL);
        } else if gg - rr > CUT_ABOVE {
            out.push(CUT);
        } else if rr - rail_top - g[i].min(g[i + 1]) > VIADUCT_CLEAR {
            out.push(VIADUCT);
        } else {
            out.push(GROUND);
        }
    }
    out
}

/// 続けて水の上を渡る長さが BRIDGE_MAX 以下か
pub fn water_runs_ok(kind: &[&str]) -> bool {
    let mut run = 0;
    for k in kind {
        run = if *k == BRIDGE { run + 1 } else { 0 };
        if run as f64 * P::STEP > BRIDGE_MAX {
            return false;
        }
    }
    true
}

/// 切り通し・トンネルのくり抜き：(a, b, r)（惑星ローカル）
pub fn bores_of(lines: &[Line]) -> Option<(Vec<V3>, Vec<V3>, Vec<f64>)> {
    let (mut a, mut b) = (vec![], vec![]);
    for ln in lines {
        let r: Vec<f64> = ln.p.iter().map(|x| norm(*x)).collect();
        for (i, k) in ln.kinds.iter().enumerate() {
            let shelf_cut = *k == SHELF && !ln.side.is_empty() && {
                let gs = ln.side[i][0].max(ln.side[i][1]).max(ln.side[i + 1][0].max(ln.side[i + 1][1]));
                gs - r[i].min(r[i + 1]) > CUT_ABOVE
            };
            if *k == CUT || *k == TUNNEL || shelf_cut {
                a.push(madd(ln.p[i], ln.u[i], BORE_UP));
                b.push(madd(ln.p[i + 1], ln.u[i + 1], BORE_UP));
            }
        }
    }
    let mut rr = vec![BORE_R; a.len()];
    for ln in lines {
        for st in &ln.stations {
            for (a_, b_, r_) in &st.cavern {
                a.push(*a_);
                b.push(*b_);
                rr.push(*r_);
            }
        }
    }
    if a.is_empty() {
        return None;
    }
    Some((a, b, rr))
}

/// 斜面の駅で、横の地面がホームより高い所のくり抜き（線路の切り通し BORE_R はホームの幅まで届かない。X-67）
pub fn platform_bores(pl: &Planet, lines: &[Line]) -> Vec<(V3, V3, f64)> {
    const STEP: f64 = 10.0;
    const R: f64 = 3.0;
    let mut out = vec![];
    for ln in lines {
        let s = np::cumlen(&ln.p);
        for st in ln.stations.iter().filter(|st| !st.alias && st.cavern.is_empty()) {
            let n = (build::STATION_LEN as f64 / STEP) as i64;
            let at = |k: i64, x: f64, y: f64| {
                let (p, _, u, r) = frame_at(&ln.p, &ln.u, &s, st.s + (k - n / 2) as f64 * STEP);
                madd(madd(p, r, x), u, y)
            };
            for side in [-1.0, 1.0] {
                let q: Vec<V3> = (0..=n).map(|k| at(k, side * 6.5, 0.6)).collect();
                let (g, _) = P::ground(pl, &np::units(&q));
                let high: Vec<bool> = q.iter().zip(&g).map(|(q, g)| *g > norm(*q)).collect();
                for k in 0..n {
                    if high[k as usize] || high[k as usize + 1] {
                        out.push((at(k, side * 5.5, 2.7), at(k + 1, side * 5.5, 2.7), R));
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 線路の網の下ごしらえ
// ---------------------------------------------------------------------------

/// 結ぶ所（大都市圏の場所と街）
pub fn nodes_of(pl: &Planet, sites: &[Site], towns: &[Town]) -> Vec<Node> {
    let mut out = vec![];
    for s in sites {
        // 東京型の街の駅は、旧市街の外
        let sta = if s.kind == "tokyo" && ring_ok(pl, s.d, P::TOKYO_STA) { P::TOKYO_STA } else { P::STATION_OFF };
        out.push(Node { id: s.id.clone(), name: s.name.clone(), d: s.d, r: s.r, kind: s.kind.to_string(), mega: true, size: tier::size_of(s.kind, s.r), sta, edge: s.r });
    }
    for c in towns {
        let d = unit(sub(c.x, pl.center));
        let r = if c.radius > 0.0 { c.radius } else { 60.0 };
        let kind = if c.stype.is_empty() { "city".to_string() } else { c.stype.clone() };
        // 大きい町ほど、駅を置ける空いた土地は遠い。その場所が水や崖なら、今までどおり町のすぐ横
        let far = OLD_TOWN * r + STATION_OUT.0 + (STATION_OUT.1 - STATION_OUT.0) * ((r - 60.0) / 60.0).clamp(0.0, 1.0);
        let sta = if far > r + TOWN_GAP && ring_ok(pl, d, far) { far } else { r + TOWN_GAP };
        let edge = P::town_edge(c).min(r);
        out.push(Node { id: format!("t:{}", c.id), name: c.name.clone(), d, r, size: tier::size_of(&kind, r), kind, mega: false, sta, edge });
    }
    out
}

/// 中心 d から x m の輪の上が、だいたい町と同じ高さの陸か
fn ring_ok(pl: &Planet, d: V3, x: f64) -> bool {
    let f = P::frame(d, None);
    let q: Vec<V3> = (0..16).map(|k| {
        let a = k as f64 * std::f64::consts::TAU / 16.0;
        P::along(d, &f, x * a.cos(), x * a.sin(), pl.radius)
    }).collect();
    let (g, w) = P::ground(pl, &q);
    let g0 = P::ground1(pl, d).0;
    (0..q.len()).filter(|&k| w[k] <= g[k] + 0.2 && (g[k] - g0).abs() < 0.08 * x).count() >= 14
}

/// 駅（線路の端）の向き。extra：さらに相手の方へ離す（m）
pub fn endpoint(node: &Node, toward: V3, r: f64, extra: f64) -> V3 {
    let d = node.d;
    let t = unit(sub(toward, scl(d, dot(toward, d))));
    let off = node.sta + extra;
    unit(add(scl(d, r), scl(t, off)))
}

/// 谷を渡る橋の候補（A-56）：[(駅の点の向き, 橋の先の向き, 町の地面の標高, 橋の先の地面の標高)]
pub fn bridge_anchors(pl: &Planet, node: &Node) -> Vec<(V3, V3, f64, f64)> {
    let r = pl.radius;
    let d = node.d;
    let refv = if d[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let e1 = unit(cross(d, refv));
    let e2 = cross(d, e1);
    let base = node.r + TOWN_GAP;
    let angs: Vec<f64> = (0..BRIDGE_BEARINGS).map(|k| k as f64 * (2.0 * std::f64::consts::PI / BRIDGE_BEARINGS as f64)).collect();
    let t: Vec<V3> = angs.iter().map(|a| add(scl(e1, a.cos()), scl(e2, a.sin()))).collect();
    let s_ = np::arange(0.0, BRIDGE_REACH + BRIDGE_LAND + BRIDGE_STEP, BRIDGE_STEP);
    let ns = s_.len();
    let mut x = Vec::with_capacity(angs.len() * ns);
    for tb in &t {
        for s in &s_ {
            x.push(unit(add(scl(d, r), scl(*tb, base + s))));
        }
    }
    let (g, w) = P::ground(pl, &x);
    let h = |b: usize, j: usize| g[b * ns + j] - r;
    let wet = |b: usize, j: usize| w[b * ns + j] > g[b * ns + j] + 0.2;
    let h_town = P::ground1(pl, d).0 - r;
    let nl = crate::land::city::util::round_i(BRIDGE_LAND / BRIDGE_STEP) as usize;
    let mut out: Vec<(f64, usize, usize, f64)> = vec![];
    for b in 0..angs.len() {
        if wet(b, 0) {
            continue;
        }
        for jj in (BRIDGE_MIN / BRIDGE_STEP) as usize..ns.saturating_sub(nl) {
            let l = s_[jj] + 1e-9;
            let hq = h(b, jj);
            if wet(b, jj) || (hq - h_town).abs() > P::GRADE * l * BRIDGE_GRADE {
                continue;
            }
            let (mut cmin, mut cmax, mut anywet) = (f64::MAX, f64::MIN, false);
            for k in 0..=jj {
                let rail = h_town + (hq - h_town) * s_[k] / l;
                let c = rail - h(b, k);
                cmin = cmin.min(c);
                cmax = cmax.max(c);
                anywet |= wet(b, k);
            }
            if cmin < -2.0 || cmax < BRIDGE_GAP || cmax > HIGH_MAX || anywet {
                continue;
            }
            let (mut dev, mut lwet) = (0.0f64, false);
            for k in jj..=(jj + nl).min(ns - 1) {
                dev = dev.max((h(b, k) - hq).abs());
                lwet |= wet(b, k);
            }
            if dev > P::GRADE * BRIDGE_LAND * 2.0 || lwet {
                continue;
            }
            out.push((l, b, jj, hq));
            break;
        }
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let mut chosen: Vec<(f64, usize, usize, f64)> = vec![];
    for (l, b, jj, hq) in out {
        let ok = chosen.iter().all(|&(_, c, _, _)| {
            let dd = (angs[b] - angs[c] + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI) - std::f64::consts::PI;
            dd.abs() > BRIDGE_APART.to_radians()
        });
        if ok {
            chosen.push((l, b, jj, hq));
        }
        if chosen.len() >= BRIDGE_TRIES {
            break;
        }
    }
    chosen.into_iter().map(|(_, b, jj, hq)| (unit(add(scl(d, r), scl(t[b], base))), x[b * ns + jj], h_town, hq)).collect()
}

/// 町の縁に沿った駅の線の長さ（m）と、そこから橋・崖の道へ曲がる半径（m。A-57）
pub const RIM_RUN: f64 = 128.0;
pub const RIM_TURN: f64 = 60.0;

/// 崖の町の駅の線（A-57）：橋のかかと at（向き）から、橋の向き t の横へ RIM_RUN m の まっすぐな線と、
/// 橋の向きへ曲がる四分円。地面が町の高さ h_town に近い側を選ぶ。→ (始まりから曲がり終わりまでの向きの並び, 曲がり終わり)
pub fn rim_run(pl: &Planet, at: V3, t_raw: V3, h_town: f64) -> (Vec<V3>, V3) {
    let r = pl.radius;
    let a = scl(at, r);
    let t = unit(sub(t_raw, scl(at, dot(t_raw, at))));
    let e0 = unit(cross(at, t));
    let mk = |e: V3| -> Vec<V3> {
        let cc = add(add(a, scl(e, RIM_TURN)), scl(t, RIM_TURN));
        let mut out = vec![unit(add(a, scl(e, RIM_TURN + RIM_RUN)))];
        let m = 8;
        for k in 0..=m {
            let ph = k as f64 / m as f64 * std::f64::consts::FRAC_PI_2;
            out.push(unit(sub(sub(cc, scl(t, RIM_TURN * ph.cos())), scl(e, RIM_TURN * ph.sin()))));
        }
        out
    };
    let score = |path: &[V3]| -> f64 {
        let pts = densify(path, r, 12.0);
        let (g, w) = P::ground(pl, &pts);
        (0..pts.len()).map(|i| (g[i] - r - h_town).abs() + if w[i] > g[i] + 0.2 { 200.0 } else { 0.0 }).sum::<f64>()
    };
    let (pa, pb) = (mk(e0), mk(scl(e0, -1.0)));
    let best = if score(&pa) <= score(&pb) { pa } else { pb };
    let end = *best.last().unwrap();
    (densify(&resample(&best, r, P::STEP), r, P::STEP), end)
}

/// 崖の面までの離れ（A-56）：c のまわり ±DESC_GRID m の格子の地面の高さと、高さの段ごとの岩との境までの離れ
pub struct FaceGrid {
    r: f64,
    c: V3,
    e1: V3,
    e2: V3,
    pub n: usize,
    g: Vec<f64>,
    wet: Vec<bool>,
    sd: HashMap<i64, Vec<(f64, f64, std::rc::Rc<Field>, usize, usize)>>,
    hand: f64,
}

/// 高さの段の離れの窓（行 × 列）
pub struct Field {
    rows: usize,
    cols: usize,
    v: Vec<f64>,
}

impl Field {
    fn at(&self, i: usize, j: usize) -> f64 {
        self.v[i * self.cols + j]
    }
}

impl FaceGrid {
    fn new(pl: &Planet, c: V3) -> FaceGrid {
        let r = pl.radius;
        let f = P::frame(c, None);
        let n = (2.0 * DESC_GRID / DESC_CELL) as usize + 1;
        let xs: Vec<f64> = (0..n).map(|k| (k as f64 - (n - 1) as f64 / 2.0) * DESC_CELL).collect();
        let mut pts = Vec::with_capacity(n * n);
        for i in 0..n {
            for j in 0..n {
                pts.push(unit(add(add(scl(c, r), scl(f[0], xs[j])), scl(f[2], xs[i]))));
            }
        }
        let (g, w) = P::ground(pl, &pts);
        let hand = if dot(cross(c, f[0]), f[2]) > 0.0 { 1.0 } else { -1.0 };
        FaceGrid { r, c, e1: f[0], e2: f[2], n, g: g.iter().map(|x| x - r).collect(), wet: (0..n * n).map(|k| w[k] > g[k] + 0.2).collect(), sd: HashMap::new(), hand }
    }

    fn field(&mut self, b: i64, i: f64, j: f64) -> (std::rc::Rc<Field>, usize, usize) {
        let wins = self.sd.entry(b).or_default();
        for (ci, cj, f, r0, c0) in wins.iter() {
            if (i - ci).abs() <= DESC_WIN_USE && (j - cj).abs() <= DESC_WIN_USE {
                return (f.clone(), *r0, *c0);
            }
        }
        let n = self.n as i64;
        let ci = (crate::land::city::util::round_i(i)).clamp(0, n - 1);
        let cj = (crate::land::city::util::round_i(j)).clamp(0, n - 1);
        let (r0, c0) = ((ci - DESC_WIN).max(0) as usize, (cj - DESC_WIN).max(0) as usize);
        let r1 = ((ci + DESC_WIN + 1) as usize).min(self.n);
        let c1 = ((cj + DESC_WIN + 1) as usize).min(self.n);
        let (rows, cols) = (r1 - r0, c1 - c0);
        let lev = b as f64 * DESC_BIN;
        let rock: Vec<bool> = (0..rows * cols).map(|k| self.g[(r0 + k / cols) * self.n + c0 + k % cols] > lev).collect();
        let mut edge = vec![false; rows * cols];
        for a in 0..rows {
            for c in 0..cols {
                let k = a * cols + c;
                if a + 1 < rows && rock[k] != rock[k + cols] {
                    edge[k] = true;
                    edge[k + cols] = true;
                }
                if c + 1 < cols && rock[k] != rock[k + 1] {
                    edge[k] = true;
                    edge[k + 1] = true;
                }
            }
        }
        let d = spread(&edge, rows, cols);
        let v: Vec<f64> = (0..rows * cols).map(|k| { let x = d[k].max(DESC_CELL / 2.0); if rock[k] { -x } else { x } }).collect();
        let f = std::rc::Rc::new(Field { rows, cols, v });
        self.sd.get_mut(&b).unwrap().push((ci as f64, cj as f64, f.clone(), r0, c0));
        (f, r0, c0)
    }

    /// X の格子の (行, 列)（小数）
    fn ij(&self, x: V3) -> (f64, f64) {
        let d = dot(x, self.c);
        let xx = dot(x, self.e1) * self.r / d;
        let yy = dot(x, self.e2) * self.r / d;
        let o = (self.n - 1) as f64 / 2.0;
        (yy / DESC_CELL + o, xx / DESC_CELL + o)
    }

    /// X の、高さ h の崖の面までの離れ（m）。格子の外は +DESC_REACH
    fn at(&mut self, x: V3, h: f64) -> f64 {
        let (i, j) = self.ij(x);
        let (f, r0, c0) = self.field((h / DESC_BIN).floor() as i64, i, j);
        let (il, jl) = (i - r0 as f64, j - c0 as f64);
        let i0 = (il.floor() as i64).clamp(0, f.rows as i64 - 2) as usize;
        let j0 = (jl.floor() as i64).clamp(0, f.cols as i64 - 2) as usize;
        let di = (il - i0 as f64).clamp(0.0, 1.0);
        let dj = (jl - j0 as f64).clamp(0.0, 1.0);
        let v = f.at(i0, j0) * (1.0 - di) * (1.0 - dj) + f.at(i0 + 1, j0) * di * (1.0 - dj) + f.at(i0, j0 + 1) * (1.0 - di) * dj + f.at(i0 + 1, j0 + 1) * di * dj;
        let nm = (self.n - 1) as f64;
        if i >= 0.0 && i <= nm && j >= 0.0 && j <= nm {
            v
        } else {
            DESC_REACH
        }
    }
}

/// 格子の各点から src（真の所）までの離れ（m。DESC_REACH まで。8 方向に 1 ますずつ広げる）
fn spread(src: &[bool], n0: usize, n1: usize) -> Vec<f64> {
    let mut d: Vec<f64> = src.iter().map(|s| if *s { 0.0 } else { DESC_REACH }).collect();
    let mut steps = vec![];
    for di in [-1i64, 0, 1] {
        for dj in [-1i64, 0, 1] {
            if di != 0 || dj != 0 {
                steps.push((di, dj, DESC_CELL * (di as f64).hypot(dj as f64)));
            }
        }
    }
    for _ in 0..(DESC_REACH / DESC_CELL) as usize + 1 {
        let mut e = d.clone();
        for &(di, dj, c) in &steps {
            for a in 0..n0 as i64 {
                let sa = a - di;
                if sa < 0 || sa >= n0 as i64 {
                    continue;
                }
                for b in 0..n1 as i64 {
                    let sb = b - dj;
                    if sb < 0 || sb >= n1 as i64 {
                        continue;
                    }
                    let k = (a as usize) * n1 + b as usize;
                    let v = d[(sa as usize) * n1 + sb as usize] + c;
                    if v < e[k] {
                        e[k] = v;
                    }
                }
            }
        }
        if e == d {
            break;
        }
        d = e;
    }
    d
}

/// 崖に沿って下る道の覚え（格子・片側の結果）
#[derive(Default)]
pub struct DescCache {
    faces: Vec<((i64, i64, i64), FaceGrid)>,
    desc: HashMap<String, (Vec<V3>, Vec<f64>, Vec<bool>)>,
}

impl DescCache {
    fn face(&mut self, pl: &Planet, p0: V3) -> usize {
        let r = pl.radius;
        let kf = |x: f64| crate::land::city::util::round_i(x * r / DESC_GRID_SNAP);
        let key = (kf(p0[0]), kf(p0[1]), kf(p0[2]));
        if let Some(k) = self.faces.iter().position(|(k, _)| *k == key) {
            return k;
        }
        if self.faces.len() >= DESC_GRIDS {
            self.faces.remove(0);
        }
        let c = unit([key.0 as f64 * DESC_GRID_SNAP, key.1 as f64 * DESC_GRID_SNAP, key.2 as f64 * DESC_GRID_SNAP]);
        self.faces.push((key, FaceGrid::new(pl, c)));
        self.faces.len() - 1
    }
}

/// 崖の面に沿って、p から DESC_PURSUE m 先の所
fn face_ahead(fg: &mut FaceGrid, p: V3, lev: f64, side: f64) -> V3 {
    let (i, j) = fg.ij(p);
    let (f, r0, c0) = fg.field((lev / DESC_BIN).floor() as i64, i, j);
    let (mut i, mut j) = (i - r0 as f64, j - c0 as f64);
    let (m0, m1) = ((f.rows - 1) as f64, (f.cols - 1) as f64);
    // 窓の中の双線形補間
    let val = |a: f64, b: f64| -> f64 {
        let (a, b) = (a.clamp(0.0, m0 - 1e-6), b.clamp(0.0, m1 - 1e-6));
        let (a0, b0) = (a as usize, b as usize);
        let (da, db) = (a - a0 as f64, b - b0 as f64);
        f.at(a0, b0) * (1.0 - da) * (1.0 - db) + f.at(a0 + 1, b0) * da * (1.0 - db)
            + f.at(a0, b0 + 1) * (1.0 - da) * db + f.at(a0 + 1, b0 + 1) * da * db
    };
    let rot = side * fg.hand;
    for _ in 0..(DESC_PURSUE / DESC_CELL) as usize {
        let gi = val(i + 0.5, j) - val(i - 0.5, j);
        let gj = val(i, j + 0.5) - val(i, j - 0.5);
        let gn = gi.hypot(gj);
        if gn < 1e-6 {
            break;
        }
        let (gi, gj) = (gi / gn, gj / gn);
        let e = val(i, j) + DESC_IN;
        if e.abs() > DESC_AIR {
            let sg = e.signum();
            i -= sg * gi;
            j -= sg * gj;
        } else {
            let c = (e / DESC_CELL).clamp(-1.0, 1.0);
            let ni = i + rot * gj - c * gi;
            let nj = j - rot * gi - c * gj;
            i = ni;
            j = nj;
        }
    }
    let o = (fg.n - 1) as f64 / 2.0;
    let x = (j + c0 as f64 - o) * DESC_CELL;
    let y = (i + r0 as f64 - o) * DESC_CELL;
    unit(add(add(scl(fg.c, fg.r), scl(fg.e1, x)), scl(fg.e2, y)))
}

/// cliff_descent の片側（岩を左 side=+1・右 -1 に見る）
fn descend(cache: &mut DescCache, pl: &Planet, p0: V3, t0: V3, h0: f64, side: f64, floor: f64) -> (Vec<V3>, Vec<f64>, Vec<bool>) {
    let r = pl.radius;
    let rd = |x: f64| crate::land::city::util::round_i(x);
    let key = format!("{side}|{}|{}|{}|{}|{}|{}|{}|{}", rd(floor), rd(h0), rd(p0[0] * r), rd(p0[1] * r), rd(p0[2] * r), rd(t0[0] * 100.0), rd(t0[1] * 100.0), rd(t0[2] * 100.0));
    if let Some(hit) = cache.desc.get(&key) {
        return hit.clone();
    }
    if cache.desc.len() > 256 {
        cache.desc.clear();
    }
    let mut fk = cache.face(pl, p0);
    let drop = P::GRADE * DESC_GRADE * DESC_STEP;
    let turns: Vec<f64> = np::linspace(-DESC_TURN, DESC_TURN, DESC_TURNS).iter().map(|x| x.to_radians()).collect();
    let (mut p, mut t, mut h) = (p0, t0, h0);
    let mut out = vec![p];
    let mut hs = vec![h];
    let (mut on, mut bad) = (false, 0usize);
    for _ in 0..(DESC_MAX / DESC_STEP) as usize {
        if h <= floor - DESC_BELOW {
            break;
        }
        let n = cross(p, t);
        let hh: Vec<V3> = turns.iter().map(|a| add(scl(t, a.cos()), scl(n, a.sin()))).collect();
        let hl = h - if on { drop } else { 0.0 };
        {
            let fg = &cache.faces[fk].1;
            let (i_, j_) = fg.ij(p);
            let nm = (fg.n - 1) as f64;
            if i_.min(j_).min(nm - i_).min(nm - j_) * DESC_CELL < DESC_PURSUE + DESC_REACH + 200.0 {
                fk = cache.face(pl, p);
            }
        }
        let fg = &mut cache.faces[fk].1;
        let q = face_ahead(fg, p, hl - DESC_RIM, side);
        let mut k = 0;
        let mut bv = f64::MIN;
        for (kk, x) in hh.iter().enumerate() {
            let v = dot(*x, q);
            if v > bv {
                bv = v;
                k = kk;
            }
        }
        let x = unit(madd(scl(p, r), hh[k], DESC_STEP));
        let s0 = fg.at(x, hl - DESC_RIM);
        if !on && (s0 + DESC_IN).abs() < DESC_AIR {
            on = true;
        }
        let off = s0 > DESC_AIR || s0 < -DESC_DEEP;
        bad = if off || !on { bad + 1 } else { 0 };
        if bad >= if on { DESC_BAD } else { (DESC_FIND / DESC_STEP) as usize } {
            break;
        }
        p = x;
        t = unit(sub(hh[k], scl(p, dot(hh[k], p))));
        h = hl;
        out.push(p);
        hs.push(h);
        if h <= floor {
            let (gp, wp) = P::ground1(pl, p);
            if (gp - r - h).abs() < DESC_LAND && wp <= gp + 0.2 {
                break;
            }
        }
    }
    let (g_, w_) = P::ground(pl, &out);
    let land: Vec<bool> = (0..out.len()).map(|k| (g_[k] - r - hs[k]).abs() < DESC_LAND && w_[k] <= g_[k] + 0.2).collect();
    let res = (out, hs, land);
    cache.desc.insert(key, res.clone());
    res
}

/// 崖に沿って少しずつ下る道（A-56）。(向きの並び（p0 から）, レールの標高) か None
pub fn cliff_descent(cache: &mut DescCache, pl: &Planet, p0: V3, t0: V3, h0: f64, goal: V3, h_goal: f64) -> Option<(Vec<V3>, Vec<f64>)> {
    let t0 = unit(sub(t0, scl(p0, dot(t0, p0))));
    let fk = cache.face(pl, p0);
    let base = {
        let fg = &cache.faces[fk].1;
        let v: Vec<f64> = (0..fg.g.len()).map(|k| if fg.wet[k] { fg.g[k].max(0.0) } else { fg.g[k] }).collect();
        np::percentile(&v, 10.0) + DESC_DONE
    };
    let stop = (h_goal + DESC_DONE).max(base);
    if h0 <= stop {
        return Some((vec![p0], vec![h0]));
    }
    let mut best: Option<(f64, Vec<V3>, Vec<f64>)> = None;
    for side in [1.0, -1.0] {
        let (out, hs, land) = descend(cache, pl, p0, t0, h0, side, base);
        let Some(j) = (0..hs.len()).find(|&k| hs[k] <= stop && land[k]) else { continue };
        let d = acos_c(dot(out[j], goal));
        if best.as_ref().map_or(true, |b| d < b.0) {
            best = Some((d, out[..=j].to_vec(), hs[..=j].to_vec()));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// 途中の駅の線路の点（町の横）と、駅の向き
pub fn through(node: &Node, prev_d: V3, next_d: V3, r: f64) -> (V3, V3) {
    let d = node.d;
    let t = sub(next_d, prev_d);
    let t = unit(sub(t, scl(d, dot(t, d))));
    let mut side = unit(cross(d, t));
    let u = add(unit(sub(prev_d, scl(d, dot(prev_d, d)))), unit(sub(next_d, scl(d, dot(next_d, d)))));
    if dot(side, u) < 0.0 {
        side = scl(side, -1.0);
    }
    let off = node.sta;
    (unit(add(scl(d, r), scl(side, off))), t)
}

/// 線路の真ん中の s_ m の所の (点, 前, 上, 右)（惑星ローカル）
pub fn frame_at(pm: &[V3], u: &[V3], s: &[f64], s_: f64) -> (V3, V3, V3, V3) {
    let i = (np::ss_left(s, s_) as i64 - 1).clamp(0, pm.len() as i64 - 2) as usize;
    let f = (s_ - s[i]) / (s[i + 1] - s[i]).max(1e-9);
    let p = add(scl(pm[i], 1.0 - f), scl(pm[i + 1], f));
    let t = unit(sub(pm[i + 1], pm[i]));
    let uu = unit(sub(u[i], scl(t, dot(u[i], t))));
    (p, t, uu, cross(uu, t))
}

/// 地上・高架の駅のホームの外の縁から、町の側の地面まで下りる階段（A-45）
pub fn down_stair(pl: &Planet, p: V3, u: V3, out: V3) -> Option<(f64, Vec<(i64, i64)>)> {
    let x = np::arange(0.0, DOWN_MAX, 1.0);
    let pts: Vec<V3> = x.iter().map(|xi| add(madd(p, out, STAIR_X + xi), scl(u, 1.0 - STAIR_RISE * xi))).collect();
    let (g, wl) = P::ground(pl, &np::units(&pts));
    let hit = (0..pts.len()).find(|&k| norm(pts[k]) <= g[k] + 0.3)?;
    let run = x[hit];
    if run < DOWN_MIN {
        return None;
    }
    let k = (run as usize).min(x.len() - 1);
    if wl[k] > g[k] + 0.2 {
        return None;
    }
    let mut legs = vec![];
    let n = (run / build::STAIR_S).ceil() as i64 + 2;
    let mut j = DOWN_LEG / 2;
    while j < n - 4 {
        let xi = (crate::land::city::util::round_i(run - j as f64 * build::STAIR_S)).clamp(0, x.len() as i64 - 1) as usize;
        let y_bot = (1.0 - STAIR_RISE * run) + (j.div_euclid(2) - 1) as f64 * build::STAIR_S;
        let depth = norm(madd(p, u, y_bot)) - g[xi];
        if depth > build::STAIR_S {
            legs.push((j, (depth / build::STAIR_S).ceil() as i64));
        }
        j += DOWN_LEG;
    }
    Some((run, legs))
}

/// 駅から町の縁までの道（A-39）。駅の階段（down）もここで決める
pub fn access_roads(pl: &Planet, grid: &Grid, nodes: &[Node], lines: &mut [Line]) -> Vec<Access> {
    let r = grid.r;
    let mut out = vec![];
    // 掘る所（トンネル・切り通し・駅）に足もとが掛かる階段は、下りた所に地面が無いので使わない
    let (ba, bb, br) = bores_of(lines).unwrap_or_default();
    let dug = |q: V3| (0..ba.len()).any(|i| {
        let (ab, aq) = (sub(bb[i], ba[i]), sub(q, ba[i]));
        let t = (dot(aq, ab) / dot(ab, ab).max(1e-9)).clamp(0.0, 1.0);
        norm(sub(aq, scl(ab, t))) < br[i] + 0.3
    });
    for ln in lines.iter_mut() {
        let s = np::cumlen(&ln.p);
        let lid = ln.id.clone();
        for st in ln.stations.iter_mut() {
            let Some(n) = nodes.iter().find(|n| n.id == st.node) else { continue };
            if st.alias {
                continue;
            }
            let (p, _t, u, right) = frame_at(&ln.p, &ln.u, &s, st.s);
            let pd = unit(p);
            let mut side = if dot(right, sub(n.d, pd)) >= 0.0 { 1.0 } else { -1.0 };
            let (mut out_x, mut out_y) = (ACCESS_OUT, 0.0);
            st.down.clear();
            let stair = |side: f64| down_stair(pl, p, u, scl(right, side))
                .filter(|x| !dug(add(madd(p, right, side * (STAIR_X + x.0)), scl(u, 1.0 - STAIR_RISE * x.0))));
            let mut dn = stair(side);
            if dn.is_none() {
                dn = stair(-side);
                if dn.is_some() {
                    side = -side;
                }
            }
            if let Some((run, legs)) = dn {
                st.down = vec![(side, run, legs)];
                // 高い階段は、線路の坂の分だけ下りた所がずれる
                (out_x, out_y) = (STAIR_X + run + 1.5, 1.0 - STAIR_RISE * run);
            }
            let a = unit(add(madd(p, right, side * out_x), scl(u, out_y)));
            let v = sub(a, scl(n.d, dot(a, n.d)));
            if norm(v) < 1e-12 {
                continue;
            }
            let v = unit(v);
            let an = n.edge / r;
            let b = unit(add(scl(n.d, an.cos()), scl(v, an.sin())));
            let gap = acos_c(dot(a, n.d)) * r - n.edge;
            if gap < ACCESS_MIN {
                continue;
            }
            let mut pts = vec![a, b];
            if gap > ACCESS_GRID {
                let (s_, t_) = (grid.nearest(a, None), grid.nearest(b, None));
                let path = grid.astar(s_, t_, |i, j, l, _e| {
                    let mut c = l + 10.0 * (grid.h[j] - grid.h[i]).abs();
                    if grid.water[j] || grid.water[i] {
                        c += 50.0 * l;
                    }
                    c
                }, None);
                if let Some(path) = path {
                    let mut q = vec![a];
                    if path.len() > 2 {
                        q.extend(path[1..path.len() - 1].iter().map(|&k| grid.d[k]));
                    }
                    q.push(b);
                    pts = q;
                }
            }
            let d = if pts.len() > 2 { smooth_path(&pts, r, ACCESS_STEP, 20) } else { densify(&pts, r, ACCESS_STEP) };
            out.push(Access { node: n.id.clone(), line: lid.clone(), p: d });
        }
    }
    out
}

/// 地上の駅：ホームのまわりで地面がレールより高ければ、そこを掘る（切り通しの駅。cavern）
pub fn station_cut(pl: &Planet, st: &mut Station, pm: &[V3], u: &[V3], s: &[f64], g: &[f64]) {
    let half = build::STATION_LEN as f64 / 2.0 + 2.0;
    let r: Vec<f64> = pm.iter().map(|x| norm(*x)).collect();
    let m: Vec<usize> = (0..s.len()).filter(|&k| (s[k] - st.s).abs() < half).collect();
    if m.is_empty() {
        return;
    }
    let (p, _, _uu, rr) = frame_at(pm, u, s, st.s);
    let gs = side_ground(pl, &np::units(&[sub(p, rr), p, add(p, rr)]))[1];
    let a = m.iter().map(|&k| g[k] - r[k]).fold(f64::MIN, f64::max);
    let b = gs[0].max(gs[1]) - norm(p);
    if a.max(b) <= CUT_ABOVE {
        return;
    }
    let mut cav = vec![];
    let ks = np::linspace(st.s - half, st.s + half, 7);
    for k in 0..6 {
        let (pa, _, ua, ra_) = frame_at(pm, u, s, ks[k]);
        let (pb, _, ub, rb_) = frame_at(pm, u, s, ks[k + 1]);
        for x in [-STATION_CUT_X, STATION_CUT_X] {
            cav.push((madd(madd(pa, ua, STATION_CUT_UP), ra_, x), madd(madd(pb, ub, STATION_CUT_UP), rb_, x), STATION_CUT_R));
        }
    }
    st.cavern = cav;
}

/// 斜面の駅（両側の地面の差が大きい）は谷側へホームを張り出す
pub fn station_ledges(pl: &Planet, sts: &mut [Station], pm: &[V3], u: &[V3]) {
    let s = np::cumlen(pm);
    for st in sts.iter_mut() {
        let (p, _, _, rr) = frame_at(pm, u, &s, st.s);
        let gs = side_ground(pl, &np::units(&[sub(p, rr), p, add(p, rr)]))[1];
        st.ledge = if (gs[0] - gs[1]).abs() <= STATION_LEDGE { 0 } else if gs[0] < gs[1] { 1 } else { -1 };
    }
}

/// 道 D で線路の高さが作れ、平らでない所でレールが地面から離れすぎないか（A-54）
pub fn shelf_ok(pl: &Planet, d: &[V3]) -> bool {
    match profile(pl, d, None) {
        None => false,
        Some((pm, g, w)) => shelf_fits(&pm, &g, &w, &side_ground(pl, d), None),
    }
}

/// 平らでない所でレールが地面から SHELF_DEV m より離れないか（A-54）
pub fn shelf_fits(pm: &[V3], g: &[f64], w: &[f64], gs: &[[f64; 2]], span: Option<&[bool]>) -> bool {
    let mut st = steep_mask(gs);
    if g.len() > 2 {
        let gr = np::gradient(g);
        for i in 0..st.len() {
            st[i] = st[i] || gr[i].abs() / P::STEP > SHELF_SLOPE;
        }
    }
    if let Some(sp) = span {
        for i in 0..st.len() {
            st[i] = st[i] && !sp[i];
        }
    }
    !(0..pm.len()).any(|i| st[i] && (norm(pm[i]) - g[i]).abs() * if w[i] <= g[i] + 0.2 { 1.0 } else { 0.0 } > SHELF_DEV)
}

// ---------------------------------------------------------------------------
// 港とフェリー
// ---------------------------------------------------------------------------

/// フェリーの通れる海の、つながりごとの番号（1 から。海でない点は 0）と、いちばん広い海（外海）の番号
fn seas(grid: &Grid) -> (Vec<usize>, usize) {
    let n = grid.d.len();
    let sea = |i: usize| grid.water[i] && grid.depth[i] > FERRY_DEPTH;
    let mut id = vec![0; n];
    let (mut last, mut wide) = (0, (0, 0));
    for i in 0..n {
        if id[i] != 0 || !sea(i) {
            continue;
        }
        last += 1;
        id[i] = last;
        let (mut size, mut stack) = (0, vec![i]);
        while let Some(k) = stack.pop() {
            size += 1;
            for e in grid.neighbors(k) {
                let j = grid.nb_b[e];
                if id[j] == 0 && sea(j) && grid.depth_mid[e] > FERRY_DEPTH {
                    id[j] = last;
                    stack.push(j);
                }
            }
        }
        if size > wide.0 {
            wide = (size, last);
        }
    }
    (id, wide.1)
}

/// 港：港の集落と、外海へ出られる港の無い大陸に作る港
pub fn ports(pl: &Planet, grid: &Grid, nodes: &[Node], towns: &[Town]) -> Vec<Port> {
    let r = grid.r;
    let lab = grid.land_labels();
    let land = grid.land_mask();
    let mut coast = vec![false; grid.d.len()];
    for i in 0..grid.d.len() {
        if !land[i] {
            continue;
        }
        let nb = grid.neighbors(i);
        let wet = nb.clone().any(|e| grid.water[grid.nb_b[e]]);
        let deep = nb.clone().any(|e| grid.depth[grid.nb_b[e]] > FERRY_DEPTH);
        if wet && deep {
            coast[i] = true;
        }
    }
    // 陸に囲まれた入り江でなく、外海に面した岸
    let (sea, open) = seas(grid);
    let outer: Vec<bool> = (0..grid.d.len()).map(|i| coast[i] && grid.neighbors(i).any(|e| sea[grid.nb_b[e]] == open)).collect();
    let mut out: Vec<Port> = vec![];
    for c in towns {
        if c.stype != "port" {
            continue;
        }
        let d = unit(sub(c.x, pl.center));
        let i = grid.nearest(d, Some(&coast));
        if !coast[i] || acos_c(dot(grid.d[i], d)) * r > 1500.0 {
            continue;
        }
        let tp = town_port(pl, grid, c, &port_name(&c.name), &format!("p:{}", c.id), lab[i]);
        out.push(tp.unwrap_or_else(|| port_at(pl, grid, i, &port_name(&c.name), &format!("p:{}", c.id), lab[i], (&sea, open))));
    }
    let have: std::collections::HashSet<i64> = out.iter().filter(|p| sea[p.deep] == open).map(|p| p.cont).collect();
    let mut by_cont: std::collections::BTreeMap<i64, Vec<&Node>> = Default::default();
    for n in nodes {
        let k = grid.nearest(n.d, Some(&land));
        by_cont.entry(lab[k]).or_default().push(n);
    }
    for (cid, ns) in by_cont {
        if have.contains(&cid) || cid < 0 {
            continue;
        }
        // max(ns, key=(mega, r))：同じ値なら最初の物
        let mut big = ns[0];
        for n in &ns[1..] {
            if (n.mega, n.r) > (big.mega, big.r) {
                big = n;
            }
        }
        let mut m: Vec<bool> = (0..grid.d.len()).map(|k| outer[k] && lab[k] == cid).collect();
        if !m.iter().any(|x| *x) {
            // 入り江の港がもうあるなら、それで足りる
            if out.iter().any(|p| p.cont == cid) {
                continue;
            }
            m = (0..grid.d.len()).map(|k| coast[k] && lab[k] == cid).collect();
        }
        if !m.iter().any(|x| *x) {
            // 深い海に面した岸が無い島：海に面した岸ならどこでも港にする（どの島にも港を作る。A-58）
            m = (0..grid.d.len()).map(|k| lab[k] == cid && land[k] && grid.neighbors(k).any(|e| grid.water[grid.nb_b[e]])).collect();
            if !m.iter().any(|x| *x) {
                continue;
            }
        }
        let mut name = port_name(&big.name);
        if out.iter().any(|p| p.name == name) {
            name = format!("{}外港", name.trim_end_matches('港')); // 入り江の港と別に、外海の側に作る
        }
        // 町に近い岸から順に、桟橋の先から沖まで浅瀬の無い所
        let mut near: Vec<(f64, usize)> = (0..m.len()).filter(|&k| m[k]).map(|k| (acos_c(dot(grid.d[k], big.d)), k)).collect();
        near.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        let at = |i: usize| port_at(pl, grid, i, &name, &format!("p:{}", big.id), cid, (&sea, open));
        out.push(near.iter().take(60).map(|x| at(x.1)).find(|p| clear_way(pl, grid, p)).unwrap_or_else(|| at(near[0].1)));
    }
    out
}

/// 桟橋の先から沖の点まで、まっすぐ船が通れるか
fn clear_way(pl: &Planet, grid: &Grid, p: &Port) -> bool {
    let r = pl.radius;
    let tip = add(scl(p.d, r), scl(p.out, PIER_LEN));
    let way: Vec<V3> = np::linspace(0.0, 1.0, 60).iter().map(|t| unit(add(scl(tip, 1.0 - t), scl(grid.d[p.deep], t * r)))).collect();
    let (g, w) = P::ground(pl, &way);
    (0..way.len()).all(|k| w[k] - g[k] > 1.5)
}

/// 町の名前からの港の名前（港町の「〇〇港」「〇〇港62」は「〇〇港港」「〇〇港62港」にしない）
pub fn port_name(town: &str) -> String {
    if town.trim_end_matches(|c: char| c.is_ascii_digit()).ends_with('港') { town.to_string() } else { format!("{town}港") }
}

/// 島の港の駅を置く所の、岸から陸へ入る距離（m）
pub const HARBOR_IN: f64 = 90.0;
/// 港の駅を足さない、町と港の近さ（m）：港町は町の駅がそのまま港の駅
pub const HARBOR_NEAR: f64 = 260.0;

/// 島（大都市の無い陸地）の港の、線路の駅の点（id "harbor:{港の id}"）
pub fn island_port_nodes(pl: &Planet, grid: &Grid, nodes: &[Node], port_list: &[Port]) -> Vec<Node> {
    let r = pl.radius;
    let lab = grid.land_labels();
    let land = grid.land_mask();
    let cont: Vec<i64> = nodes.iter().map(|n| lab[grid.nearest(n.d, Some(&land))]).collect();
    let mut out = vec![];
    for p in port_list {
        let on: Vec<usize> = (0..nodes.len()).filter(|&k| cont[k] == p.cont).collect();
        if on.is_empty() || on.iter().any(|&k| nodes[k].mega) {
            continue;
        }
        if on.iter().any(|&k| acos_c(dot(nodes[k].d, p.d)) * r < nodes[k].r + HARBOR_NEAR) {
            continue;
        }
        let d = unit(sub(scl(p.d, r), scl(p.out, HARBOR_IN)));
        out.push(Node { id: format!("harbor:{}", p.id), name: p.name.clone(), d, r: 25.0, kind: "harbor".into(), mega: false, size: tier::size_of("harbor", 25.0), sta: 25.0 + TOWN_GAP, edge: 25.0 });
    }
    out
}

fn town_port(pl: &Planet, grid: &Grid, c: &Town, name: &str, pid: &str, cont: i64) -> Option<Port> {
    let f: M3 = c.f?;
    let r = pl.radius;
    let root = madd(c.x, f[2], TOWN_PIER_Z);
    let d0 = unit(sub(root, pl.center));
    let out = unit(sub(f[2], scl(d0, dot(f[2], d0))));
    let t = np::linspace(-40.0, 400.0, 221);
    let line: Vec<V3> = t.iter().map(|tt| unit(add(scl(d0, r), scl(out, *tt)))).collect();
    let (g, w) = P::ground(pl, &line);
    let wet0 = (0..line.len()).find(|&k| w[k] - g[k] > 0.5)?;
    let k = wet0.saturating_sub(1);
    let d = line[k];
    let far = unit(add(scl(d, r), scl(out, PIER_LEN + 120.0)));
    let sea: Vec<bool> = (0..grid.d.len()).map(|i| grid.water[i] && grid.depth[i] > FERRY_DEPTH).collect();
    if !sea.iter().any(|x| *x) {
        return None;
    }
    let deep = grid.nearest(far, Some(&sea));
    if acos_c(dot(grid.d[deep], far)) * r > 1500.0 {
        return None;
    }
    let tip = unit(add(scl(d, r), scl(out, PIER_LEN)));
    let mut seg: Vec<V3> = np::linspace(20.0, PIER_LEN, 12).iter().map(|x| unit(add(scl(d, r), scl(out, *x)))).collect();
    for tt in np::linspace(0.0, 1.0, 60) {
        seg.push(unit(add(scl(tip, 1.0 - tt), scl(grid.d[deep], tt))));
    }
    let (g2, w2) = P::ground(pl, &seg);
    if !(0..seg.len()).all(|k| w2[k] - g2[k] > 1.0) {
        return None;
    }
    Some(Port { id: pid.into(), name: name.into(), d, out, cont, deep, town: true, berths: (0, 0) })
}

fn port_at(pl: &Planet, grid: &Grid, i: usize, name: &str, pid: &str, cont: i64, (sea, open): (&[usize], usize)) -> Port {
    let mut deep = grid.nb_b[grid.start[i]];
    // 外海に出られる点の中で、いちばん深い点（無ければ、ただいちばん深い点）
    let mut best = (false, f64::MIN);
    for e in grid.neighbors(i) {
        let j = grid.nb_b[e];
        let x = (sea[j] == open && open > 0, grid.depth[j]);
        if x > best {
            best = x;
            deep = j;
        }
    }
    let (a, b) = (grid.d[i], grid.d[deep]);
    let line: Vec<V3> = np::linspace(0.0, 1.0, 160).iter().map(|t| unit(add(scl(a, 1.0 - t), scl(b, *t)))).collect();
    let (g, w) = P::ground(pl, &line);
    let k = match (0..line.len()).find(|&k| w[k] - g[k] > 0.5) {
        Some(j) => j.saturating_sub(1),
        None => line.len() - 1,
    };
    let d = line[k];
    let out = unit(sub(b, scl(d, dot(b, d))));
    Port { id: pid.into(), name: name.into(), d, out, cont, deep, town: false, berths: (0, 0) }
}

/// 船の着く所（桟橋の先の横木の右左）の間（m）と、船の幅の半分（m）
pub const BERTH: f64 = 20.0;
const SHIP_HALF: f64 = 8.0;
/// 着く所からまっすぐ出る長さ（m）。船の長さより長い
const FAIRWAY: f64 = 80.0;
/// 着く所の番号（桟橋の真ん中から右・左の順）
const BERTHS: [i32; 7] = [0, 1, -1, 2, -2, 3, -3];
/// 船の通る所の、いちばん浅い所（m）
const DRAFT: f64 = 1.6;
/// すれ違う船が右へ寄る幅（m）
pub const LANE: f64 = 11.0;

/// 岸と島をつなげる海の点：陸のまとまり 2 つ以上に面していて、狭すぎない海
pub fn voyage_sea(grid: &Grid) -> Vec<bool> {
    let (sea, _) = seas(grid);
    let lab = grid.land_labels();
    let n = sea.iter().max().map_or(0, |m| m + 1);
    let mut size = vec![0; n];
    let mut lands: Vec<std::collections::HashSet<i64>> = vec![Default::default(); n];
    for i in 0..sea.len() {
        size[sea[i]] += 1;
        if sea[i] > 0 {
            lands[sea[i]].extend(grid.neighbors(i).map(|e| lab[grid.nb_b[e]]).filter(|l| *l >= 0));
        }
    }
    sea.iter().map(|&k| k > 0 && size[k] >= 30 && lands[k].len() >= 2).collect()
}

/// 港の桟橋の先から、右へ x・沖へ z m の向き
fn off_tip(p: &Port, r: f64, x: f64, z: f64) -> V3 {
    unit(add(scl(p.d, r), add(scl(p.out, PIER_LEN + z), scl(cross(p.d, p.out), x))))
}

/// 着く所 b に船が出入りできるか
fn berth_ok(pl: &Planet, p: &Port, b: i32) -> bool {
    let q: Vec<V3> = (0..=8).flat_map(|k| [-SHIP_HALF, 0.0, SHIP_HALF].map(|x| off_tip(p, pl.radius, b as f64 * BERTH + x, k as f64 * FAIRWAY / 8.0))).collect();
    let (g, w) = P::ground(pl, &q);
    (0..q.len()).all(|k| w[k] - g[k] > DRAFT)
}

/// 港から沖の点までの道：(沖の点, 途中の向き)
type Lead = (usize, Vec<V3>);

fn lead_of(pl: &Planet, grid: &Grid, p: &Port, good: &[bool]) -> Option<Lead> {
    if !berth_ok(pl, p, 0) {
        return None;
    }
    sea_way(pl, grid, off_tip(p, pl.radius, 0.0, FAIRWAY), &|k| good[k])
}

/// 岸の向き d（沖の向き out）に、島へ渡る船の来られる桟橋を作れるか（港町の場所選び）
pub fn port_site(pl: &Planet, grid: &Grid, good: &[bool], d: V3, out: V3) -> bool {
    let r = pl.radius;
    if acos_c(dot(grid.d[grid.nearest(d, Some(good))], d)) * r > 1800.0 {
        return false;
    }
    let line: Vec<V3> = np::linspace(-40.0, 400.0, 111).iter().map(|t| unit(add(scl(d, r), scl(out, *t)))).collect();
    let (g, w) = P::ground(pl, &line);
    let Some(k) = (0..line.len()).find(|&k| w[k] - g[k] > 0.5) else { return false };
    let d = line[k.saturating_sub(1)];
    let out = unit(sub(out, scl(d, dot(out, d))));
    let p = Port { id: String::new(), name: String::new(), d, out, cont: 0, deep: 0, town: true, berths: (0, 0) };
    lead_of(pl, grid, &p, good).is_some()
}

/// 岸の点 near（近い順）から、船の来られる港を探す
fn fit_port(pl: &Planet, grid: &Grid, near: &[usize], good: &[bool], name: &str, pid: &str, cont: i64) -> Option<(Port, Lead)> {
    let sea: Vec<usize> = good.iter().map(|g| *g as usize).collect();
    near.iter().find_map(|&i| {
        let p = port_at(pl, grid, i, name, pid, cont, (&sea, 1));
        lead_of(pl, grid, &p, good).map(|l| (p, l))
    })
}

/// 海の点 a から b までまっすぐ、両わき side_m まで深い所が続いているか
fn clear(pl: &Planet, a: V3, b: V3, side_m: f64) -> bool {
    let r = pl.radius;
    let n = ((acos_c(dot(a, b)) * r / 20.0).ceil() as usize).max(1);
    let side = unit(cross(a, b));
    let q: Vec<V3> = (0..=n).flat_map(|k| {
        let c = unit(np::lerp(a, b, k as f64 / n as f64));
        [-1.0, -0.5, 0.0, 0.5, 1.0].map(|x| unit(add(scl(c, r), scl(side, x * side_m))))
    }).collect();
    let (g, w) = P::ground(pl, &q);
    (0..q.len()).all(|k| w[k] - g[k] > WAY_DEPTH)
}

/// 折れ線の途中の点を、海の上をまっすぐ行ける限り飛ばす
fn pull(pl: &Planet, d: &[V3], side_m: f64) -> Vec<V3> {
    let mut out = vec![d[0]];
    let mut i = 0;
    while i + 1 < d.len() {
        let mut j = (i + 48).min(d.len() - 1);
        while j > i + 1 && (dot(d[i], d[j]) > 1.0 - 1e-12 || !clear(pl, d[i], d[j], side_m)) {
            j = i + (j - i) / 2;
        }
        out.push(d[j]);
        i = j;
    }
    out
}

/// 沖の点 e（向き out）から半径 rad の円で曲がり、点 t へまっすぐ向くまでの点（8 m おき）。right：右回り
fn swing(r: f64, e: V3, out: V3, t: V3, rad: f64, right: bool) -> Option<Vec<V3>> {
    let (x, z) = (cross(e, out), unit(sub(out, scl(e, dot(out, e)))));
    let v = sub(scl(t, r / dot(t, e)), scl(e, r));
    let (tx, tz) = (dot(v, x), dot(v, z));
    let s = if right { 1.0 } else { -1.0 };
    let mut pts = vec![];
    let mut toward = false;
    let mut a = 0.0f64;
    while a < 1.7 * std::f64::consts::PI {
        let (px, pz) = (s * rad * (1.0 - a.cos()), rad * a.sin());
        pts.push(unit(add(scl(e, r), add(scl(x, px), scl(z, pz)))));
        let (hx, hz) = (s * a.sin(), a.cos());
        // 行き先が、向いている方の曲がる側に何度あるか
        let off = s * ((tx - px) * hz - (tz - pz) * hx);
        let ahead = (tx - px) * hx + (tz - pz) * hz;
        if ahead > 0.0 && (toward && off <= 0.0 || off.abs() < 0.05 * ahead) {
            return Some(pts);
        }
        toward = off > 0.0;
        a += 8.0 / rad;
    }
    None
}

/// 折れ線 q の両わき x m（from〜最後から from 番目）が、船の通れる深さか
fn lane_deep(pl: &Planet, q: &[V3], x: f64, from: usize) -> bool {
    let (r, k) = (pl.radius, q.len());
    let pts: Vec<V3> = (from..k.saturating_sub(from)).map(|i| {
        let side = unit(cross(q[i], sub(q[(i + 1).min(k - 1)], q[i.saturating_sub(1)])));
        unit(add(scl(q[i], r), scl(side, x)))
    }).collect();
    let (g, w) = P::ground(pl, &pts);
    (0..pts.len()).all(|i| w[i] - g[i] > DRAFT)
}

/// 両端 pin 点を動かさずに、n 回ならす
fn ease(q: &mut [V3], n: usize, pin: usize) {
    for _ in 0..n {
        let old = q.to_vec();
        for i in pin..q.len().saturating_sub(pin) {
            q[i] = unit(add(scl(old[i], 0.5), scl(add(old[i - 1], old[i + 1]), 0.25)));
        }
    }
}

/// 着く所からまっすぐ出て、円を描いて本線 mid に合流する道：(点, 合流する mid の番号)。cap：合流する所までの距離の上限（m）
fn leave(pl: &Planet, p: &Port, b: i32, mid: &[V3], cap: f64) -> Option<(Vec<V3>, usize)> {
    let r = pl.radius;
    let pier = |z: f64| off_tip(p, r, b as f64 * BERTH, z);
    let e = pier(FAIRWAY);
    let deep = |w: &[V3], t: usize| -> Option<(Vec<V3>, usize)> {
        let mut q: Vec<V3> = (0..4).map(|k| pier(k as f64 * FAIRWAY / 4.0)).collect();
        q.extend(w);
        q.push(mid[t]);
        let line = resample(&q, r, 10.0);
        [0.0, SHIP_HALF, -SHIP_HALF].iter().all(|x| lane_deep(pl, &line, *x, 0)).then_some((q, t))
    };
    let fars = || [600.0, 400.0, 250.0, 150.0, 100.0].into_iter().filter(|f| *f <= cap);
    for far in fars() {
        let Some(t) = (0..mid.len()).find(|&k| acos_c(dot(mid[k], e)) * r > far) else { continue };
        for rad in [120.0, 90.0, 65.0] {
            let mut ways: Vec<Vec<V3>> = [true, false].into_iter().filter_map(|s| swing(r, e, p.out, mid[t], rad, s)).collect();
            ways.sort_by_key(|w| w.len());
            if let Some(x) = ways.iter().find_map(|w| deep(w, t)) {
                return Some(x);
            }
        }
    }
    // 円を描く広さが無い所：向きの変わりが小さければ、そのまま合流する（角はあとでならす）
    for far in fars() {
        let Some(t) = (0..mid.len()).find(|&k| acos_c(dot(mid[k], e)) * r > far) else { continue };
        if dot(unit(sub(mid[t], e)), p.out) > 0.6 {
            if let Some(x) = deep(&[e], t) {
                return Some(x);
            }
        }
    }
    None
}

/// 10 m おきの折れ線の曲がりのきつさ：60 m の間に向きの変わる角の最大（rad）
fn bend(q: &[V3]) -> f64 {
    let way = |i: usize| unit(sub(q[i + 3], q[i]));
    (0..q.len().saturating_sub(9)).map(|i| acos_c(dot(way(i), way(i + 6)))).fold(0.0, f64::max)
}
/// これより緩やかなら、そのまま使う（半径 120 m の円で 0.5）
const BEND_OK: f64 = 0.62;

/// 港 a の着く所 ba から港 b の着く所 bb までの航路：(点, 向き, 右と左に分かれてすれ違えるか)。
/// 浅瀬から離れた道から順に試し、緩やかに曲がる物が無ければ、いちばん緩やかな物
/// far：これより長い遠回りはしない（m）
fn sail(pl: &Planet, grid: &Grid, sea: &[usize], shoals: &mut Shoals, far: f64, a: (&Port, &Lead, i32), b: (&Port, &Lead, i32)) -> Option<(Vec<V3>, Vec<V3>, bool)> {
    let mut best: Option<(f64, Vec<V3>)> = None;
    for (k, side_m) in [70.0, 40.0, 20.0].into_iter().enumerate() {
        if let Some(x) = sail_way(pl, grid, sea, &mut shoals[k], far, a, b, side_m) {
            if best.as_ref().map_or(true, |y| x.0 < y.0) {
                best = Some(x);
            }
            if best.as_ref().unwrap().0 < BEND_OK {
                break;
            }
        }
    }
    let q = best?.1;
    let wide = [LANE + SHIP_HALF, -LANE - SHIP_HALF].iter().all(|x| lane_deep(pl, &q, *x, 8));
    let w = P::ground(pl, &q).1;
    Some(((0..q.len()).map(|i| scl(q[i], w[i])).collect(), q, wide))
}

/// 浅瀬で通れないと分かった格子の区間（浅瀬から離れる幅ごと）。航路をまたいで覚えておく
type Shoals = [std::collections::HashSet<(usize, usize)>; 3];

/// 浅瀬から side_m 離れて行く航路：(曲がりのきつさ, 点)
#[allow(clippy::too_many_arguments)]
fn sail_way(pl: &Planet, grid: &Grid, sea: &[usize], shoal: &mut std::collections::HashSet<(usize, usize)>, far: f64, (a, la, ba): (&Port, &Lead, i32), (b, lb, bb): (&Port, &Lead, i32), side_m: f64) -> Option<(f64, Vec<V3>)> {
    let r = pl.radius;
    if sea[la.0] != sea[lb.0] {
        return None;
    }
    // 格子の点の間に細い浅瀬があれば、その区間を避けて引き直す（X-68）
    let mut path = vec![];
    for _ in 0..60 {
        let Some(q) = grid.astar(la.0, lb.0, |i, j, l, e| {
            // 浅瀬のある区間は、ほかに道が無いときだけ（細かい道でよける）
            let k = if shoal.contains(&(i.min(j), i.max(j))) { 10.0 } else { 1.0 };
            if grid.depth_mid[e] <= FERRY_DEPTH { f64::INFINITY } else { l * k * (1.0 + 2.0 / grid.depth[j].max(1.0)) }
        }, Some(&|j: usize| sea[j] == sea[la.0])) else { break };
        path = q;
        if path.windows(2).map(|w| acos_c(dot(grid.d[w[0]], grid.d[w[1]])) * r).sum::<f64>() > far {
            return None;
        }
        let n = shoal.len();
        shoal.extend(path.windows(2).filter(|w| !clear(pl, grid.d[w[0]], grid.d[w[1]], side_m)).map(|w| (w[0].min(w[1]), w[0].max(w[1]))));
        if shoal.len() == n {
            break;
        }
    }
    if path.is_empty() {
        return None;
    }
    let mut mid = la.1.clone();
    for (i, &k) in path.iter().enumerate() {
        if i > 0 && shoal.contains(&(path[i - 1].min(k), path[i - 1].max(k))) {
            if let Some((_, w)) = sea_way(pl, grid, grid.d[path[i - 1]], &|q| q == k) {
                mid.extend(w);
            }
        }
        mid.push(grid.d[k]);
    }
    mid.extend(lb.1.iter().rev());
    let mid = resample(&pull(pl, &mid, side_m), r, SEA_STEP);
    let mut best: Option<(f64, Vec<V3>)> = None;
    for (cap, n) in [600.0, 250.0, 100.0].into_iter().flat_map(|cap| [60, 20, 6, 2].map(|n| (cap, n))) {
        let mut m = mid.clone();
        ease(&mut m, n, 1);
        let Some((mut d, ka)) = leave(pl, a, ba, &m, cap) else { continue };
        m.drain(..=ka);
        m.reverse();
        let Some((mut e, kb)) = leave(pl, b, bb, &m, cap) else { continue };
        m.drain(..=kb);
        m.reverse();
        e.reverse();
        d.extend(m);
        d.extend(e);
        let d = resample(&d, r, 10.0);
        // 桟橋の前（まっすぐな所）は動かさずに、合流の角と浅瀬をよける角をならす
        for k in [12, 40, 150] {
            let mut q = d.clone();
            ease(&mut q, k, 7);
            if ![0.0, SHIP_HALF, -SHIP_HALF].iter().all(|x| lane_deep(pl, &q, *x, 0)) {
                continue;
            }
            let x = bend(&q);
            if best.as_ref().map_or(true, |y| x < y.0) {
                best = Some((x, q));
            }
            if x < BEND_OK {
                return best;
            }
        }
    }
    best
}

/// 行き先の無人の島の名前
const ISLES: [&str; 24] = ["カモメ", "イルカ", "ホタル", "サンゴ", "ナギサ", "シラナミ", "ウミネコ", "ツキミ", "アオサギ", "トビウオ", "ハマユウ", "オキツ",
    "シオサイ", "マツカゼ", "クジラ", "アサナギ", "ヨイヤミ", "タマモ", "ハヤブサ", "ミサゴ", "カガリ", "ソラマメ", "ユウナギ", "ワダツミ"];

/// フェリーの航路（X-68）。どの港にも、別の島（陸のまとまり）へ渡る便を通す。
///
/// 1. 大陸どうしを港の組で最小全域木につなぐ
/// 2. まだ便の無い港は、いちばん行きやすい別の島の港へ。近くに港のある島が無ければ、無人の島に港を作る
/// 3. それでも船の来られない港（陸に閉じた湖など）はやめる
pub fn voyages(pl: &Planet, grid: &Grid, ports: &mut Vec<Port>) -> Vec<Ferry> {
    let r = grid.r;
    let good = voyage_sea(grid);
    if !good.iter().any(|x| *x) {
        ports.clear();
        return vec![];
    }
    let (sea, _) = seas(grid);
    let lab = grid.land_labels();
    let dist = |a: V3, b: V3| acos_c(dot(a, b)) * r;
    // 岸の点：島ごと
    let mut shore: std::collections::BTreeMap<i64, Vec<usize>> = Default::default();
    for i in 0..lab.len() {
        if lab[i] >= 0 && grid.neighbors(i).any(|e| good[grid.nb_b[e]]) {
            shore.entry(lab[i]).or_default().push(i);
        }
    }
    let nearest = |c: i64, d: V3| -> Vec<usize> {
        let mut v = shore.get(&c).cloned().unwrap_or_default();
        v.sort_by(|a, b| dot(grid.d[*b], d).total_cmp(&dot(grid.d[*a], d)));
        v
    };
    let mut lead: Vec<Lead> = vec![];
    ports.retain_mut(|p| {
        let l = lead_of(pl, grid, p, &good).or_else(|| {
            let near: Vec<usize> = nearest(p.cont, p.d).into_iter().filter(|k| dist(grid.d[*k], p.d) < 3000.0).take(40).collect();
            let (q, l) = fit_port(pl, grid, &near, &good, &p.name, &p.id, p.cont)?;
            *p = q;
            Some(l)
        });
        l.map(|l| { p.deep = l.0; lead.push(l) }).is_some()
    });
    let mut routes: Vec<Ferry> = vec![];
    let mut used: Vec<Vec<i32>> = vec![vec![]; ports.len()];
    // 港 a と b を結ぶ。できたら true
    let mut shoals: Shoals = Default::default();
    let mut join = |ports: &mut Vec<Port>, lead: &[Lead], used: &mut Vec<Vec<i32>>, a: usize, b: usize, far: f64| -> bool {
        let free = |k: usize| BERTHS.into_iter().find(|x| !used[k].contains(x) && berth_ok(pl, &ports[k], *x));
        let got = (|| {
            let (ba, bb) = (free(a)?, free(b)?);
            sail(pl, grid, &sea, &mut shoals, far, (&ports[a], &lead[a], ba), (&ports[b], &lead[b], bb)).map(|x| (ba, bb, x))
        })();
        let Some((ba, bb, (p, u, wide))) = got else { return false };
        for (k, x) in [(a, ba), (b, bb)] {
            used[k].push(x);
            let q = &mut ports[k].berths;
            *q = (q.0.min(x), q.1.max(x));
        }
        let (a, b) = (&ports[a], &ports[b]);
        routes.push(Ferry { id: format!("F{}", routes.len()), a: a.id.clone(), b: b.id.clone(), name: format!("{}・{}フェリー", a.name, b.name), p, u, wide });
        true
    };
    // 1. 大陸どうし
    let mut group: std::collections::BTreeMap<i64, i64> = ports.iter().map(|p| (p.cont, p.cont)).collect();
    let mut pairs: Vec<(f64, usize, usize)> = vec![];
    for a in 0..ports.len() {
        for b in a + 1..ports.len() {
            if ports[a].cont != ports[b].cont && sea[lead[a].0] == sea[lead[b].0] {
                pairs.push((dist(ports[a].d, ports[b].d), a, b));
            }
        }
    }
    pairs.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
    for (l, a, b) in pairs {
        let (ga, gb) = (group[&ports[a].cont], group[&ports[b].cont]);
        if ga != gb && join(ports, &lead, &mut used, a, b, 2.0 * l + 3000.0) {
            group.values_mut().filter(|g| **g == gb).for_each(|g| *g = ga);
        }
    }
    // 2. 便の無い港
    for a in 0..ports.len() {
        if !used[a].is_empty() {
            continue;
        }
        // (行きにくさ, 港か, 番号)。短すぎる航路と、港を新しく作る島・小さな島は後回し
        let far = |x: f64| x + 3.0 * (1500.0 - x).max(0.0);
        let mut cand: Vec<(f64, bool, i64)> = (0..ports.len()).filter(|&b| ports[b].cont != ports[a].cont && sea[lead[b].0] == sea[lead[a].0])
            .map(|b| (far(dist(ports[a].d, ports[b].d)) + 1500.0 * used[b].len() as f64, true, b as i64)).collect();
        for (c, s) in &shore {
            if *c == ports[a].cont || ports.iter().any(|p| p.cont == *c) || !s.iter().any(|&i| grid.neighbors(i).any(|e| sea[grid.nb_b[e]] == sea[lead[a].0])) {
                continue;
            }
            let x = dist(grid.d[nearest(*c, ports[a].d)[0]], ports[a].d);
            let size = lab.iter().filter(|l| *l == c).count();
            cand.push((far(x) + if size > 1 { 3000.0 } else { 5000.0 }, false, *c));
        }
        cand.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
        // まず遠回りにならない行き先、無ければ遠回りでも行ける所
        for (long, is_port, k) in [false, true].into_iter().flat_map(|w| cand.iter().map(move |c| (w, c.1, c.2))) {
            let far = |d: V3| if long { f64::INFINITY } else { 2.0 * dist(ports[a].d, d) + 3000.0 };
            if is_port {
                let far = far(ports[k as usize].d);
                if join(ports, &lead, &mut used, a, k as usize, far) {
                    break;
                }
                continue;
            }
            let near: Vec<usize> = nearest(k, ports[a].d).into_iter().take(20).collect();
            let i = ports.iter().filter(|p| p.id.starts_with("i:")).count();
            let name = format!("{}島{}港", ISLES[i % ISLES.len()], if i < ISLES.len() { String::new() } else { (i / ISLES.len() + 1).to_string() });
            let Some((p, l)) = fit_port(pl, grid, &near, &good, &name, &format!("i:{k}"), k) else { continue };
            let far = far(p.d);
            ports.push(Port { deep: l.0, ..p });
            lead.push(l);
            used.push(vec![]);
            let b = ports.len() - 1;
            if join(ports, &lead, &mut used, a, b, far) {
                break;
            }
            ports.pop();
            lead.pop();
            used.pop();
        }
    }
    // 3. 便の来ない港はやめる
    ports.retain(|p| routes.iter().any(|f| f.a == p.id || f.b == p.id));
    routes
}

/// 路線を逆向きに（a と b、駅の並び、線路 0 と 1 を入れ替える）
pub fn rev_route(r: &Line) -> Line {
    let mut p = r.p.clone();
    p.reverse();
    let s = np::cumlen(&p);
    let l = *s.last().unwrap_or(&0.0);
    let mut out = r.clone();
    out.a = r.b.clone();
    out.b = r.a.clone();
    out.nodes = r.nodes.iter().rev().cloned().collect();
    out.p = p;
    out.u = r.u.iter().rev().cloned().collect();
    out.ground = r.ground.iter().rev().cloned().collect();
    out.water = r.water.iter().rev().cloned().collect();
    out.side = r.side.iter().rev().map(|x| [x[1], x[0]]).collect();
    out.kinds = r.kinds.iter().rev().cloned().collect();
    out.stations = r.stations.iter().rev().map(|st| Station { s: l - st.s, ..st.clone() }).collect();
    out.tracks = [r.tracks[1].iter().rev().cloned().collect(), r.tracks[0].iter().rev().cloned().collect()];
    out.span = r.span.iter().rev().cloned().collect();
    out.ledge = r.ledge.iter().rev().cloned().collect();
    out
}

/// つなぎ直した路線の駅のくり抜きを、新しい線路の高さで決め直す（A-41）
pub fn restation(pl: &Planet, sts: &mut [Station], pm: &[V3], u: &[V3], g: &[f64]) {
    let s = np::cumlen(pm);
    for st in sts.iter_mut() {
        st.cavern.clear();
        if !st.alias {
            station_cut(pl, st, pm, u, &s, g);
        }
    }
    station_ledges(pl, sts, pm, u);
}

// ---------------------------------------------------------------------------
// 港から沖への細かい道（X-68）
// ---------------------------------------------------------------------------

/// 細かい道の升（m）と、探す広さ（m）・船の通れる深さ（m）
const WAY_CELL: f64 = 40.0;
const WAY_REACH: f64 = 6000.0;
const WAY_DEPTH: f64 = 2.5;

/// 桟橋の先 from から、ok の沖の点（格子の点）のどれかまで、船の通れる海を 40 m の升目でたどる。
/// 計画の格子（420 m）では途切れて見える細い水道も通れる。返す物：(着いた沖の点, 途中の向き)
pub fn sea_way(pl: &Planet, grid: &Grid, from: V3, ok: &dyn Fn(usize) -> bool) -> Option<(usize, Vec<V3>)> {
    const T: i32 = 16;
    let r = pl.radius;
    let x = unit(cross(from, if from[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
    let y = cross(from, x);
    let m = (WAY_REACH / WAY_CELL) as i32;
    let dir = |i: i32, j: i32| unit(add(scl(from, r), add(scl(x, i as f64 * WAY_CELL), scl(y, j as f64 * WAY_CELL))));
    let level = P::ground(pl, &[from]).1[0];
    // 沖の点の升
    let mut goal: HashMap<(i32, i32), usize> = HashMap::new();
    for k in 0..grid.d.len() {
        let c = dot(grid.d[k], from);
        if c > 0.5 && ok(k) {
            let q = scl(grid.d[k], r / c);
            let (i, j) = ((dot(q, x) / WAY_CELL).round() as i32, (dot(q, y) / WAY_CELL).round() as i32);
            if i.abs() <= m && j.abs() <= m {
                goal.insert((i, j), k);
            }
        }
    }
    if goal.is_empty() {
        return None;
    }
    let mut tiles: HashMap<(i32, i32), Vec<f64>> = HashMap::new();
    let mut deep = |i: i32, j: i32| -> f64 {
        let key = (i.div_euclid(T), j.div_euclid(T));
        let t = tiles.entry(key).or_insert_with(|| {
            let q: Vec<V3> = (0..T * T).map(|k| dir(key.0 * T + k % T, key.1 * T + k / T)).collect();
            let (g, w) = P::ground(pl, &q);
            (0..q.len()).map(|k| if (w[k] - level).abs() < 1.0 { w[k] - g[k] } else { -1.0 }).collect()
        });
        t[(j.rem_euclid(T) * T + i.rem_euclid(T)) as usize]
    };
    let mut best: HashMap<(i32, i32), (f64, (i32, i32))> = HashMap::new();
    let mut cells: Vec<(i32, i32)> = vec![(0, 0)];
    let mut heap = BinaryHeap::new();
    let mut done: std::collections::HashSet<usize> = Default::default();
    best.insert((0, 0), (0.0, (0, 0)));
    heap.push(Q(0.0, 0));
    while let Some(Q(c, k)) = heap.pop() {
        if !done.insert(k) {
            continue;
        }
        let at = cells[k];
        if let Some(&g) = goal.get(&at) {
            let mut way = vec![dir(at.0, at.1)];
            let mut q = at;
            while q != (0, 0) {
                q = best[&q].1;
                way.push(dir(q.0, q.1));
            }
            way.reverse();
            return Some((g, way));
        }
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let n = (at.0 + di, at.1 + dj);
            if n.0.abs() > m || n.1.abs() > m {
                continue;
            }
            let near = deep(n.0, n.1);
            if near < WAY_DEPTH {
                continue;
            }
            // 岸のそばは避ける
            let side = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().map(|s| deep(n.0 + s.0, n.1 + s.1)).fold(f64::MAX, f64::min);
            let c2 = c + ((di * di + dj * dj) as f64).sqrt() * if side < WAY_DEPTH { 6.0 } else { 1.0 };
            if best.get(&n).map_or(true, |b| c2 < b.0) {
                best.insert(n, (c2, at));
                cells.push(n);
                heap.push(Q(c2, cells.len() - 1));
            }
        }
    }
    None
}
