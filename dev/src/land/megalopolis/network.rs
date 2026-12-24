//! 線路の網（元の transit.network）：大陸ごとに近い所から全部つなぎ（最小全域木）、まっすぐ続く線は 1 本の路線にする。
//! 線が来なかった所はほかの所とつなぎ直し、それでも来なければ谷を渡る橋をかけてから崖に沿って下る（A-56）。
//! 同じ町で終わる 2 本は直通にする・町のまわりだけつなぎ直す（A-38・A-41。町の駅で折り返すスイッチバックは、とがった V 字になるのでやめた）。
//! どうしても線が来ない町は、高架・トンネルの上限をゆるめてつなぐ（どの町にも駅を作る）。

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use rayon::prelude::*;

use crate::core::planet::Planet;
use crate::land::region::potential::{blend, On, NO_REALM, ON};
use crate::land::region::Region;
use crate::util::v3::V3;

use super::build;
use super::curve;
use super::hybrid::{self, Pose};
use super::tier::{self, Tier};
use super::np::{self, acos_c, add, dot, norm, scl, sub, unit};
use super::plan::{self as P, Seed};
use super::transit::*;

/// 駅が町の縁からこれより遠ければ「新〇〇」駅（m）
pub const NEW_STATION: f64 = 110.0;
pub const RETRY_TRIES: usize = 6;
pub const PLATFORM_GAP: f64 = 45.0;
pub const SW_MAX: f64 = 900.0;
pub const SPLICE_REACH: f64 = 600.0;
pub const SPLICE_STEP: f64 = 120.0;
pub const SPLICE_TRIES: usize = 4;
/// 川を渡る橋の費用（m）。街道の橋がある所のそばは、人も資材も集まっていて安い
const RIVER_COST: (f64, f64) = (900.0, 500.0);
/// もとの線から離れてよい距離（m）：大まかな道からの線・地面に合わせて細かく引いた線。左から順に試す
const FIT_TOL: ([f64; 2], [f64; 2]) = ([45.0, 20.0], [14.0, 7.0]);
/// 向き付きの探索で出た道の、つなぎ目をならす回数
const HYBRID_RELAX: usize = 3;
/// 先に並べて解いておく区間の数（コア 1 つあたり）
const AHEAD: usize = 8;
/// 曲線にした線の建設費は、もとの線のこの倍まで
const FIT_COST: f64 = 1.25;

/// 谷を渡る橋：(駅の点, 橋の先（無ければ駅から下る）, 町の標高, 橋の先の標高)
#[derive(Clone, Debug)]
pub struct Via {
    pub at: V3,
    pub far: Option<V3>,
    pub h_town: f64,
    pub h_far: f64,
}

#[derive(Clone, Debug)]
enum Item {
    Seq(Vec<usize>),
    Via(Vec<usize>, Via),
}

impl Item {
    fn seq(&self) -> &Vec<usize> {
        match self {
            Item::Seq(s) | Item::Via(s, _) => s,
        }
    }
}

/// 高さの決まった所・曲がりを調べる所
#[derive(Clone, Default)]
struct Shape {
    /// 谷を渡る橋 (始まり, 終わり, 始まりの標高, 終わりの標高)
    span: Option<(f64, f64, f64, f64)>,
    /// 崖に沿って下る棚の (長さ, 標高)
    ledge: Option<(Vec<f64>, Vec<f64>)>,
    /// 町の縁の駅の線 (長さ, 標高)
    pre: Option<(f64, f64)>,
    bend_at: Option<usize>,
    via: bool,
    fine: bool,
}

/// 線路の建設費の目安（m）：地上を 1 とした、区間の種類ごとの重み
fn build_cost(ln: &Line) -> f64 {
    let s = np::cumlen(&ln.p);
    ln.kinds.iter().enumerate().map(|(i, k)| (s[i + 1] - s[i]) * match *k {
        TUNNEL => 4.0,
        BRIDGE => 3.0,
        VIADUCT => 2.5,
        SHELF => 1.6,
        CUT => 1.4,
        _ => 1.0,
    }).sum()
}

enum Built {
    No,
    Split(usize),
    Route(Box<Line>),
}

/// 計画の道具（崖の格子・細かい道の覚え）
pub struct Transit<'a> {
    pl: &'a Planet,
    desc: DescCache,
    fine_memo: HashMap<(Vec<i64>, Vec<usize>), Option<Vec<V3>>>,
    hybrid_memo: HashMap<(Vec<i64>, Vec<usize>), Option<Vec<V3>>>,
}

fn cumarc(d: &[V3], r: f64) -> Vec<f64> {
    np::cumarc(d, r)
}

fn argmax_dot(d: &[V3], q: V3) -> usize {
    let mut best = (f64::MIN, 0usize);
    for (k, x) in d.iter().enumerate() {
        let v = dot(*x, q);
        if v > best.0 {
            best = (v, k);
        }
    }
    best.1
}

impl<'a> Transit<'a> {
    pub fn new(pl: &'a Planet) -> Transit<'a> {
        Transit { pl, desc: DescCache::default(), fine_memo: HashMap::new(), hybrid_memo: HashMap::new() }
    }

    pub fn network(&mut self, grid: &Grid, nodes: &[Node], _seed: &Seed, region: Option<&Region>) -> Vec<Line> {
        let (river, border) = crossings(grid, region);
        let mut net = Net { grid, nodes, river, border, r: grid.r, in_town: vec![], avoid_towns: vec![], routes: vec![], seqs: vec![], used: HashMap::new(),
                            shift: HashMap::new(), retried: HashSet::new(), bridged: HashSet::new(), relaxed: false };
        net.in_town = (0..grid.d.len()).map(|i| nodes.iter().any(|n| dot(grid.d[i], n.d) > ((n.r + 60.0) / grid.r).cos())).collect();
        net.avoid_towns = nodes.iter().map(|n| (n.d, n.r + 60.0)).collect();
        net.run(self);
        let mut routes = net.routes;
        for (k, r) in routes.iter_mut().enumerate() {
            r.id = format!("L{k}");
            round_corners(self.pl, r);
            terminal_switches(r);
        }
        routes
    }

    fn fine_leg(&mut self, a: V3, b: V3, own: &[usize], avoid: &[(V3, f64)]) -> Option<Vec<V3>> {
        let rk = |x: f64| (x * 1e7).round() as i64;
        let mut ow = own.to_vec();
        ow.sort();
        ow.dedup();
        let key = (vec![rk(a[0]), rk(a[1]), rk(a[2]), rk(b[0]), rk(b[1]), rk(b[2])], ow.clone());
        if !self.fine_memo.contains_key(&key) {
            let av: Vec<(V3, f64)> = avoid.iter().enumerate().filter(|(k, _)| !ow.contains(k)).map(|(_, x)| *x).collect();
            let v = fine_path(self.pl, a, b, &av);
            self.fine_memo.insert(key.clone(), v);
        }
        self.fine_memo[&key].clone()
    }

    /// 向き付きの探索で a → b の道を引く（own の町は避けない）
    fn hybrid_leg(&mut self, a: Pose, b: Pose, t: &'static Tier, own: &[usize], avoid: &[(V3, f64)]) -> Option<Vec<V3>> {
        let leg = Leg::new(a, b, t, own);
        let pl = self.pl;
        self.hybrid_memo.entry(leg.key.clone()).or_insert_with(|| leg.solve(pl, avoid)).clone()
    }
}

type LegKey = (Vec<i64>, Vec<usize>);

/// 向き付きの探索で引く 1 区間
struct Leg {
    key: LegKey,
    a: Pose,
    b: Pose,
    t: &'static Tier,
}

impl Leg {
    fn new(a: Pose, b: Pose, t: &'static Tier, own: &[usize]) -> Leg {
        let mut k = vec![t.no as i64];
        for p in [a.d, a.t.unwrap_or([0.0; 3]), b.d, b.t.unwrap_or([0.0; 3])] {
            k.extend(p.map(|x| (x * 1e7).round() as i64));
        }
        let mut ow = own.to_vec();
        ow.sort();
        Leg { key: (k, ow), a, b, t }
    }

    fn solve(&self, pl: &Planet, avoid: &[(V3, f64)]) -> Option<Vec<V3>> {
        let av: Vec<(V3, f64)> = avoid.iter().enumerate().filter(|(k, _)| !self.key.1.contains(k)).map(|(_, x)| *x).collect();
        hybrid::path(pl, self.a, self.b, self.t, &av)
    }
}

impl Line {
    /// 規格の、いちばん小さい半径を割っているか
    fn tight(&self, r: f64) -> bool {
        np::radii(&self.u, r, 36.0).iter().any(|x| x.1 < tier::of(self.tier).floor * 1.02)
    }
}

/// 路線の両端の所の規模と距離から、規格を決める
fn tier_of(a: &Node, b: &Node, r: f64) -> &'static Tier {
    tier::choose(a.size, b.size, acos_c(dot(a.d, b.d)) * r)
}

/// 格子の辺ごとの、川を渡る費用（m。川の無い辺は 0）と、関所でない所で国境を越えるか
fn crossings(grid: &Grid, region: Option<&Region>) -> (Vec<f64>, Vec<bool>) {
    let Some(rg) = region else { return (vec![], vec![]) };
    let f = &rg.field;
    let id: HashMap<(usize, usize), usize> = f.ends.iter().enumerate().filter(|(e, _)| f.cross[*e]).map(|(e, x)| (*x, e)).collect();
    let river = (0..grid.nb_a.len()).map(|e| {
        let (a, b) = (grid.nb_a[e], grid.nb_b[e]);
        id.get(&(a.min(b), a.max(b))).map_or(0.0, |&k| if rg.is_road[k] { RIVER_COST.1 } else { RIVER_COST.0 })
    }).collect();
    let gate: HashSet<(usize, usize)> = rg.layers.gates.iter().map(|g| (g.a.min(g.b), g.a.max(g.b))).collect();
    let border = (0..grid.nb_a.len()).map(|e| {
        let (a, b) = (grid.nb_a[e], grid.nb_b[e]);
        let (x, y) = (rg.layers.realm[a], rg.layers.realm[b]);
        x != y && x != NO_REALM && y != NO_REALM && !gate.contains(&(a.min(b), a.max(b)))
    }).collect();
    (river, border)
}

/// 格子の辺を、規格 t の線路が通る費用（m）：場の値と規格の重みの和
fn edge_cost(grid: &Grid, river: &[f64], border: &[bool], t: &Tier, i: usize, j: usize, l: f64, e: usize, town: bool) -> f64 {
    let dh = (grid.h[j] - grid.h[i]).abs();
    let mut x = [0.0; ON];
    x[On::Len as usize] = l;
    x[On::Earth as usize] = l * grid.earth[e];
    x[On::High as usize] = l * (0.5 * (grid.h[i] + grid.h[j])).max(0.0);
    x[On::Climb as usize] = dh;
    x[On::Over as usize] = (dh - t.grade * l * GRADE_SLACK).max(0.0);
    x[On::Cross as usize] = river.get(e).copied().unwrap_or(0.0);
    if x[On::Cross as usize] == 0.0 && (grid.water[j] || grid.water[i] || grid.wet_mid[e]) {
        x[On::Wet as usize] = l;
    }
    x[On::Border as usize] = border.get(e).map_or(0.0, |b| *b as u8 as f64);
    x[On::Town as usize] = if town { l } else { 0.0 };
    blend(&x, &t.w)
}

struct Net<'g> {
    grid: &'g Grid,
    /// 辺ごとの、川を渡る費用
    river: Vec<f64>,
    /// 辺ごとの、関所でない所で国境を越えるか
    border: Vec<bool>,
    nodes: &'g [Node],
    r: f64,
    in_town: Vec<bool>,
    avoid_towns: Vec<(V3, f64)>,
    routes: Vec<Line>,
    seqs: Vec<Vec<usize>>,
    used: HashMap<usize, Vec<V3>>,
    shift: HashMap<usize, f64>,
    retried: HashSet<usize>,
    bridged: HashSet<usize>,
    /// 最後の手（上限をゆるめた道）
    relaxed: bool,
}

impl<'g> Net<'g> {
    /// 駅の点 p0 → p1 の道（向きの並び）。g0・g1 は駅の向きの道しるべ
    fn leg(&self, t_: &Tier, p0: V3, p1: V3, g0: Option<V3>, g1: Option<V3>) -> Option<Vec<V3>> {
        let grid = self.grid;
        let (s, t) = (grid.nearest(p0, None), grid.nearest(p1, None));
        let in_town = &self.in_town;
        let path = grid.astar(s, t, |i, j, l, e| {
            edge_cost(grid, &self.river, &self.border, t_, i, j, l, e, in_town[j] && j != s && j != t)
        }, None)?;
        let mut out = vec![p0];
        out.extend(g0);
        if path.len() > 2 {
            out.extend(path[1..path.len() - 1].iter().map(|&k| grid.d[k]));
        }
        out.extend(g1);
        out.push(p1);
        Some(out)
    }

    /// 町の並び seq の路線の規格（chains で、同じ規格の区間だけをつないである）
    fn tier(&self, seq: &[usize]) -> &'static Tier {
        tier_of(&self.nodes[seq[0]], &self.nodes[seq[1]], self.r)
    }

    /// 規格 t の路線を作る。地形のせいで規格の半径を守れなければ、1 つ下の規格で引き直す（それでも守れなければ、緩いほう）
    fn build_route(&self, tr: &mut Transit, t: &'static Tier, seq: &[usize], pts: &[V3], tans: &[Option<V3>], bend_at: Option<usize>, via: Option<&Via>) -> Built {
        let x = self.build_tier(tr, t, seq, pts, tans, bend_at, via);
        match &x {
            Built::Route(b) if via.is_none() && t.no < 3 && b.tight(self.r) => {
                match self.build_route(tr, tier::of(t.no + 1), seq, pts, tans, bend_at, None) {
                    Built::Route(y) if !y.tight(self.r) => Built::Route(y),
                    _ => x,
                }
            }
            _ => x,
        }
    }

    /// 向き付きの探索で道を決め、それで線路が置けなければ、格子の道を地面に合わせる
    #[allow(clippy::too_many_arguments)]
    fn build_tier(&self, tr: &mut Transit, t: &'static Tier, seq: &[usize], pts: &[V3], tans: &[Option<V3>], bend_at: Option<usize>, via: Option<&Via>) -> Built {
        if via.is_none() {
            let mut used = false;
            match self.build_with(tr, t, seq, pts, tans, bend_at, None, true, &mut used) {
                Built::No if used => {}
                x => return x,
            }
        }
        self.build_with(tr, t, seq, pts, tans, bend_at, via, false, &mut false)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_with(&self, tr: &mut Transit, t: &'static Tier, seq: &[usize], pts: &[V3], tans: &[Option<V3>], bend_at: Option<usize>, via: Option<&Via>, steer: bool, used: &mut bool) -> Built {
        let pl = tr.pl;
        let r = self.r;
        let step = if t.no == 3 { t.pitch } else { P::STEP };
        let mut raw: Vec<V3> = vec![];
        let mut parts: Vec<Vec<V3>> = vec![];
        let mut fine_any = false;
        let (mut span_seg, mut ledge_seg, mut via_done) = (None::<(f64, f64, f64, f64)>, None::<(Vec<f64>, Vec<f64>)>, false);
        let mut pre_seg: Option<(f64, f64)> = None;
        for i in 0..seq.len() - 1 {
            let g0 = tans[i].map(|t| unit(add(scl(pts[i], r), scl(t, STATION_GUIDE))));
            let g1 = tans[i + 1].map(|t| unit(sub(scl(pts[i + 1], r), scl(t, STATION_GUIDE))));
            if let (Some(v), 0) = (via, i) {
                // 駅は町の縁に沿った線に置き（崖の側へは横に張り出す）、曲がって橋・崖を下る道へ続ける（A-57）
                let t_raw = if let Some(f) = v.far { sub(f, pts[0]) } else { sub(pts[1], pts[0]) };
                let (pre, b1) = rim_run(pl, pts[0], t_raw, v.h_town);
                let q = v.far.unwrap_or(b1);
                let br = if v.far.is_some() { densify(&[b1, q], r, P::STEP) } else { vec![b1] };
                let t0 = if v.far.is_some() { sub(q, b1) } else { t_raw };
                let l_pre = length(&pre, r);
                let hb = P::ground1(pl, pts[1]).0 - r;
                let Some((dd, dh)) = cliff_descent(&mut tr.desc, pl, q, t0, v.h_far, pts[1], hb) else { return Built::No };
                let b = *dd.last().unwrap();
                let Some(d_) = self.leg(t, b, pts[1], None, g1) else { return Built::No };
                let mut sm_ = smooth_path(&d_, r, P::STEP, SMOOTH_ITERS);
                if !shelf_ok(pl, &sm_) {
                    let Some(fp) = tr.fine_leg(b, g1.unwrap_or(pts[1]), &[seq[0], seq[1]], &self.avoid_towns) else { return Built::No };
                    let mut v2 = fp;
                    if g1.is_some() {
                        v2.push(pts[1]);
                    }
                    sm_ = densify(&v2, r, P::STEP);
                }
                let mut keep: Vec<usize> = (0..dd.len()).step_by(2).collect();
                keep.push(dd.len() - 1);
                keep.sort();
                keep.dedup();
                let mut head = pre[..pre.len() - 1].to_vec();
                head.extend_from_slice(&br);
                head.extend(keep[1..].iter().map(|&k| dd[k]));
                let k_ = 3.min(head.len() - 1);
                let mut tail_in = head[head.len() - k_ - 1..].to_vec();
                tail_in.extend_from_slice(&sm_[1..]);
                let tail = unkink(&tail_in, r, P::STEP);
                let mut part = head[..head.len() - k_ - 1].to_vec();
                part.extend(tail);
                parts.push(part);
                via_done = true;
                let l_br = length(&br, r);
                pre_seg = Some((l_pre, v.h_town));
                span_seg = if v.far.is_some() { Some((l_pre, l_pre + l_br, v.h_town, v.h_far)) } else { None };
                let ls: Vec<f64> = cumarc(&dd, r).iter().map(|x| l_pre + l_br + x).collect();
                ledge_seg = Some((ls, dh.iter().map(|x| x + 0.6).collect()));
                fine_any = true;
                continue;
            }
            if steer {
                let (a, b) = (Pose { d: pts[i], t: tans[i] }, Pose { d: pts[i + 1], t: tans[i + 1] });
                if let Some(p) = tr.hybrid_leg(a, b, t, &[seq[i], seq[i + 1]], &self.avoid_towns) {
                    parts.push(p);
                    *used = true;
                    continue;
                }
            }
            let Some(d_) = self.leg(t, pts[i], pts[i + 1], g0, g1) else { return Built::No };
            if i == 0 {
                raw.extend_from_slice(&d_);
            } else {
                raw.extend_from_slice(&d_[1..]);
            }
            let mut sm_ = smooth_path(&d_, r, P::STEP, SMOOTH_ITERS);
            if !shelf_ok(pl, &sm_) {
                let (a_, b_) = (g0.unwrap_or(pts[i]), g1.unwrap_or(pts[i + 1]));
                let Some(fp) = tr.fine_leg(a_, b_, &[seq[i], seq[i + 1]], &self.avoid_towns) else { return Built::No };
                let mut v2 = vec![];
                if g0.is_some() {
                    v2.push(pts[i]);
                }
                v2.extend(fp);
                if g1.is_some() {
                    v2.push(pts[i + 1]);
                }
                sm_ = densify(&v2, r, P::STEP);
                fine_any = true;
            }
            parts.push(sm_);
        }
        let join = |parts: &[Vec<V3>]| -> Vec<V3> {
            let mut d = parts[0].clone();
            for q in &parts[1..] {
                d.extend_from_slice(&q[1..]);
            }
            d
        };
        let d = if via_done {
            join(&parts)
        } else if *used {
            relax(&densify(&join(&parts), r, step), HYBRID_RELAX)
        } else if fine_any {
            unkink(&join(&parts), r, P::STEP)
        } else {
            smooth_path(&raw, r, P::STEP, SMOOTH_ITERS)
        };
        let mut d = despike(&d, r, P::STEP, SPIKE_BEND);
        // 折り返しの点を抜いた跡に残る折れ（SPIKE_BEND より小さい物）をならす。崖の町の線（via）は形が決まっているのでそのまま
        if via.is_none() {
            let q: Vec<V3> = d.iter().map(|x| scl(*x, r)).collect();
            if np::bends_deg(&q).iter().any(|b| *b > t.bend) {
                d = unkink(&d, r, P::STEP);
            }
        }
        let sh = Shape { span: span_seg, ledge: ledge_seg, pre: pre_seg, bend_at, via: via.is_some(), fine: fine_any };
        if via.is_some() {
            // 崖の町の線は形が決まっている（曲線は急だが、電車がゆっくり走る）
            return self.lay(pl, t, seq, pts, &d, sh);
        }
        // 直線と曲線の組に直した線を、もとの線からあまり離れない物から順に試す
        let base = self.lay(pl, t, seq, pts, &d, sh.clone());
        // 半径が下限を割りそうな線は、高くついても直す
        let tight = |b: &Line| np::radii(&b.u, r, 36.0).iter().any(|x| x.1 < t.floor * 1.05);
        let lim = match &base {
            Built::Route(b) if !tight(b) => build_cost(b) * FIT_COST,
            _ => f64::INFINITY,
        };
        let stops = &pts[1..seq.len() - 1];
        for &rmin in t.rmins {
            for tol in if fine_any || t.no == 3 { FIT_TOL.1 } else { FIT_TOL.0 } {
                let Some(c) = curve::fit(&d, stops, r, rmin, tol, step, t.double) else { continue };
                if let Built::Route(mut b) = self.lay(pl, t, seq, pts, &c, sh.clone()) {
                    if build_cost(&b) <= lim {
                        b.fit = true;
                        return Built::Route(b);
                    }
                }
            }
        }
        // 曲線に直せない線は、急な所の点だけをならす（駅の前後は動かさない）
        if matches!(&base, Built::Route(b) if tight(b)) {
            let mut c = d.clone();
            for _ in 0..40 {
                let s = cumarc(&c, r);
                let bad: Vec<f64> = np::radii(&c, r, 36.0).iter().filter(|x| x.1 < t.floor * 1.1).map(|x| x.0).collect();
                if bad.is_empty() {
                    break;
                }
                let old = c.clone();
                for i in 1..c.len() - 1 {
                    let near = bad.iter().any(|x| (x - s[i]).abs() < 72.0) && pts[..seq.len()].iter().all(|q| acos_c(dot(old[i], *q)) * r > 60.0);
                    if near {
                        c[i] = unit(add(scl(old[i], 0.5), scl(add(old[i - 1], old[i + 1]), 0.25)));
                    }
                }
            }
            if let Built::Route(b) = self.lay(pl, t, seq, pts, &c, sh) {
                if !tight(&b) {
                    return Built::Route(b);
                }
            }
        }
        base
    }

    /// 線の向きの並び d から、高さ・区間の種類・駅を決める
    fn lay(&self, pl: &Planet, t: &'static Tier, seq: &[usize], pts: &[V3], d: &[V3], sh: Shape) -> Built {
        let r = self.r;
        let nodes = self.nodes;
        let mut d = d.to_vec();
        let Shape { span: span_seg, ledge: ledge_seg, pre: pre_seg, bend_at, via, fine: fine_any } = sh;
        // 地方線と軽便線は単線：坂を急にでき、地形に沿わせる（トンネル・高架を少なく）
        let single = !t.double;
        if !single {
            // 複線の点の間隔をいつも約 12 m にする。線の長さの端数で 12 m か 24 m かが変わり、24 m だと終点の分岐器
            // （点 2 つ分）が 48 m になって、電車が線路から外れていた
            d = densify(&d, r, t.pitch);
        }
        let n = d.len();
        let (mut span, mut ledge, mut fixed_h): (Option<Vec<bool>>, Option<Vec<bool>>, Option<Vec<f64>>) = (None, None, None);
        if span_seg.is_some() || ledge_seg.is_some() || pre_seg.is_some() {
            fixed_h = Some(vec![f64::NAN; n]);
            span = Some(vec![false; n]);
            ledge = Some(vec![false; n]);
        }
        let s_ = if fixed_h.is_some() { cumarc(&d, r) } else { vec![] };
        if let Some((l0, l1, ha, hb)) = span_seg {
            let sp: Vec<bool> = s_.iter().map(|x| *x >= l0 - 1.0 && *x <= l1 + 1.0).collect();
            let fh = fixed_h.as_mut().unwrap();
            for k in 0..n {
                if sp[k] {
                    fh[k] = ha + 0.6 + (hb - ha) * ((s_[k] - l0) / (l1 - l0).max(1e-9)).clamp(0.0, 1.0);
                }
            }
            span = Some(sp);
        }
        // 町の縁の駅の線：町の高さで平ら。崖の側は棚（横に張り出す）
        if let Some((l0, ha)) = pre_seg {
            let fh = fixed_h.as_mut().unwrap();
            let lg = ledge.as_mut().unwrap();
            for k in 0..n {
                if s_[k] < l0 - 1.0 {
                    fh[k] = ha + 0.6;
                    lg[k] = true;
                }
            }
        }
        if let Some((ls, lh)) = &ledge_seg {
            if ls.len() > 1 {
                let sp = span.clone().unwrap();
                let lg: Vec<bool> = (0..n).map(|k| s_[k] > ls[0] && s_[k] <= *ls.last().unwrap() && !sp[k]).collect();
                let fh = fixed_h.as_mut().unwrap();
                for k in 0..n {
                    if lg[k] {
                        fh[k] = np::interp(s_[k], ls, lh);
                    }
                }
                ledge = Some(lg);
            }
        }
        // 駅の前後は地面の高さにそろえる（高架・トンネルの駅にしない）
        let s2 = cumarc(&d, r);
        let total = *s2.last().unwrap_or(&0.0);
        let mut flat_h = fixed_h.clone().unwrap_or_else(|| vec![f64::NAN; n]);
        let mut hard = vec![false; n];
        {
            let (gg, ww) = P::ground(pl, &d);
            for (i, _) in seq.iter().enumerate() {
                let sv = if i == 0 { STOP_END } else if i == seq.len() - 1 { total - STOP_END } else { s2[argmax_dot(&d, pts[i])] };
                let term = !single && (i == 0 || i == seq.len() - 1);
                let flat = if term { super::transit::TERM_LEVEL } else { STATION_FLAT };
                let zone: Vec<usize> = (0..n).filter(|&k| (s2[k] - sv).abs() <= flat && flat_h[k].is_nan()).collect();
                // 複線の終点は、水にかかっても平らにする（橋の高さで）。分岐器が坂の途中にあると電車が外れる
                let wet = zone.iter().filter(|&&k| ww[k] > gg[k] + 0.2).map(|&k| ww[k] - r + 6.0).fold(f64::MIN, f64::max);
                if zone.is_empty() || (wet > f64::MIN && !term) {
                    continue;
                }
                let mut hs: Vec<f64> = zone.iter().map(|&k| gg[k] - r).collect();
                hs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let h = (hs[hs.len() / 2] + 0.6).max(wet);
                for &k in &zone {
                    flat_h[k] = h;
                    hard[k] = true;
                }
            }
        }
        let (grade, ks) = (t.grade, t.ease);
        // 駅の前後をそろえると高さが折れる（坂に収まらない）なら、そろえずに作る
        let even = |x: &(Vec<V3>, Vec<f64>, Vec<f64>)| x.0.windows(2).all(|w| (norm(w[1]) - norm(w[0])).abs() < 1.5 * grade * norm(sub(w[1], w[0])));
        let smooth_ok = |x: &(Vec<V3>, Vec<f64>, Vec<f64>)| even(x) && np::bends_deg(&x.0).iter().all(|b| *b <= SPIKE_BEND);
        let mut prof = profile_g(pl, &d, Some(&flat_h), grade, ks, Some(&hard)).filter(smooth_ok)
            .or_else(|| profile_g(pl, &d, fixed_h.as_deref(), grade, ks, None));
        if prof.is_none() && self.relaxed {
            // 駅どうしが近くて、両方を地面の高さにそろえると段になるなら、そろえない
            prof = profile_free(pl, &d, Some(&flat_h), grade).filter(even).or_else(|| profile_free(pl, &d, fixed_h.as_deref(), grade));
        }
        let Some((pm, g, w)) = prof else { return Built::No };
        let gs = side_ground(pl, &d);
        if via {
            let st_ = steep_mask(&gs);
            let gr = np::gradient(&g);
            let sp = span.clone().unwrap_or_else(|| vec![false; n]);
            let mut lg = ledge.clone().unwrap_or_else(|| vec![false; n]);
            for k in 0..n {
                let steep = st_[k] || gr[k].abs() / P::STEP > SHELF_SLOPE;
                let dev = (norm(pm[k]) - g[k]).abs() * if w[k] <= g[k] + 0.2 { 1.0 } else { 0.0 };
                lg[k] = lg[k] || (steep && dev > SHELF_DEV && !sp[k]);
            }
            ledge = Some(lg);
        } else {
            let fixed: Option<Vec<bool>> = span.as_ref().map(|sp| (0..n).map(|k| sp[k] || ledge.as_ref().map_or(false, |l| l[k])).collect());
            if !self.relaxed && !t.pierce && !shelf_fits(&pm, &g, &w, &gs, fixed.as_deref()) {
                return Built::No;
            }
        }
        let kind = kinds(&pm, &g, &w, build::RAIL_TOP, Some(&gs), span.as_deref(), ledge.as_deref());
        if !self.relaxed && !water_runs_ok(&kind) {
            return Built::No;
        }
        let s = np::cumlen(&pm);
        let mut bend = np::bends_deg(&pm);
        if let (Some(ba), false) = (bend_at, bend.is_empty()) {
            let sb_ = s[argmax_dot(&d, pts[ba])];
            for (k, b) in bend.iter_mut().enumerate() {
                *b = if (s[k + 1] - sb_).abs() < BEND_WINDOW { *b } else { 0.0 } * (t.bend / MERGE_BEND);
            }
        }
        if seq.len() > 2 && !bend.is_empty() {
            let (mut bm, mut bi) = (f64::MIN, 0usize);
            for (k, b) in bend.iter().enumerate() {
                if *b > bm {
                    bm = *b;
                    bi = k;
                }
            }
            if bm > t.bend {
                let sb = s[bi + 1];
                let mut best = (f64::MAX, 1usize);
                for i in 1..seq.len() - 1 {
                    let v = (s[argmax_dot(&d, pts[i])] - sb).abs();
                    if v < best.0 {
                        best = (v, i);
                    }
                }
                return Built::Split(best.1);
            }
        }
        let mut sts = vec![];
        for (i, &ni) in seq.iter().enumerate() {
            let sv = if i == 0 {
                STOP_END
            } else if i == seq.len() - 1 {
                s.last().unwrap() - STOP_END
            } else {
                s[argmax_dot(&d, pts[i])]
            };
            // 町の縁から遠い駅は「新〇〇」
            let nd = &nodes[ni];
            let far = !nd.mega && nd.kind != "harbor" && P::angdist(pts[i], nd.d, pl.radius) > nd.r + NEW_STATION;
            sts.push(Station { node: nd.id.clone(), name: if far { format!("新{}", nd.name) } else { nd.name.clone() }, s: sv, terminal: i == 0 || i == seq.len() - 1, ..Default::default() });
        }
        station_ledges(pl, &mut sts, &pm, &d);
        for st in sts.iter_mut() {
            station_cut(pl, st, &pm, &d, &s, &g);
        }
        if sts.windows(2).any(|w| w[1].s - w[0].s < build::STATION_LEN as f64 + 20.0) {
            return Built::No;
        }
        let (a, b) = (&nodes[seq[0]], &nodes[*seq.last().unwrap()]);
        let gap = if single { 0.0 } else { P::TRACK_GAP };
        let tracks = [P::offset_track(&pm, &d, gap), P::offset_track(&pm, &d, -gap)];
        let spv = span.clone().unwrap_or_else(|| vec![false; pm.len()]);
        let line = Line {
            id: String::new(), a: a.id.clone(), b: b.id.clone(), name: tier::line_name(t, (&a.name, &a.kind), (&b.name, &b.kind)), tier: t.no,
            nodes: seq.iter().map(|&k| nodes[k].id.clone()).collect(), stations: sts, p: pm.clone(), u: d, ground: g, water: w, kinds: kind,
            side: gs, fine: fine_any, town: !seq.iter().all(|&k| nodes[k].mega), bridge: spv.iter().any(|x| *x), span: spv,
            ledge: ledge.unwrap_or_else(|| vec![false; pm.len()]), via, fit: false, tracks, switchback: vec![], single, sw: [None, None],
        };
        Built::Route(Box::new(line))
    }

    /// 同じ町にほかの路線の駅があってホームが重なったら、横へずらして並べる（A-29）
    fn apart(&self, ni: usize, p_: V3, t_: Option<V3>) -> V3 {
        let k = *self.shift.get(&ni).unwrap_or(&0.0);
        if k == 0.0 {
            return p_;
        }
        let d = self.nodes[ni].d;
        let t = t_.unwrap_or_else(|| unit(sub(p_, scl(d, dot(p_, d)))));
        unit(add(scl(p_, self.r), scl(unit(np::cross(p_, t)), k)))
    }

    /// 作った路線の駅のうち、同じ町のほかの路線の駅と近すぎる物の町
    fn overlaps(&self, r: &Line, seq: &[usize]) -> Option<usize> {
        let s = np::cumlen(&r.p);
        for (st, &ni) in r.stations.iter().zip(seq) {
            let u = r.u[np::ss_left(&s, st.s).min(r.u.len() - 1)];
            if self.used.get(&ni).map_or(false, |vs| vs.iter().any(|v| acos_c(dot(u, *v)) * self.r < PLATFORM_GAP)) {
                return Some(ni);
            }
        }
        None
    }

    fn add_used(&mut self, r: &Line, seq: &[usize]) {
        let s = np::cumlen(&r.p);
        for (st, &ni) in r.stations.iter().zip(seq) {
            let k = np::ss_left(&s, st.s).min(r.u.len() - 1);
            self.used.entry(ni).or_default().push(r.u[k]);
        }
    }

    fn stations_of(&self, seq: &[usize]) -> (Vec<V3>, Vec<Option<V3>>) {
        let (mut pts, mut tans) = (vec![], vec![]);
        let nodes = self.nodes;
        for (i, &ni) in seq.iter().enumerate() {
            let n = &nodes[ni];
            if i == 0 {
                pts.push(self.apart(ni, endpoint(n, nodes[seq[1]].d, self.r, 0.0), None));
                tans.push(None);
            } else if i == seq.len() - 1 {
                pts.push(self.apart(ni, endpoint(n, nodes[seq[seq.len() - 2]].d, self.r, 0.0), None));
                tans.push(None);
            } else {
                let (p_, t_) = through(n, nodes[seq[i - 1]].d, nodes[seq[i + 1]].d, self.r);
                pts.push(self.apart(ni, p_, Some(t_)));
                tans.push(Some(t_));
            }
        }
        (pts, tans)
    }

    fn conts(&self) -> Vec<i64> {
        let lab = self.grid.land_labels();
        let land = self.grid.land_mask();
        self.nodes.iter().map(|n| lab[self.grid.nearest(n.d, Some(&land))]).collect()
    }

    fn served(&self) -> HashSet<usize> {
        let ids: HashSet<&str> = self.routes.iter().flat_map(|r| r.stations.iter().map(|s| s.node.as_str())).collect();
        (0..self.nodes.len()).filter(|&k| ids.contains(self.nodes[k].id.as_str())).collect()
    }

    fn near_served(&self, k: usize, served: &HashSet<usize>, cont: &[i64], n: usize) -> Vec<usize> {
        let mut c: Vec<(f64, usize)> = served.iter().filter(|&&j| cont[j] == cont[k]).map(|&j| (acos_c(dot(self.nodes[k].d, self.nodes[j].d)), j)).collect();
        c.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        c.into_iter().take(n).map(|x| x.1).collect()
    }

    /// 線が 1 本も来なかった所：同じ大陸の、線のある所へ近い順に試す（A-29）
    fn retry(&mut self) -> Vec<Item> {
        let cont = self.conts();
        let served = self.served();
        let mut out = vec![];
        for k in 0..self.nodes.len() {
            if served.contains(&k) || self.retried.contains(&k) {
                continue;
            }
            self.retried.insert(k);
            let mut cands = self.near_served(k, &served, &cont, RETRY_TRIES);
            if cands.is_empty() && self.relaxed {
                // 同じ陸地に駅のある町が無い（島・離れた陸地）：同じ陸地の駅の無い町（島の港の駅も）どうしでつなぐ。
                // ほかの大陸へは、島の港からフェリーで渡る（A-58）
                let all: HashSet<usize> = (0..self.nodes.len()).filter(|&j| j != k).collect();
                cands = self.near_served(k, &all, &cont, RETRY_TRIES);
            }
            for j in cands {
                out.push(Item::Seq(vec![k, j]));
            }
        }
        out
    }

    /// つなぎ直しても線が来なかった町（A-56）：谷を渡る橋をかけ、そこから斜面に沿って下る線を試す
    fn bridge_retry(&mut self, pl: &Planet) -> Vec<Item> {
        let cont = self.conts();
        let served = self.served();
        let mut out = vec![];
        for k in 0..self.nodes.len() {
            if served.contains(&k) || self.bridged.contains(&k) || self.nodes[k].mega {
                continue;
            }
            self.bridged.insert(k);
            let cands = self.near_served(k, &served, &cont, BRIDGE_TARGETS);
            let h_town = P::ground1(pl, self.nodes[k].d).0 - self.r;
            for (at, far, ht, hf) in bridge_anchors(pl, &self.nodes[k]) {
                for &j in &cands {
                    out.push(Item::Via(vec![k, j], Via { at, far: Some(far), h_town: ht, h_far: hf }));
                }
            }
            for &j in &cands {
                let p_ = endpoint(&self.nodes[k], self.nodes[j].d, self.r, 0.0);
                out.push(Item::Via(vec![k, j], Via { at: p_, far: None, h_town, h_far: h_town }));
            }
        }
        out
    }

    /// これから引く区間の探索を、まとめて並べて解いておく（1 本ずつ引く順番と結果は変わらない。駅の場所が後で動いた区間は、
    /// 引くときに解き直す）
    fn look_ahead(&self, tr: &mut Transit, todo: &[Item]) {
        let legs = |it: &Item| -> Vec<Leg> {
            let Item::Seq(seq) = it else { return vec![] };
            let (t, (pts, tans)) = (self.tier(seq), self.stations_of(seq));
            (0..seq.len() - 1).map(|i| Leg::new(Pose { d: pts[i], t: tans[i] }, Pose { d: pts[i + 1], t: tans[i + 1] }, t, &[seq[i], seq[i + 1]])).collect()
        };
        if !todo.first().map_or(false, |x| legs(x).iter().any(|l| !tr.hybrid_memo.contains_key(&l.key))) {
            return;
        }
        self.solve_all(tr, todo.iter().flat_map(legs));
    }

    /// 区間の探索を、覚えていない物から AHEAD 本（コア 1 つあたり）まで並べて解く。難しい区間は易しい区間の何十倍もかかるので、
    /// 多めにまとめて、待つ時間を減らす
    fn solve_all(&self, tr: &mut Transit, legs: impl Iterator<Item = Leg>) {
        let mut seen = HashSet::new();
        let ahead: Vec<Leg> = legs.filter(|l| !tr.hybrid_memo.contains_key(&l.key) && seen.insert(l.key.clone())).take(AHEAD * rayon::current_num_threads()).collect();
        let pl = tr.pl;
        let got: Vec<Option<Vec<V3>>> = ahead.par_iter().with_max_len(1).map(|l| l.solve(pl, &self.avoid_towns)).collect();
        tr.hybrid_memo.extend(ahead.into_iter().map(|l| l.key).zip(got));
    }

    fn run(&mut self, tr: &mut Transit) {
        let pl = tr.pl;
        let mut todo: Vec<Item> = chains(self.nodes, &edges(self.nodes, self.grid, &self.river, &self.border, self.r), self.r).into_iter().map(Item::Seq).collect();
        loop {
            if todo.is_empty() {
                todo = self.retry();
                if todo.is_empty() {
                    todo = self.bridge_retry(pl);
                }
                if todo.is_empty() && !self.relaxed {
                    // それでも駅の無い町：高架・トンネル・橋の長さの上限をゆるめて、もう一度つなぐ（どの町にも駅を作る）
                    self.relaxed = true;
                    self.retried.clear();
                    todo = self.retry();
                }
                if todo.is_empty() {
                    break;
                }
            }
            self.look_ahead(tr, &todo);
            let item = todo.remove(0);
            let seq = item.seq().clone();
            let t = self.tier(&seq);
            let r = match &item {
                Item::Via(_, via) => {
                    let id0 = &self.nodes[seq[0]].id;
                    if self.routes.iter().any(|r_| r_.via && (&r_.a == id0 || &r_.b == id0)) {
                        continue;
                    }
                    let (mut pts, tans) = self.stations_of(&seq);
                    pts[0] = self.apart(seq[0], via.at, None);
                    self.build_route(tr, t, &seq, &pts, &tans, None, Some(via))
                }
                Item::Seq(_) => {
                    let (pts, tans) = self.stations_of(&seq);
                    self.build_route(tr, t, &seq, &pts, &tans, None, None)
                }
            };
            let r = match r {
                Built::Split(k_) => {
                    let mut t2 = vec![Item::Seq(seq[..=k_].to_vec()), Item::Seq(seq[k_..].to_vec())];
                    t2.append(&mut todo);
                    todo = t2;
                    continue;
                }
                Built::No => None,
                Built::Route(r) => Some(*r),
            };
            if r.is_some() && seq.len() == 2 && self.retried.contains(&seq[0]) {
                todo.retain(|x| x.seq()[0] != seq[0]);
            }
            let Some(r) = r else {
                if seq.len() > 2 {
                    let mut t2: Vec<Item> = seq.windows(2).map(|w| Item::Seq(w.to_vec())).collect();
                    t2.append(&mut todo);
                    todo = t2;
                }
                continue;
            };
            if let Some(bad) = self.overlaps(&r, &seq) {
                if *self.shift.get(&bad).unwrap_or(&0.0) < PLATFORM_GAP * 3.0 {
                    *self.shift.entry(bad).or_insert(0.0) += PLATFORM_GAP;
                    todo.insert(0, item);
                    continue;
                }
            }
            for ni in &seq {
                self.shift.remove(ni);
            }
            let mut r = r;
            r.id = format!("L{}", self.routes.len());
            self.add_used(&r, &seq);
            self.routes.push(r);
            self.seqs.push(seq);
        }
        self.merge_ends(tr);
    }

    /// 同じ町で終わる路線が 2 本以上あれば、2 本ずつ 1 本の路線にする（A-38・A-41）
    fn merge_ends(&mut self, tr: &mut Transit) {
        let mut done: HashSet<Vec<usize>> = HashSet::new();
        let nodes = self.nodes;
        loop {
            // 町ごとの端（入れた順）
            let mut ends: Vec<(usize, Vec<(usize, bool)>)> = vec![];
            for (k, sq) in self.seqs.iter().enumerate() {
                for (ni, st) in [(sq[0], true), (*sq.last().unwrap(), false)] {
                    match ends.iter_mut().find(|e| e.0 == ni) {
                        Some(e) => e.1.push((k, st)),
                        None => ends.push((ni, vec![(k, st)])),
                    }
                }
            }
            struct Cand {
                dv: f64,
                ni: usize,
                ka: usize,
                kb: usize,
                seq: Vec<usize>,
                sa: bool,
                sb: bool,
            }
            let mut cands: Vec<Cand> = vec![];
            for (ni, lst) in &ends {
                let d = nodes[*ni].d;
                let tdir = |o: usize| { let v = sub(nodes[o].d, scl(d, dot(nodes[o].d, d))); scl(v, 1.0 / norm(v).max(1e-12)) };
                for i in 0..lst.len() {
                    let (ka, sa) = lst[i];
                    for &(kb, sb) in &lst[i + 1..] {
                        if ka == kb || self.routes[ka].via || self.routes[kb].via || self.routes[ka].tier != self.routes[kb].tier {
                            continue;
                        }
                        let a: Vec<usize> = if sa { self.seqs[ka].iter().rev().cloned().collect() } else { self.seqs[ka].clone() };
                        let b: Vec<usize> = if sb { self.seqs[kb].clone() } else { self.seqs[kb].iter().rev().cloned().collect() };
                        let mut seq = a.clone();
                        seq.extend_from_slice(&b[1..]);
                        let uniq: HashSet<usize> = seq.iter().cloned().collect();
                        if uniq.len() != a.len() + b.len() - 1 || done.contains(&seq) {
                            continue;
                        }
                        let dv = dot(tdir(a[a.len() - 2]), tdir(b[1]));
                        cands.push(Cand { dv, ni: *ni, ka, kb, seq, sa, sb });
                    }
                }
            }
            if cands.is_empty() {
                return;
            }
            cands.sort_by(|x, y| x.dv.partial_cmp(&y.dv).unwrap_or(std::cmp::Ordering::Equal));
            let mut merged = false;
            for (ci, c) in cands.iter().enumerate() {
                if c.dv <= MERGE_DOT {
                    let legs = |c: &Cand| -> Vec<Leg> {
                        let (t, (pts, tans)) = (tier::of(self.routes[c.ka].tier), self.stations_of(&c.seq));
                        (0..c.seq.len() - 1).map(|i| Leg::new(Pose { d: pts[i], t: tans[i] }, Pose { d: pts[i + 1], t: tans[i + 1] }, t, &[c.seq[i], c.seq[i + 1]])).collect()
                    };
                    if legs(c).iter().any(|l| !tr.hybrid_memo.contains_key(&l.key)) {
                        self.solve_all(tr, cands[ci..].iter().filter(|c| c.dv <= MERGE_DOT).flat_map(legs));
                    }
                }
                done.insert(c.seq.clone());
                self.used.clear();
                let others: Vec<(Line, Vec<usize>)> = self.routes.iter().zip(&self.seqs).enumerate().filter(|(k, _)| *k != c.ka && *k != c.kb).map(|(_, (r, s))| (r.clone(), s.clone())).collect();
                for (r_, sq) in &others {
                    self.add_used(r_, sq);
                }
                let mut r: Option<Line> = None;
                if c.dv <= MERGE_DOT {
                    let (pts, tans) = self.stations_of(&c.seq);
                    let bi = c.seq.iter().position(|x| *x == c.ni);
                    if let Some(x) = match self.build_tier(tr, tier::of(self.routes[c.ka].tier), &c.seq, &pts, &tans, bi, None) {
                        // 規格の半径を守れないなら、つながない
                        Built::Route(x) if !x.tight(self.r) => Some(x),
                        _ => None,
                    } {
                        if self.overlaps(&x, &c.seq).is_none() {
                            r = Some(*x);
                        }
                    }
                }
                let sq_new = c.seq.clone();
                if r.is_none() {
                    let ra = if c.sa { rev_route(&self.routes[c.ka]) } else { self.routes[c.ka].clone() };
                    let rb = if c.sb { self.routes[c.kb].clone() } else { rev_route(&self.routes[c.kb]) };
                    let a_: Vec<usize> = if c.sa { self.seqs[c.ka].iter().rev().cloned().collect() } else { self.seqs[c.ka].clone() };
                    let b_: Vec<usize> = if c.sb { self.seqs[c.kb].clone() } else { self.seqs[c.kb].iter().rev().cloned().collect() };
                    if c.dv <= MERGE_DOT {
                        r = self.splice(tr.pl, &ra, &rb, c.ni, nodes[a_[a_.len() - 2]].d, nodes[b_[1]].d);
                        if r.as_ref().map_or(false, |x| self.overlaps(x, &c.seq).is_some()) {
                            r = None;
                        }
                    }
                    let _ = (&a_, &b_);
                    if r.as_ref().map_or(false, |x| self.overlaps(x, &sq_new).is_some()) {
                        r = None;
                    }
                }
                if let Some(r) = r {
                    let (hi, lo) = (c.ka.max(c.kb), c.ka.min(c.kb));
                    self.routes.remove(hi);
                    self.seqs.remove(hi);
                    self.routes.remove(lo);
                    self.seqs.remove(lo);
                    self.routes.push(r);
                    self.seqs.push(sq_new);
                    merged = true;
                    break;
                }
            }
            self.used.clear();
            let all: Vec<(Line, Vec<usize>)> = self.routes.iter().cloned().zip(self.seqs.iter().cloned()).collect();
            for (r_, sq) in &all {
                self.add_used(r_, sq);
            }
            if !merged {
                return;
            }
        }
    }

    /// ra と rb を、今の線路をそのまま使って町の横の駅でつなぐ（町のまわりだけ。A-41）
    fn splice(&self, pl: &Planet, ra: &Line, rb: &Line, ni: usize, prev_d: V3, next_d: V3) -> Option<Line> {
        let t_ = tier::of(ra.tier);
        let r = self.r;
        let n = &self.nodes[ni];
        let (ua, ub) = (&ra.u, &rb.u);
        let sa = np::cumlen(&ra.p);
        let sb = np::cumlen(&rb.p);
        if ra.stations.len() < 2 || rb.stations.len() < 2 {
            return None;
        }
        let (sp, t) = through(n, prev_d, next_d, r);
        let half = build::STATION_LEN as f64 / 2.0 + 20.0;
        let a_lim = sa.last()? - (ra.stations[ra.stations.len() - 2].s + half);
        let b_lim = rb.stations[1].s - half;
        let pt = |u_: &[V3], s_: &[f64], sv: f64| -> (V3, V3) {
            let i_ = (np::ss_left(s_, sv) as i64).clamp(1, u_.len() as i64 - 2) as usize;
            (u_[i_], unit(sub(u_[i_ + 1], u_[i_ - 1])))
        };
        let d = n.d;
        let sq = unit(sub(scl(d, r), sub(scl(sp, r), scl(d, r))));
        let vias = [(sp, t), (sq, t), pt(ua, &sa, ra.stations.last()?.s), pt(ub, &sb, rb.stations[0].s)];
        struct C {
            lc: f64,
            vi: usize,
            dc: Vec<V3>,
            cn: Vec<V3>,
            ij: usize,
            ik: usize,
            sv: V3,
        }
        let mut cands: Vec<C> = vec![];
        for (vi, &(sv, tv)) in vias.iter().enumerate() {
            for sj in np::arange(STOP_END, (STOP_END + SPLICE_REACH).min(a_lim), SPLICE_STEP) {
                let ij = np::ss_left(&sa, sa.last()? - sj);
                if ij < 1 || ij >= ua.len() - 1 {
                    continue;
                }
                let (jv, ta) = (ua[ij], unit(sub(ua[ij + 1], ua[ij - 1])));
                for sk in np::arange(STOP_END, (STOP_END + SPLICE_REACH).min(b_lim), SPLICE_STEP) {
                    let k_ = np::ss_left(&sb, sk);
                    if k_ < 1 || k_ >= ub.len() - 2 {
                        continue;
                    }
                    let (kv, tb) = (ub[k_], unit(sub(ub[k_ + 1], ub[k_ - 1])));
                    let g1 = acos_c(dot(jv, sv)) * r;
                    let g2 = acos_c(dot(sv, kv)) * r;
                    if g1 < half || g2 < half || dot(tv, sub(sv, jv)) <= 0.0 || dot(tv, sub(kv, sv)) <= 0.0 {
                        continue;
                    }
                    for fr in [0.8, 1.2] {
                        let cn = hermite(&[jv, sv, kv], &[ta, tv, tb], r, P::STEP, fr);
                        let lc = length(&cn, r);
                        if lc > SW_MAX + 2.0 * (n.r + TOWN_GAP) {
                            continue;
                        }
                        let mut dc = ua[..=ij].to_vec();
                        dc.extend_from_slice(&cn[1..]);
                        dc.extend_from_slice(&ub[k_ + 1..]);
                        let lo = ij.saturating_sub(3);
                        let hi = (ij + cn.len() + 3).min(dc.len());
                        let bend = np::bends_deg(&dc[lo..hi]);
                        if !bend.is_empty() && bend.iter().cloned().fold(f64::MIN, f64::max) > MERGE_BEND {
                            continue;
                        }
                        let (lo, hi) = (ij.saturating_sub(8), (ij + cn.len() + 8).min(dc.len()));
                        if np::radii(&dc[lo..hi], r, 36.0).iter().any(|x| x.1 < t_.floor) {
                            continue;
                        }
                        cands.push(C { lc, vi, dc, cn, ij, ik: k_, sv });
                    }
                }
            }
        }
        if cands.is_empty() {
            return None;
        }
        cands.sort_by(|a, b| a.lc.partial_cmp(&b.lc).unwrap_or(std::cmp::Ordering::Equal));
        // 町の線は単線のまま。複線どうしなら、終点の分岐器の所の高さを変えない
        let single = ra.single || rb.single;
        let lv = super::transit::TERM_LEVEL;
        let (na, nb) = (sa.iter().filter(|x| **x < STOP_END + lv).count(), sb.iter().filter(|x| **x > sb[sb.len() - 1] - STOP_END - lv).count());
        let hold = |dc: &[V3]| -> (Vec<f64>, Vec<bool>) {
            let n = dc.len();
            let mut h = vec![f64::NAN; n];
            for k in 0..na.min(n) {
                h[k] = norm(ra.p[k]) - r;
            }
            for k in 0..nb.min(n) {
                h[n - 1 - k] = norm(rb.p[rb.p.len() - 1 - k]) - r;
            }
            let hard = h.iter().map(|x| !x.is_nan()).collect();
            (h, hard)
        };
        let mut res = None;
        let mut pick = None;
        'v: for vi in 0..vias.len() {
            for (k, c_) in cands.iter().enumerate().filter(|(_, x)| x.vi == vi).take(SPLICE_TRIES) {
                let mut rr = if single { profile_g(pl, &c_.dc, None, t_.grade, t_.ease, None) } else {
                    let (h, hard) = hold(&c_.dc);
                    profile_g(pl, &c_.dc, Some(&h), P::GRADE, 3, Some(&hard))
                };
                if let Some((pm, g, w)) = &rr {
                    if !t_.pierce && !shelf_fits(pm, g, w, &side_ground(pl, &c_.dc), None) {
                        rr = None;
                    }
                }
                if rr.is_some() {
                    res = rr;
                    pick = Some(k);
                    break 'v;
                }
            }
        }
        let (pm, g, w) = res?;
        let c_ = &cands[pick?];
        let d = c_.dc.clone();
        let gs = side_ground(pl, &d);
        let kind = kinds(&pm, &g, &w, build::RAIL_TOP, Some(&gs), None, None);
        if !water_runs_ok(&kind) {
            return None;
        }
        let s = np::cumlen(&pm);
        let off = (c_.ij + c_.cn.len() - 1) as f64 - c_.ik as f64;
        let at = |i_f: f64| -> f64 {
            let i0 = (i_f.floor() as i64).clamp(0, s.len() as i64 - 2) as usize;
            s[i0] + (s[i0 + 1] - s[i0]) * (i_f - i0 as f64)
        };
        let idx = |sx: &[f64], s_: f64| -> f64 {
            let i0 = (np::ss_left(sx, s_) as i64 - 1).clamp(0, sx.len() as i64 - 2) as usize;
            i0 as f64 + (s_ - sx[i0]) / (sx[i0 + 1] - sx[i0]).max(1e-9)
        };
        let s_mid = s[c_.ij + argmax_dot(&c_.cn, c_.sv)];
        let mid = Station { s: s_mid, terminal: false, ..ra.stations.last()?.clone() };
        let mut sts: Vec<Station> = ra.stations[..ra.stations.len() - 1].iter().map(|st| Station { s: at(idx(&sa, st.s)), ..st.clone() }).collect();
        sts.push(mid);
        for st in &rb.stations[1..] {
            sts.push(Station { s: at(idx(&sb, st.s) + off), ..st.clone() });
        }
        sts[0].terminal = true;
        let nl = sts.len();
        sts[nl - 1].terminal = true;
        if sts.windows(2).any(|w| w[1].s - w[0].s < build::STATION_LEN as f64 + 20.0) {
            return None;
        }
        restation(pl, &mut sts, &pm, &d, &g);
        let by = |id: &str| self.nodes.iter().find(|n| n.id == id).map_or(("", ""), |n| (n.name.as_str(), n.kind.as_str()));
        let mut nds = ra.nodes.clone();
        nds.extend_from_slice(&rb.nodes[1..]);
        let tracks = [P::offset_track(&pm, &d, P::TRACK_GAP), P::offset_track(&pm, &d, -P::TRACK_GAP)];
        Some(Line {
            id: String::new(), a: ra.a.clone(), b: rb.b.clone(), name: tier::line_name(t_, by(&ra.nodes[0]), by(rb.nodes.last().unwrap())), tier: t_.no, nodes: nds,
            stations: sts, p: pm, u: d, ground: g, water: w, kinds: kind, side: gs, town: ra.town || rb.town, single, tracks, ..Default::default()
        })
    }
}

/// 格子の点 s から全部の点への、線路の費用（m。つながらなければ無限大）
fn costs_from(grid: &Grid, river: &[f64], border: &[bool], s: usize) -> Vec<f64> {
    let mut cost = vec![f64::INFINITY; grid.d.len()];
    let mut heap = BinaryHeap::new();
    cost[s] = 0.0;
    heap.push(Reverse((0u64, s)));
    while let Some(Reverse((c, i))) = heap.pop() {
        if c > (cost[i] * 1000.0) as u64 {
            continue;
        }
        for e in grid.neighbors(i) {
            let j = grid.nb_b[e];
            let x = cost[i] + edge_cost(grid, river, border, &tier::LOCAL, i, j, grid.length[e], e, false);
            if x < cost[j] {
                cost[j] = x;
                heap.push(Reverse(((x * 1000.0) as u64, j)));
            }
        }
    }
    cost
}

/// 大陸ごとに、線路の費用の安い所から全部つなぐ（最小全域木）＋ 大きな街どうし。
/// 直線で近くても、山や入り江を挟んだ町どうしは結ばない
fn edges(nodes: &[Node], grid: &Grid, river: &[f64], border: &[bool], r: f64) -> Vec<(usize, usize)> {
    let lab = grid.land_labels();
    let land = grid.land_mask();
    let cont: Vec<i64> = nodes.iter().map(|n| lab[grid.nearest(n.d, Some(&land))]).collect();
    let mut cs = cont.clone();
    cs.sort();
    cs.dedup();
    let mut out: Vec<(usize, usize)> = vec![];
    for c in cs {
        let idx: Vec<usize> = (0..nodes.len()).filter(|&k| cont[k] == c).collect();
        if idx.len() < 2 {
            continue;
        }
        let at: Vec<usize> = idx.iter().map(|&k| grid.nearest(nodes[k].d, Some(&land))).collect();
        let cost: Vec<Vec<f64>> = at.par_iter().map(|&s| {
            let c = costs_from(grid, river, border, s);
            at.iter().map(|&t| c[t]).collect()
        }).collect();
        // 格子の道が無い（同じ点の）組は、直線の距離で
        let a = |i: usize, j: usize| {
            let l = acos_c(dot(nodes[idx[i]].d, nodes[idx[j]].d)) * r;
            let c = 0.5 * (cost[i][j] + cost[j][i]);
            if c.is_finite() { c.max(l) } else { 20.0 * l }
        };
        let mut inside = vec![false; idx.len()];
        inside[0] = true;
        let mut cnt = 1;
        while cnt < idx.len() {
            let mut best = (f64::MAX, usize::MAX, usize::MAX);
            for i in 0..idx.len() {
                if !inside[i] {
                    continue;
                }
                for j in 0..idx.len() {
                    if inside[j] {
                        continue;
                    }
                    let v = (a(i, j), i, j);
                    if v.partial_cmp(&best) == Some(std::cmp::Ordering::Less) {
                        best = v;
                    }
                }
            }
            out.push((idx[best.1], idx[best.2]));
            inside[best.2] = true;
            cnt += 1;
        }
        let big: Vec<usize> = idx.iter().cloned().filter(|&k| nodes[k].kind == "tokyo" || nodes[k].kind == "newyork").collect();
        for &x in &big {
            for &y in &big {
                if x < y && !out.contains(&(x, y)) && !out.contains(&(y, x)) {
                    out.push((x, y));
                }
            }
        }
    }
    out
}

/// 一つなぎにできる所はつなぐ（A-25）：町ごとに、同じ規格でいちばんまっすぐ続く線どうしを組にし、組をたどって路線にする
fn chains(nodes: &[Node], edges: &[(usize, usize)], r: f64) -> Vec<Vec<usize>> {
    let tiers: Vec<u8> = edges.iter().map(|&(a, b)| tier_of(&nodes[a], &nodes[b], r).no).collect();
    let mut inc: Vec<(usize, Vec<(usize, usize)>)> = vec![];
    for (e, &(x, y)) in edges.iter().enumerate() {
        for (a, b) in [(x, y), (y, x)] {
            match inc.iter_mut().find(|v| v.0 == a) {
                Some(v) => v.1.push((e, b)),
                None => inc.push((a, vec![(e, b)])),
            }
        }
    }
    let mut pair: HashMap<(usize, usize), usize> = HashMap::new();
    for (n, lst) in &inc {
        if lst.len() < 2 {
            continue;
        }
        let d = nodes[*n].d;
        let tdir = |o: usize| { let v = sub(nodes[o].d, scl(d, dot(nodes[o].d, d))); scl(v, 1.0 / norm(v).max(1e-12)) };
        let mut cands: Vec<(f64, usize, usize)> = vec![];
        for i in 0..lst.len() {
            for j in i + 1..lst.len() {
                let ((ea, oa), (eb, ob)) = (lst[i], lst[j]);
                if tiers[ea] == tiers[eb] {
                    cands.push((dot(tdir(oa), tdir(ob)), ea, eb));
                }
            }
        }
        cands.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut used: HashSet<usize> = HashSet::new();
        for (dv, ea, eb) in cands {
            if dv > -0.2 {
                break;
            }
            if used.contains(&ea) || used.contains(&eb) {
                continue;
            }
            pair.insert((ea, *n), eb);
            pair.insert((eb, *n), ea);
            used.insert(ea);
            used.insert(eb);
        }
    }
    let other = |e: usize, n: usize| { let (x, y) = edges[e]; if n == x { y } else { x } };
    let mut done: HashSet<usize> = HashSet::new();
    let mut out = vec![];
    for e0 in 0..edges.len() {
        if done.contains(&e0) {
            continue;
        }
        let (mut e, mut n) = (e0, edges[e0].0);
        let mut seen: HashSet<usize> = HashSet::new();
        while let Some(&pe) = pair.get(&(e, n)) {
            if seen.contains(&pe) || done.contains(&pe) {
                break;
            }
            seen.insert(e);
            n = other(pe, n);
            e = pe;
        }
        let mut seq = vec![n];
        loop {
            done.insert(e);
            n = other(e, n);
            seq.push(n);
            match pair.get(&(e, n)) {
                Some(&ne) if !done.contains(&ne) => e = ne,
                _ => break,
            }
        }
        out.push(seq);
    }
    out
}
