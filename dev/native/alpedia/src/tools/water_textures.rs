//! 滝の絵を作る：sauce/textures/waterfall.png
//!
//!     alpedia-tools make-water-textures [--out <フォルダ>]
//!
//! 左半分（256×512）：落ちる水の筋（縦につなげても継ぎ目が出ない。シェーダーが下へ流す）。
//! 右半分（256×512）：しぶき（白いもや。滝つぼに置く）。乱数は numpy の default_rng(5) と同じ並び（毎回同じ絵）。

use std::f64::consts::PI;

use super::npnormal::normal;
use super::pilimg::Img;
use crate::util::nprand::Rng;

const W: usize = 256;
const H: usize = 512;

/// 縦の筋：横は細かいノイズ、縦はゆっくり変わる（上下でつながるように sin で）。画素は (r, g, b, a) の実数
fn streaks(rng: &mut Rng) -> Vec<[f64; 4]> {
    let (wf, hf) = (W as f64, H as f64);
    let mut a = vec![0.0f64; W * H];
    for _ in 0..90 {
        let cx = rng.uniform(0.0, wf);
        let wid = rng.uniform(1.5, 7.0);
        let amp = rng.uniform(0.3, 1.0);
        let ph = rng.uniform(0.0, 2.0 * PI);
        let k = rng.integers(1, 4) as f64; // 縦の周期（H の整数分の 1 でつながる）
        let col: Vec<f64> = (0..W)
            .map(|x| {
                let ax = (x as f64 - cx).abs();
                let dx = ax.min(wf - ax);
                {
                    let q = dx / wid;
                    amp * (-(q * q)).exp()
                }
            })
            .collect();
        for y in 0..H {
            let s = 0.55 + 0.45 * (y as f64 / hf * 2.0 * PI * k + ph).sin();
            for x in 0..W {
                a[y * W + x] += col[x] * s;
            }
        }
    }
    let m = a.iter().cloned().fold(f64::MIN, f64::max);
    let mut out = Vec::with_capacity(W * H);
    for y in 0..H {
        for x in 0..W {
            let mut v = a[y * W + x] / m;
            v = (0.25 + v * 0.9).clamp(0.0, 1.0);
            // 端（左右）は薄く
            let edge = (x.min(W - 1 - x)) as f64 / (wf * 0.12);
            v *= edge.clamp(0.0, 1.0);
            out.push([(0.86 + 0.14 * v) * 255.0, (0.92 + 0.08 * v) * 255.0, 1.0 * 255.0, v * 235.0]);
        }
    }
    out
}

/// しぶき（白いもや）
fn mist(rng: &mut Rng) -> Vec<[f64; 4]> {
    let (wf, hf) = (W as f64, H as f64);
    let mut px = vec![0.0f64; W * H];
    for _ in 0..60 {
        let cx = normal(rng, wf / 2.0, wf * 0.15);
        let cy = normal(rng, hf * 0.6, hf * 0.12);
        let r = rng.uniform(20.0, 60.0);
        for y in 0..H {
            for x in 0..W {
                px[y * W + x] += {
                    let (ex, ey) = (x as f64 - cx, y as f64 - cy);
                    (-((ex * ex + ey * ey) / (r * r))).exp()
                };
            }
        }
    }
    let m = px.iter().cloned().fold(f64::MIN, f64::max);
    let mut img = Img::new(W, H, [0, 0, 0, 0]);
    for (i, v) in px.iter().enumerate() {
        img.px[i][0] = ((v / m).clamp(0.0, 1.0) * 255.0) as u8;
    }
    let img = img.gaussian_blur(6.0);
    img.px
        .iter()
        .map(|p| {
            let a = p[0] as f32 / 255.0f32 * 0.85f32;
            [250.0, 250.0, 250.0, (a * 255.0f32) as f64]
        })
        .collect()
}

pub fn make_image() -> Img {
    let mut rng = Rng::new(5);
    let s = streaks(&mut rng);
    let m = mist(&mut rng);
    let mut out = Img::new(W * 2, H, [0; 4]);
    for y in 0..H {
        for x in 0..W {
            let a = s[y * W + x];
            let b = m[y * W + x];
            out.px[y * 2 * W + x] = a.map(|v| v as u8);
            out.px[y * 2 * W + W + x] = b.map(|v| v as u8);
        }
    }
    out
}

/// waterfall.png を作る。`--out <フォルダ>` で書く所を変えられる（既定は sauce/textures）
pub fn run(args: &[String]) -> Result<(), String> {
    let out = super::out_dir(args)?.unwrap_or_else(crate::util::paths::textures);
    std::fs::create_dir_all(&out).map_err(|e| format!("{} を作れません：{e}", out.display()))?;
    let im = make_image();
    let p = out.join("waterfall.png");
    im.save_png(&p)?;
    println!("{} ({}, {}, 4)", p.display(), im.h, im.w);
    Ok(())
}
