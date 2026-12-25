//! 駅の地下街（X-55）：大都市の駅のまわりで、地下の層（L-1）と地表の層（L0 の歩道）を、駅でつないだ 1 つのグラフとして育てる
//! （region/decks.rs）。地下のほうが早く歩けるので、駅から離れるほど地下を通り、ところどころで階段（縦の辺）を使って歩道へ出る。
//!
//! - 地下の区画は、大通り・旧道・街路の真下だけ（ほかの建物の土台を避ける）。線路の切り通し・トンネルのそばには掘らない
//! - 区画は 5 m。地下の通りを引き（Stack::lay）、残りは通りに面した店
//! - 階段は 5 m 角の塔の中のらせん階段（1 段 0.5 m・1 m 進む）。地下の通りの側から入り、歩道の側へ出る

use crate::core::paint::mats;
use crate::core::buildkit::{anchored, Kit, LightOpt, Vox};
use crate::core::planet::Planet;
use crate::land::region::decks::{Deck, Stack, Use};
use crate::land::region::{streets::{self, P2}, Road};
use crate::util::rng::Rng;
use crate::util::v3::{M3, V3};

use super::np::{self, add, scl, sub, unit};
use super::plan::{self as P, Building, Site};
use super::transit::{self, Line};

/// 区画の大きさ（m）と、格子の 1 辺の区画の数
pub const LOT: f64 = 5.0;
const N: usize = 45;
/// 何区画ごとに 1 つの構築物にするか
pub const CLUSTER: usize = 5;
/// 駅の所の、地面から床まで（m）
const DEPTH: f64 = 9.0;
/// 床から地面まで（m）の範囲
const COVER: (f64, f64) = (8.4, 14.0);
/// 育てる区画の数（地表の層と合わせて）
const LOTS: usize = 230;
/// 1 つの街の地下街の上限と、地下街どうしの間（m）
const MAX: usize = 3;
const APART: f64 = 320.0;
/// くり抜きの半径：区画の箱が入る大きさ・階段の塔の内側が入る大きさ（塔の壁より外へは出ない）
const HALL_R: f64 = 4.4;
const SHAFT_R: f64 = 2.35;
const NB: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// 地上への階段
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Shaft {
    pub cell: usize,
    /// 地下の入口・地上の出口の側（NB の番号）
    pub a: usize,
    pub b: usize,
    /// 回る向き（±1）・上り始めるまでの平らなマス・段の数・着いてからの平らなマス
    pub turn: i64,
    pub lead: i64,
    pub steps: i64,
    pub tail: i64,
}

/// 地下街 1 つ
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Mall {
    pub id: String,
    pub site: String,
    pub name: String,
    /// 真ん中の向きと、格子の軸（行が x・上・z）
    pub d: V3,
    pub f: M3,
    /// 床の上の面の、惑星の中心からの距離
    pub floor: f64,
    /// 区画の使い方（N × N）
    pub role: Vec<Use>,
    pub shafts: Vec<Shaft>,
    /// 商人の店にした区画
    pub shop: Option<usize>,
    pub seed: i64,
}

fn step(c: usize, d: (i64, i64)) -> Option<usize> {
    let (i, j) = ((c / N) as i64 + d.0, (c % N) as i64 + d.1);
    (i >= 0 && j >= 0 && i < N as i64 && j < N as i64).then(|| i as usize * N + j as usize)
}

/// 区画の真ん中（格子の座標）
fn mid(c: usize) -> P2 {
    [((c / N) as f64 - N as f64 / 2.0 + 0.5) * LOT, ((c % N) as f64 - N as f64 / 2.0 + 0.5) * LOT]
}

impl Mall {
    pub fn at(&self, c: Option<usize>) -> Use {
        c.map_or(Use::Void, |c| self.role[c])
    }

    /// 格子の座標 q の向き
    fn dir(&self, q: P2, r: f64) -> V3 {
        P::along(self.d, &self.f, q[0], q[1], r)
    }

    /// 区画 c の床の真ん中（惑星ローカル）と、向き（行が x・上・z）
    pub fn spot(&self, c: usize, r: f64) -> (V3, M3) {
        let d = self.dir(mid(c), r);
        (scl(d, self.floor), P::frame(d, Some(self.f[2])))
    }

    /// 店 c の、通りの側
    pub fn front(&self, c: usize) -> Option<usize> {
        (0..4).find(|&k| self.at(step(c, NB[k])) == Use::Street)
    }

    /// 構築物にする 5×5 区画の番号
    pub fn clusters(&self) -> Vec<(usize, usize)> {
        let m = N / CLUSTER;
        (0..m * m).map(|k| (k / m, k % m)).filter(|&(a, b)| (0..N * N).any(|c| c / N / CLUSTER == a && c % N / CLUSTER == b && matches!(self.role[c], Use::Street | Use::House))).collect()
    }

    /// 5×5 区画の真ん中（惑星ローカル）
    pub fn center(&self, k: (usize, usize), r: f64) -> V3 {
        self.spot((k.0 * CLUSTER + CLUSTER / 2) * N + k.1 * CLUSTER + CLUSTER / 2, r).0
    }

    /// くり抜き (a, b, 半径)（惑星ローカル）
    pub fn bores(&self, r: f64) -> Vec<(V3, V3, f64)> {
        let mut out = vec![];
        let q = |c: usize| { let (p, f) = self.spot(c, r); add(p, scl(f[1], 1.5)) };
        for i in 0..N {
            let mut from = None;
            for j in 0..=N {
                let on = j < N && matches!(self.role[i * N + j], Use::Street | Use::House);
                match (on, from) {
                    (true, None) => from = Some(j),
                    (false, Some(s)) => {
                        out.push((q(i * N + s), q(i * N + j - 1), HALL_R));
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        for s in &self.shafts {
            let (p, f) = self.spot(s.cell, r);
            out.push((add(p, scl(f[1], 1.5)), add(p, scl(f[1], s.steps as f64 * 0.5 + 3.0)), SHAFT_R));
        }
        out
    }
}

/// 地下の入口の側 a から地上の出口の側 b まで、steps 段を上る回り方：(向き, 前の平らなマス, 後の平らなマス)。
/// 平らなマスが 2 つより多いと、上の段に頭がつかえるので None
pub fn wind(a: usize, b: usize, steps: i64) -> Option<(i64, i64, i64)> {
    [1i64, -1].into_iter().map(|t| {
        let e = (t * (2 * b as i64 - 2 * a as i64) - steps).rem_euclid(8);
        (t, e / 2, e - e / 2)
    }).filter(|x| x.1 + x.2 <= 2).min_by_key(|x| x.1 + x.2)
}

/// 大都市の駅のまわりに地下街を作る
pub fn generate(pl: &Planet, sites: &[Site], lines: &[Line], buildings: &[Building], roads: &[Road], seed: &P::Seed) -> Vec<Mall> {
    let r = pl.radius;
    let (ba, bb, br) = transit::bores_of(lines).unwrap_or_default();
    let mut out: Vec<Mall> = vec![];
    for s in sites.iter().filter(|s| matches!(s.kind, "tokyo" | "newyork")) {
        let Some(t) = &s.town else { continue };
        let flat = |q: V3| { let k = r / np::dot(q, s.d); [k * np::dot(q, s.f[0]), k * np::dot(q, s.f[2])] };
        // 線路（街の中の点）
        let rail: Vec<P2> = lines.iter().flat_map(|l| l.p.iter()).map(|p| unit(*p)).filter(|q| P::angdist(*q, s.d, r) < s.r * 1.3).map(flat).collect();
        let trunk: Vec<(P2, f64)> = roads.iter().filter(|x| x.id.starts_with(['B', 'H'])).flat_map(|x| x.d.iter().map(move |q| (*q, x.half)))
            .filter(|q| P::angdist(q.0, s.d, r) < s.r * 1.3).map(|q| (flat(q.0), q.1)).collect();
        let mut done: Vec<P2> = vec![];
        for l in lines {
            let sl = np::cumlen(&l.p);
            for st in l.stations.iter().filter(|st| st.node == s.id && !st.alias) {
                let (p, ..) = transit::frame_at(&l.p, &l.u, &sl, st.s);
                let q = flat(unit(p));
                if done.len() >= MAX || done.iter().any(|x| streets::dist(*x, q) < APART) {
                    continue;
                }
                let id = format!("{}-{}", s.id, done.len());
                if let Some(m) = dig(pl, s, t, q, &rail, &trunk, (&ba, &bb, &br), buildings, id, &st.name, seed) {
                    done.push(q);
                    out.push(m);
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn dig(pl: &Planet, s: &Site, t: &streets::Town, q: P2, rail: &[P2], trunk: &[(P2, f64)], bores: (&[V3], &[V3], &[f64]), buildings: &[Building],
       id: String, station: &str, seed: &P::Seed) -> Option<Mall> {
    let r = pl.radius;
    // 駅にいちばん近い大通り。格子はその向きにそろえる
    let (o, dir) = t.streets.iter().filter(|x| x.rank == streets::AVENUE).filter_map(|x| {
        let p = streets::resample(&x.p, 5.0);
        let i = (0..p.len()).min_by(|a, b| streets::dist(p[*a], q).total_cmp(&streets::dist(p[*b], q)))?;
        let (a, b) = (p[i.saturating_sub(2)], p[(i + 2).min(p.len() - 1)]);
        let l = streets::dist(a, b);
        (l > 1.0).then(|| (p[i], [(b[0] - a[0]) / l, (b[1] - a[1]) / l]))
    }).min_by(|a, b| streets::dist(a.0, q).total_cmp(&streets::dist(b.0, q)))?;
    if streets::dist(o, q) > 170.0 {
        return None;
    }
    let site = |g: P2| -> P2 { [o[0] + dir[1] * g[0] + dir[0] * g[1], o[1] - dir[0] * g[0] + dir[1] * g[1]] };
    let d0 = P::along(s.d, &s.f, o[0], o[1], r);
    let f = P::frame(d0, Some(add(scl(s.f[0], dir[0]), scl(s.f[2], dir[1]))));
    let reach = N as f64 * LOT * 0.75;
    let near: Vec<(&[P2], u8)> = t.streets.iter().filter(|x| streets::line_dist(o, &x.p) < reach).map(|x| (&x.p[..], x.rank)).collect();
    let floor = P::ground1(pl, d0).0 - DEPTH;
    let mut m = Mall { id, site: s.id.clone(), name: format!("{station}駅地下街"), d: d0, f, floor, role: vec![], shafts: vec![], shop: None, seed: 0 };
    // 区画ごとの費用：地下と、地表の歩道
    let mut cost = [vec![f64::INFINITY; N * N], vec![f64::INFINITY; N * N]];
    let half = |k: u8| streets::HALF[k as usize];
    let mut cand = vec![];
    for c in 0..N * N {
        let p = site(mid(c));
        let off = near.iter().map(|x| (streets::line_dist(p, x.0) - half(x.1) + LOT / 2.0, x.1)).min_by(|a, b| a.0.total_cmp(&b.0));
        if off.is_some_and(|x| x.0 < 0.4) && !t.relief.wet(p) {
            cand.push((c, p));
        }
    }
    let dirs: Vec<V3> = cand.iter().flat_map(|(c, _)| { let g = mid(*c); [[0.0, 0.0], [2.5, 2.5], [-2.5, 2.5], [2.5, -2.5], [-2.5, -2.5]].map(|e| m.dir([g[0] + e[0], g[1] + e[1]], r)) }).collect();
    let (g, w) = P::ground(pl, &dirs);
    let mine: Vec<&Building> = buildings.iter().filter(|b| b.site == s.id && streets::dist([b.x, b.z], o) < reach + 60.0).collect();
    let mut top = vec![0.0; N * N];
    for (k, &(c, p)) in cand.iter().enumerate() {
        let gs = &g[k * 5..k * 5 + 5];
        let (lo, hi) = (gs.iter().cloned().fold(f64::MAX, f64::min), gs.iter().cloned().fold(f64::MIN, f64::max));
        if lo - floor < COVER.0 || hi - floor > COVER.1 || (0..5).any(|i| w[k * 5 + i] > gs[i]) {
            continue;
        }
        top[c] = hi;
        let at = add(m.spot(c, r).0, scl(m.dir(mid(c), r), 1.5));
        let hit = (0..bores.0.len()).any(|i| {
            let (ab, aq) = (sub(bores.1[i], bores.0[i]), sub(at, bores.0[i]));
            let u = (np::dot(aq, ab) / np::dot(ab, ab).max(1e-9)).clamp(0.0, 1.0);
            np::norm(sub(aq, scl(ab, u))) < bores.2[i] + HALL_R + 1.5
        });
        if hit {
            continue;
        }
        cost[0][c] = 1.0;
        // 歩道：大通りの真ん中から 4 m より外。線路・高架・建物のそばを避ける
        let walk = near.iter().filter(|x| x.1 == streets::AVENUE).any(|x| (4.0..=5.6).contains(&streets::line_dist(p, x.0)));
        let cross = near.iter().filter(|x| x.1 != streets::AVENUE).any(|x| streets::line_dist(p, x.0) < half(x.1) + 1.0);
        let clear = rail.iter().all(|x| streets::dist(*x, p) > 16.0) && trunk.iter().all(|x| streets::dist(x.0, p) > x.1 + 8.0);
        let mut me = Building::new(&s.id, "u".into(), p[0], p[1], LOT, LOT, 3.0, "stone", dir[0].atan2(dir[1]), 0, 0);
        me.h = 3.0;
        if walk && !cross && clear && hi - lo < 1.5 && mine.iter().all(|b| !P::overlap(&me, b, 0.0)) {
            cost[1][c] = 2.5;
        }
    }
    // 始まり：駅にいちばん近い歩道
    let start = (0..N * N).filter(|&c| cost[1][c].is_finite()).min_by(|a, b| streets::dist(site(mid(*a)), q).total_cmp(&streets::dist(site(mid(*b)), q)))?;
    let [c0, c1] = cost;
    let st = Stack { n: [N, N], decks: vec![Deck { level: -1, cost: c0, up: 4.0 }, Deck { level: 0, cost: c1, up: f64::INFINITY }], base: vec![1; N * N], gap: 8 };
    let town = st.build(&[(1, start)], LOTS);
    let mut on: Vec<bool> = town.role[0].iter().map(|u| *u != Use::Void).collect();
    let cells: Vec<usize> = town.stairs.iter().map(|x| x.1).collect();
    cells.iter().for_each(|&c| on[c] = false);
    let gate: Vec<usize> = cells.iter().filter_map(|&c| {
        NB.iter().filter_map(|d| step(c, *d)).filter(|&e| on[e]).min_by_key(|&e| (near.iter().map(|x| streets::line_dist(site(mid(e)), x.0)).fold(f64::MAX, f64::min) * 10.0) as i64)
    }).collect();
    m.role = st.lay(&on, &gate);
    for c in cells {
        let (g0, best) = (mid(c), top[c]);
        let steps = ((best + 0.02 - floor) / 0.5).ceil() as i64;
        let pick = (0..4).filter(|&a| m.at(step(c, NB[a])) == Use::Street).flat_map(|a| (0..4).map(move |b| (a, b))).filter(|&(_, b)| {
            let e = site([g0[0] + NB[b].0 as f64 * 4.0, g0[1] + NB[b].1 as f64 * 4.0]);
            near.iter().any(|x| streets::line_dist(e, x.0) < half(x.1) - 0.5)
        }).filter_map(|(a, b)| wind(a, b, steps).map(|w| (a, b, w))).min_by_key(|x| x.2 .1 + x.2 .2);
        if let Some((a, b, (turn, lead, tail))) = pick {
            m.role[c] = Use::Stair;
            m.shafts.push(Shaft { cell: c, a, b, turn, lead, steps, tail });
        }
    }
    let halls = m.role.iter().filter(|u| matches!(u, Use::Street | Use::House)).count();
    if halls < 24 || m.shafts.len() < 2 {
        return None;
    }
    let s0 = mid(m.shafts[0].cell);
    m.shop = (0..N * N).filter(|&c| m.role[c] == Use::House && m.front(c).is_some()).min_by(|a, b| streets::dist(mid(*a), s0).total_cmp(&streets::dist(mid(*b), s0)));
    let mut keys = vec!["mega-mall".to_string()];
    keys.extend(seed.keys());
    keys.push(m.id.clone());
    m.seed = P::rng(&keys).integers(0, 1 << 30);
    Some(m)
}

fn lamp(color: V3, name: &str) -> LightOpt {
    LightOpt { color: Some(color), name: Some(name.into()), ..Default::default() }
}

/// 5×5 区画の (ボクセル, 原点（惑星ローカル）, 回転（行が軸）)。セルは 1 m。床の板はセル y = 0（上の面が床）
pub fn hall(m: &Mall, k: (usize, usize), r: f64) -> (Vec<Vox>, V3, M3) {
    const SIGNS: [&str; 5] = [mats::ALU_RED, mats::ALU_BLUE, mats::ALU_YELLOW, mats::ALU_GREEN, mats::ALU_WHITE];
    let e = LOT as i64 - 1;
    let mut kit = Kit::new();
    let mut rng = Rng::new(m.seed + (k.0 * 100 + k.1) as i64);
    for c in (0..N * N).filter(|c| c / N / CLUSTER == k.0 && c % N / CLUSTER == k.1) {
        let (x0, z0) = (((c / N % CLUSTER) as i64) * (e + 1), ((c % N % CLUSTER) as i64) * (e + 1));
        let u = m.role[c];
        if !matches!(u, Use::Street | Use::House) {
            continue;
        }
        let mut fill = |a: [i64; 3], b: [i64; 3], mat: &str| {
            kit.fill((x0 + a[0]) as f64, a[1] as f64, (z0 + a[2]) as f64, (x0 + b[0]) as f64, b[1] as f64, (z0 + b[2]) as f64, mat);
        };
        fill([0, 0, 0], [e, 0, e], if u == Use::House { "wood" } else { mats::ALU_CREAM });
        fill([0, 4, 0], [e, 4, e], "concrete");
        // 側 d の、端から t の列
        let edge = |d: usize, t: i64| match d { 0 => [e, t], 1 => [t, e], 2 => [0, t], _ => [t, 0] };
        let own = m.shop == Some(c);
        for d in 0..4 {
            let nb = m.at(step(c, NB[d]));
            if match u { Use::Street => nb != Use::Void, _ => Some(d) == m.front(c) } {
                continue;
            }
            let (a, b) = (edge(d, 0), edge(d, e));
            fill([a[0], 1, a[1]], [b[0], 3, b[1]], if u == Use::Street { mats::ALU_WHITE } else { "concrete" });
        }
        if u == Use::House {
            // 店先：ガラスと入口・色の看板。奥に棚と台
            let d = m.front(c).unwrap_or(0);
            let sign = SIGNS[rng.integers(0, SIGNS.len() as i64) as usize];
            for t in 0..=e {
                let p = edge(d, t);
                fill([p[0], 1, p[1]], [p[0], 2, p[1]], if t == 0 || t == e { "concrete" } else { "glass" });
                fill([p[0], 3, p[1]], [p[0], 3, p[1]], sign);
            }
            let p = edge(d, 2);
            kit.door((x0 + p[0]) as f64, 1.0, (z0 + p[1]) as f64, (x0 + p[0]) as f64, 2.0, (z0 + p[1]) as f64);
            let back = |t: i64, y: i64| { let q = edge((d + 2) % 4, t); let n = NB[d]; [x0 + q[0] + n.0, y, z0 + q[1] + n.1] };
            // 商人の店の中は、街の側で置く（district）
            for t in if own { 0..0 } else { 1..e } {
                for y in 1..=2 {
                    if (t + y) % 2 == 0 || rng.random() < 0.5 {
                        let q = back(t, y);
                        let goods = ["wood", mats::ALU_RED, mats::ALU_BLUE, "cloth", mats::ALU_YELLOW][rng.integers(0, 5) as usize];
                        kit.put(q[0], q[1], q[2], goods, None);
                    }
                }
            }
            kit.light(x0 + 2, 4, z0 + 2, &lamp([1.0, 0.9, 0.72], "店の明かり"));
        } else if u == Use::Street && (c / N + c % N) % 2 == 0 {
            kit.light(x0 + 2, 4, z0 + 2, &lamp([0.92, 0.96, 1.0], "地下街の明かり"));
        }
    }
    let mid = (k.0 * CLUSTER + CLUSTER / 2) * N + k.1 * CLUSTER + CLUSTER / 2;
    let (p, f) = m.spot(mid, r);
    let h = CLUSTER as f64 * LOT / 2.0;
    let org = add(add(add(p, scl(f[0], -h)), scl(f[2], -h)), scl(f[1], -1.0));
    (anchored(&kit.voxels(), 3), org, f)
}

/// らせん階段のマス：(輪の番号 0..8, 床の高さ（セル）)。輪は +x の真ん中が 0 で、+z へ回る
pub fn tread(s: &Shaft) -> Vec<(i64, i64)> {
    (0..=s.lead + s.steps + s.tail).map(|t| ((2 * s.a as i64 + s.turn * t).rem_euclid(8), (t - s.lead).clamp(0, s.steps))).collect()
}

/// 階段の塔の (ボクセル, 原点（惑星ローカル）, 回転（行が軸）)。セルは 0.5 m、10×10 セル
pub fn shaft(m: &Mall, s: &Shaft, r: f64) -> (Vec<Vox>, V3, M3) {
    const RING: [(i64, i64); 8] = [(2, 1), (2, 2), (1, 2), (0, 2), (0, 1), (0, 0), (1, 0), (2, 0)];
    let top = s.steps + 7;
    let mut k = Kit::new();
    // 壁（1 m の厚さ。くり抜きの縁を隠す）・床・屋根
    for q in 0..10 {
        for t in 0..10 {
            let wall = q < 2 || t < 2 || q > 7 || t > 7;
            let (x, z) = (q as f64, t as f64);
            if wall {
                k.fill(x, 0.0, z, x, top as f64, z, "concrete");
            } else {
                k.fill(x, 0.0, z, x, 0.0, z, mats::ALU_CREAM);
            }
            k.fill(x, top as f64, z, x, top as f64, z, mats::ALU_BLUE);
        }
    }
    // 地上の部分は、角のほかをガラスに
    for y in s.steps + 3..top - 1 {
        for q in 3..7 {
            for w in [0, 1, 8, 9] {
                k.put(q, y, w, "glass", None);
                k.put(w, y, q, "glass", None);
            }
        }
    }
    // 真ん中の柱と明かり
    k.fill(4.0, 1.0, 4.0, 5.0, (top - 1) as f64, 5.0, mats::ALU_WHITE);
    for y in (4..top - 1).step_by(5) {
        k.light(4, y, 4, &lamp([1.0, 0.95, 0.8], "階段の明かり"));
        k.light(5, y, 5, &lamp([1.0, 0.95, 0.8], "階段の明かり"));
    }
    for (i, h) in tread(s) {
        let (x, z) = RING[i as usize];
        let (x, z) = ((2 + 2 * x) as f64, (2 + 2 * z) as f64);
        k.fill(x, h as f64, z, x + 1.0, h as f64, z + 1.0, if h == 0 { mats::ALU_CREAM } else { "concrete" });
    }
    // 出入口（幅 1 m・高さ 2.5 m）
    let mut open = |d: usize, y: i64| {
        let (a, b) = (y as f64, (y + 4) as f64);
        match d {
            0 => k.clear(8.0, a, 4.0, 9.0, b, 5.0),
            1 => k.clear(4.0, a, 8.0, 5.0, b, 9.0),
            2 => k.clear(0.0, a, 4.0, 1.0, b, 5.0),
            _ => k.clear(4.0, a, 0.0, 5.0, b, 1.0),
        };
    };
    open(s.a, 1);
    open(s.b, s.steps + 1);
    let (p, f) = m.spot(s.cell, r);
    let org = add(add(add(p, scl(f[0], -LOT / 2.0)), scl(f[2], -LOT / 2.0)), scl(f[1], -0.5));
    (anchored(&k.voxels(), 3), org, f)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 階段は、入口の側の床から始まり、1 マスに 1 段ずつ上って、出口の側に着く。上の段との間は 2.5 m 以上
    #[test]
    fn stairs_wind_up_to_the_exit() {
        let mut none = 0;
        for a in 0..4 {
            for steps in 17..=28 {
                let ok: Vec<usize> = (0..4).filter(|&b| wind(a, b, steps).is_some()).collect();
                none += (ok.len() < 2 && steps % 2 == 0) as usize;
                for b in ok {
                    let (turn, lead, tail) = wind(a, b, steps).unwrap();
                    let t = tread(&Shaft { cell: 0, a, b, turn, lead, steps, tail });
                    assert_eq!((t[0], *t.last().unwrap()), ((2 * a as i64, 0), (2 * b as i64, steps)));
                    assert!(t.windows(2).all(|w| (0..=1).contains(&(w[1].1 - w[0].1)) && matches!((w[1].0 - w[0].0).rem_euclid(8), 1 | 7)));
                    for i in 0..t.len() {
                        for j in i + 1..t.len() {
                            assert!(t[i].0 != t[j].0 || t[j].1 - t[i].1 > 5, "頭の上が空く {a} {b} {steps}");
                        }
                    }
                }
            }
        }
        assert_eq!(none, 0, "どの側から入っても、2 つより多くの側へ出られる");
    }
}
