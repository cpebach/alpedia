//! 描画：機器の記号（DecalView）。機器ブロックの外に見えている面に、種類ごとの記号の四角を貼る。

use std::cell::RefCell;

use crate::client::gfx::{DynMesh, Gfx};
use crate::client::icons::{decal_atlas, DECAL_TYPES};
use crate::core::construct::{Construct, DIRS};
use crate::util::ValExt;

use super::{ambient, quad_tris, set_mesh, sun};

thread_local! {
    static ATLAS_TEX: RefCell<Option<Option<usize>>> = const { RefCell::new(None) };
}

fn atlas_tex(gfx: &mut Gfx) -> Option<usize> {
    if let Some(t) = ATLAS_TEX.with(|a| *a.borrow()) {
        return t;
    }
    let a = decal_atlas();
    let t = gfx.tex_rgba(a.img.w as u32, a.img.h as u32, &a.img.px, false);
    ATLAS_TEX.with(|x| *x.borrow_mut() = Some(t));
    t
}

/// 遊ぶ画面を閉じたとき（テクスチャは窓と一緒に消えないが、覚えを捨てておく）
pub fn forget_atlas() {
    ATLAS_TEX.with(|x| *x.borrow_mut() = None);
}

struct Items {
    vox: Vec<usize>,
    nl: Vec<f64>,
    al: Vec<f64>,
    uv: Vec<f32>,
}

pub struct DecalView {
    mesh: DynMesh,
    version: Option<u64>,
    sig: Vec<usize>,
    items: Option<Items>,
    visible: bool,
    placed: Option<(&'static str, u64, u64)>,
    n_quads: usize,
}

impl DecalView {
    pub fn new(gfx: &mut Gfx, parent: usize) -> DecalView {
        let mesh = gfx.dyn_mesh(parent);
        gfx.set_blend(mesh.node, true);
        gfx.set_depth_offset(mesh.node, 2);
        gfx.set_depth_write(mesh.node, false);
        gfx.set_bin(mesh.node, 5);
        let t = atlas_tex(gfx);
        gfx.set_texture(mesh.node, 0, t);
        gfx.show(mesh.node, false);
        DecalView { mesh, version: None, sig: vec![], items: None, visible: false, placed: None, n_quads: usize::MAX }
    }

    fn rebuild(&mut self, c: &Construct) {
        let atlas = decal_atlas();
        let uvmap = |k: &str, v: &str| atlas.uv.get(&(k.to_string(), v.to_string())).copied();
        let reg = c.reg.clone();
        let mut it = Items { vox: vec![], nl: vec![], al: vec![], uv: vec![] };
        let mut push = |i: usize, n: [i64; 3], up: [i64; 3], uv: [f64; 4]| {
            it.vox.push(i);
            it.nl.extend(n.iter().map(|x| *x as f64));
            it.al.extend(up.iter().map(|x| *x as f64));
            it.uv.extend(uv.iter().map(|x| *x as f32));
        };
        for (i, d) in c.devs.iter().enumerate() {
            let Some(d) = d else { continue };
            let dd = reg.device(&d.def);
            let mark = dd.map(|x| x.s("mark", "")).unwrap_or("");
            let mut kind = if mark.is_empty() { dd.map(|x| x.s("type", "")).unwrap_or("") } else { mark }.to_string();
            if !DECAL_TYPES.contains(&kind.as_str()) {
                kind = "other".into();
            }
            let directional = dd.map(|x| x.b("directional", false)).unwrap_or(false);
            let dv = DIRS[d.dir % 6];
            let bend = if crate::core::actuator::is_hinge_dev(Some(d), Some(&reg)) { Some(crate::core::actuator::hinge_side(d)) } else { None };
            let disp_faces: Vec<usize> = match d.state.get("display") {
                Some(disp) if disp.get("text").map(crate::util::val::truthy).unwrap_or(false) => super::construct_view::display_faces(c, i, disp),
                _ => vec![],
            };
            let cell = c.cells[i];
            for f in 0..6usize {
                let n = DIRS[f];
                if c.index.contains_key(&[cell[0] + n[0], cell[1] + n[1], cell[2] + n[2]]) || disp_faces.contains(&f) {
                    continue;
                }
                let default_up = if n[1] != 0 { [0, 0, 1] } else { [0, 1, 0] };
                let (var, up) = if directional {
                    let dt = dv[0] * n[0] + dv[1] * n[1] + dv[2] * n[2];
                    if bend == Some(f) {
                        // ヒンジの曲がる側の面：曲がった矢印
                        if let Some(uv) = uvmap("bend", "plain") {
                            push(i, n, dv, uv);
                        }
                        continue;
                    }
                    if dt == 1 {
                        ("front", default_up)
                    } else if dt == -1 {
                        ("back", default_up)
                    } else {
                        ("side", dv)
                    }
                } else {
                    ("plain", default_up)
                };
                // 推進機・アクチュエーターは、向きの面と反対の面に、その面の役割の印を貼る
                let face: Option<(&str, &str)> = match (kind.as_str(), var) {
                    ("thruster", "front") => Some(("thrust_face", "front")),
                    ("thruster", "back") => Some(("nozzle", "plain")),
                    ("actuator", "front") => Some(("shaft", "front")),
                    ("piston", "front") => Some(("rod", "front")),
                    ("hinge", "front") => Some(("hinge_face", "front")),
                    ("actuator" | "piston" | "hinge", "back") => Some(("mount", "plain")),
                    _ => None,
                };
                if let Some(uv) = face.and_then(|(fk, fv)| uvmap(fk, fv)) {
                    push(i, n, up, uv);
                    continue;
                }
                if let Some(uv) = uvmap(&kind, var) {
                    push(i, n, up, uv);
                }
            }
        }
        self.version = Some(c.version);
        self.placed = None;
        self.items = if it.vox.is_empty() { None } else { Some(it) };
    }

    fn display_sig(c: &mut Construct) -> Vec<usize> {
        c.dev_ids(Some("computer")).into_iter().filter(|&i| {
            c.devs[i].as_ref().and_then(|d| d.state.get("display")).and_then(|x| x.get("text")).map(crate::util::val::truthy).unwrap_or(false)
        }).collect()
    }

    /// tag・local：剛体・静止中なら置き方の目印と構築物の向きでの 8 頂点（無ければ世界の位置で毎回作る）
    pub fn update(&mut self, gfx: &mut Gfx, c: &mut Construct, origin: [f64; 3], max_dist: f64, tag: Option<(&'static str, u64, u64)>,
                  local: Option<&[[[f64; 3]; 8]]>) {
        let ver_diff = self.version != Some(c.version);
        if self.items.is_some() || ver_diff {
            let sig = Self::display_sig(c);
            if ver_diff || sig != self.sig {
                self.sig = sig;
                self.rebuild(c);
                if self.items.is_none() {
                    let _ = self.mesh.set(gfx, &[], Some(&[]));
                    self.n_quads = 0;
                }
            }
        }
        let Some(items) = &self.items else { return };
        // 遠くの構築物では記号を出さない（外側の球で大まかに、近ければブロックごとに）
        let (ctr, rad) = c.bounds();
        let q = [ctr[0] - origin[0], ctr[1] - origin[1], ctr[2] - origin[2]];
        let near = if (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt() - rad > max_dist {
            false
        } else {
            let mut mn = f64::INFINITY;
            for p in c.pos.iter().step_by(8) {
                let r = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
                mn = mn.min(r[0] * r[0] + r[1] * r[1] + r[2] * r[2]);
            }
            mn < max_dist * max_dist
        };
        if !near {
            if self.visible {
                gfx.show(self.mesh.node, false);
                self.visible = false;
            }
            return;
        }
        if !self.visible {
            gfx.show(self.mesh.node, true);
            self.visible = true;
        }
        let (p8, base): (Vec<f64>, [f64; 3]) = match (tag, local) {
            (Some(t), Some(l)) => {
                if self.placed == Some(t) {
                    return;
                }
                self.placed = Some(t);
                (items.vox.iter().flat_map(|&i| l[i].iter().flat_map(|p| p.iter().copied())).collect(), [0.0; 3])
            }
            _ => {
                self.placed = None;
                (items.vox.iter().flat_map(|&i| c.pos[8 * i..8 * i + 8].iter().flat_map(|p| p.iter().copied())).collect(), origin)
            }
        };
        let v = match crate::phys::render_api::decal_quads(&p8, &items.nl, &items.al, &items.uv, c.size, base, sun(), ambient()) {
            Ok(v) => v,
            Err(e) => {
                log::warn!(target: "render", "記号を作れません: {e}");
                return;
            }
        };
        let nq = items.vox.len();
        if nq != self.n_quads {
            self.n_quads = nq;
            set_mesh(gfx, &mut self.mesh, &v, &quad_tris(nq));
        } else {
            let _ = self.mesh.set(gfx, &v, None);
        }
    }
}
