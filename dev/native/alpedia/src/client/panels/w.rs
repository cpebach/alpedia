//! パネルの部品の小さな手伝い（前の画面の書き方のまま並べられるように）。
//!
//! - `t`・`ta`：前の Rust の画面（ui.rs）の text（1 行の高さ size・左上合わせ／anchor）
//! - `bt`：前の Rust の画面の button（既定の色 (0.18, 0.2, 0.25)・文字の高さ size）
//! - `ut`・`ub`：前の ursina の画面の Text（scale・origin）と Button（text_size）

use crate::client::ui::{color, Act, Btn, Builder, TextId, Txt, TEXT_UNIT};
use crate::client::gfx::Rgba;

pub const WHITE: Rgba = color::WHITE;
pub const GREY: Rgba = [0.75, 0.75, 0.75, 1.0];
/// 前の画面のボタンの既定の色
pub const BTN: Rgba = [0.18, 0.2, 0.25, 1.0];

pub fn rgb(r: f32, g: f32, b: f32) -> Rgba {
    [r, g, b, 1.0]
}
pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    [r, g, b, a]
}

/// 文字（左上を (x, y) に）
pub fn t(b: &mut Builder<'_>, s: &str, x: f64, y: f64, size: f64, c: Rgba) -> TextId {
    b.text(s, x, y, Txt::new(size).color(c))
}
/// 文字（anchor：(0, 0) 左上・(0.5, 0.5) 真ん中・(1, 0) 右上）
pub fn ta(b: &mut Builder<'_>, s: &str, x: f64, y: f64, size: f64, c: Rgba, anchor: (f64, f64)) -> TextId {
    let al = if anchor.0 <= 0.25 { 0 } else if anchor.0 >= 0.75 { 2 } else { 1 };
    b.text(s, x, y, Txt::new(size).color(c).anchor(anchor.0, anchor.1).align(al))
}
/// 折り返す文字（左上を (x, y) に）
pub fn tw(b: &mut Builder<'_>, s: &str, x: f64, y: f64, size: f64, c: Rgba, wrap: f64) -> TextId {
    b.text(s, x, y, Txt::new(size).color(c).wrap(wrap))
}
/// 板（2 つの角）
pub fn quad(b: &mut Builder<'_>, x0: f64, y0: f64, x1: f64, y1: f64, c: Rgba) -> usize {
    b.rect([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)], c)
}
/// ボタン（真ん中 (x, y)。size：文字の高さ）
#[allow(clippy::too_many_arguments)]
pub fn bt(b: &mut Builder<'_>, label: &str, x: f64, y: f64, w: f64, h: f64, c: Rgba, size: f64, act: Act) -> usize {
    b.button(label, x, y, w, h, Btn::new().color(c).text_size(size), act)
}

/// ursina の Text（scale・origin）
pub fn ut(b: &mut Builder<'_>, s: &str, x: f64, y: f64, scale: f64, origin: (f64, f64), c: Rgba) -> TextId {
    b.text(s, x, y, Txt::scale(scale).origin(origin.0, origin.1).color(c))
}
/// ursina の Button（text_size）
#[allow(clippy::too_many_arguments)]
pub fn ub(b: &mut Builder<'_>, label: &str, x: f64, y: f64, w: f64, h: f64, c: Rgba, ts: f64, act: Act) -> usize {
    b.button(label, x, y, w, h, Btn::new().color(c).text_size(TEXT_UNIT * ts), act)
}
/// 押せないこともある ursina の Button
#[allow(clippy::too_many_arguments)]
pub fn ub_on(b: &mut Builder<'_>, label: &str, x: f64, y: f64, w: f64, h: f64, c: Rgba, ts: f64, on: bool, act: Act) -> usize {
    b.button(label, x, y, w, h, Btn::new().color(c).text_size(TEXT_UNIT * ts).enabled(on), act)
}

/// 画面全体を薄暗くする（押しても何もしない）
pub fn dim(b: &mut Builder<'_>, a: f32) {
    let hw = b.half_width() + 0.1;
    b.rect([-hw, -0.6, hw, 0.6], [0.0, 0.0, 0.0, a]);
}

/// %.Nf の書き方（Python の format と同じ丸め）
pub fn f(x: f64, n: usize) -> String {
    format!("{:.*}", n, x)
}
