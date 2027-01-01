//! ワールド：惑星の公転（L-08）と軌道マップ（A-27）。担当：ワールド。
//!
//! 公転する惑星（月・小惑星）は、親の惑星（ふつうは planets の最初）のまわりを円軌道で回る。位置は時刻だけで決まる
//! （保存・通信で送るのは時刻だけでよい）。
//! 公転する惑星の影響圏の中の物（構築物・プレイヤー）は、毎ティック惑星と同じだけ動かす（惑星に止まった座標で計算する）。
//! そのため影響圏の中の速度は惑星に対する速度で、重力からは惑星の加速度を引く（body.rs の gravity・space.rs の grav_at）。
//! 影響圏を出入りするときは、世界から見た速度が変わらないように惑星の速度を足し引きする。
//!
//! 座標の考え方：**アースを原点に置いているだけで、天動説ではない**。座標はアースといっしょに動き、向きは変わらない。
//! 運動は相対的なので、アースが太陽のまわりを回ることと、太陽がアースのまわりを同じ周期で回ることは、見え方が同じ。
//! - 月と太陽：アースから見て円なので、アースを親にした円軌道でよい。
//! - **ほかの惑星を足すとき：親（"around"）は必ず太陽にする**。親の位置に足していくので、アースから見ると
//!   「太陽の円＋惑星の円」＝トロコイド（近づいたときに戻って見える「逆行」もする）になる。アースを親にしてはいけない。
//!
//! 軌道マップ：KSP の軌道図のように、今の位置と速度から決まる軌道（円錐曲線）と、惑星の今の位置・公転の円を返す。
//! 重力は全部の天体の和だが、軌道図は「いちばん効いている天体」1 つのまわりの二体問題として描く。

use super::space::{frame_index, PData};
use super::World;
use crate::core::planet::Orbit;
use crate::util::v3::{self, V3};
use crate::util::val::{num, v3_val};
use crate::util::{Val, ValExt};

/// 公転していない（親を持たない）とき・まだ決めていないときの印
pub const NO_FRAME: i64 = -1;
pub const UNKNOWN: i64 = -2;

impl World {
    /// 読み込んだとき：settings の planets の "orbit" から公転を決める。
    /// "orbit" が無いときは、最初の惑星以外は最初の惑星のまわりを回る（基準の時刻は今の時刻）。"orbit": false なら公転しない。
    /// "around"：親の番号か定義の id（例 "sun"。太陽のまわりの惑星）。"period"：1 周の秒数（恒星だけ）
    pub fn setup_orbits(&mut self, entries: &[Val]) {
        let time = self.time;
        let gs = self.gscale();
        for i in 0..self.planets.len() {
            let ent = entries.get(i).cloned().unwrap_or(Val::Null);
            let o = ent.get("orbit").cloned().unwrap_or(Val::Null);
            if o == Val::Bool(false) {
                continue;
            }
            let (parent, axis, t0): (usize, Option<V3>, f64) = if o.is_object() {
                let around = match o.get("around").and_then(|a| a.as_str()) {
                    Some(id) => match self.planets[..i].iter().position(|p| p.id == id) {
                        Some(k) => k,
                        None => {
                            log::warn!(target: "world", "{}: 公転の親 '{id}' が前に並んでいません", self.planets[i].name);
                            continue;
                        }
                    },
                    None => o.i("around", 0).max(0) as usize,
                };
                (around, o.v3("axis"), o.f("t0", time))
            } else if i == 0 {
                continue;
            } else {
                (0, None, time)
            };
            if parent >= i {
                continue; // 親は先に並んでいる惑星だけ
            }
            let (c0, gm, bound) = (self.planets[i].center0, self.planets[i].gm, self.planets[i].bound);
            let par = &self.planets[parent];
            let (pc0, pgm) = (par.center0, if par.star { par.star_gm } else { par.gm });
            // 太陽のまわりの惑星は、指定が無ければ太陽の見かけの公転（＝アースの公転）と同じ面を回る
            let axis = axis.or(if par.star { par.orbit.map(|o| o.axis) } else { None });
            let star = self.planets[i].star;
            let rel0 = v3::sub(c0, pc0);
            let r = v3::norm(rel0);
            if r < 1e-6 {
                continue;
            }
            // 軸：指定（無ければ上 +Y）から公転の面に垂直な成分だけを取る
            let u = v3::scl(rel0, 1.0 / r);
            let mut ax = axis.unwrap_or([0.0, 1.0, 0.0]);
            ax = v3::madd(ax, u, -v3::dot(ax, u));
            if v3::norm(ax) < 1e-6 {
                ax = v3::cross(u, [0.0, 0.0, 1.0]);
                if v3::norm(ax) < 1e-6 {
                    ax = v3::cross(u, [1.0, 0.0, 0.0]);
                }
            }
            let ax = v3::unit(ax);
            let period = o.get("period").and_then(crate::util::val::as_f64).filter(|p| star && *p > 0.0);
            let omega = match period {
                Some(p) => std::f64::consts::TAU / p,
                None => (gs * (pgm + gm) / r.powi(3)).sqrt(),
            };
            let soi = (r * (gm / pgm.max(1e-9)).powf(0.4)).max(bound + 100.0).min(r * 0.5);
            let pl = &mut self.planets[i];
            pl.orbit = Some(Orbit { parent, axis: ax, omega, t0, rel0, period });
            // 恒星は影響圏を持たない（近くの物を連れて動かない）
            pl.soi = if star { 0.0 } else { soi };
            if star {
                pl.star_gm = omega * omega * r.powi(3) / gs.max(1e-9);
            }
        }
        self.orbit_tick(false);
    }

    /// 公転を今の時刻に進める。carry なら影響圏の中の物を惑星と一緒に動かす（step の始めに）。
    ///
    /// 太陽の重力は計算に入れない：アースも、太陽のまわりの惑星も、その近くの物も、いっしょに太陽へ自由落下して
    /// いるので、それぞれの天体に止まった座標では太陽の重力と座標の加速が打ち消し合う（残る潮汐力は省く）。
    /// そのため、太陽と、太陽のまわりの惑星の加速度は 0 として扱う（速度はそのまま）
    pub fn orbit_tick(&mut self, carry: bool) {
        if !self.planets.iter().any(|p| p.orbit.is_some()) {
            return;
        }
        let time = self.time;
        let old: Vec<PData> = self.planet_data();
        let n = self.planets.len();
        let mut st: Vec<(V3, V3, V3)> = Vec::with_capacity(n); // 新しい (中心, 速度, 加速度)
        let mut delta = vec![[0.0; 3]; n];
        for i in 0..n {
            let o = self.planets[i].orbit.clone();
            let s = match &o {
                Some(o) if o.parent < i => {
                    let (pc, pv, pa) = st[o.parent];
                    let (r, v, a) = o.at(time);
                    let free = self.planets[i].star || self.planets[o.parent].star;
                    (v3::add(pc, r), v3::add(pv, v), if free { [0.0; 3] } else { v3::add(pa, a) })
                }
                _ => (old[i].center, [0.0; 3], [0.0; 3]),
            };
            delta[i] = v3::sub(s.0, old[i].center);
            if o.is_some() {
                let pl = &mut self.planets[i];
                pl.ovel = s.1;
                pl.oacc = s.2;
                pl.move_center(s.0);
            }
            st.push(s);
        }
        if !carry {
            return;
        }
        // MOD の景色の箱（月の港など）
        let moved = |p: V3| frame_index(&old, p).map_or(p, |i| v3::add(p, delta[i]));
        self.each_addon(|a, _| {
            if let Some(sc) = a.scenes_mut() {
                for s in sc.iter_mut() {
                    s.follow();
                }
            }
            a.on_orbit(&moved); // 人物など
        });
        let vel_of = |f: i64| -> V3 { if f >= 0 { st[f as usize].1 } else { [0.0; 3] } };
        // 構築物
        for c in self.constructs.values_mut() {
            if c.n() == 0 || c.pos.is_empty() {
                continue;
            }
            let f = frame_index(&old, c.pos[0]).map_or(NO_FRAME, |i| i as i64);
            if c.frame != UNKNOWN && c.frame != f {
                c.add_velocity(v3::sub(vel_of(c.frame), vel_of(f)));
            }
            c.frame = f;
            if f >= 0 {
                let d = delta[f as usize];
                if d != [0.0; 3] {
                    c.translate(d);
                }
            }
        }
        // プレイヤー（ネットの相手も）
        for p in &mut self.players {
            let f = frame_index(&old, p.pos).map_or(NO_FRAME, |i| i as i64);
            if p.frame != UNKNOWN && p.frame != f {
                p.vel = v3::add(p.vel, v3::sub(vel_of(p.frame), vel_of(f)));
            }
            p.frame = f;
            if f >= 0 {
                p.pos = v3::add(p.pos, delta[f as usize]);
            }
        }
    }

    /// 軌道マップの値。player（省略は今の操作の主）が座っていれば乗り物、そうでなければ本人の軌道。
    /// {"bodies": [{"i", "name", "star"（恒星か）, "center", "radius", "soi", "parent", "orbit_r", "axis", "color", "path"}],
    ///  "craft": {"frame", "name", "pos"（中心の天体から）, "vel", "alt", "speed", "a", "e", "ap", "pe"（地表からの高さ。遠点が無ければ null）,
    ///            "period", "t_ap", "t_pe", "inc"（度）, "normal", "pe_dir", "pts", "impact", "escape"} か null, "ref_normal"}
    pub fn orbit_map(&self, player: Option<usize>, n: usize) -> Val {
        let pd = self.planet_data();
        let gs = self.gscale();
        let mut ref_n: Option<V3> = None;
        let mut bodies = vec![];
        for (i, pl) in self.planets.iter().enumerate() {
            let mut d = serde_json::json!({
                "i": i, "name": pl.name, "star": pl.star, "center": v3_val(pd[i].center), "radius": num(pl.radius), "soi": num(pl.soi),
                "color": pl.defn.get("color").cloned().unwrap_or(serde_json::json!([0.6, 0.6, 0.65])),
            });
            let o = d.as_object_mut().unwrap();
            match &pl.orbit {
                Some(orb) if orb.parent < self.planets.len() => {
                    ref_n.get_or_insert(orb.axis);
                    o.insert("parent".into(), Val::from(orb.parent as i64));
                    let r = v3::norm(orb.rel0);
                    o.insert("orbit_r".into(), num(r));
                    o.insert("axis".into(), v3_val(orb.axis));
                    // 公転の円（親の今の中心のまわり）
                    let pc = pd[orb.parent].center;
                    let u = v3::unit(v3::sub(pd[i].center, pc));
                    let w = v3::cross(orb.axis, u);
                    let path: Vec<Val> = (0..=128).map(|k| {
                        let t = std::f64::consts::TAU * k as f64 / 128.0;
                        v3_val(v3::add(pc, v3::add(v3::scl(u, r * t.cos()), v3::scl(w, r * t.sin()))))
                    }).collect();
                    o.insert("path".into(), Val::Array(path));
                }
                _ => {
                    o.insert("parent".into(), Val::from(-1));
                    o.insert("orbit_r".into(), num(0.0));
                    o.insert("axis".into(), Val::Null);
                    o.insert("path".into(), Val::Array(vec![]));
                }
            }
            bodies.push(d);
        }
        let refn = ref_n.unwrap_or([0.0, 1.0, 0.0]);
        let mut out = serde_json::json!({"bodies": bodies, "ref_normal": v3_val(refn), "craft": null});
        if self.planets.is_empty() {
            return out;
        }
        // 乗り物か本人の位置・速度
        let p = &self.players[player.unwrap_or(self.actor).min(self.players.len() - 1)];
        let mut name = p.name.clone();
        let seat_c = p.seated.as_ref().and_then(|s| self.constructs.get(&s.0));
        let (pos, vel) = match seat_c {
            Some(c) => {
                name = c.name.clone();
                (c.center_of_mass(), c.velocity())
            }
            None => (p.pos, p.vel),
        };
        let f = match frame_index(&pd, pos) {
            Some(i) => i,
            None => {
                // 公転しない天体のうち、重力のいちばん強い物
                let mut best = (0usize, -1.0);
                for (i, pl) in self.planets.iter().enumerate() {
                    if pl.orbit.is_some() {
                        continue;
                    }
                    let g = pd[i].gm / v3::norm2(v3::sub(pos, pd[i].center)).max(1.0);
                    if g > best.1 {
                        best = (i, g);
                    }
                }
                best.0
            }
        };
        let PData { center: c0, gm, radius, soi, .. } = pd[f];
        let mu = gs * gm;
        let r = v3::sub(pos, c0);
        let rmax = if soi > 0.0 { soi } else { (v3::norm(r) * 3.0).max(radius * 30.0) };
        let cc = conic(r, vel, mu.max(1e-12), radius, rmax, n);
        let inc = if v3::norm(cc.normal) > 0.5 { v3::dot(cc.normal, refn).clamp(-1.0, 1.0).acos().to_degrees() } else { 90.0 };
        let opt = |x: Option<f64>| x.map_or(Val::Null, num);
        out["craft"] = serde_json::json!({
            "frame": f, "name": name, "pos": v3_val(r), "vel": v3_val(vel), "alt": num(v3::norm(r) - radius), "speed": num(v3::norm(vel)),
            "a": num(cc.a), "e": num(cc.e), "pe": num(cc.rp - radius), "ap": opt(cc.ra.map(|x| x - radius)), "period": opt(cc.period),
            "t_ap": opt(cc.t_ap), "t_pe": opt(cc.t_pe), "inc": num(inc), "normal": v3_val(cc.normal), "pe_dir": v3_val(cc.pdir),
            "pts": cc.pts.iter().map(|q| v3_val(*q)).collect::<Vec<_>>(), "impact": cc.impact, "escape": cc.escape,
        });
        out
    }
}

/// 円錐曲線の軌道要素と、描くための点
#[derive(Debug, Clone)]
pub struct Conic {
    pub a: f64,
    pub e: f64,
    /// 近点・遠点の中心からの距離（遠点は双曲線・放物線なら None）
    pub rp: f64,
    pub ra: Option<f64>,
    pub period: Option<f64>,
    pub t_pe: Option<f64>,
    pub t_ap: Option<f64>,
    /// 軌道面の法線（角運動量の向き）
    pub normal: V3,
    /// 近点の向き
    pub pdir: V3,
    /// 予測の軌道の点（中心からの位置）
    pub pts: Vec<V3>,
    /// 予測の軌道が地表にぶつかる（点の最後が地表）
    pub impact: bool,
    /// 影響圏・描く範囲の外へ出る
    pub escape: bool,
}

fn unit0(a: V3) -> V3 {
    let n = v3::norm(a);
    if n > 1e-300 { v3::scl(a, 1.0 / n) } else { [0.0; 3] }
}

/// 位置 r・速度 v（中心の天体に対して）・mu = G M から軌道を求める。body_r：天体の半径（ぶつかる判定）、rmax：描く範囲
pub fn conic(r: V3, v: V3, mu: f64, body_r: f64, rmax: f64, n: usize) -> Conic {
    use v3::{add, cross, dot, norm, scl, sub};
    let rn = norm(r).max(1e-9);
    let vv = dot(v, v);
    let h = cross(r, v);
    let hn = norm(h);
    let energy = vv / 2.0 - mu / rn;
    let a = if energy.abs() > 1e-300 { -mu / (2.0 * energy) } else { f64::INFINITY };
    let ev = sub(scl(cross(v, h), 1.0 / mu), scl(r, 1.0 / rn));
    let e = norm(ev);
    let n = n.max(16);
    // ほぼまっすぐ上下に動いている（角運動量がほぼ 0）：中心を通る線分
    if hn < 1e-9 * rn * vv.sqrt().max(1e-9) || hn < 1e-6 {
        let u = unit0(r);
        let ra = if energy < 0.0 { Some(mu / -energy) } else { None };
        let top = ra.unwrap_or(rmax).min(rmax);
        let out_ = dot(v, u) >= 0.0;
        // 今の場所から（上がっていれば頂点まで行ってから）地表まで
        let seq: Vec<f64> = if out_ {
            (0..=n / 2).map(|k| rn + (top - rn) * k as f64 / (n / 2) as f64)
                .chain((0..=n / 2).map(|k| top - (top - body_r) * k as f64 / (n / 2) as f64)).collect()
        } else {
            (0..=n).map(|k| rn - (rn - body_r) * k as f64 / n as f64).collect()
        };
        let pts = seq.into_iter().map(|d| scl(u, d)).collect();
        return Conic { a, e: 1.0, rp: 0.0, ra, period: None, t_pe: None, t_ap: None, normal: [0.0; 3], pdir: u, pts,
                       impact: ra.is_some() || !out_, escape: ra.is_none() && out_ };
    }
    let nrm = scl(h, 1.0 / hn);
    let p = hn * hn / mu;
    let pdir = if e > 1e-9 { scl(ev, 1.0 / e) } else { unit0(r) };
    let qdir = cross(nrm, pdir);
    let rp = p / (1.0 + e);
    // 遠点は a(1+e)（e が 1 に近いと p/(1-e) は桁が落ちる）
    let ra = if e < 1.0 && a.is_finite() && a > 0.0 { Some(a * (1.0 + e)) } else { None };
    // 今の真近点角
    let nu0 = dot(r, qdir).atan2(dot(r, pdir));
    let at = |nu: f64| -> V3 {
        let rr = p / (1.0 + e * nu.cos());
        add(scl(pdir, rr * nu.cos()), scl(qdir, rr * nu.sin()))
    };
    let (mut period, mut t_pe, mut t_ap) = (None, None, None);
    if e < 1.0 && a.is_finite() && a > 0.0 {
        let mm = (mu / (a * a * a)).sqrt();
        let tp = std::f64::consts::TAU / mm;
        let ea = 2.0 * (((1.0 - e) / (1.0 + e)).sqrt() * (nu0 / 2.0).tan()).atan();
        let m0 = (ea - e * ea.sin()).rem_euclid(std::f64::consts::TAU);
        period = Some(tp);
        t_pe = Some(((std::f64::consts::TAU - m0) / mm).rem_euclid(tp));
        t_ap = Some(((std::f64::consts::PI - m0) / mm).rem_euclid(tp));
    }
    // 描く範囲：楕円は 1 周（ぶつかるなら、ぶつかる所まで）、双曲線は rmax まで
    let nu_end = if e < 1.0 {
        nu0 + std::f64::consts::TAU
    } else {
        let lim = (-1.0 / e).clamp(-1.0, 1.0).acos() - 1e-6;
        let c = ((p / rmax - 1.0) / e).clamp(-1.0, 1.0);
        c.acos().min(lim)
    };
    let mut pts = vec![];
    let (mut impact, mut escape) = (false, false);
    if nu_end > nu0 {
        let steps = n;
        for k in 0..=steps {
            let nu = nu0 + (nu_end - nu0) * k as f64 / steps as f64;
            let q = at(nu);
            let d = norm(q);
            if d < body_r && k > 0 {
                // 地表の所まで（二分法）
                let (mut lo, mut hi) = (nu0 + (nu_end - nu0) * (k - 1) as f64 / steps as f64, nu);
                for _ in 0..30 {
                    let mid = (lo + hi) / 2.0;
                    if norm(at(mid)) < body_r { hi = mid } else { lo = mid }
                }
                pts.push(at(hi));
                impact = true;
                break;
            }
            if d > rmax {
                escape = true;
                break;
            }
            pts.push(q);
        }
        if e >= 1.0 && !impact {
            escape = true;
        }
    } else {
        escape = true;
    }
    Conic { a, e, rp, ra, period, t_pe, t_ap, normal: nrm, pdir, pts, impact, escape }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn circular_orbit() {
        let mu: f64 = 3.986e14;
        let r: f64 = 7.0e6;
        let v = (mu / r).sqrt();
        let c = conic([r, 0.0, 0.0], [0.0, 0.0, v], mu, 6.37e6, 1e9, 64);
        assert!(c.e < 1e-6);
        assert!((c.rp - r).abs() < 1.0);
        assert!((c.ra.unwrap() - r).abs() < 1.0);
        assert!(!c.impact);
        assert_eq!(c.pts.len(), 65);
    }
    #[test]
    fn suborbital_hits_ground() {
        let mu: f64 = 3.986e14;
        let r = 6.47e6;
        let c = conic([r, 0.0, 0.0], [300.0, 0.0, 2000.0], mu, 6.37e6, 1e9, 128);
        assert!(c.e < 1.0);
        assert!(c.impact);
        assert!(c.rp < 6.37e6);
        assert!(c.ra.unwrap() > r);
        let last = *c.pts.last().unwrap();
        assert!((v3::norm(last) - 6.37e6).abs() < 10.0);
        assert!(c.t_ap.unwrap() < c.t_pe.unwrap());
    }
    #[test]
    fn standing_still_falls() {
        let c = conic([1000.0, 0.0, 0.0], [0.0, 0.0, 0.0], 1e9, 900.0, 1e5, 32);
        assert!(c.impact);
        assert!((c.ra.unwrap() - 1000.0).abs() < 1e-6);
    }
    #[test]
    fn escape_is_hyperbola() {
        let mu: f64 = 3.986e14;
        let r: f64 = 7.0e6;
        let v = (2.0 * mu / r).sqrt() * 1.2;
        let c = conic([r, 0.0, 0.0], [0.0, 0.0, v], mu, 6.37e6, 5e7, 64);
        assert!(c.e > 1.0);
        assert!(c.ra.is_none());
        assert!(c.escape);
    }
}
