//! 場所の MOD「ルナ・ポート（月の自由港）」（前の mods/lunaport/code）：月の発着場・管制塔・ドーム・住居・温室。
//!
//! ほかの MOD（シナリオなど）は `world.addon::<LunaPortAddon>("lunaport")` の `map`（月の地図）・`points`（発着場 pad・
//! その上向き pad_up・受付 desk・広場 plaza）を使える。受付を E で触ると、各 MOD の `on_scenery_talk(world, "lunaport", "desk")`
//! が呼ばれる。名前で呼ぶなら `world.call_addon("lunaport", "talk", &["desk"])`・`("point", &["plaza"])`。

pub mod blocks;
pub mod port;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use indexmap::IndexMap;

use crate::client::addon::{ClientAddon, ClientCx, Nearby};
use crate::client::gfx::Gfx;
use crate::client::ui::Overlay;
use crate::core::buildkit::{self, Foundation, MakeFn, MapSpawnOpt};
use crate::core::hooks::{Addon, AddonRef, Collider, Hit, Push};
use crate::core::scenery::{self, Map, Scenery};
use crate::core::world::World;
use crate::mods::scene_view::SceneView;
use crate::util::v3::{self, V3};
use crate::util::val::json;
use crate::util::Val;

/// ワールド側：景色の箱を作り、当たり判定・視線・受付の会話を受け持つ
#[derive(Default)]
pub struct LunaPortAddon {
    pub scenes: Vec<Scenery>,
    pub points: IndexMap<String, V3>,
    pub map: Option<Map>,
    pub active: bool,
    /// 月と主な惑星の番号
    pub luna: usize,
    pub terra: usize,
}

impl LunaPortAddon {
    pub fn new() -> LunaPortAddon {
        LunaPortAddon::default()
    }

    /// 建物（ブロック。アンカーで月に固定）が無ければ作る（ワールドに 1 回だけ）
    fn ensure_blocks(&self, world: &mut World) {
        let Some(m) = self.map.clone() else { return };
        let items = match blocks::items() {
            Ok(i) => i,
            Err(e) => {
                log::error!(target: "lunaport", "建物の形を作れません: {e}");
                return;
            }
        };
        let scenes = self.scenes.clone();
        let mut list: Vec<(String, MakeFn<'_>)> = vec![];
        for (role, name, vox, place, size) in items {
            let (m, scenes) = (m.clone(), scenes.clone());
            let sink = role.ends_with("_inside");
            list.push((role, Box::new(move |w: &mut World| {
                let o = MapSpawnOpt { scenes: &scenes, size, center: true, sink,
                                      foundation: if size >= 1.0 { Foundation::Same } else { Foundation::Auto }, ..Default::default() };
                buildkit::spawn_on_map(w, &vox, &m, place, name, &o).map(Some)
            })));
        }
        let made = crate::mods::amatsu::ensure_owned(world, "lunaport", list);
        if !made.is_empty() {
            log::info!(target: "lunaport", "ルナ・ポートの建物を作りました（{}）", made.len());
        }
    }

    /// 景色の触れる物（受付）を E
    pub fn talk(&mut self, world: &mut World, tag: &str) -> Option<String> {
        if !self.active {
            return None;
        }
        // ほかの MOD に先に聞く（自分は借りているので飛ばされる）
        if let Some(m) = world.ask_addons(|a, w| a.on_scenery_talk(w, "lunaport", tag)) {
            return Some(m);
        }
        (tag == "desk").then(|| "管制塔の受付「ようこそ、自由港ルナ・ポートへ。帝国の人も連盟の人も、ここでは同じお客さんです」".to_string())
    }
}

impl Addon for LunaPortAddon {
    fn name(&self) -> &str {
        "lunaport"
    }
    fn mod_id(&self) -> &str {
        "lunaport"
    }
    crate::addon_any!();

    fn on_load(&mut self, world: &mut World) {
        let luna = world.planets.iter().position(|p| p.id == "luna");
        let main = world.planets.iter().position(|p| p.id == "gaia" || p.id == "terra")
            .or_else(|| (0..world.planets.len()).find(|&i| Some(i) != luna));
        let (Some(li), Some(mi)) = (luna, main) else {
            log::info!(target: "lunaport", "月ルナと主な惑星が無いので、ルナ・ポートは作りません");
            return;
        };
        self.luna = li;
        self.terra = mi;
        let (lp, tp) = (&world.planets[li], &world.planets[mi]);
        self.map = Some(port::luna_map(lp, li, tp.center0));
        match port::build(lp, li, tp) {
            Ok(s) => {
                self.points = s.points.clone();
                self.scenes = vec![s];
                self.active = true;
                self.ensure_blocks(world);
            }
            Err(e) => log::error!(target: "lunaport", "ルナ・ポートを作れません: {e}"),
        }
    }

    fn colliders(&mut self, _world: &World, lo: V3, hi: V3, margin: f64) -> Vec<Collider> {
        scenery::colliders(&self.scenes, "lunaport", lo, hi, margin)
    }
    fn raycast(&mut self, _world: &World, o: V3, d: V3, max_t: f64) -> Option<Hit> {
        scenery::raycast_hit(&self.scenes, "lunaport", o, d, max_t)
    }
    fn push_sphere(&mut self, _world: &World, center: V3, r: f64) -> Vec<Push> {
        scenery::push_sphere_scenes(&self.scenes, "lunaport", center, r)
    }
    fn scenes_mut(&mut self) -> Option<&mut Vec<Scenery>> {
        Some(&mut self.scenes)
    }

    fn call(&mut self, world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        match path {
            "talk" => {
                let tag = args.first().and_then(|a| a.as_str()).unwrap_or("").to_string();
                Some(self.talk(world, &tag).map(Val::String).unwrap_or(Val::Null))
            }
            "point" => self.points.get(args.first()?.as_str()?).map(|p| crate::util::val::v3_val(*p)),
            _ => None,
        }
    }
}

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(LunaPortAddon::new())))
}

/// 画面側：景色の箱を描く。受付の案内とボタン
pub struct LunaPortClient {
    views: Vec<SceneView>,
    active: bool,
}

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    let mut views = vec![];
    let mut active = false;
    if let Some(p) = cx.play.world.addon::<LunaPortAddon>("lunaport") {
        active = p.active;
        if active {
            for s in &p.scenes {
                views.push(SceneView::new(cx.gfx, crate::client::gfx::ROOT, s));
            }
        }
    }
    Ok(Box::new(LunaPortClient { views, active }))
}

fn tag_of(hit: &Hit) -> Option<&str> {
    hit.extra.get("tag").and_then(|t| t.as_str()).filter(|t| !t.is_empty())
}

impl ClientAddon for LunaPortClient {
    fn name(&self) -> &str {
        "lunaport"
    }
    crate::client_any!();

    fn aim(&mut self, _cx: &ClientCx<'_>, hit: &Hit) -> Option<(String, bool)> {
        if !self.active || hit.kind != "lunaport" {
            return None;
        }
        if tag_of(hit) == Some("desk") {
            return Some(("管制塔の受付（E で話す）".into(), false));
        }
        Some((String::new(), true))
    }

    fn interact(&mut self, cx: &mut ClientCx<'_>, hit: &Hit) -> bool {
        if !self.active || hit.kind != "lunaport" {
            return false;
        }
        let Some(tag) = tag_of(hit) else { return false };
        if let Some(Val::String(msg)) = cx.world_mut().call_addon("lunaport", "talk", &[json!(tag)]) {
            cx.message(&msg);
        }
        true
    }

    fn nearby(&mut self, cx: &ClientCx<'_>, pos: V3, radius: f64) -> Vec<Nearby> {
        if !self.active {
            return vec![];
        }
        let Some(p) = cx.play.world.addon::<LunaPortAddon>("lunaport").and_then(|a| a.points.get("desk").copied()) else { return vec![] };
        let d = v3::dist(pos, p);
        if d > radius.max(4.0) {
            return vec![];
        }
        vec![Nearby { label: "受付で話す".into(), hit: Hit { kind: "lunaport".into(), extra: json!({"tag": "desk"}), ..Default::default() },
                      kind: "e".into(), dist: d, icon: "interact".into() }]
    }

    fn update(&mut self, cx: &mut ClientCx<'_>, _dt: f64, _far: f64) {
        if !self.active {
            return;
        }
        let now = crate::mods::scene_view::now();
        let Some(p) = cx.play.world.addon::<LunaPortAddon>("lunaport") else { return };
        for (v, s) in self.views.iter_mut().zip(p.scenes.iter()) {
            v.update(cx.gfx, s, cx.origin, true, now);
        }
    }

    fn destroy(&mut self, gfx: &mut Gfx, _hud: &mut Overlay) {
        for v in &mut self.views {
            v.remove(gfx);
        }
        self.views.clear();
    }
}
