//! アプリの回り：窓・フォント・音を用意して、メニュー ⇄ 遊ぶ画面を毎フレーム回す（前の RsClient の代わり）。
//!
//! 遊ぶ画面（ワールド）はほかの担当が [`GameScene`] として作り、[`set_world_opener`] で開き方を入れる。
//! マルチプレイの参加は [`set_joined_opener`]、メニューが使うほかの担当の口は [`set_menu_host`]。
//! 入っていなければ「まだありません」とメニューに出す（メニューだけでも動く）。

use std::any::Any;
use std::cell::RefCell;

use crate::client::gfx::{find_font, Gfx};
use crate::client::menu::{worlds, MainMenu, MenuCtx, MenuHost, MenuNotice, MenuOut, NoHost};
use crate::client::sound;
use crate::client::ui::Ui;
use crate::util::clock::Moment as Instant;
use crate::util::{paths, Val, ValExt};

/// 1 フレームの時間の上限（秒。止まっていた後に物が飛ばないように）
pub const MAX_DT: f64 = 0.1;

/// メニュー・遊ぶ画面が共に使う物
pub struct AppCtx {
    pub gfx: Gfx,
    /// ゲーム設定（config/settings.json）
    pub cfg: Val,
}

/// 遊ぶ画面から出るときの行き先
#[derive(Clone, Debug, PartialEq)]
pub enum Leave {
    /// メニューへ
    Menu,
    /// 別のワールドへ（シナリオの次の章など）
    Play(String),
    /// 終わる
    Quit,
}

/// 遊ぶ画面から出る頼み
#[derive(Clone, Debug)]
pub struct LeaveAction {
    pub to: Leave,
    /// 出る前に保存する（参加しているだけの人は保存しない。遊ぶ画面が決める）
    pub save: bool,
    /// メニューに出す知らせ（空なら出さない）
    pub status: String,
}

impl LeaveAction {
    /// 文字の行き先（"menu"・"play:<名前>"・"quit"）から
    pub fn parse(action: &str, save: bool, status: &str) -> LeaveAction {
        let to = if action == "quit" {
            Leave::Quit
        } else if let Some(n) = action.strip_prefix("play:") {
            Leave::Play(n.to_string())
        } else {
            Leave::Menu
        };
        LeaveAction { to, save, status: status.to_string() }
    }
}

/// 遊ぶ画面の 1 フレームの結果
pub enum SceneResult {
    Continue,
    Leave(LeaveAction),
}

/// 遊ぶ画面（ワールド・参加したワールド）。入力を読む・描く・音を鳴らすのも自分で行う
pub trait GameScene {
    /// 1 フレーム（入力 app.gfx.pump()・更新・app.gfx.render() まで）
    fn frame(&mut self, app: &mut AppCtx, dt: f64) -> SceneResult;
    /// 閉じる（save なら保存してから）。通信を閉じ、作った物を消す
    fn close(&mut self, app: &mut AppCtx, save: bool);
    /// 中身を型で取り出す（自動プレイ・試し用）
    fn as_any(&mut self) -> Option<&mut dyn Any> {
        None
    }
}

/// ワールドを開けなかった理由
#[derive(Clone, Debug)]
pub enum LoadError {
    /// MOD のエラー（一覧を見せる）
    ModErrors(Vec<String>),
    Other(String),
}

/// ワールドを開く関数（担当：ワールド・遊ぶ画面）
pub type WorldOpener = fn(&mut AppCtx, &str) -> Result<Box<dyn GameScene>, LoadError>;
/// 参加の準備が済んだ物（[`crate::client::menu::Joiner::take_result`]）から遊ぶ画面を開く関数（担当：通信）
pub type JoinedOpener = fn(&mut AppCtx, Box<dyn Any>) -> Result<Box<dyn GameScene>, String>;
/// メニューの口を作る関数
pub type HostMaker = fn() -> Box<dyn MenuHost>;

thread_local! {
    static WORLD_OPENER: RefCell<Option<WorldOpener>> = const { RefCell::new(None) };
    static JOINED_OPENER: RefCell<Option<JoinedOpener>> = const { RefCell::new(None) };
    static HOST_MAKER: RefCell<Option<HostMaker>> = const { RefCell::new(None) };
}

/// ワールドを開く関数を入れる（[`run`] の前に）
pub fn set_world_opener(f: WorldOpener) {
    WORLD_OPENER.with(|x| *x.borrow_mut() = Some(f));
}
/// 参加したワールドを開く関数を入れる
pub fn set_joined_opener(f: JoinedOpener) {
    JOINED_OPENER.with(|x| *x.borrow_mut() = Some(f));
}
/// メニューの口を作る関数を入れる
pub fn set_menu_host(f: HostMaker) {
    HOST_MAKER.with(|x| *x.borrow_mut() = Some(f));
}

fn make_host() -> Box<dyn MenuHost> {
    HOST_MAKER.with(|x| x.borrow().map(|f| f())).unwrap_or_else(|| Box::new(NoHost))
}

struct Menu {
    ui: Ui<MenuCtx>,
    cx: MenuCtx,
}

enum Mode {
    Menu(Box<Menu>),
    Game(Box<dyn GameScene>),
    Quit,
}

/// アプリ（窓 1 つ。画面のスレッドで使う）
pub struct App {
    pub ctx: AppCtx,
    mode: Mode,
    last: Instant,
    /// 動作の確かめ：環境変数 ALPEDIA_AUTOSHOT="パス;フレーム数[;パス;フレーム数…]"。遊ぶ画面の n フレーム目を PNG に保存し、
    /// 最後のを撮ったら終わる
    autoshot: Vec<(String, u64)>,
    game_frames: u64,
}

fn parse_autoshot() -> Vec<(String, u64)> {
    let Ok(v) = std::env::var("ALPEDIA_AUTOSHOT") else { return vec![] };
    let parts: Vec<&str> = v.split(';').collect();
    parts.chunks(2).filter_map(|c| Some((c.first()?.to_string(), c.get(1)?.trim().parse().ok()?))).collect()
}

impl App {
    /// 窓を開き、アイコン・フォント・音を用意する（まだ画面は無い。[`App::open_menu`] か [`App::play`] で）
    pub fn new(cfg: Val) -> Result<App, String> {
        Self::open(cfg, true)
    }

    /// visible=false なら見えない窓（録画。描く先は gfx.set_target で決める）
    pub fn open(cfg: Val, visible: bool) -> Result<App, String> {
        let w = cfg.get("window").cloned().unwrap_or(Val::Null);
        let (ww, wh) = (w.i("width", 1280).max(64) as u32, w.i("height", 720).max(64) as u32);
        let mut gfx = Gfx::new(ww, wh, "Alpedia", w.b("vsync", true), visible).map_err(|e| format!("窓を開けません: {e}"))?;
        let icon = paths::sauce().join("textures").join("alpedia.ico");
        if !gfx.set_icon(&icon.to_string_lossy()) {
            log::warn!(target: "app", "アイコンを読めません: {}", icon.display());
        }
        let font = find_font(&cfg);
        if !gfx.font(font.as_deref()) {
            log::warn!(target: "app", "フォントが見つかりません（config/settings.json の font で選べます）");
        }
        worlds::apply_window_settings(&mut gfx, &cfg, None);
        sound::apply(&cfg);
        log::info!(target: "app", "窓を開きました（{ww}×{wh}）");
        Ok(App { ctx: AppCtx { gfx, cfg }, mode: Mode::Quit, last: Instant::now(), autoshot: parse_autoshot(), game_frames: 0 })
    }

    /// メニューを開く（status：最初の画面に出す知らせ）
    pub fn open_menu(&mut self, notice: Option<MenuNotice>) {
        worlds::purge_trash();
        self.ctx.gfx.grab(false);
        sound::stop_loops();
        sound::set_override(None);
        let mut cx = MenuCtx::new(self.ctx.cfg.clone(), make_host());
        cx.notice = notice;
        let mut ui = Ui::new();
        ui.open(&mut self.ctx.gfx, &mut cx, Box::new(MainMenu::new()));
        self.mode = Mode::Menu(Box::new(Menu { ui, cx }));
    }

    /// メニューから、すぐ参加を始める（--join）
    pub fn join_direct(&mut self, addr: &str) {
        self.open_menu(None);
        let (host, port) = match addr.rsplit_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_string(), p.parse().unwrap_or(0)),
            _ => (addr.to_string(), 0),
        };
        if let Mode::Menu(m) = &mut self.mode {
            let cx = &mut m.cx;
            let port = if port == 0 { cx.host.default_port() } else { port };
            let mp = cx.cfg.get("multiplayer").cloned().unwrap_or(Val::Null);
            let (name, pw) = (mp.s("name", "player1").to_string(), mp.s("password", "").to_string());
            match cx.host.join(&host, port, &name, &pw) {
                Ok(j) => cx.joining = Some(j),
                Err(e) => cx.notice = Some(MenuNotice::JoinFailed(e)),
            }
        }
        self.goto_page("joining");
    }

    /// メニューのページを名前で開く（試し・撮影用。[`MainMenu::show_page`]）
    pub fn goto_page(&mut self, name: &str) {
        if let Mode::Menu(m) = &mut self.mode {
            let Menu { ui, cx } = m.as_mut();
            if let Some(mm) = ui.top_mut::<MainMenu>() {
                mm.show_page(name);
            }
            ui.rebuild_top(&mut self.ctx.gfx, cx);
        }
    }

    fn close_menu(&mut self) {
        if let Mode::Menu(m) = &mut self.mode {
            let Menu { ui, cx } = m.as_mut();
            ui.close_all(&mut self.ctx.gfx, cx);
            if let Some(mut j) = cx.joining.take() {
                j.cancel();
            }
            self.ctx.cfg = cx.cfg.clone();
        }
        self.mode = Mode::Quit;
    }

    /// ワールドで遊ぶ。開けなければメニュー（エラーの知らせ付き）
    pub fn play(&mut self, name: &str) {
        self.close_menu();
        log::info!(target: "app", "ワールドを開きます: {name}");
        let opener = WORLD_OPENER.with(|x| *x.borrow());
        let r = match opener {
            Some(f) => f(&mut self.ctx, name),
            // 要る：遊ぶ画面（担当：ワールド・遊ぶ画面）が set_world_opener で入れる
            None => Err(LoadError::Other("ワールドを開く仕組みがまだありません".into())),
        };
        match r {
            Ok(scene) => self.mode = Mode::Game(scene),
            Err(LoadError::ModErrors(errs)) => {
                log::error!(target: "app", "MOD のエラーで「{name}」を始められません（{} 件）", errs.len());
                self.open_menu(Some(MenuNotice::LoadErrors(name.to_string(), errs)));
            }
            Err(LoadError::Other(e)) => {
                log::error!(target: "app", "ワールドを開けません: {e}");
                self.open_menu(Some(MenuNotice::Error(format!("開けません: {e}"))));
            }
        }
    }

    fn joined(&mut self, result: Box<dyn Any>) {
        self.close_menu();
        let opener = JOINED_OPENER.with(|x| *x.borrow());
        let r = match opener {
            Some(f) => f(&mut self.ctx, result),
            None => Err("参加したワールドを開く仕組みがまだありません".into()),
        };
        match r {
            Ok(scene) => self.mode = Mode::Game(scene),
            Err(e) => {
                log::error!(target: "app", "参加したワールドを開けません: {e}");
                self.open_menu(Some(MenuNotice::JoinFailed(e)));
            }
        }
    }

    fn leave(&mut self, mut scene: Box<dyn GameScene>, la: LeaveAction) {
        scene.close(&mut self.ctx, la.save);
        drop(scene);
        sound::stop_loops();
        match la.to {
            Leave::Quit => self.mode = Mode::Quit,
            Leave::Play(n) => self.play(&n),
            Leave::Menu => {
                let notice = (!la.status.is_empty()).then(|| MenuNotice::Error(la.status.clone()));
                self.open_menu(notice);
            }
        }
    }

    /// 遊ぶ画面（型 S のとき。自動プレイ・試し用）
    pub fn scene<S: 'static>(&mut self) -> Option<&mut S> {
        match &mut self.mode {
            Mode::Game(s) => s.as_any()?.downcast_mut::<S>(),
            _ => None,
        }
    }

    /// まだ回っているか
    pub fn running(&self) -> bool {
        !matches!(self.mode, Mode::Quit)
    }

    /// メニューが開いているか
    pub fn in_menu(&self) -> bool {
        matches!(self.mode, Mode::Menu(_))
    }

    /// 1 フレーム回す。終わったら false
    pub fn frame(&mut self) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f64().min(MAX_DT);
        self.last = now;
        match std::mem::replace(&mut self.mode, Mode::Quit) {
            Mode::Quit => return false,
            Mode::Game(mut scene) => {
                // 撮るフレームは、描く前に頼んでおく
                self.game_frames += 1;
                let shot = self.autoshot.first().filter(|s| s.1 == self.game_frames).map(|s| s.0.clone());
                if let Some(p) = &shot {
                    self.ctx.gfx.screenshot(p);
                }
                match scene.frame(&mut self.ctx, dt) {
                    SceneResult::Continue => self.mode = Mode::Game(scene),
                    SceneResult::Leave(la) => self.leave(scene, la),
                }
                if shot.is_some() {
                    log::info!(target: "app", "画面を保存しました: {}", self.autoshot[0].0);
                    self.autoshot.remove(0);
                    if self.autoshot.is_empty() {
                        if let Mode::Game(scene) = std::mem::replace(&mut self.mode, Mode::Quit) {
                            self.leave(scene, LeaveAction::parse("quit", false, ""));
                        }
                    }
                }
            }
            Mode::Menu(mut m) => {
                let next = self.menu_frame(&mut m, dt);
                self.mode = Mode::Menu(m);
                match next {
                    Some(MenuOut::Quit) => {
                        self.close_menu();
                        self.mode = Mode::Quit;
                    }
                    Some(MenuOut::Play(n)) => self.play(&n),
                    None => {
                        let done = match &mut self.mode {
                            Mode::Menu(m) => joined_result(&mut m.cx),
                            _ => None,
                        };
                        if let Some(r) = done {
                            self.joined(r);
                        }
                    }
                }
            }
        }
        self.running()
    }

    fn menu_frame(&mut self, m: &mut Menu, dt: f64) -> Option<MenuOut> {
        let gfx = &mut self.ctx.gfx;
        for ev in gfx.pump() {
            if ev.kind == "close" {
                return Some(MenuOut::Quit);
            }
            m.ui.event(gfx, &mut m.cx, &ev);
        }
        m.ui.update(gfx, &mut m.cx, dt);
        sound::update(dt);
        gfx.set_clear(0.07, 0.09, 0.13);
        gfx.render();
        // 設定の画面で変えた設定を、アプリの方にも
        if !m.cx.out.is_empty() {
            self.ctx.cfg = m.cx.cfg.clone();
            return Some(m.cx.out.remove(0));
        }
        None
    }

    /// 終わるまで回す
    pub fn run_loop(&mut self) {
        while self.frame() {}
        self.close_menu();
        log::info!(target: "app", "終わります");
    }
}

/// 参加の準備を見る：済んだら受け取った物。失敗・やめたらメニューに知らせる
fn joined_result(cx: &mut MenuCtx) -> Option<Box<dyn Any>> {
    let j = cx.joining.as_mut()?;
    if let Some(e) = j.error() {
        cx.joining = None;
        cx.notice = Some(MenuNotice::JoinFailed(e));
        return None;
    }
    if j.cancelled() {
        cx.joining = None;
        return None;
    }
    if j.done() {
        let r = j.take_result();
        cx.joining = None;
        if r.is_none() {
            cx.notice = Some(MenuNotice::JoinFailed("受け取った物がありません".into()));
        }
        return r;
    }
    None
}

/// 画面のあるゲームを始める（終わるまで戻らない）。world：始めから遊ぶワールド（無ければメニュー）
pub fn run(cfg: Val, world: Option<String>) -> Result<(), String> {
    run_with(cfg, world, None)
}

/// join：始めから参加するホスト（"IP" か "IP:ポート"）
pub fn run_with(cfg: Val, world: Option<String>, join: Option<String>) -> Result<(), String> {
    set_world_opener(crate::client::play::open_world);
    set_joined_opener(crate::client::play::open_joined);
    set_menu_host(crate::net::menuhost::make);
    let mut app = App::new(cfg)?;
    match (world, join) {
        (_, Some(j)) => app.join_direct(&j),
        (Some(w), None) => app.play(&w),
        (None, None) => app.open_menu(None),
    }
    app.run_loop();
    Ok(())
}
