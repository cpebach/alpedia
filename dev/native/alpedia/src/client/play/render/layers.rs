//! 描画：ライトの光る箱（LightLayer）と、読み込み距離より遠い構築物の箱（LodLayer）

use crate::client::gfx::{DynMesh, Gfx};
use crate::core::construct::Construct;
use crate::util::{Val, ValExt};

use super::{ambient, quad_tris, set_mesh, sun, BOX_FACES};

/// ライトの光る箱（ブロックより少し大きく、半透明）
pub struct LightLayer {
    mesh: DynMesh,
    n: usize,
}

/// 光る箱の大きさ（ブロックの何倍）
const GROW: f64 = 1.06;

impl LightLayer {
    pub fn new(gfx: &mut Gfx, parent: usize) -> LightLayer {
        let mesh = gfx.dyn_mesh(parent);
        gfx.set_blend(mesh.node, true);
        gfx.set_depth_offset(mesh.node, 1);
        LightLayer { mesh, n: 0 }
    }

    /// cons：描いている構築物。now：ワールドの時刻（点滅）
    pub fn update<'a>(&mut self, gfx: &mut Gfx, cons: impl Iterator<Item = &'a Construct>, origin: [f64; 3], now: f64) {
        let mut ps: Vec<[[f64; 3]; 8]> = vec![];
        let mut cols: Vec<[f64; 3]> = vec![];
        for c in cons {
            for (i, d) in c.devs.iter().enumerate() {
                let Some(d) = d else { continue };
                if c.reg.device_type(&d.def) != Some("light") {
                    continue;
                }
                let st = &d.state;
                if !st.b("active", false) {
                    continue;
                }
                let b = st.f("blink", 0.0);
                if b > 0.0 && now.rem_euclid(b) > b * 0.5 {
                    continue;
                }
                let pick = |v: Option<&Val>| v.and_then(|v| v.as_array()).filter(|a| a.len() >= 3)
                    .map(|a| [a[0].as_f64().unwrap_or(1.0), a[1].as_f64().unwrap_or(1.0), a[2].as_f64().unwrap_or(1.0)]);
                let col = pick(st.get("color"))
                    .or_else(|| pick(c.reg.device(&d.def).and_then(|x| x.get("params")).and_then(|p| p.get("color"))))
                    .unwrap_or([1.0, 0.86, 0.55]);
                let v8 = &c.pos[8 * i..8 * i + 8];
                let mut ctr = [0.0; 3];
                for p in v8 {
                    for k in 0..3 {
                        ctr[k] += p[k] / 8.0;
                    }
                }
                let mut p = [[0.0; 3]; 8];
                for j in 0..8 {
                    for k in 0..3 {
                        p[j][k] = (v8[j][k] - ctr[k]) * GROW + ctr[k] - origin[k];
                    }
                }
                ps.push(p);
                cols.push(col);
            }
        }
        if ps.is_empty() {
            if self.n != 0 {
                let _ = self.mesh.set(gfx, &[], Some(&[]));
                self.n = 0;
            }
            return;
        }
        let mut out = vec![0f32; ps.len() * 24 * 12];
        for (b, p) in ps.iter().enumerate() {
            for (f, face) in BOX_FACES.iter().enumerate() {
                for (q, &vi) in face.iter().enumerate() {
                    let o = ((b * 6 + f) * 4 + q) * 12;
                    let r = &mut out[o..o + 12];
                    for k in 0..3 {
                        r[k] = p[vi][k] as f32;
                        r[6 + k] = cols[b][k] as f32;
                    }
                    r[9] = 0.92;
                }
            }
        }
        if ps.len() != self.n {
            self.n = ps.len();
            set_mesh(gfx, &mut self.mesh, &out, &quad_tris(ps.len() * 6));
        } else {
            let _ = self.mesh.set(gfx, &out, None);
        }
    }
}

/// 読み込み距離より遠い構築物の、大まかな箱（止まっている物はまとめて 1 回だけ作る）
pub struct LodLayer {
    stat: DynMesh,
    moving: DynMesh,
    key: Option<Vec<(String, u64)>>,
    base: [f64; 3],
    n_moving: usize,
}

fn lod_verts(c: &mut Construct, base: [f64; 3]) -> Vec<f32> {
    let (cc, h, col) = c.lod_boxes();
    if cc.is_empty() {
        return vec![];
    }
    let (r, t) = c.lattice_pose();
    let flat = |v: &[[f64; 3]]| -> Vec<f64> { v.iter().flat_map(|x| x.iter().copied()).collect() };
    let rr: Vec<f64> = r.iter().flat_map(|x| x.iter().copied()).collect();
    crate::phys::render_api::lod_vertices(&flat(&cc), &flat(&h), &flat(&col), &rr, t, base, c.size, sun(), ambient()).unwrap_or_default()
}

impl LodLayer {
    pub fn new(gfx: &mut Gfx, parent: usize) -> LodLayer {
        let stat = gfx.dyn_mesh(parent);
        let moving = gfx.dyn_mesh(parent);
        LodLayer { stat, moving, key: None, base: [0.0; 3], n_moving: 0 }
    }

    pub fn update(&mut self, gfx: &mut Gfx, cons: &mut [&mut Construct], origin: [f64; 3]) {
        let (mut statics, mut moving): (Vec<&mut Construct>, Vec<&mut Construct>) = (vec![], vec![]);
        for c in cons.iter_mut() {
            if c.is_static() || c.asleep {
                statics.push(c);
            } else {
                moving.push(c);
            }
        }
        let mut key: Vec<(String, u64)> = statics.iter().map(|c| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            format!("{:?}", c.pose_key()).hash(&mut h);
            (c.id.clone(), h.finish())
        }).collect();
        key.sort();
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.base = origin;
            let mut v = vec![];
            for c in statics.iter_mut() {
                v.extend(lod_verts(c, origin));
            }
            let n = v.len() / 12;
            set_mesh(gfx, &mut self.stat, &v, &quad_tris(n / 4));
        }
        let b = self.base;
        gfx.set_pos(self.stat.node, [b[0] - origin[0], b[1] - origin[1], b[2] - origin[2]]);
        if !moving.is_empty() || self.n_moving != 0 {
            let mut v = vec![];
            for c in moving.iter_mut() {
                v.extend(lod_verts(c, origin));
            }
            let n = v.len() / 12;
            self.n_moving = n;
            set_mesh(gfx, &mut self.moving, &v, &quad_tris(n / 4));
        }
    }
}
