//! 描画の下まわり：[`crate::view::View`] の上の、安全で短く書ける道具。
//!
//! - [`Gfx`]：View を持ち（`Deref` で View のメソッドもそのまま呼べる）、ノードの木と「受け継ぐ見え方」
//!   （半透明・奥行き・両面・描く順・テクスチャ…）を覚える。親に見え方を決めると、子のメッシュにも効く。
//! - [`DynMesh`]：ノード 1 つとメッシュ 1 つ（頂点を入れ替えて使う）。
//! - [`Text`]：文字（と下地の四角）。画面の上（overlay）にも、場面の中（看板など）にも置ける。
//! - [`DisplayView`]：コンピューターの表示（看板）。
//! - 形の道具：[`quad_verts`]・[`box_verts`]・[`wire_box`]・[`set_box`]。
//! - テクスチャ：[`Gfx::tex`]（パスで覚える）・[`Gfx::tex_rgba`]。フォント：[`Gfx::font`]・[`find_font`]。
//!
//! 色はどれも `[f32; 4]`（0〜1、RGBA）。座標の行列は View と同じ行ベクトル形式（平行移動は 12〜14 番目）。

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

use crate::util::{Val, ValExt};
use crate::view::{View, ViewResult};

/// 色（0〜1 の RGBA）
pub type Rgba = [f32; 4];

/// 日本語の出るフォントの候補（設定の graphics.font が無いとき、上から探す）
pub const FONT_CANDIDATES: [&str; 8] = [
    "C:/Windows/Fonts/meiryo.ttc", "C:/Windows/Fonts/YuGothM.ttc", "C:/Windows/Fonts/BIZ-UDGothicR.ttc",
    "C:/Windows/Fonts/msgothic.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
];

/// 使うフォントのパス：設定の graphics.font（あれば）、無ければ候補の中で最初にある物
pub fn find_font(cfg: &Val) -> Option<String> {
    let want = cfg.get("graphics").map(|g| g.s("font", "")).unwrap_or("");
    if !want.is_empty() && std::path::Path::new(want).exists() {
        return Some(want.to_string());
    }
    FONT_CANDIDATES.iter().find(|p| std::path::Path::new(p).exists()).map(|p| p.to_string())
}

/// 受け継ぐ見え方（None は親のまま）
#[derive(Clone, Copy, Default, Debug)]
pub struct Props {
    pub blend: Option<bool>,
    pub depth_write: Option<bool>,
    pub two_sided: Option<bool>,
    pub depth_offset: Option<i32>,
    pub bin: Option<i32>,
    pub add: Option<bool>,
    pub fade: Option<f32>,
}

impl Props {
    fn over(&self, o: &Props) -> Props {
        Props {
            blend: o.blend.or(self.blend),
            depth_write: o.depth_write.or(self.depth_write),
            two_sided: o.two_sided.or(self.two_sided),
            depth_offset: o.depth_offset.or(self.depth_offset),
            bin: o.bin.or(self.bin),
            add: o.add.or(self.add),
            fade: o.fade.or(self.fade),
        }
    }
}

#[derive(Default)]
struct NodeInfo {
    parent: Option<usize>,
    children: Vec<usize>,
    /// このノードのメッシュ（見え方を受け継ぐ物だけ。文字などは自分で決めるので入れない）
    meshes: Vec<usize>,
    props: Props,
    /// テクスチャ（0：本来・1：2 枚目）。None は親のまま
    tex: [Option<usize>; 2],
}

/// 画面（View）と、ノードの木の覚え。ゲームで 1 つ。
pub struct Gfx {
    pub view: View,
    nodes: HashMap<usize, NodeInfo>,
    tex_cache: HashMap<(String, bool), Option<usize>>,
    font_ok: Option<bool>,
    font_path: Option<String>,
}

impl Deref for Gfx {
    type Target = View;
    fn deref(&self) -> &View {
        &self.view
    }
}
impl DerefMut for Gfx {
    fn deref_mut(&mut self) -> &mut View {
        &mut self.view
    }
}

/// 根のノード
pub const ROOT: usize = View::ROOT;

impl Gfx {
    /// 窓を開く
    pub fn new(width: u32, height: u32, title: &str, vsync: bool, visible: bool) -> ViewResult<Self> {
        Ok(Self::from_view(View::new(width, height, title, vsync, visible)?))
    }

    /// 開いてある View を使う
    pub fn from_view(view: View) -> Self {
        Gfx { view, nodes: HashMap::new(), tex_cache: HashMap::new(), font_ok: None, font_path: None }
    }

    // ---- ノード ----
    /// 新しいノード（親 parent。根は [`ROOT`]）。戻り値はノードの番号
    pub fn node(&mut self, parent: usize) -> usize {
        let (p, id) = match self.view.node_new(parent) {
            Ok(id) => (parent, id),
            Err(_) => {
                log::warn!(target: "gfx", "親のノード {parent} がありません。根に付けます");
                (ROOT, self.view.node_new(ROOT).unwrap_or(ROOT))
            }
        };
        if id == ROOT {
            return ROOT;
        }
        // 前に同じ番号のノードがあれば（消して番号が使い回された）、その覚えを捨てる
        self.forget(id);
        let tracked_parent = if self.nodes.contains_key(&p) { Some(p) } else { None };
        self.nodes.insert(id, NodeInfo { parent: tracked_parent, ..Default::default() });
        if let Some(pi) = tracked_parent.and_then(|p| self.nodes.get_mut(&p)) {
            pi.children.push(id);
        }
        id
    }

    fn forget(&mut self, n: usize) {
        if let Some(info) = self.nodes.remove(&n) {
            if let Some(p) = info.parent.and_then(|p| self.nodes.get_mut(&p)) {
                p.children.retain(|&c| c != n);
            }
            for c in info.children {
                self.forget_sub(c);
            }
        }
    }
    fn forget_sub(&mut self, n: usize) {
        if let Some(info) = self.nodes.remove(&n) {
            for c in info.children {
                self.forget_sub(c);
            }
        }
    }

    /// ノードとその子・メッシュを消す
    pub fn remove(&mut self, n: usize) {
        if n == ROOT {
            return;
        }
        self.forget(n);
        self.view.node_remove(n);
    }

    /// 親を替える
    pub fn reparent(&mut self, n: usize, p: usize) {
        if self.view.node_parent(n, p).is_err() {
            return;
        }
        let old = self.nodes.get(&n).and_then(|i| i.parent);
        if let Some(o) = old.and_then(|o| self.nodes.get_mut(&o)) {
            o.children.retain(|&c| c != n);
        }
        let tp = if self.nodes.contains_key(&p) { Some(p) } else { None };
        if let Some(i) = self.nodes.get_mut(&n) {
            i.parent = tp;
        }
        if let Some(pi) = tp.and_then(|p| self.nodes.get_mut(&p)) {
            pi.children.push(n);
        }
        self.apply(n);
    }

    /// 行列（行ベクトル形式の 4x4、行の順）
    pub fn set_mat(&mut self, n: usize, m: &[f64; 16]) {
        let _ = self.view.node_mat(n, m);
    }
    /// 平行移動だけ
    pub fn set_pos(&mut self, n: usize, p: [f64; 3]) {
        let _ = self.view.node_pos(n, p[0], p[1], p[2]);
    }
    /// 見せる・隠す
    pub fn show(&mut self, n: usize, on: bool) {
        let _ = self.view.node_show(n, on);
    }
    /// 色を掛ける
    pub fn tint(&mut self, n: usize, c: Rgba) {
        let _ = self.view.node_tint(n, c[0], c[1], c[2], c[3]);
    }

    // ---- 見え方（子にも効く） ----
    fn set_props(&mut self, n: usize, f: impl FnOnce(&mut Props)) {
        if let Some(i) = self.nodes.get_mut(&n) {
            f(&mut i.props);
            self.apply(n);
        }
    }
    /// 半透明にするか
    pub fn set_blend(&mut self, n: usize, on: bool) {
        self.set_props(n, |p| p.blend = Some(on));
    }
    /// 奥行きを書くか
    pub fn set_depth_write(&mut self, n: usize, on: bool) {
        self.set_props(n, |p| p.depth_write = Some(on));
    }
    /// 両面を描くか
    pub fn set_two_sided(&mut self, n: usize, on: bool) {
        self.set_props(n, |p| p.two_sided = Some(on));
    }
    /// 手前に寄せる量（0〜8）
    pub fn set_depth_offset(&mut self, n: usize, k: i32) {
        self.set_props(n, |p| p.depth_offset = Some(k));
    }
    /// 描く順（大きいほど後）
    pub fn set_bin(&mut self, n: usize, bin: i32) {
        self.set_props(n, |p| p.bin = Some(bin));
    }
    /// 足し算で重ねる（光る物）
    pub fn set_add(&mut self, n: usize, on: bool) {
        self.set_props(n, |p| p.add = Some(on));
    }
    /// 遠くを不透明に（ガラス）：この距離（m）より遠い所は不透明。0 で切る
    pub fn set_fade(&mut self, n: usize, dist: f32) {
        self.set_props(n, |p| p.fade = Some(dist));
    }
    /// テクスチャ（slot 0：本来・1：掛け合わせる 2 枚目（輪郭の線など））。None は親のまま
    pub fn set_texture(&mut self, n: usize, slot: usize, tex: Option<usize>) {
        if let Some(i) = self.nodes.get_mut(&n) {
            if slot < 2 {
                i.tex[slot] = tex;
            }
            self.apply(n);
        }
    }
    /// テクスチャを外す（親のまま）
    pub fn clear_texture(&mut self, n: usize) {
        if let Some(i) = self.nodes.get_mut(&n) {
            i.tex = [None, None];
            self.apply(n);
        }
    }

    fn effective(&self, n: usize) -> (Props, [Option<usize>; 2]) {
        let mut chain = vec![];
        let mut k = Some(n);
        while let Some(q) = k {
            match self.nodes.get(&q) {
                Some(i) => {
                    chain.push(q);
                    k = i.parent;
                }
                None => break,
            }
        }
        let mut p = Props::default();
        let mut t = [None, None];
        for q in chain.iter().rev() {
            let i = &self.nodes[q];
            p = p.over(&i.props);
            for s in 0..2 {
                if i.tex[s].is_some() {
                    t[s] = i.tex[s];
                }
            }
        }
        (p, t)
    }

    /// ノード n と子孫のメッシュに、受け継いだ見え方を入れ直す
    pub fn apply(&mut self, n: usize) {
        let Some(info) = self.nodes.get(&n) else { return };
        let meshes = info.meshes.clone();
        let children = info.children.clone();
        if !meshes.is_empty() {
            let (p, t) = self.effective(n);
            for m in meshes {
                let v = &mut self.view;
                let _ = v.mesh_props(m, p.blend.unwrap_or(false), p.depth_write.unwrap_or(true), p.two_sided.unwrap_or(true),
                                     p.depth_offset.unwrap_or(0), p.bin.unwrap_or(0));
                let _ = v.mesh_add(m, p.add.unwrap_or(false));
                let _ = v.mesh_fade(m, p.fade.unwrap_or(0.0));
                let _ = v.mesh_tex(m, 0, t[0]);
                let _ = v.mesh_tex(m, 1, t[1]);
            }
        }
        for c in children {
            self.apply(c);
        }
    }

    // ---- メッシュ ----
    /// ノード node に、見え方を受け継ぐメッシュを足す（空）。戻り値はメッシュの番号
    pub fn mesh_on(&mut self, node: usize) -> usize {
        let m = match self.view.mesh_new(node) {
            Ok(m) => m,
            Err(_) => return usize::MAX,
        };
        if let Some(i) = self.nodes.get_mut(&node) {
            i.meshes.push(m);
        }
        self.apply_one(node, m);
        m
    }
    fn apply_one(&mut self, node: usize, m: usize) {
        if !self.nodes.contains_key(&node) {
            return;
        }
        let (p, t) = self.effective(node);
        let v = &mut self.view;
        let _ = v.mesh_props(m, p.blend.unwrap_or(false), p.depth_write.unwrap_or(true), p.two_sided.unwrap_or(true),
                             p.depth_offset.unwrap_or(0), p.bin.unwrap_or(0));
        let _ = v.mesh_add(m, p.add.unwrap_or(false));
        let _ = v.mesh_fade(m, p.fade.unwrap_or(0.0));
        let _ = v.mesh_tex(m, 0, t[0]);
        let _ = v.mesh_tex(m, 1, t[1]);
    }

    /// 見え方を自分で決めるメッシュ（文字・画面の上の部品など）。親の見え方を変えても変わらない
    pub fn raw_mesh(&mut self, node: usize) -> usize {
        self.view.mesh_new(node).unwrap_or(usize::MAX)
    }

    /// 子のノードとメッシュを作る（[`DynMesh`]）
    pub fn dyn_mesh(&mut self, parent: usize) -> DynMesh {
        let node = self.node(parent);
        let mesh = self.mesh_on(node);
        DynMesh { node, mesh, n_rows: 0 }
    }

    // ---- テクスチャ ----
    /// 画像ファイルのテクスチャ（同じパス・同じ nearest なら作り直さない）。読めなければ None
    pub fn tex(&mut self, path: &str, nearest: bool) -> Option<usize> {
        if path.is_empty() {
            return None;
        }
        let key = (path.to_string(), nearest);
        if let Some(t) = self.tex_cache.get(&key) {
            return *t;
        }
        let t = self.view.tex_load(path, nearest);
        if t.is_none() {
            log::warn!(target: "gfx", "テクスチャを読めません: {path}");
        }
        self.tex_cache.insert(key, t);
        t
    }

    /// RGBA の画素（上の行から、w×h×4 バイト）のテクスチャ
    pub fn tex_rgba(&mut self, w: u32, h: u32, rgba: &[u8], nearest: bool) -> Option<usize> {
        self.view.tex_rgba(w, h, rgba, nearest).ok()
    }

    /// RGBA のテクスチャの画素を入れ替える（同じ大きさ。ムービーの 1 コマなど）
    pub fn tex_update(&mut self, id: usize, w: u32, h: u32, rgba: &[u8]) -> bool {
        self.view.tex_update(id, w, h, rgba).is_ok()
    }

    // ---- フォント ----
    /// フォントを読む（1 回だけ。2 回目からは前の結果）。path が無い・読めなければ、いつもの候補から探す
    pub fn font(&mut self, path: Option<&str>) -> bool {
        if let Some(ok) = self.font_ok {
            return ok;
        }
        let mut cands: Vec<String> = vec![];
        if let Some(p) = path.filter(|p| !p.is_empty()) {
            cands.push(p.to_string());
        }
        cands.extend(FONT_CANDIDATES.iter().map(|s| s.to_string()));
        for f in cands {
            if std::path::Path::new(&f).exists() && self.view.font_load(&f, 0, 40.0).is_ok() {
                log::info!(target: "gfx", "フォント: {f}");
                self.font_ok = Some(true);
                self.font_path = Some(f);
                return true;
            }
        }
        log::warn!(target: "gfx", "日本語のフォントが見つかりません（文字は出ません）");
        self.font_ok = Some(false);
        false
    }

    /// 読んだフォントのパス（アイコンの文字などに使う）
    pub fn font_path(&self) -> Option<&str> {
        self.font_path.as_deref()
    }

    /// フォントがあるか（まだ読んでいなければ、いつもの候補から読む）
    pub fn font_ready(&mut self) -> bool {
        self.font(None)
    }
}

// ---------------------------------------------------------------- メッシュ

/// ノード 1 つとメッシュ 1 つ。頂点（12 個ずつ）と三角形を入れ替えて使う
#[derive(Clone, Copy, Debug)]
pub struct DynMesh {
    pub node: usize,
    pub mesh: usize,
    n_rows: usize,
}

impl DynMesh {
    /// 頂点（12 個ずつ）と三角形（None なら前と同じ。頂点の数が変わるときは要る）
    pub fn set(&mut self, gfx: &mut Gfx, verts: &[f32], tris: Option<&[u32]>) -> ViewResult<()> {
        let n = verts.len() / crate::view::VERT_STRIDE;
        if n == 0 {
            self.n_rows = 0;
            return gfx.view.mesh_set(self.mesh, &[], Some(&[]));
        }
        if tris.is_none() && n != self.n_rows {
            return Err("頂点の数が変わるときは三角形も渡します".into());
        }
        gfx.view.mesh_set(self.mesh, verts, tris)?;
        self.n_rows = n;
        Ok(())
    }
    /// ノードごと消す
    pub fn remove(&self, gfx: &mut Gfx) {
        gfx.remove(self.node);
    }
}

/// 四角 1 つの頂点（4 個）。uv=false なら UV は 0（色だけ）
pub fn quad_verts(x0: f64, y0: f64, x1: f64, y1: f64, c: Rgba, z: f64, uv: bool) -> Vec<f32> {
    let mut v = vec![0f32; 48];
    let pts = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for k in 0..4 {
        let r = &mut v[12 * k..12 * k + 12];
        r[0] = pts[k][0] as f32;
        r[1] = pts[k][1] as f32;
        r[2] = z as f32;
        r[6..10].copy_from_slice(&c);
        if uv {
            r[10] = uvs[k][0];
            r[11] = uvs[k][1];
        }
    }
    v
}

/// 四角の三角形
pub const QUAD_TRIS: [u32; 6] = [0, 1, 2, 0, 2, 3];

/// メッシュに色の四角を 1 つ（文字の下地など）。不透明でなければ半透明にする
pub fn quad(gfx: &mut Gfx, mesh: usize, x0: f64, y0: f64, x1: f64, y1: f64, c: Rgba, z: f64) {
    let _ = gfx.view.mesh_set(mesh, &quad_verts(x0, y0, x1, y1, c, z, false), Some(&QUAD_TRIS));
    let _ = gfx.view.mesh_props(mesh, c[3] < 0.999, true, true, 0, 0);
}

pub const BOX_FACES: [[usize; 4]; 6] = [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]];
pub const BOX_N: [[f64; 3]; 6] = [[1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.], [0., 0., 1.], [0., 0., -1.]];

/// 箱（lo〜hi の立方体）の頂点（24 個）と三角形。陰影は面ごとに少し変える（法線の長さ 3：昼夜の明るさだけを掛ける印）
pub fn box_verts(c: Rgba, lo: f64, hi: f64) -> (Vec<f32>, Vec<u32>) {
    let mut v = vec![0f32; 24 * 12];
    let shade = [0.85, 0.7, 1.0, 0.55, 0.9, 0.75];
    for f in 0..6 {
        for (j, &k) in BOX_FACES[f].iter().enumerate() {
            let r = &mut v[(f * 4 + j) * 12..(f * 4 + j) * 12 + 12];
            for a in 0..3 {
                let bit = ((k >> a) & 1) as f64 * 2.0 - 1.0;
                r[a] = ((bit * 0.5 + 0.5) * (hi - lo) + lo) as f32;
                r[3 + a] = BOX_N[f][a] as f32 * 3.0;
                r[6 + a] = c[a] * shade[f] as f32;
            }
            r[9] = c[3];
        }
    }
    let mut t = vec![];
    for q in 0..6u32 {
        t.extend([q * 4, q * 4 + 1, q * 4 + 2]);
    }
    for q in 0..6u32 {
        t.extend([q * 4, q * 4 + 2, q * 4 + 3]);
    }
    (v, t)
}

/// 枠だけの箱（12 本の細い棒。単位の箱 -0.5〜0.5 を、ノードの行列で置く）。戻り値はノード
pub fn wire_box(gfx: &mut Gfx, parent: usize, c: Rgba, thick: f64) -> usize {
    let node = gfx.node(parent);
    let (bv, bt) = box_verts(c, -0.5, 0.5);
    let (mut vv, mut tt) = (vec![], vec![]);
    let h = 0.5;
    let mut nbox = 0u32;
    for ax in 0..3 {
        for s1 in [-h, h] {
            for s2 in [-h, h] {
                let mut cc = [0.0; 3];
                cc[(ax + 1) % 3] = s1;
                cc[(ax + 2) % 3] = s2;
                let mut e = [thick; 3];
                e[ax] = 1.0 + thick;
                let mut v = bv.clone();
                for r in v.chunks_exact_mut(12) {
                    for a in 0..3 {
                        r[a] = (r[a] as f64 * e[a] + cc[a]) as f32;
                        r[3 + a] = 0.0; // 目印の線：夜も同じ明るさ
                    }
                }
                tt.extend(bt.iter().map(|x| x + nbox * 24));
                vv.extend(v);
                nbox += 1;
            }
        }
    }
    let mut m = gfx.dyn_mesh(node);
    let _ = m.set(gfx, &vv, Some(&tt));
    gfx.set_depth_offset(m.node, 1);
    if c[3] < 0.999 {
        gfx.set_blend(m.node, true);
    }
    node
}

/// ノードを（中心, 軸（行が x・y・z）, 大きさ）に置く
pub fn set_box(gfx: &mut Gfx, node: usize, center: [f64; 3], axes: [[f64; 3]; 3], scale: [f64; 3]) {
    let (a, s, c) = (axes, scale, center);
    let m = [a[0][0] * s[0], a[0][1] * s[0], a[0][2] * s[0], 0.0, a[1][0] * s[1], a[1][1] * s[1], a[1][2] * s[1], 0.0,
             a[2][0] * s[2], a[2][1] * s[2], a[2][2] * s[2], 0.0, c[0], c[1], c[2], 1.0];
    gfx.set_mat(node, &m);
}

/// 行列：大きさ k・平行移動 (x, y, z)
pub fn mat_scale_pos(k: f64, x: f64, y: f64, z: f64) -> [f64; 16] {
    [k, 0.0, 0.0, 0.0, 0.0, k, 0.0, 0.0, 0.0, 0.0, k, 0.0, x, y, z, 1.0]
}

// ---------------------------------------------------------------- 文字

/// 文字（と下地）。overlay なら画面の上（縦の高さ 1、真ん中が原点、y 上）、そうでなければ親ノードの座標で。
/// 文字の座標は 1 行目の上が y=0（下へ負）、x は左端が 0。
pub struct Text {
    pub node: usize,
    bg: Option<usize>,
    text: usize,
    overlay: bool,
    bgc: Rgba,
    bin: i32,
    key: Option<(String, u32, [u32; 4], u32, i32)>,
    size: (f64, f64),
}

impl Text {
    /// 文字を作る（中身は set で）。bg：下地の色（None なら下地なし）。bin：描く順（文字は bin+1、下地は bin）
    pub fn new(gfx: &mut Gfx, parent: usize, overlay: bool, bg: Option<Rgba>, bin: i32) -> Text {
        let node = gfx.node(parent);
        let bgm = bg.map(|_| gfx.raw_mesh(node));
        let tm = gfx.raw_mesh(node);
        for m in bgm.iter().chain(std::iter::once(&tm)) {
            let _ = gfx.view.mesh_overlay(*m, overlay);
        }
        Text { node, bg: bgm, text: tm, overlay, bgc: bg.unwrap_or([0.0; 4]), bin, key: None, size: (0.0, 0.0) }
    }

    /// 文字を変える（前と同じなら何もしない）。size：1 行の高さ。align：0 左・1 中央・2 右。
    /// max_width > 0 なら折り返す。pad：下地の余白。戻り値 (幅, 高さ)
    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self, gfx: &mut Gfx, text: &str, size: f64, color: Rgba, max_width: f64, align: i32, pad: f64) -> (f64, f64) {
        let key = (text.to_string(), (size as f32).to_bits(), color.map(|c| c.to_bits()), (max_width as f32).to_bits(), align);
        if self.key.as_ref() == Some(&key) {
            return self.size;
        }
        self.key = Some(key);
        if !gfx.font_ready() || text.is_empty() {
            let _ = gfx.view.mesh_set(self.text, &[], Some(&[]));
            if let Some(b) = self.bg {
                let _ = gfx.view.mesh_set(b, &[], Some(&[]));
            }
            self.size = (0.0, 0.0);
            return self.size;
        }
        let (w, h) = match gfx.view.text_mesh(self.text, text, size as f32, color, max_width as f32, align, 1.25) {
            Ok((w, h)) => (w as f64, h as f64),
            Err(_) => (0.0, 0.0),
        };
        let _ = gfx.view.mesh_props(self.text, true, false, true, if self.overlay { 0 } else { 2 }, self.bin + 1);
        if let Some(b) = self.bg {
            let _ = gfx.view.mesh_set(b, &quad_verts(-pad, pad, w + pad, -h - pad, self.bgc, 0.0, false), Some(&QUAD_TRIS));
            let _ = gfx.view.mesh_props(b, self.bgc[3] < 0.999, !self.overlay, true, 0, self.bin);
        }
        self.size = (w, h);
        self.size
    }

    /// 今の大きさ (幅, 高さ)
    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    /// 描く順を変える（文字は bin+1、下地は bin）
    pub fn set_bin(&mut self, gfx: &mut Gfx, bin: i32) {
        self.bin = bin;
        let _ = gfx.view.mesh_props(self.text, true, false, true, if self.overlay { 0 } else { 2 }, bin + 1);
        if let Some(b) = self.bg {
            let _ = gfx.view.mesh_props(b, self.bgc[3] < 0.999, !self.overlay, true, 0, bin);
        }
    }

    /// 下地の色を変える（作るときに下地を付けた物だけ。次の set から効く）
    pub fn set_bg(&mut self, c: Rgba) {
        self.bgc = c;
        self.key = None;
    }

    /// 1 行目の左上を (x, y) に置く
    pub fn place(&self, gfx: &mut Gfx, x: f64, y: f64) {
        gfx.set_pos(self.node, [x, y, 0.0]);
    }
    pub fn show(&self, gfx: &mut Gfx, on: bool) {
        gfx.show(self.node, on);
    }
    pub fn remove(&self, gfx: &mut Gfx) {
        gfx.remove(self.node);
    }
}

/// コンピューターの表示（看板）。表は -Z の向き
pub struct DisplayView {
    pub root: usize,
    inner: usize,
    bg: DynMesh,
    txt: Text,
    key: Option<String>,
}

impl DisplayView {
    pub fn new(gfx: &mut Gfx, parent: usize) -> DisplayView {
        let root = gfx.node(parent);
        let inner = gfx.node(root);
        let bg = gfx.dyn_mesh(root);
        let txt = Text::new(gfx, inner, false, None, 0);
        DisplayView { root, inner, bg, txt, key: None }
    }

    /// 表示の中身（{"text", "width", "color", "background"}）と、ボクセルの大きさ
    pub fn set(&mut self, gfx: &mut Gfx, disp: &Val, voxel_size: f64) {
        let key = format!("{}|{}|{}|{}|{voxel_size}", disp.get("text").map(|t| t.to_string()).unwrap_or_default(),
                          disp.get("width").map(|t| t.to_string()).unwrap_or_default(),
                          disp.get("color").map(|t| t.to_string()).unwrap_or_default(),
                          disp.get("background").map(|t| t.to_string()).unwrap_or_default());
        if self.key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.key = Some(key);
        let rgba = |v: Option<&Val>, d: Rgba| -> Rgba {
            match v.and_then(|v| v.as_array()) {
                Some(a) if a.len() >= 3 => {
                    let f = |i: usize| a.get(i).and_then(crate::util::val::as_f64).unwrap_or(1.0) as f32;
                    [f(0), f(1), f(2), if a.len() > 3 { f(3) } else { 1.0 }]
                }
                _ => d,
            }
        };
        let col = rgba(disp.get("color"), [1.0, 1.0, 1.0, 1.0]);
        let bgc = rgba(disp.get("background"), [0.04, 0.05, 0.08, 0.92]);
        let text = match disp.get("text") {
            Some(Val::String(s)) => s.clone(),
            Some(Val::Null) | None => String::new(),
            Some(v) => v.to_string(),
        };
        let (tw, th) = self.txt.set(gfx, &text, 1.0, [col[0], col[1], col[2], 1.0], 0.0, 0, 0.008);
        let (tw, th) = (tw.max(1e-6), th.max(1e-6));
        let width = disp.get("width").and_then(crate::util::val::as_f64).filter(|w| *w != 0.0);
        let w_target = width.unwrap_or(voxel_size * 0.96);
        let mut k = w_target * 0.9 / tw;
        let mut h = th * k / 0.88;
        if width.is_none() {
            if h > voxel_size * 0.96 {
                k *= voxel_size * 0.96 / h;
                h = voxel_size * 0.96;
            }
            h = h.max(voxel_size * 0.96);
        }
        // 文字：左揃え・全体は中央（文字の座標は 1 行目の上が 0、下へ負）
        gfx.set_mat(self.inner, &mat_scale_pos(k, -tw * k / 2.0, th * k / 2.0, -0.004));
        quad(gfx, self.bg.mesh, -w_target / 2.0, -h / 2.0, w_target / 2.0, h / 2.0, [bgc[0], bgc[1], bgc[2], 1.0], 0.0);
    }

    /// 置く：真ん中・右・上・前（表の向き）
    pub fn place(&self, gfx: &mut Gfx, c: [f64; 3], r: [f64; 3], u: [f64; 3], f: [f64; 3]) {
        gfx.set_mat(self.root, &[r[0], r[1], r[2], 0.0, u[0], u[1], u[2], 0.0, f[0], f[1], f[2], 0.0, c[0], c[1], c[2], 1.0]);
    }

    pub fn remove(&self, gfx: &mut Gfx) {
        gfx.remove(self.root);
    }
}
