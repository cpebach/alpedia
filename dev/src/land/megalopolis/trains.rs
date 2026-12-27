//! 電車の時刻表：路線を各駅に止まりながら終点まで行き、終点で折り返す。
//! 複線の終点は分岐器でホームの 1 本の線に入り、分岐器を出発の線へ切り替えて戻る（横へずらさない。A-57）。
//!
//! 位置・次の駅・各駅に次の電車が来るまでの時間は、ワールドの時刻だけで決まる（保存しない）。

use std::collections::HashSet;

use crate::util::v3::{self, V3};

use super::np;

pub const VMAX: f64 = 33.0;
pub const ACC: f64 = 0.7;
pub const DWELL_MID: f64 = 20.0;
pub const DWELL_END: f64 = 30.0;
pub const TRAIN_EVERY: f64 = 9000.0;
pub const CARS: i64 = 3;

/// カーブで許す横の加速度（m/s²）。実際の鉄道と同じくらい
pub const LATERAL: f64 = 1.0;
/// 走り方の表の刻み（m）
const DS: f64 = 10.0;

/// 半径 r m のカーブを走ってよい速さ
pub fn curve_speed(r: f64) -> f64 {
    (LATERAL * r).sqrt().min(VMAX)
}

/// 坂の変わり目で、車輪がレールから離れるときの上下の速さの上限（m/s）。
/// 速さ × 勾配の差がこれ以下なら、跳ねても 0.16 m までで、フランジの案内（rail::RAIL_HOLD_UP）が切れない
pub const HOP: f64 = 1.8;
/// 坂の変わり目をまとめて数える長さ（m）：車軸の間くらい
const HOP_SPAN: f64 = 16.0;

/// 勾配が dg 変わる所を通ってよい速さ
pub fn grade_speed(dg: f64) -> f64 {
    (HOP / dg.abs().max(1e-6)).min(VMAX)
}

/// 線路の所ごとの速さの上限：(始まりからの長さ m, m/s)。長さの順。無い所は VMAX
pub type Limits = [(f64, f64)];

/// 線は 24 m おきの点なので、測る所によって半径が 1 割ほど変わる。その分の余裕
const MARGIN: f64 = 0.92;

/// 線 u（向き）・p（高さも含む点）の、カーブと坂の変わり目での速さの上限。編成の長さの分だけ前後に広げる。
/// vmax：路線の規格の最高の速さ。位置は電車と同じ、p に沿った長さ（u の長さとは、高さと坂の分だけ違い、長い線では数百 m ずれる）
pub fn limits(u: &[V3], p: &[V3], r: f64, vmax: f64) -> Vec<(f64, f64)> {
    let (su, sp) = (np::cumarc(u, r), np::cumlen(p));
    let mut q = np::radii(u, r, 36.0);
    for x in &mut q {
        let i = np::ss_right(&su, x.0).clamp(1, su.len() - 1);
        x.0 = sp[i - 1] + (sp[i] - sp[i - 1]) * (x.0 - su[i - 1]) / (su[i] - su[i - 1]).max(1e-9);
    }
    let half = ((CARS as f64 * 10.0 + 6.0) / 10.0).ceil() as usize;
    // 坂の変わり目ごとの上限：(長さ, 速さ)
    let gr: Vec<f64> = (1..p.len()).map(|i| (v3::norm(p[i]) - v3::norm(p[i - 1])) / (sp[i] - sp[i - 1]).max(1e-9)).collect();
    let hops: Vec<(f64, f64)> = (1..gr.len()).map(|i| {
        let far = (i..gr.len()).take_while(|&j| j == i || sp[j] - sp[i] < HOP_SPAN).map(|j| (gr[j] - gr[i - 1]).abs()).fold(0.0, f64::max);
        (sp[i], grade_speed(far))
    }).collect();
    let reach = half as f64 * 10.0;
    (0..q.len()).map(|i| {
        let m = q[i.saturating_sub(half)..(i + half + 1).min(q.len())].iter().map(|x| x.1).fold(f64::MAX, f64::min);
        let a = hops.partition_point(|h| h.0 < q[i].0 - reach);
        let g = hops[a..].iter().take_while(|h| h.0 <= q[i].0 + reach).map(|h| h.1).fold(VMAX, f64::min);
        (q[i].0, (MARGIN * curve_speed(m)).min(g).min(vmax))
    }).collect()
}

/// 止まった所から止まった所までの走り方。カーブの手前で減速し、抜けてから加速する
#[derive(Clone, Debug)]
pub enum Run {
    /// (秒, 進んだ m, 速さ) の並び。間は同じ加速度
    Move(Vec<(f64, f64, f64)>),
    /// 折り返し：その場で向きを変える
    Turn { d: f64 },
}

impl Run {
    /// 線路の a m から b m へ（b が小さければ逆向き）
    pub fn new(a: f64, b: f64, lim: &Limits) -> Run {
        let d = (b - a).abs();
        let n = (d / DS).ceil().max(2.0) as usize;
        let h = d / n as f64;
        let top = |x: f64| -> f64 {
            let s = a + (b - a).signum() * x;
            let i = lim.partition_point(|q| q.0 < s - h);
            lim[i..].iter().take_while(|q| q.0 <= s + h).map(|q| q.1).fold(VMAX, f64::min)
        };
        let mut v: Vec<f64> = (0..=n).map(|k| if k == 0 || k == n { 0.0 } else { top(k as f64 * h) }).collect();
        for k in 1..=n {
            v[k] = v[k].min((v[k - 1] * v[k - 1] + 2.0 * ACC * h).sqrt());
        }
        for k in (0..n).rev() {
            v[k] = v[k].min((v[k + 1] * v[k + 1] + 2.0 * ACC * h).sqrt());
        }
        let mut t = 0.0;
        let mut out = vec![(0.0, 0.0, 0.0)];
        for k in 1..=n {
            t += 2.0 * h / (v[k - 1] + v[k]).max(1e-6);
            out.push((t, k as f64 * h, v[k]));
        }
        Run::Move(out)
    }
    pub fn time(&self) -> f64 {
        match self {
            Run::Move(q) => q[q.len() - 1].0,
            Run::Turn { .. } => 0.0,
        }
    }
    /// tt 秒後の (進んだ m, 速さ)
    pub fn at(&self, tt: f64) -> (f64, f64) {
        match self {
            Run::Turn { d } => (d.abs(), 0.0),
            Run::Move(q) => {
                let i = q.partition_point(|x| x.0 <= tt).clamp(1, q.len() - 1);
                let (a, b) = (q[i - 1], q[i]);
                let w = (tt - a.0).clamp(0.0, b.0 - a.0);
                let acc = (b.2 - a.2) / (b.0 - a.0).max(1e-9);
                (a.1 + a.2 * w + 0.5 * acc * w * w, a.2 + acc * w)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Ev {
    Dwell { t: f64, dur: f64, i: usize, d: i64 },
    Run { t: f64, dur: f64, i: usize, d: i64, j: usize, f: Run },
    /// 車両基地 y.0 から出る・y.1 へ入る（a m の所から向き d へ走る。j は次の駅。X-100）
    Yard { t: f64, dur: f64, a: f64, d: i64, j: usize, y: (Option<usize>, Option<usize>), f: Run },
    /// 車両基地 y の s m の所で休む（出ていく向き d・次の駅 j）
    Rest { t: f64, dur: f64, s: f64, d: i64, j: usize, y: usize },
}

impl Ev {
    fn span(&self) -> (f64, f64) {
        match self {
            Ev::Dwell { t, dur, .. } | Ev::Run { t, dur, .. } | Ev::Yard { t, dur, .. } | Ev::Rest { t, dur, .. } => (*t, *dur),
        }
    }
}

/// 時刻 t の電車の様子
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub s: f64,
    /// 速さ（符号つき）
    pub v: f64,
    pub dir: i64,
    /// 止まっている駅
    pub at: Option<usize>,
    pub next: i64,
    /// 入っていく・休んでいる・出ていく車両基地（路線の基地の番号。X-100）
    pub yard: Option<usize>,
}

/// 1 つの路線の 1 周（往復）の時刻表
#[derive(Clone, Debug)]
pub struct Timeline {
    pub stops: Vec<f64>,
    pub same: HashSet<usize>,
    pub ev: Vec<Ev>,
    pub period: f64,
}

impl Timeline {
    pub fn new(stops: Vec<f64>, same: &[usize], lim: &Limits) -> Timeline {
        let same: HashSet<usize> = same.iter().cloned().collect();
        let k = stops.len() - 1;
        let mut ev = vec![];
        let mut t = 0.0;
        let mut order: Vec<(usize, i64)> = (0..k).map(|i| (i, 1)).collect();
        order.extend((1..=k).rev().map(|i| (i, -1)));
        for (i, d) in order {
            let term = i == 0 || i == k;
            let dwell = if term { DWELL_END } else { DWELL_MID };
            ev.push(Ev::Dwell { t, dur: dwell, i, d });
            t += dwell;
            let j = (i as i64 + d) as usize;
            let f = if same.contains(&i.min(j)) { Run::Turn { d: stops[j] - stops[i] } } else { Run::new(stops[i], stops[j], lim) };
            let tr = f.time();
            ev.push(Ev::Run { t, dur: tr, i, d, j, f });
            t += tr;
        }
        Timeline { stops, same, ev, period: t }
    }

    pub fn state(&self, t: f64) -> State {
        let tt = t.rem_euclid(self.period);
        // 時刻の順に並んでいる。長さ 0 の折り返しは選ばれない
        let e = &self.ev[self.ev.partition_point(|x| x.span().0 <= tt).max(1) - 1];
        match e {
            &Ev::Dwell { i, d, .. } => State { s: self.stops[i], v: 0.0, dir: d, at: Some(i), next: i as i64 + d, yard: None },
            Ev::Run { t: t0, i, d, j, f, .. } => {
                let (t0, i, d, j) = (*t0, *i, *d, *j);
                let (x, v) = f.at(tt - t0);
                State { s: self.stops[i] + d as f64 * x, v: d as f64 * v, dir: d, at: None, next: j as i64, yard: None }
            }
            Ev::Yard { t: t0, dur, a, d, j, y, f } => {
                let (x, v) = f.at(tt - t0);
                // 基地から基地へ走るときは、真ん中で入れ替える（基地どうしは待避線の長さより離れている）
                let y = if y.1.is_none() || (y.0.is_some() && x < 0.5 * f.at(*dur).0) { y.0 } else { y.1 };
                State { s: a + *d as f64 * x, v: *d as f64 * v, dir: *d, at: None, next: *j as i64, yard: y }
            }
            &Ev::Rest { s, d, j, y, .. } => State { s, v: 0.0, dir: d, at: None, next: j as i64, yard: Some(y) },
        }
    }

    /// 車両基地で休んでいるなら、出るまでの秒
    pub fn wakes_in(&self, t: f64) -> Option<f64> {
        let tt = t.rem_euclid(self.period);
        match &self.ev[self.ev.partition_point(|x| x.span().0 <= tt).max(1) - 1] {
            Ev::Rest { t, dur, .. } => Some(t + dur - tt),
            _ => None,
        }
    }

    /// 駅 i の向き d の線路のホームに、次に電車が着くまでの秒と、その電車が出ていく向き（近い順）
    pub fn next_arrivals(&self, i: usize, d: i64, t: f64) -> Vec<(f64, i64)> {
        let tt = t.rem_euclid(self.period);
        let k = self.stops.len() - 1;
        let mut out: Vec<(f64, i64)> = vec![];
        for e in &self.ev {
            if let Ev::Dwell { t: t0, i: ei, d: ed, .. } = *e {
                if ei == i && (i == 0 || i == k || ed == d) {
                    out.push(((t0 - tt).rem_euclid(self.period), ed));
                }
            }
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
}

/// 電車が夜に休む所（X-100）
#[derive(Clone, Copy, Debug)]
pub struct Berth {
    /// 止まる所（編成の真ん中）と、待避線の始まり・終わり（線路の始まりからの長さ m）
    pub s: f64,
    pub span: (f64, f64),
    /// どちらの向きの電車も入れるか（複線では始まり → 終わりの向きだけ）
    pub both: bool,
    /// その場所の日の出の時刻と昼の長さ（秒）
    pub day: (f64, f64),
}

/// 待避線の出入りの速さの上限（m/s）
pub const YARD_V: f64 = 7.0;
/// 1 つの待避線に並ぶ編成の間（m）と、朝に続けて出る間（秒）
pub const BERTH_GAP: f64 = 66.0;
pub const LEAVE_GAP: f64 = 90.0;

/// 1 周の中で休める所：区間（駅を出て次の駅に着くまで）の番号・基地（None はその区間の始めの駅）・1 周の中の時刻
struct Pass {
    leg: usize,
    y: Option<usize>,
    t: f64,
    day: (f64, f64),
}

impl Timeline {
    /// 線路の s m の所を通る時刻（1 周の中）：(時刻, 区間の番号, 向き)
    pub fn passes(&self, s: f64) -> Vec<(f64, usize, i64)> {
        self.ev.iter().enumerate().filter_map(|(k, e)| {
            let Ev::Run { t, i, d, f: Run::Move(q), .. } = e else { return None };
            let x = (s - self.stops[*i]) * *d as f64;
            if x <= 0.0 || x >= q[q.len() - 1].1 {
                return None;
            }
            let n = q.partition_point(|p| p.1 <= x).clamp(1, q.len() - 1);
            let (a, b) = (q[n - 1], q[n]);
            Some((t + a.0 + (b.0 - a.0) * (x - a.1) / (b.1 - a.1).max(1e-9), k / 2, *d))
        }).collect()
    }

    /// 昼だけ走る時刻表（X-100）。self は 1 周の時刻表。日の出に休む所を出て、次に通る休む所が夜になる前に入る。
    /// 休む所は、車両基地 berths。無ければ終点の駅（ends：始まり・終わりの駅の日の出と昼の長さ）。day：1 日の長さ（秒）。
    /// 何日かで元の所へ戻るので、その日数を 1 周とする。k：同じ路線の何番目の編成か（後ろに並び、LEAVE_GAP 秒ずつ遅れて出る）、n：編成の数。
    /// → (時刻表, 時刻表の始まりのワールドの時刻)
    pub fn daily(&self, lim: &Limits, berths: &[Berth], ends: [(f64, f64); 2], day: f64, k: usize, n: usize) -> Option<(Timeline, f64)> {
        let legs = self.ev.len() / 2;
        let mut ps: Vec<Pass> = berths.iter().enumerate().flat_map(|(y, b)| {
            self.passes(b.s).into_iter().filter(|p| b.both || p.2 > 0).map(move |p| Pass { leg: p.1, y: Some(y), t: p.0, day: b.day })
        }).collect();
        if ps.is_empty() {
            ps = [(0, 0), (legs / 2, 1)].iter().map(|&(leg, e)| Pass { leg, y: None, t: self.ev[2 * leg].span().0, day: ends[e] }).collect();
        }
        ps.sort_by(|a, b| a.t.total_cmp(&b.t));
        let np = ps.len();
        let light = |p: &Pass, t: f64| (t - p.day.0).rem_euclid(day) < p.day.1;
        // 休む所 a を日の出に出て、次に休むのは何か所先か
        let next = |a: usize| -> usize {
            let mut last = None;
            for m in 1.. {
                let q = a + m;
                let dt = ps[q % np].t - ps[a].t + (q / np) as f64 * self.period;
                if dt > 0.6 * day || !light(&ps[q % np], ps[a].day.0 + dt + 30.0) {
                    return last.unwrap_or(m);
                }
                last = Some(m);
            }
            unreachable!()
        };
        // 何日かで同じ所へ戻る：その輪を取り出す
        let mut path = vec![0usize];
        let ring = loop {
            let a = *path.last().unwrap();
            let q = (a + next(a)) % np;
            if let Some(i) = path.iter().position(|x| *x == q) {
                break path.split_off(i);
            }
            path.push(q);
        };
        // 待避線のあたりはゆっくり
        let half = 0.5 * CARS as f64 * 20.0 + 8.0;
        let slow: Vec<(f64, f64)> = lim.iter().map(|&(s, v)| (s, if berths.iter().any(|b| s > b.span.0 - half && s < b.span.1 + half) { v.min(YARD_V) } else { v })).collect();
        // 先に入る編成ほど奥（出る側）に止まる
        let at = |y: usize, d: i64| berths[y].s + d as f64 * BERTH_GAP * ((n as f64 - 1.0) / 2.0 - k as f64);
        let leg = |q: usize| match (&self.ev[2 * q], &self.ev[2 * q + 1]) {
            (Ev::Dwell { dur, i, d, .. }, Ev::Run { j, f, .. }) => (*dur, *i, *d, *j, f),
            _ => unreachable!(),
        };
        let start = ps[ring[0]].day.0;
        let mut t = start;
        let mut ev = vec![];
        for &a in &ring {
            let b = a + next(a);
            let (pa, pb) = (&ps[a], &ps[b % np]);
            let (la, lb) = (pa.leg, pb.leg + b / np * legs);
            for x in la..=lb {
                let (dwell, i, d, j, f) = leg(x % legs);
                let (from, into) = (x == la, x == lb);
                if !from {
                    // 基地の無い路線は、終点の駅で日の出を待つ
                    let dur = if into && pb.y.is_none() { (pb.day.0 - t - dwell).rem_euclid(day) + dwell } else { dwell };
                    ev.push(Ev::Dwell { t: t - start, dur, i, d });
                    t += dur;
                    if into && pb.y.is_none() {
                        break;
                    }
                }
                let y = (pa.y.filter(|_| from), pb.y.filter(|_| into));
                if y == (None, None) {
                    ev.push(Ev::Run { t: t - start, dur: f.time(), i, d, j, f: f.clone() });
                    t += f.time();
                    continue;
                }
                let (s0, s1) = (y.0.map_or(self.stops[i], |y| at(y, d)), y.1.map_or(self.stops[j], |y| at(y, d)));
                let f = Run::new(s0, s1, &slow);
                let dur = f.time();
                ev.push(Ev::Yard { t: t - start, dur, a: s0, d, j, y, f });
                t += dur;
                if let Some(y) = y.1 {
                    let dur = (pb.day.0 - t).rem_euclid(day);
                    ev.push(Ev::Rest { t: t - start, dur, s: s1, d, j, y });
                    t += dur;
                }
            }
        }
        Some((Timeline { stops: self.stops.clone(), same: self.same.clone(), ev, period: t - start }, start + k as f64 * LEAVE_GAP))
    }
}

/// 長距離列車（個室・売店・展望デッキつき。X-69）の走る路線の長さ（m）。急カーブの多い軽便鉄道は除く
pub const LONG: f64 = 12000.0;

/// 長さ length m・規格 tier の路線は長距離列車か
pub fn is_long(length: f64, tier: u8) -> bool {
    length >= LONG && tier != super::tier::NARROW.no
}

pub fn trains_for(length: f64) -> i64 {
    1.max((length / TRAIN_EVERY).ceil() as i64)
}
