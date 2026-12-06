//! 描画：星（PlanetView）と地表の区画（TerrainPatch）

use crate::game::planet::{pla, Planet};
use super::*;

// ---------------------------------------------------------------- PlanetView
/// 遠景用の粗い球（キューブスフィア）
#[pyclass(module = "main.client.render", subclass, dict)]
#[allow(non_snake_case)]
pub struct PlanetView {
    /// CUT（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_CUT: Option<PyObject>,
    /// base（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_base: Option<PyObject>,
    /// cut（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_cut: Option<PyObject>,
    /// dirs（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_dirs: Option<PyObject>,
    /// frame_key（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_frame_key: Option<PyObject>,
    /// mesh（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_mesh: Option<PyObject>,
    /// p（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_p: Option<PyObject>,
    /// pos（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_pos: Option<PyObject>,
    /// root（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_root: Option<PyObject>,
    /// tris（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_tris: Option<PyObject>,
    /// verts（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_verts: Option<PyObject>,
    /// 距離で細かさを変える遠景（A-01）
    pub lod: Option<Box<super::planet_lod::Lod>>,
    /// 遠景の内側（詳細な地表のまわり。planet_lod.rs）のメッシュ
    pub lod_inner: Option<PyObject>,
    /// 草・木（A-02。定義に "vegetation": true の惑星だけ）：(草のメッシュ, 木のメッシュ)
    pub veg: Option<Box<super::vegetation::Veg>>,
    pub veg_mesh: Option<(PyObject, PyObject)>,
}

#[pymethods]
impl PlanetView {
    /// 詳細な地表の下に沈める深さ (m)
    #[classattr]
    #[allow(non_snake_case)]
    pub(crate) fn SINK() -> f64 {
        60.0
    }
    #[new]
    #[pyo3(signature = (*_a, **_k))]
    pub(crate) fn new(_a: &Bound<'_, PyTuple>, _k: Option<&Bound<'_, PyDict>>) -> Self {
        PlanetView { a_CUT: None, a_base: None, a_cut: None, a_dirs: None, a_frame_key: None, a_mesh: None, a_p: None, a_pos: None, a_root: None, a_tris: None, a_verts: None, lod: None, lod_inner: None, veg: None, veg_mesh: None }
    }
    #[pyo3(signature = (parent, loader, planet, n=48))]
    pub(crate) fn __init__(slf: &Bound<'_, Self>, parent: &B<'_>, loader: &B<'_>, planet: &B<'_>, n: usize) -> R<()> {
        let _ = (loader, n);
        let py = slf.py();
        Self::sa_p(slf, planet)?;
        let root = parent.call_method1("attachNewNode", (format!("planet_{}", planet.getattr("id")?.str()?),))?;
        Self::sa_root(slf, &root)?;
        let mesh = dmesh(py, &root, "far")?;
        terrain_mode(py, &mesh)?;
        Self::sa_mesh(slf, &mesh)?;
        let inner = dmesh(py, &root, "far_in")?;
        terrain_mode(py, &inner)?;
        slf.borrow_mut().lod_inner = Some(inner.unbind());
        Self::sa_frame_key(slf, py.None())?;
        let radius = f64of(&planet.getattr("radius")?)?;
        slf.borrow_mut().lod = Some(Box::new(super::planet_lod::Lod::new(radius)));
        // 草・木
        if get(&planet.getattr("defn")?, "vegetation", false.into_py(py))?.is_truthy()? {
            let path = imp(py, "main.paths")?.getattr("TEXTURES")?.call_method1("__truediv__", ("plants.png",))?.str()?;
            let tex = rmod(py)?.call_method1("load_texture", (py.None(), path))?;
            let mk = |name: &str| -> R<PyObject> {
                let m = dmesh(py, &root, name)?;
                let n = m.getattr("np")?;
                n.call_method1("setTwoSided", (true,))?;
                if tex.is_truthy()? {
                    n.call_method1("setTexture", (&tex, 1))?;
                }
                if let Ok(mid) = m.getattr("mid") {
                    let _ = crate::game::gfx::view(py)?.call_method1("mesh_cutoff", (mid, 0.5));
                }
                Ok(m.unbind())
            };
            let (g, t) = (mk("grass")?, mk("trees")?);
            // 風で揺らす（草はよく、木は梢だけ少し）。前の画面（alpedia_view）では無いので、無ければ何もしない
            for (m, k) in [(&g, 0.12f32), (&t, 0.35f32)] {
                if let Ok(mid) = m.bind(py).getattr("mid") {
                    let _ = crate::game::gfx::view(py)?.call_method1("mesh_wind", (mid, k));
                }
            }
            let mut b = slf.borrow_mut();
            b.veg = Some(Box::default());
            b.veg_mesh = Some((g, t));
        }
        // 滝（A-07）：名所の崖・湖の段。惑星ローカルの決まった形なので 1 回だけ作る
        if let Ok(nat) = planet.call_method0("_nat") {
            if let Ok(ps) = nat.downcast::<crate::PlanetShape>() {
                let shape = ps.get().shape.clone();
                let falls = py.allow_threads(|| shape.waterfalls().clone());
                if !falls.is_empty() {
                    let ((v, t), (mv, mt)) = super::waterfall::build(&falls, sun(py)?, ambient(py)?);
                    let path = imp(py, "main.paths")?.getattr("TEXTURES")?.call_method1("__truediv__", ("waterfall.png",))?.str()?;
                    let tex = rmod(py)?.call_method1("load_texture", (py.None(), path))?;
                    for (name, v, t, flow) in [("waterfall", v, t, 0.55f32), ("waterfall_mist", mv, mt, 0.0f32)] {
                        let m = dmesh(py, &root, name)?;
                        let n = m.getattr("np")?;
                        n.call_method1("setTwoSided", (true,))?;
                        n.call_method1("setTransparency", (true,))?;
                        n.call_method1("setDepthWrite", (false,))?;
                        if tex.is_truthy()? {
                            n.call_method1("setTexture", (&tex, 1))?;
                        }
                        m.call_method1("set", (f32_2(py, v, 12)?, i64_2(py, t, 3)?))?;
                        // 水の絵を下へ流す（前の画面では無いので、無ければそのまま）
                        if flow > 0.0 {
                            if let Ok(mid) = m.getattr("mid") {
                                let _ = crate::game::gfx::view(py)?.call_method1("mesh_flow", (mid, flow));
                            }
                        }
                    }
                }
            }
        }
        // 最初は遠くから見た形（いちばん粗い区画）
        let far = [0.0, 0.0, radius * 1e3];
        Self::_lod_update(slf, far, None)?;
        Ok(())
    }
    /// 描画の重さの内訳 [(名前, 秒)] を取り出して 0 に戻す（開発用）
    #[staticmethod]
    pub(crate) fn prof_take() -> Vec<(String, f64)> {
        let mut p = super::RPROF.lock().unwrap_or_else(|e| e.into_inner());
        let out = super::RPROF_PARTS.iter().zip(p.iter()).map(|(k, v)| (k.to_string(), *v)).collect();
        *p = [0.0; 10];
        out
    }
    /// 遠景の区画の数（調べる用）：(覚えている区画, 選んだ区画, 外側の区画, 内側の区画, 作った区画の累計, 足りない区画)
    pub(crate) fn lod_stats(slf: &Bound<'_, Self>) -> (usize, usize, usize, usize, u64, usize) {
        match slf.borrow().lod.as_ref() { Some(l) => l.stats(), None => (0, 0, 0, 0, 0, 0) }
    }
    /// 遠景の細かさの範囲（区画の大きさ × k より近ければ分ける。基準は planet_lod::SPLIT_K。A-34）
    pub(crate) fn set_split(slf: &Bound<'_, Self>, k: f64) {
        if let Some(l) = slf.borrow_mut().lod.as_mut() {
            l.split_k = k.clamp(1.0, 12.0);
        }
    }
    /// patch_frame：この惑星の詳細な地表の範囲 (上, 接線1, 接線2, 半径, 半幅) か None
    #[pyo3(signature = (origin, player_pos=None, patch_frame=None))]
    pub(crate) fn update(slf: &Bound<'_, Self>, origin: &B<'_>, player_pos: Option<&B<'_>>, patch_frame: Option<&B<'_>>) -> R<()> {
        let p = Self::ga_p(slf)?;
        let ctr = v3(&p.getattr("center")?)?;
        let o = v3(origin)?;
        Self::ga_root(slf)?.call_method1("setPos", (ctr[0] - o[0], ctr[1] - o[1], ctr[2] - o[2]))?;
        let cam = match player_pos.filter(|x| !x.is_none()) { Some(pp) => v3(pp)?, None => o };
        let cam = [cam[0] - ctr[0], cam[1] - ctr[1], cam[2] - ctr[2]];
        let frame = match patch_frame.filter(|x| !x.is_none()) {
            None => None,
            Some(f) => Some((v3(&f.get_item(0)?)?, v3(&f.get_item(1)?)?, v3(&f.get_item(2)?)?, f64of(&f.get_item(3)?)?, f64of(&f.get_item(4)?)?)),
        };
        Self::_lod_update(slf, cam, frame)?;
        Self::_veg_update(slf, cam)
    }
}

impl PlanetView {
    fn _veg_update(slf: &Bound<'_, Self>, cam: [f64; 3]) -> R<()> {
        let py = slf.py();
        let p = Self::ga_p(slf)?;
        let mut veg = match slf.borrow_mut().veg.take() { Some(v) => v, None => return Ok(()) };
        let res = veg.update(&p, cam);
        slf.borrow_mut().veg = Some(veg);
        let (g, t) = res?;
        let meshes = slf.borrow().veg_mesh.as_ref().map(|(a, b)| (a.clone_ref(py), b.clone_ref(py)));
        let mut pt = std::time::Instant::now();
        if let Some((gm, tm)) = meshes {
            for (data, m) in [(g, gm), (t, tm)] {
                if let Some((v, tr)) = data {
                    m.bind(py).call_method1("set", (f32_2(py, v, 12)?, i64_2(py, tr, 3)?))?;
                }
            }
        }
        super::rprof(5, &mut pt);
        Ok(())
    }
    fn _lod_update(slf: &Bound<'_, Self>, cam: [f64; 3], frame: Option<([f64; 3], [f64; 3], [f64; 3], f64, f64)>) -> R<()> {
        let py = slf.py();
        let p = Self::ga_p(slf)?;
        let mut lod = match slf.borrow_mut().lod.take() { Some(l) => l, None => return Ok(()) };
        let res = lod.update(&p, cam, frame);
        slf.borrow_mut().lod = Some(lod);
        let (outer, inner) = res?;
        let mut pt = std::time::Instant::now();
        if let Some((v, t)) = outer {
            Self::ga_mesh(slf)?.call_method1("set", (f32_2(py, v, 12)?, i64_2(py, t, 3)?))?;
        }
        if let Some((v, t)) = inner {
            let m = slf.borrow().lod_inner.as_ref().map(|m| m.clone_ref(py));
            if let Some(m) = m {
                m.bind(py).call_method1("set", (f32_2(py, v, 12)?, i64_2(py, t, 3)?))?;
            }
        }
        super::rprof(2, &mut pt);
        Ok(())
    }
}

/// 地形の描き方にする（頂点の不透明さが高さ m。急な所に地層の縞。A-35）。前の画面（関数が無い）では何もしない
fn terrain_mode(py: Python<'_>, m: &B<'_>) -> R<()> {
    if let Ok(mid) = m.getattr("mid") {
        let _ = crate::game::gfx::view(py)?.call_method1("mesh_terrain", (mid, true));
    }
    Ok(())
}

// ---------------------------------------------------------------- TerrainPatch
/// プレイヤー周辺の詳細な地表（掘削跡も反映）と水面
#[pyclass(module = "main.client.render", subclass, dict)]
pub struct TerrainPatch {
    /// anchor（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_anchor: Option<PyObject>,
    /// carve_version（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_carve_version: Option<PyObject>,
    /// cells（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_cells: Option<PyObject>,
    /// center（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_center: Option<PyObject>,
    /// frame（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_frame: Option<PyObject>,
    /// loader（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_loader: Option<PyObject>,
    /// mesh（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_mesh: Option<PyObject>,
    /// planet（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_planet: Option<PyObject>,
    /// root（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_root: Option<PyObject>,
    /// shown（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_shown: Option<PyObject>,
    /// step（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_step: Option<PyObject>,
    /// version（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_version: Option<PyObject>,
    /// water（入れていなければ None。そのとき Python からは属性が無いのと同じ）
    pub a_water: Option<PyObject>,
    /// 動いて作り直すときの下ごしらえ（何フレームかに分けて高さと色を計算する。A-36）
    pub job: Option<Box<PatchJob>>,
    /// 今の格子の高さと色（くり抜きの細かいメッシュが増えただけのときは、これで作り直す。A-44）
    built: Option<Box<PatchJob>>,
    /// 前のフレームのプレイヤーの位置（惑星ローカル）と、動く向き・1 フレームに動く距離（なめらかにしたもの）
    last: Option<[f64; 3]>,
    vdir: [f64; 3],
    vstep: f64,
}

/// 地表の作り直しの下ごしらえ（A-36）：新しい格子の高さ（_tile_values）と色（surface_color）を、1 フレームに少しずつ計算する。
/// 前は動くたびに全部を 1 フレームで計算していて、詳細の範囲が 192 m だと 48 m ごとに 0.3 秒ほど止まった
pub struct PatchJob {
    planet: PyObject,
    /// 始めたときのプレイヤーの位置（惑星ローカル）。新しい格子の真ん中
    pos: [f64; 3],
    n: i64,
    d: Vec<f64>,
    sm: Vec<f64>,
    nrm: Vec<f64>,
    col: Vec<f64>,
}

/// 1 回に計算する点の数（高さ・色）。どちらも 1 回 5 ms ほど
const JOB_CHUNK_S: usize = 8192;
const JOB_CHUNK_C: usize = 3000;
/// 1 フレームにジョブに使う時間（秒）
const JOB_BUDGET: f64 = 0.004;
/// 速く動いていて間に合いそうにないとき、1 フレームに使ってよい時間の上限（秒）
const JOB_MAX: f64 = 0.012;
/// 半幅のこの割合だけ動いたら下ごしらえを始める・終わっていなくても仕上げる
const JOB_START: f64 = 0.1;
const JOB_FORCE: f64 = 0.45;

/// 格子の向き（単位ベクトル (m×m, 3)）
fn grid_dirs(up: [f64; 3], r0: f64, t1: [f64; 3], t2: [f64; 3], n: i64, step: f64) -> Vec<f64> {
    let m = (2 * n + 1) as usize;
    let g: Vec<f64> = (-n..=n).map(|k| k as f64 * step).collect();
    let mut d = vec![0.0f64; m * m * 3];
    for a in 0..m {
        for b in 0..m {
            let i = a * m + b;
            let mut v = [0.0; 3];
            for k in 0..3 {
                v[k] = up[k] * r0 + t1[k] * g[a] + t2[k] * g[b];
            }
            let nn = rnorm(&v);
            for k in 0..3 {
                d[i * 3 + k] = v[k] / nn;
            }
        }
    }
    d
}

/// 格子の点の法線（位置 d×r の格子の勾配。np.gradient と同じく中は中心差分、端は片側差分）。外向きにそろえる
fn grid_normals(d: &[f64], r: &[f64], m: usize) -> Vec<f64> {
    let at = |a: usize, b: usize, k: usize| { let i = a * m + b; d[i * 3 + k] * r[i] };
    let grad = |a: usize, b: usize, k: usize, axis: usize| -> f64 {
        let i = if axis == 0 { a } else { b };
        let f = |j: usize| if axis == 0 { at(j, b, k) } else { at(a, j, k) };
        if m < 2 {
            0.0
        } else if i == 0 {
            f(1) - f(0)
        } else if i == m - 1 {
            f(m - 1) - f(m - 2)
        } else {
            (f(i + 1) - f(i - 1)) / 2.0
        }
    };
    let mut nrm = vec![0.0f64; m * m * 3];
    for a in 0..m {
        for b in 0..m {
            let ex = [grad(a, b, 0, 0), grad(a, b, 1, 0), grad(a, b, 2, 0)];
            let ey = [grad(a, b, 0, 1), grad(a, b, 1, 1), grad(a, b, 2, 1)];
            let mut c = cross(ex, ey);
            let nn = rnorm(&c).max(1e-9);
            c = [c[0] / nn, c[1] / nn, c[2] / nn];
            let i = a * m + b;
            let sdot = c[0] * d[i * 3] + c[1] * d[i * 3 + 1] + c[2] * d[i * 3 + 2];
            let sg = if sdot > 0.0 { 1.0 } else if sdot < 0.0 { -1.0 } else { 0.0 };
            for k in 0..3 {
                nrm[i * 3 + k] = c[k] * sg;
            }
        }
    }
    nrm
}

#[pymethods]
impl TerrainPatch {
    #[new]
    #[pyo3(signature = (*_a, **_k))]
    pub(crate) fn new(_a: &Bound<'_, PyTuple>, _k: Option<&Bound<'_, PyDict>>) -> Self {
        TerrainPatch { a_anchor: None, a_carve_version: None, a_cells: None, a_center: None, a_frame: None, a_loader: None, a_mesh: None, a_planet: None, a_root: None, a_shown: None, a_step: None, a_version: None, a_water: None, job: None, built: None, last: None, vdir: [0.0; 3], vstep: 0.0 }
    }
    #[pyo3(signature = (parent, loader, cells=48, step=1.0))]
    pub(crate) fn __init__(slf: &Bound<'_, Self>, parent: &B<'_>, loader: &B<'_>, cells: i64, step: f64) -> R<()> {
        let py = slf.py();
        let root = parent.call_method1("attachNewNode", ("terrain_patch",))?;
        Self::sa_root(slf, &root)?;
        let pm = dmesh(py, &root, "patch")?;
        terrain_mode(py, &pm)?;
        Self::sa_mesh(slf, pm)?;
        let w = dmesh(py, &root, "water")?;
        let n = w.getattr("np")?;
        n.call_method1("setTransparency", (true,))?;
        n.call_method1("setDepthWrite", (false,))?;
        n.call_method1("setBin", ("transparent", 10))?;
        Self::sa_water(slf, w)?;
        Self::sa_loader(slf, loader)?;
        Self::sa_cells(slf, cells)?;
        Self::sa_step(slf, step)?;
        Self::sa_anchor(slf, py.None())?;
        Self::sa_planet(slf, py.None())?;
        Self::sa_version(slf, -1)?;
        Self::sa_carve_version(slf, -1)?;
        Self::sa_center(slf, np(py)?.call_method1("zeros", (3,))?)?;
        Ok(())
    }
    /// この惑星の上に詳細な地表を出しているなら (上, 接線1, 接線2, 半径, 半幅)（遠景の球を沈める範囲）
    pub(crate) fn frame_for<'py>(slf: &Bound<'py, Self>, planet: &B<'py>) -> R<B<'py>> {
        let py = slf.py();
        let s = slf.as_any();
        if !Self::ga_planet(slf)?.is(planet) || !gd(s, "shown", tb(py, false)).is_truthy()? || Self::ga_anchor(slf)?.is_none() {
            return Ok(none(py));
        }
        Self::ga_frame(slf)
    }
    #[pyo3(signature = (planet, player_pos, origin, carve=None))]
    pub(crate) fn update(slf: &Bound<'_, Self>, planet: &B<'_>, player_pos: &B<'_>, origin: &B<'_>, carve: Option<&B<'_>>) -> R<()> {
        let py = slf.py();
        let s = slf.as_any();
        let root = Self::ga_root(slf)?;
        let pp = v3(player_pos)?;
        if planet.is_none() || {
            let c = v3(&planet.getattr("center")?)?;
            npnorm(py, [pp[0] - c[0], pp[1] - c[1], pp[2] - c[2]])? - f64of(&planet.getattr("radius")?)? > 400.0
        } {
            root.call_method0("hide")?;
            Self::sa_shown(slf, false)?;
            return Ok(());
        }
        Self::sa_shown(slf, true)?;
        root.call_method0("show")?;
        let carve = carve.filter(|c| !c.is_none());
        let cv = match carve { Some(c) => c.getattr("version")?, None => tb(py, -1) };
        let anchor = Self::ga_anchor(slf)?;
        let need = !Self::ga_planet(slf)?.is(planet) || anchor.is_none() || !Self::ga_version(slf)?.eq(planet.getattr("version")?)?
            || !cv.eq(Self::ga_carve_version(slf)?)?;
        let carve_o = carve.cloned().unwrap_or_else(|| none(py));
        // くり抜きの細かいメッシュ（CarveView）が増えただけ：高さ・色は前のを使い、地面の穴だけ作り直す（A-44：前は
        // 地下駅などの大きなくり抜きに近づくと、チャンクが増えるたびに高さと色を全部計算し直して、何秒も固まった）
        let carve_only = need && Self::ga_planet(slf)?.is(planet) && !anchor.is_none()
            && Self::ga_version(slf)?.eq(planet.getattr("version")?)?;
        let n_now: i64 = Self::ga_cells(slf)?.extract()?;
        let reuse = if carve_only { slf.borrow_mut().built.take().filter(|b| b.n == n_now && b.planet.bind(py).is(planet)) } else { None };
        if let Some(b) = reuse {
            let pc = v3(&planet.getattr("center")?)?;
            let wp = np3(py, [b.pos[0] + pc[0], b.pos[1] + pc[1], b.pos[2] + pc[2]]);
            let mut pt = std::time::Instant::now();
            Self::build_impl(slf, planet, &wp, carve, Some(&b))?;
            super::rprof(6, &mut pt);
        } else if need {
            // 惑星が変わった・掘った・最初：すぐ全部作り直す
            slf.borrow_mut().job = None;
            let mut pt = std::time::Instant::now();
            s.call_method1("_build", (planet, player_pos, &carve_o))?;
            super::rprof(6, &mut pt);
            if let Ok(mut p) = super::RPROF.lock() {
                p[7] += 1.0;
            }
        } else {
            // 動いた：何フレームかに分けて下ごしらえし、できたら入れ替える（A-36）
            // anchor・center は惑星ローカル（惑星が公転で動いても描き直さない。L-08）
            let a = v3(&anchor)?;
            let pc = v3(&planet.getattr("center")?)?;
            let pl_local = [pp[0] - pc[0], pp[1] - pc[1], pp[2] - pc[2]];
            let hw = f64of(&Self::ga_step(slf)?)? * f64of(&Self::ga_cells(slf)?)?;
            let rel = [pl_local[0] - a[0], pl_local[1] - a[1], pl_local[2] - a[2]];
            let moved = npnorm(py, rel)?;
            let n: i64 = Self::ga_cells(slf)?.extract()?;
            // 動く向きと速さ（1 フレームあたり。なめらかに）
            {
                let mut me = slf.borrow_mut();
                if let Some(l) = me.last {
                    let st = [pl_local[0] - l[0], pl_local[1] - l[1], pl_local[2] - l[2]];
                    let sl = rnorm(&st);
                    if sl < hw * 0.5 {
                        let k = 0.1;
                        me.vstep = me.vstep * (1.0 - k) + sl * k;
                        let v = [me.vdir[0] * (1.0 - k) + st[0] * k, me.vdir[1] * (1.0 - k) + st[1] * k, me.vdir[2] * (1.0 - k) + st[2] * k];
                        me.vdir = v;
                    }
                }
                me.last = Some(pl_local);
            }
            let (vdir, vstep) = {
                let me = slf.borrow();
                let vn = rnorm(&me.vdir);
                (if vn > 1e-9 { [me.vdir[0] / vn, me.vdir[1] / vn, me.vdir[2] / vn] } else { [0.0; 3] }, me.vstep)
            };
            // 動く向きに、格子の真ん中からどれだけ先にいるか
            let ahead = rel[0] * vdir[0] + rel[1] * vdir[1] + rel[2] * vdir[2];
            let stale = match slf.borrow().job.as_ref() {
                Some(j) => j.n != n || !j.planet.bind(py).is(planet)
                    || ((j.pos[0] - pl_local[0]).powi(2) + (j.pos[1] - pl_local[1]).powi(2) + (j.pos[2] - pl_local[2]).powi(2)).sqrt() > hw * 0.6,
                None => false,
            };
            if stale {
                slf.borrow_mut().job = None;
            }
            if slf.borrow().job.is_none() && (ahead > hw * JOB_START || moved > hw * JOB_FORCE) {
                // 新しい格子の真ん中は、できあがる頃にいそうな所（動く向きに、下ごしらえの 80 フレームほど先。半幅の 3 割まで）
                let lead = (vstep * 80.0).min(hw * 0.3);
                let pos = [pl_local[0] + vdir[0] * lead, pl_local[1] + vdir[1] * lead, pl_local[2] + vdir[2] * lead];
                let wp = np3(py, [pos[0] + pc[0], pos[1] + pc[1], pos[2] + pc[2]]);
                let job = Self::job_new(slf, planet, &wp, pos, n)?;
                slf.borrow_mut().job = Some(Box::new(job));
            }
            if slf.borrow().job.is_some() {
                let mut pt = std::time::Instant::now();
                let budget = if moved > hw * JOB_FORCE { f64::INFINITY } else { JOB_BUDGET };
                // 仕上げる所（半幅の JOB_FORCE）までに終わるよう、動いた割合より遅れていたら多めに進める
                let target = ((ahead.max(0.0) - hw * JOB_START) / (hw * (JOB_FORCE - JOB_START))).clamp(0.0, 1.0);
                if Self::job_step(slf, planet, budget, target)? {
                    let job = slf.borrow_mut().job.take().unwrap();
                    let wp = np3(py, [job.pos[0] + pc[0], job.pos[1] + pc[1], job.pos[2] + pc[2]]);
                    Self::build_impl(slf, planet, &wp, carve, Some(&job))?;
                    if let Ok(mut p) = super::RPROF.lock() {
                        p[7] += 1.0;
                    }
                }
                super::rprof(6, &mut pt);
            }
        }
        let cl = v3(&Self::ga_center(slf)?)?;
        let pc = v3(&planet.getattr("center")?)?;
        let c = [cl[0] + pc[0], cl[1] + pc[1], cl[2] + pc[2]];
        let o = v3(origin)?;
        root.call_method1("setPos", (c[0] - o[0], c[1] - o[1], c[2] - o[2]))?;
        Ok(())
    }
    #[pyo3(signature = (pl, player_pos, carve=None))]
    pub(crate) fn _build(slf: &Bound<'_, Self>, pl: &B<'_>, player_pos: &B<'_>, carve: Option<&B<'_>>) -> R<()> {
        Self::build_impl(slf, pl, player_pos, carve, None)
    }
}

impl TerrainPatch {
    /// 格子の向きの元：プレイヤーの所の上向き・地表の半径・接線 2 本
    fn frame_of(pl: &B<'_>, player_pos: &B<'_>) -> R<([f64; 3], f64, [f64; 3], [f64; 3])> {
        let py = pl.py();
        let up_o = Planet::up(pla(&pl)?, &IntoPy::<PyObject>::into_py(player_pos, pl.py()).into_bound(pl.py())).map(|v| IntoPy::<PyObject>::into_py(v, pl.py()).into_bound(pl.py()))?;
        let up = v3(&up_o)?;
        let r0 = f64of(&Planet::surface_radius(pla(&pl)?, &IntoPy::<PyObject>::into_py(up_o.get_item(py.None())?, pl.py()).into_bound(pl.py())).map(|v| IntoPy::<PyObject>::into_py(v, pl.py()).into_bound(pl.py()))?.get_item(0)?)?;
        // 格子をスナップしてちらつきを防ぐ
        let rf = if up[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let mut t1 = cross(up, rf);
        let n1 = rnorm(&t1).max(1e-12);
        t1 = [t1[0] / n1, t1[1] / n1, t1[2] / n1];
        let t2 = cross(up, t1);
        Ok((up, r0, t1, t2))
    }

    fn job_new(slf: &Bound<'_, Self>, pl: &B<'_>, player_pos: &B<'_>, pos: [f64; 3], n: i64) -> R<PatchJob> {
        let step = f64of(&Self::ga_step(slf)?)?;
        let (up, r0, t1, t2) = Self::frame_of(pl, player_pos)?;
        let d = grid_dirs(up, r0, t1, t2, n, step);
        Ok(PatchJob { planet: pl.clone().unbind(), pos, n, d, sm: vec![], nrm: vec![], col: vec![] })
    }

    /// 下ごしらえを budget 秒まで進める（できた割合が target より遅れていれば JOB_MAX 秒まで）。全部できたら true
    fn job_step(slf: &Bound<'_, Self>, pl: &B<'_>, budget: f64, target: f64) -> R<bool> {
        let py = slf.py();
        let t0 = std::time::Instant::now();
        let mut job = match slf.borrow_mut().job.take() { Some(j) => j, None => return Ok(false) };
        let m = (2 * job.n + 1) as usize;
        let nv = m * m;
        let res = (|| -> R<bool> {
            loop {
                let ns = job.sm.len() / 2;
                let nc = job.col.len() / 3;
                if ns < nv {
                    let e = (ns + JOB_CHUNK_S).min(nv);
                    let mut pt = std::time::Instant::now();
                    let v = a2(&pl.call_method1("_tile_values", (f64_2(py, job.d[ns * 3..e * 3].to_vec(), 3)?,))?, 2)?;
                    super::rprof(8, &mut pt);
                    job.sm.extend_from_slice(&v.d);
                } else if job.nrm.is_empty() {
                    let r: Vec<f64> = (0..nv).map(|i| job.sm[i * 2]).collect();
                    job.nrm = grid_normals(&job.d, &r, m);
                } else if nc < nv {
                    let e = (nc + JOB_CHUNK_C).min(nv);
                    let r: Vec<f64> = (nc..e).map(|i| job.sm[i * 2]).collect();
                    let mut pt = std::time::Instant::now();
                    let v = a2(&pl.call_method1("surface_color", (f64_2(py, job.d[nc * 3..e * 3].to_vec(), 3)?, f64_1(py, r),
                                                                     f64_2(py, job.nrm[nc * 3..e * 3].to_vec(), 3)?))?, 3)?;
                    super::rprof(9, &mut pt);
                    job.col.extend_from_slice(&v.d);
                } else {
                    return Ok(true);
                }
                let el = t0.elapsed().as_secs_f64();
                // できた割合（色の方が 4 倍ほど重い）
                let frac = 0.2 * (job.sm.len() / 2) as f64 / nv as f64 + 0.8 * (job.col.len() / 3) as f64 / nv as f64;
                if el > budget && (frac >= target || el > JOB_MAX.max(budget)) {
                    return Ok(false);
                }
            }
        })();
        slf.borrow_mut().job = Some(job);
        res
    }

    /// 地表を作る。pre：下ごしらえ（高さと色。格子の真ん中は player_pos）
    fn build_impl(slf: &Bound<'_, Self>, pl: &B<'_>, player_pos: &B<'_>, carve: Option<&B<'_>>, pre: Option<&PatchJob>) -> R<()> {
        let py = slf.py();
        let npm = np(py)?;
        let carve = carve.filter(|c| !c.is_none());
        Self::sa_planet(slf, pl)?;
        Self::sa_version(slf, pl.getattr("version")?)?;
        Self::sa_carve_version(slf, match carve { Some(c) => c.getattr("version")?, None => tb(py, -1) })?;
        let use_carve = match carve { Some(c) => c.getattr("enabled")?.is_truthy()?, None => false };
        let (up, r0, t1, t2) = Self::frame_of(pl, player_pos)?;
        let n: i64 = Self::ga_cells(slf)?.extract()?;
        let step = f64of(&Self::ga_step(slf)?)?;
        Self::sa_frame(slf, (np3(py, up), np3(py, t1), np3(py, t2), r0, n as f64 * step))?;
        let m = (2 * n + 1) as usize;
        let g: Vec<f64> = (-n..=n).map(|k| k as f64 * step).collect();
        let nv = m * m;
        let pre = pre.filter(|j| j.n == n && j.d.len() == nv * 3 && j.sm.len() == nv * 2 && j.col.len() == nv * 3);
        let d = match pre { Some(j) => j.d.clone(), None => grid_dirs(up, r0, t1, t2, n, step) };
        let d_o = f64_2(py, d.clone(), 3)?;
        // 高さは地形から直接（当たり判定用の細かいタイル（0.25 m）を作らない。値はタイルと同じ。高速移動で止まらないように）
        let sm = match pre {
            Some(j) => A2 { d: j.sm.clone(), n: nv, m: 2 },
            None => {
                let mut pt = std::time::Instant::now();
                let v = a2(&pl.call_method1("_tile_values", (&d_o,))?, 2)?;
                super::rprof(8, &mut pt);
                v
            }
        };
        let mut r: Vec<f64> = (0..nv).map(|i| sm.d[i * 2]).collect();
        let wr: Vec<f64> = (0..nv).map(|i| sm.d[i * 2 + 1]).collect();
        let r_nat = r.clone();
        let center = v3(&pl.getattr("center")?)?;
        let craters = pl.getattr("craters")?;
        let has_craters = craters.is_truthy()?;
        if has_craters && !use_carve {
            let pts: Vec<f64> = (0..nv * 3).map(|j| center[j % 3] + d[j] * r[j / 3]).collect();
            let sv = a1(&Planet::sdf(pla(&pl)?, &IntoPy::<PyObject>::into_py(f64_2(py, pts, 3)?, pl.py()).into_bound(pl.py())).map(|v| IntoPy::<PyObject>::into_py(v, pl.py()).into_bound(pl.py()))?)?;
            let idx: Vec<usize> = (0..nv).filter(|&i| sv[i] > 1e-4).collect();
            if !idx.is_empty() {
                let mut maxr = f64::NEG_INFINITY;
                for c in craters.iter()? {
                    maxr = maxr.max(f64of(&c?.get_item(3)?)?);
                }
                let mut lo: Vec<f64> = idx.iter().map(|&i| r[i] - 2.2 * maxr).collect();
                let mut hi: Vec<f64> = idx.iter().map(|&i| r[i]).collect();
                for _ in 0..16 {
                    let mid: Vec<f64> = lo.iter().zip(hi.iter()).map(|(a, b)| (a + b) * 0.5).collect();
                    let pts: Vec<f64> = (0..idx.len() * 3).map(|j| center[j % 3] + d[idx[j / 3] * 3 + j % 3] * mid[j / 3]).collect();
                    let s2 = a1(&Planet::sdf(pla(&pl)?, &IntoPy::<PyObject>::into_py(f64_2(py, pts, 3)?, pl.py()).into_bound(pl.py())).map(|v| IntoPy::<PyObject>::into_py(v, pl.py()).into_bound(pl.py()))?)?;
                    for k in 0..idx.len() {
                        if s2[k] > 0.0 {
                            hi[k] = mid[k];
                        } else {
                            lo[k] = mid[k];
                        }
                    }
                }
                for (k, &i) in idx.iter().enumerate() {
                    r[i] = lo[k];
                }
            }
        }
        let mut inside = vec![false; nv];
        if use_carve && carve.unwrap().getattr("active")?.is_truthy()? {
            let lp: Vec<f64> = (0..nv * 3).map(|j| d[j] * r[j / 3]).collect();
            let ins = carve.unwrap().call_method1("contains", (f64_2(py, lp, 3)?,))?;
            for (i, x) in ins.iter()?.enumerate() {
                inside[i] = x?.is_truthy()?;
            }
            for i in 0..nv {
                r[i] -= if inside[i] { 0.08 } else { 0.0 }; // 掘削・洞窟の詳細メッシュを優先して見せる
            }
        }
        let pos: Vec<f64> = (0..nv * 3).map(|j| center[j % 3] + d[j] * r[j / 3]).collect();
        let ppv = v3(player_pos)?;
        Self::sa_anchor(slf, np3(py, [ppv[0] - center[0], ppv[1] - center[1], ppv[2] - center[2]]))?;
        let cen = [center[0] + up[0] * r0, center[1] + up[1] * r0, center[2] + up[2] * r0];
        Self::sa_center(slf, np3(py, [cen[0] - center[0], cen[1] - center[1], cen[2] - center[2]]))?;
        let rel: Vec<f64> = (0..nv * 3).map(|j| pos[j] - cen[j % 3]).collect();
        let nrm = grid_normals(&d, &r, m);
        let mut col = match pre {
            // 下ごしらえの色（法線は掘る前の地面から。掘った所は下で土の色にする）
            Some(j) => A2 { d: j.col.clone(), n: nv, m: 3 },
            None => {
                let nrm_o = f64_2(py, nrm.clone(), 3)?;
                let mut pt = std::time::Instant::now();
                let v = a2(&pl.call_method1("surface_color", (&d_o, f64_1(py, r_nat.clone()), &nrm_o,))?, 3)?;
                super::rprof(9, &mut pt);
                v
            }
        };
        slf.borrow_mut().built = Some(Box::new(PatchJob { planet: pl.clone().unbind(), pos: [ppv[0] - center[0], ppv[1] - center[1], ppv[2] - center[2]],
            n, d: d.clone(), sm: sm.d.clone(), nrm: vec![], col: col.d.clone() }));
        // 掘った所は土の色に
        if has_craters && !use_carve {
            let dirt = [0.45, 0.33, 0.22];
            for i in 0..nv {
                let depth = ((r_nat[i] - r[i]) / 1.0).clamp(0.0, 1.0);
                for k in 0..3 {
                    col.d[i * 3 + k] = col.d[i * 3 + k] * (1.0 - depth) + dirt[k] * depth;
                }
            }
        }
        let s_ = sun(py)?;
        let amb = ambient(py)?;
        let prad = f64of(&pl.getattr("radius")?)?;
        let mut v = vec![0f32; nv * 12];
        for a in 0..m {
            for b in 0..m {
                let i = a * m + b;
                let nn = [nrm[i * 3], nrm[i * 3 + 1], nrm[i * 3 + 2]];
                let sh = shade_rs(s_, amb, nn, col.r3(i));
                let rr = &mut v[i * 12..i * 12 + 12];
                for k in 0..3 {
                    rr[k] = rel[i * 3 + k] as f32;
                    rr[3 + k] = nn[k] as f32;
                    rr[6 + k] = sh[k] as f32;
                }
                rr[9] = (r[i] - prad) as f32;                    // 地形の描き方：不透明さの所に高さ（崖の地層。A-35）
                rr[10] = (g[a] / 4.0) as f32;
                rr[11] = (g[b] / 4.0) as f32;
            }
        }
        let mut quads: Vec<[i64; 4]> = vec![];
        for a in 0..m - 1 {
            for b in 0..m - 1 {
                let i = (a * m + b) as i64;
                let mm = m as i64;
                quads.push([i, i + mm, i + mm + 1, i + 1]);
            }
        }
        if inside.iter().any(|x| *x) {
            quads.retain(|q| !q.iter().all(|&k| inside[k as usize]));
        }
        let tris: Vec<i64> = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
        let mesh = Self::ga_mesh(slf)?;
        mesh.call_method1("set", (f32_2(py, v, 12)?, i64_2(py, tris, 3)?))?;
        let rm = rmod(py)?;
        let tex = rm.call_method1("load_texture", (Self::ga_loader(slf)?, get(&pl.getattr("defn")?, "texture", py.None())?))?;
        if tex.is_truthy()? {
            mesh.getattr("np")?.call_method1("setTexture", (tex, 1))?;
        }
        // 水面
        let water = Self::ga_water(slf)?;
        if pl.getattr("has_water")?.is_truthy()? {
            // 掘った穴に満ちた水：穴の上の格子点（少し外まで）は、その水面の高さにする（外側は地面の下で見えない）
            let mut wr = wr.clone();
            let mut wet: Vec<bool> = (0..nv).map(|i| wr[i] > r_nat[i]).collect();
            let fl: Vec<[f64; 5]> = match pl.getattr("floods_now") { Ok(v) => v.extract().unwrap_or_default(), Err(_) => vec![] };
            for f in &fl {
                let fc = [f[0], f[1], f[2]];
                let lc = rnorm(&fc).max(1e-9);
                let fd = [fc[0] / lc, fc[1] / lc, fc[2] / lc];
                let cosr = ((f[3] + step * 1.5) / lc).min(1.0).asin().cos();
                for i in 0..nv {
                    let dd = d[i * 3] * fd[0] + d[i * 3 + 1] * fd[1] + d[i * 3 + 2] * fd[2];
                    if dd >= cosr {
                        wr[i] = wr[i].max(f[4]);
                        wet[i] = true;
                    }
                }
            }
            // 岸のマスの乾いた頂点は、地面の 1 m 下まで：深い所の水位（陸の下では何百 m も下）のままだと、
            // 湖の縁から地下へ縦の水の幕ができて、下を通る地下駅・トンネルの中に青い面が見えていた（A-47）
            for i in 0..nv {
                if !wet[i] {
                    wr[i] = wr[i].max(r_nat[i] - 1.0);
                }
            }
            let wq: Vec<[i64; 4]> = quads.iter().filter(|q| q.iter().any(|&k| wet[k as usize])).cloned().collect();
            if !wq.is_empty() {
                let sh_c = [0.2, 0.42, 0.75];
                let mut wv = vec![0f32; nv * 12];
                for i in 0..nv {
                    let dv = [d[i * 3], d[i * 3 + 1], d[i * 3 + 2]];
                    let sh = shade_rs(s_, amb, dv, sh_c);
                    let rr = &mut wv[i * 12..i * 12 + 12];
                    for k in 0..3 {
                        rr[k] = (center[k] + dv[k] * wr[i] - cen[k]) as f32;
                        rr[3 + k] = dv[k] as f32;
                        rr[6 + k] = sh[k] as f32;
                    }
                    rr[9] = 0.72;
                }
                let wt: Vec<i64> = wq.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
                water.call_method1("set", (f32_2(py, wv, 12)?, i64_2(py, wt, 3)?))?;
                water.getattr("np")?.call_method0("show")?;
            } else {
                water.getattr("np")?.call_method0("hide")?;
            }
        } else {
            water.getattr("np")?.call_method0("hide")?;
        }
        let _ = npm;
        Ok(())
    }
}

// ---------------------------------------------------------------- TerrainPatch の欄の読み書き（C-01。前は __dict__）
// 入れていない欄を読むと、前と同じく AttributeError（getattr(x, 名前, 既定値) も前と同じに動く）
macro_rules! terrainpatch_attr_fields {
    ($($g:ident $s:ident $pg:ident $ps:ident $f:ident $name:literal),* $(,)?) => {
        #[allow(dead_code, non_snake_case)]
        impl TerrainPatch { $(
            #[inline]
            pub fn $g<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyAny>> {
                match &slf.try_borrow()?.$f {
                    Some(v) => Ok(v.bind(slf.py()).clone()),
                    None => Err(pyo3::exceptions::PyAttributeError::new_err($name)),
                }
            }
            #[inline]
            pub fn $s(slf: &Bound<'_, Self>, v: impl IntoPy<PyObject>) -> PyResult<()> {
                let v = v.into_py(slf.py());
                slf.try_borrow_mut()?.$f = Some(v);
                Ok(())
            }
        )* }
        #[pymethods]
        #[allow(non_snake_case)]
        impl TerrainPatch { $(
            #[getter($name)]
            fn $pg(slf: &Bound<'_, Self>) -> PyResult<PyObject> {
                Ok(Self::$g(slf)?.unbind())
            }
            #[setter($name)]
            fn $ps(&mut self, v: PyObject) {
                self.$f = Some(v);
            }
        )* }
    };
}
terrainpatch_attr_fields!(
    ga_anchor sa_anchor pga_anchor psa_anchor a_anchor "anchor", ga_carve_version sa_carve_version pga_carve_version psa_carve_version a_carve_version "carve_version", ga_cells sa_cells pga_cells psa_cells a_cells "cells", ga_center sa_center pga_center psa_center a_center "center", ga_frame sa_frame pga_frame psa_frame a_frame "frame", ga_loader sa_loader pga_loader psa_loader a_loader "loader", ga_mesh sa_mesh pga_mesh psa_mesh a_mesh "mesh", ga_planet sa_planet pga_planet psa_planet a_planet "planet", ga_root sa_root pga_root psa_root a_root "root", ga_shown sa_shown pga_shown psa_shown a_shown "shown", ga_step sa_step pga_step psa_step a_step "step", ga_version sa_version pga_version psa_version a_version "version", ga_water sa_water pga_water psa_water a_water "water"
);

// ---------------------------------------------------------------- PlanetView の欄の読み書き（C-01。前は __dict__）
// 入れていない欄を読むと、前と同じく AttributeError（getattr(x, 名前, 既定値) も前と同じに動く）
macro_rules! planetview_attr_fields {
    ($($g:ident $s:ident $pg:ident $ps:ident $f:ident $name:literal),* $(,)?) => {
        #[allow(dead_code, non_snake_case)]
        impl PlanetView { $(
            #[inline]
            pub fn $g<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyAny>> {
                match &slf.try_borrow()?.$f {
                    Some(v) => Ok(v.bind(slf.py()).clone()),
                    None => Err(pyo3::exceptions::PyAttributeError::new_err($name)),
                }
            }
            #[inline]
            pub fn $s(slf: &Bound<'_, Self>, v: impl IntoPy<PyObject>) -> PyResult<()> {
                let v = v.into_py(slf.py());
                slf.try_borrow_mut()?.$f = Some(v);
                Ok(())
            }
        )* }
        #[pymethods]
        #[allow(non_snake_case)]
        impl PlanetView { $(
            #[getter($name)]
            fn $pg(slf: &Bound<'_, Self>) -> PyResult<PyObject> {
                Ok(Self::$g(slf)?.unbind())
            }
            #[setter($name)]
            fn $ps(&mut self, v: PyObject) {
                self.$f = Some(v);
            }
        )* }
    };
}
planetview_attr_fields!(
    ga_CUT sa_CUT pga_CUT psa_CUT a_CUT "CUT", ga_base sa_base pga_base psa_base a_base "base", ga_cut sa_cut pga_cut psa_cut a_cut "cut", ga_dirs sa_dirs pga_dirs psa_dirs a_dirs "dirs", ga_frame_key sa_frame_key pga_frame_key psa_frame_key a_frame_key "frame_key", ga_mesh sa_mesh pga_mesh psa_mesh a_mesh "mesh", ga_p sa_p pga_p psa_p a_p "p", ga_pos sa_pos pga_pos psa_pos a_pos "pos", ga_root sa_root pga_root psa_root a_root "root", ga_tris sa_tris pga_tris psa_tris a_tris "tris", ga_verts sa_verts pga_verts psa_verts a_verts "verts"
);
