//! 大都市圏（画面側。元の client.py）：遠くの建物（まだブロックで置いていない物）を窓の模様の箱で、線路を細い帯で描く。
//!
//! ブロックで置いた建物は描かない（置いた物の組が変わったら作り直す）。メッシュは惑星ローカルで作り、毎フレームは位置だけ変える。

use std::collections::{HashMap, HashSet};

use crate::client::addon::{ClientAddon, ClientCx};
use crate::client::gfx::{DynMesh, Gfx, ROOT};
use crate::client::play::render::{shade_rs, sun, AMBIENT};
use crate::client::ui::Overlay;
use crate::util::v3::{self, V3};

use super::addon::MegaAddon;
use super::np;
use super::transit;

fn color(style: &str) -> V3 {
    match style {
        "tower" => [0.42, 0.52, 0.62],
        "office" => [0.66, 0.66, 0.66],
        "apartment" => [0.78, 0.74, 0.66],
        "factory" => [0.58, 0.58, 0.6],
        "warehouse" => [0.42, 0.45, 0.52],
        "tank" => [0.88, 0.88, 0.88],
        "chimney" => [0.72, 0.7, 0.68],
        _ => [0.6, 0.6, 0.6],
    }
}

fn windowed(style: &str) -> bool {
    matches!(style, "tower" | "office" | "apartment")
}

/// 壁の窓の模様（4 m × 4 m で 1 枚）。白い壁に濃い窓（色は頂点の色を掛ける）
pub fn window_pixels() -> (u32, u32, Vec<u8>) {
    const S: usize = 32;
    let mut img = vec![255u8; S * S * 4];
    for gy in 0..2 {
        for gx in 0..2 {
            let (y0, x0) = (gy * 16 + 4, gx * 16 + 3);
            for y in y0..y0 + 9 {
                for x in x0..x0 + 10 {
                    let k = (y * S + x) * 4;
                    img[k..k + 3].copy_from_slice(&[70, 85, 105]);
                }
            }
        }
    }
    (S as u32, S as u32, img)
}

/// 箱 1 つ（中心 c・軸 x y z・半分の大きさ e）の面を頂点（12 個ずつ）・三角形に足す。下の面は作らない
#[allow(clippy::too_many_arguments)]
fn push_box(vs: &mut Vec<f32>, ts: &mut Vec<u32>, c: V3, x: V3, y: V3, z: V3, e: V3, col: V3, win: bool) {
    let sun = sun();
    let faces = [(x, e[0], y, e[1], z, e[2], true), (v3::neg(x), e[0], y, e[1], z, e[2], true), (z, e[2], y, e[1], x, e[0], true),
                 (v3::neg(z), e[2], y, e[1], x, e[0], true), (y, e[1], x, e[0], z, e[2], false)];
    for (n, en, a, ea, b, eb, side) in faces {
        let cc = v3::madd(c, n, en);
        let p = [v3::sub(v3::sub(cc, v3::scl(a, ea)), v3::scl(b, eb)), v3::add(v3::sub(cc, v3::scl(a, ea)), v3::scl(b, eb)),
                 v3::add(v3::add(cc, v3::scl(a, ea)), v3::scl(b, eb)), v3::sub(v3::add(cc, v3::scl(a, ea)), v3::scl(b, eb))];
        let k = shade_rs(sun, AMBIENT, n, col);
        let (hh, ww) = (2.0 * ea / 4.0, 2.0 * eb / 4.0);
        let uvq = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let base = (vs.len() / 12) as u32;
        for q in 0..4 {
            let f = if side { 1.0 } else { 0.85 };
            let (u, v) = if side && win { (ww * uvq[q].0, hh * uvq[q].1) } else { (0.02, 0.02) };
            vs.extend([p[q][0] as f32, p[q][1] as f32, p[q][2] as f32, n[0] as f32, n[1] as f32, n[2] as f32,
                       (k[0] * f) as f32, (k[1] * f) as f32, (k[2] * f) as f32, 1.0, u as f32, v as f32]);
        }
        ts.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

pub struct MegaClient {
    root: Option<usize>,
    meshes: HashMap<String, DynMesh>,
    version: Option<u64>,
    track_mesh: Option<DynMesh>,
    tex: Option<usize>,
}

impl MegaClient {
    pub fn new(cx: &mut ClientCx<'_>) -> MegaClient {
        let (w, h, px) = window_pixels();
        let tex = cx.gfx.tex_rgba(w, h, &px, false);
        MegaClient { root: None, meshes: HashMap::new(), version: None, track_mesh: None, tex }
    }

    fn build(&mut self, gfx: &mut Gfx, p: &MegaAddon) {
        let Some(plan) = p.plan() else { return };
        let root = self.root.unwrap();
        let made: HashSet<&String> = p.made.keys().chain(p.kept.iter()).collect();
        for s in &plan.sites {
            let bs: Vec<&super::plan::Building> = plan.buildings.iter().filter(|b| b.site == s.id && !made.contains(&b.id) && !p.gone.contains(&b.id)).collect();
            let tex = self.tex;
            let m = self.meshes.entry(s.id.clone()).or_insert_with(|| {
                let m = gfx.dyn_mesh(root);
                gfx.set_two_sided(m.node, true);
                gfx.set_texture(m.node, 0, tex);
                m
            });
            if bs.is_empty() {
                let _ = m.set(gfx, &[], None);
                continue;
            }
            let (mut vs, mut ts) = (vec![], vec![]);
            let zr = s.f[2];
            for b in bs {
                let up = b.dir;
                let z = v3::unit(v3::sub(zr, v3::scl(up, v3::dot(zr, up))));
                let x = v3::cross(up, z);
                let c = v3::scl(up, b.g + b.h / 2.0);
                push_box(&mut vs, &mut ts, c, x, up, z, [b.w / 2.0, b.h / 2.0, b.d / 2.0], color(b.style), windowed(b.style));
            }
            let _ = m.set(gfx, &vs, Some(&ts));
        }
        if self.track_mesh.is_none() {
            self.build_tracks(gfx, p);
        }
    }

    fn build_tracks(&mut self, gfx: &mut Gfx, p: &MegaAddon) {
        let Some(plan) = p.plan() else { return };
        let (mut vs, mut ts) = (vec![], vec![]);
        for ln in &plan.lines {
            let (pm, u) = (&ln.p, &ln.u);
            let n = pm.len();
            let t = np::units(&np::gradient3(pm));
            let base = (vs.len() / 12) as u32;
            for i in 0..n {
                let rt = v3::unit(v3::cross(u[i], t[i]));
                let c = v3::madd(pm[i], u[i], -0.6);
                for q in [v3::madd(c, rt, -4.5), v3::madd(c, rt, 4.5)] {
                    vs.extend([q[0] as f32, q[1] as f32, q[2] as f32, u[i][0] as f32, u[i][1] as f32, u[i][2] as f32, 0.33, 0.31, 0.3, 1.0, 0.02, 0.02]);
                }
            }
            for i in 0..n - 1 {
                if ln.kinds.get(i).map_or(false, |k| *k == transit::SHARED) {
                    continue;
                }
                let k = base + 2 * i as u32;
                ts.extend([k, k + 1, k + 3, k, k + 3, k + 2]);
            }
        }
        let mut m = gfx.dyn_mesh(self.root.unwrap());
        gfx.set_two_sided(m.node, true);
        if !vs.is_empty() {
            let _ = m.set(gfx, &vs, Some(&ts));
        }
        self.track_mesh = Some(m);
    }
}

impl ClientAddon for MegaClient {
    fn name(&self) -> &str {
        "megalopolis"
    }
    crate::client_any!();

    fn update(&mut self, cx: &mut ClientCx<'_>, _dt: f64, _far: f64) {
        let origin = cx.origin;
        let gfx = &mut *cx.gfx;
        let w = &cx.play.world;
        let Some(p) = w.addon_ref::<MegaAddon>("megalopolis") else { return };
        let (Some(_), Some(pi)) = (p.plan(), p.planet) else { return };
        if self.root.is_none() {
            self.root = Some(gfx.node(ROOT));
        }
        let c = v3::sub(w.planets[pi].center, origin);
        let mut m = [0.0; 16];
        m[0] = 1.0;
        m[5] = 1.0;
        m[10] = 1.0;
        m[12] = c[0];
        m[13] = c[1];
        m[14] = c[2];
        m[15] = 1.0;
        gfx.set_mat(self.root.unwrap(), &m);
        if self.version != Some(p.version) {
            self.version = Some(p.version);
            self.build(gfx, &p);
        }
    }

    fn destroy(&mut self, gfx: &mut Gfx, _hud: &mut Overlay) {
        if let Some(r) = self.root.take() {
            gfx.remove(r);
        }
        self.meshes.clear();
        self.track_mesh = None;
    }
}
