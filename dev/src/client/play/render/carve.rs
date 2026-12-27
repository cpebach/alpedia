//! 描画：掘った所・洞窟・くり抜き（前の render/carve.rs の CarveView）。
//!
//! 洞窟や掘削跡のまわりを、距離場から作った詳細なメッシュで描く（8 m の立方体チャンクごと）。
//! 高さ場の地表（TerrainPatch）では表せない横穴・洞窟の中を見せる。細かく作る範囲の先のくり抜きは、安い筒で描く。

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::client::gfx::{DynMesh, Gfx};
use crate::core::planet::Planet;
use crate::phys::geomx::marching_cubes;
use crate::util::ValExt;

use super::{ambient, def_texture, dot, set_mesh, shade_rs, sun};

/// チャンクの一辺（m）・格子の間隔（m）
pub const CH: f64 = 8.0;
const RES: f64 = 0.5;
/// 遠くのくり抜きを筒で描く範囲（m）
const FAR_RANGE: f64 = 500.0;

type Key = [i64; 3];

/// 1 チャンクのメッシュ（頂点は惑星ローカル）
struct Chunk {
    verts: Vec<[f64; 3]>,
    v: Vec<f32>,
    tris: Vec<u32>,
}

pub struct CarveView {
    root: usize,
    mesh: DynMesh,
    far: DynMesh,
    pub enabled: bool,
    /// 細かく作る範囲（m）
    range: f64,
    cache: HashMap<Key, Option<Chunk>>,
    /// 描画中のチャンク（惑星ローカルの整数座標）
    active: HashSet<Key>,
    /// 形を作り終わったチャンク（まるごと空の物も。地表はここでは描かない。X-71）
    done: HashSet<Key>,
    want: HashSet<Key>,
    /// 描画中のチャンクが変わるたびに増える（地表の作り直しの目安）
    pub version: u64,
    planet: Option<usize>,
    anchor: Option<[f64; 3]>,
    n_craters: usize,
    pending: Vec<Key>,
    dirty: bool,
    last_asm: Option<Instant>,
    far_at: Option<[f64; 3]>,
    tex_for: Option<usize>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn len(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn chunk_dist(local: [f64; 3], k: &Key) -> f64 {
    len([(k[0] as f64 + 0.5) * CH - local[0], (k[1] as f64 + 0.5) * CH - local[1], (k[2] as f64 + 0.5) * CH - local[2]])
}

/// 頂点の値（12 個）の UV：法線のいちばん大きい軸を外して 4 m で 1 回
fn tri_uv(nn: [f64; 3], p: [f64; 3]) -> (f32, f32) {
    let ab = [nn[0].abs(), nn[1].abs(), nn[2].abs()];
    let mut ax = 0;
    for j in 1..3 {
        if ab[j] > ab[ax] {
            ax = j;
        }
    }
    let u = if ax == 0 { p[1] } else { p[0] };
    let w = if ax == 2 { p[1] } else { p[2] };
    ((u / 4.0) as f32, (w / 4.0) as f32)
}

impl CarveView {
    pub fn new(gfx: &mut Gfx, parent: usize, view_range: f64) -> CarveView {
        let root = gfx.node(parent);
        let mesh = gfx.dyn_mesh(root);
        let far = gfx.dyn_mesh(root);
        gfx.show(mesh.node, false);
        gfx.show(far.node, false);
        CarveView { root, mesh, far, enabled: true, range: view_range, cache: HashMap::new(), active: HashSet::new(), done: HashSet::new(), want: HashSet::new(),
                    version: 0, planet: None, anchor: None, n_craters: 0, pending: vec![], dirty: false, last_asm: None, far_at: None,
                    tex_for: None }
    }

    /// 描画中のチャンクがあるか
    pub fn has_active(&self) -> bool {
        !self.done.is_empty()
    }

    /// 惑星ローカルの点が、形を作り終わったチャンクに入っているか（中が空で描く物が無いチャンクも含む）
    pub fn contains(&self, local_pts: &[[f64; 3]]) -> Vec<bool> {
        if self.done.is_empty() {
            return vec![false; local_pts.len()];
        }
        local_pts.iter().map(|r| self.done.contains(&[(r[0] / CH).floor() as i64, (r[1] / CH).floor() as i64, (r[2] / CH).floor() as i64])).collect()
    }

    fn wanted(&self, pl: &Planet, local: [f64; 3]) -> HashSet<Key> {
        let rng = self.range;
        let mut boxes: Vec<([f64; 3], [f64; 3])> = vec![];
        // カプセル（a, b, 半径）：カプセルに触れるチャンクだけ（A-44）
        let mut caps: Vec<([f64; 3], [f64; 3], f64)> = vec![];
        // くり抜き（線路のトンネルなど。どの惑星でも。A-24）
        for (a, b, r) in pl.bore_caps(local, rng) {
            caps.push((a, b, r + 1.0));
        }
        if let Some(e) = pl.earth() {
            for k in pl.caves_near(local, rng) {
                caps.push((e.cave_a[k], e.cave_b[k], e.cave_ra[k].max(e.cave_rb[k]) + 1.0));
            }
        }
        // 大空洞（A-40）
        boxes.extend(pl.deco_boxes(local, rng));
        for c in &pl.craters {
            let cc = [c[0], c[1], c[2]];
            let cr = c[3];
            if len(sub(cc, local)) < rng + cr {
                boxes.push(([cc[0] - cr - 1.0, cc[1] - cr - 1.0, cc[2] - cr - 1.0], [cc[0] + cr + 1.0, cc[1] + cr + 1.0, cc[2] + cr + 1.0]));
            }
        }
        let fl = |x: f64| (x / CH).floor() as i64;
        let lo_v = [fl(local[0] - rng), fl(local[1] - rng), fl(local[2] - rng)];
        let hi_v = [fl(local[0] + rng), fl(local[1] + rng), fl(local[2] + rng)];
        let mut keys: Vec<Key> = vec![];
        let mut seen = HashSet::new();
        let half = CH * 0.5;
        let reach = CH * 0.8661; // チャンクの真ん中から角まで
        for (a, b, r) in caps {
            let lo = [a[0].min(b[0]) - r, a[1].min(b[1]) - r, a[2].min(b[2]) - r];
            let hi = [a[0].max(b[0]) + r, a[1].max(b[1]) + r, a[2].max(b[2]) + r];
            let i0 = [fl(lo[0]).max(lo_v[0]), fl(lo[1]).max(lo_v[1]), fl(lo[2]).max(lo_v[2])];
            let i1 = [fl(hi[0]).min(hi_v[0]), fl(hi[1]).min(hi_v[1]), fl(hi[2]).min(hi_v[2])];
            if (0..3).any(|k| i1[k] < i0[k]) {
                continue;
            }
            let ab = sub(b, a);
            let l2 = dot(ab, ab).max(1e-12);
            for x in i0[0]..=i1[0] {
                for y in i0[1]..=i1[1] {
                    for z in i0[2]..=i1[2] {
                        let q = [x as f64 * CH + half, y as f64 * CH + half, z as f64 * CH + half];
                        let t = (dot(sub(q, a), ab) / l2).clamp(0.0, 1.0);
                        let v = sub(sub(q, a), mul(ab, t));
                        if len(v) > r + reach {
                            continue; // カプセルに触れない
                        }
                        if seen.insert([x, y, z]) {
                            keys.push([x, y, z]);
                        }
                    }
                }
            }
        }
        for (lo, hi) in boxes {
            let i0 = [fl(lo[0]).max(lo_v[0]), fl(lo[1]).max(lo_v[1]), fl(lo[2]).max(lo_v[2])];
            let i1 = [fl(hi[0]).min(hi_v[0]), fl(hi[1]).min(hi_v[1]), fl(hi[2]).min(hi_v[2])];
            if (0..3).any(|k| i1[k] < i0[k]) {
                continue;
            }
            for x in i0[0]..=i1[0] {
                for y in i0[1]..=i1[1] {
                    for z in i0[2]..=i1[2] {
                        if seen.insert([x, y, z]) {
                            keys.push([x, y, z]);
                        }
                    }
                }
            }
        }
        if keys.len() > 900 {
            // 多すぎるときは近い順に
            keys.sort_by(|a, b| chunk_dist(local, a).partial_cmp(&chunk_dist(local, b)).unwrap_or(std::cmp::Ordering::Equal));
            keys.truncate(900);
        }
        keys.into_iter().collect()
    }

    fn mesh_chunk(pl: &Planet, k3: Key) -> Option<Chunk> {
        let n = (CH / RES).round() as usize + 1;
        let o = [k3[0] as f64 * CH, k3[1] as f64 * CH, k3[2] as f64 * CH];
        let c0 = pl.center;
        let mut pts = Vec::with_capacity(n * n * n);
        for a in 0..n {
            for b in 0..n {
                for c in 0..n {
                    let p = [a as f64 * RES + o[0], b as f64 * RES + o[1], c as f64 * RES + o[2]];
                    pts.push(add(p, c0));
                }
            }
        }
        let (_, dd, cc) = pl.sdf_parts(&pts);
        let sv: Vec<f64> = match cc {
            None => dd,
            Some(cv) => dd.iter().zip(cv.iter()).map(|(a, b)| a.max(-b)).collect(),
        };
        let mn = sv.iter().cloned().fold(f64::INFINITY, f64::min);
        let mx = sv.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        // 地底湖の水面（A-40）
        let (lv, lw, lf) = lake_quads(pl, o, CH);
        let lake_only = || if lf.is_empty() { None } else { Some(Chunk { verts: lv.clone(), v: lw.clone(), tris: lf.clone() }) };
        if mn > 0.0 || mx < 0.0 {
            return lake_only();
        }
        let vol: Vec<f32> = sv.iter().map(|x| *x as f32).collect();
        let (mv, faces) = marching_cubes(&vol, [n, n, n], 0.0, [RES; 3]);
        if faces.is_empty() {
            return lake_only();
        }
        let nv = mv.len();
        let verts: Vec<[f64; 3]> = mv.iter().map(|p| add(*p, o)).collect();
        let wp: Vec<[f64; 3]> = verts.iter().map(|p| add(*p, c0)).collect();
        let (_, nrm) = pl.sdf_grad(&wp, 0.05);
        let (hv, _, _) = pl.sdf_parts(&wp);
        let depth: Vec<f64> = hv.iter().map(|h| (-h).max(0.0)).collect();
        let dirs: Vec<[f64; 3]> = verts.iter().map(|p| mul(*p, 1.0 / len(*p).max(1e-12))).collect();
        let radii: Vec<f64> = (0..nv).map(|i| len(verts[i]) + depth[i]).collect();
        let top = pl.surface_color(&dirs, &radii, &nrm);
        let dirt = [0.42, 0.34, 0.26];
        let stone = [0.44, 0.42, 0.4];
        let mut col = vec![[0.0; 3]; nv];
        for i in 0..nv {
            let t = ((depth[i] - 1.5) / 4.0).clamp(0.0, 1.0);
            let k = (depth[i] / 0.6).clamp(0.0, 1.0);
            for c in 0..3 {
                let under = dirt[c] * (1.0 - t) + stone[c] * t;
                col[i][c] = top[i][c] * (1.0 - k) + under * k;
            }
        }
        let col = pl.underground_tint(&verts, col);
        // 地中は日が当たらないので、向きによる陰影を弱めて少し暗くする（真っ暗にはしない）
        let (s_, amb) = (sun(), ambient());
        let mut v = vec![0f32; nv * 12];
        for i in 0..nv {
            let nn = nrm[i];
            let deep = ((depth[i] - 1.0) / 6.0).clamp(0.0, 1.0);
            let sh = shade_rs(s_, amb, nn, col[i]);
            let lam = dot(nn, s_).clamp(0.0, 1.0);
            let rr = &mut v[i * 12..i * 12 + 12];
            for c in 0..3 {
                rr[3 + c] = (nn[c] * (1.0 - deep)) as f32; // 深い所は昼夜で変わらない
                rr[6 + c] = (sh[c] * (1.0 - deep) + col[i][c] * (0.62 + 0.18 * lam) * deep) as f32;
            }
            rr[9] = 1.0;
            let (u, w) = tri_uv(nn, verts[i]);
            rr[10] = u;
            rr[11] = w;
        }
        let mut tris: Vec<u32> = faces.iter().flat_map(|f| [f[0] as u32, f[1] as u32, f[2] as u32]).collect();
        let mut verts = verts;
        if !lf.is_empty() {
            let nv0 = verts.len() as u32;
            verts.extend_from_slice(&lv);
            v.extend_from_slice(&lw);
            tris.extend(lf.iter().map(|x| x + nv0));
        }
        Some(Chunk { verts, v, tris })
    }

    /// 毎フレーム。pl：いちばん近い惑星
    pub fn update(&mut self, gfx: &mut Gfx, pl: Option<(usize, &Planet)>, player_pos: [f64; 3], origin: [f64; 3]) {
        // 山の中の洞窟も（A-40）
        let pl = pl.filter(|(_, p)| len(sub(player_pos, p.center)) - p.bound <= 300.0);
        let Some((pi, pl)) = pl.filter(|_| self.enabled) else {
            if !self.done.is_empty() {
                self.active.clear();
                self.done.clear();
                self.version += 1;
            }
            gfx.show(self.root, false);
            return;
        };
        gfx.show(self.root, true);
        if self.planet != Some(pi) {
            self.planet = Some(pi);
            self.anchor = None;
            self.cache.clear();
            self.n_craters = 0;
            self.active.clear();
            self.done.clear();
            self.far_at = None;
            self.tex_for = None;
        }
        if self.tex_for != Some(pi) {
            self.tex_for = Some(pi);
            let tex = def_texture(gfx, pl.defn.s("texture", ""), true);
            gfx.set_texture(self.mesh.node, 0, tex);
            gfx.set_texture(self.far.node, 0, tex);
        }
        // 新しい掘削跡が触れるチャンクは作り直す
        let nc = pl.craters.len();
        if nc != self.n_craters {
            for c in &pl.craters[self.n_craters.min(nc)..] {
                let cc = [c[0], c[1], c[2]];
                let cr = c[3];
                self.cache.retain(|k, _| {
                    let lo: Vec<f64> = (0..3).map(|j| k[j] as f64 * CH - cr - 1.0).collect();
                    !(0..3).all(|j| cc[j] >= lo[j] && cc[j] <= lo[j] + CH + 2.0 * cr + 2.0)
                });
            }
            self.n_craters = nc;
            self.anchor = None;
        }
        let local = sub(player_pos, pl.center);
        // anchor は惑星ローカル（惑星が公転で動いても選び直さない。L-08）
        if self.anchor.map_or(true, |a| len(sub(local, a)) > 6.0) {
            self.anchor = Some(local);
            let want = self.wanted(pl, local);
            let mut pend: Vec<Key> = want.iter().filter(|k| !self.cache.contains_key(*k)).cloned().collect();
            pend.sort_by(|a, b| chunk_dist(local, a).partial_cmp(&chunk_dist(local, b)).unwrap_or(std::cmp::Ordering::Equal));
            self.pending = pend;
            self.want = want;
            self.dirty = true;
        }
        // 1 フレームに作るチャンクは時間で制限（カクつき防止）
        let t0 = Instant::now();
        while !self.pending.is_empty() && t0.elapsed().as_secs_f64() < 0.012 {
            let k = self.pending.remove(0);
            if !self.cache.contains_key(&k) {
                let c = Self::mesh_chunk(pl, k);
                self.cache.insert(k, c);
            }
            self.dirty = true;
        }
        if self.dirty && (self.pending.is_empty() || self.last_asm.map_or(true, |t| t.elapsed().as_secs_f64() > 0.4)) {
            self.last_asm = Some(Instant::now());
            self.assemble(gfx);
        }
        // 細かく作る範囲の先のくり抜きは、安い筒で描く（A-46）
        if self.far_at.map_or(true, |a| len(sub(local, a)) > 16.0) {
            self.far_at = Some(local);
            match far_tubes(pl, local, FAR_RANGE) {
                Some((v, t)) => {
                    set_mesh(gfx, &mut self.far, &v, &t);
                    gfx.show(self.far.node, true);
                }
                None => gfx.show(self.far.node, false),
            }
        }
        gfx.set_pos(self.root, sub(pl.center, origin));
    }

    fn assemble(&mut self, gfx: &mut Gfx) {
        self.dirty = false;
        let mut vs: Vec<f32> = vec![];
        let mut ts: Vec<u32> = vec![];
        let mut n: u32 = 0;
        let mut active = HashSet::new();
        for k in &self.want {
            let Some(Some(m)) = self.cache.get(k) else { continue };
            active.insert(*k);
            let base = vs.len();
            vs.extend_from_slice(&m.v);
            for (i, p) in m.verts.iter().enumerate() {
                for c in 0..3 {
                    vs[base + i * 12 + c] = p[c] as f32;
                }
            }
            ts.extend(m.tris.iter().map(|x| x + n));
            n += m.verts.len() as u32;
        }
        if !vs.is_empty() {
            set_mesh(gfx, &mut self.mesh, &vs, &ts);
            gfx.show(self.mesh.node, true);
        } else {
            gfx.show(self.mesh.node, false);
        }
        // 画面外のキャッシュを捨てる
        if self.cache.len() > 2500 {
            let want = &self.want;
            self.cache.retain(|k, _| want.contains(k));
        }
        let done: HashSet<Key> = self.want.iter().filter(|k| self.cache.contains_key(*k)).cloned().collect();
        if active != self.active || done != self.done {
            self.active = active;
            self.done = done;
            self.version += 1;
        }
    }

    pub fn remove(&self, gfx: &mut Gfx) {
        gfx.remove(self.root);
    }
}

/// くり抜き（線路のトンネル・地下駅）と洞窟のカプセルを、内側を向いた低ポリの筒（両端は半球）で描く。
/// 筒は本当の壁より少し外（+0.6 m）に置くので、細かいメッシュがある所ではその壁に隠れる。
/// 別のくり抜きの中に入る所（つなぎ目）と、地面の近く・上（坑口）は描かない
fn far_tubes(pl: &Planet, local: [f64; 3], rng: f64) -> Option<(Vec<f32>, Vec<u32>)> {
    let mut caps: Vec<([f64; 3], [f64; 3], f64, f64)> = pl.bore_caps(local, rng).into_iter().map(|(a, b, r)| (a, b, r, r)).collect();
    if let Some(e) = pl.earth() {
        for k in pl.caves_near(local, rng) {
            caps.push((e.cave_a[k], e.cave_b[k], e.cave_ra[k], e.cave_rb[k]));
        }
    }
    if caps.is_empty() {
        return None;
    }
    const PAD: f64 = 0.6;
    let mut pos: Vec<[f64; 3]> = vec![];
    let mut nrm: Vec<[f64; 3]> = vec![];
    let mut quads: Vec<[usize; 4]> = vec![];
    for (a, b, ra, rb) in caps {
        let ab = sub(b, a);
        let l = len(ab);
        let u = if l > 1e-6 { mul(ab, 1.0 / l) } else { [0.0, 0.0, 1.0] };
        let t0 = if u[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let e1 = {
            let c = cross(u, t0);
            mul(c, 1.0 / len(c))
        };
        let e2 = cross(u, e1);
        let (r0, r1) = (ra + PAD, rb + PAD);
        let ns = if r0.max(r1) > 6.0 { 16 } else { 12 };
        // 軸に沿った輪：(中心, 輪の半径, 法線の向き先（半球の中心。筒の所は None で軸へ）)
        let mut rings: Vec<([f64; 3], f64, Option<[f64; 3]>)> = vec![];
        for deg in [90.0f64, 60.0, 30.0] {
            let ph = deg.to_radians();
            rings.push((add(a, mul(u, -r0 * ph.sin())), r0 * ph.cos(), Some(a)));
        }
        let nt = ((l / 6.0).ceil() as usize).max(1);
        for i in 0..=nt {
            let t = i as f64 / nt as f64;
            rings.push((add(a, mul(ab, t)), r0 + (r1 - r0) * t, None));
        }
        for deg in [30.0f64, 60.0, 90.0] {
            let ph = deg.to_radians();
            rings.push((add(b, mul(u, r1 * ph.sin())), r1 * ph.cos(), Some(b)));
        }
        let base = nrm.len();
        for (c, rr, ctr) in &rings {
            for j in 0..ns {
                let th = j as f64 / ns as f64 * std::f64::consts::TAU;
                let rad = add(mul(e1, th.cos()), mul(e2, th.sin()));
                let p = add(*c, mul(rad, *rr));
                let n = match ctr {
                    Some(q) => {
                        let d = sub(*q, p);
                        let m = len(d);
                        if m > 1e-9 { mul(d, 1.0 / m) } else { mul(rad, -1.0) }
                    }
                    None => mul(rad, -1.0),
                };
                pos.push(p);
                nrm.push(n);
            }
        }
        for i in 0..rings.len() - 1 {
            for j in 0..ns {
                let j1 = (j + 1) % ns;
                quads.push([base + i * ns + j, base + (i + 1) * ns + j, base + i * ns + j1, base + (i + 1) * ns + j1]);
            }
        }
    }
    let nv = nrm.len();
    let wp: Vec<[f64; 3]> = pos.iter().map(|p| add(*p, pl.center)).collect();
    let (hv, _, cc) = pl.sdf_parts(&wp);
    let cv = cc?;
    // 地面から 0.5 m より深く、ほかのくり抜きの中でない頂点だけ
    let ok: Vec<bool> = (0..nv).map(|i| hv[i] < -0.5 && cv[i] > -0.05).collect();
    // 地上に開いた切り通し：地面より上の頂点は地面まで下げて、壁の上の端を地面につなぐ（X-71）
    let near: Vec<bool> = (0..nv).map(|i| ok[i] || (hv[i] < 4.0 && cv[i] > -0.05)).collect();
    for i in 0..nv {
        if near[i] && hv[i] > -0.3 {
            let l = len(pos[i]).max(1e-9);
            pos[i] = mul(pos[i], (l - hv[i] - 0.3) / l);
        }
    }
    let show = |t: [usize; 3]| t.iter().all(|&i| near[i]) && t.iter().any(|&i| ok[i]);
    let col = pl.underground_tint(&pos, vec![[0.44, 0.42, 0.4]; nv]);
    let s_ = sun();
    let mut v = vec![0f32; nv * 12];
    for i in 0..nv {
        let nn = nrm[i];
        let lam = dot(nn, s_).clamp(0.0, 1.0);
        // 切り通し・入口（浅い所）は昼夜で明るさが変わり、トンネルの奥（深い所）は変わらない
        let open = (1.0 - (-hv[i] - 6.0) / 8.0).clamp(0.0, 1.0);
        let rr = &mut v[i * 12..i * 12 + 12];
        for c in 0..3 {
            rr[c] = pos[i][c] as f32;
            rr[3 + c] = (nn[c] * open) as f32;
            rr[6 + c] = (col[i][c] * (0.62 + 0.18 * lam)) as f32;
        }
        rr[9] = 1.0;
        let (u, w) = tri_uv(nn, pos[i]);
        rr[10] = u;
        rr[11] = w;
    }
    let mut t: Vec<u32> = vec![];
    for [p00, p10, p01, p11] in quads {
        // (i,j) → (i+1,j) → (i,j+1) の順で、内側が表
        if show([p00, p10, p01]) {
            t.extend_from_slice(&[p00 as u32, p10 as u32, p01 as u32]);
        }
        if show([p10, p11, p01]) {
            t.extend_from_slice(&[p10 as u32, p11 as u32, p01 as u32]);
        }
    }
    if t.is_empty() {
        return None;
    }
    Some((v, t))
}

/// チャンク（角 o、一辺 ch）の中の地底湖の水面：(頂点（惑星ローカル）, 頂点の値 12 個ずつ, 三角形)。両面を描く
fn lake_quads(pl: &Planet, o: [f64; 3], ch: f64) -> (Vec<[f64; 3]>, Vec<f32>, Vec<u32>) {
    let (mut vs, mut ws, mut fs) = (vec![], vec![], vec![]);
    let c0 = pl.center;
    let step = 0.5;
    let Some(e) = pl.earth() else { return (vs, ws, fs) };
    for lk in &e.deco.lakes {
        let cl = len([lk[0], lk[1], lk[2]]).max(1e-9);
        let u = [lk[0] / cl, lk[1] / cl, lk[2] / cl];
        let p0 = mul(u, lk[4]);
        let rr = lk[3];
        if (0..3).any(|k| p0[k] + rr < o[k] || p0[k] - rr > o[k] + ch) {
            continue;
        }
        let rf = if u[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let t1 = {
            let c = cross(u, rf);
            mul(c, 1.0 / len(c))
        };
        let t2 = cross(u, t1);
        let at = |x: f64, z: f64| -> [f64; 3] { add(add(p0, mul(t1, x)), mul(t2, z)) };
        let n = (rr / step).ceil() as i64;
        let mut cells = vec![];
        let mut probe = vec![];
        for i in -n..n {
            for j in -n..n {
                let (x, z) = ((i as f64 + 0.5) * step, (j as f64 + 0.5) * step);
                if x * x + z * z > rr * rr {
                    continue;
                }
                let q = at(x, z);
                if (0..3).any(|k| q[k] < o[k] || q[k] >= o[k] + ch) {
                    continue;
                }
                cells.push((x, z));
                probe.push(add(add(q, mul(u, 0.05)), c0));
            }
        }
        if cells.is_empty() {
            continue;
        }
        let loc: Vec<[f64; 3]> = probe.iter().map(|p| sub(*p, c0)).collect();
        let sd = pl.sdf(&probe);
        let inb = pl.in_bores(&loc);
        for (k, (x, z)) in cells.into_iter().enumerate() {
            if sd[k] <= 0.0 || inb.get(k).copied().unwrap_or(false) {
                continue; // 岩の中・くり抜きの中（A-47）
            }
            let base = vs.len() as u32;
            let h = step * 0.5 + 0.02;
            for (dx, dz) in [(-h, -h), (h, -h), (h, h), (-h, h)] {
                let q = at(x + dx, z + dz);
                vs.push(q);
                let mut r12 = [0f32; 12];
                // 暗い洞窟の中の水：青緑（天井の明かりが映ったように、少しまだら）
                let gl = 0.9 + 0.1 * (((q[0] * 0.7).sin() + (q[2] * 0.6).cos()) * 0.5);
                r12[6] = (0.09 * gl) as f32;
                r12[7] = (0.30 * gl) as f32;
                r12[8] = (0.40 * gl) as f32;
                r12[9] = 1.0;
                r12[10] = (q[0] / 4.0) as f32;
                r12[11] = (q[2] / 4.0) as f32;
                ws.extend_from_slice(&r12);
            }
            fs.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            fs.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
        }
    }
    (vs, ws, fs)
}
