//! 集落・街道・町の成長（時代 1〜3）。

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashSet};

use rayon::prelude::*;

use crate::core::planet::Planet;
use crate::land::megalopolis::np::{add, cross, dot, norm, scl, sub, unit};
use crate::land::megalopolis::transit::Line;
use crate::util::v3::V3;

use super::field::Field;
use super::potential::{self, AtMix, Layers};
use super::road::{self, Road};

/// 集落どうしの間（m）：出現地点のまわりは狭く、遠くは広く
pub const SEP: (f64, f64) = (2000.0, 4600.0);
/// 間が広がりきる、出現地点からの距離（m）
pub const SEP_FAR: f64 = 26000.0;
/// 出現地点からの距離の下限（m）
pub const NEAR_SPAWN: f64 = 700.0;
/// 島の 2 つ目の集落を、1 つ目から離す距離（m）：小さな島では縮める
const ISLE_GAPS: [f64; 3] = [1200.0, 800.0, 550.0];
/// 集落の数の上限（鉱山の村を除く）
pub const MAX_HAMLETS: usize = 110;
pub const MAX_MINES: usize = 14;
/// 集落にする点数の下限
const MIN_SCORE: f64 = 0.35;
/// 川を渡る（橋をかける）費用（m）
const BRIDGE: f64 = 700.0;
/// 秘境の村の数の上限と、良さの下限
pub const MAX_HIDDEN: usize = 8;
const MIN_HIDDEN: f64 = 0.75;
/// すでにある道の安さ
const REUSE: f64 = 0.5;
/// 道でつながる相手を探す範囲（コスト）
const REACH: f64 = 26000.0;
/// 道を引く相手の数
const MATES: usize = 3;
const ROUNDS: usize = 3;
/// 人の通る量の効き方：大きいほど、通り道の集まる町だけが大きくなる
const GROWTH: f64 = 2.0;

/// 集落ができた理由
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Role {
    /// 川のそば：渡し場
    Ferry,
    /// 海のそば：漁村
    Fishing,
    /// 山のふもと：谷口の村
    Foot,
    /// 平地の農村
    Farm,
    /// 山の鉱山
    Mine,
    /// 山に囲まれた秘境の村
    Hidden,
    /// 国境の関所の町
    Border,
}

impl Role {
    /// 街道と人の行き来で育つ、ふつうの町になるか（鉱山・秘境・関所は、場所の理由だけでできた町）
    pub fn plain(self) -> bool {
        !matches!(self, Role::Mine | Role::Hidden | Role::Border)
    }

    /// 道は、いちばん近い町への 1 本だけか
    fn lonely(self) -> bool {
        matches!(self, Role::Mine | Role::Hidden)
    }
}

#[derive(Clone, Debug)]
pub struct Hamlet {
    /// 格子の点
    pub node: usize,
    pub d: V3,
    pub role: Role,
    pub score: f64,
    /// 街道を通る量（いちばん多い所を 1）
    pub flow: f64,
    /// 育った大きさ
    pub size: f64,
    /// いちばん人の通る街道の向き（地表に沿う単位ベクトル）。街道が無ければ None
    pub along: Option<V3>,
}

pub struct Region {
    pub field: Field,
    /// 重み付き合成のための場
    pub layers: Layers,
    pub hamlets: Vec<Hamlet>,
    /// 辺ごとに街道か
    pub is_road: Vec<bool>,
    /// 辺ごとの通る量（いちばん多い所を 1）
    pub flow: Vec<f64>,
    radius: f64,
}

struct Tree {
    cost: Vec<f64>,
    /// 来た辺（u32::MAX は無し）
    from: Vec<u32>,
    order: Vec<u32>,
}

/// 格子の点 s からの、街道のコストの最短の木（REACH まで）
fn tree(f: &Field, base: &[f64], is_road: &[bool], s: usize) -> Tree {
    let n = f.grid.d.len();
    let mut t = Tree { cost: vec![f64::INFINITY; n], from: vec![u32::MAX; n], order: vec![] };
    let mut done = vec![false; n];
    let mut heap = BinaryHeap::new();
    t.cost[s] = 0.0;
    // 同じコストなら番号の小さい点から（毎回同じ結果にする）
    heap.push(Reverse((0u64, s as u32)));
    while let Some(Reverse((_, i))) = heap.pop() {
        let iu = i as usize;
        if done[iu] {
            continue;
        }
        done[iu] = true;
        if t.cost[iu] > REACH {
            break;
        }
        t.order.push(i);
        for &(j, e) in &f.adj[iu] {
            let (ju, eu) = (j as usize, e as usize);
            if f.grid.water[ju] || done[ju] {
                continue;
            }
            let c = t.cost[iu] + if is_road[eu] { base[eu] * REUSE } else { base[eu] + if f.cross[eu] { BRIDGE } else { 0.0 } };
            if c < t.cost[ju] {
                t.cost[ju] = c;
                t.from[ju] = e;
                heap.push(Reverse(((c * 1000.0) as u64, j)));
            }
        }
    }
    t
}

impl Region {
    pub fn build(pl: &Planet) -> Region {
        let field = Field::new(pl);
        let layers = Layers::new(pl, &field);
        let mut hamlets = seeds(pl, &field, &layers);
        let base: Vec<f64> = (0..field.ends.len()).map(|e| layers.cost(e, &potential::ROAD)).collect();
        let mut is_road = vec![false; field.ends.len()];
        for (a, b) in pairs(&field, &base, &hamlets) {
            let t = tree(&field, &base, &is_road, hamlets[a].node);
            let mut i = hamlets[b].node;
            while t.from[i] != u32::MAX {
                let e = t.from[i] as usize;
                is_road[e] = true;
                i = field.other(e, i);
            }
        }
        let flow = grow(&field, &base, &is_road, &mut hamlets);
        let mut r = Region { field, layers, hamlets, is_road, flow, radius: pl.radius };
        for k in 0..r.hamlets.len() {
            r.hamlets[k].along = r.road_dir(r.hamlets[k].node);
        }
        r
    }

    pub fn road_km(&self) -> f64 {
        (0..self.is_road.len()).filter(|&e| self.is_road[e]).map(|e| self.field.len[e]).sum::<f64>() / 1000.0
    }

    /// 点 i のいちばん人の通る街道の向き
    fn road_dir(&self, i: usize) -> Option<V3> {
        let mut best: Option<(f64, usize)> = None;
        for &(j, e) in &self.field.adj[i] {
            let fl = self.flow[e as usize];
            if self.is_road[e as usize] && best.map_or(true, |b| fl > b.0) {
                best = Some((fl, j as usize));
            }
        }
        let d = self.field.grid.d[i];
        best.map(|(_, j)| {
            let q = self.field.grid.d[j];
            unit(sub(q, scl(d, dot(q, d))))
        })
    }

    /// 大きい順の集落の番号（鉱山・秘境・関所は入れない）
    pub fn ranked(&self) -> Vec<usize> {
        let mut o: Vec<usize> = (0..self.hamlets.len()).filter(|&k| self.hamlets[k].role.plain()).collect();
        o.sort_by(|a, b| self.hamlets[*b].size.total_cmp(&self.hamlets[*a].size).then(a.cmp(b)));
        o
    }

    /// 街道の形。ends：町ができた集落 (集落の番号, 町の向き, 町の縁の半径 m)。cut：道を通さない円（大都市の中）。
    /// 町の無い行き止まりの街道は作らない
    pub fn roads(&self, pl: &Planet, ends: &[(usize, V3, f64)], cut: &[(V3, f64)], lines: &[Line]) -> (Vec<Road>, Vec<road::Inner>) {
        road::build(self, pl, ends, cut, lines)
    }

    /// 集落 k のあたりの、集落どうしの間（m）
    pub fn sep(&self, k: usize) -> f64 {
        sep_at(self.hamlets[k].d[1].clamp(-1.0, 1.0).acos() * self.radius)
    }

    pub fn radius(&self) -> f64 {
        self.radius
    }
}

/// 出現地点から dist m の所の、集落どうしの間（m）
fn sep_at(dist: f64) -> f64 {
    SEP.0 + (SEP.1 - SEP.0) * (dist / SEP_FAR).min(1.0)
}

/// 集落の種：合成した場の良さ（potential の重みの表）の高い所から、間をあけて置く
fn seeds(pl: &Planet, f: &Field, ly: &Layers) -> Vec<Hamlet> {
    let g = &f.grid;
    let n = g.d.len();
    let dist = |i: usize| g.d[i][1].clamp(-1.0, 1.0).acos() * pl.radius;
    let clim = pl.clim(&g.d, &g.h);
    let role = |i: usize| if f.by_river[i] { Role::Ferry } else if f.by_sea[i] { Role::Fishing } else if f.foot[i] { Role::Foot } else { Role::Farm };
    let sorted = |mut v: Vec<(f64, usize)>| {
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        v
    };
    let mut out: Vec<Hamlet> = vec![];
    // 種類の重み w の良さが min より高い所（cond の所だけ）を、良い順に max 個まで
    let place = |w: &AtMix, min: f64, max: usize, kind: Option<Role>, cond: &dyn Fn(usize) -> bool, out: &mut Vec<Hamlet>| {
        let cand = sorted((0..n).filter(|&i| cond(i)).map(|i| (ly.suit(i, w), i)).filter(|x| x.0 > min).collect());
        let mut left = max;
        for (s, i) in cand {
            if left == 0 {
                break;
            }
            let c = (sep_at(dist(i)) / pl.radius).cos();
            if out.iter().any(|h| dot(h.d, g.d[i]) > c) {
                continue;
            }
            out.push(Hamlet { node: i, d: g.d[i], role: kind.unwrap_or_else(|| role(i)), score: s.min(2.5), flow: 0.0, size: s, along: None });
            left -= 1;
        }
    };
    // 雪と氷の土地・名所の中・出現地点のそばには作らない
    let ok = |i: usize| !g.water[i] && !f.landmark[i] && clim[i][0] > -0.05 && dist(i) > NEAR_SPAWN;
    // 国境の関所の前が先（ほかの町は、そこから間をあける）
    place(&potential::BORDER, 5.0, ly.gates.len(), Some(Role::Border), &|i| ok(i) && g.h[i] < 600.0, &mut out);
    place(&potential::TOWN, MIN_SCORE, MAX_HAMLETS, None, &|i| ok(i) && g.h[i] < 350.0, &mut out);
    // 鉱山：鉱脈のある岩山の中。人が集まる理由は鉱石だけ
    place(&potential::MINE, 0.3, MAX_MINES, Some(Role::Mine), &|i| ok(i) && g.h[i] < 700.0, &mut out);
    place(&potential::HIDDEN, MIN_HIDDEN, MAX_HIDDEN, Some(Role::Hidden), &|i| ok(i) && g.h[i] < 700.0, &mut out);
    for h in out.iter_mut().filter(|h| h.role.lonely()) {
        h.score = h.score.min(0.7);
        h.size = h.score;
    }
    // 集落が 1 つだけの島：港に対する奥の村（または反対の岸の村）をもう 1 つ置く。行き来ができて、線路の相手にもなる。
    // それも置けない小さな島には、町は育たない
    let land = g.land_labels();
    let on = |l: i64, hs: &[Hamlet]| hs.iter().filter(|h| land[h.node] == l).count();
    let lone: Vec<(i64, V3)> = out.iter().filter(|h| on(land[h.node], &out) == 1).map(|h| (land[h.node], h.d)).collect();
    for (l, d) in lone {
        let c = sorted((0..n).filter(|&i| land[i] == l && ok(i) && g.h[i] < 350.0 && f.relief[i] < 45.0).map(|i| (ly.suit(i, &potential::TOWN), i)).collect());
        if let Some(&(s, i)) = ISLE_GAPS.iter().find_map(|gap| c.iter().find(|x| dot(g.d[x.1], d) < (gap / pl.radius).cos())) {
            let s = s.max(MIN_SCORE);
            out.push(Hamlet { node: i, d: g.d[i], role: role(i), score: s, flow: 0.0, size: s, along: None });
        }
    }
    let lab: Vec<i64> = out.iter().map(|h| land[h.node]).collect();
    let mut k = 0;
    out.retain(|_| {
        k += 1;
        lab.iter().filter(|x| **x == lab[k - 1]).count() > 1
    });
    out
}

/// 道を引く順の集落の組：コストで近い相手どうしを、引力の大きい順に
fn pairs(f: &Field, base: &[f64], hs: &[Hamlet]) -> Vec<(usize, usize)> {
    let none = vec![false; base.len()];
    let near: Vec<Vec<(f64, usize)>> = hs.par_iter().map(|h| {
        let t = tree(f, base, &none, h.node);
        let mut v: Vec<(f64, usize)> = (0..hs.len()).filter(|&k| hs[k].node != h.node && t.cost[hs[k].node].is_finite()).map(|k| (t.cost[hs[k].node], k)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // 鉱山・秘境からの道は 1 本（ふもとの町まで）
        v.retain(|x| !(h.role.lonely() && hs[x.1].role.lonely()));
        v.truncate(if h.role.lonely() { 1 } else { MATES });
        v
    }).collect();
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut out = vec![];
    for (a, v) in near.iter().enumerate() {
        for &(c, b) in v {
            // 鉱山・秘境は、ふつうの集落から道を引く相手にはしない（山の側から 1 本引く）
            if hs[b].role.lonely() {
                continue;
            }
            if seen.insert((a.min(b), a.max(b))) {
                out.push((hs[a].size * hs[b].size / c.max(1.0).powf(1.5), a.min(b), a.max(b)));
            }
        }
    }
    out.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1, x.2).cmp(&(y.1, y.2))));
    out.into_iter().map(|x| (x.1, x.2)).collect()
}

/// 町の成長：集落どうしの行き来を街道に流し、よく通る所ほど大きくする。辺ごとの通る量を返す
fn grow(f: &Field, base: &[f64], is_road: &[bool], hs: &mut [Hamlet]) -> Vec<f64> {
    let n = f.grid.d.len();
    let trees: Vec<Tree> = hs.par_iter().map(|h| tree(f, base, is_road, h.node)).collect();
    let mut flow = vec![0.0; base.len()];
    for _ in 0..ROUNDS {
        flow = vec![0.0; base.len()];
        let mut thru = vec![0.0; n];
        for (a, t) in trees.iter().enumerate() {
            let mut q = vec![0.0; n];
            for (b, h) in hs.iter().enumerate() {
                if a != b && t.cost[h.node] <= REACH {
                    q[h.node] = hs[a].size * h.size / t.cost[h.node].max(500.0).powf(1.5);
                }
            }
            for &i in t.order.iter().rev() {
                let i = i as usize;
                thru[i] += q[i];
                if t.from[i] != u32::MAX && q[i] > 0.0 {
                    let e = t.from[i] as usize;
                    flow[e] += q[i];
                    q[f.other(e, i)] += q[i];
                }
            }
        }
        let mx = hs.iter().map(|h| thru[h.node]).fold(1e-12, f64::max);
        for h in hs.iter_mut() {
            h.flow = thru[h.node] / mx;
            h.size = h.score * (1.0 + 8.0 * h.flow.powf(GROWTH));
        }
    }
    let mx = (0..flow.len()).filter(|&e| is_road[e]).map(|e| flow[e]).fold(1e-12, f64::max);
    flow.iter().map(|x| x / mx).collect()
}

/// 街道のうち、行き先（keep の点）につながらない行き止まりを除いた辺
pub fn pruned(r: &Region, keep: &HashSet<usize>) -> Vec<bool> {
    let f = &r.field;
    let mut on = r.is_road.clone();
    let mut deg = vec![0usize; f.grid.d.len()];
    for (e, &(a, b)) in f.ends.iter().enumerate() {
        if on[e] {
            deg[a] += 1;
            deg[b] += 1;
        }
    }
    let mut todo: Vec<usize> = (0..deg.len()).filter(|&i| deg[i] == 1 && !keep.contains(&i)).collect();
    while let Some(i) = todo.pop() {
        if deg[i] != 1 {
            continue;
        }
        let Some(&(j, e)) = f.adj[i].iter().find(|x| on[x.1 as usize]) else { continue };
        on[e as usize] = false;
        deg[i] -= 1;
        let j = j as usize;
        deg[j] -= 1;
        if deg[j] == 1 && !keep.contains(&j) {
            todo.push(j);
        }
    }
    on
}

/// 向き d での、右手の向き（地表に沿う）
pub fn side_of(d: V3, along: V3) -> V3 {
    let s = cross(d, along);
    let n = norm(s).max(1e-12);
    scl(s, 1.0 / n)
}

/// d から地表に沿って a·x + b·z m 動いた向き
pub fn shift(d: V3, a: V3, x: f64, b: V3, z: f64, r: f64) -> V3 {
    unit(add(d, add(scl(a, x / r), scl(b, z / r))))
}
