//! 街パックの描画：街の建物（CityView）と NPC（NpcView）。

use crate::client::gfx::{DynMesh, Gfx};
use crate::client::play::render::{shade_rs, sun, AMBIENT};
use crate::mods::scene_view::quad_tris;
use crate::util::rng::Rng;
use crate::util::v3::{self, M3, V3};

use super::citylife;
use super::types::{City, Part};

/// ビルの壁の窓の模様（暗い壁にところどころ明かりの付いた窓）。4m × 4m で 1 枚。(幅, 高さ, RGBA)
pub fn window_pixels() -> (u32, u32, Vec<u8>) {
    let mut rng = Rng::new(7);
    const S: usize = 64;
    let mut img = vec![[0.13f64, 0.14, 0.18]; S * S];
    let cols = [[1.0, 0.85, 0.5], [0.5, 0.95, 1.0], [1.0, 0.45, 0.9], [0.9, 0.9, 0.95]];
    for gy in 0..4 {
        for gx in 0..4 {
            let c = if rng.random() < 0.45 {
                let k = rng.integers(0, cols.len() as i64) as usize;
                let s = rng.uniform(0.6, 1.0);
                v3::scl(cols[k], s)
            } else {
                [0.05, 0.06, 0.09]
            };
            let (x0, y0) = (gx * 16 + 3, gy * 16 + 5);
            for y in y0..y0 + 8 {
                for x in x0..x0 + 10 {
                    img[y * S + x] = c;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(S * S * 4);
    for p in img {
        for k in 0..3 {
            out.push((p[k] * 255.0).clamp(0.0, 255.0) as u8);
        }
        out.push(255);
    }
    (S as u32, S as u32, out)
}

/// 窓の模様の画像の、壁の色の所（窓のない所）
const WALL_UV: [f32; 2] = [0.23, 0.023];
/// (軸, 符号)
const FACES: [(usize, f64); 6] = [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)];

/// 箱 → 各面の 4 頂点・法線・面の幅と高さ（側面は「横・縦」）。a は行が軸
pub fn box_quads(c: V3, a: &M3, e: V3) -> ([[V3; 4]; 6], [V3; 6], [[f64; 2]; 6]) {
    let mut v = [[[0.0; 3]; 4]; 6];
    let mut nn = [[0.0; 3]; 6];
    let mut wh = [[0.0; 2]; 6];
    for (f, &(ax, sg)) in FACES.iter().enumerate() {
        let (mut a1, mut a2) = ((ax + 1) % 3, (ax + 2) % 3);
        if ax != 1 {
            a1 = if ax == 0 { 2 } else { 0 };
            a2 = 1;
        }
        let n = v3::scl(a[ax], sg);
        let u = v3::scl(a[a1], e[a1]);
        let w = v3::scl(a[a2], e[a2]);
        let cc = v3::madd(c, n, e[ax]);
        let q = [v3::sub(v3::sub(cc, u), w), v3::sub(v3::add(cc, u), w), v3::add(v3::add(cc, u), w), v3::add(v3::sub(cc, u), w)];
        // 外から見て同じ回り順にそろえる（片面描画で表側だけが描かれるように）
        let cr = v3::cross(v3::sub(q[1], q[0]), v3::sub(q[2], q[0]));
        let flip = v3::dot(cr, n) >= 0.0;
        v[f] = if flip { [q[3], q[2], q[1], q[0]] } else { q };
        nn[f] = n;
        wh[f] = [2.0 * e[a1], 2.0 * e[a2]];
    }
    (v, nn, wh)
}

/// 段の縁取りの幅（m）と、段とみなす箱の広さの上限（半分の幅の積）
const TRIM: f64 = 0.07;
const STEP_AREA: f64 = 6.8;

/// 歩いて上る段か（X-73）：畑・道の薄い板と、街の区画の大きな台は除く
fn is_step(p: &Part) -> bool {
    p.collide && p.e[1] >= 0.1 && match p.kind.as_str() {
        "stair" => true,
        "ground" => p.e[0] * p.e[2] <= STEP_AREA,
        _ => false,
    }
}

/// 縁取りの色：明るい段には暗い線、暗い段には明るい線
fn trim_color(c: V3) -> V3 {
    if c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11 > 0.3 { v3::scl(c, 0.42) } else { v3::add(v3::scl(c, 1.2), [0.32; 3]) }
}

/// 段の上の面・横の面の縁の帯：(4 頂点, 法線)。もとの面より 4 mm 浮かせる。q, n は box_quads の結果
fn trim_quads(p: &Part, q: &[[V3; 4]; 6], n: &[V3; 6]) -> Vec<([V3; 4], V3)> {
    const OUT: f64 = 0.004;
    let mut out = vec![];
    let up = n[2];
    let c = v3::scl(v3::add(q[2][0], q[2][2]), 0.5); // 上の面の真ん中
    let (ex, ez) = (p.e[0], p.e[2]);
    let mut quad = |v: [V3; 4], nn: V3| {
        let w = v3::cross(v3::sub(v[1], v[0]), v3::sub(v[2], v[0]));
        out.push((if v3::dot(w, nn) >= 0.0 { [v[3], v[2], v[1], v[0]] } else { v }, nn));
    };
    for (d, along, e, l) in [(0, 2, ex, ez), (2, 0, ez, ex)] {
        let t = TRIM.min(e * 0.4);
        for s in [-1.0, 1.0] {
            let nn = v3::scl(p.a[d], s);
            let a = p.a[along];
            let top = |x: f64, y: f64| v3::madd(v3::madd(v3::madd(c, nn, x), a, y), up, OUT);
            quad([top(e - t, -l), top(e + OUT, -l), top(e + OUT, l), top(e - t, l)], up);
            let side = |y: f64, z: f64| v3::madd(v3::madd(v3::madd(c, nn, e + OUT), a, y), up, z);
            let h = TRIM.min(p.e[1]);
            quad([side(-l, -h), side(-l, OUT), side(l, OUT), side(l, -h)], nn);
        }
    }
    out
}

/// 描く物 1 まとまり（メッシュ 1 つ分）。頂点は街ローカル
struct Item {
    mesh: DynMesh,
    v: Vec<V3>,
    n: Vec<V3>,
    col: Vec<V3>,
    uv: Vec<[f32; 2]>,
    lit: bool,
    tris: Vec<u32>,
    fresh: bool,
}

fn item(mesh: DynMesh, v: Vec<V3>, n: Vec<V3>, col: Vec<V3>, uv: Vec<[f32; 2]>, lit: bool) -> Item {
    let nq = v.len() / 4;
    Item { mesh, v, n, col, uv, lit, tris: quad_tris(nq), fresh: true }
}

fn new_mesh(gfx: &mut Gfx, parent: usize) -> DynMesh {
    let m = gfx.dyn_mesh(parent);
    gfx.set_two_sided(m.node, false); // 箱の裏側（内側）は描かない
    m
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level {
    Simple,
    Detail,
}

/// 街 1 つの描画。2 段階の細かさ（LOD）で描く。
/// - 簡略（遠く）：建物の本体だけを 1 つの箱で。窓の模様・ネオン・看板・連絡通路なし。色に建物のネオン色を少し混ぜる。
/// - 詳細（近く：city_detail_distance 以内）：窓の模様つきのビル＋ネオン・看板・アンテナ・連絡通路。
///   どちらもメッシュは街のローカル座標で作って使い回し、毎フレームは位置と向き（行列）だけを変える。
pub struct CityView {
    pub id: String,
    parent: usize,
    simple: Option<DynMesh>,
    /// 詳細：本体（窓の模様）・模様なし・ネオン
    detail: Option<[DynMesh; 3]>,
    items_s: Vec<Item>,
    items_d: Vec<Item>,
    version: Option<u64>,
    stale: [bool; 2],
    shade_r: Option<M3>,
    pub level: Option<Level>,
    win_tex: Option<usize>,
}

impl CityView {
    pub fn new(parent: usize, city: &City, win_tex: Option<usize>) -> CityView {
        CityView { id: city.id.clone(), parent, simple: None, detail: None, items_s: vec![], items_d: vec![], version: None, stale: [true, true],
                   shade_r: None, level: None, win_tex }
    }

    fn build_simple(&mut self, gfx: &mut Gfx, c: &mut City) {
        let g = c.geom();
        if self.simple.is_none() {
            self.simple = Some(new_mesh(gfx, self.parent));
        }
        let Some(mesh) = self.simple else { return };
        self.items_s.clear();
        let parts: Vec<usize> = (0..c.parts.len()).filter(|&k| g.live[k] && matches!(c.parts[k].kind.as_str(), "body" | "ground" | "wall")).collect();
        if parts.is_empty() {
            if let Some(m) = self.simple.as_mut() {
                let _ = m.set(gfx, &[], None);
            }
            return;
        }
        // 建物ごとのネオン色（ネオンの部品から）を本体に少し混ぜて、遠くからでも街らしく見せる
        let mut neon_of: std::collections::HashMap<i64, V3> = Default::default();
        for p in &c.parts {
            if let Some(nc) = p.neon {
                if p.bld >= 0 {
                    neon_of.entry(p.bld).or_insert(nc);
                }
            }
        }
        let keep = [0usize, 1, 2, 4, 5]; // 下の面は見えないので省く
        let (mut vv, mut nv, mut cv) = (vec![], vec![], vec![]);
        for &k in &parts {
            let p = &c.parts[k];
            let (q, n, _) = box_quads(g.c[k], &p.a, g.e[k]);
            let body = p.color;
            let mut tint = neon_of.get(&p.bld).copied().unwrap_or([0.3, 0.3, 0.4]);
            let mut col_b = v3::add(v3::scl(body, 2.2), v3::scl(tint, 0.18));
            if g.st[k] == 1 {
                col_b = [0.3, 0.22, 0.2];
            }
            if matches!(p.kind.as_str(), "ground" | "wall") {
                col_b = v3::scl(body, 1.3);
                tint = v3::scl(body, 1.4);
            }
            for &f in &keep {
                // 屋上はネオン色を強めに（上から見たときの目印）
                let col = if f == 2 { v3::add(v3::scl(col_b, 0.4), v3::scl(tint, 0.6)) } else { col_b };
                for qv in q[f] {
                    vv.push(qv);
                    nv.push(n[f]);
                    cv.push(col);
                }
            }
        }
        let uv = vec![[0.0f32; 2]; vv.len()];
        self.items_s.push(item(mesh, vv, nv, cv, uv, true));
    }

    fn build_detail(&mut self, gfx: &mut Gfx, c: &mut City) {
        if self.detail.is_none() {
            let body = new_mesh(gfx, self.parent);
            gfx.set_texture(body.node, 0, self.win_tex);
            self.detail = Some([body, new_mesh(gfx, self.parent), new_mesh(gfx, self.parent)]);
        }
        let Some(ms) = self.detail else { return };
        let g = c.geom();
        self.items_d.clear();
        let parts: Vec<usize> = (0..c.parts.len()).filter(|&k| g.live[k]).collect();
        // 0 本体（窓の模様）・1 模様なし（舗装・階段・家具・内装のある建物の壁）・2 ネオン
        let group = |k: usize| match c.parts[k].kind.as_str() {
            "body" | "walk" => 0,
            "ground" | "stair" | "furn" | "wall" => 1,
            _ => 2,
        };
        let body_max = parts.iter().filter(|&&k| group(k) == 0).flat_map(|&k| c.parts[k].color).fold(1e-6f64, f64::max);
        for gi in 0..3 {
            let idx: Vec<usize> = parts.iter().cloned().filter(|&k| group(k) == gi).collect();
            if idx.is_empty() {
                let mut m = ms[gi];
                let _ = m.set(gfx, &[], None);
                continue;
            }
            let (mut vv, mut nv, mut cv, mut uv) = (vec![], vec![], vec![], vec![]);
            for &k in &idx {
                let p = &c.parts[k];
                let (q, n, wh) = box_quads(g.c[k], &p.a, g.e[k]);
                let dmg = g.st[k] == 1;
                let col = if gi == 0 {
                    if dmg {
                        [0.45, 0.32, 0.3]
                    } else {
                        p.color.map(|x| (x / body_max).clamp(0.4, 1.0) * 0.55 + 0.45)
                    }
                } else {
                    p.color
                };
                for f in 0..6 {
                    for (j, qv) in q[f].iter().enumerate() {
                        vv.push(*qv);
                        nv.push(n[f]);
                        cv.push(col);
                        if gi == 0 {
                            // 屋根・床と、壊れた建物は窓なし（壁の色）
                            if f == 2 || f == 3 || dmg {
                                uv.push(WALL_UV);
                            } else {
                                let quv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][j];
                                uv.push([(wh[f][0] / 4.0 * quv[0]) as f32, (wh[f][1] / 4.0 * quv[1]) as f32]);
                            }
                        } else {
                            uv.push([0.0, 0.0]);
                        }
                    }
                }
            }
            if gi == 1 {
                for &k in idx.iter().filter(|&&k| is_step(&c.parts[k])) {
                    let p = &c.parts[k];
                    let (q, n, _) = box_quads(g.c[k], &p.a, g.e[k]);
                    let col = trim_color(p.color);
                    for (v, nn) in trim_quads(p, &q, &n) {
                        for x in v {
                            vv.push(x);
                            nv.push(nn);
                            cv.push(col);
                            uv.push([0.0, 0.0]);
                        }
                    }
                }
            }
            self.items_d.push(item(ms[gi], vv, nv, cv, uv, gi != 2));
        }
    }

    fn meshes(&self, lv: Level) -> Vec<DynMesh> {
        match lv {
            Level::Simple => self.simple.into_iter().collect(),
            Level::Detail => self.detail.map(|m| m.to_vec()).unwrap_or_default(),
        }
    }

    /// 毎フレーム。dist は街の縁までの距離
    pub fn update(&mut self, gfx: &mut Gfx, c: &mut City, origin: V3, far: f64, detail_dist: f64, dist: f64) {
        let want = if dist >= far || c.alive() == 0 {
            None
        } else {
            // 行ったり来たりでちらつかないように、詳細表示から戻るときは少し余裕を持たせる
            let lim = detail_dist * if self.level == Some(Level::Detail) { 1.2 } else { 1.0 };
            Some(if dist < lim { Level::Detail } else { Level::Simple })
        };
        if self.version != Some(c.version) {
            // 壊れた・消えた：作ってある方を作り直す（もう片方は使うときに作る）
            self.version = Some(c.version);
            self.stale = [true, true];
            self.shade_r = None;
        }
        if let Some(lv) = want {
            let i = lv as usize;
            if self.stale[i] {
                if lv == Level::Simple {
                    self.build_simple(gfx, c);
                } else {
                    self.build_detail(gfx, c);
                }
                self.stale[i] = false;
            }
        }
        if want != self.level {
            for lv in [Level::Simple, Level::Detail] {
                for m in self.meshes(lv) {
                    gfx.show(m.node, Some(lv) == want);
                }
            }
            self.level = want;
            self.shade_r = None;
        }
        let Some(lv) = want else { return };
        let r = c.r;
        let reshade = self.shade_r.map_or(true, |s| {
            let tr: f64 = (0..3).map(|i| (0..3).map(|j| s[j][i] * r[j][i]).sum::<f64>()).sum();
            tr < 1.0 + 2.0 * 4f64.to_radians().cos()
        });
        let sun = sun();
        let items = if lv == Level::Simple { &mut self.items_s } else { &mut self.items_d };
        for it in items.iter_mut() {
            if !(it.fresh || (reshade && it.lit)) {
                continue;
            }
            let mut v = vec![0f32; it.v.len() * 12];
            for k in 0..it.v.len() {
                let col = if it.lit { shade_rs(sun, AMBIENT, v3::mv(&r, it.n[k]), it.col[k]).map(|x| x * 1.25) } else { it.col[k] };
                let row = &mut v[k * 12..k * 12 + 12];
                for t in 0..3 {
                    row[t] = it.v[k][t] as f32;
                    row[3 + t] = if it.lit { it.n[k][t] as f32 } else { 0.0 }; // ネオン・看板は夜も光る
                    row[6 + t] = col[t].clamp(0.0, 1.0) as f32;
                }
                row[9] = 1.0;
                row[10] = it.uv[k][0];
                row[11] = it.uv[k][1];
            }
            if it.fresh {
                let _ = it.mesh.set(gfx, &v, Some(&it.tris));
                it.fresh = false;
            } else {
                let _ = it.mesh.set(gfx, &v, None);
            }
        }
        if reshade {
            self.shade_r = Some(r);
        }
        let p = v3::sub(c.x, origin);
        let mut m = [0.0; 16];
        for i in 0..3 {
            for j in 0..3 {
                m[i * 4 + j] = r[j][i];
            }
        }
        m[12] = p[0];
        m[13] = p[1];
        m[14] = p[2];
        m[15] = 1.0;
        for dm in self.meshes(lv) {
            gfx.set_mat(dm.node, &m);
        }
    }

    pub fn remove(&mut self, gfx: &mut Gfx) {
        for lv in [Level::Simple, Level::Detail] {
            for m in self.meshes(lv) {
                m.remove(gfx);
            }
        }
        self.simple = None;
        self.detail = None;
    }
}

/// 街の NPC（プレイヤーと同じような簡素な姿：体・頭・光るバイザー）。近くの街だけ毎フレーム作る
pub struct NpcView {
    pub id: String,
    mesh: DynMesh,
    n: usize,
    pub visible: bool,
}

/// (中心の高さ, 半分の大きさ(横,縦,前後), 色の種類)
const NPC_PARTS: [(f64, V3, &str); 4] = [(0.45, [0.16, 0.45, 0.14], "leg"), (1.22, [0.28, 0.36, 0.17], "body"), (1.72, [0.17, 0.17, 0.17], "head"),
    (1.74, [0.14, 0.05, 0.02], "visor")];

impl NpcView {
    pub const MAX_DIST: f64 = 70.0;

    pub fn new(gfx: &mut Gfx, parent: usize, city: &City) -> NpcView {
        let mesh = gfx.dyn_mesh(parent);
        gfx.set_two_sided(mesh.node, false);
        NpcView { id: city.id.clone(), mesh, n: usize::MAX, visible: true }
    }

    pub fn update(&mut self, gfx: &mut Gfx, c: &City, origin: V3, t: f64) {
        let max_dist = Self::MAX_DIST;
        if v3::norm(v3::sub(c.x, origin)) - c.radius > max_dist || c.npcs.is_empty() {
            if self.visible {
                gfx.show(self.mesh.node, false);
                self.visible = false;
            }
            return;
        }
        // カメラから近い住民だけ（街が広くて人が多くても重くならないように。A-24）
        let lo = v3::vm(v3::sub(origin, c.x), &c.r);
        let mut boxes: Vec<(V3, M3, V3, V3)> = vec![];
        for n in &c.npcs {
            if !citylife::npc_alive(c, n) {
                continue;
            }
            let d = v3::sub(n.pos, lo);
            if v3::dot(d, d) >= (max_dist + n.wander).powi(2) {
                continue;
            }
            let (p, f, up) = citylife::npc_pose(c, n, t);
            let side = v3::cross(up, f);
            let a: M3 = [side, up, f];
            for (y, e, kind) in NPC_PARTS {
                let mut ctr = v3::madd(p, up, y);
                match kind {
                    "visor" => ctr = v3::madd(ctr, f, 0.17),
                    "leg" => {
                        for sx in [-0.13, 0.13] {
                            boxes.push((v3::sub(v3::madd(ctr, side, sx), origin), a, [0.1, 0.45, 0.12], v3::scl(n.color, 0.7)));
                        }
                        continue;
                    }
                    _ => {}
                }
                let col = if kind == "visor" { n.visor } else { v3::scl(n.color, if kind == "head" { 1.25 } else { 1.0 }) };
                boxes.push((v3::sub(ctr, origin), a, e, col));
            }
        }
        if boxes.is_empty() {
            let _ = self.mesh.set(gfx, &[], None);
            self.n = 0;
            return;
        }
        let sun = sun();
        let mut v = vec![0f32; boxes.len() * 24 * 12];
        for (bi, (ctr, a, e, col)) in boxes.iter().enumerate() {
            let (q, nn, _) = box_quads(*ctr, a, *e);
            for f in 0..6 {
                let cc = shade_rs(sun, AMBIENT, nn[f], *col).map(|x| x * 1.2);
                for j in 0..4 {
                    let row = &mut v[((bi * 6 + f) * 4 + j) * 12..((bi * 6 + f) * 4 + j) * 12 + 12];
                    for t in 0..3 {
                        row[t] = q[f][j][t] as f32;
                        row[3 + t] = nn[f][t] as f32;
                        row[6 + t] = cc[t].clamp(0.0, 1.0) as f32;
                    }
                    row[9] = 1.0;
                }
            }
        }
        let nb = boxes.len();
        if nb != self.n {
            let _ = self.mesh.set(gfx, &v, Some(&quad_tris(nb * 6)));
            self.n = nb;
        } else {
            let _ = self.mesh.set(gfx, &v, None);
        }
        gfx.set_pos(self.mesh.node, [0.0; 3]);
        if !self.visible {
            gfx.show(self.mesh.node, true);
            self.visible = true;
        }
    }

    pub fn remove(&mut self, gfx: &mut Gfx) {
        self.mesh.remove(gfx);
    }
}
