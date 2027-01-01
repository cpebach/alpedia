//! 画面 1 つの部品（Layer）と、部品を作る道具（Builder）：板・文字・ボタン・入力欄・値の行・ページ・説明。

use std::collections::HashMap;
use std::rc::Rc;

use super::draw::{self, color, centered, inside, Txt};
use super::Act;
use crate::client::gfx::{Gfx, Rgba, Text};

/// 文字の部品の番号（`cx.set_text` で使う）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextId(pub usize);

/// 押したときの動き：決まった Act か、押した場所の割合（四角の中の 0〜1、左下が 0）から作る Act
#[derive(Clone)]
pub enum Click {
    Act(Act),
    At(Rc<dyn Fn(f64, f64) -> Act>),
}

/// ボタンの見た目
#[derive(Clone)]
pub struct Btn {
    pub color: Rgba,
    pub text_color: Rgba,
    /// 文字の 1 行の高さ
    pub text_size: f64,
    pub enabled: bool,
    /// 文字を左に寄せる（左端からの余白）。None なら真ん中
    pub left: Option<f64>,
    pub tip: Option<String>,
    /// 右クリックの動き
    pub right: Option<Act>,
    /// 画像（色を掛ける）
    pub tex: Option<usize>,
}

impl Default for Btn {
    fn default() -> Self {
        Btn { color: color::BUTTON, text_color: color::WHITE, text_size: draw::TEXT_UNIT * 0.8, enabled: true, left: None, tip: None,
              right: None, tex: None }
    }
}

impl Btn {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn color(mut self, c: Rgba) -> Self {
        self.color = c;
        self
    }
    pub fn text_color(mut self, c: Rgba) -> Self {
        self.text_color = c;
        self
    }
    pub fn text_size(mut self, s: f64) -> Self {
        self.text_size = s;
        self
    }
    /// 押せるか（押せないときは灰色）
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    /// 文字を左に寄せる（左端からの余白）
    pub fn left(mut self, inset: f64) -> Self {
        self.left = Some(inset);
        self
    }
    pub fn tip(mut self, s: impl Into<String>) -> Self {
        self.tip = Some(s.into());
        self
    }
    pub fn right(mut self, a: Act) -> Self {
        self.right = Some(a);
        self
    }
    pub fn tex(mut self, t: Option<usize>) -> Self {
        self.tex = t;
        self
    }
}

/// 入力欄の決まり
#[derive(Clone)]
pub struct Fld {
    /// 最初の値（同じ key の欄の覚えがあれば、そちら）
    pub initial: String,
    /// 文字数の上限（0 で無し）
    pub limit: usize,
    /// 使える文字（None なら何でも）
    pub chars: Option<String>,
    /// Enter で動く物
    pub submit: Option<Act>,
    /// 文字の 1 行の高さ
    pub size: f64,
    /// 作ったときにフォーカスするか
    pub active: bool,
    /// 伏せ字（合言葉）
    pub secret: bool,
    pub color: Rgba,
}

impl Default for Fld {
    fn default() -> Self {
        Fld { initial: String::new(), limit: 0, chars: None, submit: None, size: draw::TEXT_UNIT, active: false, secret: false, color: color::FIELD }
    }
}

impl Fld {
    pub fn new(initial: impl Into<String>) -> Self {
        Fld { initial: initial.into(), ..Default::default() }
    }
    pub fn limit(mut self, n: usize) -> Self {
        self.limit = n;
        self
    }
    pub fn chars(mut self, s: &str) -> Self {
        self.chars = Some(s.to_string());
        self
    }
    pub fn submit(mut self, a: Act) -> Self {
        self.submit = Some(a);
        self
    }
    pub fn size(mut self, s: f64) -> Self {
        self.size = s;
        self
    }
    pub fn active(mut self, on: bool) -> Self {
        self.active = on;
        self
    }
    pub fn secret(mut self, on: bool) -> Self {
        self.secret = on;
        self
    }
}

struct Look {
    mesh: usize,
    rect: [f64; 4],
    base: Rgba,
}

struct Widget {
    rect: [f64; 4],
    click: Option<Click>,
    right: Option<Act>,
    look: Option<Look>,
    tip: Option<String>,
    field: Option<usize>,
    /// ボタンの文字（自動プレイが名前で探す）
    label: String,
}

struct Field {
    key: String,
    rect: [f64; 4],
    value: String,
    limit: usize,
    chars: Option<String>,
    submit: Option<Act>,
    size: f64,
    secret: bool,
    text: Text,
}

struct TextItem {
    text: Text,
    s: String,
    st: Txt,
    x: f64,
    y: f64,
}

/// 画面 1 つの部品（根のノードの下にまとめる）
pub struct Layer {
    root: usize,
    base_bin: i32,
    seq: i32,
    widgets: Vec<Widget>,
    fields: Vec<Field>,
    texts: Vec<TextItem>,
    /// 目印（光らせているヒントの場所など）：名前と四角
    marks: Vec<(String, [f64; 4])>,
    wheels: Vec<([f64; 4], Rc<dyn Fn(f64) -> Act>)>,
    focus: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    /// 作り直しても残す入力欄の値（key → 値）とフォーカス
    mem: HashMap<String, String>,
    mem_focus: Option<String>,
    hover_t: f64,
    tip: Option<Text>,
}

impl Layer {
    pub(super) fn new(gfx: &mut Gfx, base_bin: i32) -> Layer {
        let root = gfx.node(crate::client::gfx::ROOT);
        Layer { root, base_bin, seq: 0, widgets: vec![], fields: vec![], texts: vec![], marks: vec![], wheels: vec![], focus: None, hover: None,
                pressed: None, mem: HashMap::new(), mem_focus: None, hover_t: 0.0, tip: None }
    }

    /// 根のノード
    pub fn root(&self) -> usize {
        self.root
    }

    pub(super) fn clear(&mut self, gfx: &mut Gfx) {
        for f in &self.fields {
            self.mem.insert(f.key.clone(), f.value.clone());
        }
        if !self.fields.is_empty() {
            self.mem_focus = self.focus.map(|i| self.fields[i].key.clone());
        }
        gfx.remove(self.root);
        self.root = gfx.node(crate::client::gfx::ROOT);
        self.seq = 0;
        self.widgets.clear();
        self.fields.clear();
        self.texts.clear();
        self.marks.clear();
        self.wheels.clear();
        self.focus = None;
        self.hover = None;
        self.pressed = None;
        self.tip = None;
        self.hover_t = 0.0;
    }

    pub(super) fn destroy(&mut self, gfx: &mut Gfx) {
        gfx.remove(self.root);
    }

    pub(super) fn after_build(&mut self, gfx: &mut Gfx) {
        for i in 0..self.fields.len() {
            self.render_field(gfx, i);
        }
    }

    fn bin(&mut self, n: i32) -> i32 {
        let b = self.base_bin + self.seq;
        self.seq += n;
        b
    }

    // ---- 入力欄 ----
    pub(super) fn reset_fields(&mut self) {
        self.mem.clear();
        self.mem_focus = None;
    }

    pub(super) fn field_text(&self, key: &str) -> String {
        self.fields.iter().find(|f| f.key == key).map(|f| f.value.clone()).or_else(|| self.mem.get(key).cloned()).unwrap_or_default()
    }

    pub(super) fn set_field(&mut self, gfx: &mut Gfx, key: &str, v: &str) {
        if let Some(i) = self.fields.iter().position(|f| f.key == key) {
            self.fields[i].value = v.to_string();
            self.render_field(gfx, i);
        } else {
            self.mem.insert(key.to_string(), v.to_string());
        }
    }

    pub(super) fn focus_key(&mut self, gfx: &mut Gfx, key: Option<&str>) {
        let i = key.and_then(|k| self.fields.iter().position(|f| f.key == k));
        self.set_focus(gfx, i);
    }

    fn set_focus(&mut self, gfx: &mut Gfx, i: Option<usize>) {
        let old = self.focus;
        self.focus = i;
        for k in [old, i].into_iter().flatten() {
            self.render_field(gfx, k);
        }
    }

    fn render_field(&mut self, gfx: &mut Gfx, i: usize) {
        let focused = self.focus == Some(i);
        let f = &mut self.fields[i];
        let shown = if f.secret { "●".repeat(f.value.chars().count()) } else { f.value.clone() };
        let s = format!("{}{}", shown, if focused { "｜" } else { "" });
        let (_, h) = f.text.set(gfx, &s, f.size, color::WHITE, 0.0, 0, 0.0);
        let w = f.rect[2] - f.rect[0];
        f.text.place(gfx, f.rect[0] + w * 0.02, (f.rect[1] + f.rect[3]) / 2.0 + h / 2.0);
    }

    /// 入力欄がキーを使ったか：None 使わない・Some(None) 使った・Some(Some(act)) 使って動く物がある
    pub(super) fn field_key(&mut self, gfx: &mut Gfx, key: &str) -> Option<Option<Act>> {
        let i = self.focus?;
        match key {
            "backspace" => {
                self.fields[i].value.pop();
                self.render_field(gfx, i);
                Some(None)
            }
            "enter" | "return" => self.fields[i].submit.clone().map(Some),
            "tab" => {
                let n = self.fields.len();
                self.set_focus(gfx, Some((i + 1) % n));
                Some(None)
            }
            "space" => Some(None),
            k if k.chars().count() == 1 => Some(None),
            _ => None,
        }
    }

    /// 文字の入力。入力欄が使ったら true
    pub(super) fn field_type(&mut self, gfx: &mut Gfx, t: &str) -> bool {
        let Some(i) = self.focus else { return false };
        let f = &mut self.fields[i];
        for ch in t.chars() {
            if ch.is_control() {
                continue;
            }
            if let Some(cs) = &f.chars {
                if !cs.contains(ch) {
                    continue;
                }
            }
            if f.limit > 0 && f.value.chars().count() >= f.limit {
                break;
            }
            f.value.push(ch);
        }
        self.render_field(gfx, i);
        true
    }

    // ---- 文字 ----
    pub(super) fn set_text(&mut self, gfx: &mut Gfx, id: TextId, s: &str) {
        if let Some(t) = self.texts.get_mut(id.0) {
            t.s = s.to_string();
            let (w, h) = t.text.set(gfx, s, t.st.size, t.st.color, t.st.wrap, t.st.align, t.st.pad);
            draw::place_text(gfx, &t.text, t.x, t.y, &t.st, w, h);
        }
    }

    /// 名前（ボタンの文字・入力欄の key・目印・文字）の四角。手前の物から探す
    pub(super) fn find(&self, name: &str) -> Option<[f64; 4]> {
        if let Some((_, r)) = self.marks.iter().rev().find(|(n, _)| n == name) {
            return Some(*r);
        }
        if let Some(w) = self.widgets.iter().rev().find(|w| w.label == name && (w.click.is_some() || w.field.is_some())) {
            return Some(w.rect);
        }
        self.texts.iter().rev().find(|t| t.s == name).map(|t| {
            let (w, h) = t.text.size();
            let (x, y) = (t.x - w * t.st.anchor.0, t.y + h * t.st.anchor.1);
            [x, y - h, x + w, y]
        })
    }
    /// 部品の名前の一覧（調べる用）
    pub(super) fn names(&self) -> Vec<String> {
        self.marks.iter().map(|m| format!("目印:{}", m.0)).chain(self.widgets.iter().filter(|w| !w.label.is_empty()).map(|w| format!("ボタン:{}", w.label)))
            .chain(self.texts.iter().map(|t| format!("文字:{}", t.s))).collect()
    }

    // ---- マウス ----
    fn hit(&self, x: f64, y: f64) -> Option<usize> {
        self.widgets.iter().rposition(|w| inside(w.rect, x, y))
    }

    fn paint(&self, gfx: &mut Gfx, i: usize) {
        let w = &self.widgets[i];
        if let Some(l) = &w.look {
            let c = if self.pressed == Some(i) {
                color::pressed(l.base)
            } else if self.hover == Some(i) && (w.click.is_some() || w.field.is_some()) {
                color::highlight(l.base)
            } else {
                l.base
            };
            draw::set_rect(gfx, l.mesh, l.rect, c);
        }
    }

    pub(super) fn hover_at(&mut self, gfx: &mut Gfx, x: f64, y: f64) {
        let h = self.hit(x, y);
        if h != self.hover {
            let old = self.hover;
            self.hover = h;
            for k in [old, h].into_iter().flatten() {
                self.paint(gfx, k);
            }
            self.hover_t = 0.0;
            if let Some(t) = self.tip.take() {
                t.remove(gfx);
            }
        }
    }

    /// 押した：None 何も無い・Some(None) 部品はあるが動く物は無い・Some(Some(act))
    pub(super) fn press(&mut self, gfx: &mut Gfx, x: f64, y: f64, button: i64) -> Option<Option<Act>> {
        let i = self.hit(x, y)?;
        if let Some(t) = self.tip.take() {
            t.remove(gfx);
        }
        if let Some(f) = self.widgets[i].field {
            self.set_focus(gfx, Some(f));
            return Some(None);
        }
        let w = &self.widgets[i];
        let act = if button == 1 {
            w.right.clone()
        } else if button == 0 {
            match &w.click {
                Some(Click::Act(a)) => Some(a.clone()),
                Some(Click::At(f)) => {
                    let r = w.rect;
                    let fx = ((x - r[0]) / (r[2] - r[0]).max(1e-9)).clamp(0.0, 1.0);
                    let fy = ((y - r[1]) / (r[3] - r[1]).max(1e-9)).clamp(0.0, 1.0);
                    Some(f(fx, fy))
                }
                None => None,
            }
        } else {
            None
        };
        if act.is_some() {
            self.pressed = Some(i);
            self.paint(gfx, i);
        }
        Some(act)
    }

    pub(super) fn release(&mut self, gfx: &mut Gfx) {
        if let Some(i) = self.pressed.take() {
            if i < self.widgets.len() {
                self.paint(gfx, i);
            }
        }
    }

    pub(super) fn wheel_at(&self, x: f64, y: f64, d: f64) -> Option<Act> {
        self.wheels.iter().rev().find(|(r, _)| inside(*r, x, y)).map(|(_, f)| f(d))
    }

    /// 説明（ツールチップ）を出す
    pub(super) fn tick(&mut self, gfx: &mut Gfx, dt: f64, mouse: (f64, f64)) {
        let Some(i) = self.hover else { return };
        let Some(tip) = self.widgets.get(i).and_then(|w| w.tip.clone()) else { return };
        self.hover_t += dt;
        if self.hover_t > 0.4 && self.tip.is_none() {
            let st = Txt::new(0.02).bg(color::rgba(0.05, 0.06, 0.08, 0.95)).wrap(0.5).pad(0.006);
            let hw = super::half_width(gfx);
            let (mut t, w, _h) = draw::make_text(gfx, self.root, &tip, mouse.0 + 0.015, mouse.1 - 0.03, &st, self.base_bin + 19_000);
            // 画面の右からはみ出すなら左へ
            if mouse.0 + 0.015 + w > hw - 0.01 {
                t.place(gfx, hw - 0.01 - w, mouse.1 - 0.03);
            }
            t.set_bin(gfx, self.base_bin + 19_000);
            self.tip = Some(t);
        }
    }
}

/// 部品を作る道具（Screen::build に渡す）
pub struct Builder<'a> {
    pub gfx: &'a mut Gfx,
    layer: &'a mut Layer,
}

impl<'a> Builder<'a> {
    pub(super) fn new(gfx: &'a mut Gfx, layer: &'a mut Layer) -> Self {
        Builder { gfx, layer }
    }

    /// この画面の根のノード（自分で描くとき）
    pub fn node(&self) -> usize {
        self.layer.root
    }
    /// 次の描く順（n 個ぶん取る）
    pub fn next_bin(&mut self, n: i32) -> i32 {
        self.layer.bin(n.max(1))
    }
    /// 画面の上の x の端（縦横比の半分）
    pub fn half_width(&self) -> f64 {
        super::half_width(self.gfx)
    }

    fn add(&mut self, w: Widget) -> usize {
        self.layer.widgets.push(w);
        self.layer.widgets.len() - 1
    }

    /// 目印を付ける（自動プレイ・試しが [`super::Ui::find`] で探す）
    pub fn mark(&mut self, name: &str, r: [f64; 4]) {
        self.layer.marks.push((name.to_string(), r));
    }

    // ---- 形 ----
    /// 色の四角（[x0, y0, x1, y1]）
    pub fn rect(&mut self, r: [f64; 4], c: Rgba) -> usize {
        let bin = self.layer.bin(1);
        draw::rect_mesh(self.gfx, self.layer.root, r, c, None, bin)
    }
    /// 板（真ん中 (x, y)・幅 w・高さ h）
    pub fn panel(&mut self, x: f64, y: f64, w: f64, h: f64, c: Rgba) -> usize {
        self.rect(centered(x, y, w, h), c)
    }
    /// 画像（真ん中 (x, y)・幅 w・高さ h。alpha で薄く）
    pub fn image(&mut self, tex: usize, x: f64, y: f64, w: f64, h: f64, alpha: f32) -> usize {
        let bin = self.layer.bin(1);
        draw::rect_mesh(self.gfx, self.layer.root, centered(x, y, w, h), [1.0, 1.0, 1.0, alpha], Some(tex), bin)
    }
    /// 三角形の集まり（点を 3 つずつ）
    pub fn tris(&mut self, pts: &[[f64; 2]], c: Rgba) -> Option<usize> {
        let bin = self.layer.bin(1);
        draw::tri_mesh(self.gfx, self.layer.root, pts, c, bin)
    }
    /// 折れ線（太さ width）
    pub fn lines(&mut self, lines: &[Vec<[f64; 2]>], width: f64, c: Rgba) -> Option<usize> {
        self.tris(&draw::line_tris(lines, width), c)
    }
    /// 塗った円
    pub fn disc(&mut self, x: f64, y: f64, r: f64, c: Rgba) -> Option<usize> {
        self.tris(&draw::disc_tris(x, y, r, 32), c)
    }
    /// 輪
    pub fn ring(&mut self, x: f64, y: f64, r0: f64, r1: f64, c: Rgba) -> Option<usize> {
        self.tris(&draw::ring_tris(x, y, r0, r1, 40), c)
    }

    // ---- 文字 ----
    /// 文字（(x, y) に st.anchor で合わせる）
    pub fn text(&mut self, s: &str, x: f64, y: f64, st: Txt) -> TextId {
        let bin = self.layer.bin(2);
        let (t, _, _) = draw::make_text(self.gfx, self.layer.root, s, x, y, &st, bin);
        self.layer.texts.push(TextItem { text: t, s: s.to_string(), st, x, y });
        TextId(self.layer.texts.len() - 1)
    }
    /// 文字の大きさ (幅, 高さ)
    pub fn text_size(&self, id: TextId) -> (f64, f64) {
        self.layer.texts.get(id.0).map(|t| t.text.size()).unwrap_or((0.0, 0.0))
    }

    // ---- 押せる物 ----
    /// ボタン（真ん中 (x, y)・幅 w・高さ h）。戻り値は部品の番号
    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, label: &str, x: f64, y: f64, w: f64, h: f64, st: Btn, act: Act) -> usize {
        let r = centered(x, y, w, h);
        let base = if st.enabled { st.color } else { color::DISABLED };
        let bin = self.layer.bin(1);
        let mesh = draw::rect_mesh(self.gfx, self.layer.root, r, base, st.tex, bin);
        if !label.is_empty() {
            let tc = if st.enabled { st.text_color } else { color::GRAY };
            let ts = Txt::new(st.text_size).color(tc);
            match st.left {
                Some(inset) => self.text(label, r[0] + inset, y, ts.left_mid()),
                None => self.text(label, x, y, ts.center()),
            };
        }
        self.add(Widget {
            rect: r,
            click: if st.enabled { Some(Click::Act(act)) } else { None },
            right: if st.enabled { st.right } else { None },
            look: Some(Look { mesh, rect: r, base }),
            tip: st.tip,
            field: None,
            label: label.to_string(),
        })
    }
    /// 押せる所（見えない）
    pub fn click_area(&mut self, r: [f64; 4], act: Act) -> usize {
        self.add(Widget { rect: r, click: Some(Click::Act(act)), right: None, look: None, tip: None, field: None, label: String::new() })
    }
    /// 押した場所の割合（0〜1、左下が 0）を受け取る所（見えない）
    pub fn click_at(&mut self, r: [f64; 4], f: impl Fn(f64, f64) -> Act + 'static) -> usize {
        self.add(Widget { rect: r, click: Some(Click::At(Rc::new(f))), right: None, look: None, tip: None, field: None, label: String::new() })
    }
    /// 部品に説明を付ける
    pub fn tip(&mut self, widget: usize, s: &str) {
        if let Some(w) = self.layer.widgets.get_mut(widget) {
            w.tip = Some(s.to_string());
        }
    }
    /// 説明だけの所（押しても何もしない）
    pub fn tip_area(&mut self, r: [f64; 4], s: &str) -> usize {
        self.add(Widget { rect: r, click: None, right: None, look: None, tip: Some(s.to_string()), field: None, label: String::new() })
    }
    /// ホイールを回すと動く所（d：回した量、上が正）
    pub fn wheel(&mut self, r: [f64; 4], f: impl Fn(f64) -> Act + 'static) {
        self.layer.wheels.push((r, Rc::new(f)));
    }

    /// 入力欄（真ん中 (x, y)・幅 w・高さ h）。値は cx.field_text(key)
    #[allow(clippy::too_many_arguments)]
    pub fn field(&mut self, key: &str, x: f64, y: f64, w: f64, h: f64, st: Fld) -> usize {
        let r = centered(x, y, w, h);
        let bin = self.layer.bin(1);
        let mesh = draw::rect_mesh(self.gfx, self.layer.root, r, st.color, None, bin);
        let tbin = self.layer.bin(2);
        let text = Text::new(self.gfx, self.layer.root, true, None, tbin);
        let value = self.layer.mem.get(key).cloned().unwrap_or(st.initial.clone());
        let fi = self.layer.fields.len();
        self.layer.fields.push(Field { key: key.to_string(), rect: r, value, limit: st.limit, chars: st.chars, submit: st.submit, size: st.size,
                                       secret: st.secret, text });
        let focus = match &self.layer.mem_focus {
            Some(k) => k == key,
            None => st.active,
        };
        if focus {
            self.layer.focus = Some(fi);
        }
        self.add(Widget { rect: r, click: None, right: None, look: Some(Look { mesh, rect: r, base: st.color }), tip: None, field: Some(fi), label: key.to_string() })
    }

    // ---- 値の行 ----
    /// 「ラベル ◀ 値 ▶」の行（x は行の真ん中のあたり。ラベルは x-0.38、値は x+0.2）。
    /// labels：選択肢の表示、idx：今の番号、make：選んだ番号 → Act（端は反対の端へ回る）。戻り値は値の文字
    pub fn stepper(&mut self, label: &str, x: f64, y: f64, labels: &[String], idx: usize, make: impl Fn(usize) -> Act + 'static) -> TextId {
        let n = labels.len().max(1);
        let idx = idx.min(n - 1);
        self.text(label, x - 0.38, y, Txt::scale(0.85).left_mid());
        let v = self.text(labels.get(idx).map(|s| s.as_str()).unwrap_or(""), x + 0.2, y, Txt::scale(0.85).center());
        let make = Rc::new(make);
        let (m1, m2) = (make.clone(), make);
        self.button("◀", x + 0.06, y, 0.045, 0.045, Btn::new(), m1((idx + n - 1) % n));
        self.button("▶", x + 0.34, y, 0.045, 0.045, Btn::new(), m2((idx + 1) % n));
        v
    }

    /// ON / OFF の行
    pub fn toggle(&mut self, label: &str, x: f64, y: f64, on: bool, make: impl Fn(bool) -> Act + 'static) -> TextId {
        let labels = vec!["ON".to_string(), "OFF".to_string()];
        self.stepper(label, x, y, &labels, if on { 0 } else { 1 }, move |i| make(i == 0))
    }

    /// 「ラベル ◀ ━━●━━ ▶ 値」の行。棒を押すとその位置の番号、◀ ▶ で 1 つずつ（端で止まる）
    pub fn slider(&mut self, label: &str, x: f64, y: f64, labels: &[String], idx: usize, make: impl Fn(usize) -> Act + 'static) -> TextId {
        let n = labels.len().max(1);
        let idx = idx.min(n - 1);
        let (x0, x1) = (x + 0.04, x + 0.3);
        self.text(label, x - 0.38, y, Txt::scale(0.85).left_mid());
        let v = self.text(labels.get(idx).map(|s| s.as_str()).unwrap_or(""), x + 0.43, y, Txt::scale(0.85).center());
        let make = Rc::new(make);
        let bar = [x0, y - 0.006, x1, y + 0.006];
        let bin = self.layer.bin(1);
        let mesh = draw::rect_mesh(self.gfx, self.layer.root, bar, color::rgb(0.35, 0.38, 0.42), None, bin);
        let mk = make.clone();
        let wi = self.add(Widget {
            rect: [x0 - 0.01, y - 0.02, x1 + 0.01, y + 0.02],
            click: Some(Click::At(Rc::new(move |fx, _| mk(((fx * (n - 1) as f64).round() as usize).min(n - 1))))),
            right: None,
            look: Some(Look { mesh, rect: bar, base: color::rgb(0.35, 0.38, 0.42) }),
            tip: None,
            field: None,
            label: String::new(),
        });
        let _ = wi;
        let kx = x0 + (x1 - x0) * idx as f64 / ((n - 1).max(1)) as f64;
        self.panel(kx, y, 0.014, 0.04, color::rgb(0.9, 0.75, 0.3));
        let (m1, m2) = (make.clone(), make);
        self.button("◀", x0 - 0.04, y, 0.035, 0.04, Btn::new(), m1(idx.saturating_sub(1)));
        self.button("▶", x1 + 0.04, y, 0.035, 0.04, Btn::new(), m2((idx + 1).min(n - 1)));
        v
    }

    /// ページ送り「◀ 前  n/m  次 ▶」（真ん中 (x, y)）。make：行き先のページ → Act（範囲の外は作らない）
    pub fn pager(&mut self, x: f64, y: f64, page: usize, pages: usize, make: impl Fn(usize) -> Act + 'static) {
        let pages = pages.max(1);
        self.button("◀ 前", x - 0.2, y, 0.14, 0.05, Btn::new().enabled(page > 0), make(page.saturating_sub(1)));
        self.text(&format!("{}/{}", page + 1, pages), x, y, Txt::scale(0.8).center());
        self.button("次 ▶", x + 0.2, y, 0.14, 0.05, Btn::new().enabled(page + 1 < pages), make((page + 1).min(pages - 1)));
    }
}
