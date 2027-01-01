//! ストーリー vol.3 の舞台：ガイアの屋敷・工房・査問室・議場（建物と景色の箱）、高軌道の艦とロボット。
//!
//! - ガイアの地図の座標 (x, z) [m]。建物の中の場所は「建物の座標」（床の真ん中が原点の [`Deck`]。+Z が奥、y は床の上から）で決める。
//! - 外してよい留め具・爆薬だけが赤い。同じ物のほかの所に赤は使わない（vol.2 と同じ）。

use std::f64::consts::PI;

use crate::core::buildkit::{anchored, anchored_inside, Kit, LightOpt, Side, Vox};
use crate::core::construct::Cell;
use crate::core::paint::mats;
use crate::core::scenery::{BoxOpt, Map, Scenery, CYAN, DARK, GREEN, METAL, OFF, REDL, WARM};
use crate::mods::story::sites::{dev, vx};
use crate::mods::story::space::{self, Deck};
use crate::mods::story::{buildings, sites};
use crate::util::rng::Rng;
use crate::util::v3::{self, V3};

const BAT: f64 = 1.0e9;
/// 建物の土台の高さ（惑星の丸みで床が地面に埋まらないように上げる）
pub const LIFT: f64 = 0.6;

// ---------------------------------------------------------------------------
// 場所
// ---------------------------------------------------------------------------
/// 建物：（役, 名前, 地図の x, z, 床の上の面の高さ（土台から））
pub const BUILDINGS: [(&str, &str, f64, f64, f64); 4] = [("mansion", "ヤマシナ邸", -70.0, 0.0, 0.5), ("garage", "ダバイの工房", 95.0, 70.0, 0.5),
    ("annex", "査問室", 58.0, 150.0, 0.5), ("capitol", "連邦議事堂", 0.0, 150.0, 1.0)];
pub const BIKE: (f64, f64, f64) = (-52.0, -16.0, 125.0);
pub const RELAY: (f64, f64) = (-97.0, -4.0);
/// 逃げ道の光る輪
pub const GATES: [(f64, f64); 5] = [(-26.0, -34.0), (8.0, -44.0), (44.0, -36.0), (72.0, -10.0), (90.0, 26.0)];
pub const GATE_H: f64 = 3.2;
pub const GATE_R: f64 = 5.0;
/// 爆薬（工房の座標）
pub const BOMBS: [(f64, f64); 5] = [(-10.3, 8.5), (10.3, 9.5), (-10.0, -6.5), (5.0, -8.5), (-3.5, 9.8)];

/// 建物の座標系（原点は床の真ん中）
pub fn inside(m: &Map, role: &str) -> Deck {
    let (x, z, h) = BUILDINGS.iter().find(|b| b.0 == role).map_or((0.0, 0.0, 0.0), |b| (b.2, b.3, b.4));
    let r = m.frame_matrix(x, z, 0.0);
    let (p, _) = m.ground(x, z, LIFT);
    Deck { c: p, r, top: v3::madd(p, [r[0][1], r[1][1], r[2][1]], h) }
}

/// 章の主役（プレイヤーの姿）
pub fn hero(cid: &str) -> &'static str {
    match cid {
        "workshop" => "dabai",
        "hearing" | "mask" | "fleet" => "kensu",
        "guard" | "nocturne" => "donachi",
        _ => "siyama",
    }
}

/// 章の始めに立つ所
pub enum Spot {
    /// 建物の中（建物, x, z, 向く先）
    In(&'static str, f64, f64, (f64, f64)),
    /// アマツの甲板
    Deck(f64, f64, (f64, f64)),
    /// アルテミスの艦橋の上
    Helm,
    /// ロボットに乗ったまま
    Robot,
}

pub fn spot(cid: &str) -> Spot {
    match cid {
        "soiree" => Spot::In("mansion", 0.0, -5.5, (-5.0, 3.0)),
        "flight" => Spot::In("mansion", 9.5, -11.0, (18.0, -16.0)),
        "workshop" => Spot::In("garage", 0.0, -5.0, (0.0, 2.0)),
        "hearing" => Spot::In("annex", -4.0, -5.5, (-2.0, 0.0)),
        "lobby" => Spot::In("capitol", 0.0, -8.0, (0.0, 8.0)),
        "house" => Spot::In("mansion", 0.0, -6.5, (0.0, 6.0)),
        "mask" | "fleet" => Spot::Helm,
        "guard" => Spot::Deck(2.0, -32.0, (8.0, 10.0)),
        "nocturne" => Spot::Robot,
        _ => Spot::In("capitol", 0.0, -6.0, (0.0, 8.0)),
    }
}

/// 人物の立ち位置（建物, 人, x, z, 向く先, ポーズ）
pub type Stand = (&'static str, &'static str, f64, f64, (f64, f64), Option<&'static str>);

pub fn stands(cid: &str) -> Vec<Stand> {
    match cid {
        "soiree" => vec![("mansion", "donachi", -5.2, 2.2, (0.0, -5.0), None)],
        "workshop" => vec![("garage", "siyama", 4.5, -6.5, (0.0, -5.0), Some("think")), ("garage", "donachi", -7.0, -9.5, (-7.0, -20.0), Some("crossed"))],
        "hearing" => vec![("annex", "siyama", -2.0, -3.6, (-4.0, -5.5), Some("think")), ("annex", "dabai", 4.6, -2.0, (0.0, -1.0), None)],
        "lobby" => vec![("capitol", "kensu", 5.5, -6.5, (0.0, -8.0), Some("crossed")), ("capitol", "dabai", -5.0, -7.0, (0.0, -8.0), Some("think"))],
        "house" => vec![("mansion", "donachi", 3.5, -10.5, (0.0, -6.0), None), ("mansion", "dabai", -5.0, -11.0, (-20.0, -4.0), Some("think"))],
        "testimony" | "end" => vec![("capitol", "kensu", -3.2, -2.0, (0.0, -6.0), Some("crossed")), ("capitol", "dabai", 0.0, -1.2, (0.0, -6.0), Some("think")),
                            ("capitol", "donachi", 3.2, -2.0, (0.0, -6.0), None), ("capitol", "sirotsu", 6.8, -4.2, (0.0, -6.0), Some("salute"))],
        _ => vec![],
    }
}

/// 高軌道の戦場（アマツの後ろ。上は惑星と反対）
pub fn arena(d: &Deck, center: V3) -> Deck {
    let p = d.point(0.0, -520.0, 40.0);
    let up = v3::unit(v3::sub(p, center));
    let f0 = d.col(2);
    let f = v3::unit(v3::madd(f0, up, -v3::dot(f0, up)));
    Deck { c: p, r: crate::core::scenery::cols([v3::cross(up, f), up, f]), top: p }
}
/// ノクターンの背（第9章の戦場。原点は背の真ん中、+Z が艦首＝アルテミスのいる方）
pub fn back_of(a: &Deck) -> Deck {
    let p = a.point(NOCTURNE_AT[0], NOCTURNE_AT[2], NOCTURNE_AT[1]);
    Deck { c: p, r: a.frame(180.0), top: p }
}

pub const NOCTURNE_AT: V3 = [0.0, -26.0, 235.0];
pub const ARTEMIS_AT: V3 = [0.0, 0.0, -120.0];
/// 艦首砲の口（戦場の座標）
pub const MUZZLE: V3 = [0.0, -46.0, 117.0];
pub const SHIELDS: [V3; 4] = [[-58.0, 16.0, 128.0], [58.0, 16.0, 128.0], [-58.0, -62.0, 132.0], [58.0, -62.0, 132.0]];
/// 背の砲台・冷却柱・出口の輪（背の座標）
pub const GUNS: [V3; 6] = [[-17.0, 0.0, -62.0], [17.0, 0.0, -50.0], [-24.0, 0.0, -16.0], [24.0, 0.0, -2.0], [-17.0, 0.0, 36.0], [17.0, 0.0, 50.0]];
pub const CORES: [V3; 4] = [[0.0, 3.5, -34.0], [0.0, 3.5, -4.0], [0.0, 3.5, 26.0], [0.0, 3.5, 56.0]];
pub const EXIT: V3 = [0.0, 20.0, 104.0];
pub const EXIT_R: f64 = 10.0;
/// アマツの甲板（x, z）：ロボット・使節船
pub const HERON_AT: (f64, f64) = (-5.0, -22.0);
pub const ENVOY_AT: (f64, f64) = (11.0, 12.0);

// ---------------------------------------------------------------------------
// 景色の箱
// ---------------------------------------------------------------------------
fn c(color: V3) -> BoxOpt {
    BoxOpt { color: Some(color), ..Default::default() }
}
fn lit(g: V3, tag: Option<&str>) -> BoxOpt {
    BoxOpt { color: Some(OFF), glow: Some(g), collide: false, tag: tag.map(String::from), ..Default::default() }
}
fn tagged(color: V3, t: &str) -> BoxOpt {
    BoxOpt { tag: Some(t.into()), ..c(color) }
}

/// 建物の中の箱：底の真ん中 (x, z)・床からの高さ y0・大きさ w×h×d
#[allow(clippy::too_many_arguments)]
fn bx(s: &mut Scenery, f: &Deck, x: f64, z: f64, y0: f64, w: f64, h: f64, d: f64, yaw: f64, o: &BoxOpt) {
    s.raw(f.point(x, z, y0 + h / 2.0), &f.frame(yaw), [w / 2.0, h / 2.0, d / 2.0], o);
}
/// 触れる端末：台と光る画面
fn terminal(s: &mut Scenery, f: &Deck, tag: &str, x: f64, z: f64, yaw: f64, g: V3) {
    bx(s, f, x, z, 0.0, 0.9, 1.0, 0.6, yaw, &tagged(DARK, tag));
    bx(s, f, x, z, 1.05, 0.8, 0.55, 0.1, yaw, &lit(g, Some(tag)));
    s.point_raw(tag, f.point(x, z, 1.2));
}
/// 入口の階段（床の高さから地面へ、-Z の方に下りる）
fn steps(s: &mut Scenery, f: &Deck, z: f64, w: f64, floor: f64) {
    let n = ((floor + LIFT + 0.3) / 0.22).ceil() as i64;
    for k in 0..n {
        let top = -0.22 * (k + 1) as f64;
        bx(s, f, 0.0, z - 0.25 - 0.45 * k as f64, top - 1.2, w, 1.2, 0.45, 0.0, &c([0.66, 0.65, 0.62]));
    }
}

/// 舗装：建物の下と、逃げ道（舗装の上には草木が生えないので、部屋の中や輪の前に木が立たない）
pub fn pave(m: &Map) {
    let put = |key: &str, pts: &[(f64, f64)], half: f64, edge: f64, rgb: V3| {
        // 折れ線を 6 m ごとに分けて、地表に沿わせる
        let mut d = vec![];
        for p in pts.windows(2) {
            let n = ((p[1].0 - p[0].0).hypot(p[1].1 - p[0].1) / 6.0).ceil().max(1.0) as usize;
            d.extend((0..n).map(|i| i as f64 / n as f64).map(|t| m.dir(p[0].0 + (p[1].0 - p[0].0) * t, p[0].1 + (p[1].1 - p[0].1) * t)));
        }
        if let Some(e) = pts.last() {
            d.push(m.dir(e.0, e.1));
        }
        let _ = m.shape.set_pave_strip(&format!("story3:{key}"), &d, half, edge, rgb);
    };
    for (role, _, x, z, _) in BUILDINGS {
        let (vox, size) = building(role);
        let far = |k: usize| vox.iter().map(|v| (v.0[k] as f64).abs() + 1.0).fold(0.0, f64::max) * size;
        let (hx, hz) = (far(0) + 2.5, far(2) + 1.0);
        put(role, &[(x, z - hz), (x, z + hz)], hx, 1.5, [0.52, 0.51, 0.48]);
    }
    let mut road = vec![(BIKE.0, BIKE.1)];
    road.extend(GATES);
    road.push((95.0, 52.0));
    put("road", &road, 4.5, 1.5, [0.2, 0.2, 0.22]);
}

/// ガイアの景色
pub fn build_gaia(m: &Map) -> Result<Scenery, String> {
    let mut s = Scenery::new("story3", Some(m.clone()));
    let mut rng = Rng::new(303);
    // --- 屋敷
    let f = inside(m, "mansion");
    steps(&mut s, &f, -8.25, 5.0, 0.5);
    bx(&mut s, &f, 0.0, 0.0, 0.01, 3.0, 0.02, 15.0, 0.0, &BoxOpt { collide: false, ..c([0.42, 0.08, 0.1]) }); // 赤いじゅうたん
    for (k, (x, z, g)) in [(4.5, -2.5, [1.0, 0.82, 0.45]), (8.5, 0.0, [0.5, 0.7, 1.0]), (4.5, 2.0, [1.0, 0.5, 0.3])].iter().enumerate() {
        terminal(&mut s, &f, &format!("guest{}", k + 1), *x, *z, 180.0, *g);
    }
    // 本棚の仕掛け（背の擦れた本）と、隠し棚の名簿
    bx(&mut s, &f, 4.0, 6.9, 0.0, 0.7, 1.15, 0.4, 0.0, &tagged([0.3, 0.2, 0.12], "shelf"));
    bx(&mut s, &f, 4.0, 6.75, 1.17, 0.12, 0.34, 0.26, 0.0, &lit([1.0, 0.75, 0.35], Some("shelf")));
    s.point_raw("shelf", f.point(4.0, 6.7, 1.3));
    bx(&mut s, &f, 8.6, 6.7, 0.0, 1.1, 0.95, 0.6, 0.0, &tagged([0.3, 0.2, 0.12], "ledger"));
    bx(&mut s, &f, 8.6, 6.6, 0.97, 0.45, 0.04, 0.32, 8.0, &lit([0.95, 0.92, 0.8], Some("ledger")));
    s.point_raw("ledger", f.point(8.6, 6.6, 1.2));
    // 当主の椅子（こちらに背を向けている）と、時計台
    bx(&mut s, &f, 0.0, 6.4, 0.0, 1.3, 0.55, 1.1, 0.0, &tagged([0.2, 0.06, 0.07], "father"));
    bx(&mut s, &f, 0.0, 5.85, 0.0, 1.4, 1.9, 0.18, 0.0, &tagged([0.26, 0.07, 0.08], "father"));
    bx(&mut s, &f, 0.0, 5.72, 1.35, 0.5, 0.4, 0.05, 0.0, &lit([0.85, 0.65, 0.25], Some("father")));
    s.point_raw("father", f.point(0.0, 5.7, 1.5));
    bx(&mut s, &f, -10.6, -3.0, 0.0, 0.8, 2.6, 0.8, 0.0, &tagged([0.22, 0.13, 0.08], "clock"));
    bx(&mut s, &f, -10.16, -3.0, 1.7, 0.06, 0.6, 0.6, 0.0, &lit([0.95, 0.9, 0.7], Some("clock")));
    s.point_raw("clock", f.point(-10.1, -3.0, 1.7));
    // --- 逃げ道の輪
    for (k, (x, z)) in GATES.iter().enumerate() {
        let next = GATES.get(k + 1).copied().unwrap_or((95.0, 58.0));
        let yaw = -((next.0 - x).atan2(next.1 - z)).to_degrees();
        let (p, _) = m.ground(*x, *z, GATE_H);
        let g = Deck { c: p, r: m.frame_matrix(*x, *z, 0.0), top: p };
        ring(&mut s, &g, [0.0; 3], yaw, GATE_R, 0.28, if k % 2 == 0 { CYAN } else { WARM });
        s.point_raw(&format!("gate{k}"), p);
    }
    // --- 工房：発注書の机と、ポッドの調べる所
    let f = inside(m, "garage");
    steps(&mut s, &f, -11.75, 16.0, 0.5);
    for (k, (x, z)) in [(-2.3, 1.0), (2.3, 1.6), (0.3, 4.6)].iter().enumerate() {
        let t = format!("part{}", k + 1);
        bx(&mut s, &f, *x, *z, 0.0, 0.5, 0.7, 0.5, 20.0 * k as f64, &tagged(METAL, &t));
        bx(&mut s, &f, *x, *z, 0.72, 0.36, 0.36, 0.36, 45.0, &lit([0.3, 0.7, 1.0], Some(&t)));
        s.point_raw(&t, f.point(*x, *z, 1.0));
    }
    bx(&mut s, &f, 8.5, 4.5, 0.0, 1.8, 0.9, 0.8, 90.0, &tagged([0.34, 0.24, 0.16], "order"));
    bx(&mut s, &f, 8.4, 4.5, 0.92, 0.3, 0.03, 0.42, 90.0, &lit([0.95, 0.9, 0.75], Some("order")));
    s.point_raw("order", f.point(8.4, 4.5, 1.1));
    // --- 査問室：高い机の上の三つの椅子と、小さい証言台
    let f = inside(m, "annex");
    steps(&mut s, &f, -8.25, 3.0, 0.5);
    bx(&mut s, &f, 0.0, 5.6, 0.0, 11.0, 2.2, 1.4, 0.0, &c([0.16, 0.18, 0.3]));
    for x in [-3.6, 0.0, 3.6] {
        bx(&mut s, &f, x, 6.9, 0.0, 1.5, 4.6, 0.3, 0.0, &c([0.24, 0.26, 0.42]));
        bx(&mut s, &f, x, 5.2, 2.22, 0.9, 0.6, 0.1, 0.0, &lit([0.75, 0.85, 1.0], None));
    }
    terminal(&mut s, &f, "stand", 0.0, -0.4, 0.0, [1.0, 0.9, 0.7]);
    bx(&mut s, &f, 3.0, -0.6, 0.0, 1.0, 0.7, 0.7, 15.0, &tagged([0.5, 0.28, 0.16], "box"));
    bx(&mut s, &f, 3.0, -0.97, 0.3, 0.2, 0.2, 0.06, 15.0, &lit(GREEN, Some("box")));
    s.point_raw("box", f.point(3.0, -0.6, 1.0));
    // --- 議場：演壇・議長の高い席・投票台・半円に並ぶ議席
    let f = inside(m, "capitol");
    steps(&mut s, &f, -15.9, 7.0, 1.0);
    bx(&mut s, &f, 0.0, 11.0, 0.0, 7.0, 2.4, 2.0, 0.0, &c([0.2, 0.24, 0.42]));
    bx(&mut s, &f, 0.0, 12.6, 0.0, 2.2, 5.4, 0.4, 0.0, &c([0.3, 0.34, 0.55]));
    bx(&mut s, &f, 0.0, 9.95, 1.2, 2.0, 0.8, 0.06, 0.0, &lit([0.9, 0.78, 0.4], None));
    terminal(&mut s, &f, "podium", 0.0, 6.0, 0.0, [1.0, 0.92, 0.75]);
    bx(&mut s, &f, 0.0, 7.0, 0.0, 3.0, 0.02, 3.0, 0.0, &c([0.3, 0.12, 0.14]));
    bx(&mut s, &f, -4.6, 6.4, 0.0, 1.0, 1.1, 0.8, 0.0, &tagged([0.85, 0.85, 0.82], "vote"));
    bx(&mut s, &f, -4.6, 5.98, 0.6, 0.6, 0.12, 0.05, 0.0, &lit([0.4, 1.0, 0.6], Some("vote")));
    s.point_raw("vote", f.point(-4.6, 6.2, 1.3));
    for (tag, x, z, g) in [("tani", -7.5, 1.0, [1.0, 0.6, 0.3]), ("hama", 0.0, 2.4, [0.4, 0.75, 1.0]), ("ishi", 7.5, 1.0, [1.0, 0.35, 0.3])] {
        terminal(&mut s, &f, tag, x, z, 0.0, g);
    }
    for (row, r) in [9.2, 11.4, 13.2].iter().enumerate() {
        for k in 0..13 {
            let a = (-78.0 + 13.0 * k as f64).to_radians();
            if a.abs() < 0.3 {
                continue; // 真ん中の通路
            }
            let (x, z) = (a.sin() * r, 1.0 - a.cos() * r);
            bx(&mut s, &f, x, z, 0.0, 1.5, 0.75 + 0.35 * row as f64, 0.5, a.to_degrees(), &c([0.36, 0.25, 0.17]));
            bx(&mut s, &f, x, z, 0.76 + 0.35 * row as f64, 0.35, 0.22, 0.05, a.to_degrees(), &lit(if (k + row) % 3 == 0 { WARM } else { [0.5, 0.65, 0.9] }, None));
        }
    }
    // --- 金融首都の遠い街並み（窓の明かり）
    for k in 0..64 {
        let a = 2.0 * PI * k as f64 / 64.0 + rng.uniform(-0.04, 0.04);
        let r = rng.uniform(215.0, 300.0);
        let (x, z) = (a.cos() * r, 50.0 + a.sin() * r);
        let (w, h) = (rng.uniform(9.0, 20.0), rng.uniform(18.0, 105.0));
        let tone = rng.uniform(0.30, 0.52);
        let yaw = rng.uniform(0.0, 45.0);
        s.add_box(x, z, w, h, w * rng.uniform(0.7, 1.3), &BoxOpt { yaw, ..c([tone, tone * 1.02, tone * 1.12]) })?;
        if h > 45.0 {
            s.add_box(x, z, w * 0.55, h * 0.22, w * 0.55, &BoxOpt { yaw, y0: h, ..c([tone * 0.85, tone * 0.88, tone]) })?;
        }
        for j in 1..(h / 14.0) as i64 {
            s.add_box(x, z, w + 0.5, 0.7, w * 0.72, &BoxOpt { yaw, y0: j as f64 * 14.0, collide: false, ..lit(if (k + j) % 3 == 0 { [0.6, 0.8, 1.0] } else { WARM }, None) })?;
        }
    }
    // --- 議事堂前の並木と、逃げ道の脇の標識
    for k in 0..7 {
        for sx in [-1.0, 1.0] {
            let z = 122.0 - 11.0 * k as f64;
            s.add_box(sx * 9.0, z, 0.35, 2.6, 0.35, &c([0.36, 0.26, 0.18]))?;
            s.add_box(sx * 9.0, z, 2.4, 2.8, 2.4, &BoxOpt { y0: 2.3, yaw: 20.0 * k as f64, ..c([0.22, 0.42, 0.26]) })?;
        }
    }
    s.finish();
    Ok(s)
}

/// 光る輪（戦場・建物の座標の p を中心に、yaw の方へくぐる）
fn ring(s: &mut Scenery, f: &Deck, p: V3, yaw: f64, r: f64, t: f64, g: V3) {
    let rm = f.frame(yaw);
    let o = f.point(p[0], p[2], p[1]);
    let n = 24;
    for k in 0..n {
        let a = 2.0 * PI * k as f64 / n as f64;
        let e = v3::mv(&rm, [a.cos(), a.sin(), 0.0]);
        let u = v3::mv(&rm, [-a.sin(), a.cos(), 0.0]);
        let fw = v3::mv(&rm, [0.0, 0.0, 1.0]);
        s.raw(v3::madd(o, e, r), &crate::core::scenery::cols([e, u, fw]), [t, PI * r / n as f64 * 1.05, t], &lit(g, None));
    }
}

/// 高軌道の景色：ノクターンの艦首の先の輪、アマツの甲板の使節船の印
pub fn build_space(a: &Deck, deck: &Deck) -> Scenery {
    let mut s = Scenery::new("story3", None);
    let b = back_of(a);
    ring(&mut s, &b, EXIT, 0.0, EXIT_R, 0.7, CYAN);
    s.point_raw("exit", b.point(EXIT[0], EXIT[2], EXIT[1]));
    for k in 0..12 {
        let t = 2.0 * PI * k as f64 / 12.0;
        bx(&mut s, deck, ENVOY_AT.0 + t.cos() * 7.0, ENVOY_AT.1 + t.sin() * 7.0, 0.02, 1.2, 0.04, 0.4, -t.to_degrees(), &lit(GREEN, None));
    }
    s.finish();
    s
}

// ---------------------------------------------------------------------------
// 建物
// ---------------------------------------------------------------------------
fn lamp(color: V3) -> LightOpt {
    LightOpt { color: Some(color), ..Default::default() }
}

pub fn building(role: &str) -> (Vec<Vox>, f64) {
    match role {
        "mansion" => (mansion(), 0.5),
        "garage" => (garage(), 0.5),
        "annex" => (annex(), 0.5),
        _ => (capitol(), 1.0),
    }
}

/// ヤマシナ邸の広間（24 × 16 m、高さ 7 m）：黒いピアノ・本棚・シャンデリア
pub fn mansion() -> Vec<Vox> {
    let mut k = Kit::new();
    k.shell(-24.0, 0.0, -16.0, 24.0, 14.0, 16.0, mats::ALU_CREAM, Side::Mat(mats::WOOD_DARK.into()), Side::Mat(mats::ALU_NAVY.into()));
    k.paint(mats::WOOD_DARK, -24.0, 1.0, -16.0, 24.0, 2.0, 16.0, Some(mats::ALU_CREAM)); // 腰板
    k.door(-2.0, 1.0, -16.0, 2.0, 6.0, -16.0);
    for x in [-20.0, -13.0, 8.0, 15.0] {
        k.windows(x, 4.0, -16.0, x + 4.0, 10.0, -16.0, None);
    }
    for z in [-11.0, -2.0, 7.0] {
        k.windows(-24.0, 4.0, z, -24.0, 10.0, z + 4.0, None);
        k.windows(24.0, 4.0, z, 24.0, 10.0, z + 4.0, None);
    }
    for (x, z) in [(-25.0, -17.0), (-12.0, -17.0), (-5.0, -17.0), (5.0, -17.0), (12.0, -17.0), (25.0, -17.0)] {
        k.fill(x, 0.0, z, x, 15.0, z, mats::ALU_WHITE); // 正面の柱
    }
    k.fill(-26.0, 15.0, -18.0, 26.0, 15.0, 17.0, mats::ALU_NAVY);
    k.fill(-26.0, 15.0, -18.0, 26.0, 15.0, -18.0, mats::ALU_GOLD);
    // ピアノ（屋根を開けたグランドピアノ）
    k.fill(-17.0, 2.0, 4.0, -12.0, 2.0, 11.0, mats::ALU_BLACK);
    k.fill(-17.0, 2.0, 3.0, -12.0, 2.0, 3.0, mats::ALU_WHITE);
    for (x, z) in [(-17.0, 4.0), (-12.0, 4.0), (-15.0, 11.0)] {
        k.fill(x, 1.0, z, x, 1.0, z, mats::ALU_BLACK);
    }
    k.fill(-17.0, 3.0, 4.0, -17.0, 5.0, 11.0, mats::ALU_BLACK);
    k.fill(-15.0, 1.0, 1.0, -14.0, 1.0, 1.0, mats::ALU_BLACK); // 椅子
    // 本棚（奥の壁）
    for x0 in [5i64, 11] {
        let _ = k.shelf(x0, 1, 15, "-z", 5, 9, mats::WOOD_DARK, Some(&[mats::CLOTH_RED, mats::CLOTH_BLUE, mats::ALU_GOLD, mats::WOOD_DARK]));
    }
    // シャンデリアと壁の灯り
    for x in [-14, 0, 14] {
        k.fill(x as f64, 12.0, 0.0, x as f64, 13.0, 0.0, mats::ALU_GOLD);
        k.fill(x as f64 - 1.0, 11.0, 0.0, x as f64 + 1.0, 11.0, 0.0, mats::ALU_GOLD);
        for dx in [-2, 2] {
            k.light(x + dx, 11, 0, &lamp([1.0, 0.82, 0.5]));
        }
        k.light(x, 11, 1, &lamp([1.0, 0.82, 0.5]));
    }
    k.battery(23, 1, 15, BAT);
    anchored(&k.voxels(), 4)
}

/// ダバイの工房（24 × 24 m。前は開いている）
pub fn garage() -> Vec<Vox> {
    let mut k = Kit::new();
    k.shell(-23.0, 0.0, -23.0, 23.0, 12.0, 23.0, "steel", Side::Mat("concrete".into()), Side::Mat(mats::ALU_TEAL.into()));
    k.clear(-20.0, 1.0, -23.0, 20.0, 10.0, -23.0);
    for z in [-14.0, 0.0, 12.0] {
        k.windows(-23.0, 6.0, z, -23.0, 9.0, z + 5.0, None);
        k.windows(23.0, 6.0, z, 23.0, 9.0, z + 5.0, None);
    }
    k.paint(mats::ALU_YELLOW, -23.0, 11.0, -23.0, 23.0, 11.0, -23.0, None);
    for x0 in [-20i64, -13, 2, 9, 16] {
        let _ = k.shelf(x0, 1, 22, "-z", 5, 6, "wood", Some(&["steel", mats::ALU_BLUE, mats::ALU_YELLOW, "rubber"]));
    }
    let _ = k.desk(-20, 1, 6, "+x", "steel", 5);
    k.crates(-19, 1, -18, 5, "wood");
    k.crates(14, 1, -8, 4, "wood");
    // 天井のつり下げクレーン
    k.fill(-22.0, 11.0, 4.0, 22.0, 11.0, 4.0, mats::ALU_YELLOW);
    k.fill(0.0, 9.0, 4.0, 0.0, 10.0, 4.0, "steel");
    for x in [-14, 0, 14] {
        for z in [-10, 12] {
            k.light(x, 11, z, &lamp([0.9, 0.95, 1.0]));
        }
    }
    k.battery(22, 1, 20, BAT);
    anchored(&k.voxels(), 4)
}

/// 査問室（16 × 16 m。窓は高い所にだけある）
pub fn annex() -> Vec<Vox> {
    let mut k = Kit::new();
    k.shell(-16.0, 0.0, -16.0, 16.0, 15.0, 16.0, mats::ALU_WHITE, Side::Mat(mats::ALU_DARK.into()), Side::Mat(mats::ALU_NAVY.into()));
    k.paint(mats::ALU_NAVY, -16.0, 1.0, -16.0, 16.0, 5.0, 16.0, Some(mats::ALU_WHITE));
    k.door(-1.0, 1.0, -16.0, 1.0, 5.0, -16.0);
    for x in [-12.0, -4.0, 4.0, 12.0] {
        k.windows(x, 11.0, 16.0, x, 13.0, 16.0, None);
    }
    for (x, z) in [(-10, -8), (10, -8), (0, 0), (-10, 8), (10, 8)] {
        k.light(x, 14, z, &lamp([0.85, 0.92, 1.0]));
    }
    k.battery(15, 1, 15, BAT);
    anchored(&k.voxels(), 4)
}

/// 連邦議事堂（直径 32 m の丸い議場とドーム。1 m のブロック）
pub fn capitol() -> Vec<Vox> {
    let mut k = Kit::new();
    k.cylinder(0.0, 0.0, 0.0, 16.0, 1, mats::ALU_CREAM, false);
    k.cylinder(0.0, 1.0, 0.0, 16.0, 9, mats::ALU_WHITE, true);
    for q in 0..16 {
        // 縦長の窓
        let a = 2.0 * PI * (q as f64 + 0.5) / 16.0;
        let (x, z) = ((a.sin() * 15.6).round(), (a.cos() * 15.6).round());
        for y in 3..8 {
            if k.get(x as i64, y, z as i64).is_some() {
                k.put(x as i64, y, z as i64, "glass", None);
            }
        }
    }
    k.dome(0.0, 10.0, 0.0, 16.0, mats::ALU_NAVY, 1.2);
    k.clear(-2.0, 1.0, -17.0, 2.0, 5.0, -14.0);
    for x in [-8.0, -5.0, 5.0, 8.0] {
        k.fill(x, 0.0, -17.0, x, 10.0, -17.0, mats::ALU_WHITE);
    }
    k.fill(-9.0, 11.0, -18.0, 9.0, 11.0, -16.0, mats::ALU_WHITE);
    k.fill(-6.0, 12.0, -18.0, 6.0, 12.0, -17.0, mats::ALU_WHITE);
    k.fill(-3.0, 13.0, -18.0, 3.0, 13.0, -17.0, mats::ALU_GOLD);
    for q in 0..10 {
        let a = 2.0 * PI * q as f64 / 10.0;
        let (x, z) = ((a.sin() * 13.0).round() as i64, (a.cos() * 13.0).round() as i64);
        if k.get(x, 9, z).is_none() {
            // 壁から出た腕の先の灯り
            k.fill(x as f64, 9.0, z as f64, (a.sin() * 15.0).round(), 9.0, (a.cos() * 15.0).round(), mats::ALU_GOLD);
            k.light(x, 8, z, &lamp([1.0, 0.9, 0.7]));
        }
    }
    k.battery(0, 1, 15, BAT);
    anchored(&k.voxels(), 3)
}

// --- 第2章：ポッドの残骸と爆薬 -------------------------------------------------
pub fn pod() -> Vec<Vox> {
    // 割れた外板：ところどころ抜けている
    sites::pod_voxels().into_iter().filter(|v| (v.0[0] * 5 + v.0[1] * 3 + v.0[2] * 7).rem_euclid(9) != 2)
        .map(|(c, m, _)| vx(c, if m.contains("d92e26") { mats::ALU_ORANGE } else { &m }, None)).collect()
}
pub const BOMB: Cell = [0, 1, 0];
pub fn bomb() -> Vec<Vox> {
    anchored(&[vx([0, 0, 0], mats::ALU_BLACK, None), vx(BOMB, mats::ALU_RED, None)], 1)
}

// --- 第7章：庭の中継塔 ---------------------------------------------------------
pub const RELAY_CLAMPS: [Cell; 6] = [[-1, 3, -1], [1, 3, -1], [-1, 3, 1], [1, 3, 1], [-1, 3, 0], [1, 3, 0]];
/// 台（アンカーで固定）と塔。つながりは赤い留め具だけ
pub fn relay() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(-3.0, 0.0, -3.0, 3.0, 0.0, 3.0, "concrete");
    k.fill(-1.0, 1.0, -1.0, 1.0, 2.0, 1.0, mats::ALU_DARK);
    k.fill(-1.0, 4.0, -1.0, 1.0, 5.0, 1.0, mats::ALU_BLACK);
    for y in 6..20 {
        k.fill(0.0, y as f64, 0.0, 0.0, y as f64, 0.0, if y % 4 == 0 { mats::ALU_GOLD } else { "steel" });
    }
    for y in [12.0, 16.0, 19.0] {
        k.fill(-2.0, y, 0.0, 2.0, y, 0.0, mats::ALU_BLACK);
        k.fill(0.0, y, -2.0, 0.0, y, 2.0, mats::ALU_BLACK);
    }
    k.light(0, 20, 0, &lamp([0.5, 0.7, 1.0]));
    k.battery(0, 5, 0, BAT);
    let mut v = anchored(&k.voxels(), 3);
    v.extend(RELAY_CLAMPS.iter().map(|x| vx(*x, mats::ALU_RED, None)));
    v
}

// ---------------------------------------------------------------------------
// 艦とロボット（戦いの物。1 つの形のまま動く）
// ---------------------------------------------------------------------------
/// 機器を取って、ただのブロックにする（座席・ライト・その電池は残す）
fn plain(v: Vec<Vox>) -> Vec<Vox> {
    v.into_iter().filter(|x| x.2.as_ref().map_or(true, |d| d["def"] != "anchor")).map(|(c, m, d)| {
        let keep = d.as_ref().map_or(false, |d| matches!(d["def"].as_str(), Some("seat" | "light" | "battery")));
        (c, m, d.filter(|_| keep))
    }).collect()
}

/// 旗艦アルテミス（1 m）：vol.1 の連盟の旗艦と同じ形。塔の上に操舵席
pub const ARTEMIS_PIVOT: V3 = [0.5, 2.0, 14.0];
pub const HELM: Cell = [0, 9, 12];
pub fn artemis() -> Vec<Vox> {
    let mut v = plain(buildings::union_ship(30, 7, true));
    let have: std::collections::HashSet<Cell> = v.iter().map(|x| x.0).collect();
    let mut k = Kit::new();
    k.fill(-2.0, 8.0, 8.0, 2.0, 8.0, 14.0, mats::ALU_NAVY);
    for x in [-2.0, 2.0] {
        k.fill(x, 9.0, 8.0, x, 9.0, 14.0, mats::ALU_WHITE);
    }
    k.fill(-1.0, 9.0, 14.0, 1.0, 9.0, 14.0, mats::ALU_WHITE);
    k.fill(0.0, 9.0, 13.0, 0.0, 9.0, 13.0, mats::ALU_GOLD); // 操舵輪の台
    k.put(HELM[0], HELM[1], HELM[2], "steel", dev("seat", 4, Some("操舵席"), None));
    v.extend(k.voxels().into_iter().filter(|x| !have.contains(&x.0)));
    v
}

/// 足もとの真ん中（人型ロボット）
pub const ROBOT_SEAT: Cell = [1, 4, 2];
pub const ROBOT_PIVOT: V3 = [1.5, 0.0, 2.5];
/// ドナチのロボット「シラサギ」（白と、黒に近い紫）
pub fn heron() -> Vec<Vox> {
    let mut v = plain(space::robot_voxels(mats::ALU_WHITE, "aluminum#3b2a5c", true, false));
    let have: std::collections::HashSet<Cell> = v.iter().map(|x| x.0).collect();
    // 背中の翼と、腕の先の砲
    for x in [-3i64, -2, -1, 3, 4, 5] {
        let up = (x - 1).abs();
        for c in [[x, 5 + up / 2, 0], [x, 6 + up / 2, 0]] {
            if !have.contains(&c) {
                v.push(vx(c, if up > 3 { "aluminum#3b2a5c" } else { mats::ALU_WHITE }, None));
            }
        }
    }
    for x in [0, 1, 2] {
        v.push(vx([x, 5, 0], "aluminum#3b2a5c", None)); // 翼の付け根
    }
    for x in [-2, 4] {
        v.push(vx([x, 3, 3], mats::ALU_DARK, None));
        v.push(vx([x, 3, 4], "glass", None));
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(x.0));
    v
}
/// キンギの動きを写した機体（黒と赤）
pub fn copy() -> Vec<Vox> {
    plain(space::krobot_voxels()).into_iter().map(|(c, m, d)| (c, if m == "steel" { mats::ALU_BLACK.to_string() } else { m }, d)).collect()
}

/// 敵の形：(ブロック, 大きさ, 中心のマス)
pub fn foe(kind: super::battle::Kind) -> (&'static str, Vec<Vox>, f64, V3) {
    use super::battle::Kind;
    match kind {
        Kind::Ship => ("無人艦", plain(buildings::empire_ship(18, 3.2, false)), 1.6, [0.5, 0.5, 0.5]),
        Kind::Copy => ("黒い機体", copy(), 0.5, ROBOT_PIVOT),
        Kind::Drone => {
            let mut k = Kit::new();
            k.fill(-1.0, 0.0, -2.0, 1.0, 0.0, 2.0, mats::ALU_BLACK);
            k.fill(-3.0, 0.0, -1.0, 3.0, 0.0, 0.0, mats::ALU_DARK);
            k.fill(-3.0, 1.0, -1.0, -3.0, 1.0, -1.0, mats::ALU_RED);
            k.fill(3.0, 1.0, -1.0, 3.0, 1.0, -1.0, mats::ALU_RED);
            k.fill(0.0, 1.0, -1.0, 0.0, 1.0, 1.0, mats::ALU_BLACK);
            k.light(0, 0, 3, &lamp(REDL));
            k.battery(0, 1, -2, BAT);
            ("無人機", k.voxels(), 0.5, [0.5, 0.5, 0.5])
        }
        Kind::Gun => {
            let mut k = Kit::new();
            k.cylinder(0.0, 0.0, 0.0, 2.0, 2, mats::ALU_DARK, false);
            k.fill(-1.0, 2.0, -1.0, 1.0, 3.0, 1.0, mats::ALU_BLACK);
            k.fill(-1.0, 2.0, 2.0, -1.0, 2.0, 5.0, "steel");
            k.fill(1.0, 2.0, 2.0, 1.0, 2.0, 5.0, "steel");
            k.light(0, 4, 0, &lamp(REDL));
            k.battery(0, 3, -2, BAT);
            ("背の砲台", k.voxels(), 0.7, [0.5, 0.0, 0.5])
        }
        Kind::Node => {
            let mut k = Kit::new();
            k.ellipsoid(0.0, 0.0, 0.0, 2.0, 3.0, 2.0, "glass", 1.0, false);
            k.fill(0.0, -3.0, 0.0, 0.0, 3.0, 0.0, mats::ALU_BLUE);
            for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                k.light(x, 0, z, &lamp(CYAN));
            }
            k.battery(0, 1, 1, BAT);
            ("青い柱", k.voxels(), 1.0, [0.5, 0.5, 0.5])
        }
    }
}

/// 無人艦ノクターン（4 m のブロック。黒い艦体に鍵盤の並んだ、グランドピアノのような艦）。前 = -Z、背の上の面が y = 1 マス
pub const NOCTURNE_PIVOT: V3 = [0.5, 1.0, 0.5];
pub const NOCTURNE_BLOCK: f64 = 4.0;
pub fn nocturne() -> Vec<Vox> {
    let mut k = Kit::new();
    k.shell(-10.0, -6.0, -24.0, 10.0, 0.0, 26.0, mats::ALU_BLACK, Side::Wall, Side::Wall);
    // 後ろ（+Z）は片側だけ長い、ピアノの曲線
    for (i, z) in (20..27).enumerate() {
        let cut = (i * i) as f64 * 0.34;
        k.clear(11.0 - cut, -6.0, z as f64, 11.0, 1.0, z as f64);
        k.fill((10.0 - cut).floor(), -6.0, z as f64, (10.0 - cut).floor(), 0.0, z as f64, mats::ALU_BLACK);
    }
    k.fill(-10.0, -6.0, 26.0, 0.0, 0.0, 26.0, mats::ALU_BLACK);
    // 鍵盤（艦首）
    for x in -10i64..=10 {
        k.fill(x as f64, -3.0, -29.0, x as f64, -3.0, -25.0, mats::ALU_WHITE);
        if ![2, 6].contains(&x.rem_euclid(7)) && x < 10 {
            k.fill(x as f64, -2.0, -27.0, x as f64, -2.0, -25.0, mats::ALU_BLACK);
        }
    }
    for x in [-11.0, 11.0] {
        k.fill(x, -4.0, -29.0, x, 0.0, -20.0, mats::ALU_BLACK);
    }
    k.fill(-1.0, -5.0, -27.0, 1.0, -4.0, -25.0, mats::ALU_DARK); // 艦首砲
    k.light(0, -5, -28, &lamp(REDL));
    k.paint(mats::ALU_GOLD, -10.0, 0.0, -24.0, 10.0, 0.0, -24.0, None);
    k.paint(mats::ALU_GOLD, -10.0, -3.0, -24.0, -10.0, -3.0, 26.0, None);
    k.paint(mats::ALU_GOLD, 10.0, -3.0, -24.0, 10.0, -3.0, 19.0, None);
    // 開いた屋根（右舷に立つ大きな板）
    for i in 0..12 {
        k.fill(-11.0 - (i / 3) as f64, 1.0 + i as f64, -16.0 + i as f64 * 0.6, -11.0 - (i / 3) as f64, 1.0 + i as f64, 24.0 - i as f64, mats::ALU_BLACK);
    }
    k.fill(-11.0, 0.0, -16.0, -11.0, 0.0, 24.0, mats::ALU_GOLD);
    // 弦：背に光る細い線
    for x in [-6, -3, 3, 6] {
        for z in (-20..20).step_by(8) {
            k.light(x, 0, z, &lamp([1.0, 0.7, 0.35]));
        }
    }
    k.battery(0, -5, 0, BAT);
    let cells: Vec<Cell> = [-6i64, 0, 6].iter().flat_map(|x| [-16, 0, 14].map(|z| [*x, -6, z])).collect(); // 底の板
    anchored_inside(&k.voxels(), &cells)
}

/// 使節船（帝国の白い旗の船）
pub fn envoy() -> Vec<Vox> {
    let mut v: Vec<Vox> = plain(crate::mods::story2::stage::shuttle());
    for x in v.iter_mut() {
        if x.1 == mats::ALU_NAVY {
            x.1 = mats::ALU_BLACK.into();
        }
    }
    v.push(vx([3, 7, 5], "steel", None));
    v.push(vx([3, 8, 5], "steel", None));
    v.extend([[4, 8, 5], [5, 8, 5], [4, 7, 5], [5, 7, 5]].map(|c| vx(c, mats::ALU_WHITE, None)));
    anchored(&v, 2)
}

/// 遠くに並ぶ味方の艦（戦場の座標・長さ・帝国の艦か）
pub const ALLIES: [(V3, i64, bool); 7] = [([-210.0, 20.0, -150.0], 24, false), ([-260.0, -40.0, -60.0], 24, false), ([-190.0, 70.0, -230.0], 20, false),
    ([215.0, 10.0, -140.0], 24, true), ([265.0, 50.0, -60.0], 24, true), ([200.0, -45.0, -230.0], 20, true), ([250.0, -20.0, 20.0], 20, true)];
pub fn ally(len: i64, empire: bool) -> Vec<Vox> {
    if empire { buildings::empire_ship(len, len as f64 * 0.16, false) } else { buildings::union_ship(len, 7, false) }
}

/// 道ばた・屋敷のまわりの飾り（役, 名前, 形, 場所）
pub fn decorations() -> Vec<(String, &'static str, Vec<Vox>, (f64, f64, f64, f64))> {
    let mut out = vec![];
    for (k, (x, z)) in [(-44.0, -22.0), (-14.0, -44.0), (26.0, -50.0), (60.0, -32.0), (88.0, 6.0), (102.0, 44.0), (-9.0, 128.0), (9.0, 128.0)].iter().enumerate() {
        out.push((format!("lamp{k}"), "街灯", street_lamp(), (*x, *z, 0.0, 0.05)));
    }
    for (k, (x, z, yaw)) in [(-84.0, -18.0, 0.0), (-92.0, -18.0, 0.0), (-62.0, -22.0, 0.0), (80.0, 64.0, 90.0), (110.0, 60.0, 90.0)].iter().enumerate() {
        out.push((format!("fence{k}"), "生け垣", hedge(), (*x, *z, *yaw, 0.05)));
    }
    for (k, x) in [-20.0, 20.0].iter().enumerate() {
        out.push((format!("flag{k}"), "連盟の旗", anchored(&sites::flag_voxels(mats::ALU_NAVY, 16, 7), 1), (*x, 126.0, 0.0, 0.05)));
    }
    out
}
fn street_lamp() -> Vec<Vox> {
    let mut k = Kit::new();
    k.battery(0, 0, 0, BAT);
    k.fill(0.0, 1.0, 0.0, 0.0, 8.0, 0.0, mats::ALU_DARK);
    k.light(0, 9, 0, &lamp([1.0, 0.86, 0.6]));
    anchored(&k.voxels(), 1)
}
fn hedge() -> Vec<Vox> {
    let mut k = Kit::new();
    k.fill(0.0, 0.0, 0.0, 13.0, 2.0, 1.0, mats::ALU_GREEN);
    k.fill(0.0, 0.0, 0.0, 13.0, 0.0, 1.0, "concrete");
    anchored(&k.voxels(), 3)
}
