//! シナリオモード（画面側）：景色の箱を描く、目標の欄、セリフ（無線）、目標の目印、置く場所の光る枠、章の一覧（J）、
//! ムービー・エンドロール・選ぶ欄を開く。

use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use serde_json::json;

use crate::util::clock::Moment as Instant;
use crate::client::addon::{ClientAddon, ClientCx, ClientReq, Nearby};
use crate::client::gfx::{DynMesh, Gfx, ROOT};
use crate::client::ui::{half_width, Act, Btn, OvId, Overlay, Txt};
use crate::core::construct::Cell;
use crate::core::hooks::{Addon, Hit};
use crate::core::scenery::Scenery;
use crate::core::world::World;
use crate::mods::scene_view::{box_quads, quad_tris, SceneView};
use crate::util::v3::{self, cross, dot, norm, sub, V3};
use crate::util::{Val, ValExt};

use super::addon::{cell_world, StoryAddon};
use super::flow::Book;
use super::script::{self as sc, script};
use super::{sites, space};

/// 行の切れ目のよさ（a と b の間で切るとき。大きいほどよい。None は切ってはいけない所）
fn break_score(a: char, b: char) -> Option<f64> {
    let hira = |c: char| ('ぁ'..='ん').contains(&c);
    let kata = |c: char| ('ァ'..='ヶ').contains(&c) || c == 'ー';
    let kanji = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    if "、。，．！？」』）】…ーぁぃぅぇぉっゃゅょゎァィゥェォッャュョヶ々 　".contains(b) || "「『（【".contains(a) || (a.is_ascii_graphic() && b.is_ascii_graphic()) {
        return None;
    }
    Some(if "。！？」』）".contains(a) {
        8.0
    } else if a == ' ' && hira(b) {
        -1.0 // 「WASD で」の助詞を前の語から離さない
    } else if a == '、' || a == ' ' || "「『（".contains(b) {
        5.0
    } else if (kata(a) && kata(b)) || (kanji(a) && kanji(b)) {
        -6.0
    } else if hira(a) && !hira(b) {
        if "はがをにでともへてばのなよねやらけ".contains(a) { 4.0 } else { 2.0 }
    } else if hira(a) && hira(b) {
        if "をはがて".contains(a) { 0.0 } else { -2.5 }
    } else {
        -4.0
    })
}

/// 日本語の文を 1 行 n 文字までに折り返す。句読点の少ない文でも、助詞の後ろや漢字・かなの変わり目を選んで切る
pub fn wrap(text: &str, n: usize) -> String {
    let mut out: Vec<String> = vec![];
    for para in text.split('\n') {
        let mut c: Vec<char> = para.chars().collect();
        while c.len() > n {
            let at = (n.saturating_sub(9).max(1)..=n)
                .filter_map(|i| break_score(c[i - 1], c[i]).map(|s| (i, s - (n - i) as f64 * 0.7)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(n, |x| x.0);
            let rest = c.split_off(at);
            out.push(c.iter().collect::<String>().trim_end().to_string());
            c = rest;
        }
        out.push(c.into_iter().collect());
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_at_natural_places() {
        let mut all: Vec<&sc::Line> = vec![];
        for b in super::super::flow::BOOKS {
            let s = (b.script)();
            all.extend(s.chapters.iter().flat_map(|c| c.intro.iter().chain(&c.outro).chain(c.hints.values()).chain(c.events.values())));
            all.extend(s.choices.values().flat_map(|c| c.options.iter().flat_map(|o| &o.2)));
            all.extend(s.talk.values().flat_map(|c| c.values()).flat_map(|t| t.first.iter().chain(&t.wait).chain([&t.again])));
        }
        for (_, t) in all {
            let w = wrap(t, SAY_WRAP);
            assert_eq!(w.replace(['\n', ' '], ""), t.replace(' ', ""));
            let ls: Vec<&str> = w.split('\n').collect();
            assert!(ls.len() <= 6, "{w}");
            for (k, l) in ls.into_iter().enumerate() {
                assert!(l.chars().count() <= SAY_WRAP);
                assert!(k == 0 || !l.starts_with(|c| "、。！？」ーっょゃゅ".contains(c)), "{w}");
            }
        }
        let w = wrap("手足は WASD で動くよ", 7);
        assert_eq!(w, "手足は\nWASD で\n動くよ");
    }
}

/// 光る枠：構築物の id と、[(セル, 色)]
pub type Ghosts = Vec<(String, Vec<(Cell, [f32; 3])>)>;
/// 今の状態 `st` を読む関数（章の一覧に渡す）
pub type StateFn = fn(&World) -> Option<Val>;

/// 画面側から見た、ストーリーの 1 つの巻（ワールド側の拡張が実装する）
pub trait Host: Addon + Sized + 'static {
    const BOOK: &'static Book;
    /// 景色の触れる物：(目印の名前, 視線の先の説明, 近くのボタン)
    const TAGS: &'static [(&'static str, &'static str, &'static str)];
    /// 「使う」物：構築物のどこを見て E を押しても、その主な機器を使う（ビーコンの電池を見ていても起動する など）
    const PRIMARY: &'static [(&'static str, &'static str)];
    /// 目標 → 目印を付ける機器 (役, 機器の種類)
    const MARK_DEVICE: &'static [(&'static str, (&'static str, &'static str))];
    fn is_active(&self) -> bool;
    fn state(&self) -> &Val;
    fn scenes(&self) -> &Vec<Scenery>;
    fn tag_point(&self, tag: &str) -> Option<V3>;
    fn goal_ok(&self, id: &str) -> bool;
    fn goal_progress(&self, w: &World, id: &str) -> String;
    fn mark(&self, w: &World, key: &str) -> Option<V3>;
    fn device_at(&self, w: &World, role: &str, def: &str) -> Option<V3>;
    /// いま選ぶ欄を出すなら、その中身
    fn choice_now(&self) -> Option<&'static sc::Choice>;
    fn ghost_cells(&self, _w: &World) -> Ghosts {
        vec![]
    }
    /// construct に座っている間、後ろから映す構築物
    fn seat_target(&self, _w: &World, _construct: &str) -> Option<String> {
        None
    }
}

fn state_of<H: Host>(w: &World) -> Option<Val> {
    w.addon_ref::<H>(H::BOOK.id).map(|a| a.state().clone())
}

fn chapter_of(book: &Book, st: &Val) -> Option<&'static sc::Chapter> {
    let s = (book.script)();
    let ch = st.get("ch").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    if st.b("done", false) {
        return None;
    }
    s.chapters.get(ch)
}

impl Host for StoryAddon {
    const BOOK: &'static Book = &super::BOOK;
    const TAGS: &'static [(&'static str, &'static str, &'static str)] = &[("terminal", "古い端末（E で触れる）", "古い端末に触れる"),
        ("photo", "古い記録写真（E で見る）", "記録写真を見る"), ("record", "脱出ポッドの記録（E で見る）", "ポッドの記録を見る"),
        ("rocket", "発射台の乗り口（E でロケットに乗る）", "ロケットに乗る")];
    const PRIMARY: &'static [(&'static str, &'static str)] = &[("beacon", "computer"), ("console", "seat"), ("bike", "seat"), ("robot", "seat"),
        ("gate", "actuator")];
    const MARK_DEVICE: &'static [(&'static str, (&'static str, &'static str))] = &[("beacon", ("beacon", "computer")), ("door", ("crane", "computer")),
        ("trips", ("crane", "computer")), ("rod", ("task", "computer")), ("console", ("console", "seat")), ("ride", ("bike", "seat")),
        ("seat", ("ship", "seat"))];

    fn is_active(&self) -> bool {
        self.active
    }
    fn state(&self) -> &Val {
        &self.st
    }
    fn scenes(&self) -> &Vec<Scenery> {
        &self.scenes
    }
    fn tag_point(&self, tag: &str) -> Option<V3> {
        self.points.get(tag).copied()
    }
    fn goal_ok(&self, id: &str) -> bool {
        self.goal(id)
    }
    fn goal_progress(&self, w: &World, id: &str) -> String {
        self.progress(w, id)
    }
    fn mark(&self, w: &World, key: &str) -> Option<V3> {
        self.where_(w, key)
    }
    fn device_at(&self, w: &World, role: &str, def: &str) -> Option<V3> {
        self.devpos(w, role, Some(def), None)
    }
    /// 第12章のあと：ネムリの前で選ぶ
    fn choice_now(&self) -> Option<&'static sc::Choice> {
        (self.cid() == "robot" && self.goal("clash") && !self.flagb("choice")).then(|| &script().choice)
    }
    /// ドローンの操縦台に座っている間は、ドローンを後ろから映す
    fn seat_target(&self, w: &World, construct: &str) -> Option<String> {
        if self.st["ids"]["console"].as_str() != Some(construct) {
            return None;
        }
        self.con_id(w, "drone")
    }
    /// 光る枠を出す (構築物の id, [(セル, 色)])：修理の場所・切られた配管・推進モジュールの置き場
    fn ghost_cells(&self, w: &World) -> Ghosts {
        let (a, cid) = (self, self.cid());
        let isdev = |con: &crate::core::construct::Construct, cell: &Cell, def: &str| {
            con.index.get(cell).and_then(|&i| con.devs.get(i)).and_then(|d| d.as_ref()).map_or(false, |d| d.def == def)
        };
        if cid == "bike" || cid == "repair" {
            let Some(ship) = a.con(w, "ship") else { return vec![] };
            let mut cells: Vec<(Cell, [f32; 3])> = sites::SHIP_HOLES.iter().filter(|h| !ship.index.contains_key(*h)).map(|h| (*h, [0.3, 0.95, 1.0])).collect();
            for h in sites::SHIP_THRUSTERS {
                if !isdev(ship, &h, "thruster") {
                    cells.push((h, [1.0, 0.6, 0.15]));
                }
            }
            let mut groups = vec![(ship.id.clone(), cells)];
            if cid == "repair" {
                if let Some(cart) = a.con(w, "cart") {
                    let hose = sites::HOSE.iter().filter(|h| !cart.index.contains_key(*h)).map(|h| (*h, [0.95, 0.9, 0.3])).collect();
                    groups.push((cart.id.clone(), hose));
                }
            }
            return groups;
        }
        if cid == "factory" && a.st["flags"].b("pipe_cut", false) {
            if let Some(fac) = a.con(w, "factory") {
                if !fac.index.contains_key(&sites::FACTORY_CUT) {
                    return vec![(fac.id.clone(), vec![(sites::FACTORY_CUT, [1.0, 0.75, 0.25])])];
                }
            }
        }
        if cid == "reaccel" {
            if let Some(unit) = a.con(w, "unit") {
                let cells = space::UNIT_SLOTS.iter().filter(|h| !isdev(unit, h, "rocket_module")).map(|h| (*h, [0.4, 1.0, 0.7])).collect();
                return vec![(unit.id.clone(), cells)];
            }
        }
        vec![]
    }
}

/// セリフの欄：1 行の文字数・1 行の高さ・欄の下の端
const SAY_WRAP: usize = 40;
const SAY_LINE: f64 = 0.0256;
const SAY_Y0: f64 = -0.2925;
/// 章の始めの文字カット（画面いっぱいの 1 枚）を出す秒数
const CARD_T: f64 = 1.1;

/// ムービー・エンドロールを流しているか（画面が閉じたら None に戻す）
pub type Playing = Rc<RefCell<Option<String>>>;

/// 画面側（H：どの巻か）
pub struct StoryClient<H: Host = StoryAddon> {
    host: PhantomData<H>,
    active: bool,
    views: Vec<SceneView>,
    goal_bg: Option<OvId>,
    goal_title: Option<OvId>,
    goal_text: Option<OvId>,
    goal_txt: String,
    goal_t: f64,
    say: Vec<OvId>,
    say_name: Option<OvId>,
    say_text: Option<OvId>,
    say_on: bool,
    say_h: f64,
    card: Vec<OvId>,
    card_on: bool,
    /// いま出しているセリフ（番号, 話す人, 文）と出した時刻
    line: Option<(i64, String, String)>,
    line_t: Instant,
    marker: Vec<OvId>,
    marker_text: Option<OvId>,
    marker_on: bool,
    ghost: Option<DynMesh>,
    ghost_n: i64,
    t0: Instant,
    movie: Playing,
    credits: Playing,
    choice: Playing,
}

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    make::<StoryAddon>(cx)
}

/// 巻 H の画面側を作る
pub fn make<H: Host>(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    let mut s = StoryClient::<H> { host: PhantomData, active: false, views: vec![], goal_bg: None, goal_title: None, goal_text: None, goal_txt: String::new(), goal_t: 1.0,
                              say: vec![], say_name: None, say_text: None, say_on: true, say_h: 0.0, card: vec![], card_on: true, line: None, line_t: Instant::now(), marker: vec![],
                              marker_text: None, marker_on: true, ghost: None, ghost_n: -1, t0: Instant::now(), movie: Rc::new(RefCell::new(None)),
                              credits: Rc::new(RefCell::new(None)), choice: Rc::new(RefCell::new(None)) };
    let scenes = cx.play.world.addon_ref::<H>(H::BOOK.id).filter(|a| a.is_active()).map(|a| a.scenes().clone());
    let Some(scenes) = scenes else { return Ok(Box::new(s)) };
    s.active = true;
    for sc in &scenes {
        s.views.push(SceneView::new(cx.gfx, ROOT, sc));
    }
    s.build_hud(cx.gfx, cx.hud);
    let mut g = cx.gfx.dyn_mesh(ROOT);
    cx.gfx.set_blend(g.node, true);
    cx.gfx.set_depth_write(g.node, false);
    cx.gfx.set_bin(g.node, 10);
    let _ = g.set(cx.gfx, &[], Some(&[]));
    s.ghost = Some(g);
    Ok(Box::new(s))
}

fn open_panel_act<H: Host>() -> Act {
    let f: Rc<dyn Fn(&mut ClientCx<'_>)> = Rc::new(|cx: &mut ClientCx<'_>| {
        cx.reqs.push(ClientReq::Open(Box::new(super::panel::StoryPanel::new(H::BOOK, state_of::<H>))));
    });
    Act::new(f)
}

fn rgb(r: f32, g: f32, b: f32) -> [f32; 4] {
    [r, g, b, 1.0]
}

impl<H: Host> StoryClient<H> {
    fn build_hud(&mut self, gfx: &mut Gfx, hud: &mut Overlay) {
        let hw = half_width(gfx);
        // 目標の欄（左上、状態の表示の下）
        let (x0, y0) = (-hw + 0.012, 0.5 - 0.155);
        let bg = [0.02, 0.05, 0.1, 0.62];
        self.goal_bg = Some(hud.button(gfx, "", x0 + 0.31, y0 - 0.1, 0.62, 0.2, Btn { color: bg, ..Default::default() }, open_panel_act::<H>()));
        self.goal_title = Some(hud.label(gfx, "", x0 + 0.012, y0 - 0.012, Txt::scale(0.78).origin(-0.5, 0.5).color(rgb(0.5, 0.95, 1.0))));
        self.goal_text = Some(hud.label(gfx, "", x0 + 0.012, y0 - 0.045, Txt::scale(0.68).origin(-0.5, 0.5)));
        // 無線のセリフ（画面の下の真ん中）
        self.say.push(hud.panel(gfx, [-0.5, SAY_Y0, 0.5, SAY_Y0 + 0.1], [0.02, 0.04, 0.08, 0.82]));
        self.say.push(hud.panel(gfx, [-0.5, SAY_Y0, -0.494, SAY_Y0 + 0.1], rgb(0.3, 0.9, 1.0)));
        let n = hud.label(gfx, "", -0.48, -0.011, Txt::scale(0.72).origin(-0.5, 0.5).color(rgb(0.45, 0.95, 1.0)));
        let t = hud.label(gfx, "", -0.48, -0.043, Txt::scale(0.78).origin(-0.5, 0.5));
        self.say.push(n);
        self.say.push(t);
        self.say_name = Some(n);
        self.say_text = Some(t);
        // 章の始めの文字カット：背景の色だけに大きな文字（黒と赤を章ごとに交代）
        self.card.push(hud.panel(gfx, [-hw - 0.1, -0.6, hw + 0.1, 0.6], rgb(0.0, 0.0, 0.0)));
        self.card.push(hud.label(gfx, "", 0.0, 0.03, Txt::scale(6.0).origin(0.0, 0.0)));
        self.card.push(hud.label(gfx, "", 0.0, -0.2, Txt::scale(1.1).origin(0.0, 0.0)));
        self.show_card(gfx, hud, false);
        // 目標の目印（ひし形）
        let d = |r: f64| vec![[0.0, r], [r, 0.0], [0.0, -r], [-r, 0.0], [0.0, r], [r, 0.0]];
        let dia = |r: f64| -> Vec<[f64; 2]> {
            let p = d(r);
            vec![p[0], p[1], p[2], p[0], p[2], p[3]]
        };
        self.marker.push(hud.tris(gfx, &dia(0.017), rgb(1.0, 0.8, 0.15)));
        self.marker.push(hud.tris(gfx, &dia(0.0085), rgb(0.1, 0.1, 0.1)));
        let mt = hud.label(gfx, "", 0.0, -0.02, Txt::scale(0.68).origin(0.0, 0.5).color(rgb(1.0, 0.9, 0.5)));
        self.marker.push(mt);
        self.marker_text = Some(mt);
        self.show_say(gfx, hud, false);
        self.show_marker(gfx, hud, false);
    }

    fn show_say(&mut self, gfx: &mut Gfx, hud: &mut Overlay, on: bool) {
        if self.say_on != on {
            self.say_on = on;
            for id in &self.say {
                hud.show(gfx, *id, on);
            }
        }
    }

    fn show_card(&mut self, gfx: &mut Gfx, hud: &mut Overlay, on: bool) {
        if self.card_on != on {
            self.card_on = on;
            for id in &self.card {
                hud.show(gfx, *id, on);
            }
        }
    }

    fn show_marker(&mut self, gfx: &mut Gfx, hud: &mut Overlay, on: bool) {
        if self.marker_on != on {
            self.marker_on = on;
            for id in &self.marker {
                hud.show(gfx, *id, on);
            }
        }
    }

    fn chapter(st: &Val) -> Option<&'static sc::Chapter> {
        chapter_of(H::BOOK, st)
    }

    /// 今の目標の目印の場所と、目標の文
    fn target(a: &H, w: &World) -> (Option<V3>, String) {
        let Some(c) = Self::chapter(a.state()) else { return (None, String::new()) };
        for g in &c.goals {
            if a.goal_ok(&g.id) {
                continue;
            }
            // 目印は「触る機器」の上に（構築物の重心は何もない所のことがある）
            let mut p = H::MARK_DEVICE.iter().find(|(k, _)| *k == g.id).and_then(|(_, (r, d))| a.device_at(w, r, d));
            if p.is_none() {
                p = g.mark.as_deref().and_then(|k| a.mark(w, k));
            }
            return (p, g.text.split('（').next().unwrap_or("").to_string());
        }
        (None, String::new())
    }

    fn update_movies(&mut self, cx: &mut ClientCx<'_>, st: &Val) {
        // まだ流していないムービーがあれば流す（ほかの画面を開いていない時）
        if self.movie.borrow().is_some() || cx.play.ui_open || cx.play.camera_mode {
            return;
        }
        let Some(name) = st["movies"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()) else { return };
        *self.movie.borrow_mut() = Some(name.to_string());
        cx.reqs.push(ClientReq::Open(Box::new(super::movie::MoviePlayer::new(H::BOOK, name, self.movie.clone()))));
    }

    fn update_choice(&mut self, cx: &mut ClientCx<'_>, st: &Val) {
        // 物語の中で選ぶ欄（ムービーのあと・ほかの画面を開いていない時）
        let busy = self.choice.borrow().is_some() || self.movie.borrow().is_some();
        if busy || st["movies"].as_array().map_or(false, |a| !a.is_empty()) || cx.play.ui_open || cx.play.camera_mode {
            return;
        }
        let Some(c) = cx.play.world.addon_ref::<H>(H::BOOK.id).and_then(|a| a.choice_now()) else { return };
        *self.choice.borrow_mut() = Some("choice".into());
        cx.reqs.push(ClientReq::Open(Box::new(super::choice::ChoicePanel::new(H::BOOK.id, c, self.choice.clone()))));
    }

    fn update_credits(&mut self, cx: &mut ClientCx<'_>, st: &Val) {
        // 軌道に乗ったら（st["credits"]）エンドロールを流し、終わったらワールドの選択（メニュー）へ戻る
        if self.credits.borrow().is_some() || !st.b("credits", false) || st["movies"].as_array().map_or(false, |a| !a.is_empty())
            || self.movie.borrow().is_some() {
            return;
        }
        if cx.play.camera_mode {
            cx.reqs.push(ClientReq::ExitCamera);
            return;
        }
        if cx.play.ui_open {
            return;
        }
        *self.credits.borrow_mut() = Some("credits".into());
        cx.reqs.push(ClientReq::Open(Box::new(super::credits::CreditsRoll::new(cx.gfx, H::BOOK, self.credits.clone()))));
    }

    fn update_goals(&mut self, cx: &mut ClientCx<'_>, dt: f64) {
        self.goal_t += dt;
        if self.goal_t < 0.25 {
            return;
        }
        self.goal_t = 0.0;
        let (title, mut lines) = {
            let w = &cx.play.world;
            let Some(a) = w.addon_ref::<H>(H::BOOK.id) else { return };
            match Self::chapter(a.state()) {
                None => ("シナリオ クリア！".to_string(), (H::BOOK.script)().free_play.iter().skip(1).cloned().collect::<Vec<_>>()),
                Some(c) => {
                    let lines = c.goals.iter().map(|g| {
                        let done = a.goal_ok(&g.id);
                        let pr = if done { String::new() } else { a.goal_progress(w, &g.id) };
                        format!("{}{}{}", if done { "■ " } else { "□ " }, wrap(&g.text, 26).replace('\n', "\n　 "),
                                if pr.is_empty() { String::new() } else { format!("  {pr}") })
                    }).collect();
                    (c.title.clone(), lines)
                }
            }
        };
        lines.push("J（またはここを押す）：章の一覧".into());
        let txt = lines.join("\n");
        if txt == self.goal_txt {
            return;
        }
        self.goal_txt = txt.clone();
        let (Some(bg), Some(ti), Some(te)) = (self.goal_bg, self.goal_title, self.goal_text) else { return };
        cx.hud.set_text(cx.gfx, ti, &title);
        cx.hud.set_text(cx.gfx, te, &txt);
        let n = txt.matches('\n').count() + 1;
        let h = 0.058 + n as f64 * 0.0215;
        let hw = half_width(cx.gfx);
        let (x0, y0) = (-hw + 0.012, 0.5 - 0.155);
        cx.hud.set_rect(cx.gfx, bg, [x0, y0 - h, x0 + 0.62, y0]);
    }

    fn update_say(&mut self, cx: &mut ClientCx<'_>) {
        // ムービーの間は次のセリフへ進まない（終わってから出す）
        if self.movie.borrow().is_some() {
            self.show_say(cx.gfx, cx.hud, false);
            self.show_card(cx.gfx, cx.hud, false);
            return;
        }
        let last = {
            let w = &cx.play.world;
            let Some(a) = w.addon_ref::<H>(H::BOOK.id) else { return };
            let t = w.time;
            a.state()["log"].as_array().and_then(|l| l.iter().filter(|x| x[3].as_f64().unwrap_or(0.0) <= t).last().cloned())
        };
        let Some(last) = last else {
            self.show_say(cx.gfx, cx.hud, false);
            return;
        };
        let n = last[0].as_i64().unwrap_or(0);
        if self.line.as_ref().map_or(true, |l| l.0 != n) {
            self.line = Some((n, last[1].as_str().unwrap_or("").into(), last[2].as_str().unwrap_or("").into()));
            self.line_t = Instant::now();
        }
        let Some((_, who, text)) = self.line.clone() else { return };
        let age = self.line_t.elapsed().as_secs_f64();
        // 章の題名は、画面いっぱいの文字カットで
        if let Some(title) = text.strip_prefix("―― ").and_then(|t| t.strip_suffix(" ――")).filter(|_| who == sc::SYS) {
            self.show_say(cx.gfx, cx.hud, false);
            let on = age < CARD_T && !cx.play.camera_mode;
            if on && !self.card_on {
                let (num, name) = title.split_once('　').unwrap_or(("", title));
                let k = (H::BOOK.script)().chapters.iter().position(|c| c.title == title).unwrap_or(0);
                let (bg, fg) = if k % 2 == 0 { (rgb(0.01, 0.01, 0.015), rgb(0.95, 0.94, 0.9)) } else { (rgb(0.72, 0.03, 0.05), rgb(0.02, 0.02, 0.02)) };
                cx.hud.set_text(cx.gfx, self.card[1], name);
                cx.hud.set_text(cx.gfx, self.card[2], num);
                cx.hud.set_color(cx.gfx, self.card[0], bg);
                cx.hud.set_color(cx.gfx, self.card[1], fg);
                cx.hud.set_color(cx.gfx, self.card[2], fg);
            }
            self.show_card(cx.gfx, cx.hud, on);
            return;
        }
        self.show_card(cx.gfx, cx.hud, false);
        let show_for = super::addon::voice_time(&who, &text).map_or(3.5 + text.chars().count() as f64 * 0.09, |t| t + 0.8);
        if age > show_for {
            self.show_say(cx.gfx, cx.hud, false);
            return;
        }
        self.show_say(cx.gfx, cx.hud, true);
        let k = (age * 40.0) as usize + 1; // 1 文字ずつ出す
        let full = wrap(&text, SAY_WRAP);
        let shown: String = full.chars().take(k).collect();
        // 欄の高さは文の行数に合わせる（下の端はそのままで、上へ伸びる）
        let h = 0.058 + (full.matches('\n').count() + 1) as f64 * SAY_LINE;
        if h != self.say_h {
            self.say_h = h;
            cx.hud.set_rect(cx.gfx, self.say[0], [-0.5, SAY_Y0, 0.5, SAY_Y0 + h]);
            cx.hud.set_rect(cx.gfx, self.say[1], [-0.5, SAY_Y0, -0.494, SAY_Y0 + h]);
            cx.hud.set_pos(cx.gfx, self.say[2], 0.0, SAY_Y0 + h);
            cx.hud.set_pos(cx.gfx, self.say[3], 0.0, SAY_Y0 + h);
        }
        let name = if (H::BOOK.script)().radio.contains(&who) { format!("【無線】{who}") } else { who };
        if let (Some(nm), Some(tx)) = (self.say_name, self.say_text) {
            cx.hud.set_text(cx.gfx, nm, &name);
            cx.hud.set_text(cx.gfx, tx, &shown);
        }
    }

    fn update_marker(&mut self, cx: &mut ClientCx<'_>) {
        let (target, label) = {
            let w = &cx.play.world;
            let Some(a) = w.addon_ref::<H>(H::BOOK.id) else { return };
            Self::target(&a, w)
        };
        let Some(target) = target else {
            self.show_marker(cx.gfx, cx.hud, false);
            return;
        };
        let rel = sub(target, cx.origin);
        let dist = norm(rel);
        if dist < 2.5 || cx.play.camera_mode {
            self.show_marker(cx.gfx, cx.hud, false);
            return;
        }
        self.show_marker(cx.gfx, cx.hud, true);
        let look = cx.cam_fwd;
        let right = v3::unit_or(cross(cx.cam_up, look), [1.0, 0.0, 0.0]);
        let upo = cross(look, right);
        let (xc, yc, zc) = (dot(rel, right), dot(rel, upo), dot(rel, look));
        let (sw, sh) = (cx.screen.0.max(1) as f64, cx.screen.1.max(1) as f64);
        let aspect = sw / sh;
        let hfov = cx.play.cfg.get("graphics").map_or(80.0, |g| g.f("fov", 80.0)).to_radians();
        let tx = (hfov / 2.0).tan();
        let ty = tx / aspect;
        let mut inside = false;
        let (mut fx, mut fy) = (0.0, 0.0);
        if zc > 0.1 {
            fx = xc / zc / tx;
            fy = yc / zc / ty;
            inside = fx.abs() <= 0.95 && fy.abs() <= 0.9;
        }
        let dtxt = if dist >= 1000.0 { format!("{:.1} km", dist / 1000.0) } else { format!("{dist:.0} m") };
        let (x, y, arrow) = if inside {
            (fx * aspect / 2.0, fy * 0.5, "")
        } else {
            let (mut dx, mut dy) = if xc.abs() + yc.abs() > 1e-6 { (xc, yc) } else { (1.0, 0.0) };
            let l = (dx * dx + dy * dy).sqrt().max(1e-9);
            dx /= l;
            dy /= l;
            let (hx, hy) = (aspect / 2.0 - 0.12, 0.5 - 0.1);
            let k = (hx / dx.abs().max(1e-9)).min(hy / dy.abs().max(1e-9));
            let arrow = if dx.abs() >= dy.abs() { if dx < 0.0 { "◀ " } else { "▶ " } } else if dy > 0.0 { "▲ " } else { "▼ " };
            (dx * k, (dy * k).max(-0.33), arrow)
        };
        for id in &self.marker {
            cx.hud.set_pos(cx.gfx, *id, x, y);
        }
        if let Some(mt) = self.marker_text {
            cx.hud.set_text(cx.gfx, mt, &format!("{arrow}{label}\n{dtxt}"));
        }
    }

    /// 光る枠：なくなった外壁（水色）・推進機（橙）・切られた配管（黄）・推進モジュール（緑）の場所
    fn update_ghost(&mut self, cx: &mut ClientCx<'_>) {
        let boxes: Vec<(V3, [[f64; 3]; 3], f64, [f32; 3])> = {
            let w = &cx.play.world;
            let Some(a) = w.addon_ref::<H>(H::BOOK.id) else { return };
            let mut out = vec![];
            for (id, cells) in a.ghost_cells(w) {
                let Some(c) = w.constructs.get(&id) else { continue };
                let (r, _) = c.rigid_fit(None);
                let rt = v3::transpose(&r);
                for (cell, col) in cells {
                    out.push((sub(cell_world(c, cell), cx.origin), rt, c.size, col));
                }
            }
            out
        };
        let Some(g) = self.ghost.as_mut() else { return };
        if boxes.is_empty() {
            if self.ghost_n != 0 {
                let _ = g.set(cx.gfx, &[], Some(&[]));
                self.ghost_n = 0;
            }
            return;
        }
        let alpha = (0.28 + 0.18 * (self.t0.elapsed().as_secs_f64() * 4.0).sin()) as f32;
        let mut v: Vec<f32> = Vec::with_capacity(boxes.len() * 24 * 12);
        for (c, a, size, col) in &boxes {
            let e = [size * 0.5; 3];
            let (vq, _) = box_quads(*c, a, e); // 目印：光る物なので法線は 0
            for f in 0..6 {
                for q in 0..4 {
                    let p = vq[f][q];
                    v.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, 0.0, 0.0, 0.0, col[0], col[1], col[2], alpha, 0.0, 0.0]);
                }
            }
        }
        let n = boxes.len() as i64;
        if n != self.ghost_n {
            let t = quad_tris(boxes.len() * 6);
            let _ = g.set(cx.gfx, &v, Some(&t));
            self.ghost_n = n;
        } else {
            let _ = g.set(cx.gfx, &v, None);
        }
    }

    /// 構築物のどこを見て E を押しても、その主な機器を使う
    fn primary_hit(a: &H, w: &World, hit: &Hit) -> Option<Hit> {
        if hit.kind != "voxel" {
            return None;
        }
        let cid = hit.construct.as_deref()?;
        let (_, want) = H::PRIMARY.iter().find(|(r, _)| a.state()["ids"][*r].as_str() == Some(cid))?;
        let c = w.constructs.get(cid)?;
        if c.devs.get(hit.index).and_then(|d| d.as_ref()).map_or(false, |d| d.def == *want) {
            return None; // もうその機器を見ている
        }
        let i = c.devs.iter().position(|x| x.as_ref().map_or(false, |x| x.def == *want))?;
        let mut h = hit.clone();
        h.index = i;
        h.face = 2;
        h.point = c.voxel_center(i);
        Some(h)
    }
}

impl<H: Host> StoryClient<H> {
    /// いま出しているセリフ（番号, 話す人, 文）と、流しているムービーの名前（録画の声合わせ用）
    pub fn now_playing(&self) -> (Option<&(i64, String, String)>, Option<String>) {
        (self.line.as_ref(), self.movie.borrow().clone())
    }
    /// エンドロール・選ぶ欄を出しているか
    pub fn overlays(&self) -> (bool, bool) {
        (self.credits.borrow().is_some(), self.choice.borrow().is_some())
    }
    /// 今の目標の場所と名前
    pub fn goal_mark(&self, w: &World) -> (Option<V3>, String) {
        w.addon_ref::<H>(H::BOOK.id).map_or((None, String::new()), |a| Self::target(&a, w))
    }
}

fn tag_of(hit: &Hit) -> Option<&str> {
    hit.extra.get("tag").and_then(|t| t.as_str()).filter(|t| !t.is_empty())
}

impl<H: Host> ClientAddon for StoryClient<H> {
    fn name(&self) -> &str {
        H::BOOK.id
    }
    fn help_text(&self) -> &str {
        if self.active { "J シナリオ（章の一覧・ムービー・やり直し）" } else { "" }
    }
    crate::client_any!();

    /// 章ごとの BGM（ムービーの間はムービーの曲、エンドロールは歓喜の歌）
    fn bgm(&mut self, cx: &ClientCx<'_>) -> Option<(String, f64)> {
        if !self.active {
            return None;
        }
        let a = cx.play.world.addon_ref::<H>(H::BOOK.id)?;
        let s = (H::BOOK.script)();
        if a.state().b("credits", false) {
            return Some(s.bgm_credits.clone());
        }
        let c = Self::chapter(a.state())?;
        s.bgm_chapters.get(&c.id).cloned()
    }

    fn on_key(&mut self, cx: &mut ClientCx<'_>, key: &str) -> bool {
        if !self.active {
            return false;
        }
        let k = cx.play.cfg.get("controls").map_or("j".to_string(), |c| c.s("story_menu", "j").to_string());
        if key == k {
            cx.reqs.push(ClientReq::Open(Box::new(super::panel::StoryPanel::new(H::BOOK, state_of::<H>))));
            return true;
        }
        false
    }

    fn aim(&mut self, _cx: &ClientCx<'_>, hit: &Hit) -> Option<(String, bool)> {
        if !self.active || hit.kind != H::BOOK.id {
            return None;
        }
        let tag = tag_of(hit).unwrap_or("");
        match H::TAGS.iter().find(|(t, _, _)| *t == tag) {
            Some((_, s, _)) => Some((s.to_string(), false)),
            None => Some((String::new(), true)),
        }
    }

    /// 今の目標の機器（目印の所にある物）を、近くのボタンのいちばん上に
    fn nearby_priority(&self, cx: &ClientCx<'_>, hit: &Hit) -> f64 {
        if !self.active {
            return 0.0;
        }
        let w = &cx.play.world;
        let Some(a) = w.addon_ref::<H>(H::BOOK.id) else { return 0.0 };
        match Self::target(&a, w).0 {
            // 目標の機器に近い物ほど先（となりの操縦席が、目標の航法コンピューターより先に選ばれていた。X-104）
            Some(g) if v3::dist(g, hit.point) < 0.8 => -10.0 + v3::dist(g, hit.point),
            _ => 0.0,
        }
    }

    /// 操縦台に座っている間は、操っている物を後ろから映す（巻が決める）
    fn seat_camera(&mut self, cx: &ClientCx<'_>, construct: &str) -> Option<String> {
        if !self.active {
            return None;
        }
        let w = &cx.play.world;
        w.addon_ref::<H>(H::BOOK.id)?.seat_target(w, construct)
    }

    fn interact(&mut self, cx: &mut ClientCx<'_>, hit: &Hit) -> bool {
        if !self.active {
            return false;
        }
        let ph = {
            let w = &cx.play.world;
            let Some(a) = w.addon_ref::<H>(H::BOOK.id) else { return false };
            Self::primary_hit(&a, w, hit)
        };
        if let Some(h) = ph {
            cx.play.world.interact(Some(&h));
            return true;
        }
        if hit.kind != H::BOOK.id {
            return false;
        }
        let Some(tag) = tag_of(hit).map(String::from) else { return false };
        let w = &mut cx.play.world;
        if let Some(Val::String(m)) = w.call_addon(H::BOOK.id, "talk", &[json!(tag)]) {
            w.message(&m);
        }
        true
    }

    fn nearby(&mut self, cx: &ClientCx<'_>, pos: V3, radius: f64) -> Vec<Nearby> {
        if !self.active {
            return vec![];
        }
        let Some(a) = cx.play.world.addon_ref::<H>(H::BOOK.id) else { return vec![] };
        let mut out = vec![];
        for (tag, _, label) in H::TAGS {
            let Some(p) = a.tag_point(tag) else { continue };
            let d = v3::dist(pos, p);
            if d <= radius.max(3.0) {
                let hit = Hit { kind: H::BOOK.id.into(), point: p, extra: json!({"tag": tag}), ..Default::default() };
                out.push(Nearby { label: (*label).into(), hit, kind: "e".into(), dist: d, icon: "interact".into() });
            }
        }
        out
    }

    fn on_photo(&mut self, cx: &mut ClientCx<'_>, _path: &str) {
        if self.active {
            cx.play.world.call_addon(H::BOOK.id, "photo_taken", &[]);
        }
    }

    fn on_camera(&mut self, cx: &mut ClientCx<'_>, on: bool) {
        if self.active {
            cx.play.world.call_addon(H::BOOK.id, "posing", &[json!(on)]);
        }
    }

    fn update(&mut self, cx: &mut ClientCx<'_>, dt: f64, _far: f64) {
        if !self.active {
            return;
        }
        let t = self.t0.elapsed().as_secs_f64();
        let st = {
            let Some(a) = cx.play.world.addon_ref::<H>(H::BOOK.id) else { return };
            for (v, s) in self.views.iter_mut().zip(a.scenes().iter()) {
                v.update(cx.gfx, s, cx.origin, a.state().b("lights", false), t);
            }
            a.state().clone()
        };
        self.update_movies(cx, &st);
        self.update_choice(cx, &st);
        self.update_credits(cx, &st);
        self.update_goals(cx, dt);
        self.update_say(cx);
        self.update_marker(cx);
        self.update_ghost(cx);
    }

    fn destroy(&mut self, gfx: &mut Gfx, _hud: &mut Overlay) {
        for v in self.views.iter_mut() {
            v.remove(gfx);
        }
        self.views.clear();
        if let Some(g) = self.ghost.take() {
            g.remove(gfx);
        }
    }
}
