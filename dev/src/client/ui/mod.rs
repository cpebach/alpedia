//! 画面の上の UI の道具（メニュー・パネル・HUD・MOD の画面が使う、ただ 1 つの仕組み）。
//!
//! # 座標
//! 画面の上（overlay）：縦の高さが 1、真ん中が原点、x は右・y は上（x は ±縦横比/2 まで）。
//!
//! # 画面（[`Screen`]）と重なり（[`Ui`]）
//! 画面は [`Screen::build`] で部品を作る（[`Builder`]）。中身が変わったら `cx.rebuild()` で作り直すのが基本
//! （部品は安いので、押すたびに作り直してよい）。画面は重ねられ、いちばん上の画面が入力を受ける。
//! `Ui<C>` の C は、画面がさわってよいアプリの中身（メニューなら [`crate::client::menu::MenuCtx`]、遊ぶ画面なら
//! そこで決める型）。入力は `ui.event(gfx, app, &ev)`、毎フレーム `ui.update(gfx, app, dt)`。
//!
//! # 押したときの動き（[`Act`]）
//! ボタンなどには [`Act`] を渡す。いちばん簡単なのは、画面を書き換える関数 [`Act::on`]：
//! ```ignore
//! b.button("遊ぶ", 0.5, 0.1, 0.3, 0.07, Btn::new(), Act::on(|m: &mut MainMenu, cx: &mut Cx<MenuCtx>| {
//!     m.play(cx);
//!     cx.rebuild();
//! }));
//! ```
//! 値（自分の enum など）を入れた `Act::new(MyAct::Play)` も使え、そのときは [`Screen::on_action`] に届く
//! （`act.get::<MyAct>()` で取り出す）。
//!
//! # 部品（[`Builder`] のメソッド）
//! - 板：`panel`・`rect`（色）、`image`（テクスチャ）、線：`lines`、円：`disc`・`ring`、三角形：`tris`
//! - 文字：`text`（[`Txt`]：大きさ・色・そろえ・折り返し・合わせる所・下地）。戻り値の [`TextId`] で
//!   あとから `cx.set_text(id, ..)` できる
//! - ボタン：`button`（[`Btn`]：色・文字の大きさ・左寄せ・押せない・右クリック・説明（ツールチップ））。
//!   マウスが乗ると明るく、押している間は少し暗く
//! - 押せる所だけ：`click_area`（色なし）、`click_at`（押した場所の割合 0〜1 を受け取る。棒・地図）
//! - 入力欄：`field`（[`Fld`]：最初の値・文字数・使える文字・Enter の動き・伏せ字）。値は `cx.field_text(key)`。
//!   作り直しても、同じ key の欄は入力中の値とフォーカスを保つ（`cx.reset_fields()` で忘れる）
//! - 値の行：`stepper`（ラベル ◀ 値 ▶）・`slider`（ラベル ◀ ━━●━━ ▶ 値）。選んだ番号を Act にする関数を渡す
//! - ページ：`pager`（◀ 前  n/m  次 ▶）、ホイール：`wheel`（四角の中で回すと Act）
//! - 説明：`tip`（部品にマウスを少し置くと出る）
//! - 自分で描く：`node()`（この画面の根のノード）と `next_bin()`（描く順）
//!
//! # HUD・MOD の画面（[`Overlay`]）
//! 画面の重なりとは別に、ずっと出しておく箱（目標の箱・会話の箱・印）には [`Overlay`] を使う。
//! 部品を作って番号（[`OvId`]）を持ち、文字・場所・色・見せる／隠すを変える。押せる部品は `click(x, y)` で
//! Act を返す（遊ぶ画面が入力を渡す）。
//!
//! # 描く順
//! 画面の重なりの部品は bin 1,000,000 から（重なりごとに 20,000 ずつ上）、作った順に手前。
//! [`Overlay`] は作るときに決める（HUD は 100,000 あたり、など。画面の重なりより下になる）。

pub mod draw;
mod layer;
mod overlay;

use std::any::Any;
use std::rc::Rc;

use crate::client::gfx::Gfx;
use crate::view::Event;

pub use draw::{color, Txt, TEXT_UNIT};
pub use layer::{Btn, Builder, Click, Fld, Layer, TextId};
pub use overlay::{OvId, Overlay};

/// 押したときの動き。中身は何でもよい（[`Act::new`]）。[`Act::on`] で作った物は、画面を直接書き換える
#[derive(Clone)]
pub struct Act(pub(crate) Rc<dyn Any>);

/// Act::on の中身（画面の型は呼ぶときに確かめる）
type HandlerFn<C> = dyn Fn(&mut dyn Any, &mut Cx<'_, C>);
struct Handler<C: 'static>(Rc<HandlerFn<C>>);

impl Act {
    /// 値を入れる（[`Screen::on_action`] に届く）
    pub fn new<T: 'static>(v: T) -> Act {
        Act(Rc::new(v))
    }
    /// 画面 S を書き換える関数（S は押された画面の型。違えば何もしない）
    pub fn on<S: 'static, C: 'static>(f: impl Fn(&mut S, &mut Cx<'_, C>) + 'static) -> Act {
        let h: Rc<HandlerFn<C>> = Rc::new(move |any: &mut dyn Any, cx: &mut Cx<'_, C>| {
            if let Some(s) = any.downcast_mut::<S>() {
                f(s, cx);
            }
        });
        Act(Rc::new(Handler(h)))
    }
    /// 入れた値（型が違えば None）
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.downcast_ref::<T>()
    }
    pub fn is<T: 'static>(&self) -> bool {
        self.0.is::<T>()
    }
}

impl std::fmt::Debug for Act {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Act")
    }
}

/// 画面を Any として扱うための道具（どの型にも自動で付く）
pub trait AsAny: Any {
    fn as_any_mut(&mut self) -> &mut dyn Any;
}
impl<T: Any> AsAny for T {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// 画面 1 つ（メニュー・インベントリ・設定など）。必要なメソッドだけ書く
#[allow(unused_variables)]
pub trait Screen<C: 'static>: AsAny {
    /// 部品を作る（開いたとき・cx.rebuild() のあと）
    fn build(&mut self, b: &mut Builder<'_>, app: &mut C);
    /// Act::new で作った Act が押された
    fn on_action(&mut self, cx: &mut Cx<'_, C>, act: &Act) {}
    /// 毎フレーム
    fn update(&mut self, cx: &mut Cx<'_, C>, dt: f64) {}
    /// キーを押した（入力欄が使わなかった物）。true なら使った
    fn on_key(&mut self, cx: &mut Cx<'_, C>, key: &str) -> bool {
        false
    }
    /// キーを離した
    fn on_key_up(&mut self, cx: &mut Cx<'_, C>, key: &str) -> bool {
        false
    }
    /// 文字の入力（入力欄が無いとき）
    fn on_text(&mut self, cx: &mut Cx<'_, C>, t: &str) -> bool {
        false
    }
    /// 部品の無い所を押した（button：0 左・1 右・2 真ん中）
    fn on_click_empty(&mut self, cx: &mut Cx<'_, C>, x: f64, y: f64, button: i64) -> bool {
        false
    }
    /// マウスを離した
    fn on_release(&mut self, cx: &mut Cx<'_, C>, x: f64, y: f64, button: i64) {}
    /// マウスが動いた
    fn on_move(&mut self, cx: &mut Cx<'_, C>, x: f64, y: f64) {}
    /// ホイール（上が正）。ホイールの所（Builder::wheel）が使わなかったとき
    fn on_wheel(&mut self, cx: &mut Cx<'_, C>, d: f64, x: f64, y: f64) -> bool {
        false
    }
    /// 閉じるとき（部品は Ui が消す）
    fn on_close(&mut self, app: &mut C) {}
}

/// 画面のメソッドに渡す物：画面・アプリの中身・この画面の部品と、重なりへの頼みごと
pub struct Cx<'a, C: 'static> {
    pub gfx: &'a mut Gfx,
    pub app: &'a mut C,
    pub layer: &'a mut Layer,
    /// マウスの位置（画面の上の座標）
    pub mouse: (f64, f64),
    req: &'a mut Req<C>,
}

struct Req<C: 'static> {
    close: bool,
    close_all: bool,
    rebuild: bool,
    open: Vec<Box<dyn Screen<C>>>,
}

impl<C> Default for Req<C> {
    fn default() -> Self {
        Req { close: false, close_all: false, rebuild: false, open: vec![] }
    }
}

impl<'a, C: 'static> Cx<'a, C> {
    /// この画面を閉じる
    pub fn close(&mut self) {
        self.req.close = true;
    }
    /// 全部の画面を閉じる
    pub fn close_all(&mut self) {
        self.req.close_all = true;
    }
    /// 上に画面を開く
    pub fn open(&mut self, s: Box<dyn Screen<C>>) {
        self.req.open.push(s);
    }
    /// 部品を作り直す（このメソッドのあとで）
    pub fn rebuild(&mut self) {
        self.req.rebuild = true;
    }
    /// 文字を変える（同じ見た目で）
    pub fn set_text(&mut self, id: TextId, s: &str) {
        self.layer.set_text(self.gfx, id, s);
    }
    /// 入力欄の値（無ければ空）
    pub fn field_text(&self, key: &str) -> String {
        self.layer.field_text(key)
    }
    /// 入力欄の値を変える
    pub fn set_field(&mut self, key: &str, v: &str) {
        self.layer.set_field(self.gfx, key, v);
    }
    /// 入力欄にフォーカス（None で外す）
    pub fn focus(&mut self, key: Option<&str>) {
        self.layer.focus_key(self.gfx, key);
    }
    /// 入力欄の値の覚えを捨てる（次の作り直しで、最初の値になる。ページを替えるとき）
    pub fn reset_fields(&mut self) {
        self.layer.reset_fields();
    }
}

struct Entry<C: 'static> {
    screen: Box<dyn Screen<C>>,
    layer: Layer,
}

/// 画面の重なり（いちばん上が入力を受ける）とマウスの位置
pub struct Ui<C: 'static> {
    stack: Vec<Entry<C>>,
    /// マウスの位置（画面の上の座標）
    pub mouse: (f64, f64),
}

impl<C: 'static> Default for Ui<C> {
    fn default() -> Self {
        Self::new()
    }
}

/// 窓の画素 → 画面の上の座標
pub fn to_ui(gfx: &Gfx, px: f64, py: f64) -> (f64, f64) {
    let (w, h) = gfx.size();
    let (w, h) = (w as f64, (h as f64).max(1.0));
    ((px - w / 2.0) / h, (h / 2.0 - py) / h)
}

/// 画面の上の x の端（縦横比の半分）
pub fn half_width(gfx: &Gfx) -> f64 {
    let (w, h) = gfx.size();
    w as f64 / (h as f64).max(1.0) / 2.0
}

impl<C: 'static> Ui<C> {
    pub fn new() -> Self {
        Ui { stack: vec![], mouse: (0.0, 0.0) }
    }

    /// 開いている画面の数
    /// マウスの位置を決める（UI の座標。動作の確かめ用）
    pub fn set_mouse(&mut self, x: f64, y: f64) {
        self.mouse = (x, y);
    }
    pub fn len(&self) -> usize {
        self.stack.len()
    }
    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }
    /// いちばん上の画面の部品を名前で探す（ボタンの文字・入力欄の key・目印。四角は画面の上の座標）
    pub fn find(&self, name: &str) -> Option<[f64; 4]> {
        self.stack.last()?.layer.find(name)
    }
    /// いちばん上の画面の部品の名前の一覧（調べる用）
    pub fn names(&self) -> Vec<String> {
        self.stack.last().map(|e| e.layer.names()).unwrap_or_default()
    }
    /// いちばん上の画面が S か
    pub fn top_is<S: 'static>(&mut self) -> bool {
        self.stack.last_mut().map(|e| (*e.screen).as_any_mut().is::<S>()).unwrap_or(false)
    }
    /// いちばん上の画面（型 S のとき）
    pub fn top_mut<S: 'static>(&mut self) -> Option<&mut S> {
        self.stack.last_mut().and_then(|e| (*e.screen).as_any_mut().downcast_mut::<S>())
    }

    /// 画面を開く（いちばん上に）
    pub fn open(&mut self, gfx: &mut Gfx, app: &mut C, s: Box<dyn Screen<C>>) {
        let depth = self.stack.len() as i32;
        let layer = Layer::new(gfx, 1_000_000 + depth * 20_000);
        self.stack.push(Entry { screen: s, layer });
        let i = self.stack.len() - 1;
        self.rebuild_at(gfx, app, i);
    }

    /// いちばん上の画面を閉じる
    pub fn close_top(&mut self, gfx: &mut Gfx, app: &mut C) {
        if let Some(i) = self.stack.len().checked_sub(1) {
            self.close_at(gfx, app, i);
        }
    }

    /// 全部閉じる
    pub fn close_all(&mut self, gfx: &mut Gfx, app: &mut C) {
        while !self.stack.is_empty() {
            self.close_top(gfx, app);
        }
    }

    fn close_at(&mut self, gfx: &mut Gfx, app: &mut C, i: usize) {
        if i >= self.stack.len() {
            return;
        }
        let mut e = self.stack.remove(i);
        e.screen.on_close(app);
        e.layer.destroy(gfx);
    }

    /// いちばん上の画面を作り直す
    pub fn rebuild_top(&mut self, gfx: &mut Gfx, app: &mut C) {
        if let Some(i) = self.stack.len().checked_sub(1) {
            self.rebuild_at(gfx, app, i);
        }
    }

    fn rebuild_at(&mut self, gfx: &mut Gfx, app: &mut C, i: usize) {
        let mouse = self.mouse;
        let e = &mut self.stack[i];
        e.layer.clear(gfx);
        {
            let mut b = Builder::new(gfx, &mut e.layer);
            e.screen.build(&mut b, app);
        }
        e.layer.after_build(gfx);
        e.layer.hover_at(gfx, mouse.0, mouse.1);
    }

    /// 画面 i のメソッドを呼んで、頼みごとをする
    fn call(&mut self, gfx: &mut Gfx, app: &mut C, i: usize, f: impl FnOnce(&mut dyn Screen<C>, &mut Cx<'_, C>)) {
        if i >= self.stack.len() {
            return;
        }
        let mut req = Req::default();
        {
            let Entry { screen, layer } = &mut self.stack[i];
            let mut cx = Cx { gfx, app, layer, mouse: self.mouse, req: &mut req };
            f(screen.as_mut(), &mut cx);
        }
        self.apply(gfx, app, i, req);
    }

    fn apply(&mut self, gfx: &mut Gfx, app: &mut C, i: usize, req: Req<C>) {
        if req.close_all {
            self.close_all(gfx, app);
        } else if req.close {
            self.close_at(gfx, app, i);
        } else if req.rebuild {
            self.rebuild_at(gfx, app, i);
        }
        for s in req.open {
            self.open(gfx, app, s);
        }
    }

    /// Act を画面 i に届ける
    fn dispatch(&mut self, gfx: &mut Gfx, app: &mut C, i: usize, act: Act) {
        self.call(gfx, app, i, |s, cx| {
            if let Some(h) = act.0.downcast_ref::<Handler<C>>() {
                let f = h.0.clone();
                f(s.as_any_mut(), cx);
            } else {
                s.on_action(cx, &act);
            }
        });
    }

    /// 外から Act をいちばん上の画面に届ける（HUD のボタンなど）
    pub fn send(&mut self, gfx: &mut Gfx, app: &mut C, act: Act) {
        if let Some(i) = self.stack.len().checked_sub(1) {
            self.dispatch(gfx, app, i, act);
        }
    }

    /// 毎フレーム（全部の画面の update と、説明の表示）
    pub fn update(&mut self, gfx: &mut Gfx, app: &mut C, dt: f64) {
        let mut i = 0;
        while i < self.stack.len() {
            let n = self.stack.len();
            self.call(gfx, app, i, |s, cx| s.update(cx, dt));
            if self.stack.len() >= n {
                i += 1;
            }
        }
        if let Some(e) = self.stack.last_mut() {
            e.layer.tick(gfx, dt, self.mouse);
        }
    }

    /// 入力を渡す。画面が開いていて使ったら true（遊ぶ画面は、false のときだけ自分で使う）
    pub fn event(&mut self, gfx: &mut Gfx, app: &mut C, ev: &Event) -> bool {
        let kind = ev.kind.as_str();
        if kind == "cursor" || kind == "touch:move" {
            self.mouse = to_ui(gfx, ev.a, ev.b);
            let Some(i) = self.stack.len().checked_sub(1) else { return false };
            let (x, y) = self.mouse;
            self.stack[i].layer.hover_at(gfx, x, y);
            self.call(gfx, app, i, |s, cx| s.on_move(cx, x, y));
            return true;
        }
        let Some(i) = self.stack.len().checked_sub(1) else { return false };
        let (x, y) = self.mouse;
        match kind {
            "button" | "touch:start" | "touch:end" => {
                let (down, button) = match kind {
                    "button" => (ev.a > 0.5, ev.n),
                    "touch:start" => {
                        self.mouse = to_ui(gfx, ev.a, ev.b);
                        (true, 0)
                    }
                    _ => (false, 0),
                };
                let (x, y) = self.mouse;
                if down {
                    self.stack[i].layer.hover_at(gfx, x, y);
                    match self.stack[i].layer.press(gfx, x, y, button) {
                        Some(Some(act)) => self.dispatch(gfx, app, i, act),
                        Some(None) => {}
                        None => self.call(gfx, app, i, |s, cx| {
                            s.on_click_empty(cx, x, y, button);
                        }),
                    }
                } else {
                    self.stack[i].layer.release(gfx);
                    self.call(gfx, app, i, |s, cx| s.on_release(cx, x, y, button));
                }
                true
            }
            k if k.starts_with("key:") => {
                let key = &k[4..];
                if ev.a > 0.5 {
                    match self.stack[i].layer.field_key(gfx, key) {
                        Some(Some(act)) => self.dispatch(gfx, app, i, act),
                        Some(None) => {}
                        None => self.call(gfx, app, i, |s, cx| {
                            s.on_key(cx, key);
                        }),
                    }
                } else {
                    self.call(gfx, app, i, |s, cx| {
                        s.on_key_up(cx, key);
                    });
                }
                true
            }
            k if k.starts_with("text:") => {
                let t = &k[5..];
                if !self.stack[i].layer.field_type(gfx, t) {
                    self.call(gfx, app, i, |s, cx| {
                        s.on_text(cx, t);
                    });
                }
                true
            }
            "wheel" => {
                if ev.a != 0.0 {
                    match self.stack[i].layer.wheel_at(x, y, ev.a) {
                        Some(act) => self.dispatch(gfx, app, i, act),
                        None => self.call(gfx, app, i, |s, cx| {
                            s.on_wheel(cx, ev.a, x, y);
                        }),
                    }
                }
                true
            }
            "mouse" => true,
            _ => false,
        }
    }
}
