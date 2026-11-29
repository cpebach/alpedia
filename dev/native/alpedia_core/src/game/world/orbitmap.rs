//! ワールド：軌道マップの値（A-27）。KSP の軌道図のように、今の位置と速度から決まる軌道（円錐曲線）と、
//! 惑星の今の位置・公転の円を返す。画面（main/client_rs/map_screen.py）が平面に映して描く。
//!
//! 重力は全部の天体の和だが、軌道図は「いちばん効いている天体」1 つのまわりの二体問題として描く（KSP と同じ考え方）。
//! いちばん効いている天体：影響圏（公転する惑星の soi）の中ならその惑星、どの影響圏にも入っていなければ公転しない天体のうち重力の強い物。
//! 影響圏の中の速度は、その惑星に対する速度（orbit.rs）。

use super::space::frame_index;
use super::*;
use crate::game::construct::{con, Construct};
use crate::game::planet::pla;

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

fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n > 1e-300 { scale(a, 1.0 / n) } else { [0.0, 0.0, 0.0] }
}

/// 位置 r・速度 v（中心の天体に対して）・mu = G M から軌道を求める。body_r：天体の半径（ぶつかる判定）、rmax：描く範囲
pub fn conic(r: V3, v: V3, mu: f64, body_r: f64, rmax: f64, n: usize) -> Conic {
    let rn = norm(r).max(1e-9);
    let vv = dot(v, v);
    let h = cross(r, v);
    let hn = norm(h);
    let energy = vv / 2.0 - mu / rn;
    let a = if energy.abs() > 1e-300 { -mu / (2.0 * energy) } else { f64::INFINITY };
    let ev = sub(scale(cross(v, h), 1.0 / mu), scale(r, 1.0 / rn));
    let e = norm(ev);
    let n = n.max(16);
    // ほぼまっすぐ上下に動いている（角運動量がほぼ 0）：中心を通る線分
    if hn < 1e-9 * rn * vv.sqrt().max(1e-9) || hn < 1e-6 {
        let u = unit(r);
        let ra = if energy < 0.0 { Some(mu / -energy) } else { None };
        let top = ra.unwrap_or(rmax).min(rmax);
        let out_ = dot(v, u) >= 0.0;
        let mut pts = vec![];
        // 今の場所から（上がっていれば頂点まで行ってから）地表まで
        let seq: Vec<f64> = if out_ {
            (0..=n / 2).map(|k| rn + (top - rn) * k as f64 / (n / 2) as f64).chain((0..=n / 2).map(|k| top - (top - body_r) * k as f64 / (n / 2) as f64)).collect()
        } else {
            (0..=n).map(|k| rn - (rn - body_r) * k as f64 / n as f64).collect()
        };
        for d in seq {
            pts.push(scale(u, d));
        }
        return Conic { a, e: 1.0, rp: 0.0, ra, period: None, t_pe: None, t_ap: None, normal: [0.0, 0.0, 0.0], pdir: u, pts,
                       impact: ra.is_some() || !out_, escape: ra.is_none() && out_ };
    }
    let nrm = scale(h, 1.0 / hn);
    let p = hn * hn / mu;
    let pdir = if e > 1e-9 { scale(ev, 1.0 / e) } else { unit(r) };
    let qdir = cross(nrm, pdir);
    let rp = p / (1.0 + e);
    // 遠点は a(1+e)（e が 1 に近いと p/(1-e) は桁が落ちる）
    let ra = if e < 1.0 && a.is_finite() && a > 0.0 { Some(a * (1.0 + e)) } else { None };
    // 今の真近点角
    let nu0 = dot(r, qdir).atan2(dot(r, pdir));
    let at = |nu: f64| -> V3 {
        let rr = p / (1.0 + e * nu.cos());
        add(scale(pdir, rr * nu.cos()), scale(qdir, rr * nu.sin()))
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
        // rmax の真近点角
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

fn v3l<'py>(py: Python<'py>, a: V3) -> Bound<'py, PyList> {
    PyList::new_bound(py, a)
}

#[pymethods]
impl World {
    /// 軌道マップの値。player（省略は自分）が座っていれば乗り物、そうでなければ本人の軌道。
    /// {"bodies": [{"i", "name", "center", "radius", "soi", "parent", "orbit_r", "axis", "color", "path"}],
    ///  "craft": {"frame", "name", "pos"（中心の天体から）, "vel", "alt", "speed", "a", "e", "ap", "pe"（地表からの高さ。遠点が無ければ None）,
    ///            "period", "t_ap", "t_pe", "inc"（度。基準の面に対して）, "normal", "pts", "impact", "escape"} か None,
    ///  "ref_normal"（基準の面の法線）}
    #[pyo3(signature = (player=None, n=240))]
    pub(crate) fn orbit_map<'py>(slf: &Bound<'py, Self>, player: Option<&Bound<'py, PyAny>>, n: usize) -> R<Bound<'py, PyDict>> {
        let py = slf.py();
        let out = PyDict::new_bound(py);
        let pd = Self::planet_data(slf)?;
        let gs = Self::gscale(slf)?;
        let pls: Vec<Bound<'_, PyAny>> = Self::g_planets(slf)?.iter()?.collect::<R<_>>()?;
        let mut ref_n: Option<V3> = None;
        let bodies = PyList::empty_bound(py);
        for (i, pl) in pls.iter().enumerate() {
            let b = pla(pl)?.borrow();
            let d = PyDict::new_bound(py);
            d.set_item("i", i)?;
            d.set_item("name", pl.getattr("name")?)?;
            d.set_item("center", v3l(py, pd[i].0))?;
            d.set_item("radius", b.radius)?;
            d.set_item("soi", b.soi)?;
            let col = pl.getattr("defn")?.dget2("color", PyList::new_bound(py, [0.6, 0.6, 0.65]))?;
            d.set_item("color", col)?;
            match b.orbit {
                Some(o) if o.parent < pls.len() => {
                    ref_n.get_or_insert(o.axis);
                    d.set_item("parent", o.parent as i64)?;
                    let r = norm(o.rel0);
                    d.set_item("orbit_r", r)?;
                    d.set_item("axis", v3l(py, o.axis))?;
                    // 公転の円（親の今の中心のまわり）
                    let pc = pd[o.parent].0;
                    let path = PyList::empty_bound(py);
                    let rel = sub(pd[i].0, pc);
                    let u = unit(rel);
                    let w = cross(o.axis, u);
                    for k in 0..=128 {
                        let t = std::f64::consts::TAU * k as f64 / 128.0;
                        path.append(v3l(py, add(pc, add(scale(u, r * t.cos()), scale(w, r * t.sin())))))?;
                    }
                    d.set_item("path", path)?;
                }
                _ => {
                    d.set_item("parent", -1)?;
                    d.set_item("orbit_r", 0.0)?;
                    d.set_item("axis", py.None())?;
                    d.set_item("path", PyList::empty_bound(py))?;
                }
            }
            bodies.append(d)?;
        }
        out.set_item("bodies", bodies)?;
        let refn = ref_n.unwrap_or([0.0, 1.0, 0.0]);
        out.set_item("ref_normal", v3l(py, refn))?;
        out.set_item("craft", py.None())?;
        if pls.is_empty() {
            return Ok(out);
        }
        // 乗り物か本人の位置・速度
        let p = match player { Some(p) if !p.is_none() => p.clone(), _ => Self::g_player(slf)? };
        let s = p.getattr("seated")?;
        let mut name = p.getattr("name").map(|x| x.str().map(|s| s.to_string()).unwrap_or_default()).unwrap_or_default();
        let (pos, vel) = {
            let c = if s.is_truthy()? { Self::g_constructs(slf)?.dget1(s.get_item(0)?)? } else { py.None().into_bound(py) };
            if c.is_truthy()? {
                name = Construct::g_name(con(&c)?)?.str()?.to_string();
                (v3(&Construct::center_of_mass(con(&c)?)?.into_any())?, v3(&Construct::velocity(con(&c)?)?.into_any())?)
            } else {
                let pos = p.getattr("pos")?;
                let vel = p.getattr("vel")?;
                (v3(&pos)?, v3(&vel)?)
            }
        };
        let f = match frame_index(&pd, pos) {
            Some(i) => i,
            None => {
                // 公転しない天体のうち、重力のいちばん強い物
                let mut best = (0usize, -1.0);
                for (i, pl) in pls.iter().enumerate() {
                    if pla(pl)?.borrow().orbit.is_some() {
                        continue;
                    }
                    let q = sub(pos, pd[i].0);
                    let g = pd[i].1 / dot(q, q).max(1.0);
                    if g > best.1 {
                        best = (i, g);
                    }
                }
                best.0
            }
        };
        let (c0, gm, radius, soi, _) = pd[f];
        let mu = gs * gm;
        let r = sub(pos, c0);
        let rmax = if soi > 0.0 { soi } else { (norm(r) * 3.0).max(radius * 30.0) };
        let cc = conic(r, vel, mu.max(1e-12), radius, rmax, n);
        let d = PyDict::new_bound(py);
        d.set_item("frame", f)?;
        d.set_item("name", name)?;
        d.set_item("pos", v3l(py, r))?;
        d.set_item("vel", v3l(py, vel))?;
        d.set_item("alt", norm(r) - radius)?;
        d.set_item("speed", norm(vel))?;
        d.set_item("a", cc.a)?;
        d.set_item("e", cc.e)?;
        d.set_item("pe", cc.rp - radius)?;
        d.set_item("ap", cc.ra.map(|x| x - radius))?;
        d.set_item("period", cc.period)?;
        d.set_item("t_ap", cc.t_ap)?;
        d.set_item("t_pe", cc.t_pe)?;
        let inc = if norm(cc.normal) > 0.5 { dot(cc.normal, refn).clamp(-1.0, 1.0).acos().to_degrees() } else { 90.0 };
        d.set_item("inc", inc)?;
        d.set_item("normal", v3l(py, cc.normal))?;
        d.set_item("pe_dir", v3l(py, cc.pdir))?;
        let pts = PyList::empty_bound(py);
        for q in &cc.pts {
            pts.append(v3l(py, *q))?;
        }
        d.set_item("pts", pts)?;
        d.set_item("impact", cc.impact)?;
        d.set_item("escape", cc.escape)?;
        out.set_item("craft", d)?;
        Ok(out)
    }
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
        assert!((norm(last) - 6.37e6).abs() < 10.0);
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
