//! 描画：構築物の見た目（ConstructView）
//!
//! 1 つの構築物の形（テクスチャごとにメッシュを分ける）と、その機器の記号・看板。全部を 1 つの親ノード（root）の下に置く。
//! 剛体・静止中の構築物は、形・記号・看板を構築物の向きで一度だけ作り、毎フレームは親ノードの行列だけを動かす。
//! ブロックごとに動いている構築物は毎フレーム作り直す。

use std::collections::HashMap;
use std::sync::Arc;

use crate::client::gfx::{DisplayView, DynMesh, Gfx};
use crate::core::construct::query::RenderTransform;
use crate::core::construct::{link_key, Construct, DIRS};
use crate::core::shape::ShapeMesh;
use crate::util::{Val, ValExt};

use super::decal::DecalView;
use super::{ambient, cross, def_texture, dot, face_frame, frames8, sauce_texture, set_mesh, shade_rs, sun, Style};

/// この距離（m）より構築物（の箱）に近いと、閉じた空洞の中（内側の面）も描く（A-14）
pub const INNER_NEAR: f64 = 8.0;
/// この距離（m）より近いと、なめらかなメッシュ。遠ざかって SMOOTH_FAR を越えると平らなメッシュに戻す（A-16）
pub const SMOOTH_NEAR: f64 = 24.0;
pub const SMOOTH_FAR: f64 = 32.0;

/// テクスチャのまとまり 1 つ
struct Group {
    mesh: DynMesh,
    verts: Vec<i64>,
    tris: Vec<u32>,
    cols: Vec<f64>,
    uv: Vec<f32>,
    owner: Vec<i64>,
    new: bool,
    alpha: f64,
    inner: bool,
    shown: bool,
    fade: f64,
}

/// 剛体のときの、構築物の向きでの形（形が変わるまで使い回す）
struct Baked {
    epoch: (&'static str, u64, u64),
    local: Vec<[f64; 3]>,
    nl: Vec<[f64; 3]>,
    r: Option<[[f64; 3]; 3]>,
    firing: Option<Vec<i64>>,
}

/// 平らにした形（mesh_pack に渡す）
struct Blob {
    m: Arc<ShapeMesh>,
    vidx: Vec<i64>,
    w: Vec<f64>,
    faces: Vec<i64>,
}

pub struct ConstructView {
    pub cid: String,
    pub root: usize,
    parent0: usize,
    parent: usize,
    groups: Vec<Group>,
    blob: Option<Blob>,
    version: Option<((u64, u64), bool)>,
    smooth: bool,
    visible: bool,
    mat_key: Option<[u64; 16]>,
    baked: Option<Baked>,
    pub tf: Option<RenderTransform>,
    displays: HashMap<(usize, usize), (DisplayView, Option<(&'static str, u64, u64)>)>,
    decals: Option<DecalView>,
    lp: Option<((&'static str, u64, u64), Vec<[[f64; 3]; 8]>)>,
    bbox: Option<((u64, u64), [u64; 3], [f64; 3], [f64; 3])>,
    /// 止まっている物の描き直しの目安
    pub static_key: Option<((u64, u64), u64, u64)>,
}

fn small(c: &Construct) -> bool {
    c.n() <= 150 && !c.anchored()
}

fn rgb(v: Option<&Val>, d: [f64; 3]) -> [f64; 3] {
    match v.and_then(|v| v.as_array()) {
        Some(a) if a.len() >= 3 => {
            let f = |i: usize| a[i].as_f64().unwrap_or(0.0);
            [f(0), f(1), f(2)]
        }
        _ => d,
    }
}

impl ConstructView {
    pub fn new(gfx: &mut Gfx, parent: usize, c: &Construct) -> ConstructView {
        let root = gfx.node(parent);
        ConstructView { cid: c.id.clone(), root, parent0: parent, parent, groups: vec![], blob: None, version: None, smooth: false,
                        visible: true, mat_key: None, baked: None, tf: None, displays: HashMap::new(), decals: None, lp: None,
                        bbox: None, static_key: None }
    }

    pub fn set_visible(&mut self, gfx: &mut Gfx, on: bool) {
        if on != self.visible {
            self.visible = on;
            gfx.show(self.root, on);
        }
    }

    fn cur_ver(&self, c: &Construct) -> ((u64, u64), bool) {
        (c.draw_ver(), self.smooth)
    }

    fn remove_groups(&mut self, gfx: &mut Gfx) {
        for g in self.groups.drain(..) {
            g.mesh.remove(gfx);
        }
    }

    /// 形のメッシュを作り直す（テクスチャごとに分ける）
    fn rebuild_blob(&mut self, gfx: &mut Gfx, c: &mut Construct, style: Style) {
        self.remove_groups(gfx);
        // なめらかか平らか（A-16）。なめらかなメッシュがまだできていなければ平らで
        if self.smooth && !c.mesh_ready(true) && !small(c) && !c.request_mesh(true) {
            self.smooth = false;
        }
        let m = c.mesh_for(self.smooth);
        self.version = Some(self.cur_ver(c));
        if m.faces.is_empty() {
            self.blob = None;
            return;
        }
        let reg = c.reg.clone();
        let n_vox = c.n();
        let mut col_v: Vec<[f64; 3]> = Vec::with_capacity(n_vox);
        let mut tex_v: Vec<(String, f64)> = Vec::with_capacity(n_vox);
        let dev_tex = crate::util::paths::textures().join("px_device.png").to_string_lossy().into_owned();
        for i in 0..n_vox {
            match &c.devs[i] {
                Some(d) => {
                    let dd = reg.device(&d.def);
                    // 機器も塗れる（X-80：機器の素材の欄に色が付く）
                    col_v.push(crate::core::paint::color(&c.mats[i]).unwrap_or_else(|| rgb(dd.and_then(|x| x.get("color")), [1.0, 0.0, 1.0])));
                    let t = dd.map(|x| x.s("texture", "")).unwrap_or("");
                    tex_v.push((if t.is_empty() { dev_tex.clone() } else { t.to_string() }, 1.0));
                }
                None => {
                    let mt = reg.material_val(&c.mats[i]);
                    col_v.push(reg.material_color(&c.mats[i]));
                    // 半透明の素材（ガラス：opacity）は別のメッシュにして、透かして描く
                    tex_v.push((mt.s("texture", "").to_string(), mt.f("opacity", 1.0)));
                }
            }
        }
        let rest = &m.rest;
        let nf = m.faces.len();
        let faces_flat: Vec<i64> = m.faces.iter().flat_map(|f| f.iter().copied()).collect();
        let rest_flat: Vec<f64> = rest.iter().flat_map(|p| p.iter().copied()).collect();
        let rn = crate::phys::kern_api::vertex_normals(&rest_flat, &faces_flat).unwrap_or_else(|_| vec![[0.0, 1.0, 0.0]; rest.len()]);
        // テクスチャ座標：三角形ごとに、静止時の面の向きにいちばん近い軸の面へ投影する
        let mut fax = vec![0i64; nf];
        for (f, tri) in m.faces.iter().enumerate() {
            let (a, b, cc) = (rest[tri[0] as usize], rest[tri[1] as usize], rest[tri[2] as usize]);
            let n = cross([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]]);
            let ab = [n[0].abs(), n[1].abs(), n[2].abs()];
            let mut k = 0;
            for j in 1..3 {
                if ab[j] > ab[k] {
                    k = j;
                }
            }
            fax[f] = k as i64;
        }
        let ao: Vec<f64> = if style.ao {
            let own: Vec<i64> = m.owner.iter().map(|&o| o as i64).collect();
            let gid: Vec<i64> = if c.rotors.is_empty() { vec![] } else { c.art_groups().iter().map(|&g| g as i64).collect() };
            let use_g = gid.iter().any(|&g| g > 0);
            let gref = if use_g { Some((gid.as_slice(), own.as_slice())) } else { None };
            crate::phys::geom_api::block_ao(&c.cells, rest, &rn, 0.42, gref).unwrap_or_else(|_| vec![1.0; rest.len()])
        } else {
            vec![1.0; rest.len()]
        };
        // テクスチャごとに三角形を分ける（最初に出てきた順）
        let mut order: Vec<(String, u64, bool)> = vec![];
        let mut lists: Vec<Vec<usize>> = vec![];
        let mut index: HashMap<(String, u64, bool), usize> = HashMap::new();
        for f in 0..nf {
            let o = m.owner[m.faces[f][0] as usize];
            let key = (tex_v[o].0.clone(), tex_v[o].1.to_bits(), m.inner.get(f).copied().unwrap_or(false));
            match index.get(&key) {
                Some(&ix) => lists[ix].push(f),
                None => {
                    index.insert(key.clone(), order.len());
                    order.push(key);
                    lists.push(vec![f]);
                }
            }
        }
        let edges = if style.edges { sauce_texture(gfx, "px_edge.png", true) } else { None };
        for (key, fl) in order.iter().zip(lists.iter()) {
            let (tex, alpha, is_inner) = (&key.0, f64::from_bits(key.1), key.2);
            let mut keys: Vec<i64> = Vec::with_capacity(fl.len() * 3);
            for &f in fl {
                for j in 0..3 {
                    keys.push(m.faces[f][j] * 3 + fax[f]);
                }
            }
            let mut uk = keys.clone();
            uk.sort_unstable();
            uk.dedup();
            let inv: Vec<u32> = keys.iter().map(|k| uk.binary_search(k).unwrap_or(0) as u32).collect();
            let verts: Vec<i64> = uk.iter().map(|k| k.div_euclid(3)).collect();
            let axv: Vec<i64> = uk.iter().map(|k| k.rem_euclid(3)).collect();
            let mesh = gfx.dyn_mesh(self.root);
            if alpha < 0.999 {
                gfx.set_blend(mesh.node, true);
                gfx.set_depth_write(mesh.node, false);
                gfx.set_bin(mesh.node, 4);
            }
            let t = def_texture(gfx, tex, true);
            if t.is_some() {
                gfx.set_texture(mesh.node, 0, t);
            }
            if edges.is_some() {
                gfx.set_texture(mesh.node, 1, edges);
            }
            let mut cols = Vec::with_capacity(verts.len() * 3);
            let mut uv = Vec::with_capacity(verts.len() * 2);
            let mut own = Vec::with_capacity(verts.len());
            for (j, &vv) in verts.iter().enumerate() {
                let vv = vv as usize;
                let o = m.owner[vv];
                let cc = col_v[o];
                for k in 0..3 {
                    cols.push(cc[k] * ao[vv]);
                }
                let r = rest[vv];
                let a = axv[j];
                uv.push((if a == 0 { r[2] } else { r[0] }) as f32);
                uv.push((if a == 1 { r[2] } else { r[1] }) as f32);
                own.push(o as i64);
            }
            self.groups.push(Group { mesh, verts, tris: inv, cols, uv, owner: own, new: true, alpha, inner: is_inner, shown: true, fade: -1.0 });
        }
        let vidx: Vec<i64> = m.vidx.iter().flat_map(|x| x.iter().copied()).collect();
        let w: Vec<f64> = m.w.iter().flat_map(|x| x.iter().copied()).collect();
        self.blob = Some(Blob { m: m.clone(), vidx, w, faces: faces_flat });
    }

    fn set_group(gfx: &mut Gfx, g: &mut Group, v: &[f32]) {
        if g.new {
            set_mesh(gfx, &mut g.mesh, v, &g.tris);
            g.new = false;
        } else if g.mesh.set(gfx, v, None).is_err() {
            set_mesh(gfx, &mut g.mesh, v, &g.tris);
        }
    }

    fn thruster_firing(c: &mut Construct) -> Option<Vec<i64>> {
        let thr = c.dev_ids(Some("thruster"));
        if thr.is_empty() {
            return None;
        }
        Some(thr.iter().map(|&i| {
            let f = c.devs[i].as_ref().map(|d| d.state.f("firing", 0.0)).unwrap_or(0.0);
            (f * 100.0).round() as i64
        }).collect())
    }

    /// 剛体・静止中の構築物：形は作り直さず、位置と向きだけ動かす。陰影は向きが少し変わったときなどだけ付け直す
    fn update_rigid(&mut self, gfx: &mut Gfx, c: &mut Construct, tf: &RenderTransform) {
        let Some(blob) = &self.blob else { return };
        let firing = Self::thruster_firing(c);
        let any_new = self.groups.iter().any(|g| g.new);
        if let Some(b) = &self.baked {
            if b.epoch == tf.tag && b.firing == firing && b.r == Some(tf.r) && !any_new {
                return; // 止まっている物：作り直す物は無い
            }
        }
        if self.baked.as_ref().map(|b| b.epoch != tf.tag).unwrap_or(true) {
            let pos: Vec<f64> = c.pos.iter().flat_map(|p| p.iter().copied()).collect();
            let v = crate::phys::kern_api::skin(&pos, &blob.vidx, &blob.w).unwrap_or_default();
            let r = tf.r;
            // 構築物の向きでの形：(v - x) @ R
            let local: Vec<[f64; 3]> = v.iter().map(|p| {
                let q = [p[0] - tf.x[0], p[1] - tf.x[1], p[2] - tf.x[2]];
                [q[0] * r[0][0] + q[1] * r[1][0] + q[2] * r[2][0], q[0] * r[0][1] + q[1] * r[1][1] + q[2] * r[2][1],
                 q[0] * r[0][2] + q[1] * r[1][2] + q[2] * r[2][2]]
            }).collect();
            let lf: Vec<f64> = local.iter().flat_map(|p| p.iter().copied()).collect();
            let nl = crate::phys::kern_api::vertex_normals(&lf, &blob.faces).unwrap_or_else(|_| vec![[0.0, 1.0, 0.0]; local.len()]);
            self.baked = Some(Baked { epoch: tf.tag, local, nl, r: None, firing: None });
            for g in &mut self.groups {
                g.new = true;
            }
        }
        let b = self.baked.as_mut().unwrap();
        let need_color = match b.r {
            None => true,
            Some(br) => {
                // trace(br^T @ R)
                let mut tr = 0.0;
                for i in 0..3 {
                    tr += dot(br[i], tf.r[i]);
                }
                b.firing != firing || tr < 1.0 + 2.0 * 4.0f64.to_radians().cos()
            }
        };
        if !(need_color || self.groups.iter().any(|g| g.new)) {
            return;
        }
        b.r = Some(tf.r);
        b.firing = firing.clone();
        let mut fl_all: Option<Vec<f64>> = None;
        if let Some(fv) = &firing {
            if fv.iter().any(|&x| x != 0) {
                let mut fa = vec![0.0; c.n()];
                for (k, i) in c.dev_ids(Some("thruster")).into_iter().enumerate() {
                    fa[i] = fv[k] as f64 / 100.0;
                }
                fl_all = Some(fa);
            }
        }
        let rm3 = tf.r;
        let (s_, amb) = (sun(), ambient());
        for g in &mut self.groups {
            let mut out = vec![0f32; g.verts.len() * 12];
            for (j, &vi) in g.verts.iter().enumerate() {
                let vi = vi as usize;
                let n = b.nl[vi];
                let nw = [dot(n, rm3[0]), dot(n, rm3[1]), dot(n, rm3[2])];
                let mut col = shade_rs(s_, amb, nw, [g.cols[3 * j], g.cols[3 * j + 1], g.cols[3 * j + 2]]);
                let mut dark = 1.0; // 昼夜で明るさの変わる割合（炎は夜も光る）
                if let Some(fa) = &fl_all {
                    let fl = fa[g.owner[j] as usize];
                    let fire = [1.0, 0.75, 0.25];
                    dark = 1.0 - fl.clamp(0.0, 1.0);
                    for k in 0..3 {
                        col[k] = col[k] * (1.0 - fl * 0.6) + fire[k] * fl;
                    }
                }
                let r = &mut out[j * 12..j * 12 + 12];
                let p = b.local[vi];
                for k in 0..3 {
                    r[k] = p[k] as f32;
                    r[3 + k] = (n[k] * dark) as f32;
                    r[6 + k] = col[k] as f32;
                }
                r[9] = g.alpha as f32;
                r[10] = g.uv[2 * j];
                r[11] = g.uv[2 * j + 1];
            }
            Self::set_group(gfx, g, &out);
        }
    }

    /// ブロックごとに動いている構築物：毎フレーム頂点を作る
    fn update_blob(&mut self, gfx: &mut Gfx, c: &mut Construct, origin: [f64; 3]) {
        let Some(blob) = &self.blob else { return };
        let firing: Option<Vec<f64>> = {
            let ids = c.dev_ids(None);
            let mut f = vec![0.0; c.n()];
            for i in ids {
                if let Some(d) = &c.devs[i] {
                    f[i] = d.state.f("firing", 0.0);
                }
            }
            Some(f)
        };
        let pos: Vec<f64> = c.pos.iter().flat_map(|p| p.iter().copied()).collect();
        let groups: Vec<crate::phys::render_api::MeshGroup<'_>> = self.groups.iter()
            .map(|g| crate::phys::render_api::MeshGroup { verts: &g.verts, cols: &g.cols, uv: &g.uv, owner: &g.owner }).collect();
        let outs = match crate::phys::render_api::mesh_pack(&pos, &blob.vidx, &blob.w, &blob.faces, origin, &groups, sun(), ambient(),
                                                             firing.as_deref()) {
            Ok(o) => o,
            Err(e) => {
                log::warn!(target: "render", "構築物のメッシュを作れません: {e}");
                return;
            }
        };
        drop(groups);
        for (g, mut v) in self.groups.iter_mut().zip(outs) {
            if g.alpha < 0.999 {
                for r in v.chunks_exact_mut(12) {
                    r[9] = g.alpha as f32;
                }
            }
            Self::set_group(gfx, g, &v);
        }
    }

    fn set_root_mat(&mut self, gfx: &mut Gfx, m: Option<[f64; 16]>) {
        let m = m.unwrap_or([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        let key = m.map(|x| x.to_bits());
        if self.mat_key == Some(key) {
            return;
        }
        self.mat_key = Some(key);
        gfx.set_mat(self.root, &m);
    }

    /// 形・位置を更新する。static_root があれば、そこ（anchor の所）に置く
    pub fn update(&mut self, gfx: &mut Gfx, c: &mut Construct, origin: [f64; 3], style: Style, static_root: Option<(usize, [f64; 3])>) {
        let want_parent = static_root.map(|s| s.0).unwrap_or(self.parent0);
        if self.parent != want_parent {
            gfx.reparent(self.root, want_parent);
            self.parent = want_parent;
            self.mat_key = None;
        }
        let base = static_root.map(|s| s.1).unwrap_or(origin);
        if self.version != Some(self.cur_ver(c)) {
            self.rebuild_blob(gfx, c, style);
            self.baked = None;
        }
        let tf = c.render_transform();
        match &tf {
            Some(t) => {
                // 行ベクトル形式：p' = p R^T + (x - base)
                let mut mm = [0.0f64; 16];
                for i in 0..3 {
                    for j in 0..3 {
                        mm[i * 4 + j] = t.r[j][i];
                    }
                }
                mm[15] = 1.0;
                for j in 0..3 {
                    mm[12 + j] = t.x[j] - base[j];
                }
                self.set_root_mat(gfx, Some(mm));
            }
            None => self.set_root_mat(gfx, None),
        }
        self.tf = tf.clone();
        self.inner_and_glass(gfx, c, origin);
        if self.blob.is_some() {
            match tf {
                Some(t) => self.update_rigid(gfx, c, &t),
                None => {
                    self.baked = None;
                    self.update_blob(gfx, c, origin);
                }
            }
        }
    }

    /// 距離でなめらか・平らを切り替える（A-16）。変えたら true
    pub fn lod(&mut self, gfx: &mut Gfx, c: &mut Construct, origin: [f64; 3]) -> bool {
        if c.n() == 0 {
            return false;
        }
        let d = self.box_dist(c, origin);
        let cur = self.smooth;
        let want = if cur { d < SMOOTH_FAR } else { d < SMOOTH_NEAR };
        let mut changed = false;
        if want != cur {
            let ok = !want || small(c) || c.request_mesh(true);
            if ok {
                self.smooth = want;
                changed = true;
            }
        }
        self.inner_and_glass(gfx, c, origin);
        changed
    }

    fn inner_and_glass(&mut self, gfx: &mut Gfx, c: &Construct, origin: [f64; 3]) {
        if !self.groups.iter().any(|g| g.inner || g.alpha < 0.999) {
            return;
        }
        let dist = self.box_dist(c, origin);
        let show_inner = dist < INNER_NEAR;
        // ガラス：外から見ると、目から INNER_NEAR より遠い所は不透明。中にいるときは透ける
        let fade = if dist <= 0.0 { 0.0 } else { INNER_NEAR };
        for g in &mut self.groups {
            if g.inner && g.shown != show_inner {
                gfx.show(g.mesh.node, show_inner);
                g.shown = show_inner;
            }
            if g.alpha < 0.999 && g.fade != fade {
                gfx.set_fade(g.mesh.node, fade as f32);
                g.fade = fade;
            }
        }
    }

    fn box_dist(&mut self, c: &Construct, o: [f64; 3]) -> f64 {
        let Some(first) = c.pos.first() else { return f64::INFINITY };
        let key = (c.draw_ver(), first.map(|x| x.to_bits()));
        let (lo, hi) = match &self.bbox {
            Some((v, f, lo, hi)) if (*v, *f) == key => (*lo, *hi),
            _ => {
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for p in &c.pos {
                    for a in 0..3 {
                        lo[a] = lo[a].min(p[a]);
                        hi[a] = hi[a].max(p[a]);
                    }
                }
                self.bbox = Some((key.0, key.1, lo, hi));
                (lo, hi)
            }
        };
        let mut d2 = 0.0;
        for a in 0..3 {
            let e = (lo[a] - o[a]).max(0.0).max(o[a] - hi[a]);
            d2 += e * e;
        }
        d2.sqrt()
    }

    /// 剛体・静止中のとき、構築物の向きでのボクセルの 8 頂点
    pub fn local_pos(&mut self, c: &Construct) -> Option<&Vec<[[f64; 3]; 8]>> {
        let tf = self.tf.as_ref()?;
        if self.lp.as_ref().map(|l| l.0 != tf.tag).unwrap_or(true) {
            let r = tf.r;
            let l: Vec<[[f64; 3]; 8]> = c.pos.chunks_exact(8).map(|ch| {
                let mut o = [[0.0; 3]; 8];
                for k in 0..8 {
                    let q = [ch[k][0] - tf.x[0], ch[k][1] - tf.x[1], ch[k][2] - tf.x[2]];
                    o[k] = [q[0] * r[0][0] + q[1] * r[1][0] + q[2] * r[2][0], q[0] * r[0][1] + q[1] * r[1][1] + q[2] * r[2][1],
                            q[0] * r[0][2] + q[1] * r[1][2] + q[2] * r[2][2]];
                }
                o
            }).collect();
            self.lp = Some((tf.tag, l));
        }
        self.lp.as_ref().map(|l| &l.1)
    }

    /// 機器の記号
    pub fn update_decals(&mut self, gfx: &mut Gfx, c: &mut Construct, origin: [f64; 3], max_dist: f64) {
        if self.decals.is_none() {
            self.decals = Some(DecalView::new(gfx, self.root));
        }
        let tag = self.tf.as_ref().map(|t| t.tag);
        let local = if tag.is_some() { self.local_pos(c).cloned() } else { None };
        if let Some(d) = &mut self.decals {
            d.update(gfx, c, origin, max_dist, tag, local.as_deref());
        }
    }

    /// 看板（コンピューターの表示）
    pub fn update_displays(&mut self, gfx: &mut Gfx, c: &mut Construct, origin: [f64; 3], far: f64) {
        let lim2 = far.min(400.0).powi(2);
        let mut want: Vec<((usize, usize), Val)> = vec![];
        for i in c.dev_ids(None) {
            let Some(d) = &c.devs[i] else { continue };
            let Some(disp) = d.state.get("display") else { continue };
            if !disp.get("text").map(crate::util::val::truthy).unwrap_or(false) {
                continue;
            }
            let p0 = c.pos[8 * i];
            let q = [p0[0] - origin[0], p0[1] - origin[1], p0[2] - origin[2]];
            if dot(q, q) > lim2 {
                continue;
            }
            for f in display_faces(c, i, disp) {
                want.push(((i, f), disp.clone()));
            }
        }
        let keys: Vec<(usize, usize)> = self.displays.keys().copied().collect();
        for k in keys {
            if !want.iter().any(|w| w.0 == k) {
                if let Some((v, _)) = self.displays.remove(&k) {
                    v.remove(gfx);
                }
            }
        }
        if want.is_empty() {
            return;
        }
        let key = self.tf.as_ref().map(|t| t.tag);
        let size = c.size;
        let local = if key.is_some() { self.local_pos(c).cloned() } else { None };
        for ((i, f), disp) in want {
            let root = self.root;
            let e = self.displays.entry((i, f)).or_insert_with(|| (DisplayView::new(gfx, root), None));
            e.0.set(gfx, &disp, size);
            match &local {
                Some(l) => {
                    if e.1.is_some() && e.1 == key {
                        continue;
                    }
                    let p8 = l[i];
                    let (ctr, right, up, fwd) = face_frame(&p8, frames8(&p8), f, size);
                    e.0.place(gfx, ctr, right, up, fwd);
                    e.1 = key;
                }
                None => {
                    let mut p8 = [[0.0; 3]; 8];
                    p8.copy_from_slice(&c.pos[8 * i..8 * i + 8]);
                    let (ctr, right, up, fwd) = face_frame(&p8, frames8(&p8), f, size);
                    e.0.place(gfx, [ctr[0] - origin[0], ctr[1] - origin[1], ctr[2] - origin[2]], right, up, fwd);
                    e.1 = None;
                }
            }
        }
    }

    pub fn remove(&mut self, gfx: &mut Gfx) {
        self.remove_groups(gfx);
        for (_, (v, _)) in self.displays.drain() {
            v.remove(gfx);
        }
        gfx.remove(self.root);
    }
}

/// 看板を表示する面（ほかのボクセルで塞がれた面は除く）
pub fn display_faces(c: &Construct, i: usize, disp: &Val) -> Vec<usize> {
    let faces: Vec<usize> = match disp.get("face") {
        Some(Val::String(s)) if s == "all" => (0..6).collect(),
        Some(v) => vec![crate::util::val::as_f64(v).unwrap_or(2.0) as usize % 6],
        None => vec![2],
    };
    let cell = c.cells[i];
    faces.into_iter().filter(|&d| {
        let t = DIRS[d];
        let nb = [cell[0] + t[0], cell[1] + t[1], cell[2] + t[2]];
        !c.links.contains(&link_key(cell, nb))
    }).collect()
}
