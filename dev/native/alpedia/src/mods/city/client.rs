//! 街パック（画面側）：街と NPC の描画、目印、マップ（K）、NPC・家具の操作、視線の先の説明（元の client.py）。

use std::collections::HashMap;
use std::time::Instant;

use serde_json::json;

use crate::client::addon::{ClientAddon, ClientCx, Nearby};
use crate::client::gfx::{Gfx, ROOT};
use crate::client::panels::w::rgb;
use crate::client::ui::{OvId, Overlay, Txt};
use crate::core::hooks::Hit;
use crate::util::v3::{self, V3};
use crate::util::ValExt;

use super::addon::CityAddon;
use super::types::{City, Tag};
use super::ui::{city_rc, with_city, DeptPanel, EstatePanel, MapPanel, StoragePanel, TradePanel};
use super::views::{window_pixels, CityView, NpcView};
use super::{citylife, metro};

pub struct CityClient {
    city_views: HashMap<String, CityView>,
    npc_views: HashMap<String, NpcView>,
    win_tex: Option<usize>,
    marker_on: bool,
    marker_mode: &'static str,
    marker: Vec<OvId>,
    marker_text: Option<OvId>,
    marker_shown: bool,
    marker_t: Option<Instant>,
    marker_city: Option<usize>,
}

impl CityClient {
    pub fn new(cx: &mut ClientCx<'_>) -> CityClient {
        let (w, h, px) = window_pixels();
        let win_tex = cx.gfx.tex_rgba(w, h, &px, true);
        let mut c = CityClient { city_views: HashMap::new(), npc_views: HashMap::new(), win_tex, marker_on: true, marker_mode: "city", marker: vec![],
                                 marker_text: None, marker_shown: true, marker_t: None, marker_city: None };
        // 最寄りの街の目印（画面の外なら端に矢印）
        let dia = |r: f64| -> Vec<[f64; 2]> { vec![[0.0, r], [r, 0.0], [0.0, -r], [0.0, r], [0.0, -r], [-r, 0.0]] };
        c.marker.push(cx.hud.tris(cx.gfx, &dia(0.0156), rgb(1.0, 0.25, 0.85)));
        c.marker.push(cx.hud.tris(cx.gfx, &dia(0.0085), rgb(0.1, 0.95, 1.0)));
        let mt = cx.hud.label(cx.gfx, "", 0.0, -0.02, Txt::scale(0.7).origin(0.0, 0.5).color(rgb(0.6, 1.0, 1.0)));
        c.marker.push(mt);
        c.marker_text = Some(mt);
        c.show_marker(cx.gfx, cx.hud, false);
        c
    }

    fn show_marker(&mut self, gfx: &mut Gfx, hud: &mut Overlay, on: bool) {
        if self.marker_shown != on {
            self.marker_shown = on;
            for id in &self.marker {
                hud.show(gfx, *id, on);
            }
        }
    }

    /// 当たりの街の番号
    fn hit_city(ca: &CityAddon, h: &Hit) -> Option<usize> {
        ca.index(h.addon.as_deref()?)
    }

    /// 最寄りの街の方向に目印。画面の外にあるときは画面の端に寄せ、矢印で向きを示す
    fn update_marker(&mut self, cx: &mut ClientCx<'_>) {
        let origin = cx.origin;
        let (mode, on) = (self.marker_mode, self.marker_on);
        let need = self.marker_t.map_or(true, |t| t.elapsed().as_secs_f64() > 0.5) || self.marker_city.is_none();
        let mut new_city = None;
        let got = with_city(&mut cx.play.world, |w, ca| -> Option<(V3, String)> {
            // 工場の仕事中は、目印が OFF でも行き先を指す
            let jt = metro::job_target(w, &ca.cities);
            if (!on && jt.is_none()) || ca.cities.cities.is_empty() {
                return None;
            }
            let mut ci = if need {
                let c = ca.cities.marker_target(w, origin).0;
                new_city = Some(c);
                c
            } else {
                None
            };
            if !need {
                ci = None;
            }
            let mut home: Option<(V3, String)> = None;
            if let Some((jc, door, name)) = jt.as_ref().filter(|j| v3::norm(v3::sub(ca.cities.cities[j.0].x, origin)) < 600.0) {
                // 工場の仕事中：行き先（置き場・装置）を指す
                home = Some((*door, format!("{name}（仕事の行き先）")));
                ci = Some(*jc);
            } else if !on {
                ci = None;
            } else if mode == "home" {
                if let Some((hc, hh)) = ca.home(w) {
                    ci = Some(hc);
                    let h = &ca.cities.cities[hc].homes[hh];
                    home = Some((h.door, format!("{}（自宅）", h.name)));
                }
            }
            let c = &ca.cities.cities[ci?];
            // 街の中心より少し上（地表の街ならビルの高さの辺り）を指す
            let up = if c.kind != "surface" { [c.r[0][1], c.r[1][1], c.r[2][1]] } else { v3::unit(v3::sub(c.x, w.planets[c.host].center)) };
            Some(match home {
                Some((door, label)) => (v3::madd(c.to_world(door), up, 1.5), label),
                None => (v3::madd(c.x, up, 15.0), c.name.clone()),
            })
        })
        .flatten();
        if need {
            self.marker_t = Some(Instant::now());
            if let Some(c) = new_city {
                self.marker_city = c;
            }
        }
        // 目印の街は 0.5 秒ごとに選び直す。間は前の街
        let got = if got.is_none() && !need && self.marker_on && self.marker_city.is_some() {
            let k = self.marker_city;
            with_city(&mut cx.play.world, |w, ca| {
                let c = &ca.cities.cities[k?];
                let up = if c.kind != "surface" { [c.r[0][1], c.r[1][1], c.r[2][1]] } else { v3::unit(v3::sub(c.x, w.planets[c.host].center)) };
                if mode == "home" {
                    if let Some((hc, hh)) = ca.home(w) {
                        let c = &ca.cities.cities[hc];
                        let h = &c.homes[hh];
                        return Some((v3::madd(c.to_world(h.door), up, 1.5), format!("{}（自宅）", h.name)));
                    }
                }
                Some((v3::madd(c.x, up, 15.0), c.name.clone()))
            })
            .flatten()
        } else {
            got
        };
        let Some((target, label)) = got else {
            self.show_marker(cx.gfx, cx.hud, false);
            return;
        };
        let rel = v3::sub(target, origin);
        let dist = v3::norm(rel);
        let look = cx.cam_fwd;
        let right = v3::unit_or(v3::cross(cx.cam_up, look), [1.0, 0.0, 0.0]);
        let upo = v3::cross(look, right);
        let (xc, yc, zc) = (v3::dot(rel, right), v3::dot(rel, upo), v3::dot(rel, look));
        let (sw, sh) = (cx.screen.0.max(1) as f64, cx.screen.1.max(1) as f64);
        let aspect = sw / sh;
        let tx = (cx.play.cfg.get("graphics").map_or(80.0, |g| g.f("fov", 80.0)).to_radians() / 2.0).tan();
        let ty = tx / aspect;
        let (mut fx, mut fy, mut inside) = (0.0, 0.0, false);
        if zc > 0.1 {
            fx = xc / zc / tx;
            fy = yc / zc / ty;
            inside = fx.abs() <= 0.95 && fy.abs() <= 0.9;
        }
        let dtxt = if dist >= 1000.0 { format!("{:.1} km", dist / 1000.0) } else { format!("{dist:.0} m") };
        let (x, y, arrow) = if inside {
            (fx * aspect / 2.0, fy * 0.5, "")
        } else {
            let (mut dx, mut dy) = if xc.abs() < 1e-6 && yc.abs() < 1e-6 { (1.0, 0.0) } else { (xc, yc) };
            let l = (dx * dx + dy * dy).sqrt().max(1e-9);
            dx /= l;
            dy /= l;
            let (hx, hy) = (aspect / 2.0 - 0.12, 0.5 - 0.1);
            let k = (hx / dx.abs().max(1e-9)).min(hy / dy.abs().max(1e-9));
            let arrow = if dx.abs() >= dy.abs() { if dx < 0.0 { "◀ " } else { "▶ " } } else if dy > 0.0 { "▲ " } else { "▼ " };
            (dx * k, (dy * k).max(-0.33), arrow) // 下はアイテムバーに重ならないように
        };
        self.show_marker(cx.gfx, cx.hud, true);
        for id in &self.marker {
            cx.hud.set_pos(cx.gfx, *id, x, y);
        }
        if let Some(mt) = self.marker_text {
            cx.hud.set_text(cx.gfx, mt, &format!("{arrow}{label}  {dtxt}"));
        }
    }

    /// 視線の先の説明（aim と nearby で使う）
    fn aim_text(w: &crate::core::world::World, ca: &CityAddon, h: &Hit) -> Option<(String, bool)> {
        let ci = Self::hit_city(ca, h)?;
        let city = &ca.cities.cities[ci];
        let creative = w.creative();
        let job = citylife::eco_ro(w).and_then(|e| e.get("job")).cloned().unwrap_or(serde_json::Value::Null);
        if h.kind == "npc" {
            let n = city.npcs.get(h.extra.i("npc", -1).max(0) as usize)?;
            let mut act = match n.role.as_str() {
                "trader" => "取引する",
                "estate" => "部屋を見る",
                "dept" => "買い物する",
                "foreman" => "仕事をもらう",
                _ => "話す",
            };
            if n.role == "estate" && city.stype == "metro" {
                act = "部屋・物件を見る";
            }
            if n.role == "foreman" && job.s("city", "") == city.id {
                act = "仕事を終える";
            }
            if creative && matches!(n.role.as_str(), "trader" | "estate" | "dept" | "foreman") {
                act = "話す（取引・仕事はサバイバルだけ）";
            }
            return Some((format!("{}（{}）［E {act}］", n.name, citylife::role_name(&n.role)), false));
        }
        if h.kind != "city" {
            return None;
        }
        let k = h.extra.i("part", -1);
        let part = city.parts.get(k.max(0) as usize)?;
        if let Some(tag) = &part.tag {
            match tag {
                Tag::Pad(_) | Tag::Machine(_) => {
                    let what = match tag {
                        Tag::Pad(i) => format!("置き場 {}", i + 1),
                        Tag::Machine(i) => metro::MACHINES.get(*i).map_or(String::new(), |m| m.0.to_string()),
                        _ => String::new(),
                    };
                    if job.s("city", "") != city.id || creative {
                        return Some((format!("{what}（班長に話しかけると仕事がもらえます）"), false));
                    }
                    if job.s("type", "") == tag.kind() && job.i("target", -1) == tag.index() as i64 {
                        let verb = if tag.kind() == "pad" { "置く" } else { "入れる" };
                        return Some((format!("{what}［E 「{}」を{verb}］", job.s("item", "")), false));
                    }
                    return Some((format!("{what}（「{}」の行き先ではありません）", job.s("item", "")), false));
                }
                Tag::Chest(hid) => {
                    let name = city.homes.iter().find(|x| &x.id == hid).map_or("部屋".to_string(), |x| x.name.clone());
                    if !ca.can_use_home(w, hid) {
                        return Some((format!("{name} の収納箱（不動産屋で買うか借りると使えます）"), false));
                    }
                    return Some((format!("{name} の収納箱［E 開く］"), false));
                }
            }
        }
        let st = city.part_state(k as usize);
        let what = match part.kind.as_str() {
            "ground" => "地面",
            "stair" => "階段",
            _ => "建物",
        };
        let mut txt = format!("{} の{what}{}", city.name, if st == 1 { "（壊れている）" } else { "" });
        if city.kind == "orbit" {
            txt += "\n右クリックで置いたブロックは街に固定（推進機で街ごと動かせる）";
        }
        Some((txt, true))
    }
}

impl ClientAddon for CityClient {
    crate::client_any!();
    fn name(&self) -> &str {
        "city"
    }
    fn help_text(&self) -> &str {
        "M 目印（街・自宅） / K マップ"
    }

    // ------------------------------------------------------------------ 本体のマップ（K）から：街の様子・助言の画面（A-27）
    fn map_can_open(&self, cx: &ClientCx<'_>, place_id: &str) -> bool {
        let Some(id) = place_id.strip_prefix("city:") else { return false };
        cx.play.world.addon_ref::<CityAddon>("city").map_or(false, |a| a.enabled() && a.index(id).is_some())
    }
    fn map_open(&mut self, cx: &mut ClientCx<'_>, place_id: &str) {
        let id = place_id.strip_prefix("city:").unwrap_or("").to_string();
        let mut p = MapPanel::new(&cx.play.world);
        if let Some(a) = cx.play.world.addon_ref::<CityAddon>("city") {
            if let Some(ci) = a.index(&id) {
                p.planet = Some(a.cities.cities[ci].host);
                p.sel = Some(id);
            }
        }
        cx.open(Box::new(p));
    }

    // ------------------------------------------------------------------ キー
    fn on_key(&mut self, cx: &mut ClientCx<'_>, key: &str) -> bool {
        let k = cx.play.cfg.get("controls").map_or("m".to_string(), |c| c.s("city_marker", "m").to_string());
        if key != k {
            return false;
        }
        // 目印：最寄りの街 → 自宅（あれば）→ なし
        let mut modes = vec!["city"];
        if citylife::home_id(&cx.play.world).is_some() {
            modes.push("home");
        }
        modes.push("off");
        let cur = modes.iter().position(|m| *m == self.marker_mode).unwrap_or(modes.len() - 1);
        self.marker_mode = modes[(cur + 1) % modes.len()];
        self.marker_on = self.marker_mode != "off";
        self.marker_city = None;
        let label = match self.marker_mode {
            "city" => "最寄りの街",
            "home" => "自宅",
            _ => "なし",
        };
        cx.message(&format!("目印: {label}"));
        true
    }

    // ------------------------------------------------------------------ E：NPC・家具（カウンター・収納箱）
    fn interact(&mut self, cx: &mut ClientCx<'_>, h: &Hit) -> bool {
        if h.kind != "npc" && h.kind != "city" {
            return false;
        }
        enum Do {
            None,
            Msg(String),
            Job(String, &'static str, usize),
            Open(Box<dyn crate::client::ui::Screen<crate::client::addon::PlayCtx>>),
            Talk(String, usize, String),
            JobTalk(String, usize),
        }
        let w = &mut cx.play.world;
        let survival = !w.creative();
        let todo = with_city(w, |w, ca| {
            let Some(ci) = Self::hit_city(ca, h) else { return (false, Do::None) };
            let city = &ca.cities.cities[ci];
            if h.kind == "city" {
                let Some(part) = city.parts.get(h.extra.i("part", -1).max(0) as usize) else { return (false, Do::None) };
                let Some(tag) = &part.tag else { return (false, Do::None) };
                return match tag {
                    Tag::Pad(_) | Tag::Machine(_) => (true, Do::Job(city.id.clone(), tag.kind(), tag.index())), // 工場の置き場・装置（metro の仕事）
                    Tag::Chest(hid) => {
                        let Some(home) = city.homes.iter().find(|x| &x.id == hid) else { return (true, Do::None) };
                        let st = city.state.as_ref().and_then(|s| s.get(home.bld.max(0) as usize)).copied().unwrap_or(0);
                        if home.bld >= 0 && st >= 2 {
                            (true, Do::Msg("建物が壊れていて使えません".into()))
                        } else if !ca.can_use_home(w, &home.id) {
                            (true, Do::Msg(format!("{} は使えません（不動産屋で買うか借りると使えます）", home.name)))
                        } else {
                            (true, Do::Open(Box::new(StoragePanel::new(&city.id, &home.id))))
                        }
                    }
                };
            }
            let ni = h.extra.i("npc", -1);
            let Some(npc) = city.npcs.get(ni.max(0) as usize).filter(|_| ni >= 0) else { return (false, Do::None) };
            let ni = ni as usize;
            if city.fallen {
                return (true, Do::Msg(format!("{} は滅びてしまいました", city.name)));
            }
            let d = match (npc.role.as_str(), survival) {
                ("trader", true) => Do::Open(Box::new(TradePanel::new(&city.id, ni))),
                ("estate", true) => Do::Open(Box::new(EstatePanel::new(&city.id, ni))),
                ("dept", true) => Do::Open(Box::new(DeptPanel::new(&city.id, ni))),
                ("foreman", true) => Do::JobTalk(city.id.clone(), ni),
                _ => Do::Talk(city.id.clone(), ni, npc.name.clone()),
            };
            (true, d)
        });
        let Some((used, d)) = todo else { return false };
        match d {
            Do::None => {}
            Do::Msg(m) => cx.message(&m),
            Do::Open(s) => cx.open(s),
            Do::Job(cid, kind, k) => {
                let m = cx.play.world.call_addon("city", "economy.job_act", &[json!(cid), json!(kind), json!(k)]);
                if let Some(m) = m.and_then(|v| v.as_str().map(|s| s.to_string())).filter(|s| !s.is_empty()) {
                    cx.message(&m);
                }
            }
            Do::JobTalk(cid, ni) => {
                let m = cx.play.world.call_addon("city", "economy.job_talk", &[json!(cid), json!(ni)]);
                if let Some(m) = m.and_then(|v| v.as_str().map(|s| s.to_string())).filter(|s| !s.is_empty()) {
                    cx.message(&m);
                }
            }
            Do::Talk(cid, ni, name) => {
                let line = cx.play.world.call_addon("city", "npc.talk", &[json!(cid), json!(ni)]).and_then(|v| v.as_str().map(|s| s.to_string()));
                cx.message(&format!("{name}「{}」", line.unwrap_or_default()));
            }
        }
        used
    }

    // ------------------------------------------------------------------ 近くのもの（画面右のボタン）：NPC・収納箱・工場の置き場と装置
    fn nearby(&mut self, cx: &ClientCx<'_>, pos: V3, radius: f64) -> Vec<Nearby> {
        let w = &cx.play.world;
        let Some(rc) = city_rc(w) else { return vec![] };
        let Ok(mut b) = rc.try_borrow_mut() else { return vec![] };
        let Some(ca) = b.as_any_mut().downcast_mut::<CityAddon>() else { return vec![] };
        if !ca.enabled() {
            return vec![];
        }
        let near = ca.cities.near(&w.planets, pos, radius + 2.0);
        let ca: &CityAddon = ca;
        let mut out = vec![];
        let act_of = |txt: &str| -> Option<String> {
            let a = txt.find("［E ")?;
            let e = txt.rfind('］')?;
            Some(txt[a + "［E ".len()..e].to_string())
        };
        for ci in near {
            let city = &ca.cities.cities[ci];
            for (ni, n) in city.npcs.iter().enumerate() {
                if !citylife::npc_alive(city, n) {
                    continue;
                }
                let (p, _, up) = citylife::npc_pose(city, n, w.time);
                let d = v3::norm(v3::sub(v3::madd(p, up, 0.9), pos));
                if d <= radius + 0.6 {
                    let h = Hit { kind: "npc".into(), t: d, point: p, addon: Some(city.id.clone()), extra: json!({"npc": ni}), ..Default::default() };
                    let txt = Self::aim_text(w, ca, &h).map(|x| x.0).unwrap_or_default();
                    let act = act_of(&txt).unwrap_or_else(|| "話す".into());
                    out.push(Nearby { label: format!("{act}（{}）", n.name), hit: h, kind: "e".into(), dist: d, icon: "interact".into() });
                }
            }
            for (k, p) in city.parts.iter().enumerate() {
                if p.tag.is_none() {
                    continue;
                }
                let wp = city.to_world(p.c);
                let d = v3::norm(v3::sub(wp, pos));
                if d > radius + 0.8 {
                    continue;
                }
                let h = Hit { kind: "city".into(), t: d, point: wp, addon: Some(city.id.clone()), extra: json!({"part": k}), ..Default::default() };
                let txt = Self::aim_text(w, ca, &h).map(|x| x.0).unwrap_or_default();
                let Some(act) = act_of(&txt) else { continue }; // 使えない（借りていない部屋など）
                let what = txt.split('［').next().unwrap_or("").to_string();
                let act = act.split('：').next().unwrap_or("").to_string();
                out.push(Nearby { label: format!("{act}（{what}）"), hit: h, kind: "e".into(), dist: d, icon: "interact".into() });
            }
        }
        out
    }

    // ------------------------------------------------------------------ 視線の先の説明
    fn aim(&mut self, cx: &ClientCx<'_>, h: &Hit) -> Option<(String, bool)> {
        if h.kind != "npc" && h.kind != "city" {
            return None;
        }
        let w = &cx.play.world;
        let a = w.addon_ref::<CityAddon>("city")?;
        Self::aim_text(w, &a, h)
    }

    // ------------------------------------------------------------------ 描画
    fn update(&mut self, cx: &mut ClientCx<'_>, _dt: f64, far: f64) {
        let enabled = cx.play.world.addon_ref::<CityAddon>("city").map_or(false, |a| a.enabled());
        if !enabled {
            self.show_marker(cx.gfx, cx.hud, false);
            return;
        }
        let g = cx.play.cfg.get("graphics").cloned().unwrap_or_default();
        let detail = g.f("city_detail_distance", 100.0);
        let far_c = far.min(g.f("city_view_distance", 2500.0));
        let origin = cx.origin;
        let t = cx.play.world.time;
        if let Some(rc) = city_rc(&cx.play.world) {
            if let Ok(mut b) = rc.try_borrow_mut() {
                if let Some(ca) = b.as_any_mut().downcast_mut::<CityAddon>() {
                    let win_tex = self.win_tex;
                    for c in ca.cities.cities.iter_mut() {
                        let dist = v3::norm(v3::sub(c.x, origin)) - c.radius;
                        let v = self.city_views.entry(c.id.clone()).or_insert_with(|| CityView::new(ROOT, c, win_tex));
                        v.update(cx.gfx, c, origin, far_c, detail, dist);
                        if !c.npcs.is_empty() {
                            let gfx = &mut *cx.gfx;
                            let nv = self.npc_views.entry(c.id.clone()).or_insert_with(|| NpcView::new(gfx, ROOT, c));
                            if dist <= NpcView::MAX_DIST || nv.visible {
                                nv.update(cx.gfx, c, origin, t);
                            }
                        }
                    }
                }
            }
        }
        self.update_marker(cx);
    }

    fn destroy(&mut self, gfx: &mut Gfx, hud: &mut Overlay) {
        for v in self.city_views.values_mut() {
            v.remove(gfx);
        }
        self.city_views.clear();
        for v in self.npc_views.values_mut() {
            v.remove(gfx);
        }
        self.npc_views.clear();
        for id in self.marker.drain(..) {
            hud.remove(gfx, id);
        }
        let _: Option<&City> = None;
    }
}
