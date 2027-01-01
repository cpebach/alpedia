//! 登場人物：人物を VRM の体（skinmodel の VrmBody）で描く。近づくと「話す」ボタン。

use std::collections::HashMap;
use std::rc::Rc;

use super::{poses, CastAddon};
use crate::mods::story::flow::BOOKS;
use crate::client::addon::{ClientAddon, ClientCx, Nearby};
use crate::client::gfx::{box_verts, DynMesh, Gfx};
use crate::client::ui::Overlay;
use crate::core::hooks::Hit;
use crate::mods::skinmodel::{self, BodyState, VrmBody};
use crate::util::v3::{self, V3};
use crate::util::val::json;
use crate::util::{Val, ValExt};

const SHOW_DIST: f64 = 400.0;

/// 人物の体：VRM か、VRM が無い・読めないときの箱（話しかけられるように）
enum Body {
    Vrm(Box<VrmBody>),
    Boxy(DynMesh),
}

impl Body {
    fn destroy(&mut self, gfx: &mut Gfx) {
        match self {
            Body::Vrm(b) => b.destroy(gfx),
            Body::Boxy(m) => m.remove(gfx),
        }
    }
}

pub struct CastClient {
    /// key → (定義の ID, 体)
    bodies: HashMap<String, (String, Body)>,
}

pub fn client_addon(_cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    // 人物のポーズは "（人物）…" の名前でカメラモードでも選べる。体は "__npc_<名前>" で探す
    for (k, name, f) in poses::POSES {
        skinmodel::register_emote(&format!("（人物）{name}"), Rc::new(f));
        skinmodel::register_emote(&format!("__npc_{k}"), Rc::new(f));
    }
    Ok(Box::new(CastClient { bodies: HashMap::new() }))
}

fn make_body(gfx: &mut Gfx, defn: &Val) -> Body {
    match skinmodel::model(gfx, defn) {
        Ok(Some(m)) => match VrmBody::new(gfx, crate::client::gfx::ROOT, m) {
            Ok(b) => return Body::Vrm(Box::new(b)),
            Err(e) => log::error!(target: "cast", "人物の体を作れません: {e}"),
        },
        Ok(None) => {}
        Err(e) => log::error!(target: "cast", "人物の VRM を読めません: {e}"),
    }
    let c = defn.get("color").and_then(crate::util::val::as_v3).unwrap_or([0.9, 0.75, 0.6]);
    let mut m = gfx.dyn_mesh(crate::client::gfx::ROOT);
    let (v, t) = box_verts([c[0] as f32, c[1] as f32, c[2] as f32, 1.0], -0.5, 0.5);
    let _ = m.set(gfx, &v, Some(&t));
    Body::Boxy(m)
}

impl ClientAddon for CastClient {
    fn name(&self) -> &str {
        "cast"
    }
    crate::client_any!();

    fn emotes(&self) -> Vec<(String, Rc<dyn Fn(f64) -> Val>)> {
        poses::POSES.iter().map(|(_, n, f)| (format!("（人物）{n}"), Rc::new(*f) as Rc<dyn Fn(f64) -> Val>)).collect()
    }

    fn update(&mut self, cx: &mut ClientCx<'_>, dt: f64, _far: f64) {
        let dt = dt.min(0.1);
        let Some(mut pack) = cx.play.world.addon::<CastAddon>("cast") else { return };
        let mut alive = vec![];
        for n in pack.npcs.values_mut() {
            alive.push(n.key.clone());
            let did = n.def_id().to_string();
            let fresh = self.bodies.get(&n.key).map_or(true, |b| b.0 != did);
            if fresh {
                if let Some((_, mut old)) = self.bodies.remove(&n.key) {
                    old.destroy(cx.gfx);
                }
                let b = make_body(cx.gfx, &n.defn);
                self.bodies.insert(n.key.clone(), (did, b));
            }
            if n.emote.is_some() && n.emote_t0 == 0.0 {
                n.emote_t0 = skinmodel::mono();
            }
            let shown = v3::dist(n.pos, cx.origin) < SHOW_DIST;
            let Some((_, body)) = self.bodies.get_mut(&n.key) else { continue };
            match body {
                Body::Vrm(b) => {
                    let st = BodyState {
                        pos: n.pos, up: n.up, vel: n.vel, ground_vel: [0.0; 3], radius: n.radius, on_ground: true, jetpack: false,
                        in_water: 0.0, seated: false, pitch: 0.0, look_fwd: n.look_fwd, face_dir: Some(n.face_dir),
                        emote: n.emote.as_ref().map(|e| format!("__npc_{e}")).unwrap_or_default(), emote_t0: n.emote_t0,
                    };
                    b.update(cx.gfx, cx.origin, &st, shown, dt);
                }
                Body::Boxy(m) => {
                    // 箱の体：足もとから身長ぶん、体の向きに置く
                    let up = n.up;
                    let f = n.face_dir;
                    let r = v3::cross(up, f);
                    let c = v3::sub(v3::madd(n.feet(), up, n.height / 2.0), cx.origin);
                    let w = n.radius * 2.0;
                    crate::client::gfx::set_box(cx.gfx, m.node, c, [r, up, f], [w, n.height, w * 0.6]);
                    cx.gfx.show(m.node, shown);
                }
            }
        }
        drop(pack);
        let gone: Vec<String> = self.bodies.keys().filter(|k| !alive.contains(k)).cloned().collect();
        for k in gone {
            if let Some((_, mut b)) = self.bodies.remove(&k) {
                b.destroy(cx.gfx);
            }
        }
    }

    fn aim(&mut self, cx: &ClientCx<'_>, hit: &Hit) -> Option<(String, bool)> {
        if hit.kind != "npc" {
            return None;
        }
        let pack = cx.play.world.addon::<CastAddon>("cast")?;
        let key = hit.extra.s("key", "");
        Some((pack.npcs.get(key).map(|n| format!("{}（E で話す）", n.label)).unwrap_or_default(), false))
    }

    fn interact(&mut self, cx: &mut ClientCx<'_>, hit: &Hit) -> bool {
        if hit.kind != "npc" {
            return false;
        }
        let key = hit.extra.s("key", "").to_string();
        if let Some(Val::String(msg)) = cx.world_mut().call_addon("cast", "talk", &[json!(key)]) {
            // 物語のセリフの欄に出た返事は、左下の知らせに重ねて出さない
            let w = cx.world_mut();
            if !BOOKS.iter().any(|b| w.call_addon(b.id, "replied", &[json!(msg)]) == Some(Val::Bool(true))) {
                cx.message(&msg);
            }
        }
        true
    }

    fn nearby(&mut self, cx: &ClientCx<'_>, pos: V3, radius: f64) -> Vec<Nearby> {
        let Some(pack) = cx.play.world.addon::<CastAddon>("cast") else { return vec![] };
        let mut out = vec![];
        for (d, key) in pack.near(pos, radius.max(3.0)) {
            let n = &pack.npcs[&key];
            if n.talkable {
                out.push(Nearby { label: format!("{}と話す", n.label),
                                  // 場所も入れる：物語の目標の人なら、手前の機器より先に選ばれる（窓ごしのケンス。X-111）
                                  hit: Hit { kind: "npc".into(), point: v3::madd(n.pos, n.up, 1.0), addon: Some(key.clone()), extra: json!({"key": key}), ..Default::default() },
                                  kind: "e".into(), dist: d, icon: "interact".into() });
            }
        }
        out.truncate(2);
        out
    }

    fn destroy(&mut self, gfx: &mut Gfx, _hud: &mut Overlay) {
        for (_, (_, mut b)) in self.bodies.drain() {
            b.destroy(gfx);
        }
    }
}
