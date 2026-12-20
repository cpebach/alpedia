//! 場所の MOD「軌道都市アマツ」（前の mods/amatsu/code）：ガイアの上空の円筒の街（景色の箱）。
//! シナリオモードでは第 11 章〜終章の舞台。
//!
//! ほかの MOD は `world.addon::<AmatsuAddon>("amatsu")` の `deck`（甲板の座標：point(x, z, y)・frame(yaw)）と `points` を使える。
//! `alert` を true にすると非常灯（赤）が点く（シナリオで都市が落ちていく間）。名前で呼ぶなら
//! `world.call_addon("amatsu", "set_alert", &[true])`。

pub mod blocks;
pub mod city;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use indexmap::IndexMap;

use crate::client::addon::{ClientAddon, ClientCx};
use crate::client::gfx::Gfx;
use crate::client::ui::Overlay;
use crate::core::buildkit::{self, MakeFn, SpawnOpt};
use crate::core::hooks::{Addon, AddonRef, Collider, Hit, Push};
use crate::core::scenery::{self, Scenery};
use crate::core::world::World;
use crate::mods::scene_view::SceneView;
use crate::util::v3::V3;
use crate::util::val::json;
use crate::util::{Val, ValExt};

pub use city::Deck;

/// ワールド側：景色の箱・当たり判定・視線
#[derive(Default)]
pub struct AmatsuAddon {
    pub scenes: Vec<Scenery>,
    pub points: IndexMap<String, V3>,
    pub deck: Option<Deck>,
    pub active: bool,
    pub alert: bool,
    alert_on: Option<bool>,
}

/// 主な惑星（gaia か terra、無ければ 0 番）
pub fn main_planet(world: &World) -> Option<usize> {
    world.planets.iter().position(|p| p.id == "gaia" || p.id == "terra").or(if world.planets.is_empty() { None } else { Some(0) })
}

impl AmatsuAddon {
    pub fn new() -> AmatsuAddon {
        AmatsuAddon::default()
    }

    /// 甲板の上の建物（ブロック。アンカーで固定）が無ければ作る（ワールドに 1 回だけ）
    fn ensure_blocks(&self, world: &mut World) {
        let Some(d) = self.deck.clone() else { return };
        let mut items: Vec<(String, MakeFn<'_>)> = vec![];
        for (k, (x, z, kind)) in blocks::HUTS.iter().enumerate() {
            let d = d.clone();
            let (x, z, kind) = (*x, *z, *kind);
            items.push((format!("hut{k}"), Box::new(move |w: &mut World| {
                let vox = blocks::hut(kind)?;
                buildkit::spawn(w, &vox, d.point(x, z, 0.0), &d.frame(0.0), &SpawnOpt { name: Some("アマツの建物"), center: true, ..Default::default() })
                    .map(Some)
            })));
        }
        for (j, sx) in [-1.0, 1.0].iter().enumerate() {
            for (i, z) in blocks::RAIL_ZS.iter().enumerate() {
                let d = d.clone();
                let (x, z) = (sx * blocks::RAIL_X, *z);
                items.push((format!("rail{j}_{i}"), Box::new(move |w: &mut World| {
                    buildkit::spawn(w, &blocks::rail(), d.point(x, z, 0.0), &d.frame(0.0), &SpawnOpt { name: Some("甲板の縁"), center: true, ..Default::default() })
                        .map(Some)
                })));
            }
        }
        let made = ensure_owned(world, "amatsu", items);
        if !made.is_empty() {
            log::info!(target: "amatsu", "アマツの建物を作りました（{}）", made.len());
        }
    }
}

impl Addon for AmatsuAddon {
    fn name(&self) -> &str {
        "amatsu"
    }
    fn mod_id(&self) -> &str {
        "amatsu"
    }
    crate::addon_any!();

    fn on_load(&mut self, world: &mut World) {
        let Some(pi) = main_planet(world) else { return };
        let (c, r) = (world.planets[pi].center, world.planets[pi].radius);
        let (s, d) = city::build(c, r);
        self.points = s.points.clone();
        self.scenes = vec![s];
        self.deck = Some(d);
        self.active = true;
        self.ensure_blocks(world);
    }

    /// 非常灯（ライトのまとまり alert）を alert に合わせる
    fn before_physics(&mut self, world: &mut World, _dt: f64) -> HashSet<String> {
        if self.active && self.alert_on != Some(self.alert) {
            self.alert_on = Some(self.alert);
            buildkit::set_light_group(world, "alert", self.alert);
        }
        HashSet::new()
    }

    fn colliders(&mut self, _world: &World, lo: V3, hi: V3, margin: f64) -> Vec<Collider> {
        scenery::colliders(&self.scenes, "amatsu", lo, hi, margin)
    }
    fn raycast(&mut self, _world: &World, o: V3, d: V3, max_t: f64) -> Option<Hit> {
        scenery::raycast_hit(&self.scenes, "amatsu", o, d, max_t)
    }
    fn push_sphere(&mut self, _world: &World, center: V3, r: f64) -> Vec<Push> {
        scenery::push_sphere_scenes(&self.scenes, "amatsu", center, r)
    }
    fn scenes_mut(&mut self) -> Option<&mut Vec<Scenery>> {
        Some(&mut self.scenes)
    }

    fn net_state(&mut self, _world: &World) -> Option<Val> {
        self.active.then(|| json!({"alert": self.alert}))
    }
    fn net_apply(&mut self, _world: &mut World, state: &Val) {
        if state.is_object() {
            self.alert = state.b("alert", false);
        }
    }

    fn call(&mut self, _world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        match path {
            "set_alert" => {
                self.alert = args.first().map(crate::util::val::truthy).unwrap_or(false);
                Some(Val::Null)
            }
            "point" => self.points.get(args.first()?.as_str()?).map(|p| crate::util::val::v3_val(*p)),
            _ => None,
        }
    }
}

/// `buildkit::ensure` を、役の名前を String で渡して呼ぶ
pub(crate) fn ensure_owned(world: &mut World, key: &str, items: Vec<(String, MakeFn<'_>)>) -> IndexMap<String, String> {
    let (roles, fns): (Vec<String>, Vec<MakeFn<'_>>) = items.into_iter().unzip();
    let refs: Vec<(&str, MakeFn<'_>)> = roles.iter().map(|r| r.as_str()).zip(fns).collect();
    buildkit::ensure(world, key, refs)
}

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(AmatsuAddon::new())))
}

/// 画面側：景色の箱を描く（非常灯は alert のとき点く）
pub struct AmatsuClient {
    views: Vec<SceneView>,
    active: bool,
}

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    let mut views = vec![];
    let mut active = false;
    if let Some(p) = cx.play.world.addon::<AmatsuAddon>("amatsu") {
        active = p.active;
        if active {
            for s in &p.scenes {
                views.push(SceneView::new(cx.gfx, crate::client::gfx::ROOT, s));
            }
        }
    }
    Ok(Box::new(AmatsuClient { views, active }))
}

impl ClientAddon for AmatsuClient {
    fn name(&self) -> &str {
        "amatsu"
    }
    crate::client_any!();

    fn aim(&mut self, _cx: &ClientCx<'_>, hit: &Hit) -> Option<(String, bool)> {
        (self.active && hit.kind == "amatsu").then(|| ("軌道都市アマツの外壁".to_string(), true))
    }

    fn update(&mut self, cx: &mut ClientCx<'_>, _dt: f64, _far: f64) {
        if !self.active {
            return;
        }
        let now = crate::mods::scene_view::now();
        let Some(p) = cx.play.world.addon::<AmatsuAddon>("amatsu") else { return };
        for (v, s) in self.views.iter_mut().zip(p.scenes.iter()) {
            v.update(cx.gfx, s, cx.origin, p.alert, now);
        }
    }

    fn destroy(&mut self, gfx: &mut Gfx, _hud: &mut Overlay) {
        for v in &mut self.views {
            v.remove(gfx);
        }
        self.views.clear();
    }
}
