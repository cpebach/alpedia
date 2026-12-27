//! ワールド：重力・軌道の値・空気・構築物の出し入れ。担当：ワールド。

use std::collections::HashMap;

use crate::core::construct::edit::Reorient;

/// くっつけるときの向きの揃え方：ボクセルの番号 → 並べ替えと回転
pub type Xform = HashMap<usize, Reorient>;
use super::World;
use crate::core::construct::{Cell, Construct};
use crate::util::v3::{self, V3};
use crate::util::{Val, ValExt};

/// 重力の計算に使う惑星の値
#[derive(Clone, Copy, Debug)]
pub struct PData {
    pub center: V3,
    pub gm: f64,
    pub radius: f64,
    pub soi: f64,
    pub acc: V3,
}

/// 点 p の重力（全部の惑星の和 × gs。公転する惑星の影響圏の中では、その惑星の加速度を引く。body.rs の gravity と同じ）
pub fn grav_at(pd: &[PData], p: V3, gs: f64) -> V3 {
    let mut g = [0.0; 3];
    for x in pd {
        let q = v3::sub(x.center, p);
        let r2 = v3::dot(q, q).max((x.radius * 0.5).powi(2));
        let s = x.gm / (r2 * r2.sqrt());
        g = v3::madd(g, q, s);
    }
    let off = frame_index(pd, p).map_or([0.0; 3], |i| pd[i].acc);
    v3::sub(v3::scl(g, gs), off)
}

/// 点 p がどの公転する惑星の影響圏にあるか（いちばん小さい影響圏）
pub fn frame_index(pd: &[PData], p: V3) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, x) in pd.iter().enumerate() {
        if x.soi > 0.0 && v3::norm2(v3::sub(p, x.center)) < x.soi * x.soi && best.map_or(true, |b| x.soi < pd[b].soi) {
            best = Some(i);
        }
    }
    best
}

/// 軌道の値（orbit_info）
#[derive(Clone, Debug, Default)]
pub struct OrbitInfo {
    pub planet: String,
    pub radius: f64,
    pub altitude: f64,
    pub vertical_speed: f64,
    pub horizontal_speed: f64,
    pub orbital_speed: f64,
    pub apoapsis: f64,
    pub periapsis: f64,
    pub eccentricity: f64,
    pub period: f64,
    pub time_to_apoapsis: f64,
}

impl OrbitInfo {
    /// スクリプトに渡す形（辞書）
    pub fn to_val(&self) -> Val {
        use crate::util::val::num;
        serde_json::json!({
            "planet": self.planet, "radius": num(self.radius), "altitude": num(self.altitude), "vertical_speed": num(self.vertical_speed),
            "horizontal_speed": num(self.horizontal_speed), "orbital_speed": num(self.orbital_speed), "apoapsis": num(self.apoapsis),
            "periapsis": num(self.periapsis), "eccentricity": num(self.eccentricity), "period": num(self.period),
            "time_to_apoapsis": num(self.time_to_apoapsis),
        })
    }
}

impl World {
    /// 重力の倍率（world.json の gravity_scale）
    pub fn gscale(&self) -> f64 {
        self.settings.f("gravity_scale", 1.0)
    }
    /// config の physics
    pub fn phys_cfg(&self) -> &Val {
        static NULL: Val = Val::Null;
        self.cfg.get("physics").unwrap_or(&NULL)
    }

    pub fn planet_data(&self) -> Vec<PData> {
        self.planets.iter().map(|p| PData { center: p.center, gm: p.gm, radius: p.radius, soi: p.soi, acc: p.oacc }).collect()
    }

    /// 点 p の重力
    pub fn gravity(&self, p: V3) -> V3 {
        grav_at(&self.planet_data(), p, self.gscale())
    }
    /// 点の並びの重力
    pub fn gravity_many(&self, p: &[V3]) -> Vec<V3> {
        let pd = self.planet_data();
        let gs = self.gscale();
        p.iter().map(|q| grav_at(&pd, *q, gs)).collect()
    }

    /// いちばん効いている（表面からの距離 / √gm がいちばん小さい）惑星の番号
    pub fn nearest_planet(&self, p: V3) -> Option<usize> {
        let mut best = None;
        let mut bd = 1e300;
        for (i, pl) in self.planets.iter().enumerate() {
            if pl.star {
                continue;
            }
            let d = (v3::dist(p, pl.center) - pl.radius) / pl.gm.max(1e-9).sqrt();
            if d < bd {
                best = Some(i);
                bd = d;
            }
        }
        best
    }

    /// 最寄り惑星に対する軌道要素（二体問題の近似）
    pub fn orbit_info(&self, pos: V3, vel: V3) -> Option<OrbitInfo> {
        let pl = &self.planets[self.nearest_planet(pos)?];
        let mu = pl.gm * self.gscale();
        let rad = pl.radius;
        let r = v3::sub(pos, pl.center);
        let rn = v3::norm(r);
        let up = v3::scl(r, 1.0 / rn.max(1e-12));
        let vr = v3::dot(vel, up);
        let vh = v3::norm(v3::sub(vel, v3::scl(up, vr)));
        let inf = f64::INFINITY;
        let mut o = OrbitInfo {
            planet: pl.name.clone(), radius: rad, altitude: rn - rad, vertical_speed: vr, horizontal_speed: vh,
            orbital_speed: if mu > 0.0 { (mu / rn).sqrt() } else { 0.0 }, apoapsis: inf, periapsis: rn - rad, eccentricity: 1.0,
            period: inf, time_to_apoapsis: inf,
        };
        if mu <= 0.0 {
            return Some(o);
        }
        let energy = v3::dot(vel, vel) / 2.0 - mu / rn;
        let h = v3::norm(v3::cross(r, vel));
        let e = (1.0 + 2.0 * energy * h * h / (mu * mu)).max(0.0).sqrt();
        o.eccentricity = e;
        if energy < 0.0 {
            let a = -mu / (2.0 * energy);
            o.apoapsis = a * (1.0 + e) - rad;
            o.periapsis = a * (1.0 - e) - rad;
            o.period = std::f64::consts::TAU * (a.powi(3) / mu).sqrt();
            if e > 1e-6 {
                // 真近点角から遠点までの時間
                let cos_e = ((1.0 - rn / a) / e).clamp(-1.0, 1.0);
                let mut ea = cos_e.acos();
                if vr < 0.0 {
                    ea = std::f64::consts::TAU - ea;
                }
                let m = ea - e * ea.sin();
                let n = (mu / a.powi(3)).sqrt();
                o.time_to_apoapsis = (std::f64::consts::PI - m).rem_euclid(std::f64::consts::TAU) / n;
            }
        } else {
            o.periapsis = (h * h / mu) / (1.0 + e) - rad;
        }
        Some(o)
    }

    /// 点 p の空気の密度（地表 101.3 kPa を 1。高さ（半径の 1/4、30 m 以上ごと）で 1/e、上の端で 0。全部の惑星の和。A-01 のジェット用）
    pub fn air_at(&self, p: V3) -> f64 {
        let mut a = 0.0;
        for pl in &self.planets {
            let kpa = pl.defn.get("atmosphere_pressure").and_then(crate::util::val::as_f64).unwrap_or(101.3);
            if kpa <= 0.0 {
                continue;
            }
            let alt = (v3::dist(p, pl.center) - pl.radius).max(0.0);
            let h = (pl.radius * 0.25).max(30.0);
            a += kpa / 101.3 * crate::phys::body::air_frac(alt, h);
        }
        a
    }

    // --- アクチュエーター用 ---
    /// アクチュエーター i の出力面の結合を外し、分かれた部分を別の構築物にする
    pub fn actuator_detach(&mut self, cid: &str, i: usize) -> bool {
        let Some(c) = self.constructs.get_mut(cid) else { return false };
        if !crate::core::actuator::act_cmd_detach(c, i) {
            return false;
        }
        let parts = c.split();
        c.wake(false);
        for mut part in parts {
            part.wake(false);
            self.add_part(cid, part);
        }
        true
    }

    /// other を cid に取り込む（座っているプレイヤーの参照も付け替える）。片方だけがアンカーで固定されているときは
    /// 固定されていない側を、固定されている側の格子の位置に合わせる
    pub fn merge_constructs(&mut self, cid: &str, other_id: &str, cell_map: &HashMap<Cell, Cell>, xform: Option<&Xform>) -> Result<(), String> {
        if cid == other_id {
            return Err("同じ構築物どうしは結合できません".into());
        }
        let other = self.constructs.shift_remove(other_id).ok_or_else(|| format!("構築物 {other_id} がありません"))?;
        let settle_t = self.phys_cfg().f("merge_settle_time", 1.0);
        let Some(c) = self.constructs.get_mut(cid) else {
            self.constructs.insert(other_id.to_string(), other);
            return Err(format!("構築物 {cid} がありません"));
        };
        let n0 = c.n();
        let ca = c.anchored();
        let oa = other.anchored();
        let oname = other.name.clone();
        c.absorb(other, cell_map, xform)?;
        if ca != oa {
            let n1 = c.n();
            let k: Vec<usize> = if ca { (0..n0).collect() } else { (n0..n1).collect() };
            c.snap_to_lattice(&k);
        }
        // 結合した直後は、めり込みの押し出しで吹き飛ばないように、しばらく速さの変化をおさえる
        c.settle = c.settle.max(settle_t);
        let cname = c.name.clone();
        for p in &mut self.players {
            if let Some((sid, cell)) = &p.seated {
                if sid == other_id {
                    let nc = cell_map.get(cell).copied().unwrap_or(*cell);
                    p.seated = Some((cid.to_string(), nc));
                }
            }
        }
        log::info!(target: "world", "構築物を結合: {cname} ← {oname}");
        Ok(())
    }

    /// 誰かが座っている構築物か
    pub fn seated_in(&self, cid: &str) -> bool {
        self.players.iter().any(|p| p.seated.as_ref().map_or(false, |s| s.0 == cid))
    }

    /// cid から分かれた部分を足す。操縦席がその中にあれば、座っている人も一緒に移す（前は席から放り出された。X-76）。
    /// 名前は、操縦席のある方が元の名前を継ぐ
    pub fn add_part(&mut self, cid: &str, mut part: Construct) -> String {
        for p in &mut self.players {
            if let Some((sid, cell)) = &mut p.seated {
                if sid == cid && part.index.contains_key(cell) {
                    *sid = part.id.clone();
                }
            }
        }
        if !part.dev_ids(Some("seat")).is_empty() {
            if let Some(c) = self.constructs.get_mut(cid) {
                if c.dev_ids(Some("seat")).is_empty() {
                    std::mem::swap(&mut c.name, &mut part.name);
                }
            }
        }
        self.add_construct(part)
    }

    /// 構築物を足す（id を返す）
    pub fn add_construct(&mut self, c: Construct) -> String {
        let id = c.id.clone();
        self.constructs.insert(id.clone(), c);
        id
    }
}
