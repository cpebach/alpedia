//! 描画：草・木（A-02）。立体のモデルではなく、絵（sauce/textures/plants.png）を貼った板を十字に 2 枚組み合わせる。
//!
//! 置き場所は惑星ローカルの決まった格子（キューブの面ごとに、角度で等間隔）の中の乱数（格子の番号から作るので、いつも同じ所）。
//! 気候（気温・湿り気）で種類と数を決める（A-36：密林は背の高い木がぎっしり、砂漠はサボテン・枯れ木・アカシアがまばら、
//! 暖かい海辺はヤシ）。水の中・浜・掘った穴の中には生えない。
//! 草はプレイヤーのまわり GRASS_R m、木は TREE_R m。プレイヤーが動いたら作り直す（草は 6 m、木は 25 m ごと）。
//! 作り直しは別のスレッドで（高速移動で止まらないように）。できるまでは前のメッシュを描く。

use crate::core::flora::{board_axes, ss, Flora};
use crate::core::planet::Planet;

use super::{ambient, dot, shade_rs, sun};

/// 絵の並び：4 列 × 4 段（種類と大きさは core::flora::SPECIES）
const ATLAS_COLS: f64 = 4.0;
const ATLAS_ROWS: f64 = 4.0;
const GRASS_R: f64 = 70.0;
const TREE_R: f64 = 450.0;

type Mesh = (Vec<f32>, Vec<i64>);

/// 作るのに要る物（スレッドへ渡す）
#[derive(Clone)]
struct Ctx {
    flora: Flora,
    sun: [f64; 3],
    amb: f64,
}

#[derive(Default)]
pub struct Veg {
    grass_at: Option<[f64; 3]>,
    tree_at: Option<[f64; 3]>,
    version: i64,
    /// 作っている途中の層（草, 木）
    jobs: [Option<std::thread::JoinHandle<Mesh>>; 2],
    /// 作っている途中に惑星が変わった（終わったらもう一度作る）
    stale: [bool; 2],
}

impl Veg {
    /// 1 つの層のメッシュ（頂点 (N,12)・三角形）
    fn layer(cx: &Ctx, cam: [f64; 3], grass: bool) -> Mesh {
        let mut v: Vec<f32> = vec![];
        let mut t: Vec<i64> = vec![];
        for p in cx.flora.plants(cam, if grass { GRASS_R } else { TREE_R }, grass) {
            let (d, sp) = (p.dir, p.sp);
            let (w, hh) = p.size();
            let (e1, e2) = board_axes(d, p.rot); // 板の向き：上 = d、横 = 接線
            let r = p.r - 0.15;
            let base = [d[0] * r, d[1] * r, d[2] * r];
            // 色：気候で少し変える（乾いた所は黄色っぽく）、上からの光で明るさ
            let dry = ss(0.6, 0.15, p.wet);
            let tint = [1.0 + 0.15 * dry, 1.0, 1.0 - 0.35 * dry];
            let sh = shade_rs(cx.sun, cx.amb, d, [tint[0] * 0.95, tint[1] * 0.95, tint[2] * 0.95]);
            // 絵の段：画像の上の段が v の大きい方（v = 1 が画像の上）
            let (cw, ch) = (1.0 / ATLAS_COLS, 1.0 / ATLAS_ROWS);
            let (u0, vb) = ((sp as f64 % ATLAS_COLS) * cw, 1.0 - ((sp as f64 / ATLAS_COLS).floor() + 1.0) * ch);
            for e in [e1, e2] {
                let b = (v.len() / 12) as i64;
                let corners = [(-0.5, 0.0, u0, vb), (0.5, 0.0, u0 + cw, vb), (0.5, 1.0, u0 + cw, vb + ch), (-0.5, 1.0, u0, vb + ch)];
                for (sx, sy, u, vv) in corners {
                    let p = [base[0] + e[0] * sx * w + d[0] * sy * hh, base[1] + e[1] * sx * w + d[1] * sy * hh, base[2] + e[2] * sx * w + d[2] * sy * hh];
                    // 法線の長さ − 1 ＝ 風で揺れる割合（上の頂点だけ揺れる。シェーダーが使う）
                    let k = 1.0 + sy;
                    v.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, (d[0] * k) as f32, (d[1] * k) as f32, (d[2] * k) as f32,
                                          sh[0] as f32, sh[1] as f32, sh[2] as f32, 1.0, u as f32, vv as f32]);
                }
                t.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        }
        (v, t)
    }

    #[allow(clippy::type_complexity)]
    /// 毎フレーム：作り直す層があれば別のスレッドで作り始め、できた層を (草, 木) で返す（変わらない層は None）
    pub fn update(&mut self, planet: &Planet, cam: [f64; 3]) -> (Option<Mesh>, Option<Mesh>) {
        let r = planet.radius;
        let alt = dot(cam, cam).sqrt() - r;
        let ver = planet.version as i64 + ((planet.felled.len() as i64) << 32); // 木を切っても作り直す
        let changed = ver != self.version;
        self.version = ver;
        let far = |a: &Option<[f64; 3]>, lim: f64| match a {
            None => true,
            Some(p) => { let q = [cam[0] - p[0], cam[1] - p[1], cam[2] - p[2]]; dot(q, q).sqrt() > lim }
        };
        if alt > TREE_R + 200.0 {
            // 高い所：何も描かない（作っている途中の物は捨てる）
            self.jobs = [None, None];
            if self.tree_at.is_some() || self.grass_at.is_some() {
                self.tree_at = None;
                self.grass_at = None;
                return (Some((vec![], vec![])), Some((vec![], vec![])));
            }
            return (None, None);
        }
        let mut out: [Option<Mesh>; 2] = [None, None];
        let mut cx: Option<Ctx> = None;
        for i in 0..2 {
            let grass = i == 0;
            // 終わった仕事を受け取る
            if self.jobs[i].as_ref().map(|h| h.is_finished()).unwrap_or(false) {
                if let Ok(m) = self.jobs[i].take().unwrap().join() {
                    out[i] = Some(m);
                }
                if self.stale[i] {
                    // 作っている途中に惑星が変わった：もう一度作る
                    self.stale[i] = false;
                    if grass { self.grass_at = None } else { self.tree_at = None }
                }
            }
            if changed && self.jobs[i].is_some() {
                self.stale[i] = true;
            }
            let (at, lim) = if grass { (&self.grass_at, 6.0) } else { (&self.tree_at, 25.0) };
            if !(changed || far(at, lim)) || self.jobs[i].is_some() {
                continue;
            }
            if grass { self.grass_at = Some(cam) } else { self.tree_at = Some(cam) }
            if grass && alt >= GRASS_R {
                out[i] = Some((vec![], vec![]));
                continue;
            }
            if cx.is_none() {
                cx = Some(Ctx { flora: Flora::new(planet), sun: sun(), amb: ambient() });
            }
            let c = cx.clone().unwrap();
            self.jobs[i] = Some(std::thread::spawn(move || Self::layer(&c, cam, grass)));
        }
        let [g, tr] = out;
        (g, tr)
    }
}
