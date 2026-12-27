//! 大都市圏：遠くの建物（まだブロックで置いていない物）を窓の模様の箱で、線路を細い帯で描く。
//!
//! ブロックで置いた建物は描かない（置いた物の組が変わったら作り直す）。メッシュは惑星ローカルで作り、毎フレームは位置だけ変える。

use std::collections::{HashMap, HashSet};

use serde_json::json;

use crate::client::addon::{ClientAddon, ClientCx, Nearby, PlayCtx};
use crate::client::gfx::{DynMesh, Gfx, ROOT};
use crate::client::play::render::{shade_rs, sun, AMBIENT};
use crate::client::panels::w::{rgb, ub, GREY};
use crate::client::ui::{Act, Builder, Cx, Overlay, Screen};
use crate::core::hooks::Hit;
use crate::land::city::citylife;
use crate::land::city::ui::{frame, result_text, tx};
use crate::land::region::streets;
use crate::util::rng::Rng;
use crate::util::v3::{self, V3};

use super::build;
use super::system::MegaSystem;
use super::forms;
use super::np;
use super::transit;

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

/// 夜の窓明かり（X-99）：window_pixels を縦横 8 枚並べた大きさで、窓の 45% ほどが明るい。ほかは黒。
/// 端の窓は点けない（窓の無い壁・屋根は絵の端の点を使うので）
pub fn light_pixels() -> (u32, u32, Vec<u8>) {
    const S: usize = 256;
    let mut rng = Rng::new(11);
    let mut img = [0u8, 0, 0, 255].repeat(S * S);
    let cols = [[255.0, 214.0, 140.0], [255.0, 226.0, 170.0], [255.0, 196.0, 110.0], [205.0, 228.0, 255.0], [235.0, 238.0, 245.0]];
    for gy in 0..16 {
        for gx in 0..16 {
            let on = rng.random() < 0.45;
            let c = cols[rng.integers(0, cols.len() as i64) as usize];
            let k = rng.uniform(0.55, 1.0);
            if !on || (gx == 0 && gy == 0) {
                continue;
            }
            for y in gy * 16 + 4..gy * 16 + 13 {
                for x in gx * 16 + 3..gx * 16 + 13 {
                    let o = (y * S + x) * 4;
                    for q in 0..3 {
                        img[o + q] = (c[q] * k) as u8;
                    }
                }
            }
        }
    }
    (S as u32, S as u32, img)
}

/// 箱 1 つ（中心 c・軸 x y z・半分の大きさ e）の面を頂点（12 個ずつ）・三角形に足す。下の面は作らない。
/// win：窓の模様を付けるなら、その絵のずらし（整数。昼の見た目は変わらず、夜に点く窓が変わる）
#[allow(clippy::too_many_arguments)]
fn push_box(vs: &mut Vec<f32>, ts: &mut Vec<u32>, c: V3, x: V3, y: V3, z: V3, e: V3, col: V3, win: Option<(f64, f64)>) {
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
            let (u, v) = match win.filter(|_| side) {
                Some((ou, ov)) => (ou + ww * uvq[q].0, ov + hh * uvq[q].1),
                None => (0.02, 0.02),
            };
            vs.extend([p[q][0] as f32, p[q][1] as f32, p[q][2] as f32, n[0] as f32, n[1] as f32, n[2] as f32,
                       (k[0] * f) as f32, (k[1] * f) as f32, (k[2] * f) as f32, 1.0, u as f32, v as f32]);
        }
        ts.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// 船・長距離列車の売店の画面（X-69）
pub struct KioskPanel {
    cid: String,
    status: String,
}

impl Screen<PlayCtx> for KioskPanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        let w = &app.world;
        let name = w.constructs.get(&self.cid).map_or(String::new(), |c| c.name.clone());
        frame(b, &format!("売店  {name}"), "旅の途中で使う物をそろえています。町の店より少し高めです。", &self.status);
        let white = rgb(1.0, 1.0, 1.0);
        let mut y = 0.28;
        for (s, x) in [("品物", -0.7), ("手持ち", -0.42), ("値段（1単位）", -0.27)] {
            tx(b, s, x, y, 0.7, GREY);
        }
        for (res, price) in MegaSystem::kiosk_prices() {
            y -= 0.062;
            tx(b, &w.registry.res_name(res), -0.7, y, 0.7, white);
            tx(b, &format!("{:.0}", w.player().inventory.get(res).copied().unwrap_or(0.0)), -0.42, y, 0.7, white);
            tx(b, &format!("{price:.2}"), -0.27, y, 0.7, rgb(1.0, 0.75, 0.6));
            for (k, amt) in [1.0, 10.0, 100.0].into_iter().enumerate() {
                ub(b, &format!("買う {amt:.0}"), 0.25 + k as f64 * 0.115, y, 0.1, 0.04, rgb(0.22, 0.32, 0.45), 0.65, Act::on(move |p: &mut KioskPanel, cx: &mut Cx<'_, PlayCtx>| {
                    let m = result_text(cx.app.world.call_addon("megalopolis", "kiosk.buy", &[json!(p.cid), json!(res), json!(amt)]));
                    cx.app.world.message(&m);
                    p.status = m;
                    cx.rebuild();
                }));
            }
        }
        tx(b, &format!("所持金  {:.1} クレジット", citylife::credits(w)), -0.7, y - 0.07, 0.85, rgb(1.0, 0.85, 0.3));
        ub(b, "閉じる", 0.62, -0.39, 0.16, 0.04, rgb(0.3, 0.3, 0.33), 0.65, Act::on(|_: &mut KioskPanel, cx: &mut Cx<'_, PlayCtx>| cx.close()));
    }
}

/// 見ているブロックが船・長距離列車の売店なら、その乗り物の ID
fn kiosk_hit<'a>(w: &crate::core::world::World, h: &'a Hit) -> Option<&'a str> {
    let cid = h.construct.as_deref().filter(|_| h.kind == "voxel")?;
    (MegaSystem::kiosk_in(w, cid) == Some(h.index)).then_some(cid)
}

pub struct MegaClient {
    root: Option<usize>,
    meshes: HashMap<String, DynMesh>,
    version: Option<u64>,
    track_mesh: Option<DynMesh>,
    tex: Option<usize>,
    lights: Option<usize>,
    sheds: Option<DynMesh>,
}

impl MegaClient {
    pub fn new(cx: &mut ClientCx<'_>) -> MegaClient {
        let (w, h, px) = window_pixels();
        let tex = cx.gfx.tex_rgba(w, h, &px, false);
        let (w, h, px) = light_pixels();
        let lights = cx.gfx.tex_rgba(w, h, &px, false);
        MegaClient { root: None, meshes: HashMap::new(), version: None, track_mesh: None, tex, lights, sheds: None }
    }

    fn build(&mut self, gfx: &mut Gfx, p: &MegaSystem, pc: V3) {
        let Some(plan) = p.plan() else { return };
        let root = self.root.unwrap();
        let made: HashSet<&String> = p.made.keys().chain(p.kept.iter()).collect();
        for s in &plan.sites {
            let bs: Vec<&super::plan::Building> = plan.buildings.iter().filter(|b| b.site == s.id && !made.contains(&b.id) && !p.gone.contains(&b.id)).collect();
            let (tex, lights) = (self.tex, self.lights);
            let m = self.meshes.entry(s.id.clone()).or_insert_with(|| {
                let m = gfx.dyn_mesh(root);
                gfx.set_two_sided(m.node, true);
                gfx.set_texture(m.node, 0, tex);
                gfx.set_texture(m.node, 1, lights);
                let _ = gfx.view.mesh_night(m.mesh);
                m
            });
            if bs.is_empty() {
                let _ = m.set(gfx, &[], None);
                continue;
            }
            let (mut vs, mut ts) = (vec![], vec![]);
            for b in bs {
                let up = b.dir;
                let zr = s.front(b.yaw);
                let z = v3::unit(v3::sub(zr, v3::scl(up, v3::dot(zr, up))));
                let x = v3::cross(up, z);
                let q = streets::HOUSE_S;
                for h in &b.houses {
                    let at = |y: f64| v3::add(v3::scl(up, b.g + y * q), v3::add(v3::scl(x, (h.x as f64 + h.nx as f64 / 2.0) * q), v3::scl(z, (h.z as f64 + h.nz as f64 / 2.0) * q)));
                    let (ex, ez) = (h.nx as f64 * q / 2.0, h.nz as f64 * q / 2.0);
                    let wall = if h.old { [0.52, 0.42, 0.32] } else { [0.80, 0.78, 0.72] };
                    let (y0, y1) = ((h.low - 1) as f64, (h.y + h.ny) as f64);
                    push_box(&mut vs, &mut ts, at((y0 + y1) / 2.0), x, up, z, [ex, (y1 - y0) * q / 2.0, ez], wall, None);
                    push_box(&mut vs, &mut ts, at(y1 + 0.5), x, up, z, [ex, q / 2.0, ez], [0.22, 0.23, 0.27], None);
                }
                if !b.houses.is_empty() {
                    continue;
                }
                let c = v3::scl(up, b.g + b.h / 2.0);
                let hash = b.id.bytes().fold(7u64, |a, x| a.wrapping_mul(31).wrapping_add(x as u64));
                let shift = ((hash % 8) as f64, (hash / 8 % 8) as f64);
                push_box(&mut vs, &mut ts, c, x, up, z, [b.w / 2.0, b.h / 2.0, b.d / 2.0], forms::color(b.style, b.era), forms::windowed(b.style).then_some(shift));
            }
            let _ = m.set(gfx, &vs, Some(&ts));
        }
        if self.track_mesh.is_none() {
            self.build_tracks(gfx, p);
        }
        self.build_sheds(gfx, p, pc);
    }

    /// 遠くの車両基地の車庫（X-100。ブロックで置いた区切りは除く）
    fn build_sheds(&mut self, gfx: &mut Gfx, p: &MegaSystem, pc: V3) {
        let (mut vs, mut ts) = (vec![], vec![]);
        for (c, x, y, z, e, col) in p.far_sheds(pc) {
            push_box(&mut vs, &mut ts, c, x, y, z, e, col, None);
        }
        let root = self.root.unwrap();
        let m = self.sheds.get_or_insert_with(|| {
            let m = gfx.dyn_mesh(root);
            gfx.set_two_sided(m.node, true);
            m
        });
        let _ = m.set(gfx, &vs, Some(&ts));
    }

    fn build_tracks(&mut self, gfx: &mut Gfx, p: &MegaSystem) {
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
        // 車両基地の待避線（X-100）
        for y in &plan.yards {
            let q = y.path(&plan.lines[y.line]);
            let t = np::units(&np::gradient3(&q.p));
            let base = (vs.len() / 12) as u32;
            for i in 0..q.p.len() {
                let (u, rt) = (q.u[i], v3::unit(v3::cross(q.u[i], t[i])));
                let c = v3::madd(q.p[i], u, -0.62);
                for q in [v3::madd(c, rt, -2.5), v3::madd(c, rt, 2.5)] {
                    vs.extend([q[0] as f32, q[1] as f32, q[2] as f32, u[0] as f32, u[1] as f32, u[2] as f32, 0.33, 0.31, 0.3, 1.0, 0.02, 0.02]);
                }
            }
            for i in 0..q.p.len() as u32 - 1 {
                let k = base + 2 * i;
                ts.extend([k, k + 1, k + 3, k, k + 3, k + 2]);
            }
        }
        // 街道の橋（近くではブロックの橋が上に重なる）
        for rd in &plan.roads {
            for b in &rd.bridges {
                let t = v3::unit(v3::sub(b.p[b.p.len() - 1], b.p[0]));
                let base = (vs.len() / 12) as u32;
                for p in &b.p {
                    let u = v3::unit(*p);
                    let rt = v3::unit(v3::cross(u, t));
                    let c = v3::madd(*p, u, -0.3);
                    for q in [v3::madd(c, rt, -rd.half), v3::madd(c, rt, rd.half)] {
                        vs.extend([q[0] as f32, q[1] as f32, q[2] as f32, u[0] as f32, u[1] as f32, u[2] as f32, 0.45, 0.43, 0.4, 1.0, 0.02, 0.02]);
                    }
                }
                for i in 0..b.p.len() as u32 - 1 {
                    let k = base + 2 * i;
                    ts.extend([k, k + 1, k + 3, k, k + 3, k + 2]);
                }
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

    // ------------------------------------------------------------------ 売店（X-69）
    fn interact(&mut self, cx: &mut ClientCx<'_>, h: &Hit) -> bool {
        let Some(cid) = kiosk_hit(&cx.play.world, h).map(String::from) else { return false };
        if cx.play.world.creative() {
            cx.message("売店で買い物ができるのはサバイバルだけです");
        } else {
            cx.open(Box::new(KioskPanel { cid, status: String::new() }));
        }
        true
    }

    fn nearby(&mut self, cx: &ClientCx<'_>, pos: V3, radius: f64) -> Vec<Nearby> {
        let w = &cx.play.world;
        w.constructs.iter().filter_map(|(cid, c)| {
            let i = MegaSystem::kiosk_in(w, cid)?;
            let p = c.voxel_center(i);
            let d = v3::dist(p, pos);
            let hit = Hit { kind: "voxel".into(), t: d, point: p, construct: Some(cid.clone()), index: i, face: 2, ..Default::default() };
            (d <= radius + 0.6).then(|| Nearby { label: format!("買い物する（{}）", build::KIOSK), hit, kind: "e".into(), dist: d, icon: "interact".into() })
        }).collect()
    }

    fn update(&mut self, cx: &mut ClientCx<'_>, _dt: f64, _far: f64) {
        let origin = cx.origin;
        let gfx = &mut *cx.gfx;
        let w = &cx.play.world;
        let Some(p) = w.mega() else { return };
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
            self.build(gfx, &p, w.planets[pi].center);
        }
    }

    fn destroy(&mut self, gfx: &mut Gfx, _hud: &mut Overlay) {
        if let Some(r) = self.root.take() {
            gfx.remove(r);
        }
        self.meshes.clear();
        self.track_mesh = None;
        self.sheds = None;
    }
}
