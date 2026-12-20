//! 画面の上（overlay）の形の道具：四角・三角形の集まり・折れ線・円・文字の置き方と、見た目の決まり（色・大きさ）。

use crate::client::gfx::{quad_verts, Gfx, Rgba, Text, QUAD_TRIS};

/// ursina の文字の大きさ 1 にあたる 1 行の高さ（前の画面の Text の scale 1 と同じ見た目）
pub const TEXT_UNIT: f64 = 0.025 * 1.1;

/// よく使う色（前の画面と同じ値）
pub mod color {
    use super::Rgba;
    pub const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
    pub const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];
    pub const CLEAR: Rgba = [0.0, 0.0, 0.0, 0.0];
    pub const GRAY: Rgba = [0.5, 0.5, 0.5, 1.0];
    pub const LIGHT_GRAY: Rgba = [0.75, 0.75, 0.75, 1.0];
    pub const LIGHTER_GRAY: Rgba = [0.85, 0.85, 0.85, 1.0];
    pub const DARK_GRAY: Rgba = [0.25, 0.25, 0.25, 1.0];
    pub const RED: Rgba = [0.9, 0.15, 0.1, 1.0];
    pub const GREEN: Rgba = [0.2, 0.8, 0.3, 1.0];
    pub const AZURE: Rgba = [0.25, 0.6, 1.0, 1.0];
    pub const YELLOW: Rgba = [1.0, 1.0, 0.1, 1.0];
    pub const ORANGE: Rgba = [1.0, 0.55, 0.1, 1.0];
    /// 板（パネル）の既定の色
    pub const PANEL: Rgba = [0.07, 0.08, 0.11, 0.96];
    /// ボタンの既定の色
    pub const BUTTON: Rgba = [0.22, 0.32, 0.45, 1.0];
    /// 押せないボタンの色
    pub const DISABLED: Rgba = [0.2, 0.2, 0.22, 1.0];
    /// 入力欄の色
    pub const FIELD: Rgba = [0.1, 0.1, 0.12, 1.0];
    /// 「戻る」などの控えめなボタン
    pub const QUIET: Rgba = [0.3, 0.3, 0.33, 1.0];
    /// 決める・遊ぶ（緑）
    pub const OK: Rgba = [0.2, 0.5, 0.3, 1.0];
    /// 消す（赤）
    pub const DANGER: Rgba = [0.5, 0.2, 0.2, 1.0];

    /// RGB（不透明）
    pub const fn rgb(r: f32, g: f32, b: f32) -> Rgba {
        [r, g, b, 1.0]
    }
    /// RGBA
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        [r, g, b, a]
    }
    /// マウスが乗ったときの色（前の画面と同じ：×1.25＋0.05）
    pub fn highlight(c: Rgba) -> Rgba {
        let f = |x: f32| (x * 1.25 + 0.05).min(1.0);
        [f(c[0]), f(c[1]), f(c[2]), c[3]]
    }
    /// 押している間の色
    pub fn pressed(c: Rgba) -> Rgba {
        let h = highlight(c);
        [h[0] * 0.82, h[1] * 0.82, h[2] * 0.82, h[3]]
    }
}

/// 文字の見た目。size は 1 行の高さ（画面の高さが 1）。anchor は (x, y) を文字の箱のどこに合わせるか
/// （(0, 0) 左上・(0.5, 0.5) 真ん中・(1, 1) 右下）。align は行のそろえ方（0 左・1 中央・2 右）
#[derive(Clone, Debug)]
pub struct Txt {
    pub size: f64,
    pub color: Rgba,
    pub align: i32,
    pub wrap: f64,
    pub anchor: (f64, f64),
    pub bg: Option<Rgba>,
    pub pad: f64,
}

impl Default for Txt {
    fn default() -> Self {
        Txt { size: 0.024, color: color::WHITE, align: 0, wrap: 0.0, anchor: (0.0, 0.0), bg: None, pad: 0.008 }
    }
}

impl Txt {
    /// 1 行の高さ size
    pub fn new(size: f64) -> Self {
        Txt { size, ..Default::default() }
    }
    /// 前の画面（ursina）の文字の大きさ scale と同じ見た目
    pub fn scale(scale: f64) -> Self {
        Self::new(TEXT_UNIT * scale)
    }
    pub fn color(mut self, c: Rgba) -> Self {
        self.color = c;
        self
    }
    pub fn align(mut self, a: i32) -> Self {
        self.align = a;
        self
    }
    /// 折り返す幅（0 で折り返さない）
    pub fn wrap(mut self, w: f64) -> Self {
        self.wrap = w;
        self
    }
    pub fn anchor(mut self, ax: f64, ay: f64) -> Self {
        self.anchor = (ax, ay);
        self
    }
    /// 真ん中に合わせる（行も中央そろえ）
    pub fn center(self) -> Self {
        self.anchor(0.5, 0.5).align(1)
    }
    /// 左端・縦の真ん中に合わせる
    pub fn left_mid(self) -> Self {
        self.anchor(0.0, 0.5).align(0)
    }
    /// 右端・縦の真ん中に合わせる
    pub fn right_mid(self) -> Self {
        self.anchor(1.0, 0.5).align(2)
    }
    /// 前の画面（ursina）の origin（(-0.5, 0.5) 左上・(0, 0) 真ん中・(0.5, -0.5) 右下）
    pub fn origin(self, ox: f64, oy: f64) -> Self {
        let al = if ox <= -0.25 { 0 } else if ox >= 0.25 { 2 } else { 1 };
        self.anchor(ox + 0.5, 0.5 - oy).align(al)
    }
    /// 下地の色
    pub fn bg(mut self, c: Rgba) -> Self {
        self.bg = Some(c);
        self
    }
    pub fn pad(mut self, p: f64) -> Self {
        self.pad = p;
        self
    }
}

/// 文字を作って置く。戻り値（文字, 幅, 高さ）
pub fn make_text(gfx: &mut Gfx, node: usize, s: &str, x: f64, y: f64, st: &Txt, bin: i32) -> (Text, f64, f64) {
    let mut t = Text::new(gfx, node, true, st.bg, bin);
    let (w, h) = t.set(gfx, s, st.size, st.color, st.wrap, st.align, st.pad);
    place_text(gfx, &t, x, y, st, w, h);
    (t, w, h)
}

/// 文字を anchor に合わせて置く
pub fn place_text(gfx: &mut Gfx, t: &Text, x: f64, y: f64, st: &Txt, w: f64, h: f64) {
    t.place(gfx, x - w * st.anchor.0, y + h * st.anchor.1);
}

/// 画面の上の四角のメッシュ（tex があれば画像、色を掛ける）。半透明・奥行きなし・描く順 bin
#[allow(clippy::too_many_arguments)]
pub fn rect_mesh(gfx: &mut Gfx, node: usize, r: [f64; 4], c: Rgba, tex: Option<usize>, bin: i32) -> usize {
    let m = gfx.raw_mesh(node);
    let _ = gfx.view.mesh_overlay(m, true);
    let _ = gfx.view.mesh_set(m, &quad_verts(r[0], r[1], r[2], r[3], c, 0.0, true), Some(&QUAD_TRIS));
    let _ = gfx.view.mesh_props(m, true, false, true, 0, bin);
    if tex.is_some() {
        let _ = gfx.view.mesh_tex(m, 0, tex);
    }
    m
}

/// 四角のメッシュの色・場所を変える
pub fn set_rect(gfx: &mut Gfx, mesh: usize, r: [f64; 4], c: Rgba) {
    let _ = gfx.view.mesh_set(mesh, &quad_verts(r[0], r[1], r[2], r[3], c, 0.0, true), None);
}

/// 色の三角形の集まりのメッシュ（pts を 3 つずつ）。点が無ければ None
pub fn tri_mesh(gfx: &mut Gfx, node: usize, pts: &[[f64; 2]], c: Rgba, bin: i32) -> Option<usize> {
    let n = pts.len() / 3 * 3;
    if n == 0 {
        return None;
    }
    let m = gfx.raw_mesh(node);
    let _ = gfx.view.mesh_overlay(m, true);
    let (v, t) = tri_verts(pts, c);
    let _ = gfx.view.mesh_set(m, &v, Some(&t));
    let _ = gfx.view.mesh_props(m, true, false, true, 0, bin);
    Some(m)
}

/// 三角形の頂点
pub fn tri_verts(pts: &[[f64; 2]], c: Rgba) -> (Vec<f32>, Vec<u32>) {
    let n = pts.len() / 3 * 3;
    let mut v = vec![0f32; 12 * n];
    for (k, p) in pts.iter().take(n).enumerate() {
        let r = &mut v[12 * k..12 * k + 12];
        r[0] = p[0] as f32;
        r[1] = p[1] as f32;
        r[5] = -1.0;
        r[6..10].copy_from_slice(&c);
    }
    (v, (0..n as u32).collect())
}

/// 折れ線を太さ width の帯（三角形）にする。点の数が 2 未満の線は飛ばす
pub fn line_tris(lines: &[Vec<[f64; 2]>], width: f64) -> Vec<[f64; 2]> {
    let h = width / 2.0;
    let mut out = vec![];
    for l in lines {
        for s in l.windows(2) {
            let (a, b) = (s[0], s[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let n = (dx * dx + dy * dy).sqrt();
            if !(n > 1e-12) || !n.is_finite() {
                continue;
            }
            // 少し伸ばしてつなぎ目の隙間を消す
            let (ux, uy) = (dx / n * h * 0.5, dy / n * h * 0.5);
            let (nx, ny) = (-dy / n * h, dx / n * h);
            let a = [a[0] - ux, a[1] - uy];
            let b = [b[0] + ux, b[1] + uy];
            let q = [[a[0] + nx, a[1] + ny], [a[0] - nx, a[1] - ny], [b[0] - nx, b[1] - ny], [b[0] + nx, b[1] + ny]];
            out.extend_from_slice(&[q[0], q[1], q[2], q[0], q[2], q[3]]);
        }
    }
    out
}

/// 塗った円（n 角形）
pub fn disc_tris(x: f64, y: f64, r: f64, n: usize) -> Vec<[f64; 2]> {
    let n = n.max(3);
    let mut out = Vec::with_capacity(3 * n);
    for k in 0..n {
        let a0 = std::f64::consts::TAU * k as f64 / n as f64;
        let a1 = std::f64::consts::TAU * (k + 1) as f64 / n as f64;
        out.extend_from_slice(&[[x, y], [x + r * a0.cos(), y + r * a0.sin()], [x + r * a1.cos(), y + r * a1.sin()]]);
    }
    out
}

/// 輪（内側の半径 r0・外側 r1）
pub fn ring_tris(x: f64, y: f64, r0: f64, r1: f64, n: usize) -> Vec<[f64; 2]> {
    let n = n.max(3);
    let mut out = Vec::with_capacity(6 * n);
    for k in 0..n {
        let a0 = std::f64::consts::TAU * k as f64 / n as f64;
        let a1 = std::f64::consts::TAU * (k + 1) as f64 / n as f64;
        let p = |r: f64, a: f64| [x + r * a.cos(), y + r * a.sin()];
        let (i0, o0, i1, o1) = (p(r0, a0), p(r1, a0), p(r0, a1), p(r1, a1));
        out.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
    }
    out
}

/// 点が四角の中か
pub fn inside(r: [f64; 4], x: f64, y: f64) -> bool {
    r[0] <= x && x <= r[2] && r[1] <= y && y <= r[3]
}

/// 真ん中 (x, y)・幅 w・高さ h の四角 [x0, y0, x1, y1]
pub fn centered(x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
    [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0]
}
