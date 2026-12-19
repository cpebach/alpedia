//! I：インベントリ（アイテムバーに入れる物を選ぶ。前の screens.rs の Inventory）。
//!
//! 上に置ける物の一覧（すべて・素材・機器のタブとページ）、下にアイテムバーの 9 個の欄。
//! クリックで持ち上げ → 欄をクリックで入れる。マウスを合わせて 1〜9 キーでも入る。右クリックで外す。
//! サバイバルでは費用と所持資源も出す（足りない物は薄く）。閉じるのはボタンだけ。

use crate::client::addon::PlayCtx;
use crate::client::icons;
use crate::client::ui::{draw::inside, Act, Btn, Builder, Cx, Screen, TextId};
use crate::core::hooks::Item;
use crate::core::player::Player;
use crate::core::registry::Registry;
use crate::script::pyfmt::fmt_g;
use crate::util::{Val, ValExt};

use super::w::{bt, quad, rgb, rgba, ta, t, GREY, WHITE};
use super::{push, PanelReq};

/// アイテムバーの欄の数
pub const SLOTS: usize = 9;
/// アイテムバーの最初の中身
pub const DEFAULT_HOTBAR: [(&str, &str); 9] = [("material", "steel"), ("material", "aluminum"), ("material", "wood"), ("material", "glass"),
    ("material", "rock"), ("device", "thruster"), ("device", "tank"), ("device", "pipe"), ("device", "computer")];
/// 機器の種類の名前
pub const TYPE_NAMES: [(&str, &str); 16] = [
    ("thruster", "推進機"), ("tank", "タンク"), ("pipe", "配管"), ("valve", "バルブ"), ("battery", "バッテリー"),
    ("generator", "発電機"), ("solar", "太陽光パネル"), ("crank", "手回し発電機"), ("computer", "コンピューター"), ("actuator", "アクチュエーター"),
    ("processor", "精錬機・加工機"), ("seat", "操縦席"), ("air_vent", "通気口"), ("antenna", "アンテナ"),
    ("anchor", "アンカー（構築物を惑星に固定）"), ("light", "ライト（電力で光る）"),
];

const COLS: usize = 9;
const ROWS: usize = 4;
const CW: f64 = 0.118;
const CH: f64 = 0.118;

pub fn type_name(t: &str) -> Option<&'static str> {
    TYPE_NAMES.iter().find(|(k, _)| *k == t).map(|(_, v)| *v)
}

fn item_of(kind: &str, id: &str) -> Item {
    if kind == "material" {
        Item::Material(id.to_string())
    } else {
        Item::Device(id.to_string())
    }
}

/// そのアイテムの定義があるか
pub fn valid_item(reg: &Registry, it: &Item) -> bool {
    match it {
        Item::Material(id) => reg.get("materials", id).is_some(),
        Item::Device(id) => reg.get("devices", id).is_some(),
    }
}

/// アイテムバーを 9 個の欄にそろえ、無くなったアイテム（MOD を外した等）を空にする
pub fn ensure_hotbar(player: &mut Player, reg: &Registry) -> Vec<Option<Item>> {
    let hb: Vec<Option<Item>> = match &player.hotbar {
        Some(h) if !h.is_empty() => h.clone(),
        _ => {
            let mut hb: Vec<Option<Item>> = vec![];
            for (k, id) in DEFAULT_HOTBAR {
                let it = item_of(k, id);
                if valid_item(reg, &it) {
                    hb.push(Some(it));
                }
            }
            for (k, id) in reg.palette() {
                if hb.len() >= SLOTS {
                    break;
                }
                let it = item_of(k, &id);
                if !hb.contains(&Some(it.clone())) {
                    hb.push(Some(it));
                }
            }
            hb
        }
    };
    let mut out: Vec<Option<Item>> = hb.into_iter().map(|x| x.filter(|i| valid_item(reg, i))).take(SLOTS).collect();
    out.resize(SLOTS, None);
    player.hotbar = Some(out.clone());
    out
}

/// アイテムの説明の行
pub fn item_details(reg: &Registry, it: &Item) -> Vec<String> {
    let empty = Val::Object(Default::default());
    let mut lines = vec![];
    match it {
        Item::Material(id) => {
            let m = reg.material_val(id);
            lines.push(format!("素材: {}", m.s("name", id)));
            lines.push(format!("密度 {:.0} kg/m³　硬さ {:.2}　ちぎれにくさ {:.2}", m.f("density", 0.0), m.f("stiffness", 0.0), m.f("break_distance", 0.0)));
            let mut extra = vec![];
            if m.f("plasticity", 0.0) >= 0.5 {
                extra.push("曲がったまま戻りにくい");
            }
            if m.get("rebond").map_or(false, crate::util::val::truthy) {
                extra.push("離れても近づくと再びくっつく");
            }
            if m.f("density", 0.0) < 1000.0 {
                extra.push("水に浮く");
            }
            if !extra.is_empty() {
                lines.push(format!("・{}", extra.join("・")));
            }
        }
        Item::Device(id) => {
            let d = reg.device(id).unwrap_or(&empty);
            let ty = d.s("type", "");
            let tk = match d.s("mark", "") {
                "" => ty,
                m => m,
            };
            let tn = type_name(tk).unwrap_or(ty);
            lines.push(format!("機器: {}（{}）", d.s("name", id), tn));
            let pw = match d.s("power", "") {
                "none" => "電力なし".to_string(),
                "manual" => "手動".to_string(),
                "electric" => format!("電力 {:.0} W", d.f("power_use", 0.0)),
                _ => String::new(),
            };
            let mat_id = d.s("material", "");
            let mat = reg.get("materials", mat_id).map(|m| m.s("name", mat_id).to_string()).unwrap_or_else(|| mat_id.to_string());
            let mut info = vec![pw, format!("素材 {mat}")];
            if d.b("directional", false) {
                info.push("向きあり（R で変更）".into());
            }
            if d.b("pipe_port", false) {
                info.push("配管につながる".into());
            }
            lines.push(info.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("　"));
            let p = d.get("params").unwrap_or(&empty);
            if ty == "generator" {
                let fr = p.f("fuel_rate", 0.0);
                let tail = if fr > 0.0 { format!("（{} {} kg/秒）", reg.res_name(p.s("fuel", "fuel")), fmt_g(fr)) } else { "（燃料いらず）".into() };
                lines.push(format!("発電 {:.1} kW{}", p.f("output", 0.0) / 1000.0, tail));
            }
            if ty == "processor" {
                for r in p.list("recipes") {
                    let pw = r.f("power", d.f("power_use", 0.0)) / 1000.0;
                    let amounts = |k: &str| -> String {
                        let m: indexmap::IndexMap<String, f64> =
                            r.get(k).and_then(|x| x.as_object()).map(|o| o.iter().map(|(a, b)| (a.clone(), b.as_f64().unwrap_or(0.0))).collect()).unwrap_or_default();
                        reg.res_text(m.iter(), "、")
                    };
                    lines.push(format!("・{} → {}（{}秒・{} kW）", amounts("in"), amounts("out"), fmt_g(r.f("time", 1.0)), fmt_g(pw)));
                }
            }
            let src = d.s("_source", "");
            if !src.is_empty() && src != "base" {
                lines.push(format!("MOD: {src}"));
            }
        }
    }
    lines
}

/// インベントリの画面
pub struct Inventory {
    tab: &'static str,
    page: usize,
    /// 持ち上げている物（アイテム, 元の欄）
    held: Option<(Item, Option<usize>)>,
    sel: usize,
    /// 一覧の枠（四角, アイテム）
    cells: Vec<([f64; 4], Item)>,
    /// アイテムバーの欄の四角
    slots: Vec<[f64; 4]>,
    hover: Option<Item>,
    info: Option<TextId>,
    info_key: String,
    mouse: (f64, f64),
}

impl Inventory {
    pub fn new(play: &mut PlayCtx, sel: usize) -> Self {
        let reg = play.world.registry.clone();
        ensure_hotbar(play.world.local_player_mut(), &reg);
        Inventory { tab: "all", page: 0, held: None, sel: sel.min(SLOTS - 1), cells: vec![], slots: vec![], hover: None, info: None,
                    info_key: String::new(), mouse: (0.0, 0.0) }
    }

    fn items(&self, play: &mut PlayCtx) -> Vec<Item> {
        let reg = play.world.registry.clone();
        let mut out = vec![];
        for (k, id) in reg.palette() {
            let it = item_of(k, &id);
            if !play.world.item_allowed(&it) {
                continue;
            }
            if (self.tab == "material" && k != "material") || (self.tab == "device" && k != "device") {
                continue;
            }
            out.push(it);
        }
        out
    }

    fn hotbar(play: &mut PlayCtx) -> &mut Vec<Option<Item>> {
        let p = play.world.local_player_mut();
        if p.hotbar.as_ref().map_or(true, |h| h.len() != SLOTS) {
            let mut h = p.hotbar.clone().unwrap_or_default();
            h.resize(SLOTS, None);
            p.hotbar = Some(h);
        }
        p.hotbar.as_mut().expect("アイテムバー")
    }

    fn set_sel(&mut self, k: usize) {
        self.sel = k;
        push(PanelReq::SetSel(k));
    }

    fn return_held(&mut self, play: &mut PlayCtx) {
        if let Some((it, Some(o))) = self.held.take() {
            let hb = Self::hotbar(play);
            if hb[o].is_none() {
                hb[o] = Some(it);
            }
        }
        self.held = None;
    }

    fn pick(&mut self, play: &mut PlayCtx, it: Item) {
        self.return_held(play);
        self.held = Some((it, None));
    }

    fn click_slot(&mut self, play: &mut PlayCtx, k: usize) {
        let hb = Self::hotbar(play);
        match self.held.take() {
            None => {
                if let Some(cur) = hb[k].take() {
                    self.held = Some((cur, Some(k)));
                } else {
                    self.set_sel(k);
                }
            }
            Some((it, origin)) => {
                let prev = hb[k].replace(it);
                if let (Some(o), Some(p)) = (origin, prev) {
                    hb[o] = Some(p);
                }
                self.set_sel(k);
            }
        }
    }

    fn set_slot(&mut self, play: &mut PlayCtx, k: usize, it: Item) {
        let hb = Self::hotbar(play);
        if let Some(j) = hb.iter().position(|x| x.as_ref() == Some(&it)) {
            hb[j] = hb[k].clone();
        }
        hb[k] = Some(it);
        self.set_sel(k);
    }

    fn hovered(&self, play: &mut PlayCtx) -> Option<Item> {
        let (x, y) = self.mouse;
        if let Some((_, it)) = self.cells.iter().find(|(r, _)| inside(*r, x, y)) {
            return Some(it.clone());
        }
        let k = self.slots.iter().position(|r| inside(*r, x, y))?;
        Self::hotbar(play)[k].clone()
    }

    fn info_text(&self, play: &mut PlayCtx, it: Option<&Item>) -> String {
        let reg = play.world.registry.clone();
        let creative = play.world.creative();
        let mut lines = match it {
            Some(it) => item_details(&reg, it),
            None => vec!["アイテムにマウスを合わせると説明が出ます".to_string()],
        };
        if let (Some(it), false) = (it, creative) {
            let cost = play.world.item_cost(it);
            if !cost.is_empty() {
                lines.push(format!("費用: {}", reg.res_text(cost.iter(), "、")));
            }
        }
        if !creative {
            let t = reg.res_text(play.world.local_player().inventory.iter(), "、");
            lines.push(format!("所持資源: {}", if t.is_empty() { "なし".into() } else { t }));
        }
        lines.join("\n")
    }
}

fn on(f: impl Fn(&mut Inventory, &mut PlayCtx) + 'static) -> Act {
    Act::on(move |s: &mut Inventory, cx: &mut Cx<'_, PlayCtx>| {
        f(s, cx.app);
        cx.rebuild();
    })
}

impl Screen<PlayCtx> for Inventory {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        let reg = play.world.registry.clone();
        let hw = b.half_width() + 0.1;
        b.button("", 0.0, 0.0, hw * 2.0, 1.2, Btn::new().color(rgba(0.0, 0.0, 0.0, 0.55)).right(on(|s, p| s.return_held(p))),
                 on(|s, p| s.return_held(p)));
        quad(b, -0.66, 0.46, 0.66, -0.46, crate::client::ui::color::PANEL);
        t(b, "インベントリ", -0.63, 0.44, 0.032, WHITE);
        for (k, (tid, name)) in [("all", "すべて"), ("material", "素材"), ("device", "機器")].into_iter().enumerate() {
            bt(b, name, -0.2 + k as f64 * 0.13, 0.405, 0.12, 0.045, if tid == self.tab { rgb(0.3, 0.45, 0.65) } else { rgb(0.18, 0.2, 0.25) }, 0.019,
               on(move |s, _| {
                   s.tab = tid;
                   s.page = 0;
               }));
        }
        t(b, "クリックで持ち上げ → 下のアイテムバーの枠をクリックで入れる / マウスを合わせて 1〜9 キーでも入れられます", -0.63, 0.37, 0.0155, GREY);
        let items = self.items(play);
        let per = COLS * ROWS;
        let pages = items.len().div_ceil(per).max(1);
        self.page = self.page.min(pages - 1);
        let x0 = -((COLS - 1) as f64) / 2.0 * CW;
        let y0 = 0.26;
        let surv = !play.world.creative();
        self.cells.clear();
        for (k, it) in items.iter().skip(self.page * per).take(per).enumerate() {
            let x = x0 + (k % COLS) as f64 * CW;
            let y = y0 - (k / COLS) as f64 * CH;
            let it2 = it.clone();
            b.button("", x, y, CW - 0.01, CH - 0.01, Btn::new().color(rgb(0.13, 0.15, 0.2)), on(move |s, p| s.pick(p, it2.clone())));
            self.cells.push((crate::client::ui::draw::centered(x, y, CW - 0.01, CH - 0.01), it.clone()));
            let cost = if surv { play.world.item_cost(it) } else { Default::default() };
            let inv = &play.world.local_player().inventory;
            let ok = cost.iter().all(|(r, a)| inv.get(r).copied().unwrap_or(0.0) >= *a);
            if let Some(tex) = icons::item_texture(b.gfx, &reg, it.kind(), it.id(), 64) {
                let s = if surv { 0.064 } else { 0.075 };
                b.image(tex, x, y + if surv { 0.02 } else { 0.012 }, s, s, if ok { 1.0 } else { 0.35 });
            }
            let name = icons::item_name(&reg, it.kind(), it.id());
            ta(b, &super::short(&name, 7), x, y - if surv { 0.026 } else { 0.045 }, 0.0138, WHITE, (0.5, 0.5));
            if surv && !cost.is_empty() {
                let parts: Vec<String> = cost.iter().map(|(r, a)| format!("{}{}", reg.res_name(r), fmt_g(*a))).collect();
                ta(b, &super::short(&parts.join(" "), 12), x, y - 0.046, 0.0113, if ok { [0.75, 0.85, 0.75, 1.0] } else { [1.0, 0.45, 0.4, 1.0] }, (0.5, 0.5));
            }
        }
        if pages > 1 {
            bt(b, "◀", 0.42, 0.405, 0.05, 0.045, rgb(0.22, 0.32, 0.45), 0.022, on(|s, _| s.page = s.page.saturating_sub(1)));
            ta(b, &format!("{}/{}", self.page + 1, pages), 0.49, 0.405, 0.019, WHITE, (0.5, 0.5));
            bt(b, "▶", 0.56, 0.405, 0.05, 0.045, rgb(0.22, 0.32, 0.45), 0.022, on(|s, _| s.page += 1));
        }
        t(b, "アイテムバー（クリックで持ち上げ・入れ替え / 右クリックで外す）", -0.63, -0.278, 0.0155, GREY);
        let sw = 0.085;
        let hb = Self::hotbar(play).clone();
        self.slots.clear();
        for (k, h) in hb.iter().enumerate() {
            let x = (k as f64 - (SLOTS - 1) as f64 / 2.0) * (sw + 0.01);
            let y = -0.36;
            let col = if k == self.sel { rgb(0.55, 0.45, 0.15) } else { rgb(0.16, 0.18, 0.23) };
            b.button("", x, y, sw, sw, Btn::new().color(col).right(on(move |_, p| Self::hotbar(p)[k] = None)), on(move |s, p| s.click_slot(p, k)));
            self.slots.push(crate::client::ui::draw::centered(x, y, sw, sw));
            if let Some(it) = h {
                if let Some(tex) = icons::item_texture(b.gfx, &reg, it.kind(), it.id(), 64) {
                    b.image(tex, x, y, sw * 0.85, sw * 0.85, 1.0);
                }
            }
            t(b, &(k + 1).to_string(), x - sw / 2.0 + 0.006, y + sw / 2.0 - 0.004, 0.0138, WHITE);
        }
        for (k, label) in ["初期に戻す", "全部外す", "閉じる"].into_iter().enumerate() {
            let col = if k < 2 { rgb(0.3, 0.3, 0.33) } else { rgb(0.2, 0.45, 0.3) };
            let act = match k {
                0 => on(|s, p| {
                    s.held = None;
                    let reg = p.world.registry.clone();
                    let pl = p.world.local_player_mut();
                    pl.hotbar = None;
                    ensure_hotbar(pl, &reg);
                }),
                1 => on(|s, p| {
                    s.held = None;
                    p.world.local_player_mut().hotbar = Some(vec![None; SLOTS]);
                }),
                _ => Act::on(|_: &mut Inventory, cx: &mut Cx<'_, PlayCtx>| cx.close()),
            };
            bt(b, label, -0.45 + k as f64 * 0.45, -0.43, if k < 2 { 0.2 } else { 0.24 }, 0.042, col, 0.0175, act);
        }
        let it = self.hover.clone().or_else(|| self.held.as_ref().map(|h| h.0.clone()));
        let s = self.info_text(play, it.as_ref());
        self.info = Some(t(b, &s, -0.62, -0.165, 0.0175, GREY));
        self.info_key = s;
        // 持ち上げている物（マウスに付いてくる）
        if let Some((it, _)) = &self.held {
            if let Some(tex) = icons::item_texture(b.gfx, &reg, it.kind(), it.id(), 64) {
                b.image(tex, self.mouse.0, self.mouse.1, 0.075, 0.075, 1.0);
            }
        }
    }

    fn on_move(&mut self, cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64) {
        self.mouse = (x, y);
        let h = self.hovered(cx.app);
        if self.held.is_some() {
            self.hover = h;
            cx.rebuild();
            return;
        }
        if h != self.hover {
            self.hover = h;
            let it = self.hover.clone();
            let s = self.info_text(cx.app, it.as_ref());
            if let Some(id) = self.info {
                cx.set_text(id, &s);
            }
            self.info_key = s;
        }
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, _dt: f64) {
        // 所持資源が変わったら説明を書き直す
        if !cx.app.world.creative() {
            let it = self.hover.clone().or_else(|| self.held.as_ref().map(|h| h.0.clone()));
            let s = self.info_text(cx.app, it.as_ref());
            if let Some(id) = self.info {
                if s != self.info_key {
                    cx.set_text(id, &s);
                    self.info_key = s;
                }
            }
        }
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        // 閉じるのはボタンだけ（開いたキー・Esc では閉じない。A-43）
        if key.chars().count() == 1 && "123456789".contains(key) {
            let k = key.parse::<usize>().unwrap_or(1) - 1;
            let over_cell = self.cells.iter().any(|(r, _)| inside(*r, self.mouse.0, self.mouse.1));
            let mut it = if over_cell { self.hovered(cx.app) } else { None };
            if it.is_none() {
                if let Some((h, _)) = self.held.take() {
                    it = Some(h);
                }
            }
            if let Some(it) = it {
                self.set_slot(cx.app, k, it);
                cx.rebuild();
            }
        }
        true
    }

    fn on_close(&mut self, play: &mut PlayCtx) {
        self.return_held(play);
    }
}
