//! 路線の規格（X-54）：道を探す前に、結ぶ 2 つの所の規模と距離から点数を出し、経路探索の決まり（重み・曲がり・坂）を選ぶ。
//!
//! 点数 = 規模 A × 規模 B ÷ 距離 (km)。規模は人口（工業地帯・鉱山は資源）の目安。

use crate::land::region::potential::{On, OnMix, ON};

/// 規格 1 つ
#[derive(Debug)]
pub struct Tier {
    pub no: u8,
    /// 経路探索の 1 歩（m）と、1 歩で曲がってよい角（度）。いちばん小さい半径 = 1 歩 ÷ 角
    pub step: f64,
    pub turn: f64,
    /// 坂の上限
    pub grade: f64,
    /// 高さをならす前後の点の数
    pub ease: usize,
    /// 直線と曲線の組に直すときに試す半径（m。大きい順）と、必ず守る半径
    pub rmins: &'static [f64],
    pub floor: f64,
    /// 電車の最高の速さ（m/s）
    pub vmax: f64,
    /// 線路の点の間（m）
    pub pitch: f64,
    /// 途中の駅の前後で許す折れ（度）
    pub bend: f64,
    /// 複線か
    pub double: bool,
    /// 長いトンネル・高い橋で山と谷を抜けてよいか（だめなら斜面では地面のそばを通る）
    pub pierce: bool,
    pub w: OnMix,
}

const fn mix(v: &[(On, f64)]) -> OnMix {
    let mut w = [0.0; ON];
    let mut i = 0;
    while i < v.len() {
        w[v[i].0 as usize] = v[i].1;
        i += 1;
    }
    w
}

/// 高速幹線（大都市 ↔ 大都市）：とても大きい半径・ゆるい坂。トンネルと橋は安く、山を突き抜ける
pub static TRUNK: Tier = Tier {
    no: 1, step: 160.0, turn: 15.0, grade: 0.035, ease: 3, rmins: &[600.0, 400.0, 230.0], floor: 160.0, vmax: 33.0, pitch: 14.4, bend: 6.0, double: true, pierce: true,
    w: mix(&[(On::Len, 1.0), (On::Climb, 14.0), (On::Over, 100.0), (On::Earth, 1.0 / 30.0), (On::High, 1.0 / 500.0), (On::Cross, 0.6), (On::Wet, 3.0),
             (On::Tunnel, 1.2), (On::Bridge, 1.2), (On::Cut, 0.3), (On::Turn, 60.0), (On::Border, 400.0), (On::Town, 25.0)]),
};
/// 一般の地方線（町 ↔ 町）：中くらいの半径と坂。トンネルと橋は高く、なるべく迂回する
pub static LOCAL: Tier = Tier {
    no: 2, step: 140.0, turn: 33.0, grade: 0.06, ease: 1, rmins: &[230.0, 192.0], floor: 160.0, vmax: 25.0, pitch: 24.0, bend: 6.0, double: false, pierce: false,
    w: mix(&[(On::Len, 1.0), (On::Climb, 16.0), (On::Over, 150.0), (On::Earth, 1.0 / 14.0), (On::High, 1.0 / 500.0), (On::Cross, 1.0), (On::Wet, 6.0),
             (On::Tunnel, 11.0), (On::Bridge, 7.0), (On::Cut, 1.0), (On::Turn, 25.0), (On::Border, 600.0), (On::Town, 25.0)]),
};
/// 軽便鉄道（秘境・崖の町・鉱山 ↔ 最寄りの駅）：急カーブと急坂を使い、等高線に沿ってうねる。トンネルと橋はほとんど作らない
pub static NARROW: Tier = Tier {
    no: 3, step: 120.0, turn: 76.0, grade: 0.08, ease: 1, rmins: &[120.0, 90.0], floor: 60.0, vmax: 12.0, pitch: 12.0, bend: 10.0, double: false, pierce: false,
    w: mix(&[(On::Len, 1.0), (On::Climb, 3.0), (On::Over, 200.0), (On::Earth, 1.0 / 14.0), (On::High, 0.0), (On::Cross, 1.4), (On::Wet, 12.0),
             (On::Tunnel, 99.0), (On::Bridge, 59.0), (On::Cut, 3.0), (On::Turn, 8.0), (On::Border, 600.0), (On::Town, 25.0)]),
};

/// 幹線・地方線の点数の下限
pub const SCORE: (f64, f64) = (30.0, 1.0);
/// 幹線は、両方ともこれ以上の規模の所だけ（大都市）
pub const BIG: f64 = 20.0;

/// 路線の点数
pub fn score(a: f64, b: f64, dist: f64) -> f64 {
    a * b / (dist / 1000.0).max(0.5)
}

/// 規模 a・b の所を dist m で結ぶ路線の規格
pub fn choose(a: f64, b: f64, dist: f64) -> &'static Tier {
    let s = score(a, b, dist);
    if s >= SCORE.0 && a.min(b) >= BIG {
        &TRUNK
    } else if s >= SCORE.1 {
        &LOCAL
    } else {
        &NARROW
    }
}

pub fn of(no: u8) -> &'static Tier {
    match no {
        1 => &TRUNK,
        3 => &NARROW,
        _ => &LOCAL,
    }
}

/// 所の規模：町の種類と半径から（人口の目安。工業地帯・鉱山は資源）
pub fn size_of(kind: &str, r: f64) -> f64 {
    match kind {
        "tokyo" => 60.0,
        "newyork" => 55.0,
        "industrial" if r > 400.0 => 30.0,
        "industrial" => 6.0,
        "city" => 9.0 * (r / 100.0).clamp(0.6, 2.0),
        "port" => 5.0,
        "border" => 4.0,
        "residential" => 3.0,
        "village" => 2.5,
        "farm" => 1.4,
        "harbor" => 2.5,
        "cliff" => 0.6,
        "mine" => 0.6,
        "hidden" => 0.3,
        _ => 2.0,
    }
}

/// 路線の名前
pub fn line_name(t: &Tier, a: (&str, &str), b: (&str, &str)) -> String {
    let end = match t.no {
        1 => "本線",
        3 if a.1 == "mine" || b.1 == "mine" => "鉱山鉄道",
        3 if a.1 == "hidden" || b.1 == "hidden" => "森林鉄道",
        3 => "軽便線",
        _ => "線",
    };
    format!("{}・{}{end}", a.0, b.0)
}
