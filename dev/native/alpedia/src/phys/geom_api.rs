//! 幾何の問い合わせ・形づくりの入り口（geomq.rs・geomx.rs・topo.rs・pairs.rs）と、坂の上限を守る道・値ノイズ。
//!
//! 点の並びは `[f64; 3]` の行、番号の組は `[i64; K]` の行。番号が範囲外なら Err。

use rayon::prelude::*;

use crate::phys::geomq;
use crate::phys::geomx;
use crate::phys::pairs;
use crate::phys::planet;
use crate::phys::topo;

fn idx_ok<const K: usize>(v: &[[i64; K]], n: usize) -> bool {
    v.iter().flatten().all(|&i| i >= 0 && (i as usize) < n)
}

/// 点 p から構築物の形（芯 = 点・線・三角形）への最短：(距離 − size/2, 最近点, ボクセル番号) か None（shape.closest_on_shape）
pub fn closest_on_shape(cen: &[[f64; 3]], segs: &[[i64; 2]], tris: &[[i64; 3]], p: [f64; 3], max_dist: f64, size: f64)
    -> Result<Option<(f64, [f64; 3], i64)>, String> {
    if !idx_ok(segs, cen.len()) || !idx_ok(tris, cen.len()) {
        return Err("closest_on_shape: 番号が範囲外です".into());
    }
    Ok(geomq::closest_on_shape(cen, segs, tris, p, max_dist, size).map(|(d, q, i)| (d - size * 0.5, q, i)))
}

/// 視線といちばん手前で交わるボクセル (t, 番号, 面) か None。frames：ボクセルごとのローカル軸（行が x, y, z）
pub fn voxel_raycast(cen: &[[f64; 3]], frames: &[[[f64; 3]; 3]], o: [f64; 3], d: [f64; 3], size: f64, max_dist: f64)
    -> Result<Option<(f64, i64, i64)>, String> {
    if frames.len() != cen.len() {
        return Err("voxel_raycast: frames の数が cen と違います".into());
    }
    Ok(geomq::voxel_raycast(cen, frames, o, d, size, max_dist))
}

/// 角の暗さ（render.block_ao）。p・n：調べる点と法線。gid・owner：同じ部分のブロックだけ数えるとき
/// （gid はセルごとの部分、owner は点ごとのセルの番号）
pub fn block_ao(cells: &[[i64; 3]], p: &[[f64; 3]], n: &[[f64; 3]], strength: f64, gid: Option<(&[i64], &[i64])>)
    -> Result<Vec<f64>, String> {
    if p.len() != n.len() {
        return Err("block_ao: p と n の数が合いません".into());
    }
    if let Some((g, o)) = gid {
        if g.len() != cells.len() || o.len() != p.len() || o.iter().any(|&x| x < 0 || x as usize >= g.len()) {
            return Err("block_ao: gid・owner の大きさが合いません".into());
        }
    }
    Ok(geomq::block_ao(cells, p, n, gid, strength))
}

/// レイと向き付きの箱の交差：(t, 箱の番号, 法線) か None。a：箱ごとの軸（行が軸）
pub fn ray_boxes(o: [f64; 3], d: [f64; 3], c: &[[f64; 3]], a: &[[[f64; 3]; 3]], e: &[[f64; 3]], max_t: f64)
    -> Result<Option<(f64, i64, [f64; 3])>, String> {
    if e.len() != c.len() || a.len() != c.len() {
        return Err("ray_boxes: 箱の配列の大きさが合いません".into());
    }
    Ok(geomq::ray_boxes(o, d, c, a, e, max_t))
}

/// OBJ の文字列 → (頂点, 三角形, 三角形ごとの素材名の番号, 素材名のリスト)
#[allow(clippy::type_complexity)]
pub fn obj_parse(text: &str) -> Result<(Vec<[f64; 3]>, Vec<[i64; 3]>, Vec<i64>, Vec<String>), String> {
    geomq::parse_obj(text)
}

/// 閉じたメッシュの内部のセル：(セル, そのセルを決めた三角形の番号)。n：各軸のセルの数
pub fn voxelize(verts: &[[f64; 3]], tris: &[[i64; 3]], size: f64, n: [i64; 3]) -> Result<(Vec<[i64; 3]>, Vec<usize>), String> {
    if !idx_ok(tris, verts.len()) {
        return Err("voxelize: 三角形の頂点の番号が範囲外です".into());
    }
    Ok(geomq::voxelize(verts, tris, size, n).into_iter().unzip())
}

/// 点の集合の中で、距離 r 以内の組 (i < j)。i, j の順に並ぶ
pub fn pairs_within(pts: &[[f64; 3]], r: f64) -> Vec<(usize, usize)> {
    pairs::within_set(pts.as_flattened(), r)
}

/// 2つの点の集合の間で、距離 r 以内の組 (A の番号, B の番号)
pub fn pairs_between(a: &[[f64; 3]], b: &[[f64; 3]], r: f64) -> Vec<(usize, usize)> {
    pairs::between_sets(a.as_flattened(), b.as_flattened(), r)
}

/// 坂の上限を守る道の重み（grade_path）。reach・earth は 0 で使わない
#[derive(Clone, Copy, Debug)]
pub struct GradeCost {
    /// 上り下り 1 m の重み
    pub climb: f64,
    /// 坂の上限を越えた上り下り 1 m の重み
    pub steep: f64,
    /// 坂の上限（上り下り ÷ 長さ）
    pub grade: f64,
    /// 見込みの倍率（1 で正しい最短、大きいほど速く雑）
    pub greed: f64,
    /// 長い 1 歩（およそ reach マス。32 方向くらい）も使う（3 以上で。A-41）
    pub reach: i64,
    /// 1 歩の真ん中の地面が両端を結ぶ線から earth m ずれると長さの重みが 2 倍（尾根越え・谷渡り。0 で無し）
    pub earth: f64,
}

/// 坂の上限を守る道（A-39。大都市圏 MOD の線路が、山の上の町から斜面・崖に沿って少しずつ下る）。
/// 格子 (nu, nv)（間隔 sp m。番号は i × nv + j）の高さ h・通る重みの倍率 extra（水・ほかの街。1 ならふつう）の上で、
/// s → t の一番安い道（点の番号）を A* で探す。
/// 1 歩（16 方向）の重み：長さ × extra ＋ climb × 上り下り ＋ steep × （上り下り − grade × 長さ）（正の所だけ）。
/// 見込み：greed × (max(まっすぐの長さ, 残りの高さ ÷ grade) ＋ climb × 残りの高さ)。届かなければ空
#[allow(clippy::too_many_arguments)]
pub fn grade_path(h: &[f64], extra: &[f64], nu: usize, nv: usize, sp: f64, s: usize, t: usize, cost: &GradeCost) -> Result<Vec<usize>, String> {
    use std::cmp::Ordering;
    use std::collections::BinaryHeap;
    let n = nu * nv;
    if h.len() != n || extra.len() != n || s >= n || t >= n {
        return Err("grade_path: 数が違います".into());
    }
    let GradeCost { climb, steep, grade, greed, reach, earth } = *cost;
    #[derive(PartialEq)]
    struct Q(f64, usize);
    impl Eq for Q {}
    impl PartialOrd for Q {
        fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
            Some(self.cmp(o))
        }
    }
    impl Ord for Q {
        fn cmp(&self, o: &Self) -> Ordering {
            o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal)
        }
    }
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let mut mv: Vec<(i64, i64)> = vec![(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1),
        (2, 1), (1, 2), (-1, 2), (-2, 1), (-2, -1), (-1, -2), (1, -2), (2, -1)];
    if reach >= 3 {
        let r = reach as f64;
        for di in -reach..=reach {
            for dj in -reach..=reach {
                let l = ((di * di + dj * dj) as f64).sqrt();
                if (l - r).abs() <= 0.5 && gcd(di.abs(), dj.abs()) == 1 {
                    mv.push((di, dj));
                }
            }
        }
    }
    let (ti, tj) = ((t / nv) as f64, (t % nv) as f64);
    let ht = h[t];
    let est = |k: usize| {
        let (i, j) = ((k / nv) as f64, (k % nv) as f64);
        let dz = (h[k] - ht).abs();
        greed * ((sp * ((i - ti).powi(2) + (j - tj).powi(2)).sqrt()).max(dz / grade) + climb * dz)
    };
    let mut dist = vec![f64::INFINITY; n];
    let mut prev = vec![usize::MAX; n];
    let mut done = vec![false; n];
    dist[s] = 0.0;
    let mut heap = BinaryHeap::new();
    heap.push(Q(est(s), s));
    while let Some(Q(_, k)) = heap.pop() {
        if k == t {
            break;
        }
        if done[k] {
            continue;
        }
        done[k] = true;
        let (i, j) = ((k / nv) as i64, (k % nv) as i64);
        for &(di, dj) in &mv {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= nu as i64 || b >= nv as i64 {
                continue;
            }
            let q = a as usize * nv + b as usize;
            let l = sp * ((di * di + dj * dj) as f64).sqrt();
            let dh = (h[q] - h[k]).abs();
            let mut c = l * extra[q] + climb * dh;
            if earth > 0.0 && (di.abs() > 1 || dj.abs() > 1) {
                // 1 歩の途中の地面（1/4・1/2・3/4 の所）が両端を結ぶ線からずれる量
                let mut dev = 0.0;
                for f in [0.25, 0.5, 0.75] {
                    let (mi, mj) = ((i as f64 + di as f64 * f).round() as usize, (j as f64 + dj as f64 * f).round() as usize);
                    dev += (h[mi * nv + mj] - (h[k] * (1.0 - f) + h[q] * f)).abs();
                }
                c += l * dev / 3.0 / earth;
            }
            let over = dh - grade * l;
            if over > 0.0 {
                c += steep * over;
            }
            let nd = dist[k] + c;
            if nd < dist[q] {
                dist[q] = nd;
                prev[q] = k;
                heap.push(Q(nd + est(q), q));
            }
        }
    }
    if s != t && prev[t] == usize::MAX {
        return Ok(vec![]);
    }
    let mut out = vec![t];
    let mut k = t;
    while k != s {
        k = prev[k];
        out.push(k);
    }
    out.reverse();
    Ok(out)
}

/// 等値面（Marching Cubes）：vol（dims、行優先で x が外側）の level の面。spacing：格子の間隔。戻り値 (頂点, 三角形)
#[allow(clippy::type_complexity)]
pub fn marching_cubes(vol: &[f32], dims: [usize; 3], level: f32, spacing: [f64; 3]) -> Result<(Vec<[f64; 3]>, Vec<[i64; 3]>), String> {
    if vol.len() != dims[0] * dims[1] * dims[2] {
        return Err("marching_cubes: vol の大きさが dims と違います".into());
    }
    Ok(geomx::marching_cubes(vol, dims, level, spacing))
}

/// 空いている所（solid が偽）を6近傍のつながりごとに番号付け（1 から。埋まった所は 0）。戻り値 (番号, 個数)
pub fn label_empty(solid: &[bool], dims: [usize; 3]) -> Result<(Vec<i32>, i32), String> {
    if solid.len() != dims[0] * dims[1] * dims[2] {
        return Err("label_empty: solid の大きさが dims と違います".into());
    }
    Ok(geomx::label_empty(solid, dims))
}

/// 点ごとに、いちばん近い候補の番号
pub fn nearest(cands: &[[f64; 3]], pts: &[[f64; 3]]) -> Vec<i64> {
    geomx::nearest(cands, pts)
}

/// 小さな点の集まりの凸包の三角形（外向き）
pub fn convex_hull(pts: &[[f64; 3]]) -> Vec<[i64; 3]> {
    geomx::convex_hull(pts)
}

/// 構築物の形の芯（点・線・三角形）。kind：セルごとの種類、hull_start (257)・hull_tris：窓の中の結合成分のビット → 三角形の表
/// （ビット b の三角形は hull_tris[hull_start[b]..hull_start[b+1]]）。戻り値 (点, 線, 三角形)
#[allow(clippy::type_complexity)]
pub fn topology(cells: &[[i64; 3]], links: &[[i64; 2]], extras: &[[i64; 2]], kind: &[i64], hull_start: &[i64], hull_tris: &[[i64; 3]])
    -> Result<(Vec<i64>, Vec<[i64; 2]>, Vec<[i64; 3]>), String> {
    let n = cells.len();
    let chk = |v: &[[i64; 2]]| -> Result<Vec<[usize; 2]>, String> {
        if !idx_ok(v, n) {
            return Err("topology: 番号が範囲の外です".into());
        }
        Ok(v.iter().map(|l| [l[0] as usize, l[1] as usize]).collect())
    };
    let l = chk(links)?;
    let e = chk(extras)?;
    if kind.len() != n || hull_start.len() != 257 {
        return Err("topology: 配列の大きさが合いません".into());
    }
    if hull_start.windows(2).any(|w| w[0] < 0 || w[1] < w[0]) || hull_start[256] as usize > hull_tris.len() || !idx_ok(hull_tris, 8) {
        return Err("topology: hull の表が合いません".into());
    }
    let hull: Vec<Vec<[usize; 3]>> = (0..256)
        .map(|b| hull_tris[hull_start[b] as usize..hull_start[b + 1] as usize].iter().map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect())
        .collect();
    Ok(topo::topology(cells, &l, &e, kind, &hull))
}

/// 形の距離場の芯 1つ
#[derive(Clone, Copy, Debug)]
pub enum SdfPrim {
    Point([f64; 3]),
    Seg([f64; 3], [f64; 3]),
    Tri([f64; 3], [f64; 3], [f64; 3]),
}

/// 形の距離場（芯からの距離 − r、格子は lo + 番号 / k）：dims・lo・k（1 セルの分割数）・r・m（芯ごとに調べる格子の幅）、
/// prims：芯（セル単位の座標）とそれぞれ角ばらせるか。戻り値 float32 (dims の積、行優先で x が外側)
pub fn shape_sdf(dims: [usize; 3], lo: [f64; 3], k: f64, r: f64, m: usize, prims: &[(SdfPrim, bool)]) -> Vec<f32> {
    let z = [0.0; 3];
    let ps: Vec<(u8, [[f64; 3]; 3], bool)> = prims
        .iter()
        .map(|&(p, f)| match p {
            SdfPrim::Point(a) => (0, [a, z, z], f),
            SdfPrim::Seg(a, b) => (1, [a, b, z], f),
            SdfPrim::Tri(a, b, c) => (2, [a, b, c], f),
        })
        .collect();
    topo::shape_sdf(dims, lo, k, r, m, &ps)
}

/// 頂点ごとの当たり判定の芯：(ctype (8n)：-1 内部・0 点・1 線・2 三角形, cidx (8n))。
/// pos (8n×3)、frames (n×9)：各ボクセルの軸（行）、cen：ボクセルの中心、segs・tris：topology の戻り値
#[allow(clippy::type_complexity)]
pub fn build_contacts(cells: &[[i64; 3]], pos: &[f64], frames: &[f64], cen: &[[f64; 3]], segs: &[[i64; 2]], tris: &[[i64; 3]])
    -> Result<(Vec<i64>, Vec<[i64; 3]>), String> {
    let n = cells.len();
    if pos.len() != n * 24 || frames.len() != n * 9 || cen.len() != n || !idx_ok(segs, n) || !idx_ok(tris, n) {
        return Err("build_contacts: 配列の大きさ・番号が合いません".into());
    }
    Ok(topo::contacts(cells, pos, frames, cen, segs, tris))
}

/// 値ノイズ（0..1）を点ごとに。octaves = 0 なら value_noise、1 以上なら fbm（planet と同じ式）
pub fn noise(p: &[[f64; 3]], seed: i64, octaves: i64) -> Vec<f64> {
    p.par_iter().map(|q| if octaves <= 0 { planet::value_noise(*q, seed) } else { planet::fbm(*q, seed, octaves) }).collect()
}
