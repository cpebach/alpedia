//! 惑星（main/planet.py の Planet、main/terrain_earth.py の EarthPlanet）。
//! 地形の距離場そのものは lib.rs の PlanetShape。ここは惑星の値・鉱床・色・地球型の池と洞窟の生成。

use crate::game::PyDictOps;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

use super::construct::{arr, cross, dot, fv, iarr, norm, opt, sub, v3, v3s, R, V3};
use super::imp;

const SPAWN_DIR: V3 = [0.0, 1.0, 0.0];

fn core(py: Python<'_>) -> R<Bound<'_, PyModule>> {
    imp(py, "alpedia_core")
}
fn np(py: Python<'_>) -> R<Bound<'_, PyModule>> {
    imp(py, "numpy")
}
fn rows3<'py>(py: Python<'py>, v: &[V3]) -> R<Bound<'py, PyAny>> {
    super::construct::a3(py, v)
}
fn shape_of(o: &Bound<'_, PyAny>) -> R<Vec<usize>> {
    np(o.py())?.call_method1("shape", (o,))?.extract()
}
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn unit(v: V3) -> V3 {
    let l = norm(v);
    [v[0] / l, v[1] / l, v[2] / l]
}

/// np.cross より速い外積（(N,3) と (N,3) / (3,) の組み合わせ）
#[pyfunction]
pub fn planet_fcross<'py>(py: Python<'py>, a: &Bound<'py, PyAny>, b: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
    let (sa, sb) = (shape_of(a)?, shape_of(b)?);
    let (va, vb) = (v3s(a)?, v3s(b)?);
    let n = va.len().max(vb.len());
    let out: Vec<V3> = (0..n).map(|i| cross(va[if va.len() == 1 { 0 } else { i }], vb[if vb.len() == 1 { 0 } else { i }])).collect();
    let sh = if sa.len() >= sb.len() { sa } else { sb };
    arr(py, out.into_iter().flatten().collect(), &sh)
}

fn noise_of<'py>(py: Python<'py>, p: &Bound<'py, PyAny>, seed: i64, octaves: i64) -> R<Bound<'py, PyAny>> {
    let a = crate::game::construct::as_f64(&p)?;
    let sh = shape_of(&a)?;
    let q = crate::game::construct::contig(&a.call_method1("reshape", (-1, 3))?)?;
    let out = core(py)?.call_method1("noise", (q, seed, octaves))?;
    out.call_method1("reshape", (PyTuple::new_bound(py, &sh[..sh.len() - 1]),))
}
/// p: (..., 3) → (...) 0..1 の値ノイズ
#[pyfunction]
#[pyo3(signature = (p, seed=0))]
pub fn planet_value_noise<'py>(py: Python<'py>, p: &Bound<'py, PyAny>, seed: i64) -> R<Bound<'py, PyAny>> {
    noise_of(py, p, seed, 0)
}
/// 値ノイズを octaves 段重ねたもの（0..1）
#[pyfunction]
#[pyo3(signature = (p, seed=0, octaves=3))]
pub fn planet_fbm<'py>(py: Python<'py>, p: &Bound<'py, PyAny>, seed: i64, octaves: i64) -> R<Bound<'py, PyAny>> {
    noise_of(py, p, seed, octaves)
}
#[pyfunction]
pub fn planet_smoothstep<'py>(py: Python<'py>, a: f64, b: f64, x: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
    if let Ok(v) = x.extract::<f64>() {
        if !x.hasattr("shape")? {
            return Ok(ss(a, b, v).into_py(py).into_bound(py));
        }
    }
    let a_ = crate::game::construct::as_f64(&x)?;
    let sh = shape_of(&a_)?;
    let v: Vec<f64> = fv(&a_)?.into_iter().map(|t| ss(a, b, t)).collect();
    arr(py, v, &sh)
}

/// 定義の "terrain" に応じた惑星を作る（sphere = 球体、earth = 山・洞窟・水のある地球型）
#[pyfunction]
#[pyo3(signature = (pdef, position, overrides=None))]
pub fn planet_make<'py>(py: Python<'py>, pdef: &Bound<'py, PyAny>, position: &Bound<'py, PyAny>, overrides: Option<&Bound<'py, PyAny>>)
    -> R<Bound<'py, PyAny>> {
    let d = merged(py, pdef, overrides)?;
    let ov: PyObject = overrides.map(|o| o.clone().unbind()).unwrap_or_else(|| py.None());
    if d.dget1("terrain")?.eq("earth")? {
        return imp(py, "main.terrain_earth")?.getattr("EarthPlanet")?.call1((pdef, position, ov));
    }
    imp(py, "main.planet")?.getattr("Planet")?.call1((pdef, position, ov))
}

fn merged<'py>(py: Python<'py>, pdef: &Bound<'py, PyAny>, overrides: Option<&Bound<'py, PyAny>>) -> R<Bound<'py, PyDict>> {
    let d = PyDict::new_bound(py);
    d.update(pdef.downcast::<PyDict>()?.as_mapping())?;
    if let Some(o) = overrides {
        if o.is_truthy()? {
            d.update(o.downcast::<PyDict>()?.as_mapping())?;
        }
    }
    Ok(d)
}

/// Python の値として持っている物を Planet として型つきで見る（違う物ならエラー）
#[inline]
pub fn pla<'a, 'py>(o: &'a Bound<'py, PyAny>) -> PyResult<&'a Bound<'py, Planet>> {
    Ok(o.downcast::<Planet>()?)
}

#[pyclass(module = "alpedia_core", subclass, dict)]
pub struct Planet {
    #[pyo3(get, set)]
    pub defn: PyObject,
    #[pyo3(get, set)]
    pub id: PyObject,
    #[pyo3(get, set)]
    pub name: PyObject,
    #[pyo3(get, set)]
    pub center: PyObject,
    #[pyo3(get, set)]
    pub radius: f64,
    #[pyo3(get, set)]
    pub gm: f64,
    #[pyo3(get, set)]
    pub amp: f64,
    #[pyo3(get, set)]
    pub freq: f64,
    #[pyo3(get, set)]
    pub seed: i64,
    #[pyo3(get, set)]
    pub craters: PyObject,
    #[pyo3(get, set)]
    pub version: i64,
    #[pyo3(get, set)]
    pub bound: f64,
    #[pyo3(get, set)]
    pub lipschitz: f64,
    nat: Option<PyObject>,
    nat_ncr: i64,
    /// 掘削跡ごとの、満ちる水面（目標）と今の水面の半径（-inf は水なし）。掘削跡の数が変わったら目標を計算し直す
    flood_target: Vec<f64>,
    flood_now: Vec<f64>,
    flood_ncr: i64,
    flood_acc: f64,
    /// 公転（L-08）：基準の時刻の中心・公転の値（公転しなければ None）・今の速度と加速度・影響圏の半径（公転しなければ 0）
    pub center0: V3,
    pub orbit: Option<Orbit>,
    pub ovel: V3,
    pub oacc: V3,
    pub soi: f64,
}

/// 円軌道の公転。親（planets の番号）のまわりを、axis を軸に右回りに角速度 omega で回る。t0 のとき親から rel0 の所
#[derive(Clone, Copy, Debug)]
pub struct Orbit {
    pub parent: usize,
    pub axis: V3,
    pub omega: f64,
    pub t0: f64,
    pub rel0: V3,
}

impl Orbit {
    /// 時刻 t の (親からの位置, 親に対する速度, 親に対する加速度)
    pub fn at(&self, t: f64) -> (V3, V3, V3) {
        let th = self.omega * (t - self.t0);
        let (s, c) = th.sin_cos();
        let k = self.axis;
        let v = self.rel0;
        let kxv = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]];
        let kd = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
        let mut r = [0.0; 3];
        for a in 0..3 {
            r[a] = v[a] * c + kxv[a] * s + k[a] * kd * (1.0 - c);
        }
        let w = [k[0] * self.omega, k[1] * self.omega, k[2] * self.omega];
        let vel = [w[1] * r[2] - w[2] * r[1], w[2] * r[0] - w[0] * r[2], w[0] * r[1] - w[1] * r[0]];
        let o2 = self.omega * self.omega;
        (r, vel, [-r[0] * o2, -r[1] * o2, -r[2] * o2])
    }
}

/// 惑星の定義の火山のいちばん高い高さ（外側の球を広げる分。火山が無ければ 0）
fn volcano_top(d: &Bound<'_, PyAny>) -> R<f64> {
    let v = d.dget1("volcanoes")?;
    if v.is_none() || v.dget2("count", 0)?.extract::<i64>()? <= 0 {
        return Ok(0.0);
    }
    let h = v.dget1("height")?;
    Ok(if h.is_none() { 300.0 } else { h.extract::<Vec<f64>>()?.into_iter().fold(0.0, f64::max) })
}

impl Planet {
    fn defn_of<'py>(b: &Self, py: Python<'py>) -> Bound<'py, PyAny> {
        b.defn.clone_ref(py).into_bound(py)
    }

    fn base(py: Python<'_>, pdef: &Bound<'_, PyAny>, position: &Bound<'_, PyAny>, overrides: Option<&Bound<'_, PyAny>>, lip: f64) -> R<Self> {
        let d = merged(py, pdef, overrides)?;
        let f = |k: &str| -> R<f64> { d.get_item(k)?.ok_or_else(|| pyo3::exceptions::PyKeyError::new_err(k.to_string()))?.extract() };
        let id = d.get_item("id")?.ok_or_else(|| pyo3::exceptions::PyKeyError::new_err("id"))?;
        let radius = f("radius")?;
        let amp = f("noise_amp")?;
        let lipschitz = match d.get_item("lipschitz")? { Some(v) => v.extract()?, None => lip };
        let vol_top = volcano_top(d.as_any())?;
        Ok(Planet {
            name: d.dget2("name", &id)?.unbind(),
            id: id.unbind(),
            center: super::construct::a1(py, v3(position)?).unbind(),
            radius, gm: f("surface_gravity")? * radius.powf(2.0), amp, freq: f("noise_freq")?,
            seed: d.get_item("seed")?.ok_or_else(|| pyo3::exceptions::PyKeyError::new_err("seed"))?.call_method0("__int__")?.extract()?,
            craters: PyList::empty_bound(py).into_any().unbind(),
            version: 0, bound: radius + amp * 1.5 + 2.0 + vol_top, lipschitz,
            defn: d.into_any().unbind(), nat: None, nat_ncr: -1,
            flood_target: Vec::new(), flood_now: Vec::new(), flood_ncr: -1, flood_acc: 0.0,
            center0: v3(position)?, orbit: None, ovel: [0.0; 3], oacc: [0.0; 3], soi: 0.0,
        })
    }
    /// 中心を c に動かす（中心の配列はその場で書き換える。Rust の地形にも渡す）
    pub(crate) fn move_center(slf: &Bound<'_, Self>, c: V3) -> R<()> {
        let py = slf.py();
        let a = slf.borrow().center.clone_ref(py).into_bound(py);
        if !super::construct::with_rw(&a, |s| s[..3].copy_from_slice(&c))? {
            slf.borrow_mut().center = super::construct::a1(py, c).unbind();
        }
        let nat = slf.borrow().nat.as_ref().map(|n| n.clone_ref(py));
        if let Some(n) = nat {
            n.bind(py).call_method1("set_center", (c.to_vec(),))?;
        }
        Ok(())
    }
    fn ctr(slf: &Bound<'_, Self>) -> R<V3> {
        let py = slf.py();
        let c = slf.borrow().center.clone_ref(py);
        v3(c.bind(py))
    }
    fn dirs_of(p: &[V3], c: V3) -> (Vec<V3>, Vec<f64>) {
        let mut d = Vec::with_capacity(p.len());
        let mut r = Vec::with_capacity(p.len());
        for q in p {
            let v = sub(*q, c);
            let l = norm(v);
            let m = l.max(1e-9);
            d.push([v[0] / m, v[1] / m, v[2] / m]);
            r.push(l);
        }
        (d, r)
    }
    fn sample_v(slf: &Bound<'_, Self>, dirs: &[V3]) -> R<Vec<[f64; 2]>> {
        let py = slf.py();
        let s = Self::_nat(slf)?.call_method1("sample", (rows3(py, dirs)?,))?;
        Ok(fv(&s)?.chunks_exact(2).map(|x| [x[0], x[1]]).collect())
    }
    fn defn<'py>(slf: &Bound<'py, Self>) -> Bound<'py, PyAny> {
        slf.borrow().defn.clone_ref(slf.py()).into_bound(slf.py())
    }
    /// 鉱床の重み：[(定義, 重み)]
    fn deposit_weights<'py>(slf: &Bound<'py, Self>, dirs: &[V3], h: &[f64]) -> R<Vec<(Bound<'py, PyAny>, Vec<f64>)>> {
        let py = slf.py();
        let seed = slf.borrow().seed;
        let mut out = vec![];
        let deps = Self::defn(slf).dget2("deposits", PyList::empty_bound(py))?;
        for (k, dep) in deps.iter()?.enumerate() {
            let dep = dep?;
            let g = |key: &str, dflt: f64| -> R<f64> { dep.dget2(key, dflt)?.extract() };
            let th = g("threshold", 0.6)?;
            let fr = g("freq", 40.0)?;
            let add_k = 13.0 * k as f64;
            let pts: Vec<V3> = dirs.iter().map(|d| [d[0] * fr + 17.0 + add_k, d[1] * fr + 17.0 + add_k, d[2] * fr + 17.0 + add_k]).collect();
            let ds: i64 = dep.dget2("seed", 50 + k as i64)?.call_method0("__int__")?.extract()?;
            let n = fv(&core(py)?.call_method1("noise", (rows3(py, &pts)?, seed + ds, 3))?)?;
            let mut w: Vec<f64> = n.iter().map(|x| ss(th, th + 0.035, *x)).collect();
            let mh = dep.dget1("min_height")?;
            if !mh.is_none() {
                let mh: f64 = mh.extract()?;
                for (wi, hi) in w.iter_mut().zip(h) {
                    *wi *= ss(mh - 2.0, mh + 2.0, *hi);
                }
            }
            // 火口とそのまわりにも（ノイズのしきい値を下げて、まだらに。A-13）
            if dep.dget2("near_volcano", false)?.is_truthy()? {
                let vp = Self::volcano_paint_v(slf, dirs)?;
                let vth = g("volcano_threshold", 0.5)?;
                for (q, wi) in w.iter_mut().enumerate() {
                    *wi = wi.max(ss(vth, vth + 0.05, n[q]) * vp[q][0]);
                }
            }
            out.push((dep, w));
        }
        Ok(out)
    }
    /// 火山の地面 [(硫黄の出やすさ, 黒い岩, 溶岩)]（火山の無い惑星は空でなく 0）
    fn volcano_paint_v(slf: &Bound<'_, Self>, dirs: &[V3]) -> R<Vec<[f64; 3]>> {
        let nat = Self::_nat(slf)?;
        let ps = nat.downcast::<crate::PlanetShape>()?.get();
        if ps.shape.volcanoes.get().map(|v| v.is_empty()).unwrap_or(true) {
            return Ok(vec![[0.0; 3]; dirs.len()]);
        }
        Ok(dirs.iter().map(|d| ps.shape.volcano_paint(*d)).collect())
    }
    fn tint(slf: &Bound<'_, Self>, dirs: &[V3], h: &[f64], mut col: Vec<V3>) -> R<Vec<V3>> {
        // 火山の黒い岩と、火口の底の溶岩（赤く光る）
        let vp = Self::volcano_paint_v(slf, dirs)?;
        const BASALT: V3 = [0.2, 0.18, 0.18];
        const LAVA: V3 = [0.95, 0.35, 0.08];
        for (cl, p) in col.iter_mut().zip(&vp) {
            let (rk, lv) = (p[1] * 0.85, p[2]);
            for a in 0..3 {
                cl[a] = cl[a] * (1.0 - rk) + BASALT[a] * rk;
                cl[a] = cl[a] * (1.0 - lv) + LAVA[a] * lv;
            }
        }
        for (dep, w) in Self::deposit_weights(slf, dirs, h)? {
            if dep.contains("color")? {
                let c = v3(&dep.get_item("color")?)?;
                let st: f64 = dep.dget2("strength", 0.85)?.extract()?;
                for (q, cl) in col.iter_mut().enumerate() {
                    let wq = w[q] * st;
                    for a in 0..3 {
                        cl[a] = cl[a] * (1.0 - wq) + c[a] * wq;
                    }
                }
            }
        }
        Ok(col)
    }
    fn base_col(slf: &Bound<'_, Self>, n: usize) -> R<Vec<V3>> {
        let c = v3(&Self::defn(slf).get_item("color")?)?;
        Ok(vec![c; n])
    }
    /// 舗装（MOD の街・道）の色を混ぜる
    /// coarse：遠景（点がメッシュの格子に並ぶ）。となりの点との間隔だけ細い道をぼかす
    pub(crate) fn pave_tint(slf: &Bound<'_, Self>, d: &[V3], mut col: Vec<V3>, coarse: bool) -> R<Vec<V3>> {
        let nat = Self::_nat(slf)?;
        let ps = nat.downcast::<crate::PlanetShape>()?.get();
        if ps.shape.paving.read().unwrap().is_empty() {
            return Ok(col);
        }
        let rad = ps.shape.radius;
        let gap = |i: usize, j: usize| -> f64 { let a = d[i]; let b = d[j]; ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() * rad };
        let n = d.len();
        let blurs: Vec<f64> = (0..n).map(|i| if coarse && n > 1 {
            let a = if i > 0 { gap(i, i - 1) } else { f64::INFINITY };
            let b = if i + 1 < n { gap(i, i + 1) } else { f64::INFINITY };
            a.min(b)
        } else { 0.0 }).collect();
        let pv = ps.shape.pave_many(d, &blurs);           // 鍵は 1 回・並列（A-27）
        for ((rgb, w), c) in pv.into_iter().zip(col.iter_mut()) {
            if w > 0.0 {
                for k in 0..3 {
                    c[k] = c[k] * (1.0 - w) + rgb[k] * w;
                }
            }
        }
        Ok(col)
    }
}

#[pymethods]
impl Planet {
    #[new]
    #[pyo3(signature = (pdef, position, overrides=None))]
    fn new(py: Python<'_>, pdef: &Bound<'_, PyAny>, position: &Bound<'_, PyAny>, overrides: Option<&Bound<'_, PyAny>>) -> R<Self> {
        Self::base(py, pdef, position, overrides, 0.8)
    }
    #[classattr]
    const TILE: i64 = 32;
    #[classattr]
    const RES: f64 = 0.25;
    #[getter]
    fn has_water(&self) -> bool {
        false
    }
    #[getter]
    fn has_caves(slf: &Bound<'_, Self>) -> R<bool> {
        Self::_nat(slf)?.call_method0("has_bores")?.extract()
    }

    /// Rust 側に渡す地形の値：(radius, amp, freq, seed, earth の dict か None)
    fn _native_params(slf: &Bound<'_, Self>) -> (f64, f64, f64, i64, Option<PyObject>) {
        let b = slf.borrow();
        (b.radius, b.amp, b.freq, b.seed, None)
    }
    /// Rust の地形。掘削跡が増えていたら渡し直す
    pub(crate) fn _nat<'py>(slf: &Bound<'py, Self>) -> R<Bound<'py, PyAny>> {
        let py = slf.py();
        let has = slf.borrow().nat.is_some();
        if !has {
            let p = slf.call_method0("_native_params")?;
            let c = Self::ctr(slf)?;
            let s = core(py)?.getattr("PlanetShape")?.call1((p.get_item(0)?, p.get_item(1)?, p.get_item(2)?,
                p.get_item(3)?.call_method0("__int__")?, c.to_vec(), p.get_item(4)?))?;
            // 火山（A-13）：惑星の定義の "volcanoes" = {"count", "radius": [最小, 最大], "height": [最小, 最大], "crater", "depth"}
            let vd = Self::defn(slf).dget1("volcanoes")?;
            if !vd.is_none() {
                let g2 = |k: &str, dflt: (f64, f64)| -> R<(f64, f64)> {
                    let v = vd.dget1(k)?;
                    if v.is_none() { return Ok(dflt); }
                    let x: Vec<f64> = v.extract()?;
                    Ok((x[0], *x.get(1).unwrap_or(&x[0])))
                };
                let n: usize = vd.dget2("count", 0)?.extract()?;
                if n > 0 {
                    s.call_method1("make_volcanoes", (n, g2("radius", (800.0, 1500.0))?, g2("height", (150.0, 300.0))?,
                                                      vd.dget2("crater", 0.16)?.extract::<f64>()?, vd.dget2("depth", 0.22)?.extract::<f64>()?))?;
                }
            }
            // 洞窟の飾り（A-40。地球型だけ）
            if let Ok(dc) = slf.getattr("_cave_deco") {
                if !dc.is_none() {
                    s.call_method1("set_cave_deco", (dc.get_item(0)?, dc.get_item(1)?, dc.get_item(2)?))?;
                }
            }
            let mut b = slf.borrow_mut();
            b.nat = Some(s.unbind());
            b.nat_ncr = -1;
            b.flood_ncr = -1;          // 作り直した地形には水の満ちた穴も渡し直す
        }
        let s = slf.borrow().nat.as_ref().unwrap().clone_ref(py).into_bound(py);
        let cr = slf.borrow().craters.clone_ref(py).into_bound(py);
        let n = cr.len()? as i64;
        if slf.borrow().nat_ncr != n {
            let a = crate::game::construct::as_f64(&cr)?.call_method1("reshape", (-1, 4))?;
            s.call_method1("set_craters", (crate::game::construct::contig(&a)?,))?;
            slf.borrow_mut().nat_ncr = n;
        }
        Ok(s)
    }
    /// 掘った穴の水：掘削跡が増えたら、どこまで水が満ちるかを計算し直し、今の水面を毎秒 1 m ずつ上げる。
    /// 読み込んだときの穴は、はじめから満ちた状態。水面が変わったら（0.25 秒ごとに）version を上げて描き直させる
    pub(crate) fn update_water(slf: &Bound<'_, Self>, dt: f64) -> R<bool> {
        let py = slf.py();
        if !slf.getattr("has_water")?.is_truthy()? {
            return Ok(false);
        }
        let nat = Self::_nat(slf)?;
        let n = slf.borrow().craters.bind(py).len()? as i64;
        let mut changed = false;
        if slf.borrow().flood_ncr != n {
            let tg: Vec<f64> = nat.call_method0("flood_targets")?.extract()?;
            let cr: Vec<Vec<f64>> = slf.borrow().craters.bind(py).extract()?;
            let mut b = slf.borrow_mut();
            let first = b.flood_ncr < 0 && b.flood_now.is_empty();
            let old = b.flood_now.clone();
            b.flood_now = (0..tg.len())
                .map(|i| {
                    if !tg[i].is_finite() {
                        f64::NEG_INFINITY
                    } else if first {
                        tg[i]
                    } else if i < old.len() && old[i].is_finite() {
                        old[i].min(tg[i])
                    } else {
                        // 新しく水が来た穴：底から満ちる
                        let c = &cr[i];
                        ((c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() - c[3]).min(tg[i])
                    }
                })
                .collect();
            b.flood_target = tg;
            b.flood_ncr = n;
            changed = true;
        }
        {
            let mut b = slf.borrow_mut();
            let (tg, now) = (b.flood_target.clone(), &mut b.flood_now);
            for i in 0..now.len().min(tg.len()) {
                if now[i].is_finite() && now[i] < tg[i] {
                    now[i] = (now[i] + dt).min(tg[i]);
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(false);
        }
        let fl = Self::floods_now(slf)?;
        let flat: Vec<f64> = fl.iter().flatten().copied().collect();
        nat.call_method1("set_floods", (crate::game::construct::contig(&super::construct::arr(py, flat, &[fl.len() * 5])?)?,))?;
        let mut b = slf.borrow_mut();
        b.flood_acc += dt;
        let filling = b.flood_now.iter().zip(b.flood_target.iter()).any(|(a, t)| a.is_finite() && a < t);
        if b.flood_acc >= 0.25 || !filling {
            b.flood_acc = 0.0;
            b.version += 1;
        }
        Ok(true)
    }
    /// 水の満ちた掘削跡 [[x, y, z, 半径, 水面の半径]]（惑星ローカル。描画・水深に使う）
    #[getter]
    fn floods_now(slf: &Bound<'_, Self>) -> R<Vec<[f64; 5]>> {
        let py = slf.py();
        let cr: Vec<Vec<f64>> = slf.borrow().craters.bind(py).extract()?;
        let b = slf.borrow();
        Ok(cr.iter().zip(b.flood_now.iter()).filter(|(c, l)| l.is_finite() && c.len() >= 4)
            .map(|(c, l)| [c[0], c[1], c[2], c[3], *l]).collect())
    }

    /// 単位方向 (N,3) における地表半径（ノイズを直接計算）
    pub(crate) fn surface_radius_exact<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        Self::_nat(slf)?.call_method1("surface_radius_exact", (rows3(slf.py(), &v3s(dirs)?)?,))
    }
    /// キューブマップ状のタイルにキャッシュした値（地表半径・水面半径）を双線形補間
    pub(crate) fn _sample<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        Self::_nat(slf)?.call_method1("sample", (rows3(slf.py(), &v3s(dirs)?)?,))
    }
    pub(crate) fn surface_radius<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let v: Vec<f64> = Self::sample_v(slf, &v3s(dirs)?)?.iter().map(|x| x[0]).collect();
        let n = v.len();
        arr(slf.py(), v, &[n])
    }
    /// 水面の半径（水が無い所は 0）
    fn water_radius<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let v: Vec<f64> = Self::sample_v(slf, &v3s(dirs)?)?.iter().map(|x| x[1]).collect();
        let n = v.len();
        arr(slf.py(), v, &[n])
    }
    /// タイルに保存する値 (N,2)：地表半径・水面半径（補間しない値）
    fn _tile_values<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        Self::_nat(slf)?.call_method1("tile_values", (rows3(slf.py(), &v3s(dirs)?)?,))
    }
    /// 遠景用：半径と色
    pub(crate) fn far_samples<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyTuple>> {
        let py = slf.py();
        let r = Self::surface_radius_exact(slf, dirs)?;
        let d = v3s(dirs)?;
        let rad = slf.borrow().radius;
        let h: Vec<f64> = fv(&r)?.iter().map(|x| x - rad).collect();
        let col = Self::tint(slf, &d, &h, Self::base_col(slf, d.len())?)?;
        let col = Self::pave_tint(slf, &d, col, true)?;
        Ok(PyTuple::new_bound(py, [r, rows3(py, &col)?]))
    }
    /// 近景の地表の色（頂点ごと）
    pub(crate) fn surface_color<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>, r: &Bound<'py, PyAny>, normals: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let _ = normals;
        let d = v3s(dirs)?;
        let rad = slf.borrow().radius;
        let h: Vec<f64> = fv(r)?.iter().map(|x| x - rad).collect();
        let col = Self::tint(slf, &d, &h, Self::base_col(slf, d.len())?)?;
        let col = Self::pave_tint(slf, &d, col, false)?;
        rows3(slf.py(), &col)
    }
    fn _deposit_weights<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>, h: &Bound<'py, PyAny>) -> R<Bound<'py, PyList>> {
        let py = slf.py();
        let out = PyList::empty_bound(py);
        for (dep, w) in Self::deposit_weights(slf, &v3s(dirs)?, &fv(h)?)? {
            let n = w.len();
            out.append((dep, arr(py, w, &[n])?))?;
        }
        Ok(out)
    }
    fn deposit_tint<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>, h: &Bound<'py, PyAny>, col: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let c = Self::tint(slf, &v3s(dirs)?, &fv(h)?, v3s(col)?)?;
        rows3(slf.py(), &c)
    }
    /// 地中（掘った穴・洞窟の壁）の色を鉱床に合わせて変える。既定では何もしない
    pub(crate) fn underground_tint<'py>(slf: &Bound<'py, Self>, local_pts: &Bound<'py, PyAny>, col: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let _ = (slf, local_pts);
        Ok(col.clone())
    }
    /// その場所を掘ったときに出る資源の ID
    pub(crate) fn resource_at<'py>(slf: &Bound<'py, Self>, world_point: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let py = slf.py();
        let q = sub(v3(world_point)?, Self::ctr(slf)?);
        let r = norm(q).max(1e-9);
        let d = [q[0] / r, q[1] / r, q[2] / r];
        let rad = slf.borrow().radius;
        let h = Self::sample_v(slf, &[d])?[0][0] - rad;
        for (dep, w) in Self::deposit_weights(slf, &[d], &[h])? {
            if w[0] > 0.5 {
                return dep.get_item("resource");
            }
        }
        let _ = py;
        Self::defn(slf).dget2("dig_resource", "ore")
    }
    /// 洞窟（くり抜き）までの距離（惑星ローカル座標）。洞窟の無い惑星は None
    #[pyo3(signature = (q, grad=false))]
    fn cave_dist<'py>(slf: &Bound<'py, Self>, q: &Bound<'py, PyAny>, grad: bool) -> R<Bound<'py, PyAny>> {
        let r = Self::_nat(slf)?.call_method1("cave_dist", (rows3(slf.py(), &v3s(q)?)?,))?;
        if grad { Ok(r) } else { r.get_item(0) }
    }
    /// くり抜き（線路のトンネルなど）を差し替える（惑星ローカル：a・b (N,3)、半径 r (N,)。A-24）
    fn set_bores(slf: &Bound<'_, Self>, a: &Bound<'_, PyAny>, b: &Bound<'_, PyAny>, r: &Bound<'_, PyAny>) -> R<()> {
        let py = slf.py();
        let n = fv(r)?.len();
        Self::_nat(slf)?.call_method1("set_bores", (arr(py, fv(a)?, &[n, 3])?, arr(py, fv(b)?, &[n, 3])?, arr(py, fv(r)?, &[n])?))?;
        Ok(())
    }
    /// 惑星ローカルの点から radius 以内のくり抜き [(a, b, 半径)]（描画用）
    fn bore_caps<'py>(slf: &Bound<'py, Self>, center_local: &Bound<'py, PyAny>, radius: f64) -> R<Bound<'py, PyAny>> {
        Self::_nat(slf)?.call_method1("bore_caps", (v3(center_local)?.to_vec(), radius))
    }
    /// 世界座標 (N,3) の点の水深（水面からの深さ。水の外は負）
    pub(crate) fn water_depth<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let (d, r) = Self::dirs_of(&v3s(p)?, Self::ctr(slf)?);
        let s = Self::sample_v(slf, &d)?;
        let mut v: Vec<f64> = s.iter().zip(&r).map(|(s, r)| if s[1] > s[0] && *r > s[0] - 1.0 { s[1] - r } else { -1e9 }).collect();   // （湖底より 1 m 以上下の地中は水の外：湖の下を通るトンネル・地下駅が水の中になっていた。A-47）
        let fl = Self::floods_now(slf)?;
        if !fl.is_empty() {
            for (k, (dd, rr)) in d.iter().zip(&r).enumerate() {
                v[k] = v[k].max(crate::flood_depth(&fl, [dd[0] * rr, dd[1] * rr, dd[2] * rr]));
            }
        }
        let n = v.len();
        arr(slf.py(), v, &[n])
    }
    /// 世界座標 (N,3) → 符号付き距離（負=地中）
    pub(crate) fn sdf<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        Self::_nat(slf)?.call_method1("sdf", (rows3(slf.py(), &v3s(p)?)?,))
    }
    /// (地形の距離, 掘削跡込みの地形の距離, 洞窟の距離 or None)。描画用
    pub(crate) fn sdf_parts<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Bound<'py, PyTuple>> {
        let py = slf.py();
        let c = Self::ctr(slf)?;
        let pv = v3s(p)?;
        let (d, r) = Self::dirs_of(&pv, c);
        let s = Self::sample_v(slf, &d)?;
        let h: Vec<f64> = r.iter().zip(&s).map(|(r, s)| r - s[0]).collect();
        let cr = slf.borrow().craters.clone_ref(py).into_bound(py);
        let mut dd = h.clone();
        if cr.is_truthy()? {
            let cv: Vec<[f64; 4]> = fv(&cr)?.chunks_exact(4).map(|x| [x[0], x[1], x[2], x[3]]).collect();
            for (q, pp) in pv.iter().enumerate() {
                let ql = sub(*pp, c);
                let mut m = f64::INFINITY;
                for k in &cv {
                    m = m.min(norm(sub(ql, [k[0], k[1], k[2]])) - k[3]);
                }
                dd[q] = h[q].max(-m);
            }
        }
        let n = h.len();
        let cv: Bound<'py, PyAny> = if slf.getattr("has_caves")?.is_truthy()? {
            let ql: Vec<V3> = pv.iter().map(|x| sub(*x, c)).collect();
            slf.call_method1("cave_dist", (rows3(py, &ql)?,))?
        } else { py.None().into_bound(py) };
        Ok(PyTuple::new_bound(py, [arr(py, h, &[n])?, arr(py, dd, &[n])?, cv]))
    }
    /// 距離と勾配（法線）を同時に求める
    #[pyo3(signature = (p, eps=0.05))]
    pub(crate) fn sdf_grad<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>, eps: f64) -> R<Bound<'py, PyAny>> {
        Self::_nat(slf)?.call_method1("sdf_grad", (rows3(slf.py(), &v3s(p)?)?, eps))
    }
    pub(crate) fn normal<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        slf.call_method1("sdf_grad", (p,))?.get_item(1)
    }
    pub(crate) fn up<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let v = sub(v3(p)?, Self::ctr(slf)?);
        let l = norm(v).max(1e-9);
        Ok(super::construct::a1(slf.py(), [v[0] / l, v[1] / l, v[2] / l]))
    }
    fn gravity<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let c = Self::ctr(slf)?;
        let (gm, rad) = { let b = slf.borrow(); (b.gm, b.radius) };
        let out: Vec<V3> = v3s(p)?.iter().map(|x| {
            let q = sub(c, *x);
            let r2 = dot(q, q).max((rad * 0.5).powf(2.0));
            let k = gm / (r2 * r2.sqrt());
            [q[0] * k, q[1] * k, q[2] * k]
        }).collect();
        rows3(slf.py(), &out)
    }
    pub(crate) fn dig(slf: &Bound<'_, Self>, world_point: &Bound<'_, PyAny>, radius: f64) -> R<()> {
        let l = sub(v3(world_point)?, Self::ctr(slf)?);
        let py = slf.py();
        slf.borrow().craters.bind(py).call_method1("append", (vec![l[0], l[1], l[2], radius],))?;
        slf.borrow_mut().version += 1;
        Ok(())
    }
    /// 球面行進で地表との交点 (t, 点) か None
    pub(crate) fn raycast<'py>(slf: &Bound<'py, Self>, origin: &Bound<'py, PyAny>, direction: &Bound<'py, PyAny>, max_dist: f64) -> R<Bound<'py, PyAny>> {
        let py = slf.py();
        let lip = slf.getattr("lipschitz")?.extract::<f64>()?;
        let r = Self::_nat(slf)?.call_method1("raycast", (v3(origin)?.to_vec(), v3(direction)?.to_vec(), max_dist, lip))?;
        if r.is_none() {
            return Ok(r);
        }
        Ok(PyTuple::new_bound(py, [r.get_item(0)?, np(py)?.call_method1("asarray", (r.get_item(1)?,))?]).into_any())
    }
    /// 水面との交点（目が水中にあるときは None）
    pub(crate) fn water_raycast<'py>(slf: &Bound<'py, Self>, origin: &Bound<'py, PyAny>, direction: &Bound<'py, PyAny>, max_dist: f64) -> R<Bound<'py, PyAny>> {
        let py = slf.py();
        if !slf.getattr("has_water")?.is_truthy()? {
            return Ok(py.None().into_bound(py));
        }
        let r = Self::_nat(slf)?.call_method1("water_raycast", (v3(origin)?.to_vec(), v3(direction)?.to_vec(), max_dist))?;
        if r.is_none() {
            return Ok(r);
        }
        Ok(PyTuple::new_bound(py, [r.get_item(0)?, np(py)?.call_method1("asarray", (r.get_item(1)?,))?]).into_any())
    }
    pub(crate) fn to_dict<'py>(slf: &Bound<'py, Self>) -> R<Bound<'py, PyDict>> {
        let py = slf.py();
        let d = PyDict::new_bound(py);
        d.set_item("def", Self::defn(slf).get_item("id")?)?;
        d.set_item("position", slf.borrow().center0.to_vec())?;
        d.set_item("craters", slf.borrow().craters.clone_ref(py))?;
        let o = slf.borrow().orbit;
        match o {
            Some(o) => {
                let od = PyDict::new_bound(py);
                od.set_item("around", o.parent)?;
                od.set_item("axis", o.axis.to_vec())?;
                od.set_item("t0", o.t0)?;
                d.set_item("orbit", od)?;
            }
            None => d.set_item("orbit", false)?,
        }
        Ok(d)
    }
    /// 基準の時刻（公転の t0）の中心
    #[getter]
    fn center0<'py>(slf: &Bound<'py, Self>) -> Bound<'py, PyAny> {
        super::construct::a1(slf.py(), slf.borrow().center0)
    }
    /// 公転の速度（公転しなければ 0）
    #[getter]
    fn orbit_vel<'py>(slf: &Bound<'py, Self>) -> Bound<'py, PyAny> {
        super::construct::a1(slf.py(), slf.borrow().ovel)
    }
    /// 影響圏の半径（この中の物は惑星と一緒に動く。公転しなければ 0）
    #[getter]
    fn soi(&self) -> f64 {
        self.soi
    }
    /// 公転しているか
    #[getter]
    fn orbiting(&self) -> bool {
        self.orbit.is_some()
    }
}

// ---------------------------------------------------------------- 地球型

fn tangent(d: V3) -> (V3, V3) {
    let rf = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let t1 = unit(cross(d, rf));
    let t2 = cross(d, t1);
    (t1, t2)
}

#[pyfunction]
pub fn earth_tangent_frame<'py>(py: Python<'py>, d: &Bound<'py, PyAny>) -> R<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let sh = shape_of(d)?;
    let (a, b): (Vec<V3>, Vec<V3>) = v3s(d)?.into_iter().map(tangent).unzip();
    Ok((arr(py, a.into_iter().flatten().collect(), &sh)?, arr(py, b.into_iter().flatten().collect(), &sh)?))
}

fn fib(n: usize, seed: f64) -> Vec<V3> {
    let g = std::f64::consts::PI * (1.0 + 5f64.powf(0.5));
    (0..n).map(|i| {
        let k = i as f64 + 0.5;
        let phi = (1.0 - 2.0 * k / n as f64).acos();
        let th = g * k + seed * 0.37;
        [th.cos() * phi.sin(), phi.cos(), th.sin() * phi.sin()]
    }).collect()
}
#[pyfunction]
pub fn earth_fib_sphere<'py>(py: Python<'py>, n: usize, seed: f64) -> R<Bound<'py, PyAny>> {
    rows3(py, &fib(n, seed))
}

/// 点とカプセル（端の半径 ra→rb）の距離と最近点
fn seg_dist(p: V3, a: V3, b: V3, ra: f64, rb: f64) -> (f64, V3, V3, f64) {
    let ab = sub(b, a);
    let t = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    let c = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    let v = sub(p, c);
    let l = norm(v);
    (l - (ra + (rb - ra) * t), c, v, l)
}
#[pyfunction]
pub fn earth_seg_dist<'py>(py: Python<'py>, p: &Bound<'py, PyAny>, a: &Bound<'py, PyAny>, b: &Bound<'py, PyAny>, ra: &Bound<'py, PyAny>,
                           rb: &Bound<'py, PyAny>) -> R<Bound<'py, PyTuple>> {
    let (p, a, b, ra, rb) = (v3s(p)?, v3s(a)?, v3s(b)?, fv(ra)?, fv(rb)?);
    let n = p.len();
    let (mut d, mut c, mut v, mut l) = (vec![], vec![], vec![], vec![]);
    for i in 0..n {
        let r = seg_dist(p[i], a[i], b[i], ra[i], rb[i]);
        d.push(r.0);
        c.push(r.1);
        v.push(r.2);
        l.push(r.3);
    }
    Ok(PyTuple::new_bound(py, [arr(py, d, &[n])?, rows3(py, &c)?, rows3(py, &v)?, arr(py, l, &[n])?]))
}

fn key3(g: [i64; 3]) -> i64 {
    let g = [g[0] + 4096, g[1] + 4096, g[2] + 4096];
    (g[0] * 8192 + g[1]) * 8192 + g[2]
}

/// 地球型の地形の値（池・洞窟まで）
struct Earth {
    sea: f64,
    mountain_h: f64,
    hill_h: f64,
    flat_r: f64,
    spawn_h: f64,
    n_caves: i64,
    n_ponds: i64,
    ponds: Vec<(V3, f64, f64, f64)>,
    cave_a: Vec<V3>,
    cave_b: Vec<V3>,
    cave_ra: Vec<f64>,
    cave_rb: Vec<f64>,
    cave_id: Vec<i64>,
    ck: Vec<i64>,
    cstart: Vec<i64>,
    cend: Vec<i64>,
    ccap: Vec<i64>,
    /// 出現地点のそばの山脈（定義の spawn_range = [距離, 幅] m。無ければ 0）
    range_dist: f64,
    range_w: f64,
    range_h: f64,
    /// 地形の名所：種類の番号と (中心・e1・e2・半径・高さ・乱数の種) × N
    feat_kind: Vec<i64>,
    feat: Vec<f64>,
    /// 川（定義の "rivers"。0 で無し）
    rivers: f64,
    /// 起伏（定義の "relief"。0 で無し。A-33）
    relief: f64,
    /// 洞窟の飾り（A-40）
    deco: Deco,
}

/// 洞窟の飾り（A-40）：洞窟ごとの種類（0 ふつう・1 鍾乳洞・2 大空洞）と、大空洞・鍾乳石・地底湖・星鉱石のかたまり
#[derive(Default, Clone)]
struct Deco {
    /// 鍾乳洞・大空洞にする洞窟の割合（定義の "dripstone_caves"・"cavern_caves"）
    drip_share: f64,
    cavern_share: f64,
    kind: Vec<i64>,
    /// 大空洞のくり抜き [中心 3, 横の半径, 縦の半径, 床の深さ]（planet.rs の CaveDeco）
    halls: Vec<[f64; 6]>,
    /// 岩の円錐 [端 a 3, 端 b 3, 半径 a, 半径 b]
    drips: Vec<[f64; 8]>,
    /// 地底湖 [中心 3, 半径, 水面の半径]
    lakes: Vec<[f64; 5]>,
    /// 星鉱石のかたまり（洞窟のいちばん奥）[中心 3, 半径]
    ores: Vec<[f64; 4]>,
    /// 鍾乳洞の範囲（壁を石灰岩の色に）[中心 3, 半径]
    lime: Vec<[f64; 4]>,
    /// 大空洞（地下都市の場所）[中心 3, 横の半径, 縦の半径, 床の深さ, 入口（トンネルの終わり）3, トンネルの半径]
    caverns: Vec<[f64; 10]>,
}

/// 洞窟の飾りの乱数（numpy を呼ばない小さな乱数。splitmix64）
struct Sm(u64);
impl Sm {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn u(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    fn n(&mut self, a: i64, b: i64) -> i64 {
        a + (self.f() * (b - a + 1) as f64) as i64
    }
}

fn add3(a: V3, b: V3, s: f64) -> V3 {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

/// m から dir の向きに、カプセルの列（segs）のくり抜きの外へ出るまでの距離
fn void_extent(m: V3, dir: V3, segs: &[(V3, V3, f64, f64)]) -> f64 {
    let mut t = 0.0;
    while t < 9.0 {
        let q = add3(m, dir, t);
        if !segs.iter().any(|s| seg_dist(q, s.0, s.1, s.2, s.3).0 < 0.0) {
            return t;
        }
        t += 0.12;
    }
    t
}

/// 天井から下がるつらら石・床から伸びる石筍・天井と床をつなぐ石柱（m：くり抜きの中の点、hu・hd：天井・床までの距離）
fn push_drip(dc: &mut Deco, sm: &mut Sm, m: V3, u: V3, hu: f64, hd: f64, what: i32) {
    match what {
        0 => {
            let l = sm.u(1.2, 2.5).min((hu + hd - 2.2).max(0.6)).min(hu + hd - 0.3);
            let a = add3(m, u, hu + 0.45);
            let b = add3(m, u, hu - l);
            dc.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.6, 0.9), 0.06]);
        }
        1 => {
            let l = sm.u(0.9, 1.9).min(hu + hd - 0.6);
            let a = add3(m, u, -(hd + 0.45));
            let b = add3(m, u, -(hd - l));
            dc.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.6, 0.9), 0.1]);
        }
        _ => {
            let a = add3(m, u, -(hd + 0.45));
            let c = add3(m, u, hu + 0.45);
            let mid = add3(m, u, (hu - hd) * 0.5 + sm.u(-0.3, 0.3));
            let (rw, rn) = (sm.u(0.75, 1.0), sm.u(0.4, 0.55));
            dc.drips.push([a[0], a[1], a[2], mid[0], mid[1], mid[2], rw, rn]);
            dc.drips.push([mid[0], mid[1], mid[2], c[0], c[1], c[2], rn, rw * 0.9]);
        }
    }
}

/// 球の並び（[中心 3, 半径]）のうち、点の箱 lo..hi に触れる物
fn spheres_in(list: &[[f64; 4]], lo: V3, hi: V3, pad: f64) -> Vec<[f64; 4]> {
    list.iter().filter(|s| (0..3).all(|k| s[k] + s[3] + pad >= lo[k] && s[k] - s[3] - pad <= hi[k])).copied().collect()
}
/// 星鉱石のかたまりの中ほど 1、縁で 0（A-40：洞窟のいちばん奥にだけある）
fn ore_w(ores: &[[f64; 4]], q: V3) -> f64 {
    ores.iter().map(|o| 1.0 - ss(o[3] - 1.5, o[3], norm(sub(q, [o[0], o[1], o[2]])))).fold(0.0, f64::max)
}

const CELL: f64 = 8.0;
const MARGIN: f64 = 3.0;

fn earth_params<'py>(py: Python<'py>, e: &Earth, empty: bool) -> R<Bound<'py, PyDict>> {
    let d = PyDict::new_bound(py);
    d.set_item("sea", e.sea)?;
    d.set_item("mountain_h", e.mountain_h)?;
    d.set_item("hill_h", e.hill_h)?;
    d.set_item("flat_r", e.flat_r)?;
    d.set_item("spawn_h", e.spawn_h)?;
    d.set_item("range_dist", e.range_dist)?;
    d.set_item("range_w", e.range_w)?;
    d.set_item("range_h", e.range_h)?;
    d.set_item("feat_kind", e.feat_kind.clone())?;
    d.set_item("rivers", e.rivers)?;
    d.set_item("relief", e.relief)?;
    d.set_item("feat", e.feat.clone())?;
    d.set_item("cell", CELL)?;
    let f1 = |v: Vec<f64>| -> R<Bound<'py, PyAny>> { let n = v.len(); arr(py, v, &[n]) };
    let i1 = |v: &Vec<i64>| -> R<Bound<'py, PyAny>> { iarr(py, if empty { vec![] } else { v.clone() }, &[if empty { 0 } else { v.len() }]) };
    let pd: Vec<V3> = if empty { vec![] } else { e.ponds.iter().map(|p| p.0).collect() };
    d.set_item("ponds_dir", rows3(py, &pd)?)?;
    let pf = |k: usize| -> Vec<f64> { if empty { vec![] } else { e.ponds.iter().map(|p| [p.1, p.2, p.3][k]).collect() } };
    d.set_item("ponds_rad", f1(pf(0))?)?;
    d.set_item("ponds_depth", f1(pf(1))?)?;
    d.set_item("ponds_level", f1(pf(2))?)?;
    d.set_item("cave_a", rows3(py, if empty { &[] } else { &e.cave_a })?)?;
    d.set_item("cave_b", rows3(py, if empty { &[] } else { &e.cave_b })?)?;
    d.set_item("cave_ra", f1(if empty { vec![] } else { e.cave_ra.clone() })?)?;
    d.set_item("cave_rb", f1(if empty { vec![] } else { e.cave_rb.clone() })?)?;
    d.set_item("ck", i1(&e.ck)?)?;
    d.set_item("cstart", i1(&e.cstart)?)?;
    d.set_item("cend", i1(&e.cend)?)?;
    d.set_item("ccap", i1(&e.ccap)?)?;
    Ok(d)
}

struct Bare<'py> {
    shape: Bound<'py, PyAny>,
}
impl<'py> Bare<'py> {
    fn h0(&self, dirs: &[V3]) -> R<Vec<f64>> {
        fv(&self.shape.call_method1("height0", (rows3(self.shape.py(), dirs)?,))?)
    }
}

fn rng<'py>(py: Python<'py>, seed: i64) -> R<Bound<'py, PyAny>> {
    np(py)?.getattr("random")?.call_method1("default_rng", (seed,))
}
fn shuffled(rs: &Bound<'_, PyAny>, v: Vec<V3>) -> R<Vec<V3>> {
    let py = rs.py();
    let a = rows3(py, &v)?;
    rs.call_method1("shuffle", (&a,))?;
    v3s(&a)
}
fn ang(dirs: &[V3], rf: V3, radius: f64) -> Vec<f64> {
    dirs.iter().map(|d| dot(*d, rf).clamp(-1.0, 1.0).acos() * radius).collect()
}
fn dir_at(radius: f64, ox: f64, oz: f64) -> V3 {
    unit([ox, radius, oz])
}

fn make_ponds(py: Python<'_>, e: &mut Earth, bare: &Bare<'_>, radius: f64, seed: i64) -> R<()> {
    let rs = rng(py, seed * 7919 + 13)?;
    let cand = fib(9000, seed as f64);
    let h = bare.h0(&cand)?;
    let a_sp = ang(&cand, SPAWN_DIR, radius);
    let ok: Vec<V3> = (0..cand.len()).filter(|&i| h[i] > e.sea + 1.5 && h[i] < e.mountain_h * 0.6 && a_sp[i] > e.flat_r * 2.2)
        .map(|i| cand[i]).collect();
    let mut cand = shuffled(&rs, ok)?;
    cand.truncate((e.n_ponds * 3).max(0) as usize);
    let mut p: Vec<(V3, f64, f64)> = vec![(dir_at(radius, -20.0, 16.0), 6.5, 1.6)];     // 出現地点のそばの池
    for c in cand {
        let r1: f64 = rs.call_method1("uniform", (4, 12))?.extract()?;
        let r2: f64 = rs.call_method1("uniform", (1.0, 3.0))?.extract()?;
        p.push((c, r1, r2));
    }
    let step = 2.0 * std::f64::consts::PI / 12.0;
    for (c, rad, depth) in p {
        let (t1, t2) = tangent(c);
        let mut ring = vec![];
        for f in [1.0, 1.4, 1.9] {
            let s = rad * f / radius;
            for i in 0..12 {
                let a = i as f64 * step;
                let (ca, sa) = (a.cos(), a.sin());
                let off = [(ca * t1[0] + sa * t2[0]) * s, (ca * t1[1] + sa * t2[1]) * s, (ca * t1[2] + sa * t2[2]) * s];
                ring.push(unit([c[0] + off[0], c[1] + off[1], c[2] + off[2]]));
            }
        }
        let hr = bare.h0(&ring)?;
        let mn = hr.iter().copied().fold(f64::INFINITY, f64::min);
        let mx = hr.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let level = mn - 0.35;
        if !e.ponds.is_empty() && mx - mn > 2.2 {            // 斜面すぎる所には作らない（出現地点のそばは必ず作る）
            continue;
        }
        e.ponds.push((c, rad, depth, level));
        if e.ponds.len() as i64 > e.n_ponds {
            break;
        }
    }
    Ok(())
}

fn make_caves(py: Python<'_>, e: &mut Earth, bare: &Bare<'_>, radius: f64, seed: i64) -> R<()> {
    let rs = rng(py, seed * 104729 + 7)?;
    let cand = fib(4000, (seed + 1) as f64);
    let h = bare.h0(&cand)?;
    let a_sp = ang(&cand, SPAWN_DIR, radius);
    let ok: Vec<V3> = (0..cand.len()).filter(|&i| h[i] > e.sea + 2.0 && a_sp[i] > e.flat_r * 1.6).map(|i| cand[i]).collect();
    let cand = shuffled(&rs, ok)?;
    let mut starts = vec![dir_at(radius, 30.0, -48.0)];         // 出現地点のそばの洞窟
    starts.extend(cand.into_iter().take(e.n_caves.max(0) as usize));
    let k = starts.len();
    // 洞窟の種類（A-40）：0 ふつう・1 鍾乳洞・2 大空洞（出現地点のそばの洞窟はふつう）
    let mut sm = Sm((seed as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0xA40);
    let (dsh, csh) = (e.deco.drip_share, e.deco.cavern_share);
    let mut kind: Vec<i64> = (0..k).map(|i| {
        let r = sm.f();
        if i == 0 { 0 } else if r < csh { 2 } else if r < csh + dsh { 1 } else { 0 }
    }).collect();
    let fvec = |o: Bound<'_, PyAny>| -> R<Vec<f64>> { fv(&o) };
    let tau = 2.0 * std::f64::consts::PI;
    let mut yaw = fvec(rs.call_method1("uniform", (0, tau, k))?)?;
    yaw[0] = (-1.0f64).atan2(0.3);          // 出現地点から離れる向き
    let mut steps: Vec<i64> = super::construct::iv(&rs.call_method1("integers", (18, 42, k))?)?;
    steps[0] = 34;
    let mut depth_goal = fvec(rs.call_method1("uniform", (7, 16, k))?)?;
    depth_goal[0] = 9.0;
    let mut rad = fvec(rs.call_method1("uniform", (1.8, 2.6, k))?)?;
    rad[0] = 2.3;
    for i in 0..k {
        match kind[i] {
            2 => {
                // 大空洞：深く（地下都市が入るように、地表から 25 m 以上）
                steps[i] = sm.n(46, 60);
                depth_goal[i] = sm.u(27.0, 33.0);
                rad[i] = sm.u(2.2, 2.7);
            }
            1 => {
                // 鍾乳洞：太め（鍾乳石が下がっても通れる）
                depth_goal[i] = sm.u(10.0, 18.0);
                rad[i] = sm.u(2.6, 3.1);
            }
            _ => {}
        }
    }
    let base0 = e.cave_a.len();
    let mut last_dir: Vec<V3> = vec![[0.0, 0.0, 0.0]; k];
    let h0 = bare.h0(&starts)?;
    let mut pos: Vec<V3> = starts.iter().zip(&h0).map(|(s, h)| { let m = radius + h + 0.6; [s[0] * m, s[1] * m, s[2] * m] }).collect();
    let mut r_prev = rad.clone();
    let mut alive = vec![true; k];
    let smax = steps.iter().copied().max().unwrap_or(0);
    for s in 0..smax {
        for i in 0..k {
            alive[i] &= s < steps[i];
        }
        if !alive.iter().any(|x| *x) {
            break;
        }
        let up: Vec<V3> = pos.iter().map(|p| unit(*p)).collect();
        let tf: Vec<(V3, V3)> = up.iter().map(|u| tangent(*u)).collect();
        let dy = fvec(rs.call_method1("normal", (0, 0.35, k))?)?;
        for i in 0..k {
            yaw[i] += dy[i];
        }
        let hs: Vec<f64> = bare.h0(&up)?.into_iter().map(|h| radius + h).collect();
        let rn = fvec(rs.call_method1("normal", (0, 0.12, k))?)?;
        let mut new = pos.clone();
        let mut r_new = vec![0.0; k];
        for i in 0..k {
            let depth = hs[i] - norm(pos[i]);
            let mut pitch = if s < 4 { -0.55 } else { ((depth - depth_goal[i]) * 0.06).clamp(-0.5, 0.3) };
            if s >= 4 && depth < r_prev[i] + 2.5 {
                pitch = -0.45;
            }
            let (t1, t2) = tf[i];
            let (cy, sy) = (yaw[i].cos(), yaw[i].sin());
            let fwd = [cy * t1[0] + sy * t2[0], cy * t1[1] + sy * t2[1], cy * t1[2] + sy * t2[2]];
            let (cp, sp) = (pitch.cos(), pitch.sin());
            let dv = [fwd[0] * cp + up[i][0] * sp, fwd[1] * cp + up[i][1] * sp, fwd[2] * cp + up[i][2] * sp];
            let (rlo, rhi) = if kind[i] == 1 { (2.4, 3.6) } else { (1.5, 3.4) };
            r_new[i] = (r_prev[i] * rn[i].exp()).clamp(rlo, rhi);
            let st = 2.2 + r_new[i] * 0.3;
            new[i] = [pos[i][0] + dv[0] * st, pos[i][1] + dv[1] * st, pos[i][2] + dv[2] * st];
        }
        for i in 0..k {
            if alive[i] {
                e.cave_a.push(pos[i]);
                e.cave_b.push(new[i]);
                e.cave_ra.push(r_prev[i]);
                e.cave_rb.push(r_new[i]);
                e.cave_id.push(i as i64);
            }
        }
        for i in 0..k {
            if alive[i] {
                last_dir[i] = sub(new[i], pos[i]);
                pos[i] = new[i];
                r_prev[i] = r_new[i];
            }
        }
    }
    // 洞窟ごとのカプセル
    let mut by_cave: Vec<Vec<usize>> = vec![vec![]; k];
    for j in base0..e.cave_a.len() {
        by_cave[e.cave_id[j] as usize].push(j);
    }
    // 大空洞（A-40）：トンネルの終わりの先に、平らな床の横に広い空洞。上に岩が 6 m 以上残る大きさにする（無理ならふつうの広間）
    for i in 0..k {
        if kind[i] != 2 {
            continue;
        }
        let p = pos[i];
        let u = unit(p);
        let fh = sub(last_dir[i], [u[0] * dot(last_dir[i], u), u[1] * dot(last_dir[i], u), u[2] * dot(last_dir[i], u)]);
        let fwd = if norm(fh) > 1e-6 { unit(fh) } else { tangent(u).0 };
        let rt = r_prev[i];
        let mut done = false;
        for sc in [1.0, 0.8, 0.62] {
            let (a, b) = (sm.u(19.0, 25.0) * sc, sm.u(8.5, 10.5) * sc);
            let fo = b * 0.5;
            let cr = norm(p) - rt + 0.3 + fo;
            let cdir = unit(add3(p, fwd, a * 0.6));
            let c = [cdir[0] * cr, cdir[1] * cr, cdir[2] * cr];
            let (t1, t2) = tangent(cdir);
            let mut ring = vec![cdir];
            for m in 0..10 {
                let an = m as f64 * std::f64::consts::TAU / 10.0;
                let o = [t1[0] * an.cos() + t2[0] * an.sin(), t1[1] * an.cos() + t2[1] * an.sin(), t1[2] * an.cos() + t2[2] * an.sin()];
                ring.push(unit(add3(c, o, a * 1.15)));
            }
            let hh = bare.h0(&ring)?;
            if hh.iter().all(|h| radius + h - (cr + b) > 6.0) {
                e.deco.halls.push([c[0], c[1], c[2], a, b, fo]);
                e.deco.caverns.push([c[0], c[1], c[2], a, b, fo, p[0], p[1], p[2], rt]);
                // 星鉱石：入口と反対側の奥の壁（床から 1.5 m）
                let y = -fo + 1.5;
                let hl = a * (1.0 - (y / b).powi(2)).max(0.0).sqrt();
                let oc = add3(add3(c, fwd, hl), cdir, y);
                e.deco.ores.push([oc[0], oc[1], oc[2], 7.0]);
                done = true;
                break;
            }
        }
        if !done {
            kind[i] = 0;
        }
    }
    // 終点は広間に（行き止まりのいちばん奥。星鉱石の結晶がかたまっている。A-40）
    for i in 0..k {
        if kind[i] == 2 {
            continue;
        }
        let p = pos[i];
        let u = unit(p);
        let rr = if kind[i] == 1 { sm.u(5.2, 6.6) } else { sm.u(3.4, 4.8) };
        e.cave_a.push(p);
        e.cave_b.push([p[0] + 0.01, p[1] + 0.01, p[2] + 0.01]);
        e.cave_ra.push(rr);
        e.cave_rb.push(rr);
        e.cave_id.push(i as i64);
        let back = if norm(last_dir[i]) > 1e-9 { unit([-last_dir[i][0], -last_dir[i][1], -last_dir[i][2]]) } else { [0.0; 3] };
        // 星鉱石は入ってきた口と反対側の、いちばん奥の壁にかたまる
        let deep = add3(p, back, -rr * 0.55);
        e.deco.ores.push([deep[0], deep[1], deep[2], rr * 0.85 + 1.0]);
        let (t1, t2) = tangent(u);
        let lake = kind[i] == 1 && sm.f() < 0.8;
        // 星鉱石の結晶：広間の壁から内へ突き出す（入ってきたトンネルの口と、湖の中は避ける）
        let nc = sm.n(8, 12);
        let mut tries = 0;
        let mut made = 0;
        while made < nc && tries < 60 {
            tries += 1;
            let y = sm.u(if lake { -0.1 } else { -0.4 }, 0.95);
            let an = sm.u(0.0, std::f64::consts::TAU);
            let hr = (1.0 - y * y).max(0.0).sqrt();
            let d = [t1[0] * hr * an.cos() + t2[0] * hr * an.sin() + u[0] * y, t1[1] * hr * an.cos() + t2[1] * hr * an.sin() + u[1] * y,
                     t1[2] * hr * an.cos() + t2[2] * hr * an.sin() + u[2] * y];
            if dot(d, back) > -0.25 {
                continue;           // 奥の側だけ
            }
            let l = sm.u(1.0, 1.9);
            let a = add3(p, d, rr + 0.6);
            let b = add3(p, d, rr - l);
            e.deco.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.42, 0.62), 0.05]);
            made += 1;
        }
        if kind[i] != 1 {
            continue;
        }
        // 鍾乳洞の広間：地底湖・つらら石・湖から伸びる石筍・石柱
        if lake {
            e.deco.lakes.push([p[0], p[1], p[2], rr + 0.6, norm(p) - rr * 0.45]);
        }
        let off = |sm: &mut Sm, lo: f64, hi: f64| -> (V3, f64) {
            let x = sm.u(lo, hi) * rr;
            let an = sm.u(0.0, std::f64::consts::TAU);
            ([t1[0] * x * an.cos() + t2[0] * x * an.sin(), t1[1] * x * an.cos() + t2[1] * x * an.sin(), t1[2] * x * an.cos() + t2[2] * x * an.sin()], x)
        };
        for _ in 0..sm.n(9, 14) {
            let (o, x) = off(&mut sm, 0.0, 0.82);
            let h = (rr * rr - x * x).sqrt();
            let a = add3(add3(p, o, 1.0), u, h + 0.5);
            let b = add3(add3(p, o, 1.0), u, h - sm.u(1.3, (h * 0.75).clamp(1.4, 3.4)));
            e.deco.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.5, 0.85), 0.06]);
        }
        for _ in 0..sm.n(4, 7) {
            let (o, x) = off(&mut sm, 0.3, 0.85);
            let h = (rr * rr - x * x).sqrt();
            let a = add3(add3(p, o, 1.0), u, -(h + 0.5));
            let b = add3(add3(p, o, 1.0), u, -(h - sm.u(1.4, 2.8)));
            e.deco.drips.push([a[0], a[1], a[2], b[0], b[1], b[2], sm.u(0.6, 0.95), 0.12]);
        }
        for _ in 0..sm.n(1, 3) {
            let (o, x) = off(&mut sm, 0.45, 0.8);
            let h = (rr * rr - x * x).sqrt();
            let m = add3(p, o, 1.0);
            push_drip(&mut e.deco, &mut sm, m, u, h, h, 2);
        }
    }
    // 鍾乳洞のトンネル：カプセルごとに、つらら石・石筍・ときどき石柱
    for i in 0..k {
        if kind[i] != 1 {
            continue;
        }
        let js = &by_cave[i];
        for (n, &j) in js.iter().enumerate() {
            let (a, b, ra, rb) = (e.cave_a[j], e.cave_b[j], e.cave_ra[j], e.cave_rb[j]);
            let mid = add3(a, sub(b, a), 0.5);
            e.deco.lime.push([mid[0], mid[1], mid[2], norm(sub(b, a)) * 0.5 + ra.max(rb) + 2.0]);
            if n < 5 {
                continue;           // 入口の近くは明るいふつうの洞窟
            }
            let lo = n.saturating_sub(3);
            let hi = (n + 4).min(js.len());
            let segs: Vec<(V3, V3, f64, f64)> = js[lo..hi].iter().map(|&q| (e.cave_a[q], e.cave_b[q], e.cave_ra[q], e.cave_rb[q])).collect();
            let sd = sub(b, a);
            if norm(sd) < 1e-6 {
                continue;
            }
            for _ in 0..3 {
                let r = sm.f();
                let what = if r < 0.55 { 0 } else if r < 0.88 { 1 } else { 2 };
                let t = sm.u(0.15, 0.85);
                let m = add3(a, sd, t);
                let rj = ra + (rb - ra) * t;
                let u = unit(m);
                let side = unit(cross(u, sd));
                let x = sm.u(-0.6, 0.6) * rj;
                if (what == 1 && x.abs() < 0.3 * rj) || (what == 2 && (x.abs() < 0.4 * rj || rj < 2.6)) {
                    continue;          // 真ん中は通れるように空けておく
                }
                let mm = add3(m, side, x);
                let (hu, hd) = (void_extent(mm, u, &segs), void_extent(mm, [-u[0], -u[1], -u[2]], &segs));
                if hu + hd < 2.6 {
                    continue;
                }
                push_drip(&mut e.deco, &mut sm, mm, u, hu, hd, what);
            }
        }
    }
    e.deco.kind = kind;
    index_caves(e);
    Ok(())
}

fn index_caves(e: &mut Earth) {
    let mut keys = vec![];
    let mut caps = vec![];
    for k in 0..e.cave_a.len() {
        let m = e.cave_ra[k].max(e.cave_rb[k]) + MARGIN;
        let (a, b) = (e.cave_a[k], e.cave_b[k]);
        let i0: Vec<i64> = (0..3).map(|j| ((a[j].min(b[j]) - m) / CELL).floor() as i64).collect();
        let i1: Vec<i64> = (0..3).map(|j| ((a[j].max(b[j]) + m) / CELL).floor() as i64).collect();
        for x in i0[0]..=i1[0] {
            for y in i0[1]..=i1[1] {
                for z in i0[2]..=i1[2] {
                    keys.push(key3([x, y, z]));
                    caps.push(k as i64);
                }
            }
        }
    }
    let mut o: Vec<usize> = (0..keys.len()).collect();
    o.sort_by_key(|&i| keys[i]);
    let ks: Vec<i64> = o.iter().map(|&i| keys[i]).collect();
    e.ccap = o.iter().map(|&i| caps[i]).collect();
    e.ck.clear();
    e.cstart.clear();
    for (i, &kk) in ks.iter().enumerate() {
        if i == 0 || ks[i - 1] != kk {
            e.ck.push(kk);
            e.cstart.push(i as i64);
        }
    }
    e.cend = e.cstart[1..].to_vec();
    e.cend.push(ks.len() as i64);
}

#[pyclass(module = "alpedia_core", extends = Planet, subclass, dict)]
pub struct EarthPlanet {
    #[pyo3(get, set)]
    sea: f64,
    #[pyo3(get, set)]
    mountain_h: f64,
    #[pyo3(get, set)]
    hill_h: f64,
    #[pyo3(get, set)]
    flat_r: f64,
    #[pyo3(get, set)]
    spawn_h: f64,
    #[pyo3(get, set)]
    n_caves: i64,
    #[pyo3(get, set)]
    n_ponds: i64,
    #[pyo3(get, set)]
    ponds_dir: PyObject,
    #[pyo3(get, set)]
    ponds_rad: PyObject,
    #[pyo3(get, set)]
    ponds_depth: PyObject,
    #[pyo3(get, set)]
    ponds_level: PyObject,
    #[pyo3(get, set)]
    cave_a: PyObject,
    #[pyo3(get, set)]
    cave_b: PyObject,
    #[pyo3(get, set)]
    cave_ra: PyObject,
    #[pyo3(get, set)]
    cave_rb: PyObject,
    #[pyo3(get, set)]
    cave_id: PyObject,
    #[pyo3(get, set, name = "_ck")]
    ck: PyObject,
    #[pyo3(get, set, name = "_cstart")]
    cstart: PyObject,
    #[pyo3(get, set, name = "_cend")]
    cend: PyObject,
    #[pyo3(get, set, name = "_ccap")]
    ccap: PyObject,
    #[pyo3(get, set, name = "_bare")]
    bare: PyObject,
    #[pyo3(get, set)]
    range_dist: f64,
    #[pyo3(get, set)]
    range_w: f64,
    #[pyo3(get, set)]
    range_h: f64,
    feat_kind: Vec<i64>,
    feat: Vec<f64>,
    #[pyo3(get)]
    rivers: f64,
    #[pyo3(get)]
    relief: f64,
    /// 洞窟ごとの種類（0 ふつう・1 鍾乳洞・2 大空洞。A-40）
    #[pyo3(get)]
    cave_kind: Vec<i64>,
    /// 鍾乳石（岩の円錐）[端 a 3, 端 b 3, 半径 a, 半径 b]
    #[pyo3(get)]
    cave_drips: Vec<[f64; 8]>,
    /// 地底湖 [中心 3, 半径, 水面の半径]
    #[pyo3(get)]
    cave_lakes: Vec<[f64; 5]>,
    /// 星鉱石のかたまり（洞窟のいちばん奥）[中心 3, 半径]
    #[pyo3(get)]
    cave_ores: Vec<[f64; 4]>,
    /// 大空洞 [中心 3, 横の半径, 縦の半径, 床の深さ, 入口 3, トンネルの半径]（地下都市の場所。街の MOD）
    #[pyo3(get)]
    caverns: Vec<[f64; 10]>,
    cave_halls: Vec<[f64; 6]>,
    cave_lime: Vec<[f64; 4]>,
}

fn sup<'py>(s: &Bound<'py, EarthPlanet>) -> Bound<'py, Planet> {
    s.as_any().downcast::<Planet>().expect("EarthPlanet は Planet").clone()
}

impl EarthPlanet {
    fn earth(slf: &Bound<'_, Self>) -> R<Earth> {
        let py = slf.py();
        let b = slf.borrow();
        let g = |o: &PyObject| fv(o.bind(py));
        let gi = |o: &PyObject| super::construct::iv(o.bind(py));
        let pd = v3s(b.ponds_dir.bind(py))?;
        let (pr, pdp, pl) = (g(&b.ponds_rad)?, g(&b.ponds_depth)?, g(&b.ponds_level)?);
        Ok(Earth {
            sea: b.sea, mountain_h: b.mountain_h, hill_h: b.hill_h, flat_r: b.flat_r, spawn_h: b.spawn_h, n_caves: b.n_caves,
            n_ponds: b.n_ponds,
            ponds: (0..pd.len()).map(|i| (pd[i], pr[i], pdp[i], pl[i])).collect(),
            cave_a: v3s(b.cave_a.bind(py))?, cave_b: v3s(b.cave_b.bind(py))?, cave_ra: g(&b.cave_ra)?, cave_rb: g(&b.cave_rb)?,
            cave_id: gi(&b.cave_id)?, ck: gi(&b.ck)?, cstart: gi(&b.cstart)?, cend: gi(&b.cend)?, ccap: gi(&b.ccap)?,
            range_dist: b.range_dist, range_w: b.range_w, range_h: b.range_h, feat_kind: b.feat_kind.clone(), feat: b.feat.clone(), rivers: b.rivers, relief: b.relief,
            deco: Deco::default(),
        })
    }
    fn sample_v(slf: &Bound<'_, Self>, dirs: &[V3]) -> R<Vec<[f64; 2]>> {
        Planet::sample_v(&sup(slf), dirs)
    }
    /// 地表の色（A-02：気候で変わる）。clim は (気温, 湿り気)
    fn pal(&self, h: &[f64], slope: &[f64], water_h: Option<&[f64]>, clim: &[(f64, f64)]) -> Vec<V3> {
        // 気温（寒い・温かい・暑い）× 湿り気（乾いた・ふつう・湿った）の色
        const TAB: [[V3; 3]; 3] = [
            [[0.56, 0.55, 0.47], [0.33, 0.42, 0.30], [0.25, 0.36, 0.27]],     // 寒い：ツンドラ・針葉樹林・湿った針葉樹林
            [[0.56, 0.56, 0.33], [0.36, 0.55, 0.26], [0.22, 0.42, 0.19]],     // 温かい：草原（乾）・草原・森
            [[0.84, 0.73, 0.49], [0.64, 0.60, 0.32], [0.19, 0.40, 0.15]],     // 暑い：砂漠・サバンナ・密林
        ];
        let sand = [0.80, 0.74, 0.52];
        let rock = [0.47, 0.44, 0.41];
        let rock_red = [0.66, 0.42, 0.30];
        let snow = [0.93, 0.94, 0.96];
        let mud = [0.42, 0.36, 0.27];
        let mix = |col: V3, other: V3, t: f64| -> V3 { [col[0] * (1.0 - t) + other[0] * t, col[1] * (1.0 - t) + other[1] * t, col[2] * (1.0 - t) + other[2] * t] };
        (0..h.len()).map(|i| {
            let (hh, sl) = (h[i], slope[i]);
            let (tt, mm) = clim.get(i).copied().unwrap_or((0.5, 0.5));
            // 3×3 の表を気温・湿り気で補間（気温の中心 0.1 / 0.5 / 0.88、湿り気 0.2 / 0.5 / 0.8）
            let ti = if tt < 0.5 { ((tt - 0.1) / 0.4).clamp(0.0, 0.999) } else { (1.0 + (tt - 0.5) / 0.38).clamp(1.0, 1.999) };
            let mi = ((mm - 0.2) / 0.3).clamp(0.0, 1.999);
            let (t0, m0) = (ti.floor() as usize, mi.floor() as usize);
            let (ft, fm) = (ti - t0 as f64, mi - m0 as f64);
            let a = mix(TAB[t0][m0], TAB[t0][m0 + 1], fm);
            let b = mix(TAB[t0 + 1][m0], TAB[t0 + 1][m0 + 1], fm);
            let mut col = mix(a, b, ft);
            col = mix(col, sand, ss(1.6, 0.6, hh - self.sea));
            // 崖：乾いた暑い所は赤い岩
            let dry = ss(0.45, 0.75, tt) * ss(0.5, 0.2, mm);
            col = mix(col, mix(rock, rock_red, dry), ss(0.45, 0.65, sl));
            // 雪：寒い所（高い山の上も気温が下がる）
            let sn = ss(0.05, -0.1, tt) * (1.0 - ss(0.55, 0.75, sl));
            col = mix(col, snow, sn);
            if let Some(w) = water_h {
                col = mix(col, mud, ss(-0.2, 0.4, w[i] - hh));
            }
            col
        }).collect()
    }
    /// 地形の名所の色を混ぜる。戻り値：(色, 名所の水面（無ければ -1e9）)
    fn feature_tint(slf: &Bound<'_, Self>, d: &[V3], h: &[f64], slope: &[f64], mut col: Vec<V3>, river: Option<&[f64]>) -> R<(Vec<V3>, Vec<f64>)> {
        let py = slf.py();
        let n = h.len();
        if slf.borrow().feat_kind.is_empty() && slf.borrow().rivers <= 0.0 {
            return Ok((col, vec![-1e9; n]));
        }
        let rv: PyObject = match river { Some(r) => arr(py, r.to_vec(), &[n])?.unbind(), None => py.None() };
        let r = Planet::_nat(&sup(slf))?.call_method1("features_at", (rows3(py, d)?, arr(py, h.to_vec(), &[n])?, arr(py, slope.to_vec(), &[n])?, rv))?;
        let v = fv(&r)?;
        let mut water = vec![-1e9; n];
        for i in 0..n {
            let f = &v[8 * i..8 * i + 8];
            let w = f[3].clamp(0.0, 1.0);
            for k in 0..3 {
                col[i][k] = col[i][k] * (1.0 - w) + f[k] * w;
            }
            water[i] = f[6];
        }
        Ok((col, water))
    }
    /// 地表の点の気候 (気温, 湿り気)
    fn clim(slf: &Bound<'_, Self>, d: &[V3], h: &[f64]) -> R<Vec<(f64, f64)>> {
        let py = slf.py();
        let n = h.len();
        let r = Planet::_nat(&sup(slf))?.call_method1("climate", (rows3(py, d)?, arr(py, h.to_vec(), &[n])?))?;
        let v = fv(&r)?;
        Ok(v.chunks_exact(2).map(|c| (c[0], c[1])).collect())
    }
    fn cave_d(slf: &Bound<'_, Self>, q: &[V3]) -> R<Vec<f64>> {
        let py = slf.py();
        let r = Planet::_nat(&sup(slf))?.call_method1("cave_dist", (rows3(py, q)?,))?;
        fv(&r.get_item(0)?)
    }
}

#[pymethods]
impl EarthPlanet {
    #[new]
    #[pyo3(signature = (pdef, position, overrides=None))]
    fn new(py: Python<'_>, pdef: &Bound<'_, PyAny>, position: &Bound<'_, PyAny>, overrides: Option<&Bound<'_, PyAny>>)
        -> R<PyClassInitializer<Self>> {
        let mut base = Planet::base(py, pdef, position, overrides, 0.45)?;
        let d = base.defn.bind(py).clone();
        let g = |k: &str, dflt: f64| -> R<f64> { d.dget2(k, dflt)?.extract() };
        let gi = |k: &str, dflt: i64| -> R<i64> { d.dget2(k, dflt)?.call_method0("__int__")?.extract() };
        let mut e = Earth {
            sea: g("sea_level", 0.0)?, mountain_h: g("mountain_height", 45.0)?, hill_h: g("hill_height", 4.0)?,
            flat_r: g("spawn_flat_radius", 38.0)?, spawn_h: g("spawn_height", 3.0)?, n_caves: gi("caves", 220)?, n_ponds: gi("ponds", 260)?,
            ponds: vec![], cave_a: vec![], cave_b: vec![], cave_ra: vec![], cave_rb: vec![], cave_id: vec![],
            ck: vec![], cstart: vec![], cend: vec![], ccap: vec![], range_dist: 0.0, range_w: 0.0, range_h: 0.0, feat_kind: vec![], feat: vec![], rivers: d.dget2("rivers", 0.0)?.extract()?,
            relief: d.dget2("relief", 0.0)?.extract()?,
            deco: Deco { drip_share: g("dripstone_caves", 0.25)?, cavern_share: g("cavern_caves", 0.06)?, ..Default::default() },
        };
        if let Ok(sr) = d.dget1("spawn_range") {
            if !sr.is_none() {
                let v: Vec<f64> = sr.extract()?;
                if v.len() >= 2 {
                    e.range_dist = v[0];
                    e.range_w = v[1];
                }
                if v.len() >= 3 {
                    e.range_h = v[2];
                }
            }
        }
        // 地形の名所（Earth MOD）：[{"kind", "at": [x, z]（出現地点から地表に沿って m）, "radius", "height", "yaw"（度）, "seed"}]
        let mut feat_top = 0.0f64;
        if let Ok(fl) = d.dget1("features") {
            if !fl.is_none() {
                for f in fl.iter()? {
                    let f = f?;
                    let name: String = f.get_item("kind")?.extract()?;
                    let kind = crate::features::Kind::from_name(&name)
                        .ok_or_else(|| pyo3::exceptions::PyValueError::new_err(format!("地形の名所の種類 {name} がありません")))?;
                    let at: Vec<f64> = f.get_item("at")?.extract()?;
                    let (x, z) = (at[0], at.get(1).copied().unwrap_or(0.0));
                    let rf: f64 = f.get_item("radius")?.extract()?;
                    let hf: f64 = match f.dget1("height") { Ok(v) if !v.is_none() => v.extract()?, _ => 100.0 };
                    let yaw: f64 = match f.dget1("yaw") { Ok(v) if !v.is_none() => v.extract()?, _ => 0.0 };
                    let seed: i64 = match f.dget1("seed") { Ok(v) if !v.is_none() => v.extract()?, _ => 1 };
                    // 出現地点（+Y）から地表に沿って (x, z) m
                    let dist = (x * x + z * z).sqrt();
                    let a = dist / base.radius;
                    let dir = if dist < 1e-9 { [0.0, 1.0, 0.0] } else { unit([a.sin() * x / dist, a.cos(), a.sin() * z / dist]) };
                    let (t1, t2) = tangent(dir);
                    let (cy, sy) = (yaw.to_radians().cos(), yaw.to_radians().sin());
                    let e1 = [t1[0] * cy + t2[0] * sy, t1[1] * cy + t2[1] * sy, t1[2] * cy + t2[2] * sy];
                    let e2 = cross(dir, e1);
                    e.feat_kind.push(kind.index());
                    e.feat.extend_from_slice(&[dir[0], dir[1], dir[2], e1[0], e1[1], e1[2], e2[0], e2[1], e2[2], rf, hf, seed as f64]);
                    feat_top = feat_top.max(hf + 500.0);
                }
            }
        }
        // 山・丘のほかに、台地（90 m）・砂丘（8 m）・陸の土台（45 m）の分
        base.bound = base.radius + e.mountain_h * 1.4 + e.hill_h * 2.0 + 160.0 + feat_top + volcano_top(&Planet::defn_of(&base, py))?;
        base.amp = e.mountain_h;
        // 池・洞窟を作る間の高さは、それらの無い地形で計算する
        let c = v3(base.center.bind(py))?;
        let shape = core(py)?.getattr("PlanetShape")?.call1((base.radius, base.amp, base.freq, base.seed, c.to_vec(), earth_params(py, &e, true)?))?;
        let bare = Bare { shape };
        make_ponds(py, &mut e, &bare, base.radius, base.seed)?;
        make_caves(py, &mut e, &bare, base.radius, base.seed)?;
        let f1 = |v: Vec<f64>| -> R<PyObject> { let n = v.len(); Ok(arr(py, v, &[n])?.unbind()) };
        let i1 = |v: &Vec<i64>| -> R<PyObject> { Ok(iarr(py, v.clone(), &[v.len()])?.unbind()) };
        let pd: Vec<V3> = e.ponds.iter().map(|p| p.0).collect();
        let me = EarthPlanet {
            sea: e.sea, mountain_h: e.mountain_h, hill_h: e.hill_h, flat_r: e.flat_r, spawn_h: e.spawn_h, n_caves: e.n_caves, n_ponds: e.n_ponds,
            ponds_dir: rows3(py, &pd)?.unbind(),
            ponds_rad: f1(e.ponds.iter().map(|p| p.1).collect())?,
            ponds_depth: f1(e.ponds.iter().map(|p| p.2).collect())?,
            ponds_level: f1(e.ponds.iter().map(|p| p.3).collect())?,
            cave_a: rows3(py, &e.cave_a)?.unbind(), cave_b: rows3(py, &e.cave_b)?.unbind(),
            cave_ra: f1(e.cave_ra.clone())?, cave_rb: f1(e.cave_rb.clone())?, cave_id: i1(&e.cave_id)?,
            ck: i1(&e.ck)?, cstart: i1(&e.cstart)?, cend: i1(&e.cend)?, ccap: i1(&e.ccap)?, bare: py.None(),
            range_dist: e.range_dist, range_w: e.range_w, range_h: e.range_h, feat_kind: e.feat_kind.clone(), feat: e.feat.clone(), rivers: e.rivers, relief: e.relief,
            cave_kind: e.deco.kind.clone(), cave_drips: e.deco.drips.clone(), cave_lakes: e.deco.lakes.clone(), cave_ores: e.deco.ores.clone(),
            caverns: e.deco.caverns.clone(), cave_halls: e.deco.halls.clone(), cave_lime: e.deco.lime.clone(),
        };
        Ok(PyClassInitializer::from(base).add_subclass(me))
    }
    #[classattr]
    const CELL: f64 = CELL;
    #[classattr]
    const MARGIN: f64 = MARGIN;
    #[getter]
    fn has_water(&self) -> bool {
        true
    }
    #[getter]
    fn has_caves(&self) -> bool {
        true
    }

    fn _ang<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>, rf: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let v = ang(&v3s(dirs)?, v3(rf)?, sup(slf).borrow().radius);
        let n = v.len();
        arr(slf.py(), v, &[n])
    }
    /// 池を除いた地表の高さ（半径からの m）
    fn height0<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        Planet::_nat(&sup(slf))?.call_method1("height0", (rows3(slf.py(), &v3s(dirs)?)?,))
    }
    /// 出現地点から地表に沿って (x, z) m 離れた方向
    fn _dir_at<'py>(slf: &Bound<'py, Self>, ox: f64, oz: f64) -> Bound<'py, PyAny> {
        super::construct::a1(slf.py(), dir_at(sup(slf).borrow().radius, ox, oz))
    }
    fn _index_caves(slf: &Bound<'_, Self>) -> R<()> {
        let py = slf.py();
        let mut e = Self::earth(slf)?;
        index_caves(&mut e);
        let i1 = |v: &Vec<i64>| -> R<PyObject> { Ok(iarr(py, v.clone(), &[v.len()])?.unbind()) };
        let mut b = slf.borrow_mut();
        b.ck = i1(&e.ck)?;
        b.cstart = i1(&e.cstart)?;
        b.cend = i1(&e.cend)?;
        b.ccap = i1(&e.ccap)?;
        b.bare = py.None();
        Ok(())
    }
    #[staticmethod]
    fn _key<'py>(py: Python<'py>, g: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let sh = shape_of(g)?;
        let v = super::construct::iv(g)?;
        let out: Vec<i64> = v.chunks_exact(3).map(|x| key3([x[0], x[1], x[2]])).collect();
        iarr(py, out, &sh[..sh.len() - 1])
    }
    /// Rust の地形（PlanetShape）に渡す地球型の値。empty：池・洞窟の無い地形
    #[pyo3(signature = (empty=false))]
    fn _earth_params<'py>(slf: &Bound<'py, Self>, empty: bool) -> R<Bound<'py, PyDict>> {
        earth_params(slf.py(), &Self::earth(slf)?, empty)
    }
    fn _native_params<'py>(slf: &Bound<'py, Self>) -> R<Bound<'py, PyTuple>> {
        let py = slf.py();
        let (r, a, f, s) = { let p = &sup(slf).borrow(); (p.radius, p.amp, p.freq, p.seed) };
        Ok(PyTuple::new_bound(py, [r.into_py(py), a.into_py(py), f.into_py(py), s.into_py(py), Self::_earth_params(slf, false)?.into_any().unbind()]))
    }
    #[pyo3(signature = (q, grad=false))]
    fn cave_dist<'py>(slf: &Bound<'py, Self>, q: &Bound<'py, PyAny>, grad: bool) -> R<Bound<'py, PyAny>> {
        let r = Planet::_nat(&sup(slf))?.call_method1("cave_dist", (rows3(slf.py(), &v3s(q)?)?,))?;
        if grad { Ok(r) } else { r.get_item(0) }
    }
    /// center_local の周り radius 以内にあるカプセルの番号
    fn caves_near<'py>(slf: &Bound<'py, Self>, center_local: &Bound<'py, PyAny>, radius: f64) -> R<Bound<'py, PyAny>> {
        let c = v3(center_local)?;
        let e = Self::earth(slf)?;
        let out: Vec<i64> = (0..e.cave_a.len()).filter(|&k| seg_dist(c, e.cave_a[k], e.cave_b[k], e.cave_ra[k], e.cave_rb[k]).0 < radius)
            .map(|k| k as i64).collect();
        let n = out.len();
        iarr(slf.py(), out, &[n])
    }
    pub(crate) fn water_depth<'py>(slf: &Bound<'py, Self>, p: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let (d, r) = Planet::dirs_of(&v3s(p)?, Planet::ctr(&sup(slf))?);
        let s = Self::sample_v(slf, &d)?;
        let mut v: Vec<f64> = s.iter().zip(&r).map(|(s, r)| if s[1] > s[0] && *r > s[0] - 1.0 { s[1] - r } else { -1e9 }).collect();   // （湖底より 1 m 以上下の地中は水の外：湖の下を通るトンネル・地下駅が水の中になっていた。A-47）
        let fl = Planet::floods_now(&sup(slf))?;
        if !fl.is_empty() {
            for (k, (dd, rr)) in d.iter().zip(&r).enumerate() {
                v[k] = v[k].max(crate::flood_depth(&fl, [dd[0] * rr, dd[1] * rr, dd[2] * rr]));
            }
        }
        // 地底湖（A-40）。くり抜き（線路のトンネル・地下駅）の中は数えない（A-47）
        let lakes = slf.borrow().cave_lakes.clone();
        if !lakes.is_empty() {
            let mut wet: Vec<(usize, f64, [f64; 3])> = vec![];
            for (k, (dd, rr)) in d.iter().zip(&r).enumerate() {
                let q = [dd[0] * rr, dd[1] * rr, dd[2] * rr];
                let w = crate::flood_depth(&lakes, q);
                if w > v[k] {
                    wet.push((k, w, q));
                }
            }
            if !wet.is_empty() {
                let qs: Vec<[f64; 3]> = wet.iter().map(|x| x.2).collect();
                let inb: Vec<bool> = Planet::_nat(&sup(slf))?.call_method1("in_bores", (qs,))?.extract()?;
                for ((k, w, _), b) in wet.into_iter().zip(inb) {
                    if !b {
                        v[k] = w;
                    }
                }
            }
        }
        let n = v.len();
        arr(slf.py(), v, &[n])
    }
    /// 高さ（m）と傾き（0=平ら〜1=垂直）から地表の色
    #[pyo3(signature = (h, slope, water_h=None))]
    fn palette<'py>(slf: &Bound<'py, Self>, h: &Bound<'py, PyAny>, slope: &Bound<'py, PyAny>, water_h: Option<&Bound<'py, PyAny>>) -> R<Bound<'py, PyAny>> {
        let w = match water_h { Some(w) if !w.is_none() => Some(fv(w)?), _ => None };
        let col = slf.borrow().pal(&fv(h)?, &fv(slope)?, w.as_deref(), &[]);
        rows3(slf.py(), &col)
    }
    pub(crate) fn surface_color<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>, r: &Bound<'py, PyAny>, normals: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let d = v3s(dirs)?;
        let n = v3s(normals)?;
        let rad = sup(slf).borrow().radius;
        let h: Vec<f64> = fv(r)?.iter().map(|x| x - rad).collect();
        let slope: Vec<f64> = d.iter().zip(&n).map(|(d, n)| ((1.0 - dot(*n, *d).clamp(0.0, 1.0)) * 3.3).clamp(0.0, 1.0)).collect();
        // 水面：タイルを作らずに（新しい場所でタイルを大量に作ると止まる。X-15）
        let sq = Planet::_nat(&sup(slf))?.call_method1("sample_quick", (rows3(slf.py(), &d)?,))?;
        let w: Vec<f64> = fv(&sq)?.chunks_exact(2).map(|s| s[1] - rad).collect();
        let cl = Self::clim(slf, &d, &h)?;
        let col = slf.borrow().pal(&h, &slope, Some(&w), &cl);
        // 鉱石の色の後に名所の色（名所の地面が勝つように）
        let col = Planet::tint(&sup(slf), &d, &h, col)?;
        let col = Self::feature_tint(slf, &d, &h, &slope, col, None)?.0;
        let col = Planet::pave_tint(&sup(slf), &d, col, false)?;
        rows3(slf.py(), &col)
    }
    fn _cave_res<'py>(slf: &Bound<'py, Self>) -> R<Bound<'py, PyAny>> {
        Planet::defn(&sup(slf)).dget1("cave_resource")
    }
    /// 地形の PlanetShape に渡す洞窟の飾り（A-40）：(大空洞, 岩の円錐, 地底湖) の平らな並び
    #[getter]
    fn _cave_deco(&self) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        (self.cave_halls.iter().flatten().copied().collect(), self.cave_drips.iter().flatten().copied().collect(),
         self.cave_lakes.iter().flatten().copied().collect())
    }
    /// 惑星ローカルの点から radius 以内の大空洞の箱 [(lo, hi)]（洞窟の描画で、細かく作る所）
    fn deco_boxes(&self, center_local: [f64; 3], radius: f64) -> Vec<([f64; 3], [f64; 3])> {
        self.cave_halls.iter().filter(|h| norm(sub([h[0], h[1], h[2]], center_local)) < radius + h[3] + 2.0).map(|h| {
            let m = h[3].max(h[4]) + 1.5;
            ([h[0] - m, h[1] - m, h[2] - m], [h[0] + m, h[1] + m, h[2] + m])
        }).collect()
    }
    pub(crate) fn resource_at<'py>(slf: &Bound<'py, Self>, world_point: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let res = Self::_cave_res(slf)?;
        if res.is_truthy()? {
            let q = sub(v3(world_point)?, Planet::ctr(&sup(slf))?);
            let lim: f64 = Planet::defn(&sup(slf)).dget2("cave_resource_dist", 3.0)?.extract()?;
            let near_ore = ore_w(&slf.borrow().cave_ores, q) > 0.3;
            if near_ore && Self::cave_d(slf, &[q])?[0] < lim {
                return Ok(res);
            }
        }
        Planet::resource_at(&sup(slf), world_point)
    }
    /// 洞窟の壁のまわりに、鉱石の粒をまだらに見せる（掘るとその鉱石が出る範囲の目印）
    pub(crate) fn underground_tint<'py>(slf: &Bound<'py, Self>, local_pts: &Bound<'py, PyAny>, col: &Bound<'py, PyAny>) -> R<Bound<'py, PyAny>> {
        let py = slf.py();
        let res = Self::_cave_res(slf)?;
        let defn = Planet::defn(&sup(slf));
        let c = defn.dget1("cave_resource_color")?;
        let pts = v3s(local_pts)?;
        if !res.is_truthy()? || c.is_none() || pts.is_empty() {
            return Ok(col.clone());
        }
        let c = v3(&c)?;
        let d = Self::cave_d(slf, &pts)?;
        let lim: f64 = defn.dget2("cave_resource_dist", 3.0)?.extract()?;
        let seed = &sup(slf).borrow().seed;
        let q: Vec<V3> = pts.iter().map(|p| [p[0] * 1.1 + 5.0, p[1] * 1.1 + 5.0, p[2] * 1.1 + 5.0]).collect();
        let nz = fv(&core(py)?.call_method1("noise", (rows3(py, &q)?, seed + 77, 2))?)?;
        let cl = v3s(col)?;
        // 点の箱に触れる星鉱石のかたまり・鍾乳洞だけ調べる
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let (ores, lime) = {
            let b = slf.borrow();
            (spheres_in(&b.cave_ores, lo, hi, 0.5), spheres_in(&b.cave_lime, lo, hi, 0.5))
        };
        let limestone = [0.74, 0.69, 0.58];
        let out: Vec<V3> = (0..pts.len()).map(|i| {
            let mut o = cl[i];
            // 鍾乳洞の壁は明るい石灰岩の色
            if !lime.is_empty() {
                let lw = lime.iter().map(|s| 1.0 - ss(s[3] - 2.0, s[3], norm(sub(pts[i], [s[0], s[1], s[2]])))).fold(0.0, f64::max);
                let lw = lw * (1.0 - ss(lim - 0.5, lim + 1.0, d[i])) * 0.8;
                o = [o[0] * (1.0 - lw) + limestone[0] * lw, o[1] * (1.0 - lw) + limestone[1] * lw, o[2] * (1.0 - lw) + limestone[2] * lw];
            }
            if ores.is_empty() {
                return o;
            }
            // 星鉱石：洞窟のいちばん奥にだけ、びっしりと
            let near = (1.0 - ss(lim - 0.5, lim, d[i])) * ore_w(&ores, pts[i]);
            let spots = ss(0.45, 0.55, nz[i]);
            let w = near * (0.55 + 0.4 * spots);
            [o[0] * (1.0 - w) + c[0] * w, o[1] * (1.0 - w) + c[1] * w, o[2] * (1.0 - w) + c[2] * w]
        }).collect();
        rows3(py, &out)
    }
    pub(crate) fn far_samples<'py>(slf: &Bound<'py, Self>, dirs: &Bound<'py, PyAny>) -> R<Bound<'py, PyTuple>> {
        let py = slf.py();
        let d = v3s(dirs)?;
        let rad = sup(slf).borrow().radius;
        // 遠景では池は省略（海だけ）。高さと川の水面を 1 回で（A-29：高さを 3 回計算していた）
        let hr = fv(&Planet::_nat(&sup(slf))?.call_method1("height_rw", (rows3(py, &d)?,))?)?;
        let h: Vec<f64> = hr.chunks_exact(2).map(|c| c[0]).collect();
        let rw: Vec<f64> = hr.chunks_exact(2).map(|c| c[1]).collect();
        let sea = slf.borrow().sea;
        // 傾きは近くの高さとの差から
        let e = 3.0 / rad;
        let d2: Vec<V3> = d.iter().map(|x| { let (t1, _) = tangent(*x); unit([x[0] + t1[0] * e, x[1] + t1[1] * e, x[2] + t1[2] * e]) }).collect();
        let h2 = fv(&Self::height0(slf, &rows3(py, &d2)?)?)?;
        let slope: Vec<f64> = h2.iter().zip(&h).map(|(a, b)| ((a - b).abs() / 3.0).clamp(0.0, 1.0)).collect();
        let cl = Self::clim(slf, &d, &h)?;
        let col = slf.borrow().pal(&h, &slope, None, &cl);
        let col = Planet::tint(&sup(slf), &d, &h, col)?;
        let (col, fwater) = Self::feature_tint(slf, &d, &h, &slope, col, Some(&rw))?;
        let mut col = Planet::pave_tint(&sup(slf), &d, col, true)?;
        let mut r = vec![0.0; d.len()];
        for i in 0..d.len() {
            // 海と、名所の湖（入り江・石灰棚・段々の湖・峡谷の川）
            let lvl = sea.max(fwater[i]);
            let wet = lvl > h[i];
            if wet {
                col[i] = if fwater[i] > sea { [0.25, 0.55, 0.62] } else { [0.16, 0.33, 0.55] };
            }
            r[i] = rad + if wet { lvl } else { h[i] };
        }
        let n = r.len();
        Ok(PyTuple::new_bound(py, [arr(py, r, &[n])?, rows3(py, &col)?]))
    }
}

#[allow(dead_code)]
fn _unused(o: &Bound<'_, PyAny>) -> R<()> {
    let _ = opt(o, "x")?;
    Ok(())
}
