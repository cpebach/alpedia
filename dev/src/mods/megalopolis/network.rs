//! 線路の網（元の transit.network）：大陸ごとに近い所から全部つなぎ（最小全域木）、まっすぐ続く線は 1 本の路線にする。
//! 線が来なかった所はほかの所とつなぎ直し、それでも来なければ谷を渡る橋をかけてから崖に沿って下る（A-56）。
//! 同じ町で終わる 2 本は直通にする・町のまわりだけつなぎ直す・町の駅で折り返す（スイッチバック。A-38・A-41）。

use std::collections::{HashMap, HashSet};

use crate::core::planet::Planet;
use crate::util::v3::V3;

use super::build;
use super::np::{self, acos_c, add, dot, norm, scl, sub, unit};
use super::plan::{self as P, Seed};
use super::transit::*;

pub const RETRY_TRIES: usize = 6;
pub const PLATFORM_GAP: f64 = 45.0;
pub const SW_JUNC: f64 = 60.0;
pub const SW_BEND: f64 = 14.0;
pub const SW_MAX: f64 = 900.0;
pub const SPLICE_REACH: f64 = 600.0;
pub const SPLICE_STEP: f64 = 120.0;
pub const SPLICE_TRIES: usize = 4;
pub const SW_REACH: f64 = 800.0;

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
        Transit { pl, desc: DescCache::default(), fine_memo: HashMap::new() }
    }

    pub fn network(&mut self, grid: &Grid, nodes: &[Node], _seed: &Seed) -> Vec<Line> {
        let mut net = Net { grid, nodes, r: grid.r, in_town: vec![], avoid_towns: vec![], routes: vec![], seqs: vec![], used: HashMap::new(),
                            shift: HashMap::new(), retried: HashSet::new(), bridged: HashSet::new() };
        net.in_town = (0..grid.d.len()).map(|i| nodes.iter().any(|n| dot(grid.d[i], n.d) > ((n.r + 60.0) / grid.r).cos())).collect();
        net.avoid_towns = nodes.iter().map(|n| (n.d, n.r + 60.0)).collect();
        net.run(self);
        let mut routes = net.routes;
        for (k, r) in routes.iter_mut().enumerate() {
            r.id = format!("L{k}");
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
}

struct Net<'g> {
    grid: &'g Grid,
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
}

impl<'g> Net<'g> {
    /// 駅の点 p0 → p1 の道（向きの並び）。g0・g1 は駅の向きの道しるべ
    fn leg(&self, p0: V3, p1: V3, g0: Option<V3>, g1: Option<V3>) -> Option<Vec<V3>> {
        let grid = self.grid;
        let (s, t) = (grid.nearest(p0, None), grid.nearest(p1, None));
        let in_town = &self.in_town;
        let path = grid.astar(s, t, |i, j, l, e| {
            let dh = (grid.h[j] - grid.h[i]).abs();
            let mut c = l * (1.0 + grid.earth[e] / EARTH_SCALE + ALT_COST * (0.5 * (grid.h[i] + grid.h[j])).max(0.0)) + CLIMB_COST * dh;
            let ex = dh - P::GRADE * l * GRADE_SLACK;
            if ex > 0.0 {
                c += STEEP_COST * ex;
            }
            if grid.water[j] || grid.water[i] || grid.wet_mid[e] {
                c += l * WATER_COST;
            }
            if in_town[j] && j != s && j != t {
                c += l * TOWN_COST;
            }
            c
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

    fn build_route(&self, tr: &mut Transit, seq: &[usize], pts: &[V3], tans: &[Option<V3>], bend_at: Option<usize>, via: Option<&Via>) -> Built {
        let pl = tr.pl;
        let r = self.r;
        let nodes = self.nodes;
        let mut raw: Vec<V3> = vec![];
        let mut parts: Vec<Vec<V3>> = vec![];
        let mut fine_any = false;
        let (mut span_seg, mut ledge_seg, mut via_done) = (None::<(f64, f64, f64)>, None::<(Vec<f64>, Vec<f64>)>, false);
        for i in 0..seq.len() - 1 {
            let g0 = tans[i].map(|t| unit(add(scl(pts[i], r), scl(t, STATION_GUIDE))));
            let g1 = tans[i + 1].map(|t| unit(sub(scl(pts[i + 1], r), scl(t, STATION_GUIDE))));
            if let (Some(v), 0) = (via, i) {
                let q = v.far.unwrap_or(pts[0]);
                let br = if v.far.is_some() { densify(&[pts[0], q], r, P::STEP) } else { vec![pts[0]] };
                let t0 = if v.far.is_some() { sub(q, pts[0]) } else { sub(pts[1], pts[0]) };
                let hb = P::ground1(pl, pts[1]).0 - r;
                let Some((dd, dh)) = cliff_descent(&mut tr.desc, pl, q, t0, v.h_far, pts[1], hb) else { return Built::No };
                let b = *dd.last().unwrap();
                let Some(d_) = self.leg(b, pts[1], None, g1) else { return Built::No };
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
                let mut head = br.clone();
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
                span_seg = if v.far.is_some() { Some((l_br, v.h_town, v.h_far)) } else { None };
                let ls: Vec<f64> = cumarc(&dd, r).iter().map(|x| l_br + x).collect();
                ledge_seg = Some((ls, dh.iter().map(|x| x + 0.6).collect()));
                fine_any = true;
                continue;
            }
            let Some(d_) = self.leg(pts[i], pts[i + 1], g0, g1) else { return Built::No };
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
        } else if fine_any {
            unkink(&join(&parts), r, P::STEP)
        } else {
            smooth_path(&raw, r, P::STEP, SMOOTH_ITERS)
        };
        let n = d.len();
        let (mut span, mut ledge, mut fixed_h): (Option<Vec<bool>>, Option<Vec<bool>>, Option<Vec<f64>>) = (None, None, None);
        if span_seg.is_some() || ledge_seg.is_some() {
            fixed_h = Some(vec![f64::NAN; n]);
            span = Some(vec![false; n]);
            ledge = Some(vec![false; n]);
        }
        let s_ = if fixed_h.is_some() { cumarc(&d, r) } else { vec![] };
        if let Some((l_, ha, hb)) = span_seg {
            let sp: Vec<bool> = s_.iter().map(|x| *x <= l_ + 1.0).collect();
            let fh = fixed_h.as_mut().unwrap();
            for k in 0..n {
                if sp[k] {
                    fh[k] = ha + 0.6 + (hb - ha) * (s_[k] / l_.max(1e-9)).clamp(0.0, 1.0);
                }
            }
            span = Some(sp);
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
        let Some((pm, g, w)) = profile(pl, &d, fixed_h.as_deref()) else { return Built::No };
        let gs = side_ground(pl, &d);
        if via.is_some() {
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
            if !shelf_fits(&pm, &g, &w, &gs, fixed.as_deref()) {
                return Built::No;
            }
        }
        let kind = kinds(&pm, &g, &w, build::RAIL_TOP, Some(&gs), span.as_deref(), ledge.as_deref());
        if !water_runs_ok(&kind) {
            return Built::No;
        }
        let s = np::cumlen(&pm);
        let mut bend = np::bends_deg(&pm);
        if let (Some(ba), false) = (bend_at, bend.is_empty()) {
            let sb_ = s[argmax_dot(&d, pts[ba])];
            for (k, b) in bend.iter_mut().enumerate() {
                *b = if (s[k + 1] - sb_).abs() < BEND_WINDOW { *b } else { 0.0 } * (MAX_BEND / MERGE_BEND);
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
            if bm > MAX_BEND {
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
            sts.push(Station { node: nodes[ni].id.clone(), name: nodes[ni].name.clone(), s: sv, terminal: i == 0 || i == seq.len() - 1, ..Default::default() });
        }
        for st in sts.iter_mut() {
            station_cut(pl, st, &pm, &d, &s, &g);
        }
        if sts.windows(2).any(|w| w[1].s - w[0].s < build::STATION_LEN as f64 + 20.0) {
            return Built::No;
        }
        let (a, b) = (&nodes[seq[0]], &nodes[*seq.last().unwrap()]);
        let tracks = [P::offset_track(&pm, &d, P::TRACK_GAP), P::offset_track(&pm, &d, -P::TRACK_GAP)];
        let spv = span.clone().unwrap_or_else(|| vec![false; pm.len()]);
        let line = Line {
            id: String::new(), a: a.id.clone(), b: b.id.clone(), name: format!("{}・{}線", a.name, b.name),
            nodes: seq.iter().map(|&k| nodes[k].id.clone()).collect(), stations: sts, p: pm.clone(), u: d, ground: g, water: w, kinds: kind,
            side: gs, fine: fine_any, town: !seq.iter().all(|&k| nodes[k].mega), bridge: spv.iter().any(|x| *x), span: spv,
            ledge: ledge.unwrap_or_else(|| vec![false; pm.len()]), via: via.is_some(), tracks, switchback: vec![],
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
            for j in self.near_served(k, &served, &cont, RETRY_TRIES) {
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

    fn run(&mut self, tr: &mut Transit) {
        let pl = tr.pl;
        let mut todo: Vec<Item> = chains(self.nodes, &edges(self.nodes, self.grid, self.r)).into_iter().map(Item::Seq).collect();
        loop {
            if todo.is_empty() {
                todo = self.retry();
                if todo.is_empty() {
                    todo = self.bridge_retry(pl);
                }
                if todo.is_empty() {
                    break;
                }
            }
            let item = todo.remove(0);
            let seq = item.seq().clone();
            let r = match &item {
                Item::Via(_, via) => {
                    let id0 = &self.nodes[seq[0]].id;
                    if self.routes.iter().any(|r_| r_.via && (&r_.a == id0 || &r_.b == id0)) {
                        continue;
                    }
                    let (mut pts, tans) = self.stations_of(&seq);
                    pts[0] = self.apart(seq[0], via.at, None);
                    self.build_route(tr, &seq, &pts, &tans, None, Some(via))
                }
                Item::Seq(_) => {
                    let (pts, tans) = self.stations_of(&seq);
                    self.build_route(tr, &seq, &pts, &tans, None, None)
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
                        if ka == kb || self.routes[ka].via || self.routes[kb].via {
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
            for c in cands {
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
                    if let Built::Route(x) = self.build_route(tr, &c.seq, &pts, &tans, bi, None) {
                        if self.overlaps(&x, &c.seq).is_none() {
                            r = Some(*x);
                        }
                    }
                }
                let mut sq_new = c.seq.clone();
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
                    if r.is_none() {
                        r = self.switchback(tr.pl, &ra, &rb);
                        sq_new = a_.clone();
                        sq_new.extend_from_slice(&b_);
                    }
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

    /// ra（町で終わる）と rb（同じ町から始まる）を、町の駅で折り返す 1 本の路線にする（スイッチバック。A-41）
    fn switchback(&self, pl: &Planet, ra: &Line, rb: &Line) -> Option<Line> {
        let r = self.r;
        let (pa, ua) = (&ra.p, &ra.u);
        let (pb, ub) = (&rb.p, &rb.u);
        let sa = np::cumlen(pa);
        let sb = np::cumlen(pb);
        let back = STOP_END + build::STATION_LEN as f64 / 2.0 + SW_JUNC;
        if *sa.last()? < back + 200.0 || *sb.last()? < back + 200.0 || ra.stations.len() < 2 || rb.stations.len() < 2 {
            return None;
        }
        if rb.stations[1].s < back + build::STATION_LEN as f64 {
            return None;
        }
        let c = ua.len() - 1;
        let ij = np::ss_left(&sa, sa.last()? - back);
        let ret: Vec<V3> = ua[ij..].iter().rev().cloned().collect();
        let ta = unit(sub(ua[ij - 1], ua[ij + 1]));
        let jv = ua[ij];
        let j0 = c + ret.len() - 1;
        let mut found: Option<(Vec<V3>, Vec<V3>, usize)> = None;
        let s_next = rb.stations[1].s - build::STATION_LEN as f64 / 2.0 - 20.0;
        let hi = (back + SW_REACH).min(sb.last()? - 100.0).min(s_next);
        'outer: for sk in np::arange(back, hi, 50.0) {
            let k_ = np::ss_left(&sb, sk);
            if k_ < 1 || k_ >= ub.len() - 2 {
                continue;
            }
            let tb = unit(sub(ub[k_ + 1], ub[k_ - 1]));
            let kv = ub[k_];
            let gap = acos_c(dot(jv, kv)) * r;
            for fr in [0.3, 0.45, 0.7] {
                let lead = 30f64.max(fr * gap);
                let ctrl = [jv, unit(add(scl(jv, r), scl(ta, lead))), unit(sub(scl(kv, r), scl(tb, lead))), kv];
                let cn = smooth_path(&ctrl, r, P::STEP, 30);
                let lc = length(&cn, r);
                if lc > SW_MAX {
                    continue;
                }
                let mut dc = ua.clone();
                dc.extend_from_slice(&ret[1..]);
                dc.extend_from_slice(&cn[1..]);
                dc.extend_from_slice(&ub[k_ + 1..]);
                let lo = (j0 as i64 - 3).max(c as i64 + 1) as usize;
                let hi2 = (j0 + cn.len() + 3).min(dc.len());
                let bend = if lo < hi2 { np::bends_deg(&dc[lo..hi2]) } else { vec![] };
                if bend.is_empty() || bend.iter().cloned().fold(f64::MIN, f64::max) <= SW_BEND {
                    found = Some((dc, cn, k_));
                    break 'outer;
                }
            }
        }
        let (d, con, ik) = found?;
        let (pm, g, w) = profile(pl, &d, None)?;
        let gs = side_ground(pl, &d);
        if !shelf_fits(&pm, &g, &w, &gs, None) {
            return None;
        }
        let mut kind = kinds(&pm, &g, &w, build::RAIL_TOP, Some(&gs), None, None);
        let nret = ret.len() - 1;
        for k in kind.iter_mut().skip(c).take(nret) {
            *k = SHARED;
        }
        if !water_runs_ok(&kind) {
            return None;
        }
        let s = np::cumlen(&pm);
        let at = |i_f: f64| -> f64 {
            let i0 = (i_f.floor() as i64).clamp(0, s.len() as i64 - 2) as usize;
            s[i0] + (s[i0 + 1] - s[i0]) * (i_f - i0 as f64)
        };
        let idx = |sx: &[f64], s_: f64| -> f64 {
            let i0 = (np::ss_left(sx, s_) as i64 - 1).clamp(0, sx.len() as i64 - 2) as usize;
            i0 as f64 + (s_ - sx[i0]) / (sx[i0 + 1] - sx[i0]).max(1e-9)
        };
        let mut sts = vec![];
        for (k, st) in ra.stations.iter().enumerate() {
            let ix = idx(&sa, st.s);
            if k == ra.stations.len() - 1 {
                sts.push(Station { s: at(ix), terminal: false, reverse: true, ..st.clone() });
                sts.push(Station { s: at(2.0 * c as f64 - ix), terminal: false, alias: true, ..st.clone() });
            } else {
                sts.push(Station { s: at(ix), ..st.clone() });
            }
        }
        let off = (c + nret + con.len() - 1) as f64 - ik as f64;
        for st in &rb.stations[1..] {
            sts.push(Station { s: at(idx(&sb, st.s) + off), ..st.clone() });
        }
        sts[0].terminal = true;
        let nl = sts.len();
        sts[nl - 1].terminal = true;
        restation(pl, &mut sts, &pm, &d, &g);
        let mut tr0 = P::offset_track(&pm[..=c], &d[..=c], P::TRACK_GAP);
        tr0.extend_from_slice(&P::offset_track(&pm[c..], &d[c..], -P::TRACK_GAP)[1..]);
        let mut tr1 = P::offset_track(&pm[..=c], &d[..=c], -P::TRACK_GAP);
        tr1.extend_from_slice(&P::offset_track(&pm[c..], &d[c..], P::TRACK_GAP)[1..]);
        let by = |id: &str| self.nodes.iter().find(|n| n.id == id).map_or(String::new(), |n| n.name.clone());
        let mut nds = ra.nodes.clone();
        nds.extend_from_slice(&rb.nodes[1..]);
        Some(Line {
            id: String::new(), a: ra.a.clone(), b: rb.b.clone(), name: format!("{}・{}線", by(&ra.nodes[0]), by(rb.nodes.last().unwrap())), nodes: nds,
            stations: sts, p: pm, u: d, ground: g, water: w, kinds: kind, side: gs, town: ra.town || rb.town, tracks: [tr0, tr1],
            switchback: vec![c], ..Default::default()
        })
    }

    /// ra と rb を、今の線路をそのまま使って町の横の駅でつなぐ（町のまわりだけ。A-41）
    fn splice(&self, pl: &Planet, ra: &Line, rb: &Line, ni: usize, prev_d: V3, next_d: V3) -> Option<Line> {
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
                        cands.push(C { lc, vi, dc, cn, ij, ik: k_, sv });
                    }
                }
            }
        }
        if cands.is_empty() {
            return None;
        }
        cands.sort_by(|a, b| a.lc.partial_cmp(&b.lc).unwrap_or(std::cmp::Ordering::Equal));
        let mut res = None;
        let mut pick = None;
        'v: for vi in 0..vias.len() {
            for (k, c_) in cands.iter().enumerate().filter(|(_, x)| x.vi == vi).take(SPLICE_TRIES) {
                let mut rr = profile(pl, &c_.dc, None);
                if let Some((pm, g, w)) = &rr {
                    if !shelf_fits(pm, g, w, &side_ground(pl, &c_.dc), None) {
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
        let by = |id: &str| self.nodes.iter().find(|n| n.id == id).map_or(String::new(), |n| n.name.clone());
        let mut nds = ra.nodes.clone();
        nds.extend_from_slice(&rb.nodes[1..]);
        let tracks = [P::offset_track(&pm, &d, P::TRACK_GAP), P::offset_track(&pm, &d, -P::TRACK_GAP)];
        Some(Line {
            id: String::new(), a: ra.a.clone(), b: rb.b.clone(), name: format!("{}・{}線", by(&ra.nodes[0]), by(rb.nodes.last().unwrap())), nodes: nds,
            stations: sts, p: pm, u: d, ground: g, water: w, kinds: kind, side: gs, town: ra.town || rb.town, tracks, ..Default::default()
        })
    }
}

/// 大陸ごとに、近い所から全部つなぐ（最小全域木）＋ 大きな街どうし
fn edges(nodes: &[Node], grid: &Grid, r: f64) -> Vec<(usize, usize)> {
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
        let a = |i: usize, j: usize| acos_c(dot(nodes[idx[i]].d, nodes[idx[j]].d)) * r;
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

/// 一つなぎにできる所はつなぐ（A-25）：町ごとに、いちばんまっすぐ続く線どうしを組にし、組をたどって路線にする
fn chains(nodes: &[Node], edges: &[(usize, usize)]) -> Vec<Vec<usize>> {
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
                cands.push((dot(tdir(oa), tdir(ob)), ea, eb));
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
