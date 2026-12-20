//! 起動時のメニュー画面：遊び方を選んで始める・続きから（ワールドの一覧）・詳しく設定して作る・シナリオ・
//! ワールド設定・MOD の選択・削除・ゲーム設定・マルチプレイ（LAN）・参加の準備・MOD のエラー。
//!
//! メニューは [`MainMenu`]（[`Screen`]）を `Ui<MenuCtx>` に開いて使う。アプリへの頼みごと（遊ぶ・終わる）は
//! [`MenuCtx::out`] に入れ、アプリからの知らせ（読み込めなかった など）は [`MenuCtx::notice`] で受け取る。
//! ほかの担当の仕組み（新しいワールドを作る・LAN・参加・キー設定の画面）は [`MenuHost`] の口から使う。

pub mod mods;
pub mod worlds;

use std::any::Any;
use std::collections::BTreeSet;

use serde_json::json;

use crate::client::sound;
use crate::client::ui::{color, Act, Btn, Builder, Cx, Fld, Screen, TextId, Txt, TEXT_UNIT};
use crate::client::gfx::Rgba;
use crate::util::{Val, ValExt};
use worlds::*;

/// ワールド名に使える文字
pub const NAME_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
pub const RESOLUTIONS: [(i64, i64); 5] = [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)];
/// 構築物の読み込み距離（m）。いちばん右の 0 は「全部」
pub const LOAD_STEPS: [f64; 10] = [50.0, 100.0, 200.0, 300.0, 400.0, 600.0, 1000.0, 1500.0, 2500.0, 0.0];
/// 機能処理の距離（m）。いちばん右の 0 は「全部」
pub const PROCESS_STEPS: [f64; 9] = [50.0, 100.0, 200.0, 400.0, 800.0, 1500.0, 3000.0, 6000.0, 0.0];
/// 遠くの地形を細かく描く距離の選択肢（m。A-49）
pub const FAR_DETAIL_STEPS: [i64; 8] = [360, 500, 750, 1000, 1500, 2000, 3000, 5000];
/// ワールドの一覧の 1 ページの行数
pub const PAGE_SIZE: usize = 6;
/// MOD の画面の 1 ページの行数
pub const MOD_ROWS: usize = 6;
/// 惑星（ID, 表示）
pub const PLANETS: [(&str, &str); 2] = [("terra", "球体（テラ）"), ("gaia", "地球型（ガイア）")];
/// 遊び方（ID, 表示, 説明）
pub const MODES: [(&str, &str, &str); 2] = [("creative", "クリエイティブ", "何でも置ける（資源なし）"), ("survival", "サバイバル", "置くのに資源が要る・目標がある")];

fn mode_note(m: &str) -> &'static str {
    MODES.iter().find(|x| x.0 == m).map(|x| x.2).unwrap_or("")
}

// ---------------------------------------------------------------------------
// アプリとのやりとり
// ---------------------------------------------------------------------------

/// メニューからアプリへの頼みごと
#[derive(Clone, Debug, PartialEq)]
pub enum MenuOut {
    /// このワールドで遊ぶ
    Play(String),
    /// 終わる
    Quit,
}

/// アプリからメニューへの知らせ
#[derive(Clone, Debug)]
pub enum MenuNotice {
    /// 知らせの文を出して最初の画面へ
    Error(String),
    /// MOD のエラーでワールドを始められなかった（ワールド名, エラー）
    LoadErrors(String, Vec<String>),
    /// 参加できなかった（マルチプレイの画面へ）
    JoinFailed(String),
}

/// LAN で公開中のワールド 1 つ
#[derive(Clone, Debug)]
pub struct LanWorld {
    pub ip: String,
    pub port: u16,
    /// {"world", "host", "players", "locked"}
    pub info: Val,
}

/// LAN で公開中のワールドを探す係（担当：通信）
pub trait LanBrowser {
    fn worlds(&mut self) -> Vec<LanWorld>;
    /// 知らせを受け取れないときの理由
    fn error(&self) -> Option<String> {
        None
    }
    fn close(&mut self) {}
}

/// マルチプレイに参加する準備（MOD・ワールドを受け取る。担当：通信）
#[allow(unused_variables)]
pub trait Joiner {
    /// 今していること（画面に出す）
    fn status(&self) -> String;
    /// ホストの MOD に、自分の物と違うプログラムがあるとき、その MOD の名前（動かしてよいか聞く）
    fn consent(&self) -> Option<Vec<String>> {
        None
    }
    /// 聞いたことへの答え
    fn answer_consent(&mut self, yes: bool) {}
    fn cancel(&mut self);
    fn cancelled(&self) -> bool;
    fn error(&self) -> Option<String>;
    fn done(&self) -> bool;
    /// 受け取ったもの（アプリが遊ぶ画面を開くのに使う）
    fn take_result(&mut self) -> Option<Box<dyn Any>>;
}

/// メニューが使う、ほかの担当の仕組みの口（アプリが入れる）
#[allow(unused_variables)]
pub trait MenuHost {
    /// 新しいワールドを作る（選んだ MOD に依存する MOD も入れる。ワールドの形を決める MOD があればその形で）
    fn create_world(&mut self, name: &str, patch: &Val, mods: &[String], planet: &str) -> Result<(), String> {
        crate::core::newworld::create_world(name, mods, patch.as_object(), planet).map(|_| ())
    }
    /// LAN の公開を探す係（無ければ None）
    fn lan_browser(&mut self) -> Option<Box<dyn LanBrowser>> {
        None
    }
    /// 参加を始める
    fn join(&mut self, host: &str, port: u16, name: &str, password: &str) -> Result<Box<dyn Joiner>, String> {
        Err("マルチプレイの仕組みがまだありません".into())
    }
    /// 「操作とキー設定」の画面（無ければ None）。cfg の controls を書き換えて保存する
    fn keys_panel(&mut self) -> Option<Box<dyn Screen<MenuCtx>>> {
        None
    }
    /// 参加するときの既定のポート
    fn default_port(&self) -> u16 {
        47620
    }
}

/// 何もしない口（試し・ほかの担当がまだのとき）
pub struct NoHost;
impl MenuHost for NoHost {}

/// メニューの画面がさわってよい中身
pub struct MenuCtx {
    /// ゲーム設定（config/settings.json）
    pub cfg: Val,
    pub out: Vec<MenuOut>,
    pub notice: Option<MenuNotice>,
    pub host: Box<dyn MenuHost>,
    /// 参加の準備中
    pub joining: Option<Box<dyn Joiner>>,
}

impl MenuCtx {
    pub fn new(cfg: Val, host: Box<dyn MenuHost>) -> Self {
        MenuCtx { cfg, out: vec![], notice: None, host, joining: None }
    }
}

// ---------------------------------------------------------------------------
// 画面
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Page {
    Main,
    Scenarios(usize),
    Multi,
    Joining,
    LoadErrors(String, Vec<String>),
    New,
    Mods { for_new: bool, page: usize, note: String },
    Delete(String),
    WorldSettings,
    GameSettings,
}

/// 新規作成の入力（MOD の画面へ行って戻っても残す）
#[derive(Clone, Debug)]
struct NewOpts {
    planet: String,
    voxel_size: f64,
    gravity_scale: f64,
    cleanup: bool,
    full_rigid: bool,
    mode: String,
    mods: BTreeSet<String>,
}

/// ワールド設定の入力
#[derive(Clone, Debug)]
struct WsEdit {
    name: String,
    settings: Val,
    mods: BTreeSet<String>,
}

/// 起動時のメニュー
pub struct MainMenu {
    page: Page,
    selected: Option<String>,
    page_index: usize,
    status: String,
    new: Option<NewOpts>,
    ws: Option<WsEdit>,
    /// ゲーム設定の入力（保存するまで本物の設定は変えない）
    gs: Option<Val>,
    keys_opened: bool,
    browser: Option<Box<dyn LanBrowser>>,
    lan: Vec<LanWorld>,
    lan_key: String,
    lan_t: f64,
    join_text: Option<TextId>,
    consent_shown: bool,
}

/// 押したら画面を書き換えて作り直す
fn on(f: impl Fn(&mut MainMenu, &mut Cx<'_, MenuCtx>) + 'static) -> Act {
    Act::on(move |m: &mut MainMenu, cx: &mut Cx<'_, MenuCtx>| {
        f(m, cx);
        cx.rebuild();
    })
}

const C: (f64, f64) = (0.0, 0.0);
const L: (f64, f64) = (-0.5, 0.0);
const BS: (f64, f64) = (0.32, 0.055);
const LG: Rgba = color::LIGHT_GRAY;
const W: Rgba = color::WHITE;

/// 文字（前の画面の _text と同じ：大きさ scale・origin）
fn t(b: &mut Builder<'_>, s: &str, p: (f64, f64), scale: f64, origin: (f64, f64), c: Rgba) -> TextId {
    b.text(s, p.0, p.1, Txt::scale(scale).origin(origin.0, origin.1).color(c))
}
/// ボタン（前の画面の _button と同じ）
fn btn(b: &mut Builder<'_>, s: &str, p: (f64, f64), act: Act, size: (f64, f64), c: Option<Rgba>, enabled: bool) -> usize {
    b.button(s, p.0, p.1, size.0, size.1, Btn::new().color(c.unwrap_or(color::BUTTON)).text_size(TEXT_UNIT * 0.8).enabled(enabled), act)
}
fn panel(b: &mut Builder<'_>, p: (f64, f64), size: (f64, f64), c: Rgba) {
    b.panel(p.0, p.1, size.0, size.1, c);
}
fn rgb(r: f32, g: f32, bb: f32) -> Rgba {
    color::rgb(r, g, bb)
}

/// 数の一覧の中で cur にいちばん近い位置
fn idx_f(values: &[f64], cur: f64) -> usize {
    let mut best = 0;
    let mut bd = f64::INFINITY;
    for (i, v) in values.iter().enumerate() {
        let d = (v - cur).abs();
        if d < bd {
            best = i;
            bd = d;
        }
    }
    best
}
/// スライダーの位置（0 は「全部」で、ほかの値とは比べない）
fn idx_slider(values: &[f64], cur: f64) -> usize {
    if let Some(i) = values.iter().position(|v| *v == cur) {
        return i;
    }
    let mut best = 0;
    let mut bd = f64::INFINITY;
    for (i, v) in values.iter().enumerate() {
        let d = if *v == 0.0 { 1e18 } else { (v - cur).abs() };
        if d < bd {
            best = i;
            bd = d;
        }
    }
    best
}
fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{:.1}", v)
    } else {
        format!("{v}")
    }
}
fn cut(s: &str, n: usize, keep: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() > n {
        c[..keep].iter().collect::<String>() + "…"
    } else {
        s.to_string()
    }
}

/// 値の行（ラベル ◀ 値 ▶）。set：選んだ番号で入力を変える
fn stepper(b: &mut Builder<'_>, label: &str, y: f64, labels: Vec<String>, idx: usize, set: impl Fn(&mut MainMenu, usize) + 'static) {
    let set = std::rc::Rc::new(set);
    b.stepper(label, 0.0, y, &labels, idx, move |i| {
        let s = set.clone();
        on(move |m, _| s(m, i))
    });
}
fn toggle(b: &mut Builder<'_>, label: &str, y: f64, v: bool, set: impl Fn(&mut MainMenu, bool) + 'static) {
    stepper(b, label, y, vec!["ON".into(), "OFF".into()], if v { 0 } else { 1 }, move |m, i| set(m, i == 0));
}

impl Default for MainMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl MainMenu {
    pub fn new() -> Self {
        MainMenu { page: Page::Main, selected: None, page_index: 0, status: String::new(), new: None, ws: None, gs: None, keys_opened: false,
                   browser: None, lan: vec![], lan_key: String::new(), lan_t: 0.0, join_text: None, consent_shown: false }
    }

    /// 知らせの文を出して最初の画面に（作り直しは呼ぶ側）
    pub fn error(&mut self, msg: &str) {
        self.status = msg.to_string();
        self.page = Page::Main;
    }

    /// 名前でページを開く（試し・撮影用。main・new・settings・multi・mods・scenarios。作り直しは呼ぶ側）
    pub fn show_page(&mut self, name: &str) {
        self.page = match name {
            "new" => Page::New,
            "settings" => Page::GameSettings,
            "multi" => Page::Multi,
            "joining" => Page::Joining,
            "scenarios" => Page::Scenarios(0),
            "mods" => {
                self.new = None;
                Page::Mods { for_new: true, page: 0, note: String::new() }
            }
            _ => Page::Main,
        };
    }

    fn go(&mut self, cx: &mut Cx<'_, MenuCtx>, p: Page) {
        if self.page != p {
            cx.reset_fields();
        }
        self.page = p;
    }

    fn back(&mut self, cx: &mut Cx<'_, MenuCtx>) {
        self.status.clear();
        // 保存せずに戻った：音量を元に
        sound::apply(&cx.app.cfg);
        self.new = None;
        self.ws = None;
        self.gs = None;
        self.close_browser();
        self.go(cx, Page::Main);
    }

    fn close_browser(&mut self) {
        if let Some(mut b) = self.browser.take() {
            b.close();
        }
        self.lan.clear();
        self.lan_key.clear();
    }

    fn play(&mut self, cx: &mut Cx<'_, MenuCtx>, name: &str) {
        self.selected = Some(name.to_string());
        cx.app.out.push(MenuOut::Play(name.to_string()));
    }

    fn status_line(&self, b: &mut Builder<'_>) {
        if !self.status.is_empty() {
            t(b, &self.status, (0.0, -0.44), 0.8, C, color::ORANGE);
        }
    }

    // --- メイン ---------------------------------------------------------
    fn build_main(&mut self, b: &mut Builder<'_>) {
        let worlds = list_worlds();
        if !worlds.iter().any(|w| Some(&w.name) == self.selected.as_ref()) {
            self.selected = worlds.first().map(|w| w.name.clone());
        }
        t(b, "Alpedia", (0.0, 0.44), 2.6, C, W);
        t(b, "物理演算ボクセルサンドボックス", (0.0, 0.385), 0.8, C, LG);
        // 遊び方を選ぶ（新しく始める）
        let modes: [(&str, &str, Act, Rgba); 3] = [
            ("シナリオ", "物語を選んで始める", on(|m, cx| m.go(cx, Page::Scenarios(0))), rgb(0.45, 0.3, 0.6)),
            ("サバイバル", "資源を集めて作る・月をめざす", on(|m, cx| m.quick_new(cx, "survival")), rgb(0.25, 0.45, 0.3)),
            ("クリエイティブ", "何でも置ける・自由に作る", on(|m, cx| m.quick_new(cx, "creative")), rgb(0.25, 0.38, 0.55)),
        ];
        for (k, (title, sub, f, col)) in modes.into_iter().enumerate() {
            let x = -0.52 + k as f64 * 0.35;
            btn(b, title, (x, 0.29), f, (0.32, 0.075), Some(col), true);
            t(b, sub, (x, 0.235), 0.6, C, LG);
        }
        // 続きから（ワールド一覧）
        panel(b, (-0.17, -0.06), (0.98, 0.44), color::rgba(1.0, 1.0, 1.0, 0.06));
        t(b, "続きから", (-0.64, 0.135), 0.95, L, W);
        let nw = worlds.len();
        let pages = 1.max(nw.div_ceil(PAGE_SIZE));
        self.page_index = self.page_index.min(pages - 1);
        let pi = self.page_index;
        if nw == 0 {
            t(b, "まだワールドがありません。上のボタンで始めてください", (-0.17, -0.05), 0.85, C, LG);
        }
        for (k, w) in worlds.iter().enumerate().skip(pi * PAGE_SIZE).take(PAGE_SIZE) {
            let y = 0.075 - (k - pi * PAGE_SIZE) as f64 * 0.062;
            let sel = Some(&w.name) == self.selected.as_ref();
            let col = if sel { rgb(0.25, 0.45, 0.65) } else { rgb(0.15, 0.17, 0.22) };
            let label = if w.broken {
                format!("{}    （world.json が壊れています）", w.name)
            } else {
                format!("{}    {}  /  {}", w.name, fmt_local_time(w.mtime), world_mode_text(w))
            };
            let n = w.name.clone();
            b.button(&label, -0.17, y, 0.94, 0.054, Btn::new().color(col).text_size(TEXT_UNIT * 0.8).left(0.028), on(move |m, cx| m.select(cx, &n)));
        }
        if pages > 1 {
            btn(b, "▲", (0.27, 0.135), on(|m, _| m.page_index = m.page_index.saturating_sub(1)), (0.045, 0.04), None, true);
            t(b, &format!("{}/{}", pi + 1, pages), (0.18, 0.135), 0.75, C, W);
            btn(b, "▼", (0.27, -0.255), on(|m, _| m.page_index += 1), (0.045, 0.04), None, true);
            b.wheel([-0.66, -0.28, 0.32, 0.16], |d| on(move |m, _| {
                m.page_index = if d > 0.0 { m.page_index.saturating_sub(1) } else { m.page_index + 1 };
            }));
        }
        // 操作ボタン
        let has = self.selected.is_some();
        let x = 0.55;
        btn(b, "遊ぶ", (x, 0.1), on(|m, cx| {
            if let Some(s) = m.selected.clone() {
                m.play(cx, &s);
            }
        }), (0.3, 0.07), Some(color::OK), has);
        btn(b, "ワールド設定", (x, 0.02), on(|m, cx| m.open_world_settings(cx)), BS, None, has);
        btn(b, "削除", (x, -0.05), on(|m, cx| {
            if let Some(s) = m.selected.clone() {
                m.go(cx, Page::Delete(s));
            }
        }), BS, Some(color::DANGER), has);
        btn(b, "詳しく設定して作る…", (x, -0.12), on(|m, cx| {
            m.new = None;
            m.go(cx, Page::New);
        }), BS, None, true);
        btn(b, "マルチプレイ（LAN）", (x, -0.19), on(|m, cx| m.go(cx, Page::Multi)), BS, Some(rgb(0.25, 0.35, 0.55)), true);
        btn(b, "ゲーム設定", (x, -0.26), on(|m, cx| {
            m.gs = None;
            m.go(cx, Page::GameSettings);
        }), BS, None, true);
        btn(b, "終了", (x, -0.33), on(|_, cx| cx.app.out.push(MenuOut::Quit)), BS, Some(color::QUIET), true);
        if let Some(s) = &self.selected {
            t(b, &format!("選択中: {s}"), (-0.17, -0.31), 0.8, C, LG);
        }
        self.status_line(b);
    }

    fn select(&mut self, cx: &mut Cx<'_, MenuCtx>, name: &str) {
        if self.selected.as_deref() == Some(name) {
            // 同じワールドをもう一度押したら開始
            return self.play(cx, name);
        }
        self.selected = Some(name.to_string());
        self.status.clear();
    }

    /// サバイバル・クリエイティブを、おすすめの設定（惑星ガイア）ですぐ始める
    fn quick_new(&mut self, cx: &mut Cx<'_, MenuCtx>, mode: &str) {
        let name = free_name(mode);
        // MOD は入れない（街などは「詳しく設定して作る」の MOD の選択で）。完全剛体モード（軽い）
        let mut patch = json!({"mode": mode, "full_rigid": true});
        if mode == "creative" {
            patch["starter_sample"] = json!(true); // クリエイティブ：見本のロケットを置く
        }
        match cx.app.host.create_world(&name, &patch, &[], "gaia") {
            Ok(()) => self.play(cx, &name),
            Err(e) => {
                self.status = format!("作れません: {e}");
                self.page = Page::Main;
            }
        }
    }

    // --- シナリオ ---------------------------------------------------------
    fn build_scenarios(&mut self, b: &mut Builder<'_>, page: usize) {
        let sc = mods::list_all(Some("scenario"));
        t(b, "シナリオを選ぶ", (0.0, 0.42), 1.8, C, W);
        t(b, "選んだシナリオを最初から始めます（途中のシナリオは「続きから」に残ります）", (0.0, 0.36), 0.7, C, LG);
        let rows = 4;
        let pages = 1.max(sc.len().div_ceil(rows));
        let page = page.min(pages - 1);
        if sc.is_empty() {
            t(b, "シナリオがありません（mods/ に \"type\": \"scenario\" の MOD を入れると出ます）", (0.0, 0.1), 0.8, C, LG);
        }
        for (k, m) in sc.iter().enumerate().skip(page * rows).take(rows) {
            let y = 0.24 - (k - page * rows) as f64 * 0.15;
            panel(b, (0.0, y - 0.02), (1.5, 0.13), color::rgba(1.0, 1.0, 1.0, 0.06));
            let id = m.s("id", "").to_string();
            t(b, m.s("name", &id), (-0.7, y + 0.02), 1.0, L, W);
            let desc: Vec<char> = m.s("description", "").replace('\n', " ").chars().collect();
            let mut lines: Vec<String> = desc.chunks(52).take(2).map(|c| c.iter().collect()).collect();
            if desc.len() > 104 {
                if let Some(last) = lines.last_mut() {
                    last.pop();
                    last.push('…');
                }
            }
            t(b, &lines.join("\n"), (-0.7, y - 0.035), 0.6, (-0.5, 0.5), LG);
            let ok = m.b("exists", false) && !m.b("error", false);
            btn(b, "始める", (0.62, y - 0.01), on(move |mm, cx| mm.start_scenario(cx, &id)), (0.16, 0.06), Some(rgb(0.45, 0.3, 0.6)), ok);
        }
        if pages > 1 {
            b.pager(0.0, -0.36, page, pages, |p| on(move |m, _| m.page = Page::Scenarios(p)));
        }
        btn(b, "戻る", (0.62, -0.42), on(|m, cx| m.back(cx)), (0.2, 0.055), Some(color::QUIET), true);
        self.status_line(b);
    }

    /// シナリオを最初から（新しいワールド）
    fn start_scenario(&mut self, cx: &mut Cx<'_, MenuCtx>, mod_id: &str) {
        let name = free_name(mod_id);
        match cx.app.host.create_world(&name, &json!({}), &[mod_id.to_string()], "gaia") {
            Ok(()) => self.play(cx, &name),
            Err(e) => {
                self.status = format!("作れません: {e}");
                self.page = Page::Main;
            }
        }
    }

    // --- マルチプレイ（LAN） -------------------------------------------------
    fn build_multi(&mut self, b: &mut Builder<'_>, app: &mut MenuCtx) {
        if self.browser.is_none() {
            self.browser = app.host.lan_browser();
        }
        let mp = app.cfg.get("multiplayer").cloned().unwrap_or(json!({}));
        t(b, "マルチプレイ（LAN）", (0.0, 0.42), 1.8, C, W);
        t(b, "名前", (-0.62, 0.32), 0.9, L, W);
        let nm = match mp.s("name", "") {
            "" => default_name(),
            n => n.to_string(),
        };
        b.field("name", -0.2, 0.32, 0.5, 0.05, Fld::new(nm).limit(24));
        t(b, "合言葉", (0.12, 0.32), 0.9, L, W);
        b.field("password", 0.42, 0.32, 0.3, 0.05, Fld::new(mp.s("password", "")).limit(40));
        panel(b, (-0.2, 0.03), (0.92, 0.46), color::rgba(1.0, 1.0, 1.0, 0.06));
        t(b, "LAN で公開中のワールド", (-0.64, 0.23), 0.9, L, W);
        if self.lan.is_empty() {
            let mut msg = "探しています…（同じ LAN でホストが「LAN に公開」すると、ここに出ます）".to_string();
            match &self.browser {
                None => msg = "LAN の公開を探す仕組みがありません。下で IP アドレスを入れて参加してください".into(),
                Some(br) => {
                    if let Some(e) = br.error() {
                        msg = format!("LAN の知らせを受け取れません（{e}）。下で IP アドレスを入れて参加してください");
                    }
                }
            }
            t(b, &msg, (-0.2, 0.1), 0.75, C, LG);
        }
        for (k, f) in self.lan.iter().take(5).enumerate() {
            let y = 0.16 - k as f64 * 0.07;
            let g = |key: &str, d: &str| match f.info.get(key) {
                Some(Val::String(s)) => s.clone(),
                Some(Val::Null) | None => d.to_string(),
                Some(v) => v.to_string(),
            };
            let lock = if f.info.b("locked", false) { "  ［合言葉］" } else { "" };
            let label = format!("{}   ホスト {}  /  {} 人  /  {}:{}{}", g("world", "?"), g("host", "?"), g("players", "1"), f.ip, f.port, lock);
            let (ip, port) = (f.ip.clone(), f.port);
            b.button(&label, -0.2, y, 0.88, 0.06, Btn::new().color(rgb(0.15, 0.25, 0.35)).text_size(TEXT_UNIT * 0.8).left(0.026),
                     on(move |m, cx| m.join(cx, &ip, port)));
        }
        t(b, "IP アドレスで参加", (-0.64, -0.26), 0.85, L, W);
        let join_addr = on(|m, cx| {
            let txt = cx.field_text("addr").trim().to_string();
            if txt.is_empty() {
                return;
            }
            let (host, port) = match txt.split_once(':') {
                Some((h, p)) => (h.trim().to_string(), p.trim().to_string()),
                None => (txt.clone(), String::new()),
            };
            if let Some(o) = cx.app.cfg.as_object_mut() {
                crate::util::val::obj_mut(o, "multiplayer").insert("last_host".into(), Val::from(txt.clone()));
            }
            let dp = cx.app.cfg.get("multiplayer").map(|x| x.i("port", 0)).filter(|p| *p > 0).map(|p| p as u16)
                .unwrap_or_else(|| cx.app.host.default_port());
            let p = port.parse::<u16>().unwrap_or(dp);
            m.join(cx, &host, p);
        });
        b.field("addr", -0.12, -0.26, 0.36, 0.05, Fld::new(mp.s("last_host", "")).limit(40).submit(join_addr.clone()));
        btn(b, "参加", (0.18, -0.26), join_addr, (0.16, 0.05), Some(color::OK), true);
        t(b, "ホストになるには：ワールドで遊んで Esc →「LAN に公開」。ワールド・セーブ・MOD はホストの PC のものを使い、\n\
              参加する人には MOD が自動で届きます（自分の物と違うプログラムは、動かす前に確かめます）。保存はホストが行います。\n\
              合言葉：参加するときに入れます。自分が LAN に公開するときは、参加する人にこの合言葉を求めます（空なら誰でも参加できます）。",
          (0.0, -0.38), 0.62, C, LG);
        btn(b, "戻る", (0.5, 0.42), on(|m, cx| {
            m.save_mp(cx);
            m.back(cx);
        }), (0.2, 0.055), Some(color::QUIET), true);
        self.status_line(b);
    }

    /// 名前・合言葉を設定に書いて保存する
    fn save_mp(&mut self, cx: &mut Cx<'_, MenuCtx>) {
        let name = cx.field_text("name").trim().to_string();
        let pw = cx.field_text("password").trim().to_string();
        if let Some(o) = cx.app.cfg.as_object_mut() {
            let mp = crate::util::val::obj_mut(o, "multiplayer");
            mp.insert("name".into(), Val::from(if name.is_empty() { default_name() } else { name }));
            mp.insert("password".into(), Val::from(pw));
        }
        let _ = save_config(&cx.app.cfg);
    }

    fn join(&mut self, cx: &mut Cx<'_, MenuCtx>, host: &str, port: u16) {
        self.save_mp(cx);
        self.close_browser();
        let mp = cx.app.cfg.get("multiplayer").cloned().unwrap_or(json!({}));
        let (name, pw) = (mp.s("name", "player1").to_string(), mp.s("password", "").to_string());
        match cx.app.host.join(host, port, &name, &pw) {
            Ok(j) => {
                cx.app.joining = Some(j);
                self.consent_shown = false;
                self.status.clear();
                self.go(cx, Page::Joining);
            }
            Err(e) => self.status = format!("参加できません：{e}"),
        }
    }

    /// LAN の一覧を 0.5 秒ごとに見て、変わったら作り直す
    fn poll_lan(&mut self, cx: &mut Cx<'_, MenuCtx>, dt: f64) {
        self.lan_t += dt;
        if self.lan_t < 0.5 {
            return;
        }
        self.lan_t = 0.0;
        let Some(br) = self.browser.as_mut() else { return };
        let found = br.worlds();
        let key: String = found.iter().map(|f| format!("{}:{}:{}:{}|", f.ip, f.port, f.info.s("world", ""), f.info.get("players").cloned().unwrap_or(Val::Null)))
            .collect::<String>() + &br.error().unwrap_or_default();
        if key != self.lan_key {
            self.lan_key = key;
            self.lan = found;
            cx.rebuild();
        }
    }

    // --- 参加の準備中 -------------------------------------------------------
    fn build_joining(&mut self, b: &mut Builder<'_>, app: &mut MenuCtx) {
        t(b, "マルチプレイに参加", (0.0, 0.2), 1.6, C, W);
        let st = app.joining.as_ref().map(|j| j.status()).unwrap_or_default();
        self.join_text = Some(t(b, &st, (0.0, 0.05), 0.95, C, W));
        btn(b, "やめる", (0.0, -0.15), on(|m, cx| {
            if let Some(mut j) = cx.app.joining.take() {
                j.cancel();
            }
            m.go(cx, Page::Multi);
        }), (0.25, 0.055), Some(rgb(0.4, 0.3, 0.2)), true);
        // ホストの MOD に、自分の物と違うプログラムがあるとき：一覧を見せて、動かしてよいかを聞く
        if let Some(names) = app.joining.as_ref().and_then(|j| j.consent()).filter(|n| !n.is_empty()) {
            self.consent_shown = true;
            t(b, &format!("ホストの次の MOD には、あなたの PC の物と違う（か、あなたに無い）プログラムがあります：\n{}\n\
                           参加すると、このプログラムがあなたの PC で動きます（ふつうのプログラムと同じことができます）。\n\
                           よく知っている相手のワールドのときだけ「動かして参加する」を押してください。", names.join("、")),
              (0.0, -0.3), 0.75, C, rgb(1.0, 0.85, 0.5));
            btn(b, "動かして参加する", (0.0, -0.45), on(|_, cx| {
                if let Some(j) = cx.app.joining.as_mut() {
                    j.answer_consent(true);
                }
            }), (0.3, 0.055), Some(rgb(0.5, 0.35, 0.15)), true);
        }
        self.status_line(b);
    }

    // --- MOD のエラー -------------------------------------------------------
    fn build_load_errors(&mut self, b: &mut Builder<'_>, name: &str, errs: &[String]) {
        t(b, &format!("「{name}」を始められません（MOD のエラー）"), (0.0, 0.42), 1.4, C, rgb(1.0, 0.55, 0.45));
        let mut lines: Vec<String> = errs.iter().take(12).map(|e| format!("・{}", cut(e, 96, 94))).collect();
        if errs.len() > 12 {
            lines.push(format!("…ほか {} 件（logs/latest.log に全部あります）", errs.len() - 12));
        }
        t(b, &lines.join("\n"), (-0.8, 0.32), 0.75, (-0.5, 0.5), W);
        t(b, "MOD はワールドを始めるときに一括で読み込みます。エラーがあるとワールドを始めません（セーブは変わっていません）。\n\
              ・MOD を作っている：エラーの場所を直して、もう一度「遊ぶ」を押してください。\n\
              ・MOD を外した／入れ替えた：ワールド設定で元の MOD を入れ直すか、変える前のバックアップに戻してください。\n\
              新しい MOD を作るとき・ワールドの MOD を変えるときは、先にワールド（saves/ のフォルダ）をコピーしておくことをすすめます。",
          (-0.8, -0.16), 0.7, (-0.5, 0.5), LG);
        btn(b, "戻る", (0.0, -0.42), on(|m, cx| m.back(cx)), (0.25, 0.055), Some(color::QUIET), true);
    }

    // --- 新規作成 -------------------------------------------------------
    fn build_new(&mut self, b: &mut Builder<'_>) {
        let opts = self.new.get_or_insert_with(|| NewOpts {
            planet: "gaia".into(), voxel_size: 0.5, gravity_scale: 1.0, cleanup: true, full_rigid: true, mode: "creative".into(), mods: BTreeSet::new(),
        }).clone();
        t(b, "新しいワールド", (0.0, 0.42), 1.8, C, W);
        t(b, "名前（半角英数字・- _）", (-0.38, 0.3), 0.85, L, W);
        let names: Vec<String> = list_worlds().into_iter().map(|w| w.name).collect();
        let mut k = 1;
        while names.contains(&format!("world{k}")) {
            k += 1;
        }
        b.field("newname", 0.2, 0.3, 0.34, 0.05, Fld::new(format!("world{k}")).limit(32).chars(NAME_CHARS).active(true));
        let mut y = 0.21;
        let mods_v: Vec<String> = opts.mods.iter().cloned().collect();
        let preset = mods::world_preset(&mods_v);
        let mi = MODES.iter().position(|x| x.0 == opts.mode).unwrap_or(0);
        stepper(b, "遊び方", y, MODES.iter().map(|x| x.1.to_string()).collect(), mi, |m, i| {
            if let Some(n) = m.new.as_mut() {
                n.mode = MODES[i].0.into();
            }
        });
        t(b, mode_note(&opts.mode), (0.2, y - 0.035), 0.6, C, LG);
        y -= 0.075;
        let set_rigid = |m: &mut MainMenu, v: bool| {
            if let Some(n) = m.new.as_mut() {
                n.full_rigid = v;
            }
        };
        if let Some((pre_id, pre)) = &preset {
            t(b, &format!("ワールドの形：{}", mods::name_of(pre_id)), (-0.38, y), 0.85, L, rgb(1.0, 0.85, 0.45));
            t(b, pre.s("note", "惑星・大きさは MOD が決めます"), (-0.38, y - 0.045), 0.62, L, LG);
            y -= 0.07;
            toggle(b, "完全剛体モード", y - 0.02, opts.full_rigid, set_rigid);
            rigid_note(b, (0.2, y - 0.055), opts.full_rigid, true, false);
            y -= 0.07;
        } else {
            let pi = PLANETS.iter().position(|p| p.0 == opts.planet).unwrap_or(1);
            stepper(b, "惑星", y, PLANETS.iter().map(|p| p.1.to_string()).collect(), pi, |m, i| {
                if let Some(n) = m.new.as_mut() {
                    n.planet = PLANETS[i].0.into();
                }
            });
            t(b, "地球型：山・洞窟・海・池がある", (0.2, y - 0.035), 0.6, C, LG);
            const VOX: [f64; 4] = [0.25, 0.5, 1.0, 2.0];
            stepper(b, "ボクセルサイズ", y - 0.07, VOX.iter().map(|v| format!("{v} m")).collect(), idx_f(&VOX, opts.voxel_size), |m, i| {
                if let Some(n) = m.new.as_mut() {
                    n.voxel_size = VOX[i];
                }
            });
            const GRAV: [f64; 6] = [0.0, 0.25, 0.5, 1.0, 1.5, 2.0];
            stepper(b, "重力倍率", y - 0.14, GRAV.iter().map(|v| format!("×{}", fmt_num(*v))).collect(), idx_f(&GRAV, opts.gravity_scale), |m, i| {
                if let Some(n) = m.new.as_mut() {
                    n.gravity_scale = GRAV[i];
                }
            });
            toggle(b, "構築物の自動削除", y - 0.21, opts.cleanup, |m, v| {
                if let Some(n) = m.new.as_mut() {
                    n.cleanup = v;
                }
            });
            toggle(b, "完全剛体モード", y - 0.28, opts.full_rigid, set_rigid);
            rigid_note(b, (0.2, y - 0.315), opts.full_rigid, true, false);
            y -= 0.30;
        }
        y -= 0.09;
        mod_summary(b, y, &mods_v, on(|m, cx| m.go(cx, Page::Mods { for_new: true, page: 0, note: String::new() })));
        btn(b, "作成して遊ぶ", (-0.22, -0.36), on(|m, cx| m.create(cx, true)), BS, Some(color::OK), true);
        btn(b, "作成", (0.12, -0.36), on(|m, cx| m.create(cx, false)), BS, None, true);
        btn(b, "戻る", (0.46, -0.36), on(|m, cx| m.back(cx)), (0.2, 0.055), Some(color::QUIET), true);
        self.status_line(b);
    }

    fn create(&mut self, cx: &mut Cx<'_, MenuCtx>, play: bool) {
        let name = cx.field_text("newname").trim().to_string();
        if name.is_empty() {
            self.status = "名前を入力してください".into();
            return;
        }
        if !crate::util::paths::valid_world_name(&name) {
            self.status = "名前は半角英数字と - _ で入れてください".into();
            return;
        }
        if crate::util::paths::world_dir(&name).exists() {
            self.status = format!("「{name}」はもうあります");
            return;
        }
        let Some(o) = self.new.clone() else { return };
        let patch = json!({"mode": o.mode, "voxel_size": o.voxel_size, "gravity_scale": o.gravity_scale,
                           "cleanup": {"enabled": o.cleanup}, "full_rigid": o.full_rigid});
        let mods_v: Vec<String> = o.mods.iter().cloned().collect();
        if let Err(e) = cx.app.host.create_world(&name, &patch, &mods_v, &o.planet) {
            log::error!(target: "menu", "ワールド作成失敗: {e}");
            self.status = format!("作成できません: {e}");
            return;
        }
        self.new = None;
        self.selected = Some(name.clone());
        self.status = format!("「{name}」を作成しました");
        if play {
            self.play(cx, &name);
        } else {
            self.go(cx, Page::Main);
        }
    }

    // --- MOD の選択 ----------------------------------------------------------
    fn mods_sel(&self, for_new: bool) -> BTreeSet<String> {
        if for_new {
            self.new.as_ref().map(|n| n.mods.clone()).unwrap_or_default()
        } else {
            self.ws.as_ref().map(|w| w.mods.clone()).unwrap_or_default()
        }
    }
    fn mods_sel_mut(&mut self, for_new: bool) -> Option<&mut BTreeSet<String>> {
        if for_new {
            self.new.as_mut().map(|n| &mut n.mods)
        } else {
            self.ws.as_mut().map(|w| &mut w.mods)
        }
    }

    /// MOD の一覧（説明・必要な MOD）。押すと入れる／外す。入れると必要な MOD も一緒に入る
    fn build_mods(&mut self, b: &mut Builder<'_>, for_new: bool, page: usize, note: &str) {
        let all = mods::list_all(Some("addon")); // シナリオはメニューの「シナリオ」から選ぶ
        let selected = self.mods_sel(for_new);
        let sel_v: Vec<String> = selected.iter().cloned().collect();
        let title = if for_new { "新しいワールドの MOD".to_string() } else { format!("ワールド「{}」の MOD", self.ws.as_ref().map(|w| w.name.as_str()).unwrap_or("")) };
        t(b, &title, (0.0, 0.44), 1.6, C, W);
        t(b, "押すと入れる・外す。ほかの MOD が必要な MOD を入れると、必要な MOD も一緒に入ります（★＝必要として入った）", (0.0, 0.385), 0.62, C, LG);
        let (order, _, _) = mods::resolve(&sel_v);
        let pages = 1.max(all.len().div_ceil(MOD_ROWS));
        let page = page.min(pages - 1);
        let name_of = |id: &str| all.iter().find(|m| m.s("id", "") == id).map(|m| m.s("name", id).to_string());
        for (k, m) in all.iter().enumerate().skip(page * MOD_ROWS).take(MOD_ROWS) {
            let y = 0.30 - (k - page * MOD_ROWS) as f64 * 0.11;
            let mid = m.s("id", "").to_string();
            let on_ = order.contains(&mid);
            let auto = on_ && !selected.contains(&mid);
            let mark = format!("{}{}", if auto { "★ " } else { "" }, if on_ { "ON" } else { "OFF" });
            panel(b, (0.0, y - 0.018), (1.62, 0.1), color::rgba(1.0, 1.0, 1.0, if on_ { 0.09 } else { 0.05 }));
            let id2 = mid.clone();
            btn(b, &mark, (-0.72, y - 0.012), on(move |mm, cx| mm.flip_mod(cx, for_new, page, &id2)), (0.12, 0.05),
                Some(if on_ { rgb(0.25, 0.5, 0.35) } else { rgb(0.2, 0.2, 0.24) }), true);
            let cat = match m.s("category", "") {
                "" => String::new(),
                c => format!("［{c}］ "),
            };
            t(b, &format!("{cat}{}", m.s("name", &mid)), (-0.64, y + 0.012), 0.85, L, W);
            t(b, &cut(&m.s("description", "").replace('\n', " "), 92, 90), (-0.64, y - 0.022), 0.58, L, LG);
            let mut extra: Vec<String> = vec![];
            let req = m.list("requires");
            if !req.is_empty() {
                let rs: Vec<String> = req.iter().filter_map(|r| r.as_str())
                    .map(|r| name_of(r).unwrap_or_else(|| format!("{r}（見つかりません）"))).collect();
                extra.push(format!("必要な MOD：{}", rs.join("、")));
            }
            if m.get("world").map_or(false, |w| w.is_object()) {
                extra.push("新しいワールドを作るときに入れると、このワールドの形になります".into());
            }
            if let Some(e) = m.get("error").and_then(|e| e.as_str()) {
                extra.push(e.to_string());
            }
            if !extra.is_empty() {
                t(b, &extra.join("　"), (-0.64, y - 0.05), 0.56, L, rgb(1.0, 0.82, 0.45));
            }
        }
        if pages > 1 {
            b.pager(0.0, -0.36, page, pages, move |p| on(move |m, _| m.page = Page::Mods { for_new, page: p, note: String::new() }));
        }
        if !note.is_empty() {
            t(b, note, (0.0, -0.30), 0.7, C, color::ORANGE);
        }
        t(b, &format!("入る MOD：{} 個", order.len()), (-0.72, -0.42), 0.7, L, LG);
        btn(b, "決定", (0.62, -0.42), on(move |m, cx| m.go(cx, if for_new { Page::New } else { Page::WorldSettings })), (0.2, 0.055),
            Some(color::OK), true);
    }

    fn flip_mod(&mut self, _cx: &mut Cx<'_, MenuCtx>, for_new: bool, page: usize, mid: &str) {
        let selected = self.mods_sel(for_new);
        let sel_v: Vec<String> = selected.iter().cloned().collect();
        let (order, _, _) = mods::resolve(&sel_v);
        let mut sel = selected;
        let mut msg = String::new();
        if order.iter().any(|x| x == mid) {
            let need: Vec<String> = mods::dependents(mid, &order).into_iter().filter(|m| order.contains(m)).collect();
            sel.remove(mid);
            if !need.is_empty() {
                for m in &need {
                    sel.remove(m);
                }
                msg = format!("「{}」を使う {} も外しました", mods::name_of(mid), need.iter().map(|m| mods::name_of(m)).collect::<Vec<_>>().join("、"));
            }
        } else {
            sel.insert(mid.to_string());
            let sv: Vec<String> = sel.iter().cloned().collect();
            let (o2, _, miss) = mods::resolve(&sv);
            let add: Vec<String> = o2.into_iter().filter(|m| !order.contains(m) && m != mid).collect();
            if !add.is_empty() {
                msg = format!("「{}」に必要な {} も入れました", mods::name_of(mid), add.iter().map(|m| mods::name_of(m)).collect::<Vec<_>>().join("、"));
            }
            if !miss.is_empty() {
                msg += &format!("（見つからない MOD：{}）", miss.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join("、"));
            }
        }
        if let Some(s) = self.mods_sel_mut(for_new) {
            *s = sel;
        }
        self.page = Page::Mods { for_new, page, note: msg };
    }

    // --- 削除 -----------------------------------------------------------
    fn build_delete(&mut self, b: &mut Builder<'_>, name: &str) {
        t(b, "ワールドの削除", (0.0, 0.25), 1.8, C, W);
        t(b, &format!("「{name}」を削除しますか？\nセーブデータ・スクリプト・出力したOBJもすべて消え、元に戻せません。"), (0.0, 0.1), 1.0, C, W);
        let n = name.to_string();
        btn(b, "削除する", (-0.18, -0.08), on(move |m, cx| {
            match delete_world(&n) {
                Ok(done) => {
                    m.status = format!("「{n}」を削除しました{}", if done { "" } else { "（使用中で消せなかったファイルは次回起動時に片付けます）" });
                    m.selected = None;
                }
                Err(e) => {
                    log::error!(target: "menu", "削除失敗: {e}");
                    m.status = format!("削除できません: {e}");
                }
            }
            m.go(cx, Page::Main);
        }), BS, Some(rgb(0.6, 0.2, 0.2)), true);
        btn(b, "やめる", (0.18, -0.08), on(|m, cx| m.back(cx)), BS, None, true);
    }

    // --- ワールド設定 ---------------------------------------------------
    fn open_world_settings(&mut self, cx: &mut Cx<'_, MenuCtx>) {
        let Some(name) = self.selected.clone() else { return };
        let (settings, mods_v) = read_world_settings(&name);
        self.ws = Some(WsEdit { name, settings, mods: mods_v.into_iter().collect() });
        self.go(cx, Page::WorldSettings);
    }

    fn build_world_settings(&mut self, b: &mut Builder<'_>) {
        let Some(ws) = self.ws.clone() else {
            self.page = Page::Main;
            return self.build_main(b);
        };
        let st = &ws.settings;
        let cl = st.get("cleanup").cloned().unwrap_or(json!({}));
        t(b, &format!("ワールド設定: {}", ws.name), (0.0, 0.42), 1.6, C, W);
        let y = 0.31;
        let mode = st.s("mode", "creative").to_string();
        let mi = MODES.iter().position(|x| x.0 == mode).unwrap_or(0);
        fn set(m: &mut MainMenu, path: &[&str], v: Val) {
            if let Some(w) = m.ws.as_mut() {
                let mut cur = &mut w.settings;
                for k in &path[..path.len() - 1] {
                    if !cur.get(*k).map_or(false, |x| x.is_object()) {
                        cur[*k] = json!({});
                    }
                    cur = cur.get_mut(*k).unwrap();
                }
                cur[path[path.len() - 1]] = v;
            }
        }
        stepper(b, "遊び方", y, MODES.iter().map(|x| x.1.to_string()).collect(), mi, |m, i| set(m, &["mode"], json!(MODES[i].0)));
        t(b, mode_note(&mode), (0.43, y), 0.62, L, LG);
        let fr = st.b("full_rigid", true);
        toggle(b, "完全剛体モード", y - 0.065, fr, |m, v| set(m, &["full_rigid"], json!(v)));
        rigid_note(b, (0.43, y - 0.065), fr, false, true);
        let y = y - 0.065;
        const VOX: [f64; 4] = [0.25, 0.5, 1.0, 2.0];
        stepper(b, "ボクセルサイズ（新規設置）", y - 0.065, VOX.iter().map(|v| format!("{v} m")).collect(), idx_f(&VOX, st.f("voxel_size", 0.5)),
                |m, i| set(m, &["voxel_size"], json!(VOX[i])));
        const GRAV: [f64; 6] = [0.0, 0.25, 0.5, 1.0, 1.5, 2.0];
        stepper(b, "重力倍率", y - 0.13, GRAV.iter().map(|v| format!("×{}", fmt_num(*v))).collect(), idx_f(&GRAV, st.f("gravity_scale", 1.0)),
                |m, i| set(m, &["gravity_scale"], json!(GRAV[i])));
        toggle(b, "構築物の自動削除", y - 0.195, cl.b("enabled", true), |m, v| set(m, &["cleanup", "enabled"], json!(v)));
        const DIST: [f64; 7] = [200.0, 500.0, 1000.0, 1500.0, 3000.0, 5000.0, 10000.0];
        stepper(b, "　削除する距離", y - 0.26, DIST.iter().map(|v| format!("{v:.0} m")).collect(), idx_f(&DIST, cl.f("distance", 1500.0)),
                |m, i| set(m, &["cleanup", "distance"], json!(DIST[i])));
        const SECS: [f64; 6] = [10.0, 30.0, 60.0, 120.0, 300.0, 600.0];
        stepper(b, "　離れている時間", y - 0.325, SECS.iter().map(|v| format!("{v:.0} 秒")).collect(), idx_f(&SECS, cl.f("seconds", 60.0)),
                |m, i| set(m, &["cleanup", "seconds"], json!(SECS[i])));
        const VERTS: [f64; 6] = [80.0, 200.0, 400.0, 800.0, 1600.0, 4000.0];
        stepper(b, "　対象の最大頂点数", y - 0.39, VERTS.iter().map(|v| format!("{v:.0}")).collect(), idx_f(&VERTS, cl.f("max_vertices", 400.0)),
                |m, i| set(m, &["cleanup", "max_vertices"], json!(VERTS[i] as i64)));
        let mods_v: Vec<String> = ws.mods.iter().cloned().collect();
        mod_summary(b, y - 0.465, &mods_v, on(|m, cx| m.go(cx, Page::Mods { for_new: false, page: 0, note: String::new() })));
        let ps: Vec<String> = st.list("planets").iter().map(|p| p.s("def", "?").to_string()).collect();
        t(b, &format!("惑星: {}（world.json で編集）", ps.join(", ")), (0.0, y - 0.6), 0.7, C, LG);
        t(b, "MOD を入れる・外す前に、ワールド（saves/ のフォルダ）をコピーしておくことをすすめます。\
              使っている MOD を外すと、そのワールドは始められなくなります。", (0.0, y - 0.66), 0.58, C, rgb(1.0, 0.8, 0.45));
        btn(b, "保存", (0.72, 0.42), on(|m, cx| {
            if let Some(w) = m.ws.clone() {
                let mv: Vec<String> = w.mods.iter().cloned().collect();
                let (order, _, _) = mods::resolve(&mv);
                match write_world_settings(&w.name, &w.settings, &order) {
                    Ok(()) => {
                        m.ws = None;
                        m.status = "ワールド設定を保存しました".into();
                    }
                    Err(e) => m.status = format!("保存できません: {e}"),
                }
            }
            m.go(cx, Page::Main);
        }), (0.2, 0.055), Some(color::OK), true);
        btn(b, "戻る", (0.72, 0.35), on(|m, cx| m.back(cx)), (0.2, 0.055), Some(color::QUIET), true);
    }

    // --- ゲーム設定 -----------------------------------------------------
    fn build_game_settings(&mut self, b: &mut Builder<'_>, app: &mut MenuCtx) {
        let gs = self.gs.get_or_insert_with(|| app.cfg.clone()).clone();
        let w = gs.get("window").cloned().unwrap_or(json!({}));
        let g = gs.get("graphics").cloned().unwrap_or(json!({}));
        let c = gs.get("controls").cloned().unwrap_or(json!({}));
        let ph = gs.get("physics").cloned().unwrap_or(json!({}));
        let a = gs.get("audio").cloned().unwrap_or(json!({"bgm": 60, "sfx": 80}));
        fn set(m: &mut MainMenu, sec: &str, key: &str, v: Val) {
            if let Some(o) = m.gs.as_mut().and_then(|g| g.as_object_mut()) {
                crate::util::val::obj_mut(o, sec).insert(key.into(), v);
            }
        }
        t(b, "ゲーム設定", (0.0, 0.44), 1.6, C, W);
        let y = 0.36;
        let res = (w.i("width", 1280), w.i("height", 720));
        let mut res_opts: Vec<(i64, i64)> = RESOLUTIONS.to_vec();
        if !res_opts.contains(&res) {
            res_opts.insert(0, res);
        }
        let ri = res_opts.iter().position(|r| *r == res).unwrap_or(0);
        let ro = res_opts.clone();
        stepper(b, "解像度", y, res_opts.iter().map(|r| format!("{}×{}", r.0, r.1)).collect(), ri, move |m, i| {
            set(m, "window", "width", json!(ro[i].0));
            set(m, "window", "height", json!(ro[i].1));
        });
        let yy = |k: usize| y - 0.051 * (k + 1) as f64;
        let ints = |v: Vec<i64>| -> (Vec<f64>, Vec<i64>) { (v.iter().map(|x| *x as f64).collect(), v) };
        toggle(b, "フルスクリーン", yy(0), w.b("fullscreen", false), |m, v| set(m, "window", "fullscreen", json!(v)));
        toggle(b, "垂直同期（再起動後）", yy(1), w.b("vsync", true), |m, v| set(m, "window", "vsync", json!(v)));
        let (pf, pi) = ints((0..=100).step_by(10).collect());
        for (k, key, label, d) in [(2usize, "bgm", "BGM の音量", 60.0), (3, "sfx", "効果音の音量", 80.0)] {
            let pi2 = pi.clone();
            stepper(b, label, yy(k), pi.iter().map(|v| format!("{v} %")).collect(), idx_f(&pf, a.f(key, d)), move |m, i| {
                set(m, "audio", key, json!(pi2[i]));
                // 選んだらすぐ聞こえ方を変える（保存は「保存」で）
                if let Some(au) = m.gs.as_ref().and_then(|g| g.get("audio")).cloned() {
                    sound::apply(&json!({"audio": au}));
                }
                if key == "sfx" {
                    sound::sfx("click", 1.0);
                }
            });
        }
        let (ff, fi) = ints((50..115).step_by(5).collect());
        stepper(b, "視野角", yy(4), fi.iter().map(|v| format!("{v}°")).collect(), idx_f(&ff, g.f("fov", 80.0)), move |m, i| set(m, "graphics", "fov", json!(fi[i])));
        let (vf, vi) = ints(vec![500, 1000, 2000, 3000, 5000, 10000, 20000]);
        stepper(b, "描画距離", yy(5), vi.iter().map(|v| format!("{v} m")).collect(), idx_f(&vf, g.f("view_distance", 3000.0)),
                move |m, i| set(m, "graphics", "view_distance", json!(vi[i])));
        let slider = |b: &mut Builder<'_>, label: &str, y: f64, steps: &'static [f64], cur: f64, sec: &'static str, key: &'static str| {
            b.slider(label, 0.0, y, &steps.iter().map(|v| dist_text(*v)).collect::<Vec<_>>(), idx_slider(steps, cur),
                     move |i| on(move |m, _| set(m, sec, key, json!(steps[i]))));
        };
        slider(b, "構築物の読み込み距離", yy(6), &LOAD_STEPS, g.f("load_distance", 0.0), "graphics", "load_distance");
        slider(b, "機能処理の距離", yy(7), &PROCESS_STEPS, ph.f("process_distance", 0.0), "physics", "process_distance");
        // 細かい地形の範囲（A-33・A-34）：掘れる地表（1 m 格子）の半幅。
        // 遠くの地形を細かく描く距離（A-49）：その先の遠景の区画を分ける範囲
        let pstep = g.f("terrain_patch_step", 1.0);
        let (cf, ci) = ints(vec![32, 48, 64, 96, 128, 192]);
        stepper(b, "細かい地形の範囲", yy(8), ci.iter().map(|n| format!("{} m", (*n as f64 * pstep).round() as i64)).collect(),
                idx_f(&cf, g.f("terrain_patch_cells", 48.0)), move |m, i| set(m, "graphics", "terrain_patch_cells", json!(ci[i])));
        let (df, di) = ints(FAR_DETAIL_STEPS.to_vec());
        stepper(b, "遠くの地形を細かく描く距離", yy(9), di.iter().map(|v| format!("{v} m")).collect(),
                idx_f(&df, g.f("terrain_far_detail", 360.0)), move |m, i| set(m, "graphics", "terrain_far_detail", json!(di[i])));
        let (sf, si) = ints((10..210).step_by(10).collect());
        stepper(b, "マウス感度", yy(10), si.iter().map(|v| v.to_string()).collect(), idx_f(&sf, c.f("mouse_sensitivity", 60.0)),
                move |m, i| set(m, "controls", "mouse_sensitivity", json!(si[i] as f64)));
        let (bf, bi) = ints(vec![1, 2, 3, 4, 6, 8]);
        stepper(b, "物理サブステップ", yy(11), bi.iter().map(|v| v.to_string()).collect(), idx_f(&bf, ph.f("substeps", 3.0)),
                move |m, i| set(m, "physics", "substeps", json!(bi[i])));
        let (itf, iti) = ints(vec![1, 2, 3, 4, 6]);
        stepper(b, "物理反復回数", yy(12), iti.iter().map(|v| v.to_string()).collect(), idx_f(&itf, ph.f("iterations", 2.0)),
                move |m, i| set(m, "physics", "iterations", json!(iti[i])));
        toggle(b, "仮想ジョイスティック", yy(13), c.b("touch", false), |m, v| set(m, "controls", "touch", json!(v)));
        btn(b, "操作とキー設定", (0.62, -0.09), on(|m, cx| match cx.app.host.keys_panel() {
            Some(p) => {
                m.keys_opened = true;
                cx.open(p);
            }
            None => m.status = "キー設定の画面はまだ使えません".into(),
        }), (0.2, 0.055), Some(rgb(0.25, 0.35, 0.45)), true);
        t(b, "地形の範囲・距離と物理の数は、大きいほど正確できれいですが重くなります。フォントは config/settings.json で変更できます。\n\
              読み込み距離より遠い構築物は色の箱で描き、機能処理の距離より遠い構築物は止まります（いちばん右で全部）",
          (0.0, -0.445), 0.55, C, LG);
        btn(b, "保存", (0.62, -0.17), on(|m, cx| m.save_game_settings(cx)), (0.2, 0.055), Some(color::OK), true);
        btn(b, "初期値に戻す", (0.62, -0.25), on(|m, _| m.gs = Some(crate::util::config::defaults())), (0.2, 0.055), None, true);
        btn(b, "戻る", (0.62, -0.33), on(|m, cx| m.back(cx)), (0.2, 0.055), Some(color::QUIET), true);
        self.status_line(b);
    }

    fn save_game_settings(&mut self, cx: &mut Cx<'_, MenuCtx>) {
        let Some(mut gs) = self.gs.take() else { return };
        // キー設定の画面で変えたキーは、本物の設定に入っている（入力の中の古いキーで上書きしない）
        if self.keys_opened {
            if let (Some(cc), Some(gc)) = (cx.app.cfg.get("controls").and_then(|c| c.as_object()).cloned(),
                                           gs.get_mut("controls").and_then(|c| c.as_object_mut())) {
                for (k, v) in cc {
                    if k != "mouse_sensitivity" && k != "touch" {
                        gc.insert(k, v);
                    }
                }
            }
        }
        let prev = cx.app.cfg.get("window").cloned();
        cx.app.cfg = gs;
        match save_config(&cx.app.cfg) {
            Ok(()) => self.status = "ゲーム設定を保存しました".into(),
            Err(e) => self.status = format!("保存できません: {e}"),
        }
        apply_window_settings(cx.gfx, &cx.app.cfg, prev.as_ref());
        sound::apply(&cx.app.cfg);
        self.go(cx, Page::Main);
    }
}

/// 完全剛体モードの説明。OFF（やわらかいブロック）は重くなることがあるので、そのことを目立たせる
fn rigid_note(b: &mut Builder<'_>, pos: (f64, f64), on_: bool, centered: bool, short: bool) {
    let (txt, col) = if on_ {
        (if short { "1つの剛体で軽い（おすすめ）" } else { "ON：構築物は丸ごと1つの剛体（曲がらない・壊れない。軽い。おすすめ）" }, LG)
    } else {
        (if short { "やわらかい。負荷が増え重くなることも" } else { "OFF：やわらかいブロック（曲がる・ちぎれる）。負荷が増え、重くなることがあります" }, color::ORANGE)
    };
    t(b, txt, pos, 0.58, if centered { C } else { L }, col);
}

/// MOD の行：選んでいる MOD の名前と「MOD を選ぶ…」ボタン
fn mod_summary(b: &mut Builder<'_>, y: f64, selected: &[String], open: Act) {
    t(b, "MOD", (-0.38, y), 0.85, L, W);
    let (order, _, _) = mods::resolve(selected);
    let mut names: Vec<String> = order.iter().map(|m| mods::name_of(m)).collect();
    if names.is_empty() {
        names.push("なし".into());
    }
    t(b, &cut(&names.join("、"), 40, 38), (-0.25, y), 0.7, L, LG);
    t(b, &format!("{} 個", order.len()), (-0.25, y - 0.035), 0.58, L, color::GRAY);
    btn(b, "MOD を選ぶ…", (0.55, y - 0.012), open, (0.22, 0.055), Some(rgb(0.3, 0.38, 0.55)), true);
}

impl Screen<MenuCtx> for MainMenu {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut MenuCtx) {
        match self.page.clone() {
            Page::Main => self.build_main(b),
            Page::Scenarios(p) => self.build_scenarios(b, p),
            Page::Multi => self.build_multi(b, app),
            Page::Joining => self.build_joining(b, app),
            Page::LoadErrors(n, e) => self.build_load_errors(b, &n, &e),
            Page::New => self.build_new(b),
            Page::Mods { for_new, page, note } => {
                if for_new && self.new.is_none() {
                    self.new = Some(NewOpts { planet: "gaia".into(), voxel_size: 0.5, gravity_scale: 1.0, cleanup: true, full_rigid: true,
                                              mode: "creative".into(), mods: BTreeSet::new() });
                }
                self.build_mods(b, for_new, page, &note)
            }
            Page::Delete(n) => self.build_delete(b, &n),
            Page::WorldSettings => self.build_world_settings(b),
            Page::GameSettings => self.build_game_settings(b, app),
        }
    }

    fn update(&mut self, cx: &mut Cx<'_, MenuCtx>, dt: f64) {
        if let Some(n) = cx.app.notice.take() {
            match n {
                MenuNotice::Error(msg) => {
                    self.error(&msg);
                    cx.reset_fields();
                }
                MenuNotice::LoadErrors(name, errs) => {
                    self.status.clear();
                    self.go(cx, Page::LoadErrors(name, errs));
                }
                MenuNotice::JoinFailed(msg) => {
                    self.status = format!("参加できません：{msg}");
                    self.go(cx, Page::Multi);
                }
            }
            cx.rebuild();
            return;
        }
        match self.page {
            Page::Multi => self.poll_lan(cx, dt),
            Page::Joining => {
                let (st, consent) = match cx.app.joining.as_ref() {
                    Some(j) => (j.status(), j.consent().map_or(false, |c| !c.is_empty())),
                    None => return,
                };
                if let Some(id) = self.join_text {
                    cx.set_text(id, &st);
                }
                if consent && !self.consent_shown {
                    cx.rebuild();
                }
            }
            _ => {}
        }
    }

    fn on_key(&mut self, cx: &mut Cx<'_, MenuCtx>, key: &str) -> bool {
        if key == "escape" {
            match self.page {
                Page::Main | Page::Joining => return false,
                Page::Mods { for_new, .. } => self.go(cx, if for_new { Page::New } else { Page::WorldSettings }),
                Page::Multi => {
                    self.save_mp(cx);
                    self.back(cx);
                }
                _ => self.back(cx),
            }
            cx.rebuild();
            return true;
        }
        if key == "enter" && self.page == Page::Main {
            if let Some(s) = self.selected.clone() {
                self.play(cx, &s);
                return true;
            }
        }
        false
    }

    fn on_close(&mut self, _app: &mut MenuCtx) {
        self.close_browser();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn helpers() {
        assert_eq!(idx_f(&[0.25, 0.5, 1.0], 0.6), 1);
        assert_eq!(idx_slider(&LOAD_STEPS, 0.0), 9);
        assert_eq!(idx_slider(&LOAD_STEPS, 450.0), 4);
        assert_eq!(fmt_num(1.0), "1.0");
        assert_eq!(fmt_num(0.25), "0.25");
        assert_eq!(cut("あいうえお", 4, 3), "あいう…");
    }
}
