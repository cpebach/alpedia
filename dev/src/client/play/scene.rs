//! 遊ぶ画面（前の viewer.rs・viewer/{frame,input,hud}.rs・client_play.rs）。
//!
//! 1 フレームの流れ：入力 → 見回し → 歩く・飛ぶ・座席のキー → 物理（ホストかひとり）→ カメラ → 世界の描画 →
//! 体 → MOD の画面 → 狙っている物 → HUD → 音 → パネル → 描く。

use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

use crate::client::addon::{ClientAddon, ClientCx, ClientReq, Nearby, PlayCtx, PlayerBody};
use crate::client::app::{AppCtx, GameScene, LeaveAction, SceneResult};
use crate::client::gfx::{self, DynMesh, Gfx, Rgba};
use crate::client::icons;
use crate::client::panels::{self, PanelReq};
use crate::client::play::pause::Pause;
use crate::client::play::text::{self, HELP, QUIET_DEVICES, SEAT_KEYS};
use crate::client::play::touch::{TouchHud, TouchReq, MOUSE};
use crate::client::play::view::WorldView;
use crate::client::sound;
use crate::client::ui::{half_width, to_ui, OvId, Overlay, Txt, Ui};
use crate::core::hooks::{Hit, Item};
use crate::core::paint;
use crate::core::world::World;
use crate::net::client::{ClientSession, JoinResult};
use crate::net::game::{HostCfg, HostSession};
use crate::util::v3::{add, cross, dot, norm, scl, sub, V3};
use crate::util::{Val, ValExt};

/// 物理に使ってよい時間（秒／フレーム）。越えたら少し休ませる
const PHYS_BUDGET: f64 = 0.012;
/// 左を押し続けたとき：続けて壊し始めるまでの秒・次を壊すまでの秒
const BREAK_FIRST: f64 = 0.4;
const BREAK_NEXT: f64 = 0.2;
const PHYS_REST: f64 = 1.5;
/// 近くの物を探す距離（m）
const NEAR_RADIUS: f64 = 2.6;
/// HUD の文字の描く順
const HUD_BIN: i32 = 60_000;
/// MOD の HUD
const MOD_BIN: i32 = 70_000;

const BG: Rgba = [0.02, 0.03, 0.05, 0.55];

/// 体の見た目（MOD が引き受けないとき）：定義の色の箱
struct BoxBody {
    mesh: DynMesh,
}

impl BoxBody {
    fn new(gfx: &mut Gfx, parent: usize, defn: &Val) -> BoxBody {
        let col: Vec<f64> = defn.get("color").and_then(|c| c.as_array()).map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
        let col = if col.len() >= 3 { col } else { vec![1.0, 1.0, 1.0] };
        let mx = col.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let c: Vec<f32> = col.iter().map(|x| (if mx > 1.0 { x / 255.0 } else { *x }) as f32).collect();
        let mut mesh = gfx.dyn_mesh(parent);
        let (v, t) = gfx::box_verts([c[0], c[1], c[2], 1.0], -0.5, 0.5);
        let _ = mesh.set(gfx, &v, Some(&t));
        gfx.show(mesh.node, false);
        BoxBody { mesh }
    }
    fn update(&mut self, gfx: &mut Gfx, w: &World, k: usize, origin: V3, shown: bool) {
        let Some(p) = w.players.get(k) else { return };
        if !shown {
            gfx.show(self.mesh.node, false);
            return;
        }
        let up = unit(p.up);
        let f0 = p.look_fwd;
        let f1 = sub(f0, scl(up, dot(f0, up)));
        let f = if norm(f1) > 1e-6 { unit(f1) } else { cross(up, [1.0, 0.0, 0.0]) };
        let right = cross(up, f);
        let (h, r) = (p.height(), p.radius());
        let center = sub(add(p.pos, scl(up, h / 2.0 - r)), origin);
        gfx::set_box(gfx, self.mesh.node, center, [right, up, f], [r * 2.0, h, r * 1.4]);
        gfx.show(self.mesh.node, true);
    }
    fn destroy(&self, gfx: &mut Gfx) {
        self.mesh.remove(gfx);
    }
}

enum Body {
    Box(BoxBody, String),
    Mod(Box<dyn PlayerBody>, String),
}

fn unit(v: V3) -> V3 {
    let n = norm(v).max(1e-9);
    scl(v, 1.0 / n)
}

/// HUD の部品
struct Hud {
    ov: Overlay,
    lines: OvId,
    msg: OvId,
    aim: OvId,
    item: OvId,
    near: OvId,
    cross: OvId,
    shown: bool,
    /// アイテムバー（中身が変わったら作り直す）
    hb: Overlay,
    hb_state: String,
    /// 3D の枠：見ているブロック・置く場所
    highlight: usize,
    ghost: usize,
}

impl Hud {
    fn new(gfx: &mut Gfx, world_root: usize) -> Hud {
        let mut ov = Overlay::new(gfx, HUD_BIN);
        let lines = ov.label(gfx, "", 0.0, 0.0, Txt::new(0.026).anchor(0.0, 0.0).bg(BG));
        let msg = ov.label(gfx, "", 0.0, 0.0, Txt::new(0.024).anchor(0.0, 1.0).bg(BG));
        let aim = ov.label(gfx, "", 0.0, 0.0, Txt::new(0.022).anchor(1.0, 0.0).align(0).bg(BG));
        let item = ov.label(gfx, "", 0.0, 0.0, Txt::new(0.022).anchor(0.5, 1.0).align(1).bg(BG));
        let near = ov.label(gfx, "", 0.0, 0.0, Txt::new(0.022).anchor(1.0, 0.5).align(0).bg(BG));
        let cross = ov.panel(gfx, [-0.003, -0.003, 0.003, 0.003], [1.0, 1.0, 1.0, 0.9]);
        let hb = Overlay::new(gfx, HUD_BIN + 100);
        let highlight = gfx::wire_box(gfx, world_root, [1.0, 0.92, 0.2, 1.0], 0.025);
        let ghost = gfx::wire_box(gfx, world_root, [0.4, 1.0, 0.4, 1.0], 0.02);
        gfx.show(highlight, false);
        gfx.show(ghost, false);
        Hud { ov, lines, msg, aim, item, near, cross, shown: true, hb, hb_state: String::new(), highlight, ghost }
    }
    fn destroy(&mut self, gfx: &mut Gfx) {
        self.ov.destroy(gfx);
        self.hb.destroy(gfx);
        gfx.remove(self.highlight);
        gfx.remove(self.ghost);
    }
}

/// 処理の重さ（F3）
#[derive(Default)]
struct Perf {
    t: Option<Instant>,
    frames: u64,
    ticks: u64,
    phys: f64,
    rend: f64,
    text: String,
    log_t: Option<Instant>,
}

/// 遊ぶ画面
pub struct PlayScene {
    play: PlayCtx,
    ui: Ui<PlayCtx>,
    mod_hud: Overlay,
    hud: Hud,
    /// 画面のボタン・近くの物の札・仮想ジョイスティック
    touch_hud: TouchHud,
    addons: Vec<Box<dyn ClientAddon>>,
    addon_err: HashSet<String>,
    reqs: Vec<ClientReq>,
    wv: WorldView,
    /// LAN に公開中（ホスト）
    host: Option<HostSession>,
    /// マルチプレイに参加中
    client: Option<ClientSession>,
    /// 機器・プログラムの画面で触っている構築物（参加中は変えた分をホストへ送る）
    editing: Option<String>,
    bodies: HashMap<String, Body>,
    labels: HashMap<String, gfx::Text>,
    // 入力
    held: HashSet<String>,
    grabbed: bool,
    alt_free: bool,
    yaw_fwd: Option<V3>,
    /// 前のフレームにプレイヤーへ書いた向き（ワールド側が向きを変えたら、そちらに合わせる）
    look_set: Option<V3>,
    pitch: f64,
    third: bool,
    was_seated: bool,
    third_before_seat: bool,
    sel: usize,
    dir_index: usize,
    /// ホイールを押したまま塗っている（最後に塗ったブロック）
    painting: Option<Option<(String, usize)>>,
    /// 左を押し続けている：次に壊す・掘る時刻
    breaking: Option<f64>,
    // 狙っている物
    hit: Option<Hit>,
    aim_txt: String,
    near_list: Vec<Nearby>,
    show_help: bool,
    debug_hud: bool,
    /// MOD が HUD を隠している
    mod_hide_hud: bool,
    cam_override: Option<(V3, V3, V3, f64)>,
    // 物理
    acc: f64,
    phys_rest: Option<Instant>,
    // 音
    lit: HashSet<(String, usize)>,
    snd_t: f64,
    perf: Perf,
    // カメラ（前のフレーム）
    origin: V3,
    cam_fwd: V3,
    cam_up: V3,
    /// 縦の視野角（度。前のフレーム）
    vfov: f64,
    ui_was_open: bool,
    leave: Option<LeaveAction>,
    /// 動作の確かめ：環境変数 ALPEDIA_AUTOKEYS="フレーム:キー,…"（キーは設定のキーの名前・"click0"/"click1"/"click2"・
    /// "turn:dx:dy"（マウスの量）・"look:x:y:z:度"（見る向き）・"hold:キー"/"release:キー"）
    autokeys: Vec<(u64, String)>,
    frame_no: u64,
}

fn parse_autokeys() -> Vec<(u64, String)> {
    let Ok(v) = std::env::var("ALPEDIA_AUTOKEYS") else { return vec![] };
    v.split(',').filter_map(|e| {
        let (f, k) = e.split_once(':')?;
        Some((f.trim().parse().ok()?, k.to_string()))
    }).collect()
}

/// 口に渡す物を作る（self の欄を別々に借りる）
macro_rules! cx {
    ($s:ident, $gfx:expr) => {
        ClientCx {
            gfx: $gfx,
            play: &mut $s.play,
            hud: &mut $s.mod_hud,
            origin: $s.origin,
            cam_fwd: $s.cam_fwd,
            cam_up: $s.cam_up,
            screen: (0, 0),
            reqs: &mut $s.reqs,
        }
    };
}

/// MOD の口を順に呼ぶ。エラー（panic）は 1 回だけ知らせて、その MOD は飛ばす。first：最初に Some を返したところで止める
fn each_addon<R>(addons: &mut [Box<dyn ClientAddon>], errs: &mut HashSet<String>, cx: &mut ClientCx<'_>, what: &str, first: bool,
                 mut f: impl FnMut(&mut dyn ClientAddon, &mut ClientCx<'_>) -> Option<R>) -> Option<R> {
    let mut out = None;
    for a in addons.iter_mut() {
        let name = a.name().to_string();
        let key = format!("{name}:{what}");
        if errs.contains(&key) {
            continue;
        }
        let r = catch_unwind(AssertUnwindSafe(|| f(a.as_mut(), cx)));
        match r {
            Ok(Some(v)) => {
                out = Some(v);
                if first {
                    break;
                }
            }
            Ok(None) => {}
            Err(e) => {
                let m = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                log::error!(target: "play", "MOD '{name}' の画面でエラー（{what}）: {m}");
                errs.insert(key);
                cx.play.world.message(&format!("⚠ MOD '{name}' の画面でエラー（logs/latest.log）"));
            }
        }
    }
    out
}

fn ctl(cfg: &Val, action: &str, d: &str) -> String {
    let s = panels::control(cfg, action);
    if s.is_empty() {
        d.to_string()
    } else {
        s
    }
}

/// 自動プレイ・試しが見る口
impl PlayScene {
    pub fn ctx(&mut self) -> &mut PlayCtx {
        &mut self.play
    }
    pub fn ui(&mut self) -> &mut Ui<PlayCtx> {
        &mut self.ui
    }
    /// 狙っている物
    pub fn aimed(&self) -> Option<&Hit> {
        self.hit.as_ref()
    }
    /// 近くの使える物（E で使う順）
    pub fn nearby(&self) -> &[Nearby] {
        &self.near_list
    }
    /// (体の前, 見上げる角度 rad)
    pub fn facing(&self) -> (Option<V3>, f64) {
        (self.yaw_fwd, self.pitch)
    }
    /// カメラの（場所, 前, 上）
    pub fn view(&self) -> (V3, V3, V3) {
        (self.origin, self.cam_fwd, self.cam_up)
    }
    /// マウスで見回しているか・三人称か・選んでいる枠・置く向き
    pub fn modes(&self) -> (bool, bool, usize, usize) {
        (self.grabbed, self.third, self.sel, self.dir_index)
    }
    /// MOD の画面側（型 S のとき）
    pub fn addon<S: 'static>(&mut self) -> Option<&mut S> {
        self.addons.iter_mut().find_map(|a| a.as_any_mut().downcast_mut::<S>())
    }
    /// 処理の重さの文
    pub fn perf_text(&self) -> &str {
        &self.perf.text
    }
}

impl PlayScene {
    /// ワールドを開いた直後の遊ぶ画面を作る
    /// マルチプレイに参加して開く
    pub fn new_client(app: &mut AppCtx, world: World, session: ClientSession) -> PlayScene {
        let mut s = PlayScene::new(app, world, true);
        s.client = Some(session);
        s
    }

    pub fn new(app: &mut AppCtx, mut world: World, is_client: bool) -> PlayScene {
        let gfx = &mut app.gfx;
        panels::install();
        // アイテムバー（無ければ初期の物）
        let reg = world.registry.clone();
        {
            let p = world.local_player_mut();
            let hb = panels::inventory::ensure_hotbar(p, &reg);
            p.hotbar = Some(hb);
        }
        let wv = WorldView::new(gfx, &world, &app.cfg);
        let hud = Hud::new(gfx, wv.root);
        let mod_hud = Overlay::new(gfx, MOD_BIN);
        let touch_hud = TouchHud::new(gfx);
        let play = PlayCtx { world, cfg: app.cfg.clone(), is_client, camera_mode: false, leave: None, ui_open: false, hold: false, extra: Box::new(()) };
        let mut s = PlayScene {
            play, ui: Ui::new(), mod_hud, hud, touch_hud, addons: vec![], addon_err: HashSet::new(), reqs: vec![], wv, host: None, client: None, editing: None,
            bodies: HashMap::new(), labels: HashMap::new(), held: HashSet::new(), grabbed: false, alt_free: false, yaw_fwd: None, look_set: None,
            pitch: 0.0, third: false, was_seated: false, third_before_seat: false, sel: 0, dir_index: 0, painting: None, breaking: None, hit: None,
            aim_txt: String::new(), near_list: vec![], show_help: false, debug_hud: false, mod_hide_hud: false, cam_override: None,
            acc: 0.0, phys_rest: None, lit: HashSet::new(), snd_t: 0.0, perf: Perf::default(), origin: [0.0; 3], cam_fwd: [1.0, 0.0, 0.0],
            cam_up: [0.0, 0.0, 1.0], vfov: 60.0, ui_was_open: false, leave: None, autokeys: parse_autokeys(), frame_no: 0,
        };
        s.origin = s.play.world.local_player().eye();
        // 見ている向き（保存した向きから）
        let lf = s.play.world.local_player().look_fwd;
        if norm(lf) > 1e-6 {
            s.yaw_fwd = Some(lf);
            s.pitch = s.play.world.local_player().pitch;
        }
        // MOD の画面側
        let mods = s.play.world.mods.clone();
        let mut addons = {
            let mut cx = cx!(s, gfx);
            let mut v = crate::land::client_parts(&mut cx);
            v.extend(crate::mods::client_addons(&mods, &mut cx));
            v
        };
        if s.play.world.has_addon("survival") && !addons.iter().any(|a| a.name() == "survival") {
            addons.insert(0, Box::new(SurvivalClient::new(gfx, &mut s.mod_hud)));
        }
        s.addons = addons;
        {
            let mut addons_v = std::mem::take(&mut s.addons);
            let mut cx = cx!(s, gfx);
            each_addon::<()>(&mut addons_v, &mut s.addon_err, &mut cx, "start", false, |a, cx| {
                a.start(cx);
                None
            });
            s.addons = addons_v;
        }
        sound::apply(&s.play.cfg);
        s.set_grab(gfx, true);
        log::info!(target: "play", "遊ぶ画面を開きました: {}（MOD の画面 {} 個）", s.play.world.name, s.addons.len());
        s
    }

    fn touch_mode(&self) -> bool {
        self.play.cfg.get("controls").map_or(false, |c| c.b("touch", false))
    }

    fn set_grab(&mut self, gfx: &mut Gfx, on: bool) {
        let on = on && !self.touch_mode();
        self.grabbed = on;
        gfx.grab(on);
    }

    /// (前, 右, 上, 視線)
    fn look_vectors(&mut self) -> (V3, V3, V3, V3) {
        let up = unit(self.play.world.local_player().up);
        let refv = || if up[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let yaw = self.yaw_fwd.unwrap_or_else(|| {
            let r = refv();
            sub(r, scl(up, dot(r, up)))
        });
        let mut f = sub(yaw, scl(up, dot(yaw, up)));
        if norm(f) < 1e-3 {
            let r = refv();
            f = sub(r, scl(up, dot(r, up)));
        }
        let f = unit(f);
        self.yaw_fwd = Some(f);
        let look = add(scl(f, self.pitch.cos()), scl(up, self.pitch.sin()));
        (f, cross(up, f), up, look)
    }

    fn turn(&mut self, dx: f64, dy: f64, sens: f64) {
        let (f, _, up, _) = self.look_vectors();
        let ang = dx * sens;
        self.yaw_fwd = Some(add(scl(f, ang.cos()), scl(cross(up, f), ang.sin())));
        self.pitch = (self.pitch - dy * sens).clamp(-1.55, 1.55);
    }

    fn sfx(&self, name: &str) {
        sound::sfx(name, 1.0);
    }

    // ------------------------------------------------------------------ 入力

    fn input(&mut self, gfx: &mut Gfx) -> bool {
        let (mut dx, mut dy) = (0.0, 0.0);
        for ev in gfx.pump() {
            let kind = ev.kind.as_str();
            if kind == "close" {
                self.leave = Some(LeaveAction::parse("quit", !self.play.is_client, ""));
                return false;
            }
            // MOD の HUD のボタン・画面のボタン（カーソルが出ているとき）
            let free = (!self.grabbed || self.alt_free) && self.ui.is_empty();
            if kind == "button" && ev.a > 0.5 && free {
                let (x, y) = self.ui.mouse;
                if let Some(act) = self.mod_hud.click(x, y) {
                    self.mod_hud_click(gfx, act);
                    continue;
                }
                if ev.n == 0 && self.touch_hud.down(gfx, &self.play.cfg, MOUSE, x, y) {
                    continue;
                }
            }
            if kind == "button" && ev.a < 0.5 && ev.n == 0 {
                let (x, y) = self.ui.mouse;
                self.touch_hud.up(gfx, &self.play.cfg, MOUSE, x, y);
            }
            if kind == "button" && ev.a < 0.5 && ev.n == 2 {
                self.painting = None;
            }
            if kind == "button" && ev.a < 0.5 && ev.n == 0 {
                self.breaking = None;
            }
            if kind == "cursor" && self.ui.is_empty() {
                let (x, y) = to_ui(gfx, ev.a, ev.b);
                self.ui.mouse = (x, y);
                self.mod_hud.hover(gfx, x, y);
                self.touch_hud.moved(gfx, MOUSE, x, y);
            }
            if let Some(ph) = kind.strip_prefix("touch:") {
                // 指：画面のボタン・ジョイスティック・なぞる（パネルが開いているときはパネルのクリックにする）
                let (x, y) = to_ui(gfx, ev.a, ev.b);
                if !self.ui.is_empty() {
                    self.ui.mouse = (x, y);
                    let b = match ph {
                        "start" => Some(1.0),
                        "end" => Some(0.0),
                        _ => None,
                    };
                    if let Some(a) = b {
                        let e = crate::view::Event { kind: "button".into(), a, b: 0.0, n: 0 };
                        self.ui.event(gfx, &mut self.play, &e);
                    }
                    continue;
                }
                match ph {
                    "start" => {
                        self.touch_hud.down(gfx, &self.play.cfg, ev.n, x, y);
                    }
                    "move" => self.touch_hud.moved(gfx, ev.n, x, y),
                    _ => self.touch_hud.up(gfx, &self.play.cfg, ev.n, x, y),
                }
                continue;
            }
            if self.ui.event(gfx, &mut self.play, &ev) {
                continue;
            }
            if let Some(k) = kind.strip_prefix("key:") {
                if k == "alt" {
                    // Alt を押している間はカーソルを出す（画面のボタンを押せる）
                    if ev.a > 0.5 && self.grabbed {
                        self.alt_free = true;
                        gfx.grab(false);
                    } else if ev.a < 0.5 && self.alt_free {
                        self.alt_free = false;
                        gfx.grab(self.grabbed);
                    }
                    continue;
                }
                let ck = panels::cfg_key(k);
                if ev.a > 0.5 {
                    self.held.insert(ck.clone());
                    if ev.n == 0 {
                        self.key(gfx, &ck);
                    }
                } else {
                    self.held.remove(&ck);
                }
            } else if kind == "mouse" {
                if self.grabbed && !self.alt_free {
                    dx += ev.a;
                    dy += ev.b;
                }
            } else if kind == "button" && ev.a > 0.5 && !self.grabbed {
                if !self.touch_mode() {
                    self.set_grab(gfx, true);
                }
            } else if kind == "button" && ev.a > 0.5 {
                self.click(ev.n);
                if ev.n == 0 {
                    self.breaking = Some(crate::util::clock::mono() + BREAK_FIRST);
                }
                self.painting = (ev.n == 2 && !self.held.contains("left shift")).then(|| self.aimed_block());
            } else if kind == "wheel" && ev.a != 0.0 {
                let d: i64 = if ev.a > 0.0 { -1 } else { 1 };
                self.sel = (self.sel as i64 + d).rem_euclid(9) as usize;
            } else if kind == "focus" && ev.a < 0.5 {
                self.held.clear();
                self.painting = None;
                self.breaking = None;
                self.touch_hud.release_all(gfx);
            }
        }
        // 左を押している間：続けて壊す・掘る
        let now = crate::util::clock::mono();
        if self.breaking.map_or(false, |t| now >= t) {
            if self.ui.is_empty() && self.grabbed && !self.alt_free {
                self.breaking = Some(now + BREAK_NEXT);
                self.click(0);
            } else {
                self.breaking = None;
            }
        }
        if dx != 0.0 || dy != 0.0 {
            let sens = self.play.cfg.get("controls").map_or(60.0, |c| c.f("mouse_sensitivity", 60.0)) / 60.0 * 0.0025;
            self.turn(dx, dy, sens);
        }
        true
    }

    fn mod_hud_click(&mut self, gfx: &mut Gfx, act: crate::client::ui::Act) {
        // MOD の HUD のボタン：Act の中身は MOD が決める（ClientReq を積む関数なら呼ぶ）
        if let Some(f) = act.get::<std::rc::Rc<dyn Fn(&mut ClientCx<'_>)>>().cloned() {
            let mut cx = cx!(self, gfx);
            f(&mut cx);
        }
    }

    /// 狙っているブロック（構築物, 番号）
    fn aimed_block(&self) -> Option<(String, usize)> {
        let h = self.hit.as_ref().filter(|h| h.kind == "voxel")?;
        Some((h.construct.clone()?, h.index))
    }

    /// 狙っているブロックの色（塗っていなければ元の色）"rrggbb"
    fn aimed_color(&self) -> Option<String> {
        let (cid, i) = self.aimed_block()?;
        let c = self.play.world.constructs.get(&cid)?;
        let m = c.mats.get(i)?;
        let own = c.devs.get(i).and_then(|d| d.as_ref()).and_then(|d| c.reg.device(&d.def)).and_then(|d| d.v3("color"));
        Some(paint::hex(paint::color(m).or(own).unwrap_or_else(|| c.reg.material_color(m))))
    }

    /// 真ん中：塗る。左 Shift を押していれば色を取る（X-80）
    fn paint_block(&mut self) {
        if self.held.contains("left shift") {
            if let Some(h) = self.aimed_color() {
                panels::paint::pick(&mut self.play, &h);
                self.play.world.message(&format!("塗る色を #{h} にしました"));
                self.sfx("click");
            }
            return;
        }
        let hex = panels::paint::current(&self.play.cfg);
        let hit = self.hit.clone();
        if self.play.world.paint(hit.as_ref(), &hex) {
            self.sfx("place");
        }
    }

    /// 左：壊す・掘る、右：置く、真ん中：塗る
    fn click(&mut self, button: i64) {
        let seated = self.play.world.local_player().seated.is_some();
        let Some(hit) = self.hit.clone().filter(|_| !seated) else {
            if button == 1 && !seated {
                self.place(None);
            }
            return;
        };
        if button == 0 {
            if hit.kind == "voxel" {
                if self.play.world.remove(Some(&hit)) {
                    self.sfx("break");
                }
            } else if ["terrain", "water", "tree"].contains(&hit.kind.as_str()) && self.play.world.dig(Some(&hit), 0.8) {
                self.sfx("dig");
            }
        } else if button == 1 {
            self.place(Some(&hit));
        } else if button == 2 {
            self.paint_block();
        }
    }

    fn place(&mut self, hit: Option<&Hit>) {
        let item = self.play.world.local_player().hotbar.as_ref().and_then(|h| h.get(self.sel).cloned()).flatten();
        let Some(item) = item else {
            self.play.world.message("アイテムバーのこの枠は空です");
            return;
        };
        let (_, _, _, look) = self.look_vectors();
        let ok = self.play.world.place(hit, &item, self.dir_index, look);
        self.sfx(if ok { if matches!(item, Item::Device(_)) { "device" } else { "place" } } else { "error" });
    }

    /// 見ている物が使えるか（機器・MOD の物）
    fn usable(&mut self, gfx: &mut Gfx, hit: &Hit) -> bool {
        if hit.kind == "voxel" {
            if let Some(c) = hit.construct.as_ref().and_then(|cid| self.play.world.constructs.get(cid)) {
                if c.devs.get(hit.index).map_or(false, |d| d.is_some()) {
                    return true;
                }
            }
        }
        let mut addons = std::mem::take(&mut self.addons);
        let r = {
            let mut cx = cx!(self, gfx);
            each_addon(&mut addons, &mut self.addon_err, &mut cx, "aim", true, |a, cx| a.aim(cx, hit))
        };
        self.addons = addons;
        r.is_some()
    }

    /// E：MOD が使わなければワールドの interact（機器・席）
    fn do_interact(&mut self, gfx: &mut Gfx, hit: &Hit) {
        let mut addons = std::mem::take(&mut self.addons);
        let used = {
            let mut cx = cx!(self, gfx);
            each_addon(&mut addons, &mut self.addon_err, &mut cx, "interact", true, |a, cx| a.interact(cx, hit).then_some(()))
        };
        self.addons = addons;
        if used.is_some() {
            self.sfx("click");
            return;
        }
        let mut kind = String::new();
        if hit.kind == "voxel" {
            if let Some(c) = hit.construct.as_ref().and_then(|cid| self.play.world.constructs.get(cid)) {
                if let Some(Some(d)) = c.devs.get(hit.index) {
                    kind = c.reg.device_type(&d.def).unwrap_or("").to_string();
                }
            }
        }
        self.play.world.interact(Some(hit));
        self.sfx(if kind == "seat" { "seat" } else { "click" });
    }

    fn addon_key(&mut self, gfx: &mut Gfx, k: &str) -> bool {
        let mut addons = std::mem::take(&mut self.addons);
        let r = {
            let mut cx = cx!(self, gfx);
            each_addon(&mut addons, &mut self.addon_err, &mut cx, "on_key", true, |a, cx| a.on_key(cx, k).then_some(()))
        };
        self.addons = addons;
        r.is_some()
    }

    fn open(&mut self, gfx: &mut Gfx, s: Box<dyn crate::client::ui::Screen<PlayCtx>>) {
        self.held.clear();
        self.set_grab(gfx, false);
        self.mod_hud.show_all(gfx, false);
        self.ui.open(gfx, &mut self.play, s);
    }

    fn open_map(&mut self, gfx: &mut Gfx, select: Option<String>) {
        let places: Vec<String> = {
            let w = &self.play.world;
            let ads = w.addons.clone();
            ads.iter().flat_map(|a| a.borrow_mut().map_places(w)).map(|p| p.id).collect()
        };
        let mut openable = HashSet::new();
        {
            let cx = cx!(self, gfx);
            for p in places {
                if self.addons.iter().any(|a| a.map_can_open(&cx, &p)) {
                    openable.insert(p);
                }
            }
        }
        let s = panels::map_screen(&mut self.play, select, openable);
        self.open(gfx, s);
    }

    /// P：見ている機器の設定
    fn open_editor(&mut self, gfx: &mut Gfx) {
        let target = self.hit.as_ref().filter(|h| h.kind == "voxel").and_then(|h| {
            let cid = h.construct.clone()?;
            let c = self.play.world.constructs.get(&cid)?;
            c.devs.get(h.index)?.as_ref()?;
            Some((cid, h.index))
        });
        let Some((cid, i)) = target else {
            self.play.world.message("機器を見ながら P を押すと設定を開けます");
            return;
        };
        if let Some(s) = panels::device_panel(&mut self.play, &cid, i) {
            self.editing = Some(cid.clone());
            if let Some(c) = self.client.as_mut() {
                c.set_editing(Some(cid));
            }
            self.open(gfx, s);
        }
    }

    fn enter_camera(&mut self, gfx: &mut Gfx) {
        let emotes: Vec<(String, String)> = self.addons.iter().flat_map(|a| {
            let n = a.name().to_string();
            a.emotes().into_iter().map(move |(label, _)| (n.clone(), label))
        }).collect();
        self.play.camera_mode = true;
        let s = panels::camera_mode(&mut self.play, emotes);
        self.open(gfx, s);
        let mut addons = std::mem::take(&mut self.addons);
        {
            let mut cx = cx!(self, gfx);
            each_addon::<()>(&mut addons, &mut self.addon_err, &mut cx, "on_camera", false, |a, cx| {
                a.on_camera(cx, true);
                None
            });
        }
        self.addons = addons;
    }

    fn save(&mut self) {
        if self.play.is_client {
            self.play.world.message("保存はホストがします");
            return;
        }
        self.play.world.save();
        self.play.world.message("保存しました");
    }

    /// F9：見ている（座っている）構築物を OBJ で出力
    fn export_obj(&mut self) {
        let w = &mut self.play.world;
        let target = w.local_player().seated.as_ref().map(|s| s.0.clone())
            .or_else(|| self.hit.as_ref().filter(|h| h.kind == "voxel").and_then(|h| h.construct.clone()));
        let Some(cid) = target else {
            w.message("構築物を見ながら（または座って）F9 を押すと OBJ で出力します");
            return;
        };
        match w.export_obj(&cid) {
            Ok(p) => w.message(&format!("OBJ を出力しました: {}", p.display())),
            Err(e) => w.message(&format!("出力できません: {e}")),
        }
    }

    fn start_hosting(&mut self) {
        if self.host.is_some() || self.client.is_some() {
            return;
        }
        let cfg = HostCfg::from_cfg(&self.play.cfg);
        let port = cfg.port;
        match HostSession::open(&mut self.play.world, cfg) {
            Ok(h) => {
                let a = h.addresses();
                self.play.world.message(&format!("LAN に公開しました: {}（参加する人はメニューの「マルチプレイ」から）",
                                                 a.iter().take(2).cloned().collect::<Vec<_>>().join("  ")));
                self.play.extra = Box::new(a);
                self.host = Some(h);
            }
            Err(e) => {
                log::error!(target: "play", "LAN に公開できません: {e}");
                self.play.world.message(&format!("LAN に公開できません（ポート {port} が使えない？）: {e}"));
            }
        }
    }

    /// 参加中・公開中の HUD の行
    fn net_lines(&self) -> Vec<String> {
        let w = &self.play.world;
        if let Some(c) = &self.client {
            return vec![format!("マルチプレイ参加中（ホスト {}）  {} 人", c.host_name, 1 + c.others(w).len())];
        }
        if let Some(h) = &self.host {
            let a = h.addresses().into_iter().next().unwrap_or_default();
            let locked = h.info(w).b("locked", false);
            return vec![format!("LAN に公開中 {a}  {} 人{}", 1 + h.peers().len(), if locked { "（合言葉あり）" } else { "" })];
        }
        vec![]
    }

    /// キーを押した（設定のキーの名前）
    fn key(&mut self, gfx: &mut Gfx, k: &str) {
        let cfg = self.play.cfg.clone();
        let is = |a: &str, d: &str| ctl(&cfg, a, d) == k;
        let digit = k.chars().count() == 1 && "123456789".contains(k);
        if self.play.world.local_player().seated.is_some() && k != "escape" {
            let in_seat = SEAT_KEYS.contains(&k) || digit;
            if in_seat && !is("interact", "e") {
                // 数字はホットバーの欄。何も動かないキーなら「このキーには動作が設定されていません」（A-27）
                self.play.world.key_pressed(k, None);
            }
            if is("inventory", "i") {
                let s = panels::seat_screen(&mut self.play);
                self.open(gfx, s);
            } else if is("map", "k") {
                self.open_map(gfx, None);
            } else if is("interact", "e") {
                self.play.world.interact(None);
                self.sfx("seat");
            } else if is("third_person", "v") {
                self.third = !self.third;
            } else if is("save", "f5") {
                self.save();
            } else if is("export", "f9") {
                self.export_obj();
            } else if !in_seat {
                self.addon_key(gfx, k);
            }
            return;
        }
        if digit {
            self.sel = k.parse::<usize>().unwrap_or(1) - 1;
        } else if is("rotate", "r") {
            self.dir_index = (self.dir_index + 1) % 6;
        } else if is("interact", "e") {
            let mut hit = self.hit.clone();
            let usable = match hit.clone() {
                Some(h) => self.usable(gfx, &h),
                None => false,
            };
            if !usable {
                // 見ている物が使えなければ、近くの物（機器・MOD の受付・お店など）
                if let Some(t) = self.nearby_targets(gfx).into_iter().find(|t| t.kind == "e") {
                    hit = Some(t.hit);
                }
            }
            if let Some(h) = hit {
                self.do_interact(gfx, &h);
            }
        } else if is("new_construct", "n") {
            self.place(None);
        }
        if k == "escape" {
            self.open(gfx, Box::new(Pause::new()));
        } else if is("inventory", "i") {
            let s = panels::inventory(&mut self.play, self.sel);
            self.open(gfx, s);
        } else if is("paint_menu", "b") {
            let aimed = self.aimed_color();
            let s = panels::paint_panel(&mut self.play, aimed);
            self.open(gfx, s);
        } else if is("map", "k") {
            self.open_map(gfx, None);
        } else if is("edit_script", "p") {
            self.open_editor(gfx);
        } else if is("jetpack", "f") {
            let p = self.play.world.local_player_mut();
            p.jetpack = !p.jetpack;
        } else if is("save", "f5") {
            self.save();
        } else if is("third_person", "v") {
            self.third = !self.third;
        } else if is("toggle_help", "f1") {
            self.show_help = !self.show_help;
        } else if is("debug_hud", "f3") {
            self.debug_hud = !self.debug_hud;
        } else if k == "f11" {
            let fs = gfx.fullscreen();
            gfx.set_fullscreen(!fs);
        } else if is("camera_mode", "c") {
            self.enter_camera(gfx);
        } else if is("export", "f9") {
            self.export_obj();
        } else if is("import", "f8") {
            let s = panels::import_panel(&mut self.play);
            self.open(gfx, s);
        } else if !(is("forward", "w") || is("back", "s") || is("left", "a") || is("right", "d") || is("jump", "space")) {
            self.addon_key(gfx, k);
        }
    }

    // ------------------------------------------------------------------ 近くの物

    /// 近くの触れる物（使う順に 4 つまで）
    fn nearby_targets(&mut self, gfx: &mut Gfx) -> Vec<Nearby> {
        let w = &mut self.play.world;
        if w.local_player().seated.is_some() {
            return vec![];
        }
        let eye = w.local_player().eye();
        let surv = !w.creative();
        let mut out: Vec<Nearby> = vec![];
        for cid in w.constructs_near(eye, NEAR_RADIUS) {
            let Some(c) = w.constructs.get_mut(&cid) else { continue };
            if c.n() == 0 || !c.has_devices() {
                continue;
            }
            for i in 0..c.devs.len() {
                let Some(d) = c.devs[i].as_ref() else { continue };
                let t = c.reg.device_type(&d.def).unwrap_or("").to_string();
                if QUIET_DEVICES.contains(&t.as_str()) || (d.name == crate::land::megalopolis::build::KIOSK && crate::land::megalopolis::MegaSystem::kiosk_id(&cid)) {
                    continue; // 売店は MOD の側（megalopolis::client）が出す
                }
                let ctr = c.voxel_center(i);
                let dist = norm(sub(ctr, eye));
                if dist > NEAR_RADIUS {
                    continue;
                }
                let hit = Hit { kind: "voxel".into(), t: dist, point: ctr, normal: [0.0; 3], construct: Some(cid.clone()), index: i, face: 2,
                                ..Default::default() };
                out.push(Nearby { label: format!("{}（{}）", text::nearby_label(&t, surv), d.name), hit, kind: "e".into(), dist,
                                  icon: "interact".into() });
            }
        }
        let pos = self.play.world.local_player().pos;
        let mut addons = std::mem::take(&mut self.addons);
        {
            let mut cx = cx!(self, gfx);
            let mut more: Vec<Nearby> = vec![];
            each_addon::<()>(&mut addons, &mut self.addon_err, &mut cx, "nearby", false, |a, cx| {
                more.extend(a.nearby(cx, pos, NEAR_RADIUS));
                None
            });
            out.extend(more);
            let mut keyed: Vec<((f64, f64), Nearby)> = out.into_iter().map(|t| {
                let pr: f64 = addons.iter().map(|a| a.nearby_priority(&cx, &t.hit)).sum();
                // 操縦席は 1.5 m 近い物として扱う（ロケットの席の横で E を押すと、推進機が点火していた。X-77）
                let seat = t.hit.construct.as_ref().and_then(|c| cx.play.world.constructs.get(c)).is_some_and(|c| c.dev_type(t.hit.index) == Some("seat"));
                ((pr, t.dist - if seat { 1.5 } else { 0.0 }), t)
            }).collect();
            keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            out = keyed.into_iter().take(4).map(|x| x.1).collect();
        }
        self.addons = addons;
        out
    }

    // ------------------------------------------------------------------ カメラ

    /// 三人称のカメラが壁の向こうに入らないように手前で止める（乗っている乗り物は通り抜ける）
    fn camera_clip(&mut self, eye: V3, offset: V3) -> V3 {
        let n = norm(offset);
        if n < 1e-6 {
            return eye;
        }
        let d = scl(offset, 1.0 / n);
        let own = self.play.world.local_player().seated.as_ref().map(|s| s.0.clone());
        let (mut start, mut left) = (eye, n);
        for _ in 0..4 {
            let Some(h) = self.play.world.raycast(start, d, left) else { return add(eye, offset) };
            if h.kind == "voxel" && own.is_some() && h.construct == own {
                let step = h.t + 0.05; // 自分の乗り物：その先から調べ直す
                start = add(start, scl(d, step));
                left -= step;
                if left <= 0.0 {
                    return add(eye, offset);
                }
                continue;
            }
            let q = sub(add(start, scl(d, h.t)), eye);
            let k = (norm(q) - 0.4).max(0.3);
            return add(eye, scl(d, k));
        }
        add(eye, offset)
    }

    fn extent(&self, cid: &str) -> Option<(V3, f64)> {
        let c = self.play.world.constructs.get(cid)?;
        if c.n() == 0 {
            return None;
        }
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in &c.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((c.center_of_mass(), norm(sub(hi, lo))))
    }

    /// (目の位置, 視線, 上)
    fn camera(&mut self, gfx: &mut Gfx, look: V3, up: V3) -> (V3, V3, V3) {
        if let Some((e, f, u, _)) = self.cam_override {
            return (e, f, u);
        }
        let mut origin = self.play.world.local_player().eye();
        // 座ったら三人称（降りたら元に）。V でいつでも切り替え
        let seat = self.play.world.local_player().seated.as_ref().map(|s| s.0.clone());
        let seated = seat.is_some();
        if seated && !self.was_seated {
            self.third_before_seat = self.third;
            self.third = true;
        } else if self.was_seated && !seated {
            self.third = self.third_before_seat;
        }
        self.was_seated = seated;
        if let Some(cm) = self.ui.top_mut::<panels::camera::CameraMode>() {
            if let Some(c) = cm.camera() {
                return c;
            }
        }
        if self.third {
            if let Some(cid) = seat.clone() {
                // 遠隔操作：操っている物（ドローンなど）の後ろから
                let mut addons = std::mem::take(&mut self.addons);
                let target = {
                    let mut cx = cx!(self, gfx);
                    each_addon(&mut addons, &mut self.addon_err, &mut cx, "seat_camera", true, |a, cx| a.seat_camera(cx, &cid))
                };
                self.addons = addons;
                if let Some((com, ext)) = target.and_then(|t| self.extent(&t)) {
                    let dist = (ext * 2.0).clamp(4.0, 30.0);
                    return (add(sub(com, scl(look, dist)), scl(up, dist * 0.25)), look, up);
                }
            }
            let mut dist = 5.0;
            if let Some((_, ext)) = seat.as_deref().and_then(|cid| self.extent(cid)) {
                dist = (ext * 1.3).clamp(5.0, 40.0); // 乗り物の大きさに合わせて離れる
            }
            origin = self.camera_clip(origin, add(scl(look, -dist), scl(up, 0.8 + dist * 0.1)));
        }
        (origin, look, up)
    }

    // ------------------------------------------------------------------ 狙っている物

    fn aim(&mut self, gfx: &mut Gfx, look: V3) {
        let seated = self.play.world.local_player().seated.is_some();
        let hit = if seated {
            None
        } else {
            let p = self.play.world.local_player();
            let (eye, reach) = (p.eye(), p.defn.f("reach", 8.0));
            self.play.world.raycast_aim(eye, look, reach)
        };
        self.hit = hit.clone();
        let origin = self.origin;
        let (hl, gh) = (self.hud.highlight, self.hud.ghost);
        let Some(h) = hit else {
            gfx.show(hl, false);
            gfx.show(gh, false);
            self.aim_txt.clear();
            return;
        };
        let (fwd, right, _, _) = self.look_vectors();
        let vsize = self.play.world.settings.f("voxel_size", 0.5);
        if !matches!(h.kind.as_str(), "voxel" | "terrain" | "water") {
            // MOD の物（街の建物・NPC など）
            let mut addons = std::mem::take(&mut self.addons);
            let r = {
                let mut cx = cx!(self, gfx);
                each_addon(&mut addons, &mut self.addon_err, &mut cx, "aim", true, |a, cx| a.aim(cx, &h))
            };
            self.addons = addons;
            if let Some((txt, placeable)) = r {
                gfx.show(hl, false);
                if placeable {
                    let c = sub(add(h.point, scl(h.normal, vsize * 0.55)), origin);
                    gfx::set_box(gfx, gh, c, [right, h.normal, fwd], [vsize; 3]);
                    gfx.show(gh, true);
                } else {
                    gfx.show(gh, false);
                }
                self.aim_txt = txt;
                return;
            }
        }
        match h.kind.as_str() {
            "voxel" => {
                let cid = h.construct.clone().unwrap_or_default();
                let (ctr, f, size) = match self.play.world.constructs.get(&cid) {
                    Some(c) if h.index < c.n() => {
                        let fr = c.voxel_frames();
                        (c.voxel_center(h.index), fr[h.index], c.size)
                    }
                    _ => {
                        gfx.show(hl, false);
                        gfx.show(gh, false);
                        self.aim_txt.clear();
                        return;
                    }
                };
                gfx::set_box(gfx, hl, sub(ctr, origin), f, [size * 1.02; 3]);
                gfx.show(hl, true);
                let (axis, sign) = (h.face / 2, if h.face % 2 == 0 { 1.0 } else { -1.0 });
                let g = add(ctr, scl(f[axis], sign * size));
                gfx::set_box(gfx, gh, sub(g, origin), f, [size * 0.98; 3]);
                gfx.show(gh, true);
                self.aim_txt = text::voxel_info(&mut self.play.world, &cid, h.index);
            }
            "terrain" | "water" => {
                gfx.show(hl, false);
                let g = add(h.point, scl(h.normal, vsize * 0.55));
                gfx::set_box(gfx, gh, sub(g, origin), [right, h.normal, fwd], [vsize; 3]);
                gfx.show(gh, true);
                let w = &self.play.world;
                let creative = w.creative();
                let pl = h.planet.and_then(|i| w.planets.get(i));
                let pname = pl.map(|p| p.name.clone()).unwrap_or_default();
                self.aim_txt = if h.kind == "water" {
                    format!("水面{}", if creative { "" } else { "（左クリックで水をくむ：いくらくんでも減りません）" })
                } else if creative {
                    format!("{pname} の地面（左クリックで掘る）")
                } else {
                    let res = pl.map(|p| w.registry.res_name(&p.resource_at(h.point)) + if p.grass_at(h.point) { "・草" } else { "" }).unwrap_or_default();
                    format!("{pname} の地面：{res}（左クリックで掘る）")
                };
            }
            "tree" => {
                gfx.show(hl, false);
                gfx.show(gh, false);
                let w = &self.play.world;
                let sp = &crate::core::flora::SPECIES[h.extra.i("sp", 0).clamp(0, 15) as usize];
                let got: Vec<String> = sp.3.iter().map(|(r, a)| format!("{} {a:.0}", w.registry.res_name(r))).collect();
                self.aim_txt = format!("{}（左クリックで切る{}）", sp.2, if w.creative() { String::new() } else { format!("：{}", got.join("・")) });
            }
            _ => {
                gfx.show(hl, false);
                gfx.show(gh, false);
                self.aim_txt.clear();
            }
        }
    }

    // ------------------------------------------------------------------ 体

    fn bodies(&mut self, gfx: &mut Gfx) {
        let origin = self.origin;
        let n = self.play.world.players.len();
        let mut seen = HashSet::new();
        let show_me = self.third || self.play.camera_mode || self.cam_override.is_some();
        for k in 0..n {
            let key = if k == 0 { "me".to_string() } else { format!("p{}", self.play.world.players[k].pid) };
            seen.insert(key.clone());
            let defid = self.play.world.players[k].defn.s("id", "").to_string();
            // 見た目を変えた：作り直す
            let stale = match self.bodies.get(&key) {
                Some(Body::Box(_, d)) | Some(Body::Mod(_, d)) => *d != defid,
                None => false,
            };
            if stale {
                match self.bodies.remove(&key) {
                    Some(Body::Box(b, _)) => b.destroy(gfx),
                    Some(Body::Mod(mut b, _)) => b.destroy(gfx),
                    None => {}
                }
            }
            if !self.bodies.contains_key(&key) {
                let mut addons = std::mem::take(&mut self.addons);
                let mb = {
                    let mut cx = cx!(self, gfx);
                    each_addon(&mut addons, &mut self.addon_err, &mut cx, "player_body", true, |a, cx| a.player_body(cx, k))
                };
                self.addons = addons;
                let b = match mb {
                    Some(b) => Body::Mod(b, defid.clone()),
                    None => Body::Box(BoxBody::new(gfx, self.wv.root, &self.play.world.players[k].defn), defid.clone()),
                };
                self.bodies.insert(key.clone(), b);
            }
            let shown = if k == 0 {
                show_me
            } else {
                let q = sub(self.play.world.players[k].pos, origin);
                let sh = dot(q, q) < 500.0f64.powi(2);
                self.label(gfx, &key, k, sh);
                sh
            };
            match self.bodies.get_mut(&key) {
                Some(Body::Box(b, _)) => b.update(gfx, &self.play.world, k, origin, shown),
                Some(Body::Mod(b, _)) => {
                    let mut cx = ClientCx { gfx: &mut *gfx, play: &mut self.play, hud: &mut self.mod_hud, origin, cam_fwd: self.cam_fwd,
                                            cam_up: self.cam_up, screen: (0, 0), reqs: &mut self.reqs };
                    let r = catch_unwind(AssertUnwindSafe(|| b.update(&mut cx, k, shown, 1.0 / 60.0)));
                    if r.is_err() && self.addon_err.insert("body".into()) {
                        log::error!(target: "play", "体の見た目でエラー");
                    }
                }
                None => {}
            }
        }
        let gone: Vec<String> = self.bodies.keys().filter(|k| !seen.contains(*k)).cloned().collect();
        for k in gone {
            match self.bodies.remove(&k) {
                Some(Body::Box(b, _)) => b.destroy(gfx),
                Some(Body::Mod(mut b, _)) => b.destroy(gfx),
                None => {}
            }
        }
        let gone: Vec<String> = self.labels.keys().filter(|k| !seen.contains(*k) || *k == "me").cloned().collect();
        for k in gone {
            if let Some(t) = self.labels.remove(&k) {
                t.remove(gfx);
            }
        }
    }

    /// ほかの人の頭の上の名前（いつもカメラの方を向く）
    fn label(&mut self, gfx: &mut Gfx, key: &str, k: usize, shown: bool) {
        let root = self.wv.root;
        let t = self.labels.entry(key.to_string()).or_insert_with(|| gfx::Text::new(gfx, root, false, Some(BG), 30));
        let p = &self.play.world.players[k];
        let nm = if p.name.is_empty() { "?".to_string() } else { p.name.clone() };
        let (w_, h_) = t.set(gfx, &nm, 0.22, [1.0; 4], 0.0, 0, 0.02);
        t.show(gfx, shown);
        if !shown {
            return;
        }
        let look = self.cam_fwd;
        let cu = unit(self.cam_up);
        let right = unit(cross(look, cu));
        let cu = cross(right, look);
        let c = sub(add(p.pos, scl(p.up, p.height() - p.radius() + 0.35)), self.origin);
        let o = add(sub(c, scl(right, w_ / 2.0)), scl(cu, h_ / 2.0));
        let m = [right[0], right[1], right[2], 0.0, cu[0], cu[1], cu[2], 0.0, -look[0], -look[1], -look[2], 0.0, o[0], o[1], o[2], 1.0];
        gfx.set_mat(t.node, &m);
    }

    // ------------------------------------------------------------------ HUD

    fn hotbar(&mut self, gfx: &mut Gfx) {
        let w = &mut self.play.world;
        let reg = w.registry.clone();
        let (sw, gap, y) = (0.07, 0.008, -0.448);
        if let Some(sb) = w.seat_bar(None) {
            // 座っている間：操縦席の欄（機能ブロックのアイコン・名前・ON/OFF。数字キーで動かす。A-27）
            let states: Vec<Option<String>> = sb.iter().map(|e| if e.is_null() { None } else { w.seat_bar_state(e, None) }).collect();
            let state = format!("seat{:?}{:?}", sb, states);
            if state == self.hud.hb_state {
                return;
            }
            self.hud.hb_state = state;
            let hb = &mut self.hud.hb;
            hb.clear(gfx);
            let n = sb.len();
            for (k, e) in sb.iter().enumerate() {
                let x = (k as f64 - (n as f64 - 1.0) / 2.0) * (sw + gap);
                let on = states[k].as_deref() == Some("ON");
                let col = if on { [0.25, 0.75, 0.4, 0.8] } else { [0.05, 0.1, 0.2, 0.6] };
                hb.panel(gfx, [x - sw / 2.0, y - sw / 2.0, x + sw / 2.0, y + sw / 2.0], col);
                if !e.is_null() {
                    if let Some(tex) = icons::item_texture(gfx, &reg, "device", e.s("def", ""), 64) {
                        hb.image(gfx, tex, [x - sw * 0.36, y - sw * 0.3, x + sw * 0.36, y + sw * 0.42], [1.0; 4]);
                    }
                    let short = panels::short(e.s("label", ""), 6);
                    hb.label(gfx, &short, x, y - sw / 2.0 + 0.004, Txt::new(0.0105).anchor(0.5, 1.0).align(1));
                    if let Some(st) = states[k].as_ref().filter(|s| !s.is_empty()) {
                        let c = if on { [0.6, 1.0, 0.6, 1.0] } else { [0.85, 0.85, 0.85, 0.9] };
                        hb.label(gfx, st, x + sw / 2.0 - 0.004, y + sw / 2.0 - 0.003, Txt::new(0.0115).anchor(1.0, 0.0).color(c));
                    }
                }
                hb.label(gfx, &(k + 1).to_string(), x - sw / 2.0 + 0.005, y + sw / 2.0 - 0.003, Txt::new(0.0138).color([1.0, 1.0, 1.0, 0.8]));
            }
            return;
        }
        let items: Vec<Option<Item>> = w.local_player().hotbar.clone().unwrap_or_default();
        let allowed: Vec<bool> = items.iter().map(|it| it.as_ref().map_or(false, |i| w.item_allowed(i))).collect();
        let col = panels::paint::current(&self.play.cfg);
        let state = format!("{:?}{}{:?}{col}", items, self.sel, allowed);
        if state == self.hud.hb_state {
            return;
        }
        self.hud.hb_state = state;
        let hb = &mut self.hud.hb;
        hb.clear(gfx);
        let slots = panels::inventory::SLOTS;
        // 右端：今の塗る色
        {
            let x = (slots as f64 + 1.0) / 2.0 * (sw + gap) + 0.01;
            let s = sw * 0.32;
            hb.panel(gfx, [x - sw / 2.0, y - sw / 2.0, x + sw / 2.0, y + sw / 2.0], [0.0, 0.0, 0.0, 0.5]);
            let c = paint::hex_color(&col).map_or([0.35, 0.35, 0.38, 1.0], |c| [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]);
            hb.panel(gfx, [x - s, y - s * 0.75, x + s, y + s * 0.85], c);
            let key = panels::key_name(&ctl(&self.play.cfg, "paint_menu", "b"));
            hb.label(gfx, &format!("{key} 塗る色"), x, y - sw / 2.0 + 0.002, Txt::new(0.0105).anchor(0.5, 1.0).align(1));
        }
        for k in 0..slots {
            let x = (k as f64 - (slots as f64 - 1.0) / 2.0) * (sw + gap);
            let selk = k == self.sel;
            let sz = sw * if selk { 1.12 } else { 1.0 };
            let col = if selk { [1.0, 0.82, 0.25, 0.9] } else { [0.0, 0.0, 0.0, 0.5] };
            hb.panel(gfx, [x - sz / 2.0, y - sz / 2.0, x + sz / 2.0, y + sz / 2.0], col);
            if let Some(Some(it)) = items.get(k) {
                let (kind, id) = match it {
                    Item::Material(m) => ("material", m.as_str()),
                    Item::Device(d) => ("device", d.as_str()),
                };
                if let Some(tex) = icons::item_texture(gfx, &reg, kind, id, 64) {
                    let a = if allowed[k] { 1.0 } else { 0.18 };
                    hb.image(gfx, tex, [x - sw * 0.44, y - sw * 0.44, x + sw * 0.44, y + sw * 0.44], [1.0, 1.0, 1.0, a]);
                }
            }
            hb.label(gfx, &(k + 1).to_string(), x - sw / 2.0 + 0.005, y + sw / 2.0 - 0.003, Txt::new(0.0138).color([1.0, 1.0, 1.0, 0.8]));
        }
    }

    fn overlay(&mut self, gfx: &mut Gfx) {
        let cam_ui = self.ui.top_mut::<panels::camera::CameraMode>().map_or(false, |c| c.ui_on());
        let shown = !self.mod_hide_hud && (!self.play.camera_mode || cam_ui) && !self.ui_covers();
        if shown != self.hud.shown {
            self.hud.shown = shown;
            self.hud.ov.show_all(gfx, shown);
            self.hud.hb.show_all(gfx, shown);
        }
        if !shown {
            return;
        }
        let w = &self.play.world;
        let p = w.local_player();
        let pl = w.nearest_planet(p.pos).map(|i| &w.planets[i]);
        let alt = pl.map(|pl| pl.sdf(&[p.pos])[0]).unwrap_or(0.0);
        let pname = pl.map(|p| p.name.clone()).unwrap_or_else(|| "宇宙".into());
        let mut lines = vec![format!("{}  高度 {:.1} m  速度 {:.1} m/s", pname, alt, norm(p.vel))];
        if p.jetpack {
            lines.push("ジェットパック ON".into());
        }
        if let Some(c) = p.seated.as_ref().and_then(|s| w.constructs.get(&s.0)) {
            lines.push(format!("操縦中: {}  速度 {:.1} m/s", c.name, norm(c.velocity())));
            if let Some(f) = w.flight_info(None) {
                lines.extend(f.lines());
            }
        }
        lines.extend(self.net_lines());
        if self.debug_hud && !self.perf.text.is_empty() {
            lines.push(self.perf.text.clone());
        }
        if self.show_help {
            lines.push(HELP.to_string());
            for a in &self.addons {
                let h = a.help_text();
                if !h.is_empty() {
                    lines.push(h.to_string());
                }
            }
        }
        if !self.touch_mode() && !self.grabbed && self.ui.is_empty() {
            lines.push("クリックで操作（マウスで見回す）・Esc でメニュー・I でインベントリ".into());
        }
        let hw = half_width(gfx);
        let ov = &mut self.hud.ov;
        ov.set_text(gfx, self.hud.lines, &lines.join("\n"));
        ov.set_pos(gfx, self.hud.lines, -hw + 0.015, 0.5 - 0.015);
        // 左下：知らせ（8 秒）
        let now = crate::util::clock::wall();
        let n = w.msgs.len();
        let msgs: Vec<&str> = w.msgs.iter().skip(n.saturating_sub(5)).filter(|m| now - m.0 < 8.0).map(|m| m.1.as_str()).collect();
        ov.set_text(gfx, self.hud.msg, &msgs.join("\n"));
        ov.show(gfx, self.hud.msg, !msgs.is_empty());
        ov.set_pos(gfx, self.hud.msg, -hw + 0.015, -0.5 + 0.115);
        // 右上（画面のボタンの下）：狙っている物。画面の真ん中に出すと、狙っている所が見えない（X-79）
        ov.set_text(gfx, self.hud.aim, &self.aim_txt);
        ov.show(gfx, self.hud.aim, !self.aim_txt.is_empty());
        ov.set_pos(gfx, self.hud.aim, hw - 0.015, 0.5 - 0.125);
        // アイテムバーの上：選んでいる物
        let it = if p.seated.is_some() {
            "操縦席のホットバー：数字キーで機能ブロックを動かす・I で入れ替え".to_string()
        } else {
            let item = p.hotbar.as_ref().and_then(|h| h.get(self.sel).cloned()).flatten();
            text::item_text(&w.registry, item.as_ref(), self.sel, self.dir_index)
        };
        ov.set_text(gfx, self.hud.item, &it);
        ov.set_pos(gfx, self.hud.item, 0.0, -0.5 + 0.13);
        // 右：近くの触れる物（見ている物が使えないとき E で使う物）
        let near_txt = if true || self.near_list.is_empty() || self.hit.as_ref().map_or(false, |h| h.kind == "voxel") {
            String::new()
        } else {
            let e = panels::key_name(&ctl(&self.play.cfg, "interact", "e"));
            let mut s = String::new();
            for (k, t) in self.near_list.iter().enumerate() {
                if k > 0 {
                    s.push('\n');
                }
                s += &if k == 0 { format!("[{e}] {}", t.label) } else { format!("　 {}", t.label) };
            }
            s
        };
        ov.set_text(gfx, self.hud.near, &near_txt);
        ov.show(gfx, self.hud.near, !near_txt.is_empty());
        ov.set_pos(gfx, self.hud.near, hw - 0.02, 0.0);
        self.hotbar(gfx);
    }

    /// 画面のボタン（タッチ操作の HUD）を動かして、押された物を行う
    fn update_touch(&mut self, gfx: &mut Gfx, dt: f64) {
        let active = self.ui.is_empty() && !self.play.camera_mode && self.cam_override.is_none() && !self.mod_hide_hud;
        let touch = self.touch_mode();
        let (usable, settings) = match self.hit.clone() {
            Some(h) if touch && active => {
                let set = h.kind == "voxel" && h.construct.as_ref().and_then(|c| self.play.world.constructs.get(c))
                    .and_then(|c| c.devs.get(h.index)).map_or(false, |d| d.is_some());
                (self.usable(gfx, &h), set)
            }
            _ => (false, false),
        };
        self.touch_hud.update(gfx, &self.play.world, &self.play.cfg, dt, active, usable, settings, &self.near_list);
        for r in self.touch_hud.take_reqs() {
            match r {
                TouchReq::Key(k) => self.key(gfx, &k),
                TouchReq::Camera => self.enter_camera(gfx),
                TouchReq::Exit => {
                    self.play.world.interact(None);
                    self.sfx("seat");
                }
                TouchReq::Editor => self.open_editor(gfx),
                TouchReq::Remove => self.click(0),
                TouchReq::Place => self.click(1),
                TouchReq::Paint => self.click(2),
                TouchReq::Target(t, settings) => {
                    if settings || t.kind == "p" {
                        self.hit = Some(t.hit.clone());
                        self.open_editor(gfx);
                    } else {
                        self.do_interact(gfx, &t.hit);
                    }
                }
                TouchReq::World(kind, x, y) => self.touch_action(gfx, kind, x, y),
            }
        }
    }

    /// タッチ：画面の (x, y) を触った。kind = "tap"（使う／置く）・"hold"（長押し：壊す・掘る）
    fn touch_action(&mut self, gfx: &mut Gfx, kind: &str, x: f64, y: f64) {
        if self.play.world.local_player().seated.is_some() || !self.ui.is_empty() {
            return;
        }
        let (o, look, up) = (self.origin, self.cam_fwd, self.cam_up);
        let right = unit(cross(up, look)); // 画面の右（左手系：右 = 上 × 前）
        let cu = cross(look, right);
        let t = (self.vfov.to_radians() / 2.0).tan();
        let d = unit(add(add(look, scl(right, x * 2.0 * t)), scl(cu, y * 2.0 * t)));
        let p = self.play.world.local_player();
        let reach = p.defn.f("reach", 8.0) + norm(sub(o, p.eye()));
        let hit = self.play.world.raycast_aim(o, d, reach);
        if kind == "hold" {
            match hit {
                Some(h) if h.kind == "voxel" => {
                    if self.play.world.remove(Some(&h)) {
                        self.sfx("break");
                    }
                }
                Some(h) if ["terrain", "water", "tree"].contains(&h.kind.as_str()) => {
                    if self.play.world.dig(Some(&h), 0.8) {
                        self.sfx("dig");
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(h) = hit else { return };
        if self.usable(gfx, &h) {
            self.do_interact(gfx, &h);
        } else if matches!(h.kind.as_str(), "voxel" | "terrain" | "water") || h.extra.b("placeable", false) {
            self.place(Some(&h));
        }
    }

    /// 画面全体をふさぐパネル（プログラム・ブロックの編集）が開いているか
    fn ui_covers(&mut self) -> bool {
        self.ui.top_is::<panels::script::ScriptPanel>() || self.ui.top_is::<panels::blocks::BlockEditor>()
    }

    // ------------------------------------------------------------------ 音

    fn update_sound(&mut self, gfx: &mut Gfx, dt: f64) {
        let mut addons = std::mem::take(&mut self.addons);
        let bgm = {
            let mut cx = cx!(self, gfx);
            each_addon(&mut addons, &mut self.addon_err, &mut cx, "bgm", true, |a, cx| a.bgm(cx))
        };
        self.addons = addons;
        sound::set_bgm(bgm);
        if !self.ui.is_empty() && self.play.world.net.is_none() && !self.play.is_client {
            sound::fade_loops();
        } else {
            self.snd_t += dt;
            if self.snd_t >= 0.1 {
                self.snd_t = 0.0;
                let w = &mut self.play.world;
                let eye = w.local_player().eye();
                let near = w.constructs_near(eye, 150.0);
                let p = w.local_player();
                let jet = if p.flying { Some(p.thrust) } else { None };
                let mut ems = vec![];
                for cid in &near {
                    let Some(c) = w.constructs.get(cid) else { continue };
                    if c.n() == 0 {
                        continue;
                    }
                    for (i, d) in c.devs.iter().enumerate() {
                        if let Some(d) = d {
                            ems.push(sound::Emitter { key: (cid.clone(), i), pos: c.voxel_center(i), state: &d.state });
                        }
                    }
                }
                let mut fx: Vec<(String, f64)> = vec![];
                let (loops, lit) = sound::sound_sources(eye, ems, jet, &self.lit, &mut |n, v| fx.push((n.to_string(), v)));
                self.lit = lit;
                for (n, v) in fx {
                    sound::sfx(&n, v);
                }
                for (n, v) in loops {
                    sound::loop_sound(n, v);
                }
            }
        }
        sound::update(dt);
    }

    // ------------------------------------------------------------------ 頼みごと

    fn handle_reqs(&mut self, gfx: &mut Gfx) {
        for r in panels::take_reqs() {
            match r {
                PanelReq::Client(c) => self.reqs.push(c),
                PanelReq::SetSel(k) => self.sel = k.min(8),
                PanelReq::MapOpen(id) => {
                    let mut addons = std::mem::take(&mut self.addons);
                    {
                        let mut cx = cx!(self, gfx);
                        for a in addons.iter_mut() {
                            if a.map_can_open(&cx, &id) {
                                a.map_open(&mut cx, &id);
                                break;
                            }
                        }
                    }
                    self.addons = addons;
                }
                PanelReq::ExitCamera => self.exit_camera(gfx),
                PanelReq::BlockOutline(_) => {}
                PanelReq::Photo(path) => {
                    let mut addons = std::mem::take(&mut self.addons);
                    {
                        let mut cx = cx!(self, gfx);
                        each_addon::<()>(&mut addons, &mut self.addon_err, &mut cx, "on_photo", false, |a, cx| {
                            a.on_photo(cx, &path);
                            None
                        });
                    }
                    self.addons = addons;
                }
                PanelReq::ActuatorRun(cid, i) if self.client.is_some() => {
                    if let Some(c) = self.client.as_mut() {
                        c.actuator_run(&self.play.world, &cid, i);
                    }
                }
                PanelReq::ActuatorRun(cid, i) => {
                    let r = crate::core::actuator::act_execute_preset(&mut self.play.world, &cid, i);
                    if !r.is_empty() {
                        self.play.world.message(&r);
                    }
                }
                PanelReq::Key(k) => self.key(gfx, &k),
                PanelReq::Hold(k, on) => {
                    if on {
                        self.held.insert(k);
                    } else {
                        self.held.remove(&k);
                    }
                }
                PanelReq::OpenEditor => self.open_editor(gfx),
                PanelReq::Interact => {
                    self.play.world.interact(None);
                    self.sfx("seat");
                }
                PanelReq::EnterCamera => self.enter_camera(gfx),
                PanelReq::Remove => self.click(0),
                PanelReq::Place => self.click(1),
                PanelReq::Host => self.start_hosting(),
                PanelReq::Export => self.export_obj(),
            }
        }
        for r in std::mem::take(&mut self.reqs) {
            match r {
                ClientReq::Open(s) => self.open(gfx, s),
                ClientReq::CloseTop => self.ui.close_top(gfx, &mut self.play),
                ClientReq::Sfx(n) => self.sfx(&n),
                ClientReq::OpenMap(sel) => self.open_map(gfx, sel),
                ClientReq::CameraOverride(c) => self.cam_override = c,
                ClientReq::HideHud(h) => self.mod_hide_hud = h,
                ClientReq::ExitCamera => {
                    if self.play.camera_mode {
                        self.ui.close_top(gfx, &mut self.play);
                        self.exit_camera(gfx);
                    }
                }
            }
        }
    }

    fn auto_input(&mut self, gfx: &mut Gfx, k: &str) {
        if let Some(r) = k.strip_prefix("turn:") {
            let v: Vec<f64> = r.split(':').filter_map(|x| x.parse().ok()).collect();
            if v.len() == 2 {
                self.turn(v[0], v[1], 0.0025);
            }
        } else if let Some(r) = k.strip_prefix("look:") {
            // 見る向き（世界の x:y:z）と上下（度）をそのまま決める
            let v: Vec<f64> = r.split(':').filter_map(|x| x.parse().ok()).collect();
            if v.len() == 4 {
                self.yaw_fwd = Some([v[0], v[1], v[2]]);
                self.pitch = v[3].to_radians();
            }
        } else if let Some(h) = k.strip_prefix("hold:") {
            self.held.insert(h.to_string());
        } else if let Some(h) = k.strip_prefix("release:") {
            self.held.remove(h);
        } else if k == "host" {
            self.start_hosting();
        } else if let Some(r) = k.strip_prefix("ui:") {
            // UI の (x, y) を押して放す
            let v: Vec<f64> = r.split(':').filter_map(|x| x.parse().ok()).collect();
            if v.len() == 2 {
                self.ui.set_mouse(v[0], v[1]);
                for a in [1.0, 0.0] {
                    let ev = crate::view::Event { kind: "button".into(), a, b: 0.0, n: 0 };
                    self.ui.event(gfx, &mut self.play, &ev);
                }
            }
        } else if let Some(r) = k.strip_prefix("tap:") {
            // 画面のボタン（タッチの HUD）を UI の (x, y) で指 1 本で触って離す
            let v: Vec<f64> = r.split(':').filter_map(|x| x.parse().ok()).collect();
            if v.len() == 2 {
                self.touch_hud.down(gfx, &self.play.cfg, 0, v[0], v[1]);
                self.touch_hud.up(gfx, &self.play.cfg, 0, v[0], v[1]);
            }
        } else if let Some(what) = k.strip_prefix("open:") {
            // 最初のコンピューターでパネルを開く（blocks / script）・マップ・カメラモード
            let first = self.play.world.constructs.iter().find_map(|(cid, c)| {
                c.devs.iter().position(|d| d.as_ref().map_or(false, |d| c.reg.device_type(&d.def) == Some("computer"))).map(|i| (cid.clone(), i))
            });
            let p = match (what, first) {
                ("blocks", Some((cid, i))) => panels::block_editor(&mut self.play, &cid, i),
                ("script", Some((cid, i))) => panels::script_panel(&mut self.play, &cid, i),
                _ => None,
            };
            match p {
                Some(p) => self.open(gfx, p),
                None => log::warn!(target: "play", "自動の入力: {what} を開けません"),
            }
        } else if let Some(b) = k.strip_prefix("click").and_then(|b| b.parse().ok()) {
            self.click(b);
        } else if !self.ui.is_empty() {
            let ev = crate::view::Event { kind: format!("key:{k}"), a: 1.0, b: 0.0, n: 0 };
            self.ui.event(gfx, &mut self.play, &ev);
        } else {
            self.key(gfx, k);
        }
    }

    fn exit_camera(&mut self, gfx: &mut Gfx) {
        if !self.play.camera_mode {
            return;
        }
        self.play.camera_mode = false;
        let mut addons = std::mem::take(&mut self.addons);
        {
            let mut cx = cx!(self, gfx);
            each_addon::<()>(&mut addons, &mut self.addon_err, &mut cx, "on_camera", false, |a, cx| {
                a.on_camera(cx, false);
                None
            });
        }
        self.addons = addons;
    }

    /// パネルを全部閉じた
    fn screen_closed(&mut self, gfx: &mut Gfx) {
        self.held.clear();
        if self.editing.take().is_some() {
            if let Some(c) = self.client.as_mut() {
                c.set_editing(None);
            }
        }
        self.mod_hud.show_all(gfx, true);
        if self.play.camera_mode && !self.ui.top_is::<panels::camera::CameraMode>() {
            self.exit_camera(gfx);
        }
        self.set_grab(gfx, true);
    }
}

impl GameScene for PlayScene {
    fn frame(&mut self, app: &mut AppCtx, dt: f64) -> SceneResult {
        let gfx = &mut app.gfx;
        if !self.input(gfx) {
            return SceneResult::Leave(self.leave.take().unwrap_or_else(|| LeaveAction::parse("quit", true, "")));
        }
        self.frame_no += 1;
        while self.autokeys.first().map_or(false, |k| k.0 <= self.frame_no) {
            let (_, k) = self.autokeys.remove(0);
            log::info!(target: "play", "自動の入力: {k}");
            self.auto_input(gfx, &k);
        }
        // 設定の画面などで変えた設定をアプリにも
        if app.cfg != self.play.cfg {
            app.cfg = self.play.cfg.clone();
        }
        // 章を移ったときなど、ワールド側が向きを決めた
        let lf = self.play.world.local_player().look_fwd;
        if self.look_set.map_or(false, |l| norm(sub(l, lf)) > 1e-9) && norm(lf) > 1e-6 {
            self.yaw_fwd = Some(lf);
            self.pitch = 0.0;
        }
        let (fwd, right, up, look) = self.look_vectors();
        self.look_set = Some(fwd);
        {
            let pitch = self.pitch;
            let p = self.play.world.local_player_mut();
            p.look_fwd = fwd;
            p.pitch = pitch;
        }
        // 画面をなぞった量（タッチ）
        let [tdx, tdy] = self.touch_hud.take_look();
        if tdx != 0.0 || tdy != 0.0 {
            let sens = (self.play.cfg.get("controls").map_or(60.0, |c| c.f("mouse_sensitivity", 60.0)) * 1.6).to_radians();
            self.turn(tdx, -tdy, sens);
        }
        let (fwd, right, up, look) = if tdx != 0.0 || tdy != 0.0 { self.look_vectors() } else { (fwd, right, up, look) };
        let cfg = &self.play.cfg;
        let vk = &self.touch_hud.vkeys;
        let hk = |a: &str, d: &str| -> f64 {
            let k = ctl(cfg, a, d);
            if self.held.contains(&k) || vk.contains(&k) { 1.0 } else { 0.0 }
        };
        let stick = self.touch_hud.stick;
        let busy = !self.ui.is_empty() || self.play.camera_mode || self.cam_override.is_some();
        let seated = self.play.world.local_player().seated.is_some();
        let mut mv = [0.0; 3];
        if !seated && !busy {
            let a = hk("forward", "w") - hk("back", "s") + stick[1];
            let b = hk("right", "d") - hk("left", "a") + stick[0];
            mv = add(scl(fwd, a), scl(right, b));
            if norm(mv) > 1.0 {
                mv = unit(mv);
            }
        }
        let jump = hk("jump", "space") != 0.0 && !seated && !busy;
        let thrust = if !busy { add(scl(mv, 0.6), scl(up, hk("jump", "space") - hk("down", "left control"))) } else { [0.0; 3] };
        self.play.world.input_keys = if seated && !busy {
            self.held.iter().chain(vk.iter()).filter(|k| SEAT_KEYS.contains(&k.as_str())).cloned().collect()
        } else {
            HashSet::new()
        };
        // 物理（参加者は通信の口がする）
        let rate = cfg.get("physics").map_or(60.0, |p| p.f("tick_rate", 60.0)).max(1.0);
        let tick = 1.0 / rate;
        let t0 = Instant::now();
        let mut acc = self.acc + dt;
        let steady = crate::util::clock::is_virtual(); // 録画：重くても、決まった回数だけ進める
        if !steady && self.phys_rest.map_or(false, |r| t0 < r) {
            acc = 0.0;
        }
        if let Some(c) = self.client.as_mut() {
            c.tick(&mut self.play, dt);
            if let Some(why) = c.closed().map(|s| s.to_string()) {
                return SceneResult::Leave(LeaveAction::parse("menu", false, &format!("マルチプレイから抜けました：{why}")));
            }
        }
        if self.play.leave.is_some() {
            // "行き先[!nosave][|知らせ]"
            let l = self.play.leave.take().unwrap_or_default();
            let (head, status) = l.split_once('|').unwrap_or((l.as_str(), ""));
            let (to, save) = match head.strip_suffix("!nosave") {
                Some(t) => (t, false),
                None => (head, !self.play.is_client),
            };
            return SceneResult::Leave(LeaveAction::parse(to, save, status));
        }
        if self.play.hold && self.play.world.net.is_none() {
            acc = 0.0; // ムービーの間は世界を止める
        }
        let mut n = 0;
        while acc >= tick && n < 3 {
            if !steady && n > 0 && t0.elapsed().as_secs_f64() > PHYS_BUDGET {
                break;
            }
            match self.client.as_mut() {
                Some(c) => c.step_player(&mut self.play.world, tick, mv, jump && n == 0, thrust), // 自分の体だけ動かす
                None => self.play.world.step(tick, mv, jump && n == 0, thrust),
            }
            acc -= tick;
            n += 1;
        }
        if acc >= tick {
            acc = 0.0; // 追いつけなかった分は捨てる（時間が遅くなる）
        }
        if n > 0 {
            let cost = t0.elapsed().as_secs_f64();
            self.phys_rest = (cost > PHYS_BUDGET).then(|| Instant::now() + std::time::Duration::from_secs_f64((cost - PHYS_BUDGET) * PHYS_REST));
        }
        self.acc = acc;
        if let Some(h) = self.host.as_mut() {
            h.tick(&mut self.play.world, dt); // 参加者へ送る・参加者の操作を行う
        }
        let t1 = Instant::now();
        // カメラ
        let (origin, cl, cu) = self.camera(gfx, look, up);
        self.origin = origin;
        self.cam_fwd = cl;
        self.cam_up = cu;
        if !self.ui_covers() {
            self.wv.update(gfx, &mut self.play.world, &self.play.cfg, origin);
            self.bodies(gfx);
        }
        let g = self.play.cfg.get("graphics").cloned().unwrap_or(Val::Null);
        let cam_fov = self.ui.top_mut::<panels::camera::CameraMode>().map(|c| c.fov());
        let fov = self.cam_override.map(|c| c.3).or(cam_fov).unwrap_or_else(|| g.f("fov", 80.0));
        let (ww, hh) = gfx.size();
        let (ww, hh) = (ww as f64, hh as f64);
        let hfov = fov.to_radians(); // 横の視野角
        let vfov = (2.0 * ((hfov / 2.0).tan() * hh / ww.max(1.0)).atan()).to_degrees();
        gfx.camera([0.0; 3], cl, cu, vfov, 0.05);
        self.vfov = vfov;
        let far = g.f("view_distance", 3000.0);
        let mut addons = std::mem::take(&mut self.addons);
        self.play.ui_open = !self.ui.is_empty();
        {
            let mut cx = cx!(self, gfx);
            cx.screen = (ww as u32, hh as u32);
            each_addon::<()>(&mut addons, &mut self.addon_err, &mut cx, "update", false, |a, cx| {
                a.update(cx, dt, far);
                None
            });
        }
        self.addons = addons;
        let cam_frame = self.ui.top_mut::<panels::camera::CameraMode>().map_or(false, |c| c.frame_on());
        if (self.play.camera_mode && !cam_frame) || self.cam_override.is_some() {
            self.hit = None;
            gfx.show(self.hud.highlight, false);
            gfx.show(self.hud.ghost, false);
            self.aim_txt.clear();
        } else {
            self.aim(gfx, look);
        }
        // ホイールを押したままなぞる：狙うブロックが変わるたびに塗る
        if self.painting.is_some() && self.ui.is_empty() {
            let now = self.aimed_block();
            if now.is_some() && self.painting != Some(now.clone()) {
                self.painting = Some(now);
                self.paint_block();
            }
        }
        self.near_list = if self.ui.is_empty() { self.nearby_targets(gfx) } else { vec![] };
        self.overlay(gfx);
        self.update_touch(gfx, dt);
        self.update_sound(gfx, dt);
        self.ui.update(gfx, &mut self.play, dt);
        self.handle_reqs(gfx);
        let open = !self.ui.is_empty();
        if self.ui_was_open && !open {
            self.screen_closed(gfx);
        }
        self.ui_was_open = open;
        gfx.render();
        // 処理の重さ
        let t2 = Instant::now();
        let pf = &mut self.perf;
        let start = *pf.t.get_or_insert(t2);
        pf.frames += 1;
        pf.ticks += n;
        pf.phys += (t1 - t0).as_secs_f64();
        pf.rend += (t2 - t1).as_secs_f64();
        let el = (t2 - start).as_secs_f64();
        if el >= 1.0 {
            let fr = pf.frames as f64;
            pf.text = format!("fps {:.0}  物理 {:.1} ms/回  描画 {:.1} ms", fr / el, pf.phys / pf.ticks.max(1) as f64 * 1000.0, pf.rend / fr * 1000.0);
            if pf.log_t.map_or(true, |t| (t2 - t).as_secs_f64() >= 10.0) {
                pf.log_t = Some(t2);
                log::info!(target: "perf", "{}", pf.text);
            }
            pf.t = Some(t2);
            pf.frames = 0;
            pf.ticks = 0;
            pf.phys = 0.0;
            pf.rend = 0.0;
        }
        SceneResult::Continue
    }

    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn close(&mut self, app: &mut AppCtx, save: bool) {
        let gfx = &mut app.gfx;
        sound::set_bgm(None);
        sound::set_override(None);
        sound::stop_loops();
        if save && !self.play.is_client {
            self.play.world.save();
        }
        crate::util::bg::wait(); // 裏で書いている途中のオートセーブを書き終えてから閉じる
        if let Some(c) = self.client.take() {
            c.close(&mut self.play.world);
        }
        if let Some(h) = self.host.take() {
            h.close(&mut self.play.world);
        }
        for a in self.addons.iter_mut() {
            let _ = catch_unwind(AssertUnwindSafe(|| a.destroy(gfx, &mut self.mod_hud)));
        }
        self.addons.clear();
        for (_, b) in self.bodies.drain() {
            match b {
                Body::Box(b, _) => b.destroy(gfx),
                Body::Mod(mut b, _) => b.destroy(gfx),
            }
        }
        for (_, t) in self.labels.drain() {
            t.remove(gfx);
        }
        self.ui.close_all(gfx, &mut self.play);
        self.hud.destroy(gfx);
        self.mod_hud.destroy(gfx);
        self.touch_hud.destroy(gfx);
        self.wv.destroy(gfx);
        gfx.grab(false);
        app.cfg = self.play.cfg.clone();
    }
}

// ---------------------------------------------------------------------- サバイバル

/// サバイバルの画面：左上に目標（上から順に）
struct SurvivalClient {
    bg: OvId,
    text: OvId,
    title: OvId,
    t: f64,
}

impl SurvivalClient {
    fn new(gfx: &mut Gfx, hud: &mut Overlay) -> SurvivalClient {
        let bg = hud.panel(gfx, [0.0, -0.1, 0.6, 0.0], [0.02, 0.05, 0.1, 0.62]);
        let title = hud.label(gfx, "サバイバルの目標", 0.012, -0.012, Txt::new(0.022).color([0.6, 1.0, 0.6, 1.0]));
        let text = hud.label(gfx, "", 0.012, -0.043, Txt::new(0.02));
        SurvivalClient { bg, text, title, t: -1.0 }
    }
}

impl ClientAddon for SurvivalClient {
    crate::client_any!();
    fn name(&self) -> &str {
        "survival"
    }
    fn update(&mut self, cx: &mut ClientCx<'_>, _dt: f64, _far: f64) {
        let hw = half_width(cx.gfx);
        let (x, y) = (-hw + 0.012, 0.5 - 0.1);
        for id in [self.bg, self.text, self.title] {
            cx.hud.set_pos(cx.gfx, id, x, y);
        }
        let now = cx.play.world.time;
        if now - self.t < 0.5 && self.t >= 0.0 {
            return;
        }
        self.t = now;
        let goals = {
            let w = &mut cx.play.world;
            let Some(r) = w.addons.iter().find(|a| a.borrow().name() == "survival").cloned() else { return };
            let b = r.borrow();
            match b.as_any().downcast_ref::<crate::core::survival::SurvivalRules>() {
                Some(s) => s.goals_state(w),
                None => return,
            }
        };
        let todo: Vec<&str> = goals.iter().filter(|g| !g.2).map(|g| g.1).collect();
        let done = goals.len() - todo.len();
        let mut lines: Vec<String> = if todo.is_empty() {
            vec!["全部達成！ ここからは自由に作ろう".into()]
        } else {
            todo.iter().take(2).map(|t| format!("□ {t}")).collect() // 次の2つだけ（画面をふさがない）
        };
        lines.push(format!("（{}/{} 達成）", done, goals.len()));
        cx.hud.set_text(cx.gfx, self.text, &lines.join("\n"));
        let h = 0.06 + lines.len() as f64 * 0.024;
        cx.hud.set_rect(cx.gfx, self.bg, [0.0, -h, 0.6, 0.0]);
    }
    fn destroy(&mut self, gfx: &mut Gfx, hud: &mut Overlay) {
        for id in [self.bg, self.text, self.title] {
            hud.remove(gfx, id);
        }
    }
}

/// マルチプレイの参加の準備が済んだ物から遊ぶ画面を開く（アプリの set_joined_opener に渡す）
pub fn open_joined(app: &mut AppCtx, r: Box<dyn std::any::Any>) -> Result<Box<dyn GameScene>, String> {
    let res = r.downcast::<JoinResult>().map_err(|_| "参加の準備の中身がちがいます".to_string())?;
    let mut w = crate::net::client::load_joined_world(&res, app.cfg.clone(), None, true).map_err(|e| e.errors.join("\n"))?;
    let session = ClientSession::new(*res, &mut w);
    Ok(Box::new(PlayScene::new_client(app, w, session)))
}

/// ワールドを開く（アプリの set_world_opener に渡す）
pub fn open_world(app: &mut AppCtx, name: &str) -> Result<Box<dyn GameScene>, crate::client::app::LoadError> {
    use crate::client::app::LoadError;
    crate::core::newworld::prepare_world(name, false).map_err(LoadError::Other)?;
    let w = World::load(name, app.cfg.clone()).map_err(|e| {
        if e.errors.len() == 1 && !e.errors[0].starts_with("MOD") {
            LoadError::Other(e.errors[0].clone())
        } else {
            LoadError::ModErrors(e.errors)
        }
    })?;
    Ok(Box::new(PlayScene::new(app, w, false)))
}
