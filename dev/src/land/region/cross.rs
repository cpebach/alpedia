//! 街道と線路の交わる所：踏切・線路をまたぐ橋。街道は、駅の中を通らず、線路になるべく直角に渡るように道を選ぶ。

use std::collections::HashMap;

use crate::core::planet::Planet;
use crate::land::megalopolis::build;
use crate::land::megalopolis::np::{self, add, cross, dot, norm, scl, sub, unit};
use crate::land::megalopolis::plan as P;
use crate::land::megalopolis::transit::{self, Line};
use crate::util::v3::V3;

use super::road::{Bridge, Road, BRIDGE_MAX, RAMP};

/// 線路の点を入れるマスの大きさ（m）
const CELL: f64 = 120.0;
/// 線路のそばを通る費用（m）：これより近い所は、線路に重なる・線路のすぐ横
const NEAR: [(f64, f64); 2] = [(16.0, 500.0), (34.0, 120.0)];
/// 線路を渡る費用（m）：1 回ごと・斜めに渡るほど足す分・駅の中
const PASS: f64 = 300.0;
const SKEW: f64 = 350.0;
const IN_STATION: f64 = 5000.0;
/// 線路の橋の所（川の上）で渡る費用（m）：岸で渡る
const ON_RIVER: f64 = 900.0;
/// 駅の中とみなす、駅の真ん中からの距離（m）
pub const STATION_ZONE: f64 = build::STATION_LEN as f64 / 2.0 + 14.0;
/// 踏切にするレールの上面の、地面からの高さの範囲（m）。これより低ければ道が橋でまたぎ、高ければ道が下をくぐる
const LEVEL: (f64, f64) = (-1.0, 4.5);
/// 線路をまたぐ橋の床の、レールの上面からの高さ（m）
pub const OVER: f64 = 5.8;
/// 踏切のとなりの踏切まで、板をそのまま続ける間（m）
const JOIN: f64 = 26.0;
/// 斜めの踏切で、板を線路に沿って延ばす上限（m）
const FILL_MAX: f64 = 14.0;
/// 踏切の坂の長さの上限（m）
const RAMP_MAX: f64 = 60.0;

/// 踏切
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Crossing {
    /// 路線の番号と、線路の始まりからの長さ（m）
    pub line: usize,
    pub s: f64,
    /// レールの上面の点（惑星ローカル）・街道の向き
    pub p: V3,
    pub along: V3,
    /// 線路に沿った、板の半分の長さ（m）
    pub fill: f64,
    /// 板の縁から地面へ下りる坂・となりの踏切までの床
    pub ramps: Vec<Bridge>,
    /// 遮断機：(足もとの点, 棒の向き, 足もとから地面までの深さ)
    pub gates: Vec<(V3, V3, f64)>,
}

/// 街道が線路を渡る所
pub(super) struct Hit {
    /// 街道の点の番号・その先の割合
    pub i: usize,
    f: f64,
    pub line: usize,
    pub j: usize,
    s: f64,
    /// 街道と線路の角の sin・cos
    pub sin: f64,
    cos: f64,
}

/// 線路を場所から探す表
pub struct Rails<'a> {
    pub lines: &'a [Line],
    s: Vec<Vec<f64>>,
    cell: HashMap<[i32; 3], Vec<(u32, u32)>>,
    r: f64,
}

impl<'a> Rails<'a> {
    pub fn new(lines: &'a [Line], r: f64) -> Rails<'a> {
        let mut cell: HashMap<[i32; 3], Vec<(u32, u32)>> = HashMap::new();
        for (l, ln) in lines.iter().enumerate() {
            for j in 0..ln.kinds.len() {
                cell.entry(Self::key(ln.u[j], r)).or_default().push((l as u32, j as u32));
            }
        }
        Rails { lines, s: lines.iter().map(|l| np::cumlen(&l.p)).collect(), cell, r }
    }

    fn key(d: V3, r: f64) -> [i32; 3] {
        d.map(|x| (x * r / CELL).floor() as i32)
    }

    /// 点 d のまわり（CELL m より近い所は全部）の線路の区間
    pub fn around(&self, d: V3) -> Vec<(u32, u32)> {
        let k = Self::key(d, self.r);
        let mut out = vec![];
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    if let Some(v) = self.cell.get(&[k[0] + x, k[1] + y, k[2] + z]) {
                        out.extend_from_slice(v);
                    }
                }
            }
        }
        out
    }

    /// 地面の下・高い所を通る区間（街道のじゃまにならない）
    pub(super) fn clear(&self, l: usize, j: usize) -> bool {
        let ln = &self.lines[l];
        ln.kinds[j] == transit::TUNNEL || norm(ln.p[j]) - ln.ground[j] > LEVEL.1
    }

    /// 点 d を街道が通る費用（m）
    pub fn near_cost(&self, d: V3, segs: &[(u32, u32)]) -> f64 {
        let mut m = f64::INFINITY;
        for &(l, j) in segs {
            let (l, j) = (l as usize, j as usize);
            if !self.clear(l, j) {
                m = m.min(norm(sub(np::lerp(self.lines[l].u[j], self.lines[l].u[j + 1], 0.5), d)) * self.r);
            }
        }
        NEAR.iter().find(|x| m < x.0).map_or(0.0, |x| x.1)
    }

    fn hit(&self, a: V3, b: V3, l: usize, j: usize) -> Option<(f64, f64, f64, f64)> {
        let (p, q) = (self.lines[l].u[j], self.lines[l].u[j + 1]);
        let (n, k) = (cross(a, b), cross(p, q));
        let (p1, q1, a1, b1) = (dot(n, p), dot(n, q), dot(k, a), dot(k, b));
        if p1 * q1 > 0.0 || a1 * b1 > 0.0 || p1 == q1 || a1 == b1 {
            return None;
        }
        let (x, y) = (unit(sub(b, a)), unit(sub(q, p)));
        let c = dot(x, y).clamp(-1.0, 1.0);
        Some((a1 / (a1 - b1), p1 / (p1 - q1), (1.0 - c * c).sqrt(), c))
    }

    /// a → b と街道を進むときに、線路を渡る費用（m）
    pub fn pass_cost(&self, a: V3, b: V3, segs: &[(u32, u32)]) -> f64 {
        let mut c = 0.0;
        for &(l, j) in segs {
            let (l, j) = (l as usize, j as usize);
            let Some((_, g, sin, _)) = self.hit(a, b, l, j) else { continue };
            if self.lines[l].kinds[j] == transit::BRIDGE {
                c += ON_RIVER;
            }
            if self.clear(l, j) {
                continue;
            }
            let s = self.s[l][j] + g * (self.s[l][j + 1] - self.s[l][j]);
            c += PASS + SKEW * (1.0 / sin.max(0.1) - 1.0);
            if self.lines[l].stations.iter().any(|t| (t.s - s).abs() < STATION_ZONE) {
                c += IN_STATION;
            }
        }
        c
    }

    pub(super) fn hits(&self, d: &[V3]) -> Vec<Hit> {
        let mut out: Vec<Hit> = vec![];
        for i in 0..d.len().saturating_sub(1) {
            for (l, j) in self.around(d[i]) {
                let (l, j) = (l as usize, j as usize);
                if let Some((f, g, sin, cos)) = self.hit(d[i], d[i + 1], l, j) {
                    out.push(Hit { i, f, line: l, j, s: self.s[l][j] + g * (self.s[l][j + 1] - self.s[l][j]), sin, cos });
                }
            }
        }
        out.sort_by(|a, b| (a.i as f64 + a.f).total_cmp(&(b.i as f64 + b.f)));
        out
    }

    /// 街道 x に、踏切と線路をまたぐ橋を作る
    pub fn build(&self, pl: &Planet, x: &mut Road) {
        let hits = self.hits(&x.d);
        if hits.is_empty() {
            return;
        }
        let r = self.r;
        let n = x.d.len();
        let arc = np::cumarc(&x.d, r);
        let total = arc[n - 1];
        let at = |s: f64| -> V3 {
            let i = np::ss_right(&arc, s).clamp(1, n - 1);
            unit(np::lerp(x.d[i - 1], x.d[i], ((s - arc[i - 1]) / (arc[i] - arc[i - 1]).max(1e-9)).clamp(0.0, 1.0)))
        };
        let ground = |s: f64| P::ground1(pl, at(s));
        let pos = |h: &Hit| arc[h.i] + h.f * (arc[h.i + 1] - arc[h.i]);
        let top = |h: &Hit| norm(np::lerp(self.lines[h.line].p[h.j], self.lines[h.line].p[h.j + 1], 0.5));
        // もうある橋（川）の範囲
        let taken: Vec<(f64, f64)> = x.bridges.iter().map(|b| (arc[b.from], arc[b.to])).collect();
        let free = |a: f64, b: f64, more: &[(f64, f64)]| !taken.iter().chain(more).any(|t| a < t.1 && b > t.0);
        let mut over: Vec<(f64, f64)> = vec![];
        let mut new_bridges = vec![];
        let mut level: Vec<usize> = vec![];
        for (k, h) in hits.iter().enumerate() {
            let ln = &self.lines[h.line];
            let (c, z) = (pos(h), top(h));
            let up = z - ground(c).0;
            // 駅のホームの所には踏切を作らない（道は駅の前で止まる）
            let platform = ln.stations.iter().any(|t| (t.s - h.s).abs() < build::STATION_LEN as f64 / 2.0);
            if self.clear(h.line, h.j) || ln.kinds[h.j] == transit::BRIDGE || platform {
                continue;
            }
            if up >= LEVEL.0 && ln.single {
                level.push(k);
                continue;
            }
            // 線路をまたぐ橋：両側へ、坂を下りて地面に着く所まで
            let deck = z + OVER;
            let edge = (if ln.single { 4.0 } else { 7.0 }) / h.sin.max(0.3);
            let foot = |dir: f64| -> Option<f64> {
                let mut q = edge;
                while q < BRIDGE_MAX / 2.0 {
                    let s = c + dir * q;
                    if s < 1.0 || s > total - 1.0 {
                        return None;
                    }
                    let (g, w) = ground(s);
                    if w <= g + 0.05 && g >= deck - RAMP * (q - edge) {
                        return Some(q);
                    }
                    q += 4.0;
                }
                None
            };
            let (Some(a), Some(b)) = (foot(-1.0), foot(1.0)) else {
                level.push(k);
                continue;
            };
            if !free(c - a, c + b, &over) {
                level.push(k);
                continue;
            }
            over.push((c - a, c + b));
            let l = a + b;
            let m = (l / super::road::PIECE).ceil().max(2.0) as usize;
            let (mut p, mut drop) = (vec![], vec![]);
            for q in 0..=m {
                let s = c - a + l * q as f64 / m as f64;
                let d = at(s);
                let g = P::ground1(pl, d).0;
                let far = ((s - c).abs() - edge).max(0.0);
                let h0 = if q == 0 || q == m { g } else { (deck - RAMP * far).max(g + 0.05) };
                p.push(scl(d, h0));
                // 線路の上には橋脚を立てない
                drop.push(if far < 1.0 { 0.0 } else { h0 - g });
            }
            let (from, to) = (np::ss_left(&arc, c - a).min(n - 1), np::ss_left(&arc, c + b).min(n - 1));
            for q in from..to {
                x.dry[q] = false;
            }
            new_bridges.push(Bridge { p, drop, from, to });
        }
        // 踏切
        let out = |h: &Hit| (if self.lines[h.line].single { build::SINGLE_W } else { build::SEG_W }) as f64 * build::SEG_S / 2.0;
        let mut cross_out: Vec<Crossing> = vec![];
        for (q, &k) in level.iter().enumerate() {
            let h = &hits[k];
            let (c, z) = (pos(h), top(h));
            if !free(c - 1.0, c + 1.0, &over) {
                continue; // 川の橋・線路をまたぐ橋の下
            }
            let sin = h.sin.max(0.2);
            let e = out(h) / sin;
            let mut ramps = vec![];
            let mut gates = vec![];
            let along = unit(sub(at((c + 2.0).min(total)), at((c - 2.0).max(0.0))));
            for dir in [-1.0, 1.0] {
                let next = if dir > 0.0 { level.get(q + 1) } else { q.checked_sub(1).and_then(|x| level.get(x)) }.map(|&k| &hits[k]);
                let from = scl(at((c + dir * e).clamp(0.0, total)), z);
                if let Some(o) = next.filter(|o| (pos(o) - c).abs() < JOIN) {
                    // となりの踏切まで床を続ける（後の踏切のほうが作る）
                    let far = pos(o) - dir * out(o) / o.sin.max(0.2);
                    if dir < 0.0 && c - e - far > 0.5 {
                        let to = scl(at(far.clamp(0.0, total)), top(o));
                        ramps.push(Bridge { p: vec![to, from], drop: vec![0.0, 0.0], from: h.i, to: h.i });
                    }
                    continue;
                }
                // 地面に着くまで下りる。地面のほうが急に下がる所では、坂も急にする
                let (mut x1, mut slope) = (1.0, RAMP);
                for sl in [RAMP, 0.2, 0.32] {
                    (x1, slope) = (1.0, sl);
                    let mut ok = false;
                    while x1 < RAMP_MAX && !ok {
                        let s = c + dir * (e + x1);
                        ok = s < 0.0 || s > total || ground(s).0 >= z - sl * x1;
                        x1 += if ok { 0.0 } else { 1.0 };
                    }
                    if ok {
                        break;
                    }
                }
                let m = (x1 / super::road::PIECE).ceil() as usize;
                let (mut p, mut drop) = (vec![], vec![]);
                for q in 0..=m {
                    let y = x1 * q as f64 / m as f64;
                    let d = at((c + dir * (e + y)).clamp(0.0, total));
                    let g = P::ground1(pl, d).0;
                    // 地面のほうが高い所は、地面まで上がる
                    let h0 = if q == 0 { z } else if q == m { g } else { z - slope * y };
                    p.push(scl(d, h0));
                    drop.push((h0 - g).max(0.0));
                }
                if dir < 0.0 {
                    p.reverse();
                    drop.reverse();
                }
                ramps.push(Bridge { p, drop, from: h.i, to: h.i });
                // 遮断機：来る車から見て左の端に立て、棒は道を横切る
                let g0 = at((c + dir * (e + 1.8)).clamp(0.0, total));
                let left = scl(cross(g0, along), dir);
                let left = unit(sub(left, scl(g0, dot(left, g0))));
                let foot = unit(add(scl(g0, r), scl(left, x.half + 1.0)));
                let hh = z - RAMP * 1.8;
                gates.push((scl(foot, hh), scl(left, -1.0), (hh - P::ground1(pl, foot).0).max(0.0)));
            }
            let fill = ((x.half + 0.5 + out(h) * h.cos.abs()) / sin).min(FILL_MAX);
            let ln = &self.lines[h.line];
            let g = (h.s - self.s[h.line][h.j]) / (self.s[h.line][h.j + 1] - self.s[h.line][h.j]).max(1e-9);
            cross_out.push(Crossing { line: h.line, s: h.s, p: np::lerp(ln.p[h.j], ln.p[h.j + 1], g), along, fill, ramps, gates });
        }
        x.cross = cross_out;
        x.bridges.extend(new_bridges);
        x.bridges.sort_by_key(|b| b.from);
    }
}
