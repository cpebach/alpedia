//! 描画：遠景の惑星（PlanetView）と、プレイヤーのまわりの詳細な地表（TerrainPatch）

use crate::client::gfx::{DynMesh, Gfx};
use crate::core::planet::Planet;
use crate::util::ValExt;

use super::carve::CarveView;
use super::planet_lod::{Lod, MAX_FAR_DETAIL};
use super::vegetation::Veg;
use super::{ambient, cross, def_texture, sauce_texture, set_mesh, shade_rs, sun, terrain_mode, tris32};

/// 詳細な地表の範囲：(上, 接線1, 接線2, 半径, 半幅)
pub type PatchFrame = ([f64; 3], [f64; 3], [f64; 3], f64, f64);

fn rnorm(a: &[f64]) -> f64 {
    a.iter().map(|x| x * x).sum::<f64>().sqrt()
}

// ---------------------------------------------------------------- PlanetView
/// 遠景の惑星（キューブスフィアを距離で細かく）と草木・滝
pub struct PlanetView {
    /// world.planets の番号
    pub index: usize,
    pub root: usize,
    mesh: DynMesh,
    inner: DynMesh,
    lod: Lod,
    veg: Option<(Veg, DynMesh, DynMesh)>,
}

impl PlanetView {
    pub fn new(gfx: &mut Gfx, parent: usize, planet: &Planet, index: usize) -> PlanetView {
        let root = gfx.node(parent);
        let mesh = gfx.dyn_mesh(root);
        terrain_mode(gfx, &mesh);
        let inner = gfx.dyn_mesh(root);
        terrain_mode(gfx, &inner);
        let mut veg = None;
        if planet.defn.b("vegetation", false) {
            let tex = sauce_texture(gfx, "plants.png", true);
            let mut mk = |gfx: &mut Gfx, wind: f32| {
                let m = gfx.dyn_mesh(root);
                gfx.set_two_sided(m.node, true);
                if tex.is_some() {
                    gfx.set_texture(m.node, 0, tex);
                }
                let _ = gfx.view.mesh_cutoff(m.mesh, 0.5);
                let _ = gfx.view.mesh_wind(m.mesh, wind);
                m
            };
            let g = mk(gfx, 0.12);
            let t = mk(gfx, 0.35);
            veg = Some((Veg::default(), g, t));
        }
        // 滝（A-07）：名所の崖・湖の段。惑星ローカルの決まった形なので 1 回だけ作る
        let falls = planet.shape().waterfalls();
        if !falls.is_empty() {
            let ((v, t), (mv, mt)) = super::waterfall::build(&falls, sun(), ambient());
            let tex = sauce_texture(gfx, "waterfall.png", true);
            for (v, t, flow) in [(v, t, 0.55f32), (mv, mt, 0.0f32)] {
                let mut m = gfx.dyn_mesh(root);
                gfx.set_two_sided(m.node, true);
                gfx.set_blend(m.node, true);
                gfx.set_depth_write(m.node, false);
                if tex.is_some() {
                    gfx.set_texture(m.node, 0, tex);
                }
                set_mesh(gfx, &mut m, &v, &tris32(&t));
                if flow > 0.0 {
                    let _ = gfx.view.mesh_flow(m.mesh, flow);
                }
            }
        }
        let mut pv = PlanetView { index, root, mesh, inner, lod: Lod::new(planet.radius), veg };
        // 最初は遠くから見た形（いちばん粗い区画）
        pv.lod_update(gfx, planet, [0.0, 0.0, planet.radius * 1e3], None);
        pv
    }

    /// 遠くの地形を細かく描く距離（m。A-49）
    pub fn set_far_detail(&mut self, d: f64) {
        self.lod.far_detail = d.clamp(0.0, MAX_FAR_DETAIL);
    }

    /// 毎フレーム。frame：この惑星の詳細な地表の範囲
    pub fn update(&mut self, gfx: &mut Gfx, planet: &Planet, origin: [f64; 3], player_pos: [f64; 3], frame: Option<PatchFrame>) {
        let c = planet.center;
        gfx.set_pos(self.root, [c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]]);
        let cam = [player_pos[0] - c[0], player_pos[1] - c[1], player_pos[2] - c[2]];
        self.lod_update(gfx, planet, cam, frame);
        if let Some((veg, gm, tm)) = &mut self.veg {
            let (g, t) = veg.update(planet, cam);
            if let Some((v, tr)) = g {
                set_mesh(gfx, gm, &v, &tris32(&tr));
            }
            if let Some((v, tr)) = t {
                set_mesh(gfx, tm, &v, &tris32(&tr));
            }
        }
    }

    fn lod_update(&mut self, gfx: &mut Gfx, planet: &Planet, cam: [f64; 3], frame: Option<PatchFrame>) {
        let (outer, inner) = self.lod.update(planet, cam, frame);
        if let Some((v, t)) = outer {
            set_mesh(gfx, &mut self.mesh, &v, &t);
        }
        if let Some((v, t)) = inner {
            set_mesh(gfx, &mut self.inner, &v, &t);
        }
    }

    pub fn remove(&self, gfx: &mut Gfx) {
        gfx.remove(self.root);
    }
}

// ---------------------------------------------------------------- TerrainPatch
/// 地表の作り直しの下ごしらえ（A-36）：新しい格子の高さと色を、1 フレームに少しずつ計算する
pub struct PatchJob {
    planet: usize,
    /// 始めたときのプレイヤーの位置（惑星ローカル）。新しい格子の真ん中
    pos: [f64; 3],
    n: i64,
    d: Vec<[f64; 3]>,
    sm: Vec<[f64; 2]>,
    nrm: Vec<[f64; 3]>,
    col: Vec<[f64; 3]>,
}

/// 1 回に計算する点の数（高さ・色）
const JOB_CHUNK_S: usize = 8192;
const JOB_CHUNK_C: usize = 3000;
/// 1 フレームにジョブに使う時間（秒）
const JOB_BUDGET: f64 = 0.004;
/// 速く動いていて間に合いそうにないとき、1 フレームに使ってよい時間の上限（秒）
const JOB_MAX: f64 = 0.012;
/// 半幅のこの割合だけ動いたら下ごしらえを始める・終わっていなくても仕上げる
const JOB_START: f64 = 0.1;
const JOB_FORCE: f64 = 0.45;

/// 格子の向き（単位ベクトル (m×m)）
fn grid_dirs(up: [f64; 3], r0: f64, t1: [f64; 3], t2: [f64; 3], n: i64, step: f64) -> Vec<[f64; 3]> {
    let m = (2 * n + 1) as usize;
    let g: Vec<f64> = (-n..=n).map(|k| k as f64 * step).collect();
    let mut d = vec![[0.0f64; 3]; m * m];
    for a in 0..m {
        for b in 0..m {
            let mut v = [0.0; 3];
            for k in 0..3 {
                v[k] = up[k] * r0 + t1[k] * g[a] + t2[k] * g[b];
            }
            let nn = rnorm(&v);
            d[a * m + b] = [v[0] / nn, v[1] / nn, v[2] / nn];
        }
    }
    d
}

/// 格子の点の法線（np.gradient と同じく中は中心差分、端は片側差分）。外向きにそろえる
fn grid_normals(d: &[[f64; 3]], r: &[f64], m: usize) -> Vec<[f64; 3]> {
    let at = |a: usize, b: usize, k: usize| {
        let i = a * m + b;
        d[i][k] * r[i]
    };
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
    let mut nrm = vec![[0.0f64; 3]; m * m];
    for a in 0..m {
        for b in 0..m {
            let ex = [grad(a, b, 0, 0), grad(a, b, 1, 0), grad(a, b, 2, 0)];
            let ey = [grad(a, b, 0, 1), grad(a, b, 1, 1), grad(a, b, 2, 1)];
            let mut c = cross(ex, ey);
            let nn = rnorm(&c).max(1e-9);
            c = [c[0] / nn, c[1] / nn, c[2] / nn];
            let i = a * m + b;
            let sdot = c[0] * d[i][0] + c[1] * d[i][1] + c[2] * d[i][2];
            let sg = if sdot > 0.0 {
                1.0
            } else if sdot < 0.0 {
                -1.0
            } else {
                0.0
            };
            nrm[i] = [c[0] * sg, c[1] * sg, c[2] * sg];
        }
    }
    nrm
}

/// プレイヤー周辺の詳細な地表（掘削跡も反映）と水面
pub struct TerrainPatch {
    pub root: usize,
    mesh: DynMesh,
    water: DynMesh,
    water_shown: bool,
    /// 格子の半分の数・1 マスの大きさ（m）
    pub cells: i64,
    pub step: f64,
    /// 作ったときのプレイヤーの位置（惑星ローカル）。None で作り直す
    pub anchor: Option<[f64; 3]>,
    planet: Option<usize>,
    version: u64,
    /// 格子の真ん中（惑星ローカル）
    center: [f64; 3],
    frame: Option<PatchFrame>,
    pub shown: bool,
    job: Option<Box<PatchJob>>,
    last: Option<[f64; 3]>,
    vdir: [f64; 3],
    vstep: f64,
    tex_for: Option<usize>,
    /// 作ったときの掘った所の描画（CarveView）の版
    carve_version: u64,
    /// 最後に作った格子の下ごしらえ（掘った所の描画だけ変わったとき使い回す）
    built: Option<Box<PatchJob>>,
}

impl TerrainPatch {
    pub fn new(gfx: &mut Gfx, parent: usize, cells: i64, step: f64) -> TerrainPatch {
        let root = gfx.node(parent);
        let mesh = gfx.dyn_mesh(root);
        terrain_mode(gfx, &mesh);
        let water = gfx.dyn_mesh(root);
        gfx.set_blend(water.node, true);
        gfx.set_depth_write(water.node, false);
        gfx.set_bin(water.node, 10);
        let _ = gfx.view.mesh_water(water.mesh, false);
        TerrainPatch { root, mesh, water, water_shown: true, cells, step, anchor: None, planet: None, version: u64::MAX,
                       center: [0.0; 3], frame: None, shown: false, job: None, last: None, vdir: [0.0; 3], vstep: 0.0, tex_for: None,
                       carve_version: u64::MAX, built: None }
    }

    /// 目が水の中かどうか（水面を下から見る描き方）
    pub fn set_below(&self, gfx: &mut Gfx, below: bool) {
        let _ = gfx.view.mesh_water(self.water.mesh, below);
    }

    /// この惑星の上に詳細な地表を出しているなら (上, 接線1, 接線2, 半径, 半幅)
    pub fn frame_for(&self, planet: usize) -> Option<PatchFrame> {
        if self.planet != Some(planet) || !self.shown || self.anchor.is_none() {
            return None;
        }
        self.frame
    }

    /// 毎フレーム。planet：いちばん近い惑星（番号と中身）
    pub fn update(&mut self, gfx: &mut Gfx, planet: Option<(usize, &Planet)>, player_pos: [f64; 3], origin: [f64; 3], carve: Option<&CarveView>) {
        let Some((pi, pl)) = planet.filter(|(_, p)| {
            let c = p.center;
            rnorm(&[player_pos[0] - c[0], player_pos[1] - c[1], player_pos[2] - c[2]]) - p.radius <= 400.0
        }) else {
            gfx.show(self.root, false);
            self.shown = false;
            return;
        };
        self.shown = true;
        gfx.show(self.root, true);
        let pc = pl.center;
        let pl_local = [player_pos[0] - pc[0], player_pos[1] - pc[1], player_pos[2] - pc[2]];
        let cv = carve.filter(|c| c.enabled).map_or(u64::MAX, |c| c.version);
        let same = self.planet == Some(pi) && self.anchor.is_some() && self.version == pl.version;
        if same && cv != self.carve_version {
            // 掘った所の描画だけ変わった：同じ格子を、下ごしらえを使い回して作り直す
            let a = self.anchor.unwrap();
            let pre = self.built.take().filter(|b| b.planet == pi && b.n == self.cells);
            self.build(gfx, pi, pl, a, pre.as_deref(), carve);
        } else if !same {
            // 惑星が変わった・掘った・最初：すぐ全部作り直す
            self.job = None;
            self.build(gfx, pi, pl, pl_local, None, carve);
        } else {
            // 動いた：何フレームかに分けて下ごしらえし、できたら入れ替える（A-36）
            let a = self.anchor.unwrap_or(pl_local);
            let hw = self.step * self.cells as f64;
            let rel = [pl_local[0] - a[0], pl_local[1] - a[1], pl_local[2] - a[2]];
            let moved = rnorm(&rel);
            let n = self.cells;
            if let Some(l) = self.last {
                let st = [pl_local[0] - l[0], pl_local[1] - l[1], pl_local[2] - l[2]];
                let sl = rnorm(&st);
                if sl < hw * 0.5 {
                    let k = 0.1;
                    self.vstep = self.vstep * (1.0 - k) + sl * k;
                    self.vdir = [self.vdir[0] * (1.0 - k) + st[0] * k, self.vdir[1] * (1.0 - k) + st[1] * k, self.vdir[2] * (1.0 - k) + st[2] * k];
                }
            }
            self.last = Some(pl_local);
            let vn = rnorm(&self.vdir);
            let vdir = if vn > 1e-9 { [self.vdir[0] / vn, self.vdir[1] / vn, self.vdir[2] / vn] } else { [0.0; 3] };
            let ahead = rel[0] * vdir[0] + rel[1] * vdir[1] + rel[2] * vdir[2];
            let stale = match &self.job {
                Some(j) => j.n != n || j.planet != pi || rnorm(&[j.pos[0] - pl_local[0], j.pos[1] - pl_local[1], j.pos[2] - pl_local[2]]) > hw * 0.6,
                None => false,
            };
            if stale {
                self.job = None;
            }
            if self.job.is_none() && (ahead > hw * JOB_START || moved > hw * JOB_FORCE) {
                // 新しい格子の真ん中は、できあがる頃にいそうな所（半幅の 3 割まで）
                let lead = (self.vstep * 80.0).min(hw * 0.3);
                let pos = [pl_local[0] + vdir[0] * lead, pl_local[1] + vdir[1] * lead, pl_local[2] + vdir[2] * lead];
                let (up, r0, t1, t2) = Self::frame_of(pl, pos);
                let d = grid_dirs(up, r0, t1, t2, n, self.step);
                self.job = Some(Box::new(PatchJob { planet: pi, pos, n, d, sm: vec![], nrm: vec![], col: vec![] }));
            }
            if self.job.is_some() {
                let budget = if moved > hw * JOB_FORCE { f64::INFINITY } else { JOB_BUDGET };
                let target = ((ahead.max(0.0) - hw * JOB_START) / (hw * (JOB_FORCE - JOB_START))).clamp(0.0, 1.0);
                if self.job_step(pl, budget, target) {
                    let job = self.job.take().unwrap();
                    let pos = job.pos;
                    self.build(gfx, pi, pl, pos, Some(&job), carve);
                }
            }
        }
        let c = [self.center[0] + pc[0], self.center[1] + pc[1], self.center[2] + pc[2]];
        gfx.set_pos(self.root, [c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]]);
    }

    /// 格子の向きの元：プレイヤーの所の上向き・地表の半径・接線 2 本（pos は惑星ローカル）
    fn frame_of(pl: &Planet, pos: [f64; 3]) -> ([f64; 3], f64, [f64; 3], [f64; 3]) {
        let c = pl.center;
        let up = pl.up([pos[0] + c[0], pos[1] + c[1], pos[2] + c[2]]);
        let r0 = pl.surface_radius(&[up]).first().copied().unwrap_or(pl.radius);
        // 格子をスナップしてちらつきを防ぐ
        let rf = if up[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let mut t1 = cross(up, rf);
        let n1 = rnorm(&t1).max(1e-12);
        t1 = [t1[0] / n1, t1[1] / n1, t1[2] / n1];
        let t2 = cross(up, t1);
        (up, r0, t1, t2)
    }

    /// 下ごしらえを budget 秒まで進める。全部できたら true
    fn job_step(&mut self, pl: &Planet, budget: f64, target: f64) -> bool {
        let t0 = std::time::Instant::now();
        let Some(job) = self.job.as_mut() else { return false };
        let m = (2 * job.n + 1) as usize;
        let nv = m * m;
        loop {
            let ns = job.sm.len();
            let nc = job.col.len();
            if ns < nv {
                let e = (ns + JOB_CHUNK_S).min(nv);
                job.sm.extend(pl.tile_values(&job.d[ns..e]));
            } else if job.nrm.is_empty() {
                let r: Vec<f64> = job.sm.iter().map(|x| x[0]).collect();
                job.nrm = grid_normals(&job.d, &r, m);
            } else if nc < nv {
                let e = (nc + JOB_CHUNK_C).min(nv);
                let r: Vec<f64> = job.sm[nc..e].iter().map(|x| x[0]).collect();
                job.col.extend(pl.surface_color(&job.d[nc..e], &r, &job.nrm[nc..e]));
            } else {
                return true;
            }
            let el = t0.elapsed().as_secs_f64();
            let frac = 0.2 * job.sm.len() as f64 / nv as f64 + 0.8 * job.col.len() as f64 / nv as f64;
            if el > budget && (frac >= target || el > JOB_MAX.max(budget)) {
                return false;
            }
        }
    }

    /// 地表を作る。pos：格子の真ん中（惑星ローカル）。pre：下ごしらえ（高さと色）
    fn build(&mut self, gfx: &mut Gfx, pi: usize, pl: &Planet, pos: [f64; 3], pre: Option<&PatchJob>, carve: Option<&CarveView>) {
        self.planet = Some(pi);
        self.version = pl.version;
        let carve = carve.filter(|c| c.enabled);
        self.carve_version = carve.map_or(u64::MAX, |c| c.version);
        let (up, r0, t1, t2) = Self::frame_of(pl, pos);
        let n = self.cells;
        let step = self.step;
        self.frame = Some((up, t1, t2, r0, n as f64 * step));
        let m = (2 * n + 1) as usize;
        let g: Vec<f64> = (-n..=n).map(|k| k as f64 * step).collect();
        let nv = m * m;
        let pre = pre.filter(|j| j.n == n && j.d.len() == nv && j.sm.len() == nv && j.col.len() == nv);
        let d = match pre {
            Some(j) => j.d.clone(),
            None => grid_dirs(up, r0, t1, t2, n, step),
        };
        let sm = match pre {
            Some(j) => j.sm.clone(),
            None => pl.tile_values(&d),
        };
        let mut r: Vec<f64> = sm.iter().map(|x| x[0]).collect();
        let wr: Vec<f64> = sm.iter().map(|x| x[1]).collect();
        let r_nat = r.clone();
        let center = pl.center;
        // 掘った所は、掘った所の描画（CarveView）があればそちらで描く
        let has_craters = !pl.craters.is_empty() && carve.is_none();
        if has_craters {
            // 掘った所：地表の下へ二分探索して、掘削跡の面まで下げる
            let pts: Vec<[f64; 3]> = (0..nv).map(|i| [center[0] + d[i][0] * r[i], center[1] + d[i][1] * r[i], center[2] + d[i][2] * r[i]]).collect();
            let sv = pl.sdf(&pts);
            let idx: Vec<usize> = (0..nv).filter(|&i| sv[i] > 1e-4).collect();
            if !idx.is_empty() {
                let maxr = pl.craters.iter().map(|c| c[3]).fold(f64::NEG_INFINITY, f64::max);
                let mut lo: Vec<f64> = idx.iter().map(|&i| r[i] - 2.2 * maxr).collect();
                let mut hi: Vec<f64> = idx.iter().map(|&i| r[i]).collect();
                for _ in 0..16 {
                    let mid: Vec<f64> = lo.iter().zip(hi.iter()).map(|(a, b)| (a + b) * 0.5).collect();
                    let pts: Vec<[f64; 3]> = idx.iter().enumerate()
                        .map(|(k, &i)| [center[0] + d[i][0] * mid[k], center[1] + d[i][1] * mid[k], center[2] + d[i][2] * mid[k]]).collect();
                    let s2 = pl.sdf(&pts);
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
        // 掘削・洞窟の詳細メッシュがある所は、地表を少し下げて詳細を優先して見せる（その中だけの四角は描かない）
        let mut inside = vec![false; nv];
        if let Some(c) = carve.filter(|c| c.has_active()) {
            let lp: Vec<[f64; 3]> = (0..nv).map(|i| [d[i][0] * r[i], d[i][1] * r[i], d[i][2] * r[i]]).collect();
            inside = c.contains(&lp);
            for i in 0..nv {
                if inside[i] {
                    r[i] -= 0.08;
                }
            }
            // まだ細かく作っていないくり抜き（駅・切り通し）の中に浮く地面も描かない（X-71）
            for (x, cut) in inside.iter_mut().zip(pl.in_bores(&lp)) {
                *x |= cut;
            }
        }
        self.anchor = Some(pos);
        let cen = [up[0] * r0, up[1] * r0, up[2] * r0];
        self.center = cen;
        let nrm = grid_normals(&d, &r, m);
        let mut col = match pre {
            Some(j) => j.col.clone(),
            None => pl.surface_color(&d, &r_nat, &nrm),
        };
        self.built = Some(Box::new(PatchJob { planet: pi, pos, n, d: d.clone(), sm: sm.clone(), nrm: vec![], col: col.clone() }));
        // 掘った所は土の色に
        if has_craters {
            let dirt = [0.45, 0.33, 0.22];
            for i in 0..nv {
                let depth = (r_nat[i] - r[i]).clamp(0.0, 1.0);
                for k in 0..3 {
                    col[i][k] = col[i][k] * (1.0 - depth) + dirt[k] * depth;
                }
            }
        }
        let (s_, amb) = (sun(), ambient());
        let prad = pl.radius;
        let mut v = vec![0f32; nv * 12];
        for a in 0..m {
            for b in 0..m {
                let i = a * m + b;
                let sh = shade_rs(s_, amb, nrm[i], col[i]);
                let rr = &mut v[i * 12..i * 12 + 12];
                for k in 0..3 {
                    rr[k] = (d[i][k] * r[i] - cen[k]) as f32;
                    rr[3 + k] = nrm[i][k] as f32;
                    rr[6 + k] = sh[k] as f32;
                }
                rr[9] = (r[i] - prad) as f32; // 地形の描き方：不透明さの所に高さ（崖の地層。A-35）
                rr[10] = (g[a] / 4.0) as f32;
                rr[11] = (g[b] / 4.0) as f32;
            }
        }
        let mut quads: Vec<[u32; 4]> = Vec::with_capacity((m - 1) * (m - 1));
        for a in 0..m - 1 {
            for b in 0..m - 1 {
                let i = (a * m + b) as u32;
                let mm = m as u32;
                quads.push([i, i + mm, i + mm + 1, i + 1]);
            }
        }
        let all = quads.clone();
        if inside.iter().any(|x| *x) {
            quads.retain(|q| !q.iter().all(|&k| inside[k as usize]));
        }
        let tris: Vec<u32> = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
        set_mesh(gfx, &mut self.mesh, &v, &tris);
        if self.tex_for != Some(pi) {
            self.tex_for = Some(pi);
            let tex = def_texture(gfx, pl.defn.s("texture", ""), true);
            gfx.set_texture(self.mesh.node, 0, tex);
        }
        // 水面
        if pl.has_water() {
            // 掘った穴に満ちた水：穴の上の格子点（少し外まで）は、その水面の高さにする
            let mut wr = wr;
            let mut wet: Vec<bool> = (0..nv).map(|i| wr[i] > r_nat[i]).collect();
            for f in pl.floods_now() {
                let fc = [f[0], f[1], f[2]];
                let lc = rnorm(&fc).max(1e-9);
                let fd = [fc[0] / lc, fc[1] / lc, fc[2] / lc];
                let cosr = ((f[3] + step * 1.5) / lc).min(1.0).asin().cos();
                for i in 0..nv {
                    let dd = d[i][0] * fd[0] + d[i][1] * fd[1] + d[i][2] * fd[2];
                    if dd >= cosr {
                        wr[i] = wr[i].max(f[4]);
                        wet[i] = true;
                    }
                }
            }
            // 岸のマスの乾いた頂点は、地面の 1 m 下まで（A-47）
            for i in 0..nv {
                if !wet[i] {
                    wr[i] = wr[i].max(r_nat[i] - 1.0);
                }
            }
            // 海底に洞窟やくり抜きがあっても、水面に穴は開かない（X-72）
            let wq: Vec<&[u32; 4]> = all.iter().filter(|q| q.iter().any(|&k| wet[k as usize])).collect();
            if !wq.is_empty() {
                let shallow = [0.2, 0.42, 0.75];
                let sea = pl.earth().map(|e| pl.radius + e.sea);
                let mut wv = vec![0f32; nv * 12];
                let last = (m - 1) as f64;
                for i in 0..nv {
                    let dv = d[i];
                    // 水の深さ。格子の縁の 6 マスは、外の遠景の水面（不透明）へなめらかにつなぐ
                    let edge = [i / m, i % m].map(|x| (x as f64).min(last - x as f64)).into_iter().fold(f64::MAX, f64::min);
                    let depth = (wr[i] - r[i]).max(0.0) + 40.0 * (1.0 - edge / 6.0).max(0.0);
                    // 海は深いほど遠景の海の色に（色の境目が見えないように）
                    let k = if sea.is_some_and(|x| (wr[i] - x).abs() < 0.5) { (depth / 20.0).min(1.0) } else { 0.0 };
                    let sh = shade_rs(s_, amb, dv, [0, 1, 2].map(|c| shallow[c] + (crate::core::planet::SEA_FAR[c] - shallow[c]) * k));
                    let rr = &mut wv[i * 12..i * 12 + 12];
                    for k in 0..3 {
                        rr[k] = (dv[k] * wr[i] - cen[k]) as f32;
                        rr[3 + k] = dv[k] as f32;
                        rr[6 + k] = sh[k] as f32;
                    }
                    rr[9] = depth as f32;
                }
                let wt: Vec<u32> = wq.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
                set_mesh(gfx, &mut self.water, &wv, &wt);
                self.show_water(gfx, true);
            } else {
                self.show_water(gfx, false);
            }
        } else {
            self.show_water(gfx, false);
        }
    }

    fn show_water(&mut self, gfx: &mut Gfx, on: bool) {
        if self.water_shown != on {
            self.water_shown = on;
            gfx.show(self.water.node, on);
        }
    }

    pub fn remove(&self, gfx: &mut Gfx) {
        gfx.remove(self.root);
    }
}
