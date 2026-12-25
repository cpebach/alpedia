//! B：塗る色のメニュー（X-80）。ホイールクリックで塗る色を、カラーサークルかカラーコードで決める。
//!
//! 色は config/settings.json の "paint"（{"color": "rrggbb"（空なら塗装をはがす）, "recent": [最近の色]}）に覚える。
//! サークル：角度が色相・中心からの距離が鮮やかさ。右の帯が明るさ。どちらも押したままなぞれる。

use std::cell::Cell;
use std::f64::consts::TAU;

use crate::client::addon::PlayCtx;
use crate::client::gfx::Gfx;
use crate::client::ui::{color, Act, Builder, Cx, Fld, Screen};
use crate::core::paint;
use crate::util::v3::V3;
use crate::util::{config, Val, ValExt};

use super::w::{bt, quad, rgb, t, ta, GREY, WHITE};

/// よく使う色（名前, 色）
pub const PRESETS: [(&str, &str); 24] = [
    ("白", "edf0f2"), ("灰色", "9a9ea6"), ("濃い灰色", "383b42"), ("黒", "1a1a1f"), ("赤", "d92e26"), ("えんじ", "9e1f24"),
    ("朱色", "e8532b"), ("橙", "fa801f"), ("黄", "f2cc26"), ("金", "dbad40"), ("クリーム", "f0e6c7"), ("ベージュ", "d2b48c"),
    ("黄緑", "9acd32"), ("緑", "4dbf59"), ("深緑", "1f5c3a"), ("青緑", "339e9e"), ("水色", "8fd3f0"), ("青", "336bd9"),
    ("紺", "243366"), ("紫", "7a4fb5"), ("桃色", "f280b3"), ("ワイン", "6e1f3f"), ("茶", "7a4a2a"), ("こげ茶", "3d2a1c"),
];
const RECENT: usize = 12;
/// サークルの真ん中・半径、明るさの帯
const CX: f64 = -0.32;
const CY: f64 = 0.03;
const CR: f64 = 0.2;
const BAR: [f64; 4] = [-0.075, CY - CR, -0.035, CY + CR];
const N: usize = 256;

/// 今の色（"rrggbb"）。塗装をはがす設定なら空
pub fn current(cfg: &Val) -> String {
    cfg.get("paint").map_or("d92e26", |p| p.s("color", "d92e26")).to_string()
}

/// 今の色を変えて、使った色の先頭に入れる
fn store(cfg: &mut Val, hex: &str) {
    let mut recent: Vec<Val> = vec![];
    if !hex.is_empty() {
        recent.push(Val::from(hex));
    }
    if let Some(p) = cfg.get("paint") {
        recent.extend(p.list("recent").iter().filter(|x| x.as_str().is_some_and(|x| x != hex)).cloned());
    }
    recent.truncate(RECENT);
    if let Some(o) = cfg.as_object_mut() {
        o.insert("paint".into(), serde_json::json!({"color": hex, "recent": recent}));
    }
}

/// 色を選んで保存する（ブロックの色を取ったとき）
pub fn pick(play: &mut PlayCtx, hex: &str) {
    store(&mut play.cfg, hex);
    if let Err(e) = config::save(&play.cfg) {
        log::warn!(target: "paint", "塗る色を保存できません: {e}");
    }
}

fn wheel_texture(gfx: &mut Gfx) -> Option<usize> {
    thread_local!(static T: Cell<Option<usize>> = const { Cell::new(None) });
    if let Some(x) = T.with(|t| t.get()) {
        return Some(x);
    }
    let c = (N as f64 - 1.0) / 2.0;
    let mut px = Vec::with_capacity(N * N * 4);
    for j in 0..N {
        for i in 0..N {
            let (x, y) = ((i as f64 - c) / c, (c - j as f64) / c);
            let r = x.hypot(y);
            let q = paint::from_hsv(y.atan2(x) / TAU, r.min(1.0), 1.0);
            let a = ((1.0 - r) * c + 0.5).clamp(0.0, 1.0);
            px.extend([q[0], q[1], q[2], a].map(|v| (v * 255.0).round() as u8));
        }
    }
    let id = gfx.tex_rgba(N as u32, N as u32, &px, false);
    T.with(|t| t.set(id));
    id
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Wheel,
    Bar,
}

/// 色のメニュー
pub struct PaintPanel {
    /// 色相・鮮やかさ・明るさ（灰色や黒でも色相を忘れないように、色とは別に持つ）
    hsv: V3,
    /// 塗装をはがす
    strip: bool,
    drag: Option<Drag>,
    /// 見ているブロックの色
    aimed: Option<String>,
}

impl PaintPanel {
    pub fn new(play: &mut PlayCtx, aimed: Option<String>) -> Self {
        let cur = current(&play.cfg);
        let c = paint::hex_color(&cur);
        PaintPanel { hsv: paint::to_hsv(c.unwrap_or([0.85, 0.18, 0.15])), strip: c.is_none(), drag: None, aimed }
    }

    fn hex(&self) -> String {
        paint::hex(paint::from_hsv(self.hsv[0], self.hsv[1], self.hsv[2]))
    }

    fn set(&mut self, cx: &mut Cx<'_, PlayCtx>, hex: &str) {
        if let Some(c) = paint::hex_color(hex) {
            self.hsv = paint::to_hsv(c);
            self.strip = false;
            cx.set_field("code", &format!("#{}", self.hex()));
            cx.rebuild();
        }
    }

    fn drag_to(&mut self, cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64) {
        match self.drag {
            None => return,
            Some(Drag::Wheel) => {
                let (dx, dy) = (x - CX, y - CY);
                self.hsv[0] = (dy.atan2(dx) / TAU).rem_euclid(1.0);
                self.hsv[1] = (dx.hypot(dy) / CR).min(1.0);
            }
            Some(Drag::Bar) => self.hsv[2] = ((y - BAR[1]) / (BAR[3] - BAR[1])).clamp(0.0, 1.0),
        }
        self.strip = false;
        cx.set_field("code", &format!("#{}", self.hex()));
        cx.rebuild();
    }

    fn finish(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let hex = if self.strip { String::new() } else { self.hex() };
        pick(cx.app, &hex);
        cx.close();
    }
}

fn on(f: impl Fn(&mut PaintPanel, &mut Cx<'_, PlayCtx>) + 'static) -> Act {
    Act::on(f)
}

fn rgba_of(hex: &str) -> [f32; 4] {
    let c = paint::hex_color(hex).unwrap_or([0.5; 3]);
    [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]
}

impl Screen<PlayCtx> for PaintPanel {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        super::w::dim(b, 0.35);
        quad(b, -0.58, 0.36, 0.58, -0.4, color::PANEL);
        t(b, "塗る色", -0.55, 0.34, 0.032, WHITE);
        t(b, "ホイールクリックで、狙っているブロックをこの色に塗ります（押したままなぞると続けて塗れます）", -0.42, 0.327, 0.0155, GREY);
        // カラーサークル（明るさの分だけ暗くして、選べる色をそのまま見せる）
        let wheel = wheel_texture(b.gfx);
        if let Some(w) = wheel {
            b.image(w, CX, CY, CR * 2.0, CR * 2.0, 1.0);
        }
        let dark = (1.0 - self.hsv[2]) as f32;
        if dark > 0.01 {
            b.disc(CX, CY, CR, [0.0, 0.0, 0.0, dark]);
        }
        let (a, r) = (self.hsv[0] * TAU, self.hsv[1] * CR);
        let (mx, my) = (CX + r * a.cos(), CY + r * a.sin());
        b.ring(mx, my, 0.009, 0.013, [0.0, 0.0, 0.0, 1.0]);
        b.ring(mx, my, 0.006, 0.0095, WHITE);
        // 明るさの帯
        let k = 24;
        for i in 0..k {
            let c = paint::from_hsv(self.hsv[0], self.hsv[1], (i as f64 + 0.5) / k as f64);
            let h = (BAR[3] - BAR[1]) / k as f64;
            b.rect([BAR[0], BAR[1] + h * i as f64, BAR[2], BAR[1] + h * (i + 1) as f64 + 0.0005], [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]);
        }
        let y = BAR[1] + (BAR[3] - BAR[1]) * self.hsv[2];
        b.rect([BAR[0] - 0.006, y - 0.004, BAR[2] + 0.006, y + 0.004], WHITE);
        ta(b, "色あい・鮮やかさ", CX, CY - CR - 0.012, 0.0165, GREY, (0.5, 0.0));
        ta(b, "明るさ", (BAR[0] + BAR[2]) / 2.0, CY - CR - 0.012, 0.0165, GREY, (0.5, 0.0));
        // 今の色とカラーコード
        let hex = self.hex();
        quad(b, 0.02, 0.27, 0.14, 0.17, if self.strip { [0.3, 0.3, 0.33, 1.0] } else { rgba_of(&hex) });
        if self.strip {
            ta(b, "塗装を\nはがす", 0.08, 0.22, 0.018, WHITE, (0.5, 0.5));
        }
        t(b, "カラーコード（#rrggbb）", 0.17, 0.275, 0.0175, GREY);
        b.field("code", 0.265, 0.215, 0.19, 0.05, Fld::new(format!("#{hex}")).limit(7).chars("#0123456789abcdefABCDEF").size(0.026)
            .submit(on(|s, cx| s.finish(cx))));
        // 見ているブロックの色・はがす
        if let Some(h) = self.aimed.clone() {
            quad(b, 0.37, 0.24, 0.41, 0.19, rgba_of(&h));
            bt(b, "見ている色", 0.485, 0.215, 0.14, 0.05, rgb(0.25, 0.35, 0.5), 0.0175, on(move |s, cx| s.set(cx, &h)));
        }
        t(b, "よく使う色", 0.02, 0.145, 0.0175, GREY);
        for (i, (name, h)) in PRESETS.iter().enumerate() {
            let (x, y) = (0.045 + (i % 8) as f64 * 0.066, 0.09 - (i / 8) as f64 * 0.058);
            let w = b.button("", x, y, 0.06, 0.052, crate::client::ui::Btn::new().color(rgba_of(h)), on(move |s, cx| s.set(cx, h)));
            b.tip(w, name);
        }
        let recent: Vec<String> = play.cfg.get("paint").map(|p| p.list("recent").iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if !recent.is_empty() {
            t(b, "最近の色", 0.02, -0.075, 0.0175, GREY);
        }
        for (i, h) in recent.into_iter().take(RECENT).enumerate() {
            let c = rgba_of(&h);
            bt(b, "", 0.04 + i as f64 * 0.0445, -0.125, 0.04, 0.045, c, 0.01, on(move |s, cx| s.set(cx, &h)));
        }
        bt(b, "塗装をはがす（元の色に戻す）", 0.2, -0.2, 0.36, 0.045, if self.strip { rgb(0.3, 0.45, 0.65) } else { color::BUTTON }, 0.018,
           on(|s, cx| {
               s.strip = !s.strip;
               cx.rebuild();
           }));
        t(b, "左 Shift＋ホイールクリック：狙っているブロックの色を取る", 0.02, -0.24, 0.0155, GREY);
        bt(b, "この色にする", 0.24, -0.335, 0.2, 0.05, rgb(0.2, 0.5, 0.3), 0.021, on(|s, cx| s.finish(cx)));
        bt(b, "キャンセル", 0.45, -0.335, 0.18, 0.05, rgb(0.3, 0.3, 0.33), 0.021, on(|_, cx| cx.close()));
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, _dt: f64) {
        // 入力欄に色を書いたら、すぐに合わせる
        let v = cx.field_text("code");
        if v.trim_start_matches('#').len() == 6 {
            if let Some(c) = paint::hex_color(&v) {
                if paint::hex(c) != self.hex() {
                    self.hsv = paint::to_hsv(c);
                    self.strip = false;
                    cx.rebuild();
                }
            }
        }
    }

    fn on_click_empty(&mut self, cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64, button: i64) -> bool {
        if button != 0 {
            return false;
        }
        self.drag = if (x - CX).hypot(y - CY) <= CR + 0.01 {
            Some(Drag::Wheel)
        } else if x >= BAR[0] - 0.012 && x <= BAR[2] + 0.012 && y >= BAR[1] - 0.01 && y <= BAR[3] + 0.01 {
            Some(Drag::Bar)
        } else {
            None
        };
        self.drag_to(cx, x, y);
        self.drag.is_some()
    }
    fn on_move(&mut self, cx: &mut Cx<'_, PlayCtx>, x: f64, y: f64) {
        self.drag_to(cx, x, y);
    }
    fn on_release(&mut self, _cx: &mut Cx<'_, PlayCtx>, _x: f64, _y: f64, _button: i64) {
        self.drag = None;
    }
    fn on_key(&mut self, _cx: &mut Cx<'_, PlayCtx>, _key: &str) -> bool {
        true // 閉じるのはボタンだけ（A-43）
    }
}
