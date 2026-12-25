//! 画面のボタン（タッチ・マウスで押せる操作）と、仮想ジョイスティック（前の touch_ui）。
//!
//! - 右上：メニュー・持ち物・マップなどの小さなボタン（いつも出ている）
//! - 右の中ほど：近くにある、触れるもの（操縦席・コンピューター・お店・NPC など）の札（近づくと出る）
//! - 右下：ジャンプ・掘る・置くなどの操作ボタン（操縦席では「降りる」と、機器に割り当てたキー）。タッチの操作のときだけ
//! - 左下：仮想ジョイスティック（タッチの操作のとき）。画面のほかの所をなぞると視点が回る。
//!   タップで触った物を使う（使えなければ置く）、長押しで壊す・掘る
//!
//! 指（タッチ）か、カーソルが出ているときのマウスの左ボタン（1 本の指）で押す。
//! キーボード・マウスで遊ぶときは、Alt を押している間カーソルが出るので、ボタンをクリックできる。
//! 押した結果は [`TouchReq`] で遊ぶ画面に返す。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::SystemTime;

use crate::client::addon::Nearby;
use crate::client::gfx::{Gfx, Rgba};
use crate::client::icons;
use crate::client::panels;
use crate::client::ui::draw::centered;
use crate::client::ui::{half_width, OvId, Overlay, Txt};
use crate::core::world::World;
use crate::util::{Val, ValExt};

/// 右上のボタンの半径（画面の高さ = 1）
pub const SMALL: f64 = 0.034;
pub const BIG: f64 = 0.058;
pub const MID: f64 = 0.046;
/// ジョイスティックの半径
pub const STICK_R: f64 = 0.11;
/// この秒数より長く、指を動かさずに触っていると長押し
pub const HOLD_TIME: f64 = 0.45;
/// これより短く離せばタップ
pub const TAP_TIME: f64 = 0.3;
/// これより動いたら、なぞる（視点）
pub const MOVE_TOL: f64 = 0.012;
/// 長押しのくり返しの間隔
pub const REPEAT: f64 = 0.22;

/// 押した結果（遊ぶ画面がする）
#[derive(Clone)]
pub enum TouchReq {
    /// キーを押した（設定のキーの名前に直した物）
    Key(String),
    Camera,
    /// 操縦席から降りる
    Exit,
    /// 見ている機器の設定
    Editor,
    /// 掘る・壊す（左クリックと同じ）
    Remove,
    /// 置く（右クリックと同じ）
    Place,
    /// 狙っているブロックを塗る
    Paint,
    /// 近くの物（true：設定を開く）
    Target(Nearby, bool),
    /// 画面の (x, y) を触った："tap"（使う／置く）・"hold"（長押し：壊す・掘る）
    World(&'static str, f64, f64),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Tap,
    Hold,
    Repeat,
}

#[derive(Clone)]
enum Do {
    /// 設定の操作の名前（キーに直して押す）
    Cfg(&'static str),
    /// そのままのキー
    Raw(&'static str),
    Camera,
    Exit,
    Editor,
    Remove,
    Place,
    Paint,
    None,
}

struct Btn {
    id: String,
    r: f64,
    kind: Kind,
    /// 押している間押したことにする操作（Hold）
    key: Option<String>,
    on_tap: Do,
    /// 押したときにキーの出来事も送る（操縦席のキー）
    press_key: bool,
    label: String,
    x: f64,
    y: f64,
    visible: bool,
    img: OvId,
    text: OvId,
}

impl Btn {
    fn hit(&self, x: f64, y: f64) -> bool {
        self.visible && (x - self.x).powi(2) + (y - self.y).powi(2) <= (self.r * 1.15).powi(2)
    }
}

/// 近くの物の札
struct Pill {
    bg: OvId,
    icon: Option<(OvId, String)>,
    text: OvId,
    gear_bg: OvId,
    gear: OvId,
    target: Option<Nearby>,
    shown: bool,
    gear_on: bool,
    x: f64,
    y: f64,
    txt: String,
}
const PILL_W: f64 = 0.34;
const PILL_H: f64 = 0.052;

impl Pill {
    /// 押した所："main"（使う）・"gear"（設定）
    fn hit(&self, x: f64, y: f64) -> Option<bool> {
        if !self.shown || (y - self.y).abs() > PILL_H / 2.0 {
            return None;
        }
        if (x - self.x).abs() <= PILL_W / 2.0 {
            return Some(false);
        }
        let gx = self.x + PILL_W / 2.0 + PILL_H * 0.55;
        if self.gear_on && (x - gx).abs() <= PILL_H / 2.0 {
            return Some(true);
        }
        None
    }
}

/// 指が何に使われているか
enum Own {
    /// ボタン（どの欄の何番目, 押した時刻, 次にくり返す時刻, くり返したか）
    Btn(BtnRef, f64, f64, bool),
    Pill(Option<Nearby>, bool),
    Stick,
    /// なぞる（前の位置, 触り始めの位置, 触り始めの時刻, 動いたか, 次の長押しの時刻, 長押しをしたか）
    Look([f64; 2], [f64; 2], f64, bool, f64, bool),
}

#[derive(Clone, Copy, PartialEq)]
enum BtnRef {
    Top(usize),
    Act(usize),
    Seat(usize),
}

/// キーの短い名前（ボタンの文字）
pub fn key_name_s(k: &str) -> String {
    match k {
        "" => String::new(),
        "space" => "Space".into(),
        "left control" => "Ctrl".into(),
        "left shift" => "Shift".into(),
        "escape" => "Esc".into(),
        "left alt" => "Alt".into(),
        "up arrow" => "↑".into(),
        "down arrow" => "↓".into(),
        "left arrow" => "←".into(),
        "right arrow" => "→".into(),
        "tab" => "Tab".into(),
        "enter" => "Enter".into(),
        "backspace" => "BS".into(),
        _ if k.chars().count() <= 3 => k.to_uppercase(),
        _ => k.to_string(),
    }
}

fn seat_label(k: &str) -> Option<&'static str> {
    match k {
        "space" => Some("上昇"),
        "left control" | "left shift" => Some("下降"),
        _ => None,
    }
}

pub struct TouchHud {
    ov: Overlay,
    top: Vec<Btn>,
    act: Vec<Btn>,
    /// 操縦席：機器に割り当てたキー → ボタン
    seat: Vec<Btn>,
    pills: Vec<Pill>,
    stick_bg: OvId,
    stick_knob: OvId,
    stick_home: [f64; 2],
    /// -1..1（右, 前）
    pub stick: [f64; 2],
    /// なぞった量（画面の高さ = 1）
    look: [f64; 2],
    /// ボタンで押しているキー（押している間）
    pub vkeys: HashSet<String>,
    own: HashMap<i64, Own>,
    /// 最後に指で触った時刻（その後しばらくはマウスを指として使わない）
    touch_t: f64,
    visible: bool,
    pub targets: Vec<Nearby>,
    t_scan: f64,
    keys_cache: HashMap<PathBuf, (SystemTime, Vec<String>)>,
    reqs: Vec<TouchReq>,
    /// 時計（秒）
    now: f64,
    touch: bool,
    hw: f64,
}

/// 指の番号：マウス
pub const MOUSE: i64 = -1;

impl TouchHud {
    pub fn new(gfx: &mut Gfx) -> Self {
        let mut ov = Overlay::new(gfx, 65_000);
        let mk = |ov: &mut Overlay, gfx: &mut Gfx, id: &str, icon: &str, label: &str, r: f64, kind: Kind, key: Option<&str>, on_tap: Do| -> Btn {
            let img = match icons::ui_texture(gfx, icon, 64) {
                Some(t) => ov.image(gfx, t, centered(0.0, 0.0, 2.0 * r, 2.0 * r), [1.0; 4]),
                None => ov.disc(gfx, 0.0, 0.0, r, [0.2, 0.25, 0.32, 0.8]),
            };
            let sc = if r < MID { 0.55 } else { 0.62 };
            let text = ov.label(gfx, label, 0.0, -r - 0.004, Txt::scale(sc).origin(0.0, 0.5).color([1.0, 1.0, 1.0, 0.92]));
            ov.show(gfx, img, false);
            ov.show(gfx, text, false);
            Btn { id: id.into(), r, kind, key: key.map(|s| s.to_string()), on_tap, press_key: false, label: label.into(), x: 0.0, y: 0.0, visible: false, img, text }
        };
        let mut top = vec![];
        for (id, label, d) in [("menu", "メニュー", Do::Raw("escape")), ("inventory", "持ち物", Do::Cfg("inventory")), ("map", "マップ", Do::Cfg("map")),
            ("marker", "目印", Do::Cfg("city_marker")), ("view", "視点", Do::Cfg("third_person")), ("camera", "カメラ", Do::Camera)] {
            top.push(mk(&mut ov, gfx, id, id, label, SMALL, Kind::Tap, None, d));
        }
        let act = vec![
            mk(&mut ov, gfx, "jump", "jump", "ジャンプ", BIG, Kind::Hold, Some("jump"), Do::None),
            mk(&mut ov, gfx, "down", "down", "下へ", MID, Kind::Hold, Some("down"), Do::None),
            mk(&mut ov, gfx, "jetpack", "jetpack", "ジェット", MID, Kind::Tap, None, Do::Cfg("jetpack")),
            mk(&mut ov, gfx, "remove", "remove", "掘る・壊す", MID, Kind::Repeat, None, Do::Remove),
            mk(&mut ov, gfx, "place", "place", "置く", MID, Kind::Repeat, None, Do::Place),
            mk(&mut ov, gfx, "rotate", "rotate", "向き", SMALL, Kind::Tap, None, Do::Cfg("rotate")),
            mk(&mut ov, gfx, "new", "new", "空中に置く", SMALL, Kind::Tap, None, Do::Cfg("new_construct")),
            mk(&mut ov, gfx, "paint", "paint", "塗る", SMALL, Kind::Tap, None, Do::Paint),
            mk(&mut ov, gfx, "color", "paint", "塗る色", SMALL, Kind::Tap, None, Do::Cfg("paint_menu")),
            mk(&mut ov, gfx, "exit", "exit", "降りる", MID, Kind::Tap, None, Do::Exit),
            // 照準の先の物を使う（E）・設定（P）。見ている物が使えるときだけ出る
            mk(&mut ov, gfx, "use", "interact", "使う", MID, Kind::Tap, None, Do::Cfg("interact")),
            mk(&mut ov, gfx, "settings", "settings", "設定", SMALL, Kind::Tap, None, Do::Editor),
        ];
        let dark: Rgba = [0.08, 0.1, 0.14, 0.78];
        let mut pills = vec![];
        for _ in 0..4 {
            let bg = ov.panel(gfx, centered(0.0, 0.0, PILL_W, PILL_H), dark);
            let text = ov.label(gfx, "", -PILL_W / 2.0 + PILL_H * 1.15, 0.0, Txt::scale(0.68).origin(-0.5, 0.0));
            let gx = PILL_W / 2.0 + PILL_H * 0.55;
            let gear_bg = ov.panel(gfx, centered(gx, 0.0, PILL_H, PILL_H), dark);
            let gear = match icons::ui_texture(gfx, "settings", 64) {
                Some(t) => ov.image(gfx, t, centered(gx, 0.0, PILL_H * 0.8, PILL_H * 0.8), [1.0; 4]),
                None => ov.label(gfx, "⚙", gx, 0.0, Txt::scale(0.7).origin(0.0, 0.0)),
            };
            for id in [bg, text, gear_bg, gear] {
                ov.show(gfx, id, false);
            }
            pills.push(Pill { bg, icon: None, text, gear_bg, gear, target: None, shown: false, gear_on: false, x: 0.0, y: 0.0, txt: String::new() });
        }
        let stick_bg = ov.disc(gfx, 0.0, 0.0, STICK_R, [0.0, 0.0, 0.0, 0.28]);
        let stick_knob = ov.disc(gfx, 0.0, 0.0, STICK_R * 0.4, [1.0, 1.0, 1.0, 0.45]);
        ov.show(gfx, stick_bg, false);
        ov.show(gfx, stick_knob, false);
        TouchHud {
            ov, top, act, seat: vec![], pills, stick_bg, stick_knob, stick_home: [0.0, 0.0], stick: [0.0; 2], look: [0.0; 2], vkeys: HashSet::new(),
            own: HashMap::new(), touch_t: -100.0, visible: true, targets: vec![], t_scan: -1.0, keys_cache: HashMap::new(), reqs: vec![], now: 0.0,
            touch: false, hw: 0.889,
        }
    }

    pub fn destroy(&mut self, gfx: &mut Gfx) {
        self.ov.destroy(gfx);
    }

    /// 押した結果を取り出す
    pub fn take_reqs(&mut self) -> Vec<TouchReq> {
        std::mem::take(&mut self.reqs)
    }

    /// なぞった量を取り出す
    pub fn take_look(&mut self) -> [f64; 2] {
        std::mem::take(&mut self.look)
    }

    fn btn(&self, r: BtnRef) -> Option<&Btn> {
        match r {
            BtnRef::Top(i) => self.top.get(i),
            BtnRef::Act(i) => self.act.get(i),
            BtnRef::Seat(i) => self.seat.get(i),
        }
    }

    fn all_refs(&self) -> Vec<BtnRef> {
        let mut v: Vec<BtnRef> = (0..self.top.len()).map(BtnRef::Top).collect();
        v.extend((0..self.act.len()).map(BtnRef::Act));
        v.extend((0..self.seat.len()).map(BtnRef::Seat));
        v
    }

    fn in_stick_zone(&self, x: f64, y: f64) -> bool {
        x < -self.hw + 0.62 && y < 0.05
    }

    /// (x, y) が HUD の上か
    pub fn over_ui(&self, x: f64, y: f64) -> bool {
        if !self.visible {
            return false;
        }
        self.all_refs().iter().any(|&r| self.btn(r).map_or(false, |b| b.hit(x, y)))
            || self.pills.iter().any(|p| p.hit(x, y).is_some())
            || (self.touch && self.in_stick_zone(x, y))
    }

    fn show_pressed(&mut self, gfx: &mut Gfx, r: BtnRef, on: bool) {
        let ov = &mut self.ov;
        let b = match r {
            BtnRef::Top(i) => self.top.get(i),
            BtnRef::Act(i) => self.act.get(i),
            BtnRef::Seat(i) => self.seat.get(i),
        };
        let Some(b) = b else { return };
        let s = 2.0 * b.r * if on { 0.9 } else { 1.0 };
        ov.set_rect(gfx, b.img, centered(0.0, 0.0, s, s));
        ov.set_color(gfx, b.img, if on { [0.7, 0.88, 1.0, 1.0] } else { [1.0; 4] });
    }

    fn place_btn(ov: &mut Overlay, gfx: &mut Gfx, b: &mut Btn, x: f64, y: f64, visible: bool, label: Option<&str>) {
        if b.x != x || b.y != y {
            b.x = x;
            b.y = y;
            ov.set_pos(gfx, b.img, x, y);
            ov.set_pos(gfx, b.text, x, y);
        }
        if let Some(l) = label {
            if l != b.label {
                b.label = l.to_string();
                ov.set_text(gfx, b.text, l);
            }
        }
        if visible != b.visible {
            b.visible = visible;
            ov.show(gfx, b.img, visible);
            ov.show(gfx, b.text, visible);
        }
    }

    fn key_hint(&self, cfg: &Val, action: &str) -> String {
        if self.touch {
            return String::new();
        }
        panels::key_name(cfg.get("controls").map_or("", |c| c.s(action, "")))
    }

    fn cfg_key(cfg: &Val, action: &str) -> String {
        let k = cfg.get("controls").map_or("", |c| c.s(action, ""));
        if k.is_empty() { action.to_string() } else { k.to_string() }
    }

    // ------------------------------------------------------------------ 毎フレーム

    /// active：パネル・カメラモードが無い。usable：照準の先の物が使えるか。settings：照準の先が機器か
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, gfx: &mut Gfx, world: &World, cfg: &Val, dt: f64, active: bool, usable: bool, settings: bool, targets: &[Nearby]) {
        self.now += dt;
        self.touch = cfg.get("controls").map_or(false, |c| c.b("touch", false));
        self.hw = half_width(gfx);
        if active != self.visible {
            self.visible = active;
            self.ov.show_all(gfx, active);
            if !active {
                self.release_all(gfx);
            }
        }
        if !active {
            return;
        }
        self.layout(gfx, world, cfg, usable, settings);
        if self.now - self.t_scan > 0.2 {
            self.t_scan = self.now;
            self.targets = targets.to_vec();
            self.layout_pills(gfx, cfg);
        }
        // 長押し：くり返す
        let now = self.now;
        let mut taps = vec![];
        let mut world_hold = vec![];
        for o in self.own.values_mut() {
            match o {
                Own::Btn(r, t0, next, rep) => {
                    let b = match *r {
                        BtnRef::Top(i) => self.top.get(i),
                        BtnRef::Act(i) => self.act.get(i),
                        BtnRef::Seat(i) => self.seat.get(i),
                    };
                    if let Some(b) = b {
                        if b.kind == Kind::Repeat && b.pressed_now(now, *t0, *next) {
                            *next = now + REPEAT;
                            *rep = true;
                            taps.push(b.on_tap.clone());
                        }
                    }
                }
                Own::Look(last, _, t0, moved, next, held) => {
                    if !*moved && now - *t0 >= HOLD_TIME && now >= *next {
                        *next = now + REPEAT; // 長押し：触っている所を壊す・掘る（くり返す）
                        *held = true;
                        world_hold.push(*last);
                    }
                }
                _ => {}
            }
        }
        for d in taps {
            self.tap(cfg, &d);
        }
        for [x, y] in world_hold {
            self.reqs.push(TouchReq::World("hold", x, y));
        }
        self.draw_stick(gfx);
    }

    fn layout(&mut self, gfx: &mut Gfx, world: &World, cfg: &Val, usable: bool, settings: bool) {
        let (right, top) = (self.hw, 0.5);
        let player = world.local_player();
        let seated = player.seated.is_some();
        let has_city = world.city.is_some();
        let touch = self.touch;
        let show = |id: &str| match id {
            "menu" | "view" | "camera" => true,
            "inventory" => !seated,
            "map" => true,
            "marker" => has_city,
            _ => false,
        };
        let hint = |id: &str| -> &'static str {
            match id {
                "map" => "map",
                "marker" => "city_marker",
                "view" => "third_person",
                "camera" => "camera_mode",
                "inventory" => "inventory",
                _ => "",
            }
        };
        let mut x = right - 0.06;
        let labels: Vec<(bool, String)> = self.top.iter().map(|b| {
            if !show(&b.id) {
                return (false, String::new());
            }
            let base = match b.id.as_str() {
                "menu" => "メニュー",
                "inventory" => "持ち物",
                "map" => "マップ",
                "marker" => "目印",
                "view" => "視点",
                _ => "カメラ",
            };
            let h = if b.id == "menu" { if touch { String::new() } else { "Esc".into() } } else { self.key_hint(cfg, hint(&b.id)) };
            (true, if h.is_empty() { base.to_string() } else { format!("{base} {h}") })
        }).collect();
        for (b, (vis, label)) in self.top.iter_mut().zip(labels) {
            if !vis {
                Self::place_btn(&mut self.ov, gfx, b, b.x, b.y, false, None);
                continue;
            }
            Self::place_btn(&mut self.ov, gfx, b, x, top - 0.045, true, Some(&label));
            x -= SMALL * 2.0 + 0.03;
        }
        // 右下の操作（タッチの操作のときだけ）
        let (bx, by) = (right - 0.1, -0.36);
        let flying = player.jetpack || player.in_water > 0.3;
        let ns = !seated && touch;
        let lay: [(&str, f64, f64, bool); 12] = [
            ("jump", bx, by, ns), ("down", bx, by + 0.15, ns && flying),
            ("jetpack", bx - 0.02, if flying { by + 0.27 } else { by + 0.15 }, ns),
            ("remove", bx - 0.13, by + 0.07, ns), ("place", bx - 0.15, by - 0.06, ns),
            ("rotate", bx - 0.25, by + 0.02, ns), ("new", bx - 0.25, by - 0.08, ns),
            ("paint", bx - 0.36, by + 0.02, ns), ("color", bx - 0.36, by - 0.08, ns),
            ("exit", bx, by, seated && touch),
            ("use", bx - 0.13, by + 0.2, ns && usable),
            ("settings", bx - 0.25, by + 0.14, ns && settings),
        ];
        let jet_on = if player.jetpack { "ON" } else { "OFF" };
        for (id, xx, yy, vis) in lay {
            let Some(i) = self.act.iter().position(|b| b.id == id) else { continue };
            let base = match id {
                "jump" => "ジャンプ".to_string(),
                "down" => "下へ".into(),
                "jetpack" => format!("ジェット {jet_on}"),
                "remove" => "掘る・壊す".into(),
                "place" => "置く".into(),
                "rotate" => "向き".into(),
                "new" => "空中に置く".into(),
                "paint" => "塗る".into(),
                "color" => "塗る色".into(),
                "exit" => "降りる".into(),
                "use" => "使う".into(),
                _ => "設定".into(),
            };
            let b = &mut self.act[i];
            Self::place_btn(&mut self.ov, gfx, b, xx, yy, vis, Some(&base));
        }
        self.layout_seat(gfx, world, seated && touch, bx, by);
    }

    /// 操縦席：機器に割り当てたキーのボタン（押している間 そのキーを押したことになる）
    fn layout_seat(&mut self, gfx: &mut Gfx, world: &World, seated: bool, bx: f64, by: f64) {
        let mut want: Vec<(String, Vec<String>)> = vec![];
        let add = |want: &mut Vec<(String, Vec<String>)>, k: &str, name: Option<String>| {
            let i = match want.iter().position(|(kk, _)| kk == k) {
                Some(i) => i,
                None => {
                    want.push((k.to_string(), vec![]));
                    want.len() - 1
                }
            };
            if let Some(n) = name {
                want[i].1.push(n);
            }
        };
        if seated {
            let cid = world.local_player().seated.as_ref().map(|s| s.0.clone());
            if let Some(c) = cid.as_ref().and_then(|cid| world.constructs.get(cid)) {
                for d in c.devs.iter().flatten() {
                    let dd = c.reg.device(&d.def).cloned().unwrap_or(Val::Null);
                    let mut k = dd.get("params").map(|p| p.s("key", "").to_string()).unwrap_or_default();
                    if dd.s("type", "") == "actuator" && d.state.get("preset").map_or(false, |p| p.s("action", "") == "none") {
                        k.clear(); // 動作「なし」のアクチュエーターはキーで動かさない
                    }
                    if !k.is_empty() {
                        add(&mut want, &k, Some(d.name.clone()));
                    }
                }
                let pk = self.program_keys(world, c);
                for k in pk {
                    add(&mut want, &k, None); // プログラムが読むキー（ドローンの X など）
                }
            }
            for k in ["space", "left control", "left shift"] {
                add(&mut want, k, None);
            }
        }
        want.sort_by(|a, b| (a.1.is_empty(), &a.0).cmp(&(b.1.is_empty(), &b.0)));
        // 要らなくなったボタンを消す
        let keep: HashSet<&String> = want.iter().map(|w| &w.0).collect();
        let mut i = 0;
        while i < self.seat.len() {
            if !keep.contains(self.seat[i].key.as_ref().unwrap()) {
                let b = self.seat.remove(i);
                self.ov.remove(gfx, b.img);
                self.ov.remove(gfx, b.text);
                // 押している指は外す
                self.own.retain(|_, o| !matches!(o, Own::Btn(BtnRef::Seat(_), ..)));
            } else {
                i += 1;
            }
        }
        for (n, (k, names)) in want.iter().enumerate() {
            let kn = key_name_s(k);
            let mut label = match names.first() {
                Some(n0) => n0.clone(),
                None => seat_label(k).map(|x| x.to_string()).unwrap_or_else(|| kn.clone()),
            };
            if names.len() > 1 {
                label += &format!(" 他{}", names.len() - 1);
            }
            let mut label: String = label.chars().take(8).collect();
            if !names.is_empty() || seat_label(k).is_some() {
                label += &format!(" {kn}");
            }
            let idx = match self.seat.iter().position(|b| b.key.as_deref() == Some(k.as_str())) {
                Some(i) => i,
                None => {
                    let icon = match k.as_str() {
                        "space" => "jump".to_string(),
                        "left control" | "left shift" => "down".to_string(),
                        _ => format!("key:{kn}"),
                    };
                    let img = match icons::ui_texture(gfx, &icon, 64) {
                        Some(t) => self.ov.image(gfx, t, centered(0.0, 0.0, 2.0 * MID, 2.0 * MID), [1.0; 4]),
                        None => self.ov.disc(gfx, 0.0, 0.0, MID, [0.2, 0.25, 0.32, 0.8]),
                    };
                    let text = self.ov.label(gfx, &label, 0.0, -MID - 0.004, Txt::scale(0.62).origin(0.0, 0.5).color([1.0, 1.0, 1.0, 0.92]));
                    self.ov.show(gfx, img, false);
                    self.ov.show(gfx, text, false);
                    self.seat.push(Btn { id: format!("seat:{k}"), r: MID, kind: Kind::Hold, key: Some(k.clone()), on_tap: Do::None, press_key: true,
                                         label: label.clone(), x: f64::NAN, y: f64::NAN, visible: false, img, text });
                    self.seat.len() - 1
                }
            };
            let (col, row) = ((n % 3) as f64, (n / 3) as f64);
            let b = &mut self.seat[idx];
            Self::place_btn(&mut self.ov, gfx, b, bx - 0.13 * (col + 1.0) + 0.02 * row, by + 0.12 * row + 0.04 * col, true, Some(&label));
        }
    }

    /// 構築物のコンピューターのプログラムが読んでいるキー（ブロックの「キー □」・Python の "x" in api.input など）
    fn program_keys(&mut self, world: &World, c: &crate::core::construct::Construct) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for d in c.devs.iter().flatten() {
            if c.reg.device_type(&d.def) != Some("computer") {
                continue;
            }
            let bl = d.state.get("blocks").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let name = bl.or_else(|| d.state.get("script").and_then(|v| v.as_str()).filter(|s| !s.is_empty()));
            let Some(name) = name else { continue };
            let path = world.dir.join("scripts").join(name);
            let Ok(mt) = std::fs::metadata(&path).and_then(|m| m.modified()) else { continue };
            let keys = match self.keys_cache.get(&path) {
                Some((t, k)) if *t == mt => k.clone(),
                _ => {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let k = if name.ends_with(".json") { json_keys(&text) } else { py_keys(&text) };
                    self.keys_cache.insert(path.clone(), (mt, k.clone()));
                    k
                }
            };
            for k in keys {
                if !out.contains(&k) && !["w", "a", "s", "d"].contains(&k.as_str()) {
                    out.push(k); // W/A/S/D はスティック
                }
            }
        }
        out
    }

    fn layout_pills(&mut self, gfx: &mut Gfx, cfg: &Val) {
        let x = self.hw - 0.26;
        let key = self.key_hint(cfg, "interact");
        let pkey = self.key_hint(cfg, "edit_script");
        let n = self.targets.len();
        for k in 0..self.pills.len() {
            if k >= n {
                let p = &mut self.pills[k];
                if p.shown {
                    for id in [p.bg, p.text, p.gear_bg, p.gear] {
                        self.ov.show(gfx, id, false);
                    }
                    if let Some((ic, _)) = p.icon {
                        self.ov.show(gfx, ic, false);
                    }
                    p.shown = false;
                }
                p.target = None;
                continue;
            }
            let t = self.targets[k].clone();
            let hint = if k == 0 || t.kind == "p" { if t.kind.is_empty() || t.kind == "e" { key.clone() } else { pkey.clone() } } else { String::new() };
            let y = 0.12 - k as f64 * 0.065;
            let mut txt = t.label.clone();
            if !hint.is_empty() {
                txt += &format!("  [{hint}]");
            }
            let gear_on = t.hit.kind == "voxel";
            let icon = if t.icon.is_empty() { "interact".to_string() } else { t.icon.clone() };
            let p = &mut self.pills[k];
            // アイコン（変わったら作り直す）
            if p.icon.as_ref().map_or(true, |(_, n)| *n != icon) {
                if let Some((ic, _)) = p.icon.take() {
                    self.ov.remove(gfx, ic);
                }
                if let Some(tex) = icons::ui_texture(gfx, &icon, 64) {
                    let ic = self.ov.image(gfx, tex, centered(-PILL_W / 2.0 + PILL_H * 0.55, 0.0, PILL_H * 0.85, PILL_H * 0.85), [1.0; 4]);
                    self.ov.set_pos(gfx, ic, x, y);
                    p.icon = Some((ic, icon));
                }
            }
            if p.x != x || p.y != y {
                p.x = x;
                p.y = y;
                for id in [p.bg, p.text, p.gear_bg, p.gear] {
                    self.ov.set_pos(gfx, id, x, y);
                }
                if let Some((ic, _)) = p.icon {
                    self.ov.set_pos(gfx, ic, x, y);
                }
            }
            if p.txt != txt {
                self.ov.set_text(gfx, p.text, &txt);
                p.txt = txt;
            }
            if !p.shown {
                for id in [p.bg, p.text] {
                    self.ov.show(gfx, id, true);
                }
                if let Some((ic, _)) = p.icon {
                    self.ov.show(gfx, ic, true);
                }
                p.shown = true;
                p.gear_on = !gear_on; // 下で合わせる
            }
            if p.gear_on != gear_on {
                p.gear_on = gear_on;
                self.ov.show(gfx, p.gear_bg, gear_on);
                self.ov.show(gfx, p.gear, gear_on);
            }
            p.target = Some(t);
        }
    }

    fn draw_stick(&mut self, gfx: &mut Gfx) {
        let on = self.touch;
        self.ov.show(gfx, self.stick_bg, on);
        self.ov.show(gfx, self.stick_knob, on);
        if !on {
            return;
        }
        if !self.own.values().any(|o| matches!(o, Own::Stick)) {
            self.stick_home = [-self.hw + 0.2, -0.5 + 0.2];
        }
        let [hx, hy] = self.stick_home;
        self.ov.set_pos(gfx, self.stick_bg, hx, hy);
        self.ov.set_pos(gfx, self.stick_knob, hx + self.stick[0] * STICK_R * 0.7, hy + self.stick[1] * STICK_R * 0.7);
    }

    // ------------------------------------------------------------------ 指

    /// 指・マウスを押した。HUD が使ったら true
    pub fn down(&mut self, gfx: &mut Gfx, cfg: &Val, pid: i64, x: f64, y: f64) -> bool {
        if !self.visible {
            return false;
        }
        if pid == MOUSE && self.now - self.touch_t < 5.0 {
            return false; // 指で触ったすぐ後のマウスの出来事は、指の写し
        }
        if pid != MOUSE {
            self.touch_t = self.now;
        }
        let now = self.now;
        for r in self.all_refs() {
            let Some(b) = self.btn(r) else { continue };
            if !b.hit(x, y) {
                continue;
            }
            let (kind, key, press) = (b.kind, b.key.clone(), b.press_key);
            self.show_pressed(gfx, r, true);
            if kind == Kind::Hold {
                if let Some(bk) = key {
                    let k = if press { bk } else { Self::cfg_key(cfg, &bk) };
                    self.vkeys.insert(k.clone());
                    if press {
                        self.reqs.push(TouchReq::Key(k));
                    }
                }
            }
            self.own.insert(pid, Own::Btn(r, now, now + HOLD_TIME, false));
            return true;
        }
        for p in &self.pills {
            if let Some(gear) = p.hit(x, y) {
                self.own.insert(pid, Own::Pill(p.target.clone(), gear));
                return true;
            }
        }
        if self.touch && self.in_stick_zone(x, y) {
            let l = -self.hw;
            let hx = x.max(l + STICK_R + 0.03).min(l + 0.62 - STICK_R);
            let hy = y.max(-0.5 + STICK_R + 0.03).min(0.05 - STICK_R);
            self.stick_home = [hx, hy];
            self.own.insert(pid, Own::Stick);
            self.moved(gfx, pid, x, y);
            return true;
        }
        if self.touch {
            self.own.insert(pid, Own::Look([x, y], [x, y], now, false, now + HOLD_TIME, false));
            return true;
        }
        false
    }

    /// 指・マウスが動いた
    pub fn moved(&mut self, gfx: &mut Gfx, pid: i64, x: f64, y: f64) {
        if pid != MOUSE {
            self.touch_t = self.now;
        }
        let Some(o) = self.own.get_mut(&pid) else { return };
        match o {
            Own::Stick => {
                let [hx, hy] = self.stick_home;
                let mut v = [(x - hx) / STICK_R, (y - hy) / STICK_R];
                let n = v[0].hypot(v[1]);
                if n > 1.0 {
                    v = [v[0] / n, v[1] / n];
                }
                self.stick = v;
            }
            Own::Look(last, start, _, moved, _, _) => {
                if !*moved && (x - start[0]).powi(2) + (y - start[1]).powi(2) > MOVE_TOL.powi(2) {
                    *moved = true; // 動いた：なぞって視点を回す（長押しにはしない）
                }
                if *moved {
                    self.look[0] += x - last[0];
                    self.look[1] += y - last[1];
                }
                *last = [x, y];
            }
            Own::Btn(r, ..) => {
                let r = *r;
                let hit = self.btn(r).map_or(false, |b| b.hit(x, y));
                self.show_pressed(gfx, r, hit);
            }
            _ => {}
        }
    }

    /// 指・マウスを離した
    pub fn up(&mut self, gfx: &mut Gfx, cfg: &Val, pid: i64, x: f64, y: f64) {
        if pid != MOUSE {
            self.touch_t = self.now;
        }
        let Some(o) = self.own.remove(&pid) else { return };
        match o {
            Own::Btn(r, _, _, repeated) => {
                self.show_pressed(gfx, r, false);
                let Some(b) = self.btn(r) else { return };
                let (kind, key, press, d, inside) = (b.kind, b.key.clone(), b.press_key, b.on_tap.clone(), b.hit(x, y));
                if kind == Kind::Hold {
                    if let Some(bk) = key {
                        let other = self.own.values().any(|o| matches!(o, Own::Btn(r2, ..) if self.btn(*r2).and_then(|b| b.key.as_ref()) == Some(&bk)));
                        if !other {
                            let k = if press { bk } else { Self::cfg_key(cfg, &bk) };
                            self.vkeys.remove(&k);
                        }
                    }
                } else if inside && !(kind == Kind::Repeat && repeated) {
                    self.tap(cfg, &d); // 長押しでくり返したあとは、離したときにはもうしない
                }
            }
            Own::Look(last, _, t0, moved, _, held) => {
                if !moved && !held && self.now - t0 <= TAP_TIME {
                    self.reqs.push(TouchReq::World("tap", last[0], last[1])); // タップ：触った物を使う（使えなければ置く）
                }
            }
            Own::Pill(Some(t), gear) => self.reqs.push(TouchReq::Target(t, gear)),
            Own::Stick => {}
            _ => {}
        }
        if !self.own.values().any(|o| matches!(o, Own::Stick)) {
            self.stick = [0.0; 2];
        }
    }

    fn tap(&mut self, cfg: &Val, d: &Do) {
        let r = match d {
            Do::Cfg(a) => TouchReq::Key(Self::cfg_key(cfg, a)),
            Do::Raw(k) => TouchReq::Key(k.to_string()),
            Do::Camera => TouchReq::Camera,
            Do::Exit => TouchReq::Exit,
            Do::Editor => TouchReq::Editor,
            Do::Remove => TouchReq::Remove,
            Do::Place => TouchReq::Place,
            Do::Paint => TouchReq::Paint,
            Do::None => return,
        };
        self.reqs.push(r);
    }

    /// 全部の指を離したことにする
    pub fn release_all(&mut self, gfx: &mut Gfx) {
        let refs: Vec<BtnRef> = self.own.values().filter_map(|o| if let Own::Btn(r, ..) = o { Some(*r) } else { None }).collect();
        for r in refs {
            self.show_pressed(gfx, r, false);
        }
        self.own.clear();
        self.vkeys.clear();
        self.stick = [0.0; 2];
        self.look = [0.0; 2];
    }
}

impl Btn {
    fn pressed_now(&self, now: f64, t0: f64, next: f64) -> bool {
        now - t0 >= HOLD_TIME && now >= next
    }
}

/// ブロックのプログラム（.blocks.json）が読むキー
fn json_keys(text: &str) -> Vec<String> {
    fn walk(x: &Val, keys: &mut Vec<String>) {
        match x {
            Val::Object(d) => {
                let t = d.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if matches!(t, "on_key" | "on_key_down" | "key") {
                    if let Some(k) = d.get("key").and_then(|v| v.as_str()) {
                        keys.push(k.to_string());
                    }
                }
                for v in d.values() {
                    walk(v, keys);
                }
            }
            Val::Array(l) => l.iter().for_each(|v| walk(v, keys)),
            _ => {}
        }
    }
    let mut keys = vec![];
    if let Ok(v) = serde_json::from_str::<Val>(text) {
        walk(&v, &mut keys);
    }
    keys
}

/// Python のプログラムが読むキー（"x" in api.input の形）
fn py_keys(text: &str) -> Vec<String> {
    const NAMED: [&str; 7] = ["space", "left shift", "left control", "up arrow", "down arrow", "left arrow", "right arrow"];
    let mut out = vec![];
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let q = b[i];
        if q == b'"' || q == b'\'' {
            if let Some(len) = text[i + 1..].find(q as char) {
                let inner = &text[i + 1..i + 1 + len];
                let rest = text[i + 2 + len..].trim_start();
                let ok_key = (inner.len() == 1 && inner.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())) || NAMED.contains(&inner);
                if ok_key && rest.starts_with("in") {
                    let r2 = rest[2..].trim_start();
                    if rest[2..].starts_with(char::is_whitespace) && r2.starts_with("api.input") {
                        out.push(inner.to_string());
                    }
                }
                i += len + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_keys() {
        assert_eq!(py_keys("if 'x' in api.input:\n  pass\nif \"space\"  in  api.input: x"), vec!["x", "space"]);
        assert!(py_keys("'xx' in api.input").is_empty());
        let j = r#"{"tick": [{"type": "on_key", "key": "g", "body": [{"type": "key", "key": "h"}]}]}"#;
        let mut k = json_keys(j);
        k.sort();
        assert_eq!(k, vec!["g", "h"]);
    }
}
