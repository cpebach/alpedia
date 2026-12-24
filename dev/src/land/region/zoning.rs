//! 地価・用途・高さ・年代（docs/都市と交通の生成アルゴリズム.md の 6.4）。敷地ごとに、駅・通りの格・芯からの距離で地価を出し、
//! 何を建てるか・どこまで高くできるかを決める。

use super::streets::{self, dist, Lot, Town, Zone, ALLEY, AVENUE, OLD, P2};

/// 敷地の使い方
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Use {
    /// 空き地
    #[default]
    Vacant,
    /// 戸建て・町家
    Home,
    Tower,
    Office,
    Dept,
    /// 1 階が店の集合住宅・小さなビル
    Mixed,
    /// 広い駐車場のある店
    Store,
    Gas,
    Workshop,
    Flat,
    /// 団地
    Slab,
    /// 畑
    Field,
    /// 工場
    Plant,
    /// 寺社・史跡（建て替わらずに残った物）
    Shrine,
    /// 人の住まなくなった建物
    Ruin,
}

impl Use {
    /// 建物の様式（plan::Building::style）
    pub fn style(self) -> &'static str {
        match self {
            Use::Tower => "tower",
            Use::Office => "office",
            Use::Dept => "dept",
            Use::Mixed => "mixed",
            Use::Store => "store",
            Use::Gas => "gas",
            Use::Workshop => "workshop",
            Use::Slab => "slab",
            Use::Shrine => "shrine",
            _ => "apartment",
        }
    }
}

/// 街の種類
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Tokyo,
    NewYork,
    Works,
}

/// 建てられる高さのもと
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub usage: Use,
    /// 高さ（m）
    pub h: f64,
    /// 0：とても古い（れんが・木）・1：古い・2：新しめ・3：新しい
    pub era: u8,
    pub price: f64,
}

/// 地価を決めるもと
pub struct Land {
    pub kind: Kind,
    /// 駅の (場所, 格)
    pub stations: Vec<(P2, f64)>,
    /// 線路の点（24 m おき）
    pub rails: Vec<P2>,
    parks: Vec<P2>,
    depts: usize,
}

/// 通りの格の値打ち
const RANK: [f64; 4] = [0.7, 1.0, 0.45, 0.15];
/// 道幅から決まる高さの傾き（日本型・ニューヨーク型）
pub const SLANT: f64 = 1.5;
pub const SLANT_NY: f64 = 3.0;
/// 足もとを空ける代わりに道幅の決まりを受けない敷地の広さ（m²。総合設計）
pub const PLAZA: f64 = 1800.0;
/// 1 階分の高さ（m）
const FLOOR: f64 = 4.0;
/// 間口に対する高さの上限
pub const SLIM: f64 = 6.0;

/// 通りの幅（歩道も。m）
pub fn width(rank: u8) -> f64 {
    2.0 * (streets::HALF[rank as usize] + streets::WALK[rank as usize])
}

impl Land {
    pub fn new(kind: Kind, t: &Town, stations: &[P2], rails: Vec<P2>) -> Land {
        let mut st: Vec<(P2, f64)> = stations.iter().enumerate().map(|(k, q)| (*q, if k == 0 { 1.0 } else { 0.7 })).collect();
        if st.is_empty() || kind == Kind::NewYork {
            st.extend(t.centers.iter().map(|c| ([c.0, c.1], c.2)));
        }
        Land { kind, stations: st, rails, parks: t.blocks.iter().filter(|b| b.zone == Zone::Park).map(|b| b.poly.center()).collect(), depts: 3 }
    }

    /// いちばん近い駅まで（m）
    pub fn station(&self, p: P2) -> f64 {
        self.stations.iter().map(|s| dist(s.0, p)).fold(f64::INFINITY, f64::min)
    }

    pub fn price(&self, t: &Town, p: P2, rank: u8) -> f64 {
        let sta = self.stations.iter().map(|s| s.1 * (-dist(s.0, p) / 350.0).exp()).fold(0.0, f64::max);
        let rail = self.rails.iter().any(|q| dist(*q, p) < 45.0) && self.station(p) > 200.0;
        let water = (0..8).any(|k| { let a = k as f64 * std::f64::consts::FRAC_PI_4; t.relief.wet([p[0] + 60.0 * a.cos(), p[1] + 60.0 * a.sin()]) });
        let green = self.parks.iter().any(|q| dist(*q, p) < 90.0);
        sta + 0.5 * RANK[rank as usize] + 0.4 * (-p[0].hypot(p[1]) / 500.0).exp() - if rail { 0.4 } else { 0.0 } + if water || green { 0.2 } else { 0.0 }
    }

    /// 前の通りの幅で決まる高さ：幅 × 1.5 ＋ 建物が通りから下がった分
    pub fn limit(&self, t: &Town, l: &Lot, foot: (f64, f64, f64, f64)) -> f64 {
        let k = if self.kind == Kind::NewYork { SLANT_NY } else { SLANT };
        k * (width(t.streets[l.street as usize].rank) + 2.0 * setback(t, l, foot))
    }

    /// 敷地 l（足もと foot）に建てる物。u：乱数 4 つ（0〜1）
    pub fn pick(&mut self, t: &Town, l: &Lot, foot: (f64, f64, f64, f64), u: [f64; 4]) -> Spec {
        let p = [foot.0, foot.1];
        let rank = t.streets[l.street as usize].rank;
        let price = self.price(t, p, rank);
        let (w, d) = (foot.2, foot.3);
        let area = l.poly.area();
        let sta = self.station(p);
        let ny = self.kind == Kind::NewYork;
        let x = ((price - 0.45) / 1.05).clamp(0.0, 1.15);
        // 延べ床 ÷ 敷地
        let far = 1.3 + if ny { 24.0 } else { 21.0 } * x * x * (0.7 + 0.6 * u[0]);
        let lim = self.limit(t, l, foot);
        let bulk = |w: f64, d: f64| far * 0.85 * area / (w * d) * FLOOR;
        let river = || self.rails.iter().any(|q| dist(*q, p) < 120.0) || (0..8).any(|k| { let a = k as f64 * std::f64::consts::FRAC_PI_4; t.relief.wet([p[0] + 90.0 * a.cos(), p[1] + 90.0 * a.sin()]) });
        // 建った年代：地価の高い所ほど建て替わっている。旧道沿いは古い
        let old = u[1] + 0.3 * (price - 0.6) - if rank == OLD { 0.25 } else { 0.0 };
        let era = if old < 0.07 { 0 } else if old < 0.45 { 1 } else if old < 0.82 { 2 } else { 3 };
        let done = |usage: Use, h: f64, era: u8| Spec { usage, h: h.max(6.0), era, price };
        if l.zone == Zone::Center {
            if !ny && self.depts > 0 && rank == AVENUE && w >= 24.0 && d >= 20.0 && sta < 330.0 {
                self.depts -= 1;
                return done(Use::Dept, bulk(w, d).min(38.0).min(lim), era.min(2));
            }
            if (area >= PLAZA && w.min(d) >= 20.0) || (ny && w.min(d) >= 18.0 && u[2] < 0.6) {
                let (a, b) = (w.min(44.0), d.min(44.0));
                let h = bulk(a, b).min(SLIM * 1.2 * a.min(b));
                if h > 60.0 {
                    return done(Use::Tower, h, if ny { era.max(1) } else { era.max(2) });
                }
            }
            let h = bulk(w, d).min(lim).min(SLIM * w);
            return done(if u[2] < 0.75 { Use::Office } else { Use::Mixed }, h, era);
        }
        let h = bulk(w, d).min(lim).min(SLIM * w);
        if self.kind == Kind::Tokyo && rank == AVENUE && sta > 380.0 {
            if u[2] < 0.09 && w >= 14.0 && d >= 12.0 {
                return done(Use::Gas, 7.0, era.max(1));
            }
            if u[2] < 0.42 && w >= 22.0 && d >= 26.0 {
                return done(Use::Store, 8.0, era.max(2));
            }
        }
        if !ny && price < 0.75 && rank != OLD && u[3] < 0.45 && river() {
            return done(Use::Workshop, 8.0, era.min(2));
        }
        if rank == OLD {
            return done(Use::Mixed, h.max(8.0).min(lim), era);
        }
        if price > 0.75 {
            return done(if u[2] < 0.5 { Use::Office } else { Use::Mixed }, h.max(10.0).min(lim), era);
        }
        if area > 1100.0 && w >= 24.0 && u[3] < 0.6 {
            return done(Use::Slab, (12.0 + 8.0 * u[0]).min(lim), era.max(1));
        }
        done(if rank < ALLEY && u[3] < 0.75 { Use::Mixed } else { Use::Flat }, h.max(8.0 + 6.0 * u[0]).min(lim), era)
    }
}

/// 建物の表が、通り（歩道の内側）から下がっている長さ（m）
pub fn setback(t: &Town, l: &Lot, foot: (f64, f64, f64, f64)) -> f64 {
    let s = &t.streets[l.street as usize];
    let (sn, cs) = l.yaw.sin_cos();
    let q = [foot.0 + sn * foot.3 / 2.0, foot.1 + cs * foot.3 / 2.0];
    (streets::line_dist(q, &s.p) - width(s.rank) / 2.0).max(0.0)
}
