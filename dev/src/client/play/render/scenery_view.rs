//! 景色の箱（`crate::core::scenery::Scenery`）を描く（前の SceneView）。シナリオ・場所の MOD の画面側も使う。

use crate::client::gfx::{DynMesh, Gfx};
use crate::core::scenery::{Part, Scenery, CONC, MOON_G, ROCK, ROCK2, ROCK3};
use crate::util::val::as_f64;

use super::{ambient, dot, cross, quad_tris, sauce_texture, set_mesh, sun};

const FACES: [(usize, f64); 6] = [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)];
/// 見た目の種類：(テクスチャ, 1 枚の大きさ m)。岩はブロックと同じドット絵
const TEXTURES: [(&str, &str, f64); 3] = [("rock", "px_rock.png", 0.5), ("metal", "metal.png", 2.0), ("ground", "ground.png", 2.5)];
/// 箱のふちの線
const EDGE_RGBA: [f32; 4] = [0.04, 0.045, 0.06, 0.55];

fn round2(x: f64) -> f64 {
    (x * 100.0).round_ties_even() / 100.0
}

/// 箱 → 各面の 4 頂点・法線（外から見て表になる回り順）
pub fn box_quads(c: [f64; 3], a: [[f64; 3]; 3], e: [f64; 3]) -> ([[[f64; 3]; 4]; 6], [[f64; 3]; 6]) {
    let mut v = [[[0.0; 3]; 4]; 6];
    let mut nn = [[0.0; 3]; 6];
    for (f, &(ax, sg)) in FACES.iter().enumerate() {
        let (a1, a2) = ((ax + 1) % 3, (ax + 2) % 3);
        let n: [f64; 3] = std::array::from_fn(|k| a[ax][k] * sg);
        let u: [f64; 3] = std::array::from_fn(|k| a[a1][k] * e[a1]);
        let w: [f64; 3] = std::array::from_fn(|k| a[a2][k] * e[a2]);
        let cc: [f64; 3] = std::array::from_fn(|k| c[k] + n[k] * e[ax]);
        let q = [
            std::array::from_fn(|k| cc[k] - u[k] - w[k]),
            std::array::from_fn(|k| cc[k] + u[k] - w[k]),
            std::array::from_fn(|k| cc[k] + u[k] + w[k]),
            std::array::from_fn(|k| cc[k] - u[k] + w[k]),
        ];
        let cr = cross(std::array::from_fn(|k| q[1][k] - q[0][k]), std::array::from_fn(|k| q[2][k] - q[0][k]));
        let flip = dot(cr, n) >= 0.0;
        v[f] = if flip { [q[3], q[2], q[1], q[0]] } else { q };
        nn[f] = n;
    }
    (v, nn)
}

/// 景色の箱の見た目の種類：rock・ground・metal・plain
pub fn tex_kind(p: &Part) -> &'static str {
    if p.glow.is_some() {
        return "plain";
    }
    let c = p.color.map(round2);
    if [ROCK, ROCK2, ROCK3, MOON_G].iter().any(|x| x.map(round2) == c) {
        return "rock";
    }
    if CONC.map(round2) == c || c == [0.40, 0.42, 0.45].map(round2) {
        return "ground";
    }
    "metal"
}

struct Item {
    name: String,
    mesh: DynMesh,
    idx: Vec<usize>,
    v: Vec<f32>,
    /// 面の向き（光る物は v の法線を 0 にするので別に覚える）
    n: Vec<[f32; 3]>,
    nf: usize,
    nb: usize,
    new: bool,
    bright: f64,
}

/// 景色の箱 1 か所の描画
pub struct SceneView {
    /// 景色の id（MOD の scenes の中の物）
    pub id: String,
    items: Vec<Item>,
    edges: Option<DynMesh>,
    lights: Option<bool>,
    blink_t: f64,
}

impl SceneView {
    pub fn new(gfx: &mut Gfx, parent: usize, s: &Scenery) -> SceneView {
        let mut order: Vec<String> = vec![];
        let mut groups: Vec<Vec<usize>> = vec![];
        for (k, p) in s.parts.iter().enumerate() {
            let key = if !p.blink.is_null() {
                "blink".to_string()
            } else if p.group.is_some() {
                "lights".to_string()
            } else {
                format!("static:{}", tex_kind(p))
            };
            match order.iter().position(|x| *x == key) {
                Some(i) => groups[i].push(k),
                None => {
                    order.push(key);
                    groups.push(vec![k]);
                }
            }
        }
        let center = s.center;
        let mut items = vec![];
        for (name, idx) in order.iter().zip(groups.iter()) {
            let mesh = gfx.dyn_mesh(parent);
            gfx.set_two_sided(mesh.node, false);
            let kind = name.split_once(':').map(|x| x.1).unwrap_or("plain");
            let mut tile = 1.0;
            let tk = TEXTURES.iter().find(|t| t.0 == kind);
            if let Some(&(k, file, t)) = tk {
                let tex = sauce_texture(gfx, file, k == "rock");
                gfx.set_texture(mesh.node, 0, tex);
                tile = t;
            }
            let keep = [0usize, 1, 2, 4, 5]; // 下の面は見えない
            let nf = keep.len();
            let nb = idx.len();
            let mut v = vec![0f32; nb * nf * 4 * 12];
            for (bi, &k) in idx.iter().enumerate() {
                let p = &s.parts[k];
                let c: [f64; 3] = std::array::from_fn(|j| p.c[j] - center[j]);
                let a = p.a;
                let (vq, nq) = box_quads(c, a, p.e);
                for (j, &f) in keep.iter().enumerate() {
                    // 模様の座標：面の中の 2 つの軸に沿った長さ（m）÷ 1 枚の大きさ
                    let ax = FACES[f].0;
                    let (a1, a2) = if ax != 1 { (if ax == 0 { 2 } else { 0 }, 1) } else { ((ax + 1) % 3, (ax + 2) % 3) };
                    for q in 0..4 {
                        let pp = vq[f][q];
                        let rel: [f64; 3] = std::array::from_fn(|t| pp[t] - c[t]);
                        let row = ((bi * nf + j) * 4 + q) * 12;
                        let r = &mut v[row..row + 12];
                        for t in 0..3 {
                            r[t] = pp[t] as f32;
                            r[3 + t] = nq[f][t] as f32;
                        }
                        r[9] = 1.0;
                        r[10] = (dot(rel, a[a1]) / tile) as f32;
                        r[11] = (dot(rel, a[a2]) / tile) as f32;
                    }
                }
            }
            items.push(Item { name: name.clone(), mesh, idx: idx.clone(), n: v.chunks_exact(12).map(|r| [r[3], r[4], r[5]]).collect(), v, nf, nb, new: true, bright: if tk.is_some() { 1.35 } else { 1.15 } });
        }
        let mut sv = SceneView { id: s.id.clone(), items, edges: None, lights: None, blink_t: -1.0 };
        for i in 0..sv.items.len() {
            if sv.items[i].name.starts_with("static") {
                sv.colors(gfx, s, i, false);
            }
        }
        sv.edges = Self::make_edges(gfx, parent, s);
        sv
    }

    fn make_edges(gfx: &mut Gfx, parent: usize, s: &Scenery) -> Option<DynMesh> {
        let idx: Vec<usize> = (0..s.parts.len()).filter(|&k| {
            let p = &s.parts[k];
            p.glow.is_none() && p.blink.is_null() && p.group.is_none()
        }).collect();
        if idx.is_empty() {
            return None;
        }
        let mut signs = [[0.0f64; 3]; 8];
        let mut t = 0;
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    signs[t] = [sx, sy, sz];
                    t += 1;
                }
            }
        }
        let mut pairs = vec![];
        for i in 0..8 {
            for j in i + 1..8 {
                if (0..3).filter(|&k| signs[i][k] != signs[j][k]).count() == 1 {
                    pairs.push((i, j));
                }
            }
        }
        let center = s.center;
        let mut quads: Vec<[[f64; 3]; 4]> = vec![];
        for &k in &idx {
            let p = &s.parts[k];
            let c: [f64; 3] = std::array::from_fn(|j| p.c[j] - center[j]);
            let (a, e) = (p.a, p.e);
            let emin = e[0].min(e[1]).min(e[2]);
            if emin < 0.04 {
                continue; // 細い棒・板は線を付けない
            }
            let w = (emin * 0.02).clamp(0.012, 0.04);
            let corners: Vec<[f64; 3]> = signs.iter().map(|sg| {
                let q: [f64; 3] = std::array::from_fn(|j| sg[j] * (e[j] + w * 0.5));
                std::array::from_fn(|t| c[t] + (q[0] * a[0][t] + q[1] * a[1][t] + q[2] * a[2][t]))
            }).collect();
            for &(i, j) in &pairs {
                let ax = (0..3).find(|&k| signs[i][k] != signs[j][k]).unwrap_or(0);
                for o in [(ax + 1) % 3, (ax + 2) % 3] {
                    let d: [f64; 3] = std::array::from_fn(|t| a[o][t] * w);
                    let (p0, p1) = (corners[i], corners[j]);
                    quads.push([std::array::from_fn(|t| p0[t] - d[t]), std::array::from_fn(|t| p1[t] - d[t]),
                                std::array::from_fn(|t| p1[t] + d[t]), std::array::from_fn(|t| p0[t] + d[t])]);
                }
            }
        }
        if quads.is_empty() {
            return None;
        }
        let mut v = vec![0f32; quads.len() * 4 * 12];
        for (qi, q) in quads.iter().enumerate() {
            for (j, p) in q.iter().enumerate() {
                let r = &mut v[(qi * 4 + j) * 12..(qi * 4 + j) * 12 + 12];
                for t in 0..3 {
                    r[t] = p[t] as f32;
                }
                r[4] = 3.0; // 陰影なし（昼夜の明るさだけ）
                r[6..10].copy_from_slice(&EDGE_RGBA);
            }
        }
        let mut m = gfx.dyn_mesh(parent);
        gfx.set_blend(m.node, true);
        gfx.set_depth_offset(m.node, 1);
        set_mesh(gfx, &mut m, &v, &quad_tris(quads.len()));
        Some(m)
    }

    fn put(gfx: &mut Gfx, it: &mut Item) {
        if it.new {
            set_mesh(gfx, &mut it.mesh, &it.v, &quad_tris(it.nb * it.nf));
            it.new = false;
        } else {
            let _ = it.mesh.set(gfx, &it.v, None);
        }
    }

    fn colors(&mut self, gfx: &mut Gfx, s: &Scenery, i: usize, on: bool) {
        let (sn, amb) = (sun(), ambient());
        let it = &mut self.items[i];
        let per = it.nf * 4;
        let stat = it.name.starts_with("static");
        for (bi, &k) in it.idx.iter().enumerate() {
            let Some(p) = s.parts.get(k) else { continue };
            let glowing = p.glow.is_some() && (stat || on);
            let base = if glowing { p.glow.unwrap_or(p.color) } else { p.color };
            for q in 0..per {
                let row = (bi * per + q) * 12;
                let mut col = base;
                let n = if glowing { [0.0; 3] } else { [0, 1, 2].map(|t| it.n[row / 12][t] as f64) };
                for t in 0..3 {
                    it.v[row + 3 + t] = n[t] as f32; // 光る物は 0（夜も同じ明るさ）
                }
                if !glowing {
                    let lam = dot(n, sn).clamp(0.0, 1.0);
                    let kk = amb + (1.0 - amb) * lam;
                    col = std::array::from_fn(|t| base[t] * kk * it.bright);
                }
                for t in 0..3 {
                    it.v[row + 6 + t] = col[t].clamp(0.0, 1.0) as f32;
                }
            }
        }
        Self::put(gfx, it);
    }

    /// 毎フレーム。lights_on：まとめて点け消しする明かり。t：時刻（点滅）
    pub fn update(&mut self, gfx: &mut Gfx, s: &Scenery, origin: [f64; 3], lights_on: bool, t: f64) {
        let c = s.center;
        let pos = [c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]];
        for it in &self.items {
            gfx.set_pos(it.mesh.node, pos);
        }
        if let Some(e) = &self.edges {
            gfx.set_pos(e.node, pos);
        }
        if self.lights != Some(lights_on) {
            self.lights = Some(lights_on);
            if let Some(i) = self.items.iter().position(|x| x.name == "lights") {
                self.colors(gfx, s, i, lights_on);
            }
        }
        if let Some(i) = self.items.iter().position(|x| x.name == "blink") {
            if t - self.blink_t > 0.08 {
                self.blink_t = t;
                let it = &mut self.items[i];
                let per = it.nf * 4;
                for (bi, &k) in it.idx.iter().enumerate() {
                    let Some(p) = s.parts.get(k) else { continue };
                    let period = as_f64(&p.blink).unwrap_or(1.0).max(1e-3);
                    let a = 0.5 + 0.5 * (t * 2.0 * std::f64::consts::PI / period + k as f64 * 0.7).sin();
                    let glow = p.glow.unwrap_or(p.color);
                    let cc: [f64; 3] = std::array::from_fn(|j| p.color[j] + (glow[j] - p.color[j]) * (0.25 + 0.75 * a));
                    for q in 0..per {
                        let row = (bi * per + q) * 12;
                        for j in 0..3 {
                            it.v[row + 3 + j] = 0.0; // 光る物：夜も同じ明るさ
                            it.v[row + 6 + j] = cc[j].clamp(0.0, 1.0) as f32;
                        }
                    }
                }
                Self::put(gfx, it);
            }
        }
    }

    pub fn remove(&mut self, gfx: &mut Gfx) {
        for it in self.items.drain(..) {
            it.mesh.remove(gfx);
        }
        if let Some(e) = self.edges.take() {
            e.remove(gfx);
        }
    }
}
