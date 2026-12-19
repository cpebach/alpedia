//! カメラモード（C。自撮り・建造物の撮影用。前の camera_mode）。「写真を保存」で、パネルを隠した画面を photos/ に PNG で保存する。
//!
//! - 自分の体を三人称で映し、カメラは自分のまわりを回る（ドラッグ）、ホイールで距離、
//!   WASD で注目する所を動かす、Space・Ctrl で上下
//! - パネル：画面の表示（HUD）・ブロックの枠の表示、モーション、体の向き、距離、高さ、視野角、傾き、
//!   パネルを隠す（画面を 1 回クリックか H で戻る）、元に戻す、終わる
//! - 遊びは止めない（ほかの人・機械は動き続ける）。自分は動かない
//!
//! 開いている間もマウスは放したまま。遊ぶ画面は毎フレーム [`CameraMode::camera`]・[`CameraMode::fov`]・
//! [`CameraMode::ui_on`] を聞いて、カメラと HUD を決める。

use std::collections::HashSet;
use std::f64::consts::PI;

use crate::client::addon::PlayCtx;
use crate::client::ui::{color, Act, Builder, Cx, Screen, TextId};
use crate::util::v3::{add, cross, dot, norm, scl, sub, V3};
use crate::util::ValExt;

use super::w::{rgb, rgba, ub, ut};
use super::{push, PanelReq};

fn unit(a: V3, eps: f64) -> V3 {
    scl(a, 1.0 / norm(a).max(eps))
}

/// 軸 axis のまわりに ang 回す
fn rot(axis: V3, ang: f64, v: V3) -> V3 {
    // ロドリゲスの回転
    let k = unit(axis, 1e-12);
    let (s, c) = (ang.sin(), ang.cos());
    add(add(scl(v, c), scl(cross(k, v), s)), scl(k, dot(k, v) * (1.0 - c)))
}

fn pymod(a: f64, b: f64) -> f64 {
    a.rem_euclid(b)
}

fn on(f: impl Fn(&mut CameraMode, &mut Cx<'_, PlayCtx>) + 'static) -> Act {
    Act::on(f)
}

/// 行の値の欄
#[derive(Default)]
struct Rows {
    ui: Option<TextId>,
    frame: Option<TextId>,
    emote: Option<TextId>,
    body: Option<TextId>,
    dist: Option<TextId>,
    height: Option<TextId>,
    fov: Option<TextId>,
    roll: Option<TextId>,
}

pub struct CameraMode {
    /// 0 = 自分の後ろから。π = 正面から（自撮り）
    yaw: f64,
    pitch: f64,
    dist: f64,
    /// 注目点の高さ（身長に対する割合）
    height: f64,
    pan: V3,
    roll: f64,
    fov0: f64,
    fov: f64,
    /// ゲームの画面の表示（HUD・アイテムバーなど）
    ui_on: bool,
    /// ブロックを置く枠・視線の先の枠
    frame_on: bool,
    panel_on: bool,
    /// 体の向き（モードに入ったときの視線の向き）と、そこから回した角度
    base_fwd: V3,
    body_yaw: f64,
    /// (表示名)。0 番は「（自動）」
    emotes: Vec<String>,
    emote_i: usize,
    hint_t: f64,
    /// 写真：パネルを隠してから撮るまで・撮ってから戻すまでの残り時間
    shoot: Option<(f64, bool, bool)>,
    held: HashSet<String>,
    drag: Option<(f64, f64, f64, f64)>, // (x, y, 動いた量, 押してからの時間)
    cam: Option<(V3, V3, V3)>,
    rows: Rows,
    /// 作り直したので値の欄を入れる
    fresh: bool,
}

impl CameraMode {
    pub fn new(play: &mut PlayCtx, emotes: Vec<(String, String)>) -> Self {
        let fov0 = play.cfg.get("graphics").map(|g| g.f("fov", 80.0)).unwrap_or(80.0);
        let p = play.world.local_player_mut();
        p.emote.clear();
        let base_fwd = p.look_fwd;
        let mut names = vec!["（自動）".to_string()];
        names.extend(emotes.into_iter().map(|(_, l)| l));
        log::info!(target: "camera", "カメラモード開始");
        let s = CameraMode {
            yaw: PI, pitch: 0.12, dist: 3.2, height: 0.62, pan: [0.0; 3], roll: 0.0, fov0, fov: fov0, ui_on: false, frame_on: false, panel_on: true,
            base_fwd, body_yaw: 0.0, emotes: names, emote_i: 0, hint_t: 0.0, shoot: None, held: HashSet::new(), drag: None, cam: None,
            rows: Rows::default(), fresh: false,
        };
        s.apply_face(play);
        s
    }

    /// カメラの位置・視線・上（ワールド）
    pub fn camera(&mut self) -> Option<(V3, V3, V3)> {
        self.cam
    }
    /// 視野角（横、度）
    pub fn fov(&self) -> f64 {
        self.fov
    }
    /// ゲームの画面の表示（HUD）を出すか
    pub fn ui_on(&self) -> bool {
        self.ui_on
    }
    /// ブロックの枠を出すか
    pub fn frame_on(&self) -> bool {
        self.frame_on
    }

    fn upn(play: &PlayCtx) -> V3 {
        unit(play.world.local_player().up, 1e-12)
    }
    /// 体の向き（base_fwd を上に垂直にして、yaw だけ回した物）
    fn fwd_yaw(&self, up: V3, yaw: f64) -> V3 {
        let b = self.base_fwd;
        let f = unit(sub(b, scl(up, dot(b, up))), 1e-9);
        rot(up, -yaw, f)
    }

    fn apply_face(&self, play: &mut PlayCtx) {
        let up = Self::upn(play);
        let f = self.fwd_yaw(up, self.body_yaw);
        play.world.local_player_mut().face_dir = Some(f);
    }

    fn compute_camera(&self, play: &PlayCtx) -> (V3, V3, V3) {
        let p = play.world.local_player();
        let up = unit(p.up, 1e-12);
        let f = self.fwd_yaw(up, self.yaw);
        let k = p.height() * self.height - p.radius();
        let focus = add(add(p.pos, scl(up, k)), self.pan);
        let d = scl(add(scl(f, -self.pitch.cos()), scl(up, self.pitch.sin())), self.dist);
        let pos = add(focus, d);
        let look = unit(sub(focus, pos), 1e-12);
        let cu = unit(sub(up, scl(look, dot(up, look))), 1e-9);
        (pos, look, rot(look, self.roll, cu))
    }

    fn refresh(&self, cx: &mut Cx<'_, PlayCtx>) {
        let r = &self.rows;
        let set = |cx: &mut Cx<'_, PlayCtx>, id: Option<TextId>, t: String| {
            if let Some(id) = id {
                cx.set_text(id, &t);
            }
        };
        set(cx, r.ui, (if self.ui_on { "表示" } else { "隠す" }).into());
        set(cx, r.frame, (if self.frame_on { "表示" } else { "隠す" }).into());
        set(cx, r.emote, self.emotes.get(self.emote_i).map(|e| e.chars().take(9).collect()).unwrap_or_default());
        set(cx, r.body, format!("{:.0}°", pymod(self.body_yaw.to_degrees(), 360.0)));
        set(cx, r.dist, format!("{:.1} m", self.dist));
        set(cx, r.height, format!("{:.0}%", self.height * 100.0));
        set(cx, r.fov, format!("{:.0}°", self.fov));
        set(cx, r.roll, format!("{:+.0}°", self.roll.to_degrees()));
    }

    // --- 操作 ---
    fn step_emote(&mut self, cx: &mut Cx<'_, PlayCtx>, d: i64) {
        let n = self.emotes.len() as i64;
        self.emote_i = (self.emote_i as i64 + d).rem_euclid(n.max(1)) as usize;
        let name = if self.emote_i == 0 { String::new() } else { self.emotes[self.emote_i].clone() };
        let p = cx.app.world.local_player_mut();
        p.emote = name;
        p.emote_t0 = crate::mods::skinmodel::mono();
        self.refresh(cx);
    }
    fn turn_body(&mut self, cx: &mut Cx<'_, PlayCtx>, d: f64) {
        self.body_yaw = pymod(self.body_yaw + d * 30f64.to_radians(), 2.0 * PI);
        self.apply_face(cx.app);
        self.refresh(cx);
    }
    fn zoom(&mut self, k: f64) {
        self.dist = (self.dist * k).clamp(0.6, 60.0);
    }
    fn reset(&mut self) {
        self.yaw = PI;
        self.pitch = 0.12;
        self.dist = 3.2;
        self.height = 0.62;
        self.pan = [0.0; 3];
        self.roll = 0.0;
        self.fov = self.fov0;
    }
    fn hide_panel(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        self.panel_on = false;
        self.hint_t = 2.5;
        cx.rebuild();
    }
    fn show_panel(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        self.panel_on = true;
        self.hint_t = 0.0;
        cx.rebuild();
    }
    /// パネルを隠して少し描いてから、画面を photos/<ワールド>_<日時>.png に保存する
    fn take_photo(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if self.shoot.is_some() {
            return;
        }
        self.shoot = Some((0.12, self.panel_on, false));
        self.panel_on = false;
        self.hint_t = 0.0;
        cx.rebuild();
    }
    fn shoot_now(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let d = crate::util::paths::photos();
        if let Err(e) = std::fs::create_dir_all(&d) {
            log::warn!(target: "camera", "写真を保存できません: {e}");
            return;
        }
        let ts = crate::util::log::stamp().replace('-', "_");
        let name = format!("{}_{ts}.png", cx.app.world.name);
        let path = d.join(&name);
        cx.gfx.screenshot(&path.to_string_lossy()); // この後に描く 1 コマを保存する
        cx.app.world.message(&format!("写真を保存しました：photos/{name}"));
        push(PanelReq::Photo(path.to_string_lossy().to_string()));
    }

    fn exit(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        push(PanelReq::ExitCamera);
        cx.close();
    }

    fn row(b: &mut Builder<'_>, x0: f64, y: &mut f64, label: &str, left: Act, right: Option<Act>) -> TextId {
        ut(b, label, x0 - 0.17, *y, 0.7, (-0.5, 0.0), color::WHITE);
        let t = ut(b, "", x0 + 0.07, *y, 0.7, (0.0, 0.0), color::WHITE);
        let blue = rgb(0.22, 0.32, 0.45);
        match right {
            None => {
                ub(b, "切替", x0 + 0.14, *y, 0.07, 0.04, blue, 0.6, left);
            }
            Some(r) => {
                ub(b, "◀", x0, *y, 0.035, 0.035, blue, 0.6, left);
                ub(b, "▶", x0 + 0.14, *y, 0.035, 0.035, blue, 0.6, r);
            }
        }
        *y -= 0.058;
        t
    }
}

impl Screen<PlayCtx> for CameraMode {
    fn build(&mut self, b: &mut Builder<'_>, _play: &mut PlayCtx) {
        self.rows = Rows::default();
        self.fresh = true;
        if !self.panel_on {
            if self.hint_t > 0.0 {
                ut(b, "画面をクリックするとパネルが出ます", 0.0, -0.45, 0.7, (0.0, 0.0), rgba(1.0, 1.0, 1.0, 0.85));
            }
            return;
        }
        let x0 = b.half_width() - 0.2;
        b.panel(x0, 0.0, 0.37, 0.9, rgba(0.05, 0.06, 0.09, 0.72));
        ut(b, "カメラモード", x0, 0.42, 1.1, (0.0, 0.0), color::WHITE);
        let mut y = 0.35;
        self.rows.ui = Some(Self::row(b, x0, &mut y, "画面の表示", on(|s, cx| {
            s.ui_on = !s.ui_on;
            s.refresh(cx);
        }), None));
        self.rows.frame = Some(Self::row(b, x0, &mut y, "ブロックの枠", on(|s, cx| {
            s.frame_on = !s.frame_on;
            push(PanelReq::BlockOutline(s.frame_on));
            s.refresh(cx);
        }), None));
        self.rows.emote = Some(Self::row(b, x0, &mut y, "モーション", on(|s, cx| s.step_emote(cx, -1)), Some(on(|s, cx| s.step_emote(cx, 1)))));
        self.rows.body = Some(Self::row(b, x0, &mut y, "体の向き", on(|s, cx| s.turn_body(cx, -1.0)), Some(on(|s, cx| s.turn_body(cx, 1.0)))));
        self.rows.dist = Some(Self::row(b, x0, &mut y, "距離", on(|s, cx| {
            s.zoom(1.0 / 0.85);
            s.refresh(cx);
        }), Some(on(|s, cx| {
            s.zoom(0.85);
            s.refresh(cx);
        }))));
        self.rows.height = Some(Self::row(b, x0, &mut y, "高さ", on(|s, cx| {
            s.height = (s.height - 0.1).clamp(-0.2, 1.6);
            s.refresh(cx);
        }), Some(on(|s, cx| {
            s.height = (s.height + 0.1).clamp(-0.2, 1.6);
            s.refresh(cx);
        }))));
        self.rows.fov = Some(Self::row(b, x0, &mut y, "視野角", on(|s, cx| {
            s.fov = (s.fov - 5.0).clamp(15.0, 120.0);
            s.refresh(cx);
        }), Some(on(|s, cx| {
            s.fov = (s.fov + 5.0).clamp(15.0, 120.0);
            s.refresh(cx);
        }))));
        let lim = 45f64.to_radians();
        self.rows.roll = Some(Self::row(b, x0, &mut y, "傾き", on(move |s, cx| {
            s.roll = (s.roll - 5f64.to_radians()).clamp(-lim, lim);
            s.refresh(cx);
        }), Some(on(move |s, cx| {
            s.roll = (s.roll + 5f64.to_radians()).clamp(-lim, lim);
            s.refresh(cx);
        }))));
        let btns: [(&str, Act, [f32; 4]); 4] = [
            ("写真を保存", on(|s, cx| s.take_photo(cx)), rgb(0.25, 0.5, 0.35)),
            ("パネルを隠す", on(|s, cx| s.hide_panel(cx)), rgb(0.25, 0.35, 0.45)),
            ("カメラを元に戻す", on(|s, cx| {
                s.reset();
                s.refresh(cx);
            }), rgb(0.3, 0.3, 0.33)),
            ("カメラモードを終わる", on(|s, cx| s.exit(cx)), rgb(0.5, 0.25, 0.2)),
        ];
        for (t, a, c) in btns {
            ub(b, t, x0, y - 0.01, 0.3, 0.048, c, 0.7, a);
            y -= 0.06;
        }
        ut(b, "ドラッグ：カメラが回る\nホイール：距離\nWASD：注目する所を動かす\nSpace / Ctrl：上下　H：パネル\nP：写真を保存（photos フォルダ）", x0, y - 0.005, 0.55,
           (0.0, 0.5), color::LIGHT_GRAY);
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, dt: f64) {
        if self.fresh {
            // 作り直した直後に値を入れる
            self.fresh = false;
            self.refresh(cx);
        }
        if self.hint_t > 0.0 {
            self.hint_t -= dt;
            if self.hint_t <= 0.0 {
                cx.rebuild();
            }
        }
        if let Some((t, was, shot)) = self.shoot {
            let t = t - dt;
            if t > 0.0 {
                self.shoot = Some((t, was, shot));
            } else if !shot {
                self.shoot_now(cx);
                self.shoot = Some((0.15, was, true)); // 保存する 1 コマを描いてからパネルを戻す
            } else {
                self.shoot = None;
                if was {
                    self.show_panel(cx);
                }
            }
        }
        if let Some(d) = self.drag.as_mut() {
            d.3 += dt;
        }
        // 注目点を動かす（WASD）
        let ctl = cx.app.cfg.get("controls").cloned().unwrap_or_default();
        let h = |k: &str| if self.held.contains(ctl.s(k, "")) { 1.0 } else { 0.0 };
        let a = h("forward") - h("back");
        let bb = h("right") - h("left");
        let ud = h("jump") - h("down");
        if a != 0.0 || bb != 0.0 || ud != 0.0 {
            let up = Self::upn(cx.app);
            let f = self.fwd_yaw(up, self.yaw);
            let r = cross(up, f);
            let m = add(add(scl(f, a), scl(r, bb)), scl(up, ud));
            let sp = 1.5 + self.dist * 0.4;
            let mut np = add(self.pan, scl(m, sp * dt));
            let n = norm(np);
            if n > 40.0 {
                np = scl(np, 40.0 / n);
            }
            self.pan = np;
        }
        self.cam = Some(self.compute_camera(cx.app));
    }

    fn on_key(&mut self, cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        self.held.insert(super::cfg_key(key));
        match key {
            // 終わるのは Esc・「カメラモードを終わる」だけ（C をもう一度押しても終わらない）
            "escape" => {
                if !self.panel_on {
                    self.show_panel(cx);
                } else {
                    self.exit(cx);
                }
            }
            "h" => {
                if self.panel_on {
                    self.hide_panel(cx);
                } else {
                    self.show_panel(cx);
                }
            }
            "p" => self.take_photo(cx),
            _ => {}
        }
        true // ほかのキーはゲームの操作に回さない（移動はカメラの方で読む）
    }

    fn on_key_up(&mut self, _cx: &mut Cx<'_, PlayCtx>, key: &str) -> bool {
        self.held.remove(&super::cfg_key(key));
        true
    }

    fn on_wheel(&mut self, cx: &mut Cx<'_, PlayCtx>, d: f64, _x: f64, _y: f64) -> bool {
        self.zoom(if d > 0.0 { 0.9 } else { 1.0 / 0.9 });
        self.refresh(cx);
        true
    }

    fn on_click_empty(&mut self, _cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64, _button: i64) -> bool {
        self.drag = Some((x, y, 0.0, 0.0));
        true
    }

    fn on_move(&mut self, _cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64) {
        if let Some((lx, ly, moved, t)) = self.drag {
            let (dx, dy) = (x - lx, y - ly);
            self.drag = Some((x, y, moved + dx.abs() + dy.abs(), t));
            self.yaw -= dx * 3.0;
            self.pitch = (self.pitch - dy * 2.5).clamp(-1.4, 1.4);
        }
    }

    fn on_release(&mut self, cx: &mut Cx<'_, PlayCtx>, _x: f64, _y: f64, _button: i64) {
        if let Some((_, _, moved, t)) = self.drag.take() {
            if !self.panel_on && self.shoot.is_none() && t < 0.35 && moved < 0.015 {
                self.show_panel(cx); // 画面を 1 回クリック：パネルを出す
            }
        }
    }

    fn on_close(&mut self, play: &mut PlayCtx) {
        let p = play.world.local_player_mut();
        p.emote.clear();
        p.face_dir = None;
        log::info!(target: "camera", "カメラモード終了");
    }
}
