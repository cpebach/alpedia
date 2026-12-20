//! 電車の時刻表（元の trains.py。A-25）：路線を各駅に止まりながら終点まで行き、終点で隣の線路に移って折り返す。
//!
//! 位置・次の駅・各駅に次の電車が来るまでの時間は、ワールドの時刻だけで決まる（保存しない）。

use std::collections::HashSet;

pub const VMAX: f64 = 33.0;
pub const ACC: f64 = 0.7;
pub const DWELL_MID: f64 = 20.0;
pub const DWELL_END: f64 = 30.0;
pub const SWITCH: f64 = 12.0;
pub const TRAIN_EVERY: f64 = 9000.0;
pub const CARS: i64 = 3;

/// d m を止まった所から止まった所まで走る走り方
#[derive(Clone, Copy, Debug)]
pub enum Run {
    Move { d: f64, t_acc: f64, t_run: f64, vpk: f64 },
    /// 折り返し：その場で向きを変える
    Turn { d: f64 },
}

impl Run {
    pub fn new(d: f64) -> Run {
        let d_acc = VMAX * VMAX / (2.0 * ACC);
        if d < 2.0 * d_acc {
            let t_acc = (d / ACC).sqrt();
            Run::Move { d, t_acc, t_run: 2.0 * t_acc, vpk: ACC * t_acc }
        } else {
            let t_acc = VMAX / ACC;
            Run::Move { d, t_acc, t_run: 2.0 * t_acc + (d - 2.0 * d_acc) / VMAX, vpk: VMAX }
        }
    }
    pub fn time(&self) -> f64 {
        match self {
            Run::Move { t_run, .. } => *t_run,
            Run::Turn { .. } => 0.0,
        }
    }
    /// tt 秒後の (進んだ m, 速さ)
    pub fn at(&self, tt: f64) -> (f64, f64) {
        match *self {
            Run::Turn { d } => (d.abs(), 0.0),
            Run::Move { d, t_acc, t_run, vpk } => {
                if tt < t_acc {
                    (0.5 * ACC * tt * tt, ACC * tt)
                } else if tt > t_run - t_acc {
                    let r = t_run - tt;
                    (d - 0.5 * ACC * r * r, ACC * r)
                } else {
                    (0.5 * ACC * t_acc * t_acc + vpk * (tt - t_acc), vpk)
                }
            }
        }
    }
}

/// d m を走る時間
pub fn run_time(d: f64) -> f64 {
    Run::new(d).time()
}

#[derive(Clone, Debug)]
pub enum Ev {
    Dwell { t: f64, dur: f64, i: usize, d: i64 },
    Run { t: f64, dur: f64, i: usize, d: i64, j: usize, f: Run },
}

impl Ev {
    fn span(&self) -> (f64, f64) {
        match self {
            Ev::Dwell { t, dur, .. } | Ev::Run { t, dur, .. } => (*t, *dur),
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
    /// 線路の混ぜ具合 0〜1（0：向きの線路）
    pub blend: f64,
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
    pub fn new(stops: Vec<f64>, same: &[usize]) -> Timeline {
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
            let f = if same.contains(&i.min(j)) { Run::Turn { d: stops[j] - stops[i] } } else { Run::new((stops[j] - stops[i]).abs()) };
            let tr = f.time();
            ev.push(Ev::Run { t, dur: tr, i, d, j, f });
            t += tr;
        }
        Timeline { stops, same, ev, period: t }
    }

    pub fn state(&self, t: f64) -> State {
        let tt = t.rem_euclid(self.period);
        let n = self.ev.len();
        let mut e = &self.ev[n - 1];
        for x in &self.ev {
            let (t0, dur) = x.span();
            if t0 <= tt && tt < t0 + dur {
                e = x;
                break;
            }
        }
        match *e {
            Ev::Dwell { t: t0, dur, i, d } => {
                let k = self.stops.len() - 1;
                let mut blend = 0.0;
                if i == 0 || i == k {
                    let a = (tt - t0 - (dur - SWITCH) / 2.0) / SWITCH;
                    blend = 1.0 - a.clamp(0.0, 1.0);
                }
                State { s: self.stops[i], v: 0.0, dir: d, at: Some(i), next: i as i64 + d, blend }
            }
            Ev::Run { t: t0, i, d, j, f, .. } => {
                let (x, v) = f.at(tt - t0);
                State { s: self.stops[i] + d as f64 * x, v: d as f64 * v, dir: d, at: None, next: j as i64, blend: 0.0 }
            }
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

pub fn trains_for(length: f64) -> i64 {
    1.max((length / TRAIN_EVERY).ceil() as i64)
}
