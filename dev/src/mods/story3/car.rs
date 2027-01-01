//! 第1章のホバーカー：見ている方へ走る。地面からの高さを保ち、傾かない。建物には入れない。
//!
//! 戦いの乗り物（[`super::battle`]）と同じく、位置と速度を自分で進めて構築物を `move_with_frame` で運ぶ
//! （推進機で浮かせると、ミサイルに当たるたびに回ってしまい、輪を狙えなくなる）。

use std::collections::HashSet;

use crate::core::scenery::Map;
use crate::core::world::World;
use crate::util::v3::{self, sub, M3, V3};

use super::stage;

/// 前・横の速さ（m/秒）、速さの追いつきやすさ、首を振る速さ（1/秒）
const SPEED: [f64; 2] = [17.0, 11.0];
const GRIP: f64 = 1.8;
const TURN: f64 = 4.0;
/// 重心の高さ（ふつう・降りたとき・いちばん高いとき）
const HOVER: f64 = 1.5;
const PARK: f64 = 0.75;
const TOP: f64 = 7.0;
/// 車の半分の大きさと、走ってよい範囲（地図の原点から）
const HALF: f64 = 1.4;
const LIMIT: f64 = 240.0;

pub struct Car {
    pub id: String,
    /// 地図の (x, z)・重心の高さ（地面の上）・向き（前 +Z から右回り、ラジアン）
    pub x: f64,
    pub z: f64,
    h: f64,
    yaw: f64,
    /// 地図の上の速さ（x, z）
    pub v: [f64; 2],
    want_h: f64,
    /// 通れない所：（座標系、x の端、z の端）
    walls: Vec<(M3, V3, [f64; 2], [f64; 2])>,
}

fn col(r: &M3, k: usize) -> V3 {
    [r[0][k], r[1][k], r[2][k]]
}

impl Car {
    /// いまの場所から走りはじめる
    pub fn new(w: &mut World, m: &Map, id: &str) -> Option<Car> {
        let c = w.constructs.get_mut(id)?;
        let (r, com) = (c.rigid_fit(None).0, c.center_of_mass());
        c.move_with_frame(r, com, [0.0; 3], [0.0; 3]);
        let (mut x, mut z) = (0.0, 0.0);
        for _ in 0..8 {
            let f = m.frame_matrix(x, z, 0.0);
            let d = sub(com, m.ground(x, z, 0.0).0);
            x += v3::dot(d, col(&f, 0));
            z += v3::dot(d, col(&f, 2));
        }
        let (g, up) = m.ground(x, z, 0.0);
        let f = m.frame_matrix(x, z, 0.0);
        let fw = col(&r, 2);
        let walls = stage::BUILDINGS.iter().map(|b| {
            let d = stage::inside(m, b.0);
            let (vox, size) = stage::building(b.0);
            let end = |k: usize| {
                let it = vox.iter().map(|v| v.0[k] as f64);
                [(it.clone().fold(f64::MAX, f64::min) - 0.5) * size - HALF, (it.fold(f64::MIN, f64::max) + 0.5) * size + HALF]
            };
            (d.r, d.top, end(0), end(2))
        }).collect();
        Some(Car { id: id.into(), x, z, h: v3::dot(sub(com, g), up), yaw: v3::dot(fw, col(&f, 0)).atan2(v3::dot(fw, col(&f, 2))), v: [0.0; 2], want_h: HOVER, walls })
    }

    /// 当たった：勢いが落ちる
    pub fn hit(&mut self) {
        self.v = [self.v[0] * 0.35, self.v[1] * 0.35];
    }

    fn blocked(&self, m: &Map, x: f64, z: f64) -> bool {
        let p = m.ground(x, z, 0.0).0;
        x.hypot(z) > LIMIT || self.walls.iter().any(|(r, o, ex, ez)| {
            let d = sub(p, *o);
            let (a, b) = (v3::dot(d, col(r, 0)), v3::dot(d, col(r, 2)));
            a > ex[0] && a < ex[1] && b > ez[0] && b < ez[1]
        })
    }

    /// 1 ティック進める。pilot：押しているキーと、見ている向き（座っていなければ None）
    pub fn tick(&mut self, w: &mut World, m: &Map, dt: f64, pilot: Option<(&HashSet<String>, V3)>) {
        let f = m.frame_matrix(self.x, self.z, 0.0);
        let (mut want, mut h) = ([0.0; 2], PARK);
        if let Some((keys, look)) = pilot {
            let on = |k: &str| if keys.contains(k) { 1.0 } else { 0.0 };
            let (lx, lz) = (v3::dot(look, col(&f, 0)), v3::dot(look, col(&f, 2)));
            if lx.hypot(lz) > 0.05 {
                let t = std::f64::consts::TAU;
                let d = (lx.atan2(lz) - self.yaw + t / 2.0).rem_euclid(t) - t / 2.0;
                self.yaw += d * (TURN * dt).min(1.0);
            }
            let (s, c) = self.yaw.sin_cos();
            let (a, b) = ((on("w") - on("s")) * SPEED[0], (on("d") - on("a")) * SPEED[1]);
            want = [s * a + c * b, c * a - s * b];
            self.want_h = (self.want_h + (on("space") - on("left shift")) * 5.0 * dt).clamp(HOVER * 0.6, TOP);
            h = self.want_h;
        }
        for i in 0..2 {
            self.v[i] += (want[i] - self.v[i]) * (GRIP * dt).min(1.0);
        }
        // 壁：ぶつかった向きだけ止まる（もう中に居るなら、外へ出られるように止めない）
        let (nx, nz) = (self.x + self.v[0] * dt, self.z + self.v[1] * dt);
        let inside = self.blocked(m, self.x, self.z);
        if inside || !self.blocked(m, nx, self.z) { self.x = nx } else { self.v[0] = 0.0 }
        if inside || !self.blocked(m, self.x, nz) { self.z = nz } else { self.v[1] = 0.0 }
        let vh = (h - self.h) * 3.0;
        self.h += vh * dt;
        let (p, up) = m.ground(self.x, self.z, self.h);
        let mut v = v3::scl(up, vh);
        v = v3::madd(v, col(&f, 0), self.v[0]);
        v = v3::madd(v, col(&f, 2), self.v[1]);
        if let Some(c) = w.constructs.get_mut(&self.id) {
            c.move_with_frame(m.frame_matrix(self.x, self.z, -self.yaw.to_degrees()), p, v, [0.0; 3]);
        }
    }
}
