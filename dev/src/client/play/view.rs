//! 遊ぶ画面の世界の描画（前の viewer/render.rs）：構築物・遠くの構築物の箱・ライト・惑星・細かい地形・空の色。

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::client::gfx::{Gfx, ROOT};
use crate::client::play::render::carve::CarveView;
use crate::client::play::render::construct_view::ConstructView;
use crate::client::play::render::layers::{LightLayer, LodLayer};
use crate::client::play::render::planet_view::{PlanetView, TerrainPatch};
use crate::client::play::render::{ambient, sun, Style};
use crate::core::world::World;
use crate::util::v3::{norm, sub, V3};
use crate::util::{Val, ValExt};
use crate::view::Light;

/// 昼の空の色
pub const SKY_DAY: [f64; 3] = [0.45, 0.65, 0.9];
/// 地平線のかすみの色
pub const HAZE: [f64; 3] = [0.78, 0.85, 0.93];
/// 空気遠近で見える距離の目安（m。海面で 1/e になる距離）
pub const FOG_VIS: f64 = 14000.0;
/// 水の中のかすみの色
const SEA_IN: [f64; 3] = [0.10, 0.27, 0.46];
/// 夜の空・夜のかすみの色
const SKY_NIGHT: [f64; 3] = [0.035, 0.05, 0.11];
const HAZE_NIGHT: [f64; 3] = [0.07, 0.09, 0.16];
/// 夜の地面・建物の明るさ（昼の日なたを 1 とした割合。遊べるように真っ暗にはしない）
const NIGHT: [f64; 3] = [0.28, 0.32, 0.43];
/// 宇宙の色
pub const SKY_SPACE: [f64; 3] = [0.012, 0.016, 0.04];

/// 世界の描画
pub struct WorldView {
    pub root: usize,
    static_root: usize,
    anchor: Option<V3>,
    anchor_ver: u64,
    /// 惑星ごとの見た目（太陽は None：空のシェーダーが描く）
    planets: Vec<Option<PlanetView>>,
    patch: TerrainPatch,
    /// 掘った所・洞窟・くり抜きの詳細な形
    carve: CarveView,
    views: HashMap<String, ConstructView>,
    /// 止まっている物の「前と同じなら描き直さない」目印
    static_key: HashMap<String, (u64, u64, u64, u64)>,
    loaded: HashSet<String>,
    lod: LodLayer,
    lights: LightLayer,
    frame_no: u64,
}

fn gcfg(cfg: &Val) -> &Val {
    cfg.get("graphics").unwrap_or(&Val::Null)
}

/// 今の太陽の光（太陽の無いワールドは None：いつも昼）
fn light(w: &World, origin: V3, npl: Option<usize>, air: f64, day: f64, disc: bool) -> Option<Light> {
    let s = &w.planets[w.sun_index()?];
    let up = npl.map_or([0.0, 1.0, 0.0], |i| w.planets[i].up(origin));
    // 光をさえぎる天体：大きく見える物から 4 つ
    let mut b: Vec<(V3, f64)> = w.planets.iter().filter(|p| !p.star).map(|p| (sub(p.center, origin), p.radius)).collect();
    b.sort_by(|x, y| (norm(x.0) / x.1).total_cmp(&(norm(y.0) / y.1)));
    let mut balls = [([0.0; 3], 0.0); 4];
    for (o, x) in balls.iter_mut().zip(b) {
        *o = x;
    }
    let sun_v = sub(s.center, origin);
    let dir = crate::util::v3::unit(sun_v);
    // 人物の陰影：夜は上から（地平線の下の太陽に下から照らされて見えないように）
    let figure = crate::util::v3::unit(std::array::from_fn(|i| dir[i] * day + up[i] * (1.0 - day + 0.05)));
    // 高い所では地平線が水平より下に見える
    let dip = npl.map_or(0.0, |i| (1.0 - (w.planets[i].radius / norm(sub(origin, w.planets[i].center)).max(1.0)).min(1.0).powi(2)).sqrt());
    Some(Light { sun: sun_v, dip, sun_r: s.radius, baked: sun(), ambient: ambient(), night: NIGHT, disc: if disc { 1.0 } else { 0.0 }, up, air, balls,
                 figure })
}

impl WorldView {
    pub fn new(gfx: &mut Gfx, w: &World, cfg: &Val) -> WorldView {
        let root = gfx.node(ROOT);
        let static_root = gfx.node(root);
        let planets = w.planets.iter().enumerate().map(|(i, p)| (!p.star).then(|| PlanetView::new(gfx, root, p, i))).collect();
        let cells = gcfg(cfg).f("terrain_patch_cells", 48.0).max(8.0) as i64;
        let patch = TerrainPatch::new(gfx, root, cells, 1.0);
        let carve = CarveView::new(gfx, root, 56.0);
        let lod = LodLayer::new(gfx, root);
        let lights = LightLayer::new(gfx, root);
        WorldView { root, static_root, anchor: None, anchor_ver: 0, planets, patch, carve, views: HashMap::new(), static_key: HashMap::new(),
                    loaded: HashSet::new(), lod, lights, frame_no: 0 }
    }

    /// 1 フレーム描く。seat：座っている構築物の id
    pub fn update(&mut self, gfx: &mut Gfx, w: &mut World, cfg: &Val, origin: V3) {
        let g = gcfg(cfg);
        let far = g.f("view_distance", 3000.0);
        let decal_dist = g.f("decal_distance", 30.0);
        let load = g.f("load_distance", 0.0);
        let style = Style { edges: g.b("edges", true), ao: g.b("ao", true) };
        // なくなった構築物の見た目を消す
        let gone: Vec<String> = self.views.keys().filter(|k| !w.constructs.contains_key(*k)).cloned().collect();
        for k in gone {
            if let Some(mut v) = self.views.remove(&k) {
                v.remove(gfx);
            }
            self.static_key.remove(&k);
        }
        self.loaded.retain(|k| w.constructs.contains_key(k));
        // 止まっている物はアンカーに置く（遠くへ行ったら置き直す）
        if self.anchor.map_or(true, |a| norm(sub(origin, a)) > 256.0) {
            self.anchor = Some(origin);
            self.anchor_ver += 1;
        }
        let an = self.anchor.unwrap_or(origin);
        gfx.set_pos(self.static_root, sub(an, origin));
        let (ids, dists): (Vec<String>, Vec<f64>) = {
            let b = w.bounds();
            let ids = b.ids.clone();
            let d = (0..ids.len()).map(|i| norm(sub(b.c[i], origin)) - b.rr[i]).collect();
            (ids, d)
        };
        let seat = w.local_player().seated.as_ref().map(|s| s.0.clone());
        let mut lod_ids: Vec<String> = vec![];
        self.frame_no += 1;
        let t0 = Instant::now();
        for (cid, dist) in ids.iter().zip(dists) {
            let Some(c) = w.constructs.get_mut(cid) else { continue };
            if dist > far {
                if let Some(v) = self.views.get_mut(cid) {
                    v.set_visible(gfx, false);
                }
                continue;
            }
            let seated = seat.as_deref() == Some(cid.as_str());
            let near = load <= 0.0 || seated || dist < load || (self.loaded.contains(cid) && dist < load * 1.1);
            if !near {
                if let Some(mut v) = self.views.remove(cid) {
                    v.remove(gfx);
                    self.static_key.remove(cid);
                }
                self.loaded.remove(cid);
                lod_ids.push(cid.clone());
                continue;
            }
            if !self.views.contains_key(cid) {
                // 大きな物・固定された建物は、形を裏で作る（できるまでは遠くの見た目の箱）
                let big = c.n() > 150 || c.anchored();
                if !seated && big && !c.request_mesh(false) {
                    lod_ids.push(cid.clone());
                    continue;
                }
                if t0.elapsed().as_secs_f64() > 0.008 && !self.loaded.contains(cid) && !seated {
                    lod_ids.push(cid.clone());
                    continue;
                }
                self.views.insert(cid.clone(), ConstructView::new(gfx, self.root, c));
            }
            self.loaded.insert(cid.clone());
            let v = self.views.get_mut(cid).expect("今入れた");
            v.set_visible(gfx, true);
            let tf = c.render_transform();
            // 公転する惑星と一緒に動いている物は毎フレーム置き直す（L-08）
            let is_static = tf.is_some() && !seated && c.frame < 0 && (c.is_static() || c.asleep) && c.dev_ids(Some("thruster")).is_empty();
            let key = tf.as_ref().filter(|_| is_static).map(|t| {
                let dv = c.draw_ver();
                (dv.0, dv.1, t.tag.1 ^ (t.tag.2 << 20), self.anchor_ver)
            });
            if v.lod(gfx, c, origin) {
                self.static_key.remove(cid);
            }
            let same = key.is_some() && self.static_key.get(cid) == key.as_ref();
            if !same {
                match key {
                    Some(k) => {
                        self.static_key.insert(cid.clone(), k);
                        v.update(gfx, c, origin, style, Some((self.static_root, an)));
                    }
                    None => {
                        self.static_key.remove(cid);
                        v.update(gfx, c, origin, style, None);
                    }
                }
                v.update_decals(gfx, c, origin, decal_dist);
            }
            let h = cid.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
            if key.is_none() || (self.frame_no + h) % 6 == 0 {
                v.update_displays(gfx, c, origin, far);
            }
        }
        {
            let mut far_cons: Vec<&mut crate::core::construct::Construct> =
                w.constructs.iter_mut().filter(|(k, _)| lod_ids.contains(k)).map(|(_, c)| c).collect();
            self.lod.update(gfx, &mut far_cons, origin);
        }
        let now = w.time;
        let loaded = &self.loaded;
        self.lights.update(gfx, w.constructs.iter().filter(|(k, _)| loaded.contains(*k)).map(|(_, c)| c), origin, now);
        // 惑星と細かい地形
        let ppos = w.local_player().pos;
        let npl = w.nearest_planet(ppos);
        let want = g.f("terrain_patch_cells", 48.0) as i64;
        if want > 0 && self.patch.cells != want {
            self.patch.cells = want;
            self.patch.anchor = None;
        }
        let far_d = g.f("terrain_far_detail", 360.0);
        self.carve.update(gfx, npl.map(|i| (i, &w.planets[i])), ppos, origin);
        self.patch.update(gfx, npl.map(|i| (i, &w.planets[i])), ppos, origin, Some(&self.carve));
        for (i, pv) in self.planets.iter_mut().enumerate() {
            let Some(pv) = pv else { continue };
            pv.set_far_detail(far_d);
            if let Some(p) = w.planets.get(i) {
                pv.update(gfx, p, origin, ppos, self.patch.frame_for(i));
            }
        }
        // 空の色・空気遠近
        let mut air = 0.0;
        if let Some(i) = npl {
            let p = &w.planets[i];
            let pr = (p.defn.f("atmosphere_pressure", 101.3) / 101.3).clamp(0.0, 1.0);
            let alt = (norm(sub(origin, p.center)) - p.radius).max(0.0);
            air = pr * crate::phys::body::air_frac(alt, (p.radius * 0.25).max(30.0));
        }
        let day = w.daylight(origin);
        let mixc = |a: [f64; 3], b: [f64; 3], k: f64| -> [f64; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k) };
        let c = mixc(SKY_SPACE, mixc(SKY_NIGHT, SKY_DAY, day), air);
        gfx.set_clear(c[0], c[1], c[2]);
        // 目が水の中：海底の細かい形は近くにしか無いので、その端までに水の色へかすませる（X-72）
        let deep = npl.map_or(-1.0, |i| if w.planets[i].has_water() { w.planets[i].water_depth(&[origin])[0] } else { -1.0 });
        self.patch.set_below(gfx, deep > 0.0);
        gfx.view.set_light(light(w, origin, npl, air, day, deep <= 0.0));
        if deep > 0.0 {
            let k = air * (0.35 + 0.65 * (-deep / 25.0).exp()) * (0.2 + 0.8 * day);
            let c = SEA_IN.map(|x| x * k);
            gfx.set_clear(c[0], c[1], c[2]);
            let half = (self.patch.cells as f64 * self.patch.step - 3.0).clamp(12.0, 60.0);
            gfx.set_fog(c[0], c[1], c[2], 2.2 / half);
            return;
        }
        let hz = mixc(HAZE_NIGHT, HAZE, day);
        let haze: Vec<f64> = (0..3).map(|i| c[i] * 0.75 + hz[i] * 0.25 * air).collect();
        gfx.set_fog(haze[0], haze[1], haze[2], air / FOG_VIS);
    }

    /// 見ている構築物の見た目（ブロックの場所を描いた形から取るとき）
    pub fn view(&mut self, cid: &str) -> Option<&mut ConstructView> {
        self.views.get_mut(cid)
    }

    pub fn destroy(&mut self, gfx: &mut Gfx) {
        for (_, mut v) in self.views.drain() {
            v.remove(gfx);
        }
        for p in self.planets.iter().flatten() {
            p.remove(gfx);
        }
        gfx.view.set_light(None);
        self.patch.remove(gfx);
        self.carve.remove(gfx);
        gfx.remove(self.root);
    }
}
