//! アイテム（素材・機器）のアイコン、機器ブロックの表面の記号（デカール）、タッチ操作のボタンの絵。
//!
//! ブロックは球の形なので、アイコンも陰影付きの球にする。素材はその色とテクスチャ、機器は機器の色に種類ごとの
//! マーク（炎・タンクの帯・画面など）を重ねる。画は起動中だけメモリに置く（ファイルは作らない）。
//! 絵は [`crate::client::raster::Canvas`] に描く（前の PIL と同じ形・色）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::Rc;

use crate::client::gfx::Gfx;
use crate::client::raster::{Canvas, C4};
use crate::core::registry::Registry;
use crate::util::{paths, Val, ValExt};

/// 光の向き（左上手前から。長さ 1）
pub fn light() -> [f64; 3] {
    let l = [-0.45f64, 0.6, 0.66];
    let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    [l[0] / n, l[1] / n, l[2] / n]
}

/// 機器ブロックの表面に貼る記号（デカール）の種類
pub const DECAL_TYPES: [&str; 34] = [
    "thruster", "tank", "pipe", "valve", "battery", "generator", "solar", "crank", "computer", "actuator",
    "processor", "seat", "air_vent", "antenna", "turret", "radar", "launcher", "pump", "hinge", "bend", "piston",
    "anchor", "light", "rail", "wheel", "bed", "elevator", "other",
    // 面ごとの印（推進機・アクチュエーターの、向きの面と反対の面）
    "nozzle", "thrust_face", "shaft", "rod", "hinge_face", "mount",
];
/// 記号の変化：plain・side（縁に向きの三角）・front（向いている面）・back（反対の面）
pub const DECAL_VARIANTS: [&str; 4] = ["plain", "side", "front", "back"];
/// 記号 1 マスの大きさ（画素）
pub const DECAL_CELL: usize = 128;

/// テクスチャの画素（0〜1 の RGB）・高さ・幅
type TexArr = Rc<(Vec<f64>, usize, usize)>;

thread_local! {
    static SRC: RefCell<HashMap<String, Option<TexArr>>> = RefCell::new(HashMap::new());
    static IMG: RefCell<HashMap<(String, String, usize), Rc<Canvas>>> = RefCell::new(HashMap::new());
    static TEX: RefCell<HashMap<(String, String, usize), Option<usize>>> = RefCell::new(HashMap::new());
    static UI_TEX: RefCell<HashMap<(String, usize), Option<usize>>> = RefCell::new(HashMap::new());
    static ATLAS: RefCell<Option<Rc<DecalAtlas>>> = const { RefCell::new(None) };
    static FONT: RefCell<Option<Option<Rc<fontdue::Font>>>> = const { RefCell::new(None) };
}

/// 定義のテクスチャのパスを探す（そのまま・ゲームフォルダ・sauce/textures・mods から）
pub fn resolve_texture(p: &str) -> Option<std::path::PathBuf> {
    if p.is_empty() {
        return None;
    }
    let pb = std::path::PathBuf::from(p);
    let cands = [pb.clone(), paths::root().join(&pb), paths::textures().join(&pb), paths::mods().join(&pb)];
    cands.into_iter().find(|c| c.is_file())
}

/// 画像ファイル → 0〜1 の RGB（覚えておく）。読めなければ None
pub fn texture_array(path: &str) -> Option<TexArr> {
    if path.is_empty() {
        return None;
    }
    SRC.with(|c| {
        if let Some(v) = c.borrow().get(path) {
            return v.clone();
        }
        let v = resolve_texture(path).and_then(|p| image::open(p).ok()).map(|img| {
            let rgb = img.to_rgb8();
            let (w, h) = rgb.dimensions();
            Rc::new((rgb.into_raw().into_iter().map(|b| b as f64 / 255.0).collect::<Vec<f64>>(), h as usize, w as usize))
        });
        c.borrow_mut().insert(path.to_string(), v.clone());
        v
    })
}

/// 陰影付きの球
pub fn sphere(size: usize, col: [f64; 3], tex: Option<&TexArr>, alpha: f64, shiny: f64) -> Canvas {
    let s = size;
    let lt = light();
    let rr = 0.86;
    let sf = s as f64;
    let mut out = vec![0u8; s * s * 4];
    for yi in 0..s {
        for xi in 0..s {
            let nx = ((xi as f64 + 0.5) / sf * 2.0 - 1.0) / rr;
            let ny = (1.0 - (yi as f64 + 0.5) / sf * 2.0) / rr;
            let r2 = nx * nx + ny * ny;
            let inside = r2 <= 1.0;
            let nz = (1.0 - r2).clamp(0.0, 1.0).sqrt();
            let lam = (nx * lt[0] + ny * lt[1] + nz * lt[2]).clamp(0.0, 1.0);
            // 鏡面反射（視線は +z）
            let rz = 2.0 * lam * nz - lt[2];
            let spec = rz.clamp(0.0, 1.0).powf(24.0) * shiny;
            let mut base = col;
            if let Some(t) = tex {
                let (td, th, tw) = (&t.0, t.1, t.2);
                if th > 0 && tw > 0 {
                    let u = (nx.atan2(nz) / (2.0 * PI) + 0.5) * 2.0;
                    let v = ny * 0.5 + 0.5;
                    let pm = |a: f64| a.rem_euclid(1.0);
                    let ui = ((pm(u) * (tw as f64 - 1.0)) as i64).rem_euclid(tw as i64) as usize;
                    let vi = (((1.0 - pm(v)) * (th as f64 - 1.0)) as i64).rem_euclid(th as i64) as usize;
                    for k in 0..3 {
                        base[k] *= td[(vi * tw + ui) * 3 + k];
                    }
                }
            }
            let kk = 0.32 + 0.68 * lam;
            let edge = ((1.0 - r2.sqrt()) * sf * rr * 0.5).clamp(0.0, 1.0);
            let a = if inside { edge * alpha } else { 0.0 };
            let o = &mut out[(yi * s + xi) * 4..(yi * s + xi) * 4 + 4];
            for k in 0..3 {
                o[k] = ((base[k] * kk + spec).clamp(0.0, 1.0) * 255.0) as u8;
            }
            o[3] = (a * 255.0) as u8;
        }
    }
    Canvas::from_rgba(s, s, out)
}

/// 画の真ん中を原点・1 が画の幅の座標で描く（y は上）
struct Draw<'a> {
    cv: &'a mut Canvas,
    c: f64,
    s: f64,
}

impl<'a> Draw<'a> {
    fn new(cv: &'a mut Canvas) -> Self {
        let s = cv.w as f64;
        Draw { cv, c: s / 2.0, s }
    }
    fn p(&self, x: f64, y: f64) -> (f64, f64) {
        (self.c + x * self.s, self.c - y * self.s)
    }
    fn ps(&self, pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
        pts.iter().map(|&(x, y)| self.p(x, y)).collect()
    }
    fn polygon(&mut self, pts: &[(f64, f64)], fill: C4) {
        let p = self.ps(pts);
        self.cv.polygon(&p, fill);
    }
    fn rect(&mut self, a: (f64, f64), b: (f64, f64), fill: Option<C4>, outline: Option<C4>, width: i64) {
        let (p, q) = (self.p(a.0, a.1), self.p(b.0, b.1));
        self.cv.rect(p.0, p.1, q.0, q.1, fill, outline, width);
    }
    fn ellipse(&mut self, a: (f64, f64), b: (f64, f64), fill: Option<C4>, outline: Option<C4>, width: i64) {
        let (p, q) = (self.p(a.0, a.1), self.p(b.0, b.1));
        self.cv.ellipse(p.0, p.1, q.0, q.1, fill, outline, width);
    }
    fn line(&mut self, pts: &[(f64, f64)], fill: C4, width: i64) {
        let p = self.ps(pts);
        self.cv.line(&p, fill, width, false);
    }
    fn arc(&mut self, a: (f64, f64), b: (f64, f64), start: f64, end: f64, fill: C4, width: i64) {
        let (p, q) = (self.p(a.0, a.1), self.p(b.0, b.1));
        self.cv.arc(p.0, p.1, q.0, q.1, start, end, fill, width);
    }
}

/// 機器の種類ごとのマークを重ねる
pub fn mark(img: &mut Canvas, kind: &str, col: C4) {
    let mut dr = Draw::new(img);
    let s = dr.s as i64;
    let w = 2.max(s.div_euclid(16));
    let dark: C4 = [25, 25, 30, 220];
    let hw = 1.max(w.div_euclid(2));
    match kind {
        "thruster" => {
            dr.polygon(&[(-0.16, 0.12), (0.16, 0.12), (0.24, -0.1), (-0.24, -0.1)], dark);
            dr.polygon(&[(-0.18, -0.12), (0.18, -0.12), (0.0, -0.4)], [255, 150, 40, 240]);
            dr.polygon(&[(-0.09, -0.12), (0.09, -0.12), (0.0, -0.3)], [255, 235, 120, 250]);
        }
        "tank" => {
            for yy in [0.16, -0.08] {
                dr.rect((-0.3, yy + 0.04), (0.3, yy - 0.04), Some([60, 60, 70, 170]), None, 1);
            }
            dr.polygon(&[(0.0, 0.34), (-0.09, 0.2), (0.09, 0.2)], [40, 40, 50, 210]);
            dr.ellipse((-0.09, 0.26), (0.09, 0.1), Some([40, 40, 50, 210]), None, 1);
        }
        "pipe" => {
            dr.rect((-0.36, 0.07), (0.36, -0.07), Some(dark), None, 1);
            dr.rect((-0.07, 0.36), (0.07, -0.36), Some(dark), None, 1);
        }
        "valve" => {
            dr.polygon(&[(-0.26, 0.2), (0.0, 0.0), (-0.26, -0.2)], col);
            dr.polygon(&[(0.26, 0.2), (0.0, 0.0), (0.26, -0.2)], col);
            dr.line(&[(0.0, 0.0), (0.0, 0.3)], col, w);
        }
        "battery" => {
            dr.rect((-0.24, 0.14), (0.24, -0.14), None, Some(col), w);
            dr.rect((0.24, 0.06), (0.3, -0.06), Some(col), None, 1);
            dr.line(&[(-0.12, 0.0), (0.0, 0.0)], col, w);
            dr.line(&[(-0.06, 0.06), (-0.06, -0.06)], col, w);
        }
        "generator" => {
            dr.polygon(&[(0.06, 0.34), (-0.18, -0.02), (0.0, -0.02), (-0.08, -0.34), (0.2, 0.06), (0.02, 0.06)], [255, 255, 255, 240]);
        }
        "solar" => {
            dr.rect((-0.3, 0.22), (0.3, -0.22), Some([30, 50, 120, 235]), Some([210, 220, 240, 240]), hw);
            for xx in [-0.1, 0.1] {
                dr.line(&[(xx, 0.22), (xx, -0.22)], [210, 220, 240, 200], hw);
            }
            dr.line(&[(-0.3, 0.0), (0.3, 0.0)], [210, 220, 240, 200], hw);
            dr.ellipse((0.18, 0.4), (0.36, 0.24), Some([255, 210, 60, 245]), None, 1);
        }
        "crank" => {
            dr.ellipse((-0.2, 0.2), (0.2, -0.2), None, Some(col), w);
            dr.line(&[(0.0, 0.0), (0.28, 0.2)], col, w);
            dr.ellipse((0.24, 0.26), (0.34, 0.16), Some(col), None, 1);
        }
        "computer" => {
            dr.rect((-0.28, 0.2), (0.28, -0.16), Some([15, 25, 20, 235]), Some([200, 220, 230, 240]), 1);
            for (kk, yy) in [0.1, 0.02, -0.06].iter().enumerate() {
                dr.line(&[(-0.2, *yy), (0.05 + 0.07 * (kk % 2) as f64, *yy)], [90, 255, 140, 240], hw);
            }
        }
        "actuator" => {
            dr.arc((-0.26, 0.26), (0.26, -0.26), 200.0, 500.0, col, w);
            dr.polygon(&[(0.26, 0.08), (0.36, -0.06), (0.16, -0.06)], col);
        }
        "rail" => {
            for yy in [-0.27, -0.09, 0.09, 0.27] {
                dr.rect((-0.3, yy + 0.04), (0.3, yy - 0.04), Some([120, 80, 50, 230]), None, 1);
            }
            for xx in [-0.17, 0.17] {
                dr.rect((xx - 0.04, 0.38), (xx + 0.04, -0.38), Some(col), None, 1);
            }
        }
        "wheel" => {
            dr.ellipse((-0.3, 0.3), (0.3, -0.3), None, Some(col), w);
            dr.ellipse((-0.07, 0.07), (0.07, -0.07), Some(col), None, 1);
            for (x, y) in [(0.0, 0.3), (0.26, -0.15), (-0.26, -0.15)] {
                dr.line(&[(0.0, 0.0), (x, y)], col, hw);
            }
        }
        "piston" => {
            dr.rect((-0.32, 0.14), (-0.02, -0.14), None, Some(col), w);
            dr.rect((-0.02, 0.05), (0.2, -0.05), Some(col), None, 1);
            dr.polygon(&[(0.2, 0.16), (0.36, 0.0), (0.2, -0.16)], col);
        }
        "hinge" => {
            dr.polygon(&[(-0.3, 0.06), (-0.04, 0.06), (-0.04, -0.26), (-0.3, -0.26)], col);
            dr.polygon(&[(0.04, 0.06), (0.12, 0.3), (0.34, 0.22), (0.26, -0.02)], col);
            dr.ellipse((-0.08, 0.1), (0.08, -0.06), Some([255, 190, 70, 245]), None, 1);
        }
        "light" => {
            dr.ellipse((-0.16, 0.26), (0.16, -0.06), Some([255, 230, 150, 240]), None, 1);
            dr.rect((-0.08, -0.06), (0.08, -0.2), Some(col), None, 1);
            for kk in 0..7 {
                let a = PI * (0.15 + 0.7 * kk as f64 / 6.0);
                dr.line(&[(0.24 * a.cos(), 0.1 + 0.24 * a.sin()), (0.34 * a.cos(), 0.1 + 0.34 * a.sin())], [255, 230, 150, 230], w);
            }
        }
        "anchor" => {
            dr.ellipse((-0.07, 0.38), (0.07, 0.24), None, Some(col), w);
            dr.line(&[(0.0, 0.24), (0.0, -0.3)], col, w);
            dr.line(&[(-0.16, 0.14), (0.16, 0.14)], col, w);
            dr.arc((-0.3, 0.0), (0.3, -0.36), 0.0, 180.0, col, w);
            dr.polygon(&[(-0.36, -0.1), (-0.24, -0.12), (-0.3, -0.22)], col);
            dr.polygon(&[(0.36, -0.1), (0.24, -0.12), (0.3, -0.22)], col);
        }
        "bend" => {
            dr.arc((-0.28, 0.28), (0.28, -0.28), 180.0, 300.0, col, w + 1);
            dr.polygon(&[(0.1, -0.34), (0.3, -0.22), (0.08, -0.12)], [255, 190, 70, 245]);
        }
        "processor" => {
            for kk in 0..8 {
                let a = kk as f64 * PI / 4.0;
                dr.line(&[(0.18 * a.cos(), 0.18 * a.sin()), (0.3 * a.cos(), 0.3 * a.sin())], col, w + 1);
            }
            dr.ellipse((-0.2, 0.2), (0.2, -0.2), Some(col), None, 1);
            dr.ellipse((-0.08, 0.08), (0.08, -0.08), Some(dark), None, 1);
        }
        "seat" => {
            dr.rect((-0.2, 0.3), (-0.1, -0.12), Some(col), None, 1);
            dr.rect((-0.2, -0.02), (0.22, -0.12), Some(col), None, 1);
            dr.rect((0.14, -0.12), (0.22, -0.3), Some(col), None, 1);
        }
        "air_vent" => {
            for yy in [0.14, 0.0, -0.14] {
                dr.rect((-0.26, yy + 0.035), (0.26, yy - 0.035), Some(dark), None, 1);
            }
        }
        "antenna" => {
            dr.line(&[(0.0, -0.3), (0.0, 0.16)], col, w);
            dr.ellipse((-0.05, 0.21), (0.05, 0.11), Some(col), None, 1);
            for r in [0.16, 0.27] {
                dr.arc((-r, 0.16 + r), (r, 0.16 - r), 200.0, 340.0, col, 1.max(w.div_euclid(2) + 1));
                dr.arc((-r, 0.16 + r), (r, 0.16 - r), 20.0, 160.0, col, 1.max(w.div_euclid(2) + 1));
            }
        }
        "turret" => {
            dr.ellipse((-0.22, 0.04), (0.22, -0.3), Some(dark), None, 1);
            dr.rect((-0.05, 0.36), (0.05, -0.1), Some(col), None, 1);
        }
        "radar" => {
            let (p, q) = (dr.p(-0.3, 0.3), dr.p(0.3, -0.3));
            dr.cv.pieslice(p.0, p.1, q.0, q.1, 200.0, 340.0, col);
            dr.line(&[(0.0, -0.06), (0.0, -0.32)], col, w);
            for r in [0.16, 0.28] {
                dr.arc((-r, 0.22 + r), (r, 0.22 - r), 220.0, 320.0, [120, 255, 160, 230], hw);
            }
        }
        "launcher" => {
            dr.polygon(&[(-0.07, -0.26), (0.07, -0.26), (0.07, 0.18), (0.0, 0.34), (-0.07, 0.18)], col);
            dr.polygon(&[(-0.07, -0.26), (-0.18, -0.34), (-0.07, -0.12)], [255, 90, 60, 240]);
            dr.polygon(&[(0.07, -0.26), (0.18, -0.34), (0.07, -0.12)], [255, 90, 60, 240]);
        }
        "bed" => {
            dr.rect((-0.36, -0.02), (0.36, -0.14), Some(col), None, 1);
            dr.rect((-0.36, 0.2), (-0.28, -0.3), Some(col), None, 1);
            dr.rect((0.3, 0.02), (0.36, -0.3), Some(col), None, 1);
            dr.rect((-0.26, 0.1), (-0.1, -0.02), Some([235, 235, 245, 240]), None, 1);
            dr.rect((-0.08, 0.08), (0.3, -0.02), Some([120, 150, 230, 240]), None, 1);
        }
        "elevator" => {
            dr.rect((-0.3, 0.36), (0.3, -0.36), None, Some(col), w);
            dr.line(&[(0.0, 0.3), (0.0, -0.3)], col, hw);
            dr.polygon(&[(-0.2, 0.06), (-0.1, 0.22), (0.0, 0.06)], [120, 255, 230, 240]);
            dr.polygon(&[(0.0, -0.06), (0.1, -0.22), (0.2, -0.06)], [120, 255, 230, 240]);
        }
        "pump" => {
            dr.ellipse((-0.22, 0.22), (0.22, -0.22), None, Some(col), w);
            for kk in 0..3 {
                let a = kk as f64 * 2.0 * PI / 3.0;
                dr.line(&[(0.0, 0.0), (0.17 * a.cos(), 0.17 * a.sin())], col, w);
            }
            dr.polygon(&[(0.26, 0.1), (0.4, 0.0), (0.26, -0.1)], [120, 255, 200, 240]);
        }
        // ---- 面ごとの印 ----
        "nozzle" => {
            dr.ellipse((-0.36, 0.36), (0.36, -0.36), Some([170, 175, 185, 245]), Some([230, 232, 238, 250]), hw);
            dr.ellipse((-0.28, 0.28), (0.28, -0.28), Some([105, 110, 120, 250]), None, 1);
            dr.ellipse((-0.2, 0.2), (0.2, -0.2), Some([22, 22, 28, 255]), None, 1);
            dr.ellipse((-0.11, 0.11), (0.11, -0.11), Some([255, 120, 30, 250]), None, 1);
            dr.ellipse((-0.05, 0.05), (0.05, -0.05), Some([255, 235, 140, 255]), None, 1);
            dr.arc((-0.32, 0.32), (0.32, -0.32), 200.0, 250.0, [255, 255, 255, 200], hw);
        }
        "thrust_face" => {
            dr.rect((-0.3, 0.3), (0.3, -0.3), None, Some(col), w);
            for (x, y) in [(-0.21, 0.21), (0.21, 0.21), (-0.21, -0.21), (0.21, -0.21)] {
                dr.ellipse((x - 0.035, y + 0.035), (x + 0.035, y - 0.035), Some(col), None, 1);
            }
            dr.ellipse((-0.15, 0.15), (0.15, -0.15), None, Some([255, 170, 60, 250]), w);
            dr.ellipse((-0.055, 0.055), (0.055, -0.055), Some([255, 170, 60, 250]), None, 1);
        }
        "shaft" => {
            dr.ellipse((-0.15, 0.15), (0.15, -0.15), Some([215, 220, 230, 250]), Some([60, 65, 75, 250]), hw);
            dr.rect((-0.15, 0.15), (0.15, 0.09), Some([40, 44, 52, 250]), None, 1);
            dr.ellipse((-0.04, 0.04), (0.04, -0.04), Some([40, 44, 52, 250]), None, 1);
            dr.arc((-0.3, 0.3), (0.3, -0.3), 200.0, 320.0, col, w);
            dr.arc((-0.3, 0.3), (0.3, -0.3), 20.0, 140.0, col, w);
            dr.polygon(&[(0.15, -0.33), (0.3, -0.24), (0.12, -0.18)], col);
            dr.polygon(&[(-0.15, 0.33), (-0.3, 0.24), (-0.12, 0.18)], col);
        }
        "rod" => {
            dr.ellipse((-0.3, 0.3), (0.3, -0.3), None, Some(col), w);
            dr.ellipse((-0.17, 0.17), (0.17, -0.17), Some([215, 220, 230, 250]), Some([60, 65, 75, 250]), hw);
            dr.ellipse((-0.06, 0.06), (0.06, -0.06), Some([40, 44, 52, 250]), None, 1);
            for a in [45.0f64, 135.0, 225.0, 315.0] {
                let (c_, s_) = (a.to_radians().cos(), a.to_radians().sin());
                dr.line(&[(0.2 * c_, 0.2 * s_), (0.29 * c_, 0.29 * s_)], col, w);
            }
        }
        "hinge_face" => {
            dr.rect((-0.3, 0.28), (0.3, -0.28), None, Some(col), w);
            dr.rect((-0.34, 0.06), (0.34, -0.06), Some([255, 190, 70, 245]), None, 1);
            for x in [-0.34, 0.34] {
                dr.ellipse((x - 0.06, 0.06), (x + 0.06, -0.06), Some([255, 210, 120, 250]), None, 1);
            }
        }
        "mount" => {
            dr.rect((-0.28, 0.28), (0.28, -0.28), Some([120, 125, 135, 200]), Some(col), hw);
            for (x, y) in [(-0.19, 0.19), (0.19, 0.19), (-0.19, -0.19), (0.19, -0.19)] {
                dr.ellipse((x - 0.045, y + 0.045), (x + 0.045, y - 0.045), Some([235, 238, 244, 250]), Some([50, 52, 60, 250]), 1);
            }
        }
        _ => {
            dr.polygon(&[(0.0, 0.22), (0.22, 0.0), (0.0, -0.22), (-0.22, 0.0)], col);
        }
    }
}

fn rgb_of(v: Option<&Val>, d: [f64; 3]) -> [f64; 3] {
    match v.and_then(|v| v.as_array()) {
        Some(a) if a.len() >= 3 => {
            let f = |i: usize| a[i].as_f64().unwrap_or(d[i]);
            [f(0), f(1), f(2)]
        }
        _ => d,
    }
}

/// 定義（kind は "material" か、それ以外は機器）
fn def<'a>(reg: &'a Registry, kind: &str, id: &str) -> Option<&'a Val> {
    if kind == "material" {
        reg.get("materials", id)
    } else {
        reg.get("devices", id)
    }
}

/// アイテムのアイコン（kind："material" か "device"）。覚えておく
pub fn item_image(reg: &Registry, kind: &str, id: &str, size: usize) -> Rc<Canvas> {
    let key = (kind.to_string(), id.to_string(), size);
    if let Some(c) = IMG.with(|m| m.borrow().get(&key).cloned()) {
        return c;
    }
    let empty = Val::Object(Default::default());
    let d = def(reg, kind, id).unwrap_or(&empty);
    let tex = texture_array(d.s("texture", ""));
    let img = if kind == "material" {
        let base = crate::core::paint::base(id);
        let alpha = if base == "glass" || base == "water" { 0.72 } else { 1.0 };
        let shiny = if ["steel", "aluminum", "glass", "titanium"].contains(&base) { 0.5 } else { 0.18 };
        sphere(size, crate::core::paint::color(id).unwrap_or_else(|| rgb_of(d.get("color"), [0.7, 0.7, 0.7])), tex.as_ref(), alpha, shiny)
    } else {
        let mut img = sphere(size, rgb_of(d.get("color"), [0.6, 0.6, 0.6]), tex.as_ref(), 1.0, 0.3);
        let k = match d.s("mark", "") {
            "" => d.s("type", ""),
            m => m,
        };
        mark(&mut img, k, [255, 255, 255, 230]);
        img
    };
    let img = Rc::new(img);
    IMG.with(|m| m.borrow_mut().insert(key, img.clone()));
    img
}

/// アイテムのアイコンのテクスチャ（覚えておく）
pub fn item_texture(gfx: &mut Gfx, reg: &Registry, kind: &str, id: &str, size: usize) -> Option<usize> {
    let key = (kind.to_string(), id.to_string(), size);
    if let Some(t) = TEX.with(|m| m.borrow().get(&key).copied()) {
        return t;
    }
    let img = item_image(reg, kind, id, size);
    let t = gfx.tex_rgba(img.w as u32, img.h as u32, &img.px, false);
    TEX.with(|m| m.borrow_mut().insert(key, t));
    t
}

/// アイテムの名前（定義の name、無ければ ID）
pub fn item_name(reg: &Registry, kind: &str, id: &str) -> String {
    def(reg, kind, id).map(|d| d.s("name", id).to_string()).unwrap_or_else(|| id.to_string())
}

/// 記号 1 マス：透明な背景に、半透明の丸い台座＋種類のマーク。
/// side：上の縁に向きを示す三角・front：向いている面（輪で囲む）・back：向きの反対側の面（薄く）
pub fn decal_image(kind: &str, variant: &str, s: usize) -> Canvas {
    let sf = s as f64;
    let mut img = Canvas::new(s, s, [0, 0, 0, 0]);
    let c = sf / 2.0;
    let rr = sf * 0.40;
    img.ellipse(c - rr, c - rr, c + rr, c + rr, Some([10, 12, 18, 120]), None, 1);
    mark(&mut img, if kind != "other" { kind } else { "" }, [255, 255, 255, 230]);
    // 暗い色をわざと使う記号（画面・ノズルののど・軸のキーなど）は明るくしない
    if !["computer", "nozzle", "shaft", "rod", "mount"].contains(&kind) {
        for px in img.px.chunks_mut(4) {
            let sum = px[0] as i64 + px[1] as i64 + px[2] as i64;
            if px[3] >= 160 && (sum as f64) / 3.0 < 100.0 {
                px[0] = 228;
                px[1] = 230;
                px[2] = 236;
            }
        }
    }
    match variant {
        "side" => {
            let tri = [(c, sf * 0.015), (c - sf * 0.11, sf * 0.13), (c + sf * 0.11, sf * 0.13)];
            img.polygon(&tri.iter().map(|&(x, y)| (x, y + 1.0)).collect::<Vec<_>>(), [0, 0, 0, 180]);
            img.polygon(&tri, [255, 225, 90, 245]);
        }
        "front" => {
            let w = 3.max(s as i64 / 20);
            let wf = w as f64;
            img.ellipse(c - rr - wf, c - rr - wf, c + rr + wf, c + rr + wf, None, Some([255, 225, 90, 245]), w);
        }
        "back" => {
            for px in img.px.chunks_mut(4) {
                px[3] = (px[3] as f64 * 0.45) as u8;
            }
        }
        _ => {}
    }
    img
}

/// 記号を並べた 1 枚の画と、(種類, 変化) → UV（u0, v0, u1, v1。テクスチャ座標は下が 0）
pub struct DecalAtlas {
    pub img: Canvas,
    pub uv: HashMap<(String, String), [f64; 4]>,
}

/// 記号の画（1 回だけ作る）
pub fn decal_atlas() -> Rc<DecalAtlas> {
    if let Some(a) = ATLAS.with(|a| a.borrow().clone()) {
        return a;
    }
    let (cols, rows, s) = (DECAL_VARIANTS.len(), DECAL_TYPES.len(), DECAL_CELL);
    let mut img = Canvas::new(cols * s, rows * s, [0, 0, 0, 0]);
    let mut uv = HashMap::new();
    for (r, kind) in DECAL_TYPES.iter().enumerate() {
        for (k, var) in DECAL_VARIANTS.iter().enumerate() {
            img.paste(&decal_image(kind, var, s), k * s, r * s);
            let pad = 1.0 / (cols * s) as f64;
            let (u0, u1) = (k as f64 / cols as f64 + pad, (k + 1) as f64 / cols as f64 - pad);
            let v1 = 1.0 - r as f64 / rows as f64 - pad;
            let v0 = 1.0 - (r + 1) as f64 / rows as f64 + pad;
            uv.insert((kind.to_string(), var.to_string()), [u0, v0, u1, v1]);
        }
    }
    let a = Rc::new(DecalAtlas { img, uv });
    ATLAS.with(|x| *x.borrow_mut() = Some(a.clone()));
    a
}

/// 画面のボタン（タッチ操作）のアイコン：丸い下地に白い絵。name が "key:X" ならキーの形に文字 X
pub fn ui_image(name: &str, size: usize, font: Option<&fontdue::Font>) -> Canvas {
    let (bg, fg, ring): (C4, C4, C4) = ([20, 26, 36, 170], [240, 244, 250, 255], [255, 255, 255, 90]);
    let s = size * 2; // 大きく描いて縮める（ふちをなめらかに）
    let sf = s as f64;
    let mut img = Canvas::new(s, s, [0, 0, 0, 0]);
    let w = 3.max(s as i64 / 22);
    img.ellipse(sf * 0.03, sf * 0.03, sf * 0.97, sf * 0.97, Some(bg), Some(ring), 2.max(s as i64 / 64));
    let mut dr = Draw::new(&mut img);
    let line = |dr: &mut Draw, pts: &[(f64, f64)], width: i64| {
        let p = dr.ps(pts);
        dr.cv.line(&p, fg, width, true);
    };
    match name {
        "menu" => {
            for yy in [0.13, 0.0, -0.13] {
                line(&mut dr, &[(-0.2, yy), (0.2, yy)], w);
            }
        }
        "inventory" => {
            for i in 0..3 {
                for j in 0..3 {
                    let (x0, y0) = (-0.2 + i as f64 * 0.14, 0.2 - j as f64 * 0.14);
                    dr.rect((x0, y0), (x0 + 0.1, y0 - 0.1), Some(fg), None, 1);
                }
            }
        }
        "map" => {
            dr.polygon(&[(-0.26, 0.18), (-0.09, 0.24), (0.09, 0.18), (0.26, 0.24), (0.26, -0.18), (0.09, -0.24), (-0.09, -0.18), (-0.26, -0.24)], fg);
            dr.line(&[(-0.09, 0.24), (-0.09, -0.18)], bg, w.div_euclid(2) + 1);
            dr.line(&[(0.09, 0.18), (0.09, -0.24)], bg, w.div_euclid(2) + 1);
        }
        "marker" => {
            dr.polygon(&[(0.0, 0.26), (0.17, 0.0), (0.0, -0.26), (-0.17, 0.0)], fg);
            dr.ellipse((-0.06, 0.06), (0.06, -0.06), Some(bg), None, 1);
        }
        "view" => {
            dr.ellipse((-0.27, 0.15), (0.27, -0.15), None, Some(fg), w);
            dr.ellipse((-0.09, 0.09), (0.09, -0.09), Some(fg), None, 1);
        }
        "jump" => {
            line(&mut dr, &[(-0.2, -0.04), (0.0, 0.16), (0.2, -0.04)], w + 2);
            line(&mut dr, &[(-0.2, -0.2), (0.0, 0.0), (0.2, -0.2)], w + 2);
        }
        "down" => {
            line(&mut dr, &[(-0.2, 0.04), (0.0, -0.16), (0.2, 0.04)], w + 2);
            line(&mut dr, &[(-0.2, 0.2), (0.0, 0.0), (0.2, 0.2)], w + 2);
        }
        "jetpack" => {
            dr.polygon(&[(0.0, 0.3), (0.1, 0.12), (0.1, -0.1), (-0.1, -0.1), (-0.1, 0.12)], fg);
            dr.polygon(&[(-0.1, -0.02), (-0.2, -0.14), (-0.1, -0.1)], fg);
            dr.polygon(&[(0.1, -0.02), (0.2, -0.14), (0.1, -0.1)], fg);
            dr.polygon(&[(-0.07, -0.13), (0.07, -0.13), (0.0, -0.3)], [255, 170, 60, 255]);
        }
        "place" => {
            dr.rect((-0.2, 0.2), (0.2, -0.2), None, Some(fg), w);
            line(&mut dr, &[(0.0, 0.11), (0.0, -0.11)], w);
            line(&mut dr, &[(-0.11, 0.0), (0.11, 0.0)], w);
        }
        "remove" => {
            dr.arc((-0.26, 0.3), (0.26, -0.06), 200.0, 340.0, fg, w + 2);
            line(&mut dr, &[(0.0, 0.12), (-0.04, -0.28)], w + 1);
        }
        "rotate" => {
            dr.arc((-0.2, 0.2), (0.2, -0.2), 40.0, 330.0, fg, w + 1);
            dr.polygon(&[(0.2, 0.0), (0.27, 0.12), (0.1, 0.1)], fg);
        }
        "new" => {
            dr.rect((-0.14, 0.14), (0.14, -0.14), None, Some(fg), w);
            for (a, b) in [((0.0, 0.3), (0.0, 0.2)), ((0.0, -0.2), (0.0, -0.3)), ((-0.3, 0.0), (-0.2, 0.0)), ((0.2, 0.0), (0.3, 0.0))] {
                line(&mut dr, &[a, b], w);
            }
        }
        "paint" => {
            // はけ
            line(&mut dr, &[(0.24, 0.26), (0.06, 0.04)], w + 3);
            dr.polygon(&[(0.1, 0.02), (0.02, 0.1), (-0.2, 0.0), (-0.24, -0.24), (0.0, -0.18)], [255, 170, 60, 255]);
        }
        "interact" => {
            dr.ellipse((-0.2, 0.2), (0.2, -0.2), None, Some(fg), w);
            dr.ellipse((-0.07, 0.07), (0.07, -0.07), Some(fg), None, 1);
        }
        "settings" => {
            for k in 0..8 {
                let a = k as f64 * PI / 4.0;
                line(&mut dr, &[(0.14 * a.cos(), 0.14 * a.sin()), (0.26 * a.cos(), 0.26 * a.sin())], w + 3);
            }
            dr.ellipse((-0.17, 0.17), (0.17, -0.17), Some(fg), None, 1);
            dr.ellipse((-0.07, 0.07), (0.07, -0.07), Some(bg), None, 1);
        }
        "import" | "export" => {
            dr.line(&[(-0.24, -0.06), (-0.24, -0.24), (0.24, -0.24), (0.24, -0.06)], fg, w);
            if name == "import" {
                line(&mut dr, &[(0.0, 0.26), (0.0, -0.06)], w);
                dr.polygon(&[(-0.11, 0.02), (0.11, 0.02), (0.0, -0.14)], fg);
            } else {
                line(&mut dr, &[(0.0, -0.14), (0.0, 0.16)], w);
                dr.polygon(&[(-0.11, 0.1), (0.11, 0.1), (0.0, 0.27)], fg);
            }
        }
        "save" => {
            dr.rect((-0.22, 0.22), (0.22, -0.22), Some(fg), None, 1);
            dr.rect((-0.12, 0.22), (0.1, 0.06), Some(bg), None, 1);
            dr.rect((-0.14, -0.04), (0.14, -0.18), Some(bg), None, 1);
        }
        "exit" => {
            dr.line(&[(0.02, 0.24), (-0.2, 0.24), (-0.2, -0.24), (0.02, -0.24)], fg, w);
            line(&mut dr, &[(-0.06, 0.0), (0.24, 0.0)], w);
            dr.polygon(&[(0.14, 0.1), (0.27, 0.0), (0.14, -0.1)], fg);
        }
        "camera" => {
            let (p, q) = (dr.p(-0.26, 0.14), dr.p(0.26, -0.2));
            dr.cv.rounded_rect(p.0, p.1, q.0, q.1, sf * 0.04, Some(fg), None, 1);
            dr.rect((-0.1, 0.2), (0.08, 0.13), Some(fg), None, 1);
            dr.ellipse((-0.12, 0.09), (0.12, -0.15), Some(bg), None, 1);
            dr.ellipse((-0.07, 0.04), (0.07, -0.1), Some(fg), None, 1);
        }
        n if n == "key" || n.starts_with("key:") => {
            let (p, q) = (dr.p(-0.24, 0.18), dr.p(0.24, -0.18));
            dr.cv.rounded_rect(p.0, p.1, q.0, q.1, sf * 0.05, None, Some(fg), w);
            let label = n.strip_prefix("key:").unwrap_or("");
            if let (false, Some(f)) = (label.is_empty(), font) {
                // キーの文字（X など）を真ん中に
                let fsize = (sf * if label.chars().count() <= 2 { 0.22 } else { 0.12 }) as f32;
                let c = sf / 2.0;
                dr.cv.text_mm(f, c, c, label, fsize, fg);
            }
        }
        _ => {}
    }
    img.half().resize(size, size)
}

fn ui_font(gfx: &Gfx) -> Option<Rc<fontdue::Font>> {
    FONT.with(|f| {
        if let Some(v) = f.borrow().as_ref() {
            return v.clone();
        }
        let v = gfx.font_path().and_then(|p| std::fs::read(p).ok()).and_then(|d| {
            fontdue::Font::from_bytes(d, fontdue::FontSettings { collection_index: 0, scale: 64.0, ..Default::default() }).ok()
        }).map(Rc::new);
        *f.borrow_mut() = Some(v.clone());
        v
    })
}

/// 画面のボタンのアイコンのテクスチャ（覚えておく）
pub fn ui_texture(gfx: &mut Gfx, name: &str, size: usize) -> Option<usize> {
    let key = (name.to_string(), size);
    if let Some(t) = UI_TEX.with(|m| m.borrow().get(&key).copied()) {
        return t;
    }
    let font = ui_font(gfx);
    let img = ui_image(name, size, font.as_deref());
    let t = gfx.tex_rgba(img.w as u32, img.h as u32, &img.px, false);
    UI_TEX.with(|m| m.borrow_mut().insert(key, t));
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn images() {
        let s = sphere(32, [1.0, 0.0, 0.0], None, 1.0, 0.25);
        assert!(s.get(16, 16)[3] > 200);
        assert_eq!(s.get(0, 0)[3], 0);
        let d = decal_image("thruster", "side", 64);
        assert_eq!((d.w, d.h), (64, 64));
        let u = ui_image("menu", 64, None);
        assert_eq!((u.w, u.h), (64, 64));
        assert!(u.px.chunks(4).any(|p| p[3] > 0));
    }
}
