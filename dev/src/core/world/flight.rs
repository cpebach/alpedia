//! ワールド：ロケットの計器（操縦席に座っているとき画面に出る値）。担当：ワールド。
//!
//! 操縦席のキーだけで軌道に入れるように、押すタイミングの目安になる値を出す：
//! 傾き（真上から何度）・スピンの速さ・最高点（遠点）と着くまでの時間・最低点（近点）・最高点に着いたときの傾き。

use super::World;
use crate::core::devices::vox_frame;
use crate::util::v3::{self, V3};
use crate::util::ValExt;

#[derive(Clone, Debug)]
pub struct FlightInfo {
    /// 機首の、真上からの傾き（度。操縦席の前へ倒すと +）
    pub tilt: f64,
    /// 傾きの変わる速さ（度/秒。前へ倒れていくとき +）
    pub tilt_rate: f64,
    /// 機体の軸のまわりの回転（度/秒）
    pub spin: f64,
    pub altitude: f64,
    pub vertical: f64,
    pub horizontal: f64,
    /// 最高点・最低点（地表からの高さ）と、最高点までの秒
    pub ap: f64,
    pub pe: f64,
    pub t_ap: f64,
    /// 今の向きのまま最高点に着いたとき、機首がそこの真上から何度傾いているか（90 で水平）
    pub tilt_at_ap: f64,
    /// 大気の上の端（最低点がこれより高ければ、落ちてこない）
    pub air_top: f64,
}

impl FlightInfo {
    pub fn in_orbit(&self) -> bool {
        self.pe > self.air_top && self.ap.is_finite()
    }

    /// 画面に出す行
    pub fn lines(&self) -> Vec<String> {
        let km = |x: f64| if x.is_finite() { format!("{:.1} km", x / 1000.0) } else { "―".into() };
        let mut a = format!("傾き {:.0}°  スピン {:.0}°/秒  上へ {:.0} m/s  横へ {:.0} m/s", self.tilt.abs(), self.spin.abs(), self.vertical, self.horizontal);
        if self.in_orbit() {
            a += "  ★ 軌道に乗っています";
        }
        let t = if self.t_ap.is_finite() { format!("（あと {:.0} 秒・そのときの傾き {:.0}°）", self.t_ap, self.tilt_at_ap) } else { String::new() };
        vec![a, format!("最高点 {}{t}  最低点 {}", km(self.ap), km(self.pe))]
    }
}

impl World {
    /// 座っている乗り物がロケット（空気の要らない推進機がある）なら、その計器の値
    pub fn flight_info(&self, player: Option<usize>) -> Option<FlightInfo> {
        let (cid, seat) = self.seat_of(self.who(player))?;
        let c = &self.constructs[&cid];
        // 機首の向き：出力の合計がいちばん大きい向き（傾ける・回すための推進機は、出力を絞ってある）
        let mut by_dir = [0.0; 6];
        for d in c.devs.iter().flatten() {
            let Some(dd) = c.reg.get("devices", &d.def).filter(|dd| dd.s("type", "") == "thruster") else { continue };
            let Some(p) = dd.get("params").filter(|p| !p.b("air_breathing", false)) else { continue };
            by_dir[d.dir.min(5)] += p.f("thrust", 0.0) * crate::core::devices::thrust_limit(&d.state);
        }
        let main = (0..6).max_by(|&a, &b| by_dir[a].total_cmp(&by_dir[b])).filter(|&k| by_dir[k] >= 50_000.0)?;
        if c.pos.len() < 8 * seat + 8 || c.vel.len() < 8 * seat + 8 {
            return None;
        }
        let axis = |f: &v3::M3, d: usize| -> V3 { v3::scl(f[(d / 2).min(2)], if d % 2 == 0 { 1.0 } else { -1.0 }) };
        let f = vox_frame(c, seat);
        let nose = axis(&f, main);
        let front = axis(&f, c.devs[seat].as_ref()?.dir);
        let side = v3::cross(nose, front);
        let com = c.center_of_mass();
        let vel = c.velocity();
        let o = self.orbit_info(com, vel)?;
        let pl = &self.planets[self.nearest_planet(com)?];
        let r = v3::sub(com, pl.center);
        let up = v3::unit(r);
        // 角速度：操縦席のブロックの 8 頂点から（剛体の近似）
        let (p8, v8) = (&c.pos[8 * seat..8 * seat + 8], &c.vel[8 * seat..8 * seat + 8]);
        let mean = |x: &[V3]| v3::scl(x.iter().fold([0.0; 3], |a, b| v3::add(a, *b)), 0.125);
        let (pm, vm) = (mean(p8), mean(v8));
        let mut l = [0.0; 3];
        let mut rr = 0.0;
        for k in 0..8 {
            let q = v3::sub(p8[k], pm);
            l = v3::add(l, v3::cross(q, v3::sub(v8[k], vm)));
            rr += v3::norm2(q);
        }
        let w = v3::scl(l, 1.5 / rr.max(1e-9)); // 立方体の頂点：慣性 = 2/3 Σr²
        let fwd = if v3::dot(nose, up).abs() > 0.9999 { 1.0 } else { v3::dot(front, up) * -1.0 };
        let sign = if fwd >= 0.0 { 1.0 } else { -1.0 };
        let deg = |x: f64| x.clamp(-1.0, 1.0).acos().to_degrees();
        let mu = pl.gm * self.gscale();
        let ap_dir = if mu > 0.0 && o.apoapsis.is_finite() {
            let cc = super::orbit::conic(r, vel, mu, pl.radius, 1e9, 4);
            v3::scl(cc.pdir, -1.0)
        } else {
            up
        };
        let air = pl.params();
        Some(FlightInfo {
            tilt: deg(v3::dot(nose, up)) * sign,
            tilt_rate: v3::dot(w, side).to_degrees(),
            spin: v3::dot(w, nose).to_degrees(),
            altitude: o.altitude, vertical: o.vertical_speed, horizontal: o.horizontal_speed,
            ap: o.apoapsis, pe: o.periapsis, t_ap: o.time_to_apoapsis,
            tilt_at_ap: deg(v3::dot(nose, ap_dir)),
            air_top: if air.air > 0.0 { air.air_h * crate::phys::body::AIR_TOP } else { 0.0 },
        })
    }
}
