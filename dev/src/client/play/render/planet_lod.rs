//! 描画：惑星の遠景の細かさを距離で変える（A-01。大きな惑星用）
//!
//! キューブスフィアの各面を四分木に分け、カメラに近い区画ほど細かくする（いちばん細かい区画は約 64 m 四方）。
//! 区画はそれぞれ (G+1)² の格子のメッシュ。隣の区画と細かさが違う所のすき間は、縁を下に垂らした「スカート」で隠す。
//! 足りない区画は 1 フレームに少しずつ作り（できるまでは親の区画を描く）、使う区画の組が変わったときだけまとめ直す。
//! 詳細な地表（TerrainPatch）の範囲の三角形は描かない（洞窟や穴を遠景が覆わないように）。
//!
//! メッシュは 2 つ（高速移動で止まらないように）：
//! - 外側：詳細な地表のまわりより外の区画。切り抜かないので、詳細な地表が動いても作り直さない。
//!   区画の組が変わったときのまとめ直しは別のスレッドで（できるまでは前のメッシュを描く）。
//! - 内側：詳細な地表のまわりの区画だけ。詳細な地表が動くたびに切り抜いてまとめ直す（小さいので軽い）。
//!   内側の範囲の中心は、詳細な地表が MOVE m 動いたときだけ動かす。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::core::planet::Planet;

use super::{ambient, cross, dot, shade_rs, sun};

/// 区画の格子の数
const G: usize = 16;
/// 区画の大きさ × この距離より近ければ分ける（遠くの地形を細かく描く距離の外の倍率。A-34・A-49）
pub const SPLIT_K: f64 = 2.4;
/// いちばん細かい区画の大きさの目安（m）
const LEAF_M: f64 = 64.0;
/// 1 フレームに作る区画の数（まとめて 1 回で地形を計算する）
const BATCH: usize = 3;
/// 外側のメッシュをまとめ直す間隔（フレーム）
const REASSEMBLE_EVERY: u32 = 12;
/// 内側のメッシュの範囲：詳細な地表の半幅 × 1.5 ＋ この値（m）
const REGION_PAD: f64 = 60.0;
/// 詳細な地表がこれだけ動いたら内側の範囲の中心を動かす（m）
const MOVE: f64 = 40.0;

/// 設定の「遠くの地形を細かく描く距離」の上限（m。A-49）
pub const MAX_FAR_DETAIL: f64 = 5000.0;
/// 遠くの地形を細かく描く距離の中では、区画の大きさを「距離 ÷ これ」までにする（A-49）。
/// 区画の数はこの値の 2 乗くらい（約 2000）で止まる。全部の区画を分ける倍率（split_k）を上げると、
/// 区画の数が距離の 2 乗で増え、2 km で 1 万 4 千を超えて重く、5 km では GPU のバッファーに入らなかった
const FAR_DIV: f64 = 25.0;

/// マスがこの大きさ（m）までの区画は、地面に開いたくり抜きの所を描かない
const CUT_CELL: f64 = 8.0;

pub type Mesh = (Vec<f32>, Vec<u32>);
type Frame = ([f64; 3], [f64; 3], [f64; 3], f64, f64);

type Key = (u8, u8, u32, u32);

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// 1 区画のメッシュ（惑星の中心からの位置）
pub struct Chunk {
    verts: Vec<f32>,
    tris: Vec<u32>,
    /// 中心の向きと、中心から角までの距離（m）
    dir: [f64; 3],
    rad: f64,
}

/// 外側のメッシュをまとめている途中の仕事：(スレッド, 区画の組, そのときの内側の組)
struct Job {
    handle: std::thread::JoinHandle<Mesh>,
    outer: Vec<Key>,
    inner: Vec<Key>,
}

#[derive(Default)]
pub struct Lod {
    radius: f64,
    max_level: u8,
    chunks: HashMap<Key, Arc<Chunk>>,
    /// 描いている外側の区画の組と、そのときの内側の組
    outer: Vec<Key>,
    outer_inner: Vec<Key>,
    /// 描いている内側の区画の組
    inner: Vec<Key>,
    frame_key: Vec<i64>,
    /// 内側の範囲の中心（惑星ローカルの単位ベクトル）と半径（m）
    anchor: Option<([f64; 3], f64)>,
    job: Option<Job>,
    since: u32,
    /// 区画の大きさ × この距離より近ければ分ける（SPLIT_K が基準。大きいほど遠くまで細かい）
    pub split_k: f64,
    /// 遠くの地形を細かく描く距離（m）：この中の区画は大きさ「距離 ÷ FAR_DIV」まで分ける（A-49）
    pub far_detail: f64,
    /// 調べる用：作った区画の累計・前のフレームに選んだ区画の数・足りない区画の数
    built: u64,
    n_sel: usize,
    n_missing: usize,
}

/// 面 f の (a, b)（-1〜1）の向き（tan で角度を均等に）
fn face_dir(f: u8, a: f64, b: f64) -> [f64; 3] {
    let (major, neg) = ((f / 2) as usize, f % 2 == 1);
    let ta = (a * std::f64::consts::FRAC_PI_4).tan();
    let tb = (b * std::f64::consts::FRAC_PI_4).tan();
    let mut d = [0.0; 3];
    d[major] = if neg { -1.0 } else { 1.0 };
    d[(major + 1) % 3] = ta;
    d[(major + 2) % 3] = tb;
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    [d[0] / n, d[1] / n, d[2] / n]
}

/// 四角の 4 つの角 (0,0)・(1,0)・(0,1)・(1,1) の重み
fn weights(a: f64, b: f64) -> [f64; 4] {
    [(1.0 - a) * (1.0 - b), a * (1.0 - b), (1.0 - a) * b, a * b]
}
fn blend(c: &[[f64; 3]; 4], a: f64, b: f64) -> [f64; 3] {
    let w = weights(a, b);
    [0, 1, 2].map(|k| (0..4).map(|q| c[q][k] * w[q]).sum())
}

fn node_range(k: Key) -> (f64, f64, f64) {
    let s = 2.0 / (1u32 << k.1) as f64;
    (-1.0 + k.2 as f64 * s, -1.0 + k.3 as f64 * s, s)
}

impl Lod {
    /// 調べる用：(覚えている区画, 選んだ区画, 外側の区画, 内側の区画, 作った区画の累計, 足りない区画)
    pub fn stats(&self) -> (usize, usize, usize, usize, u64, usize) {
        (self.chunks.len(), self.n_sel, self.outer.len(), self.inner.len(), self.built, self.n_missing)
    }

    pub fn new(radius: f64) -> Self {
        let face = std::f64::consts::FRAC_PI_2 * radius;
        let mut ml = 0u8;
        while ml < 14 && face / (1u32 << ml) as f64 > LEAF_M {
            ml += 1;
        }
        Lod { radius, max_level: ml, split_k: SPLIT_K, ..Default::default() }
    }

    /// 区画のメッシュを作る（高さと色は惑星の far_samples。法線は 1 マス外まで取って隣の区画とつながるように）
    /// 区画の格子の向き（1 マス外まで）
    fn dirs_of(k: Key) -> Vec<f64> {
        let (a0, b0, s) = node_range(k);
        let h = s / G as f64;
        let m = G + 3;
        let mut dirs = Vec::with_capacity(m * m * 3);
        for i in 0..m {
            for j in 0..m {
                let d = face_dir(k.0, a0 + (i as f64 - 1.0) * h, b0 + (j as f64 - 1.0) * h);
                dirs.extend_from_slice(&d);
            }
        }
        dirs
    }

    /// いくつかの区画をまとめて作る（高さ・色は 1 回の far_samples で。点が多いと地形の計算が並列になる）
    fn build_many(&mut self, planet: &Planet, keys: &[Key]) {
        if keys.is_empty() {
            return;
        }
        let per = (G + 3) * (G + 3);
        let mut all = Vec::with_capacity(keys.len() * per * 3);
        for &k in keys {
            all.extend(Self::dirs_of(k));
        }
        let dv: Vec<[f64; 3]> = all.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let (r, col) = planet.far_samples(&dv);
        for (n, &k) in keys.iter().enumerate() {
            let dirs = &all[n * per * 3..(n + 1) * per * 3];
            let rr = &r[n * per..(n + 1) * per];
            let cc: Vec<[f64; 3]> = col[n * per..(n + 1) * per].to_vec();
            let cut = self.cuts(planet, k, dirs, rr);
            let ch = self.build(k, dirs, rr, &cc, cut.as_deref());
            self.chunks.insert(k, Arc::new(ch));
            self.built += 1;
        }
    }

    /// くり抜き（駅・切り通し）が地面に開いている所（X-71）：マスごとに、4 × 4 に割った小さなマスのうち描かない物の印
    fn cuts(&self, planet: &Planet, k: Key, dirs: &[f64], r: &[f64]) -> Option<Vec<u16>> {
        let (a0, b0, s) = node_range(k);
        let size = s * std::f64::consts::FRAC_PI_4 * self.radius;
        if size / G as f64 > CUT_CELL {
            return None;
        }
        let cd = face_dir(k.0, a0 + s * 0.5, b0 + s * 0.5);
        let m = G + 3;
        let mid = r[(G / 2 + 1) * m + G / 2 + 1];
        let (lo, hi) = r.iter().fold((f64::MAX, f64::MIN), |x, y| (x.0.min(*y), x.1.max(*y)));
        if planet.bore_caps([cd[0] * mid, cd[1] * mid, cd[2] * mid], size + hi - lo).is_empty() {
            return None;
        }
        let p = |i: usize, j: usize| -> [f64; 3] { let q = (i + 1) * m + j + 1; [0, 1, 2].map(|a| dirs[q * 3 + a] * (r[q] - 0.6)) };
        let mut pts = Vec::with_capacity(G * G * 16);
        for i in 0..G {
            for j in 0..G {
                let c = [p(i, j), p(i + 1, j), p(i, j + 1), p(i + 1, j + 1)];
                for n in 0..16 {
                    pts.push(blend(&c, ((n / 4) as f64 + 0.5) / 4.0, ((n % 4) as f64 + 0.5) / 4.0));
                }
            }
        }
        let hit = planet.in_bores(&pts);
        hit.iter().any(|x| *x).then(|| hit.chunks_exact(16).map(|c| c.iter().enumerate().fold(0u16, |a, (n, x)| a | (*x as u16) << n)).collect())
    }

    fn build(&self, k: Key, dirs: &[f64], r: &[f64], col: &[[f64; 3]], cut: Option<&[u16]>) -> Chunk {
        let (_, _, s) = node_range(k);
        let m = G + 3;
        let p = |i: usize, j: usize| -> [f64; 3] {
            let q = i * m + j;
            let rr = r[q] - 0.6;
            [dirs[q * 3] * rr, dirs[q * 3 + 1] * rr, dirs[q * 3 + 2] * rr]
        };
        let (s_, amb) = (sun(), ambient());
        let n1 = G + 1;
        let cell = s * std::f64::consts::FRAC_PI_4 * self.radius / G as f64;
        let skirt = (cell * 2.0).max(3.0);
        let mut verts: Vec<f32> = Vec::with_capacity((n1 * n1 + 4 * n1) * 12);
        // 不透明さの所に高さ（m）、テクスチャの座標の所に地表に沿った横の位置（m ÷ 4）：崖の地層の縞（A-35。シェーダーの地形の描き方）
        let rad = self.radius;
        let push = |verts: &mut Vec<f32>, pos: [f64; 3], nrm: [f64; 3], c: [f64; 3]| {
            let sh = shade_rs(s_, amb, nrm, c);
            let h = (pos[0] * pos[0] + pos[1] * pos[1] + pos[2] * pos[2]).sqrt() + 0.6 - rad;
            let j = (pos[0] + pos[1] + pos[2]) * 0.25;
            verts.extend_from_slice(&[pos[0] as f32, pos[1] as f32, pos[2] as f32, nrm[0] as f32, nrm[1] as f32, nrm[2] as f32,
                                      sh[0] as f32, sh[1] as f32, sh[2] as f32, h as f32, j as f32, 0.0]);
        };
        let mut nrms = vec![[0.0; 3]; n1 * n1];
        for i in 0..n1 {
            for j in 0..n1 {
                let (gi, gj) = (i + 1, j + 1);
                let du = sub(p(gi + 1, gj), p(gi - 1, gj));
                let dv = sub(p(gi, gj + 1), p(gi, gj - 1));
                let mut nv = cross(du, dv);
                let q = gi * m + gj;
                let d = [dirs[q * 3], dirs[q * 3 + 1], dirs[q * 3 + 2]];
                let l = (nv[0] * nv[0] + nv[1] * nv[1] + nv[2] * nv[2]).sqrt().max(1e-12);
                nv = [nv[0] / l, nv[1] / l, nv[2] / l];
                if dot(nv, d) < 0.0 {
                    nv = [-nv[0], -nv[1], -nv[2]];
                }
                if dot(nv, d) < 0.2 {
                    nv = d;
                }
                nrms[i * n1 + j] = nv;
                push(&mut verts, p(gi, gj), nv, col[q]);
            }
        }
        let mut tris: Vec<u32> = Vec::with_capacity(G * G * 6 + 4 * G * 6);
        let id = |i: usize, j: usize| (i * n1 + j) as u32;
        for i in 0..G {
            for j in 0..G {
                let mask = cut.map_or(0, |c| c[i * G + j]);
                if mask == 0 {
                    tris.extend_from_slice(&[id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
                } else if mask != u16::MAX {
                    // 一部だけ開いている：4 × 4 に割って、開いた所を除く
                    let c = [id(i, j), id(i + 1, j), id(i, j + 1), id(i + 1, j + 1)].map(|q| q as usize * 12);
                    let base = (verts.len() / 12) as u32;
                    for n in 0..25 {
                        let w = weights((n / 5) as f64 / 4.0, (n % 5) as f64 / 4.0);
                        for a in 0..12 {
                            let x: f64 = (0..4).map(|q| verts[c[q] + a] as f64 * w[q]).sum();
                            verts.push(x as f32);
                        }
                    }
                    for n in (0..16u32).filter(|n| mask >> n & 1 == 0) {
                        let q = base + n / 4 * 5 + n % 4;
                        tris.extend_from_slice(&[q, q + 5, q + 6, q, q + 6, q + 1]);
                    }
                }
            }
        }
        // スカート：縁の頂点を下へ垂らした頂点と、縁との間の帯
        let edges: [Vec<(usize, usize)>; 4] = [
            (0..n1).map(|j| (0, j)).collect(),
            (0..n1).map(|j| (G, j)).collect(),
            (0..n1).map(|i| (i, 0)).collect(),
            (0..n1).map(|i| (i, G)).collect(),
        ];
        for (side, e) in edges.iter().enumerate() {
            let base = (verts.len() / 12) as u32;
            for &(i, j) in e {
                let q = (i + 1) * m + (j + 1);
                let d = [dirs[q * 3], dirs[q * 3 + 1], dirs[q * 3 + 2]];
                let pp = p(i + 1, j + 1);
                push(&mut verts, [pp[0] - d[0] * skirt, pp[1] - d[1] * skirt, pp[2] - d[2] * skirt], nrms[i * n1 + j], col[q]);
            }
            for t in 0..e.len() - 1 {
                // くり抜きが開いている所には垂らさない（線路の上に板が立つ。X-71）
                let (i, j) = [(0, t), (G - 1, t), (t, 0), (t, G - 1)][side];
                if cut.is_some_and(|c| c[i * G + j] != 0) {
                    continue;
                }
                let (a, b) = (id(e[t].0, e[t].1), id(e[t + 1].0, e[t + 1].1));
                let (sa, sb) = (base + t as u32, base + t as u32 + 1);
                // 両面から見えるように 2 向き
                tris.extend_from_slice(&[a, sa, sb, a, sb, b, a, sb, sa, a, b, sb]);
            }
        }
        let (a0, b0, _) = node_range(k);
        let cd = face_dir(k.0, a0 + s * 0.5, b0 + s * 0.5);
        let mut rad: f64 = 0.0;
        for (ca, cb) in [(0.0, 0.0), (s, 0.0), (0.0, s), (s, s)] {
            let q = face_dir(k.0, a0 + ca, b0 + cb);
            rad = rad.max(dot(q, cd).clamp(-1.0, 1.0).acos() * self.radius);
        }
        Chunk { verts, tris, dir: cd, rad }
    }

    /// 今のカメラ（惑星ローカルの位置 cam）で描く区画を選ぶ。足りない区画は集めて、まとめて作る（次のフレームから使う）。
    /// 戻り値：(描く区画, まだ足りない区画があるか)
    fn select(&mut self, planet: &Planet, cam: [f64; 3]) -> (Vec<Key>, bool) {
        let mut out = vec![];
        let mut stack: Vec<Key> = (0..6u8).map(|f| (f, 0u8, 0u32, 0u32)).collect();
        let roots: Vec<Key> = stack.iter().copied().filter(|k| !self.chunks.contains_key(k)).collect();
        self.build_many(planet, &roots);
        let mut missing: Vec<(f64, Key)> = vec![];
        while let Some(k) = stack.pop() {
            let (a0, b0, s) = node_range(k);
            let cd = face_dir(k.0, a0 + s * 0.5, b0 + s * 0.5);
            let cp = [cd[0] * self.radius, cd[1] * self.radius, cd[2] * self.radius];
            let size = s * std::f64::consts::FRAC_PI_4 * self.radius * 1.2;
            let d = norm(sub(cam, cp));
            if k.1 < self.max_level && (d < size * self.split_k || (d < self.far_detail && size > self.far_detail / FAR_DIV)) {
                let kids: Vec<Key> = (0..4u32).map(|c| (k.0, k.1 + 1, k.2 * 2 + c / 2, k.3 * 2 + c % 2)).collect();
                let lack: Vec<Key> = kids.iter().copied().filter(|c| !self.chunks.contains_key(c)).collect();
                if lack.is_empty() {
                    stack.extend(kids);
                    continue;
                }
                for c in lack {
                    missing.push((d, c));
                }
            }
            out.push(k);
        }
        // 近い区画から、1 フレームに BATCH 個まで（遠くまで細かく描く設定では、区画の数が距離に比例して増えるので多めに。A-49）
        missing.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let pending = !missing.is_empty();
        self.n_missing = missing.len();
        self.n_sel = out.len();
        let want: Vec<Key> = missing.iter().take(((BATCH as f64) * (self.far_detail / 360.0).max(1.0).sqrt()).ceil() as usize).map(|x| x.1).collect();
        self.build_many(planet, &want);
        out.sort_unstable();
        (out, pending)
    }

    /// 遠くなった区画を忘れる（作り直せるので、数が多いときだけ）。
    /// 描いている区画の子（4 つそろうまで親を描くので、作り終わった子は選ばれていない）も残す。
    /// 前は子を消していたので、細かい地形の範囲を広げて区画が 1500 を超えると、作った子を消しては作り直し続け、
    /// 止まっていても遠景が細かくなったり粗くなったりした（A-37）
    fn trim(&mut self, keep: &[Key]) {
        let mut ks: HashSet<Key> = keep.iter().copied().collect();
        for k in keep {
            for c in 0..4u32 {
                ks.insert((k.0, k.1 + 1, k.2 * 2 + c / 2, k.3 * 2 + c % 2));
            }
        }
        if self.chunks.len() < 1500.max(ks.len() * 2) {
            return;
        }
        self.chunks.retain(|k, _| k.1 <= 2 || ks.contains(k));
    }

    /// 区画をまとめて 1 つのメッシュに。frame（上・接線1・接線2・半径・半幅）の中の三角形は省く
    fn assemble(chunks: &[Arc<Chunk>], frame: Option<Frame>) -> Mesh {
        let mut v = vec![];
        let mut t = vec![];
        for c in chunks {
            let base = (v.len() / 12) as u32;
            v.extend_from_slice(&c.verts);
            let inside = |i: u32| -> bool {
                match frame {
                    None => false,
                    Some((up, t1, t2, r0, half)) => {
                        let q = &c.verts[i as usize * 12..i as usize * 12 + 3];
                        let q = [q[0] as f64, q[1] as f64, q[2] as f64];
                        let cc = dot(q, up);
                        cc > 0.0 && (dot(q, t1) * r0 / cc).abs() < half - 2.0 && (dot(q, t2) * r0 / cc).abs() < half - 2.0
                    }
                }
            };
            for tr in c.tris.chunks_exact(3) {
                if frame.is_some() && inside(tr[0]) && inside(tr[1]) && inside(tr[2]) {
                    continue;
                }
                t.extend_from_slice(&[base + tr[0], base + tr[1], base + tr[2]]);
            }
        }
        (v, t)
    }

    fn arcs(&self, keys: &[Key]) -> Vec<Arc<Chunk>> {
        keys.iter().filter_map(|k| self.chunks.get(k).cloned()).collect()
    }

    /// 毎フレーム：区画を選び直し、組か詳細な地表の範囲が変わったらメッシュを作り直す。
    /// 戻り値：(外側の新しいメッシュ, 内側の新しいメッシュ)（変わらない方は None）
    pub fn update(&mut self, planet: &Planet, cam: [f64; 3], frame: Option<Frame>) -> (Option<Mesh>, Option<Mesh>) {
        let (sel, _pending) = self.select(planet, cam);
        self.since += 1;
        // 内側の範囲（詳細な地表が MOVE m 動いたら中心を動かす）
        match frame {
            None => self.anchor = None,
            Some((up, _, _, _, half)) => {
                let reg = half * 1.5 + REGION_PAD;
                let moved = match self.anchor {
                    None => true,
                    Some((a, r)) => dot(a, up).clamp(-1.0, 1.0).acos() * self.radius > MOVE || (r - reg).abs() > 1.0,
                };
                if moved {
                    self.anchor = Some((up, reg));
                }
            }
        }
        let anchor = self.anchor;
        let radius = self.radius;
        let in_region = |c: &Chunk| -> bool {
            match anchor {
                None => false,
                Some((a, reg)) => dot(a, c.dir).clamp(-1.0, 1.0).acos() * radius - c.rad < reg,
            }
        };
        let (mut inner_new, mut outer_new) = (vec![], vec![]);
        for k in &sel {
            match self.chunks.get(k) {
                Some(c) if in_region(c) => inner_new.push(*k),
                Some(_) => outer_new.push(*k),
                None => {}
            }
        }
        // 外側：まとめ終わった仕事を受け取る
        let mut out_mesh = None;
        if self.job.as_ref().map(|j| j.handle.is_finished()).unwrap_or(false) {
            let j = self.job.take().unwrap();
            if let Ok(m) = j.handle.join() {
                out_mesh = Some(m);
                self.outer = j.outer;
                self.outer_inner = j.inner;
            }
        }
        // 外側：組が変わったら別のスレッドでまとめ直す。はじめの 1 回はここで
        if self.job.is_none() && (outer_new != self.outer || self.outer_inner != inner_new) {
            let first = self.outer.is_empty() && self.outer_inner.is_empty();
            // 送り直し（数 ms）が続かないように、間を REASSEMBLE_EVERY フレームあける（それまでは前のメッシュを描く）
            if first || self.since >= REASSEMBLE_EVERY {
                self.since = 0;
                let arcs = self.arcs(&outer_new);
                if first {
                    out_mesh = Some(Self::assemble(&arcs, None));
                    self.outer = outer_new.clone();
                    self.outer_inner = inner_new.clone();
                } else {
                    let handle = std::thread::spawn(move || Self::assemble(&arcs, None));
                    self.job = Some(Job { handle, outer: outer_new.clone(), inner: inner_new.clone() });
                }
            }
        }
        // 内側：今の内側の組。描いている外側がまだ前の組なら、そのときの内側の区画も描く（すき間ができないように）
        let mut inner = inner_new.clone();
        if self.outer_inner != inner_new {
            for k in &self.outer_inner {
                if !inner.contains(k) && self.chunks.contains_key(k) {
                    inner.push(*k);
                }
            }
        }
        inner.sort_unstable();
        let fk: Vec<i64> = match frame {
            None => vec![],
            Some((u, a, _, r0, h)) => [u[0], u[1], u[2], a[0], a[1], a[2], r0, h].iter().map(|x| (x * 1e4).round() as i64).collect(),
        };
        let mut in_mesh = None;
        if inner != self.inner || fk != self.frame_key {
            self.inner = inner;
            self.frame_key = fk;
            in_mesh = Some(Self::assemble(&self.arcs(&self.inner), frame));
        }
        let mut keep: Vec<Key> = sel;
        keep.extend(self.outer.iter().copied());
        keep.extend(self.outer_inner.iter().copied());
        keep.extend(self.inner.iter().copied());
        if let Some(j) = &self.job {
            keep.extend(j.outer.iter().copied());
            keep.extend(j.inner.iter().copied());
        }
        self.trim(&keep);
        (out_mesh, in_mesh)
    }
}
