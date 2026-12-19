//! 軌道都市アマツの形（景色の箱。前の code/city.py）。
//!
//! 主な惑星の中心から 半径 × DIST_K の所（重力が地表の 0.15 倍ほどの宇宙）に、円筒の軸を地平に沿わせて浮かべる
//! （上の外壁は惑星と反対を向く）。甲板の座標 (x, z)：甲板の真ん中が原点、+Z が円筒の軸の向き（前）、+X が右。
//! 高さ y は甲板の上の面から。

use std::f64::consts::PI;

use crate::core::scenery::{cols, unit, BoxOpt, Scenery, CYAN, DARK, METAL, OFF, REDL, WARM, WHITE};
use crate::util::v3::{self, M3, V3};
use crate::util::Val;

/// 主な惑星の中心から見たアマツの向き（ガイアの北の基地から、振り返った空に見える）
pub const DIR: V3 = [-0.6, 0.55, -0.58];
/// 主な惑星の中心からの距離 ÷ 半径（1550 m ÷ 600 m。A-01）
pub const DIST_K: f64 = 1550.0 / 600.0;
pub const LENGTH: f64 = 240.0;
pub const RADIUS: f64 = 40.0;
pub const DECK_W: f64 = 64.0;
pub const DECK_L: f64 = 200.0;
pub const SIDES: usize = 16;

/// アマツの中心と向き（列が 右・上・前 のワールド方向）。上＝惑星と反対
pub fn frame(center: V3, radius: f64) -> (V3, M3) {
    let up = unit(DIR);
    let reff = [0.0, 1.0, 0.0];
    let f = unit(v3::cross(up, unit(v3::cross(reff, up))));
    let r = v3::cross(up, f);
    (v3::madd(center, up, radius * DIST_K), cols([r, up, f]))
}

fn col(m: &M3, k: usize) -> V3 {
    [m[0][k], m[1][k], m[2][k]]
}

/// 甲板の座標 → ワールド
#[derive(Clone, Debug)]
pub struct Deck {
    pub c: V3,
    pub r: M3,
    /// 甲板の上の面の真ん中
    pub top: V3,
}

impl Deck {
    pub fn new(c: V3, r: M3) -> Deck {
        Deck { c, r, top: v3::madd(c, col(&r, 1), RADIUS + 2.0) }
    }
    pub fn point(&self, x: f64, z: f64, y: f64) -> V3 {
        let p = v3::madd(self.top, col(&self.r, 0), x);
        let p = v3::madd(p, col(&self.r, 1), y);
        v3::madd(p, col(&self.r, 2), z)
    }
    /// 甲板に立てた向き（yaw は左回り度。列が 右・上・前）
    pub fn frame(&self, yaw: f64) -> M3 {
        let a = yaw.to_radians();
        let up = col(&self.r, 1);
        let f = v3::sub(v3::scl(col(&self.r, 2), a.cos()), v3::scl(col(&self.r, 0), a.sin()));
        cols([v3::cross(up, f), up, f])
    }
}

fn o(color: V3) -> BoxOpt {
    BoxOpt { color: Some(color), ..Default::default() }
}

fn lit(glow: V3) -> BoxOpt {
    BoxOpt { color: Some(OFF), glow: Some(glow), collide: false, ..Default::default() }
}

/// アマツの景色の箱と甲板
pub fn build(center: V3, radius: f64) -> (Scenery, Deck) {
    let (c, r) = frame(center, radius);
    let mut s = Scenery::new("amatsu", None);
    let (rx, up, fw) = (col(&r, 0), col(&r, 1), col(&r, 2));
    // 円筒（16 枚の板）
    let w = 2.0 * RADIUS * (PI / SIDES as f64).tan() + 0.4;
    for k in 0..SIDES {
        let a = 2.0 * PI * k as f64 / SIDES as f64;
        let n = v3::add(v3::scl(up, a.cos()), v3::scl(rx, a.sin()));
        let t = v3::cross(fw, n);
        let rk = cols([t, n, fw]);
        let colr = if k % 4 != 0 { WHITE } else { [0.75, 0.77, 0.80] };
        s.raw(v3::madd(c, n, RADIUS), &rk, [w / 2.0, 1.5, LENGTH / 2.0], &o(colr));
        if ![0, 1, SIDES - 1].contains(&k) {
            // 窓の明かりの帯（上の甲板の下は無し）
            for j in -5i64..6 {
                let g = if (j + k as i64).rem_euclid(3) != 0 { WARM } else { CYAN };
                s.raw(v3::madd(v3::madd(c, n, RADIUS + 1.55), fw, j as f64 * 20.0), &rk, [w * 0.3, 0.06, 6.0], &lit(g));
            }
        }
    }
    // 両端のふた・港の塔・推進ブロックの輪
    for sgn in [-1.0, 1.0] {
        s.raw(v3::madd(c, fw, sgn * (LENGTH / 2.0 + 1.0)), &r, [RADIUS, RADIUS, 1.5], &o([0.62, 0.64, 0.68]));
        s.raw(v3::madd(c, fw, sgn * (LENGTH / 2.0 + 2.6)), &r, [RADIUS * 0.55, RADIUS * 0.55, 0.3], &lit([0.6, 0.85, 1.0]));
        for k in 0..8 {
            let a = 2.0 * PI * k as f64 / 8.0 + PI / 8.0;
            let n = v3::add(v3::scl(up, a.cos()), v3::scl(rx, a.sin()));
            let p = v3::madd(v3::madd(c, n, RADIUS + 3.0), fw, sgn * (LENGTH / 2.0 - 6.0));
            s.raw(p, &r, [2.5, 2.5, 6.0], &o(DARK));
            s.raw(v3::madd(p, fw, sgn * 6.3), &r, [1.6, 1.6, 0.3], &lit(CYAN));
        }
    }
    s.raw(v3::madd(c, fw, LENGTH / 2.0 + 16.0), &r, [6.0, 6.0, 14.0], &o(METAL)); // 港の塔
    let mut bl = lit(REDL);
    bl.blink = Val::from(1.2);
    s.raw(v3::madd(c, fw, LENGTH / 2.0 + 30.5), &r, [3.0, 3.0, 0.5], &bl);
    // 上の甲板（広い外壁の作業場）
    let d = Deck::new(c, r);
    s.raw(d.point(0.0, 0.0, -1.0), &r, [DECK_W / 2.0, 1.0, DECK_L / 2.0], &o([0.70, 0.72, 0.75]));
    for j in -4..5 {
        // 甲板の線
        let mut lo = o([0.45, 0.47, 0.52]);
        lo.collide = false;
        s.raw(d.point(0.0, j as f64 * 22.0, 0.02), &r, [DECK_W / 2.0 - 2.0, 0.02, 0.25], &lo);
    }
    // 甲板の建物・縁の明かり・非常灯はブロック（blocks.rs。ライト）
    s.point_raw("center", c);
    s.point_raw("deck", d.top);
    s.point_raw("deck_up", up);
    s.point_raw("deck_fwd", fw);
    s.finish();
    (s, d)
}
