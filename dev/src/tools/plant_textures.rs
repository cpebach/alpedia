//! 草・木の絵（平面の板に貼る。A-02）を作る：sauce/textures/plants.png
//!
//! ```text
//!     alpedia-tools make-plant-textures [--out <フォルダ>]
//! ```
//!
//! 4 列 × 4 段の絵（1 枚 256×512、背景は透明）。並びは描くときの SPRITES と同じ：
//! ```text
//!    0 草          1 花のある草      2 広葉樹        3 針葉樹
//!    4 ヤシ        5 サボテン        6 枯れた低木    7 雪の針葉樹
//!    8 シラカバ    9 熱帯の大木     10 シダ・低木   11 アシ（水辺）
//! ```
//!   12 岩の上の松 13 紅葉したカエデ 14 アカシア     15 砂丘の草
//! 2 倍の大きさで描いて縮める（縁がなめらかになる）。葉は何層にも重ね、上（光の来る方）ほど明るく、内側ほど暗くする。
//! 幹は丸みの陰と樹皮の筋。色は明るめ（描くときに気候の色を少し掛ける）。
//! 乱数（numpy の default_rng(7) と同じ並び）と描き方（Pillow 11 と同じ）は前の版と同じなので、前と同じ画素の絵ができる。

use std::f64::consts::PI;
use std::path::Path;

use super::pilimg::Img;
use crate::util::nprand::Rng;

const W: usize = 256; // 1 枚の大きさ（出来上がり）
const H: usize = 512;
const S: f64 = 2.0; // 描くときの倍率
const COLS: usize = 4;
const ROWS: usize = 4;
const WF: f64 = W as f64;
const HF: f64 = H as f64;

type Rgb = [f64; 3];

fn canvas() -> Img {
    Img::new(W * 2, H * 2, [0, 0, 0, 0])
}

fn clamp(c: [f64; 3]) -> [u8; 4] {
    // np.clip(v, 0, 255) を int に（0 に向けて切り捨て）
    [c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, 255]
}

/// 色 base を明るさ k 倍にし、少しずらす
fn shade(base: Rgb, k: f64, jitter: f64, rng: &mut Rng) -> [u8; 4] {
    let mut c = [0.0; 3];
    for i in 0..3 {
        c[i] = base[i] * k + rng.uniform(-jitter, jitter);
    }
    clamp(c)
}

/// numpy の linspace(a, b, n)
fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    let step = (b - a) / (n - 1) as f64;
    let mut v: Vec<f64> = (0..n).map(|i| i as f64 * step + a).collect();
    v[n - 1] = b;
    v
}

/// `rng.choice([-1, 1])`
fn pm1(rng: &mut Rng) -> f64 {
    if rng.integers(0, 2) == 0 {
        -1.0
    } else {
        1.0
    }
}

// ---------------------------------------------------------------------------
// 部品
// ---------------------------------------------------------------------------
struct Trunk {
    col: Rgb,
    segs: usize,
    lines: usize,
    curve: f64,
}

const TRUNK: Trunk = Trunk { col: [112.0, 84.0, 60.0], segs: 24, lines: 6, curve: 0.0 };

/// 幹：下 (x0, y0) から上 (x1, y1) へ。丸みの陰（左が明るく右が暗い）と樹皮の筋
#[allow(clippy::too_many_arguments)]
fn trunk(d: &mut Img, rng: &mut Rng, x0: f64, y0: f64, x1: f64, y1: f64, w0: f64, w1: f64, o: Trunk) {
    let segs = o.segs;
    let mut pts = vec![];
    for k in 0..=segs {
        let t = k as f64 / segs as f64;
        let x = x0 + (x1 - x0) * t + (t * PI).sin() * o.curve;
        let y = y0 + (y1 - y0) * t;
        let w = w0 + (w1 - w0) * t;
        pts.push((x, y, w));
    }
    let ss = linspace(-1.0, 1.0, 9);
    for p in pts.windows(2) {
        let ((xa, ya, wa), (xb, yb, wb)) = (p[0], p[1]);
        for &s in &ss {
            let k = 1.05 - 0.45 * (s + 1.0) / 2.0; // 左が明るい
            let c = shade(o.col, k, 6.0, rng);
            d.line(&[(xa + s * wa, ya), (xb + s * wb, yb)], c, 2.max((wa / 4.0) as i32));
        }
    }
    for _ in 0..o.lines {
        // 樹皮の筋
        let s = rng.uniform(-0.8, 0.8);
        let a = rng.uniform(0.0, 0.7);
        let b = (1.0f64).min(a + rng.uniform(0.1, 0.4));
        let (ka, kb) = ((a * segs as f64) as usize, (b * segs as f64) as usize);
        let line: Vec<(f64, f64)> = (ka..=kb).map(|k| (pts[k].0 + s * pts[k].2, pts[k].1)).collect();
        if line.len() > 1 {
            let c = shade(o.col, 0.55, 8.0, rng);
            d.line(&line, c, S as i32);
        }
    }
}

struct Leaf {
    leaf: (f64, f64),
    light: (f64, f64),
    elong: f64,
}

const LEAF: Leaf = Leaf { leaf: (14.0, 26.0), light: (-0.5, -0.8), elong: 1.6 };

/// 葉の塊：小さな葉（だ円）を n 枚。外ほど・光の来る方ほど明るく、内側・下は暗い
#[allow(clippy::too_many_arguments)]
fn leaf_cloud(d: &mut Img, rng: &mut Rng, cx: f64, cy: f64, rx: f64, ry: f64, n: usize, base: Rgb, o: Leaf) {
    let (lx, ly) = o.light;
    let mut items = Vec::with_capacity(n);
    for _ in 0..n {
        let a = rng.uniform(0.0, 2.0 * PI);
        let r = rng.uniform(0.0, 1.0).powf(0.55);
        let (x, y) = (cx + a.cos() * rx * r, cy + a.sin() * ry * r);
        items.push((r, x, y, a));
    }
    items.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(std::cmp::Ordering::Equal)); // 内側（暗い）から先に描く
    for (r, x, y, a) in items {
        let (nx, ny) = ((x - cx) / rx.max(1.0), (y - cy) / ry.max(1.0));
        let mut k = 0.55 + 0.35 * r + 0.3 * (0.0f64).max(-(nx * lx + ny * ly)) * r;
        k *= rng.uniform(0.9, 1.08);
        let c = shade(base, k, 10.0, rng);
        let l = rng.uniform(o.leaf.0, o.leaf.1) * S;
        let ang = a + rng.uniform(-0.8, 0.8);
        let (dx, dy) = (ang.cos() * l / 2.0, ang.sin() * l / 2.0);
        let w = l / o.elong / 2.0;
        let (px, py) = (-ang.sin() * w, ang.cos() * w);
        d.polygon(&[(x - dx, y - dy), (x + px, y + py), (x + dx, y + dy), (x - px, y - py)], c);
    }
}

/// 草の葉 1 枚：根元が太く先が細い、曲がった帯。根元は暗く先は明るい
#[allow(clippy::too_many_arguments)]
fn blade(d: &mut Img, x0: f64, y0: f64, h: f64, lean: f64, w: f64, base: Rgb, tip: Rgb) {
    let n = 10;
    let mut pl = vec![];
    let mut pr = vec![];
    for k in 0..=n {
        let t = k as f64 / n as f64;
        let x = x0 + lean * t * t;
        let y = y0 - h * t;
        let ww = w * (1.0 - t).powf(0.8);
        pl.push((x - ww, y));
        pr.push((x + ww, y));
    }
    for k in 0..n {
        let t = (k as f64 + 0.5) / n as f64;
        let c = clamp([0, 1, 2].map(|i| base[i] + (tip[i] - base[i]) * t));
        d.polygon(&[pl[k], pl[k + 1], pr[k + 1], pr[k]], c);
    }
}

// ---------------------------------------------------------------------------
// 絵
// ---------------------------------------------------------------------------
fn grass(rng: &mut Rng, flowers: bool, dry: bool) -> Img {
    let mut d = canvas();
    let (base, tip): (Rgb, Rgb) =
        if !dry { ([95.0, 120.0, 55.0], [205.0, 225.0, 140.0]) } else { ([150.0, 130.0, 70.0], [235.0, 215.0, 150.0]) };
    for _ in 0..70 {
        let x = rng.uniform(30.0, WF - 30.0) * S;
        let h = rng.uniform(0.25, 0.62) * HF * S;
        let lean = rng.uniform(-60.0, 60.0) * S;
        let w = rng.uniform(2.5, 5.0) * S;
        let b = base.map(|v| v * rng.uniform(0.85, 1.1));
        let t = tip.map(|v| v * rng.uniform(0.9, 1.05));
        blade(&mut d, x, HF * S - 2.0, h, lean, w, b, t);
    }
    if flowers {
        const COLORS: [[u8; 3]; 5] = [[250, 236, 120], [252, 252, 250], [240, 140, 190], [170, 150, 250], [250, 160, 80]];
        for _ in 0..12 {
            let x = rng.uniform(40.0, WF - 40.0) * S;
            let y = rng.uniform(0.45, 0.75) * HF * S;
            let c = COLORS[rng.integers(0, 5) as usize];
            let c = [c[0], c[1], c[2], 255];
            let r = rng.uniform(7.0, 11.0) * S;
            for k in 0..5 {
                let a = k as f64 / 5.0 * 2.0 * PI;
                d.ellipse(
                    [
                        x + a.cos() * r * 0.6 - r * 0.5,
                        y + a.sin() * r * 0.6 - r * 0.5,
                        x + a.cos() * r * 0.6 + r * 0.5,
                        y + a.sin() * r * 0.6 + r * 0.5,
                    ],
                    c,
                );
            }
            d.ellipse([x - r * 0.35, y - r * 0.35, x + r * 0.35, y + r * 0.35], [240, 190, 50, 255]);
        }
    }
    d
}

fn broadleaf(rng: &mut Rng, base: Rgb, size: f64) -> Img {
    let mut d = canvas();
    let cx = WF * S / 2.0;
    let tx = cx + rng.uniform(-10.0, 10.0) * S;
    let curve = rng.uniform(-12.0, 12.0) * S;
    trunk(&mut d, rng, cx, HF * S, tx, HF * S * 0.45, 14.0 * S * size, 7.0 * S * size, Trunk { curve, ..TRUNK });
    for _ in 0..4 {
        // 枝
        let y = HF * S * rng.uniform(0.45, 0.6);
        let sx = pm1(rng);
        let bx = cx + sx * rng.uniform(40.0, 80.0) * S;
        let by = y - rng.uniform(50.0, 90.0) * S;
        d.line(&[(cx, y), (bx, by)], [95, 70, 50, 255], 5 * S as i32);
    }
    for _ in 0..6 {
        // 葉の塊を何層か
        let cxx = cx + rng.uniform(-70.0, 70.0) * S * size;
        let cyy = HF * S * rng.uniform(0.22, 0.42);
        let rx = rng.uniform(55.0, 80.0) * S * size;
        let ry = rng.uniform(45.0, 70.0) * S * size;
        leaf_cloud(&mut d, rng, cxx, cyy, rx, ry, 520, base, LEAF);
    }
    d
}

fn conifer(rng: &mut Rng, snow: bool, base: Rgb) -> Img {
    let mut d = canvas();
    let cx = WF * S / 2.0;
    trunk(&mut d, rng, cx, HF * S, cx, HF * S * 0.12, 10.0 * S, 3.0 * S, Trunk { col: [100.0, 75.0, 55.0], ..TRUNK });
    let tiers = 14;
    for k in 0..tiers {
        let t = k as f64 / tiers as f64;
        let y = HF * S * (0.9 - 0.78 * t);
        let w = 105.0 * S * (1.0 - t).powf(0.95) + 8.0 * S;
        for _ in 0..((120.0 * (1.0 - t) + 30.0) as usize) {
            // 枝の葉（下へ垂れる針葉の束）
            let s = rng.uniform(-1.0, 1.0);
            let x = cx + s * w;
            let yy = y + s.abs() * 26.0 * S + rng.uniform(-6.0, 6.0) * S;
            let k_ = 0.55 + 0.45 * (1.0 - s.abs()) * 0.5 + if s < 0.0 { 0.25 } else { 0.0 };
            let c = shade(base, k_, 8.0, rng);
            let wd = (rng.uniform(3.0, 6.0) * S) as i32;
            d.line(&[(cx + s * w * 0.3, y), (x, yy)], c, wd);
        }
        if snow {
            for _ in 0..((40.0 * (1.0 - t) + 8.0) as usize) {
                let s = rng.uniform(-0.9, 0.9);
                let x = cx + s * w * 0.8;
                let yy = y + s.abs() * 18.0 * S - 6.0 * S;
                let r = rng.uniform(4.0, 9.0) * S;
                let c = shade([236.0, 242.0, 250.0], 1.0, 6.0, rng);
                d.ellipse([x - r, yy - r * 0.6, x + r, yy + r * 0.6], c);
            }
        }
    }
    d
}

fn palm(rng: &mut Rng) -> Img {
    let mut d = canvas();
    let x0 = WF * S / 2.0;
    let top = (x0 + rng.uniform(-30.0, 30.0) * S, HF * S * 0.2);
    trunk(
        &mut d,
        rng,
        x0,
        HF * S,
        top.0,
        top.1,
        12.0 * S,
        8.0 * S,
        Trunk { col: [140.0, 112.0, 80.0], curve: 40.0 * S, lines: 14, ..TRUNK },
    );
    let ss = linspace(0.0, 1.0, 18);
    for k in 0..11 {
        // 葉（羽状）
        let a = -PI / 2.0 + (k as f64 - 5.0) * 0.36 + rng.uniform(-0.1, 0.1);
        let l = rng.uniform(95.0, 125.0) * S;
        let mut prev = top;
        for &s in &ss[1..] {
            let x = top.0 + a.cos() * l * s;
            let y = top.1 + a.sin() * l * s + 70.0 * S * s * s;
            d.line(&[prev, (x, y)], [90, 120, 60, 255], 3 * S as i32);
            for side in [-1.0, 1.0] {
                let pa = a + side * 1.2 + 0.9 * s * side;
                let ll = 26.0 * S * (1.0 - s * 0.6);
                let c = shade([110.0, 160.0, 70.0], 0.8 + 0.3 * (1.0 - s), 10.0, rng);
                d.line(&[(x, y), (x + pa.cos() * ll, y + pa.sin() * ll + 10.0 * S)], c, 3 * S as i32);
            }
            prev = (x, y);
        }
    }
    d
}

fn cactus(rng: &mut Rng) -> Img {
    let mut d = canvas();
    let g: Rgb = [95.0, 145.0, 80.0];
    let cx = WF * S / 2.0;
    let column = |d: &mut Img, rng: &mut Rng, x0: f64, y0: f64, x1: f64, y1: f64, r: f64| {
        for s in linspace(-1.0, 1.0, 15) {
            let k = 1.1 - 0.5 * (s + 1.0) / 2.0;
            let c = shade(g, k, 5.0, rng);
            d.line(&[(x0 + s * r, y0), (x1 + s * r, y1)], c, (r / 5.0) as i32 + 2);
        }
        let c = shade(g, 1.0, 5.0, rng);
        d.ellipse([x1 - r, y1 - r, x1 + r, y1 + r], c);
        for s in linspace(-0.8, 0.8, 5) {
            // 稜
            let c = shade(g, 0.7, 4.0, rng);
            d.line(&[(x0 + s * r, y0), (x1 + s * r, y1)], c, S as i32);
        }
    };
    column(&mut d, rng, cx, HF * S, cx, HF * S * 0.25, 26.0 * S);
    column(&mut d, rng, cx - 80.0 * S, HF * S * 0.62, cx - 80.0 * S, HF * S * 0.38, 16.0 * S);
    let c = shade(g, 0.9, 5.0, rng);
    d.line(&[(cx - 80.0 * S, HF * S * 0.62), (cx, HF * S * 0.62)], c, 30 * S as i32);
    column(&mut d, rng, cx + 75.0 * S, HF * S * 0.5, cx + 75.0 * S, HF * S * 0.32, 15.0 * S);
    let c = shade(g, 0.9, 5.0, rng);
    d.line(&[(cx + 75.0 * S, HF * S * 0.5), (cx, HF * S * 0.5)], c, 28 * S as i32);
    d
}

#[allow(clippy::too_many_arguments)]
fn dry_branch(d: &mut Img, rng: &mut Rng, x: f64, y: f64, a: f64, ln: f64, w: f64, depth: i32) {
    let (x1, y1) = (x + a.cos() * ln, y - a.sin() * ln);
    let k = rng.uniform(0.8, 1.1);
    let c = shade([128.0, 104.0, 78.0], k, 6.0, rng);
    d.line(&[(x, y), (x1, y1)], c, (S as i32).max(w as i32));
    if depth > 0 {
        for da in [-0.55, 0.5] {
            let aa = a + da + rng.uniform(-0.25, 0.25);
            dry_branch(d, rng, x1, y1, aa, ln * 0.72, w * 0.7, depth - 1);
        }
    } else if rng.random() < 0.5 {
        let r = 3.0 * S;
        d.ellipse([x1 - r, y1 - r, x1 + r, y1 + r], [150, 140, 90, 255]);
    }
}

fn dry_bush(rng: &mut Rng) -> Img {
    let mut d = canvas();
    for a in [1.15, 1.4, 1.57, 1.75, 2.0] {
        dry_branch(&mut d, rng, WF * S / 2.0, HF * S, a, 70.0 * S, 9.0 * S, 5);
    }
    d
}

fn birch(rng: &mut Rng) -> Img {
    let mut d = canvas();
    let cx = WF * S / 2.0;
    trunk(
        &mut d,
        rng,
        cx,
        HF * S,
        cx + 8.0 * S,
        HF * S * 0.1,
        11.0 * S,
        5.0 * S,
        Trunk { col: [232.0, 230.0, 222.0], lines: 0, ..TRUNK },
    );
    for _ in 0..40 {
        // 白い樹皮の黒い斑
        let y = rng.uniform(0.15, 1.0) * HF * S;
        let x = cx + rng.uniform(-9.0, 9.0) * S;
        let wd = (rng.uniform(2.0, 4.0) * S) as i32;
        d.line(&[(x - 6.0 * S, y), (x + 6.0 * S, y)], [40, 40, 40, 255], wd);
    }
    for _ in 0..5 {
        let lx = cx + rng.uniform(-55.0, 55.0) * S;
        let ly = HF * S * rng.uniform(0.15, 0.45);
        leaf_cloud(&mut d, rng, lx, ly, 50.0 * S, 70.0 * S, 380, [150.0, 190.0, 85.0], Leaf { leaf: (10.0, 18.0), ..LEAF });
    }
    d
}

fn jungle(rng: &mut Rng) -> Img {
    let mut d = canvas();
    let cx = WF * S / 2.0;
    trunk(&mut d, rng, cx, HF * S, cx, HF * S * 0.3, 20.0 * S, 9.0 * S, Trunk { col: [120.0, 100.0, 75.0], ..TRUNK });
    for s in [-1.0, 1.0] {
        // 板根
        d.polygon(
            &[(cx + s * 12.0 * S, HF * S * 0.85), (cx + s * 55.0 * S, HF * S), (cx + s * 10.0 * S, HF * S)],
            [105, 85, 62, 255],
        );
    }
    for _ in 0..9 {
        let lx = cx + rng.uniform(-95.0, 95.0) * S;
        let ly = HF * S * rng.uniform(0.12, 0.33);
        let rx = rng.uniform(50.0, 75.0) * S;
        let ry = rng.uniform(35.0, 55.0) * S;
        leaf_cloud(&mut d, rng, lx, ly, rx, ry, 480, [70.0, 135.0, 55.0], Leaf { leaf: (16.0, 30.0), ..LEAF });
    }
    for _ in 0..6 {
        // つる
        let x = cx + rng.uniform(-80.0, 80.0) * S;
        let x2 = x + rng.uniform(-10.0, 10.0) * S;
        let y2 = HF * S * rng.uniform(0.5, 0.75);
        d.line(&[(x, HF * S * 0.3), (x2, y2)], [70, 110, 50, 255], 2 * S as i32);
    }
    d
}

fn fern(rng: &mut Rng) -> Img {
    let mut d = canvas();
    let cx = WF * S / 2.0;
    let ss = linspace(0.0, 1.0, 26);
    for k in 0..13 {
        let a = PI / 2.0 + (k as f64 - 6.0) * 0.2 + rng.uniform(-0.08, 0.08);
        let l = rng.uniform(0.5, 0.75) * HF * S;
        let mut prev = (cx, HF * S);
        for &s in &ss[1..] {
            let x = cx + a.cos() * l * s * 0.8;
            let y = HF * S - a.sin() * l * s + 80.0 * S * s * s;
            d.line(&[prev, (x, y)], [70, 110, 50, 255], 2 * S as i32);
            for side in [-1.0, 1.0] {
                let ll = 30.0 * S * (1.0 - s).powf(0.7);
                let pa = a + side * 1.3;
                let c = shade([95.0, 150.0, 70.0], 0.75 + 0.35 * s, 10.0, rng);
                d.line(&[(x, y), (x + pa.cos() * ll, y - pa.sin() * ll + 6.0 * S)], c, 3 * S as i32);
            }
            prev = (x, y);
        }
    }
    d
}

fn reeds(rng: &mut Rng) -> Img {
    let mut d = canvas();
    for _ in 0..40 {
        let x = rng.uniform(50.0, WF - 50.0) * S;
        let h = rng.uniform(0.55, 0.95) * HF * S;
        let lean = rng.uniform(-30.0, 30.0) * S;
        let w = rng.uniform(2.0, 3.5) * S;
        blade(&mut d, x, HF * S - 2.0, h, lean, w, [110.0, 125.0, 70.0], [190.0, 200.0, 130.0]);
    }
    for _ in 0..9 {
        // 穂
        let x = rng.uniform(60.0, WF - 60.0) * S;
        let y = rng.uniform(0.08, 0.35) * HF * S;
        let c = shade([120.0, 85.0, 55.0], 1.0, 10.0, rng);
        d.ellipse([x - 5.0 * S, y - 22.0 * S, x + 5.0 * S, y + 22.0 * S], c);
    }
    d
}

/// 岩の上の曲がった松（武陵源の石柱の上など）：幹が曲がり、平たい葉の段
fn crag_pine(rng: &mut Rng) -> Img {
    let mut d = canvas();
    let cx = WF * S / 2.0;
    trunk(
        &mut d,
        rng,
        cx,
        HF * S,
        cx + 50.0 * S,
        HF * S * 0.35,
        12.0 * S,
        6.0 * S,
        Trunk { col: [95.0, 72.0, 55.0], curve: -60.0 * S, ..TRUNK },
    );
    for k in 0..5 {
        let y = HF * S * (0.25 + k as f64 * 0.08);
        let x = cx + rng.uniform(-60.0, 70.0) * S;
        let rx = rng.uniform(55.0, 85.0) * S;
        leaf_cloud(&mut d, rng, x, y, rx, 22.0 * S, 300, [55.0, 100.0, 60.0], Leaf { leaf: (10.0, 18.0), elong: 2.4, ..LEAF });
    }
    d
}

fn acacia(rng: &mut Rng) -> Img {
    let mut d = canvas();
    let cx = WF * S / 2.0;
    trunk(&mut d, rng, cx, HF * S, cx, HF * S * 0.55, 11.0 * S, 7.0 * S, Trunk { col: [110.0, 88.0, 64.0], ..TRUNK });
    for s in [-1.0, 1.0] {
        d.line(&[(cx, HF * S * 0.55), (cx + s * 80.0 * S, HF * S * 0.33)], [105, 82, 60, 255], 8 * S as i32);
    }
    leaf_cloud(&mut d, rng, cx, HF * S * 0.3, 120.0 * S, 32.0 * S, 900, [120.0, 145.0, 70.0], Leaf { leaf: (8.0, 14.0), elong: 2.0, ..LEAF });
    d
}

/// 16 枚の絵を順に描く（乱数をこの順に使う）
fn sprite(k: usize, r: &mut Rng) -> Img {
    match k {
        0 => grass(r, false, false),
        1 => grass(r, true, false),
        2 => broadleaf(r, [110.0, 165.0, 75.0], 1.0),
        3 => conifer(r, false, [60.0, 112.0, 70.0]),
        4 => palm(r),
        5 => cactus(r),
        6 => dry_bush(r),
        7 => conifer(r, true, [60.0, 112.0, 70.0]),
        8 => birch(r),
        9 => jungle(r),
        10 => fern(r),
        11 => reeds(r),
        12 => crag_pine(r),
        13 => broadleaf(r, [205.0, 95.0, 45.0], 1.0), // 紅葉したカエデ
        14 => acacia(r),
        _ => grass(r, false, true), // 砂丘の草
    }
}

/// 絵を全部描いて 1 枚にまとめる
pub fn make_atlas() -> Img {
    let mut rng = Rng::new(7);
    let mut atlas = Img::new(W * COLS, H * ROWS, [0, 0, 0, 0]);
    for k in 0..COLS * ROWS {
        let im = sprite(k, &mut rng).resize_lanczos_rgba(W, H);
        atlas.paste(&im, (k % COLS) * W, (k / COLS) * H);
    }
    // 透明な所の色を近くの色で埋める（ミップマップで縁が黒くならないように）
    let n = atlas.w * atlas.h;
    let al: Vec<f32> = atlas.px.iter().map(|p| p[3] as f32 / 255.0f32).collect();
    let mut pre = Img::new(atlas.w, atlas.h, [0, 0, 0, 0]);
    let mut wa = Img::new(atlas.w, atlas.h, [0, 0, 0, 0]);
    for i in 0..n {
        let p = atlas.px[i];
        for c in 0..3 {
            pre.px[i][c] = (p[c] as f32 * al[i]) as u8;
        }
        wa.px[i][0] = (al[i] * 255.0f32) as u8;
    }
    let blur = pre.gaussian_blur(8.0);
    let wb = wa.gaussian_blur(8.0);
    for i in 0..n {
        if al[i] > 0.01f32 {
            continue;
        }
        let w = (wb.px[i][0] as f32 / 255.0f32).max(1e-3f32);
        for c in 0..3 {
            let f = blur.px[i][c] as f32 / w;
            atlas.px[i][c] = f.clamp(0.0, 255.0) as u8;
        }
    }
    atlas
}

/// plants.png を作る。`--out <フォルダ>` で書く所を変えられる（既定は sauce/textures）
pub fn run(args: &[String]) -> Result<(), String> {
    let out = super::out_dir(args)?.unwrap_or_else(crate::util::paths::textures);
    make(&out)
}

pub fn make(out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{} を作れません：{e}", out.display()))?;
    let atlas = make_atlas();
    let p = out.join("plants.png");
    atlas.save_png(&p)?;
    println!("{} ({}, {}, 4)", p.display(), atlas.h, atlas.w);
    Ok(())
}
