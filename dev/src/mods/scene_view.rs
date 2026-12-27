//! 景色の箱（`crate::core::scenery::Scenery`）を描く。
//! 場所の MOD（アマツ・ルナ・ポート）の画面側が使う。
//!
//! 要る：遊ぶ画面の担当が同じ物（client/play の SceneView）を作ったら、そちらにまとめる。

use crate::client::gfx::{DynMesh, Gfx};
use crate::core::scenery::{self, Part, Scenery};
use crate::util::v3::{self, V3};

const FACES: [(usize, f64); 6] = [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)];
/// 箱のふちの線（ブロックの輪郭の線と同じ考え方）
const EDGE_RGBA: [f32; 4] = [0.04, 0.045, 0.06, 0.55];
const AMBIENT: f64 = 0.38;

fn sun() -> V3 {
    v3::unit([0.35, 0.85, 0.4])
}

/// 模様：(ファイル, 1 枚の大きさ m, ドット絵か)
fn texture_of(kind: &str) -> Option<(&'static str, f64, bool)> {
    match kind {
        "rock" => Some(("px_rock.png", 0.5, true)),
        "metal" => Some(("metal.png", 2.0, false)),
        "ground" => Some(("ground.png", 2.5, false)),
        _ => None,
    }
}

fn round2(c: V3) -> [i64; 3] {
    c.map(|x| (x * 100.0).round() as i64)
}

/// 景色の箱の見た目の種類：岩・地面（道）・金属（建物など）・なし（光る物）
pub fn tex_kind(p: &Part) -> &'static str {
    if p.glow.is_some() {
        return "plain";
    }
    let c = round2(p.color);
    if [scenery::ROCK, scenery::ROCK2, scenery::ROCK3, scenery::MOON_G].iter().any(|x| round2(*x) == c) {
        return "rock";
    }
    if round2(scenery::CONC) == c || round2([0.40, 0.42, 0.45]) == c {
        return "ground";
    }
    "metal"
}

/// 箱 1 つの 6 面×4 頂点と法線（外から見て表になる回り順）
pub fn box_quads(c: V3, a: &[[f64; 3]; 3], e: V3) -> ([[V3; 4]; 6], [V3; 6]) {
    let mut v = [[[0.0; 3]; 4]; 6];
    let mut nn = [[0.0; 3]; 6];
    for (f, &(ax, sg)) in FACES.iter().enumerate() {
        let (a1, a2) = ((ax + 1) % 3, (ax + 2) % 3);
        let n = v3::scl(a[ax], sg);
        let u = v3::scl(a[a1], e[a1]);
        let w = v3::scl(a[a2], e[a2]);
        let cc = v3::madd(c, n, e[ax]);
        let q = [v3::sub(v3::sub(cc, u), w), v3::sub(v3::add(cc, u), w), v3::add(v3::add(cc, u), w), v3::add(v3::sub(cc, u), w)];
        let cr = v3::cross(v3::sub(q[1], q[0]), v3::sub(q[2], q[0]));
        let flip = v3::dot(cr, n) >= 0.0;
        v[f] = if flip { [q[3], q[2], q[1], q[0]] } else { q };
        nn[f] = n;
    }
    (v, nn)
}

/// 四角 n 個の三角形
pub fn quad_tris(n: usize) -> Vec<u32> {
    let mut t = Vec::with_capacity(n * 6);
    for q in 0..n as u32 {
        t.extend([q * 4, q * 4 + 1, q * 4 + 2, q * 4, q * 4 + 2, q * 4 + 3]);
    }
    t
}

struct Group {
    name: String,
    mesh: DynMesh,
    idx: Vec<usize>,
    v: Vec<f32>,
    /// 面の向き（光る物は v の法線を 0 にするので別に覚える）
    n: Vec<[f32; 3]>,
    nf: usize,
    bright: f64,
    tris: Vec<u32>,
    fresh: bool,
}

/// 景色の箱 1 か所の描画。ふつうの箱（影つき・模様つき）・明かり（点く／消える）・点滅のメッシュ
pub struct SceneView {
    groups: Vec<Group>,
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
        let mut out = vec![];
        for (name, idx) in order.iter().zip(groups) {
            let mesh = gfx.dyn_mesh(parent);
            gfx.set_two_sided(mesh.node, false);
            let kind = name.split_once(':').map(|x| x.1).unwrap_or("plain");
            let mut tile = 1.0;
            let tex = texture_of(kind);
            if let Some((file, t, pixel)) = tex {
                let path = crate::util::paths::textures().join(file);
                let tid = gfx.tex(&path.to_string_lossy(), pixel);
                gfx.set_texture(mesh.node, 0, tid);
                tile = t;
            }
            let keep = [0usize, 1, 2, 4, 5]; // 下の面は見えない
            let nf = keep.len();
            let mut v = vec![0f32; idx.len() * nf * 4 * 12];
            for (bi, &k) in idx.iter().enumerate() {
                let p = &s.parts[k];
                let c = v3::sub(p.c, center);
                let (vq, nq) = box_quads(c, &p.a, p.e);
                for (j, &f) in keep.iter().enumerate() {
                    // 模様の座標：面の中の 2 つの軸に沿った長さ（m）÷ 1 枚の大きさ
                    let ax = FACES[f].0;
                    let (a1, a2) = if ax != 1 { (if ax == 0 { 2 } else { 0 }, 1) } else { (2, 0) };
                    for q in 0..4 {
                        let pt = vq[f][q];
                        let rel = v3::sub(pt, c);
                        let row = ((bi * nf + j) * 4 + q) * 12;
                        let r = &mut v[row..row + 12];
                        for t in 0..3 {
                            r[t] = pt[t] as f32;
                            r[3 + t] = nq[f][t] as f32;
                        }
                        r[9] = 1.0;
                        r[10] = (v3::dot(rel, p.a[a1]) / tile) as f32;
                        r[11] = (v3::dot(rel, p.a[a2]) / tile) as f32;
                    }
                }
            }
            let n = idx.len() * nf;
            out.push(Group { name: name.clone(), mesh, idx, n: v.chunks_exact(12).map(|r| [r[3], r[4], r[5]]).collect(), v, nf, bright: if tex.is_some() { 1.35 } else { 1.15 }, tris: quad_tris(n), fresh: true });
        }
        let mut sv = SceneView { groups: out, edges: None, lights: None, blink_t: -1.0 };
        for gi in 0..sv.groups.len() {
            if sv.groups[gi].name.starts_with("static") {
                sv.colors(gfx, s, gi, false);
            }
        }
        sv.edges = Self::make_edges(gfx, parent, s);
        sv
    }

    /// ふつうの箱（光らない物）のふちに細い線（景色が平らな色の板に見えないように）
    fn make_edges(gfx: &mut Gfx, parent: usize, s: &Scenery) -> Option<DynMesh> {
        let mut signs = vec![];
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    signs.push([sx, sy, sz]);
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
        let mut quads: Vec<[V3; 4]> = vec![];
        for p in &s.parts {
            if p.glow.is_some() || !p.blink.is_null() || p.group.is_some() {
                continue;
            }
            let c = v3::sub(p.c, s.center);
            let (a, e) = (p.a, p.e);
            let emin = e[0].min(e[1]).min(e[2]);
            if emin < 0.04 {
                continue; // 細い棒・板は線を付けない
            }
            let w = (emin * 0.02).clamp(0.012, 0.04);
            let corners: Vec<V3> = signs.iter().map(|sg| {
                let q = [0, 1, 2].map(|j| sg[j] * (e[j] + w * 0.5));
                [0, 1, 2].map(|t| c[t] + q[0] * a[0][t] + q[1] * a[1][t] + q[2] * a[2][t])
            }).collect();
            for &(i, j) in &pairs {
                let ax = (0..3).find(|&k| signs[i][k] != signs[j][k]).unwrap_or(0);
                for o in [(ax + 1) % 3, (ax + 2) % 3] {
                    let d = v3::scl(a[o], w);
                    let (p0, p1) = (corners[i], corners[j]);
                    quads.push([v3::sub(p0, d), v3::sub(p1, d), v3::add(p1, d), v3::add(p0, d)]);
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
        let _ = m.set(gfx, &v, Some(&quad_tris(quads.len())));
        Some(m)
    }

    /// 色を入れる。光る部品は（static なら いつも、lights なら on のとき）光の色で影なし、ほかは影つき
    fn colors(&mut self, gfx: &mut Gfx, s: &Scenery, gi: usize, on: bool) {
        let sun = sun();
        let g = &mut self.groups[gi];
        let per = g.nf * 4;
        let stat = g.name.starts_with("static");
        for (bi, &k) in g.idx.iter().enumerate() {
            let Some(p) = s.parts.get(k) else { continue };
            let glowing = p.glow.is_some() && (stat || on);
            let base = if glowing { p.glow.unwrap_or(p.color) } else { p.color };
            for q in 0..per {
                let row = (bi * per + q) * 12;
                let mut col = base;
                let n = if glowing { [0.0; 3] } else { [0, 1, 2].map(|t| g.n[row / 12][t] as f64) };
                for t in 0..3 {
                    g.v[row + 3 + t] = n[t] as f32; // 光る物は 0（夜も同じ明るさ）
                }
                if !glowing {
                    let lam = v3::dot(n, sun).clamp(0.0, 1.0);
                    let kk = AMBIENT + (1.0 - AMBIENT) * lam;
                    col = col.map(|x| x * kk * g.bright);
                }
                for t in 0..3 {
                    g.v[row + 6 + t] = col[t].clamp(0.0, 1.0) as f32;
                }
            }
        }
        Self::upload(gfx, g);
    }

    fn upload(gfx: &mut Gfx, g: &mut Group) {
        if g.fresh {
            let _ = g.mesh.set(gfx, &g.v, Some(&g.tris));
            g.fresh = false;
        } else {
            let _ = g.mesh.set(gfx, &g.v, None);
        }
    }

    /// 毎フレーム：origin は浮動原点、lights_on は明かり（group のある箱）を点けるか、t は秒（点滅）
    pub fn update(&mut self, gfx: &mut Gfx, s: &Scenery, origin: V3, lights_on: bool, t: f64) {
        let pos = v3::sub(s.center, origin);
        for g in &self.groups {
            gfx.set_pos(g.mesh.node, pos);
        }
        if let Some(e) = &self.edges {
            gfx.set_pos(e.node, pos);
        }
        if self.lights != Some(lights_on) {
            self.lights = Some(lights_on);
            if let Some(gi) = self.groups.iter().position(|g| g.name == "lights") {
                self.colors(gfx, s, gi, lights_on);
            }
        }
        if let Some(gi) = self.groups.iter().position(|g| g.name == "blink") {
            if t - self.blink_t > 0.08 {
                self.blink_t = t;
                let g = &mut self.groups[gi];
                let per = g.nf * 4;
                for (bi, &k) in g.idx.iter().enumerate() {
                    let Some(p) = s.parts.get(k) else { continue };
                    let period = crate::util::val::as_f64(&p.blink).unwrap_or(1.0).max(1e-3);
                    let a = 0.5 + 0.5 * (t * 2.0 * std::f64::consts::PI / period + k as f64 * 0.7).sin();
                    let glow = p.glow.unwrap_or(p.color);
                    let cc = [0, 1, 2].map(|j| p.color[j] + (glow[j] - p.color[j]) * (0.25 + 0.75 * a));
                    for q in 0..per {
                        let row = (bi * per + q) * 12;
                        for j in 0..3 {
                            g.v[row + 3 + j] = 0.0; // 光る物：夜も同じ明るさ
                            g.v[row + 6 + j] = cc[j].clamp(0.0, 1.0) as f32;
                        }
                    }
                }
                Self::upload(gfx, g);
            }
        }
    }

    pub fn remove(&mut self, gfx: &mut Gfx) {
        for g in self.groups.drain(..) {
            g.mesh.remove(gfx);
        }
        if let Some(e) = self.edges.take() {
            e.remove(gfx);
        }
    }
}

/// 壁時計の秒（点滅に使う）
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() % 100000.0).unwrap_or(0.0)
}
