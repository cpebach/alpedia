//! 構築物どうし（と、同じ構築物の結合していないボクセルどうし）の押し出し（world._voxel_collisions と同じ計算）。
//!
//! 形は「当たり判定の点」の球で近似する：ボクセル中心・結合の中点・三角形の重心（重み行列 W で作る）。
//! 同じ構築物の中はボクセル中心どうしだけ、別の構築物どうしは外枠が重なる組だけ調べる。

use std::collections::HashSet;

use crate::phys::pairs;

/// 構築物1つの、形が変わるまで変わらない値
pub struct Proxy {
    pub n: usize,                     // ボクセル数（当たり判定の点の最初の n 個がボクセル中心）
    pub size: f64,
    pub indptr: Vec<usize>,           // 重み行列 W（点 × ボクセル、CSR）
    pub indices: Vec<usize>,
    pub data: Vec<f64>,
    pub inv: Vec<f64>,                // 点ごとの質量の逆数（W × ボクセルの質量の逆数）
    pub links: HashSet<(usize, usize)>, // 結合しているボクセルの組（小さい番号, 大きい番号）
    pub mass: Vec<f64>,               // 頂点ごとの質量（速度の計算用）
}

impl Proxy {
    pub fn points(&self) -> usize {
        self.indptr.len() - 1
    }
}

/// 1回の計算に渡す構築物
pub struct Item<'a> {
    pub p: &'a Proxy,
    pub pos: &'a mut [f64],
    pub vel: &'a [f64],
    pub active: bool,
    pub rigid: bool,
    /// 当たり判定の点（先に計算してあれば。眠っている物はティックの間変わらない）
    pub pts: Option<&'a [f64]>,
    /// 押されても動かない（アンカーで固定）
    pub fixed: bool,
    /// 剛体：押し出しをその場でせず、接触点として返す（呼ぶ側が剛体としてまとめて解く。X-78）
    pub collect: bool,
}

/// 剛体の接触点：(頂点の番号, めり込みの深さ, 押し出す向き)
pub type Push = (usize, f64, [f64; 3]);

/// 結果：押し出されて起きる眠っていた構築物の番号、動いている物と触れているか、剛体のまま速くぶつかったか
pub struct Outcome {
    pub woke: Vec<usize>,
    pub touch: Vec<bool>,
    pub want_soft: Vec<bool>,
    /// 剛体（collect）の接触点
    pub push: Vec<Vec<Push>>,
    /// 触れた相手と合わせた重心の速度と、相手の中のいちばん速い所の差（重さの割合をかけた物）。いちばん速さの違う相手の分。
    /// 触れていなければ None
    pub with: Vec<Option<([f64; 3], f64)>>,
}

/// 眠っている物・拡張が動かす物も含めた、重さで平均した速度と、そこからのいちばん大きな差
fn motion(it: &Item) -> ([f64; 3], f64) {
    if it.vel.len() != it.pos.len() {
        return ([0.0; 3], 0.0);
    }
    let (mut v, mut m) = ([0.0; 3], 0.0);
    for (i, &mi) in it.p.mass.iter().enumerate() {
        for a in 0..3 {
            v[a] += it.vel[3 * i + a] * mi;
        }
        m += mi;
    }
    let v = if m > 0.0 { [v[0] / m, v[1] / m, v[2] / m] } else { [0.0; 3] };
    let far = it.vel.chunks_exact(3).map(|q| (0..3).map(|a| (q[a] - v[a]).powi(2)).sum::<f64>()).fold(0.0, f64::max);
    (v, far.sqrt())
}

fn velocity(it: &Item) -> [f64; 3] {
    if !it.active {
        return [0.0; 3];
    }
    let (mut v, mut m) = ([0.0; 3], 0.0);
    for (i, &mi) in it.p.mass.iter().enumerate() {
        for a in 0..3 {
            v[a] += it.vel[3 * i + a] * mi;
        }
        m += mi;
    }
    if m > 0.0 {
        [v[0] / m, v[1] / m, v[2] / m]
    } else {
        [0.0; 3]
    }
}

/// 当たり判定の点（W × ボクセル中心）
pub fn proxy_points_of(p: &Proxy, pos: &[f64]) -> Vec<f64> {
    let it = Item { p, pos: &mut pos.to_vec(), vel: &[], active: false, rigid: false, pts: None, fixed: false, collect: false };
    proxy_points(&it)
}

/// 外枠の中（r だけ広げた）にある点の番号と、その点
fn points_in(x: &[f64], lo: [f64; 3], hi: [f64; 3], r: f64) -> (Vec<usize>, Vec<f64>) {
    let mut idx = Vec::new();
    let mut sub = Vec::new();
    for (i, p) in x.chunks_exact(3).enumerate() {
        if (0..3).all(|a| p[a] >= lo[a] - r && p[a] <= hi[a] + r) {
            idx.push(i);
            sub.extend_from_slice(p);
        }
    }
    (idx, sub)
}

fn proxy_points(it: &Item) -> Vec<f64> {
    let p = it.p;
    let mut c = vec![0.0; 3 * p.n];
    for i in 0..p.n {
        for k in 0..8 {
            for a in 0..3 {
                c[3 * i + a] += it.pos[3 * (8 * i + k) + a];
            }
        }
        for a in 0..3 {
            c[3 * i + a] /= 8.0;
        }
    }
    let np_ = p.points();
    let mut x = vec![0.0; 3 * np_];
    for r in 0..np_ {
        for q in p.indptr[r]..p.indptr[r + 1] {
            let (j, w) = (p.indices[q], p.data[q]);
            for a in 0..3 {
                x[3 * r + a] += w * c[3 * j + a];
            }
        }
    }
    x
}

pub fn solve(items: &mut [Item], n_active: usize) -> Outcome {
    let nc = items.len();
    let mut out = Outcome { woke: Vec::new(), touch: vec![false; nc], want_soft: vec![false; nc], push: vec![Vec::new(); nc], with: vec![None; nc] };
    if n_active == 0 {
        return out;
    }
    // 動いている物がみな当たりを調べない物（レールの上の電車）なら、眠っている物の点も集めない（A-55）
    if items[..n_active].iter().all(|it| matches!(it.pts, Some(x) if x.is_empty())) {
        return out;
    }
    let pts: Vec<Vec<f64>> = items.iter().map(|it| match it.pts {
        Some(x) => x.to_vec(),
        None => proxy_points(it),
    }).collect();
    if pts.iter().map(|x| x.len() / 3).sum::<usize>() < 2 {
        return out;
    }
    // 近い点の組 (構築物 a, 点 a, 構築物 b, 点 b)
    let mut pr: Vec<(usize, usize, usize, usize)> = Vec::new();
    for k in 0..n_active {
        let n = items[k].p.n;
        if n > 1 && pts[k].len() >= 3 * n {
            for (i, j) in pairs::within_set(&pts[k][..3 * n], 0.92 * items[k].p.size) {
                pr.push((k, i, k, j));
            }
        }
    }
    let bbox: Vec<([f64; 3], [f64; 3])> = pts
        .iter()
        .map(|x| {
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for p in x.chunks_exact(3) {
                for a in 0..3 {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                }
            }
            (lo, hi)
        })
        .collect();
    for k1 in 0..nc {
        for k2 in k1 + 1..nc {
            if k1 >= n_active && k2 >= n_active {
                continue; // 眠っているものどうしは調べない
            }
            if pts[k1].is_empty() || pts[k2].is_empty() {
                continue;
            }
            let r = 0.46 * (items[k1].p.size + items[k2].p.size);
            let (l1, h1) = bbox[k1];
            let (l2, h2) = bbox[k2];
            if !(0..3).all(|a| l1[a] <= h2[a] + r && l2[a] <= h1[a] + r) {
                continue;
            }
            // 重なっている所の点だけで組を探す（大きな建物の全部の点を毎回調べない）
            let (lo, hi) = ([l1[0].max(l2[0]), l1[1].max(l2[1]), l1[2].max(l2[2])], [h1[0].min(h2[0]), h1[1].min(h2[1]), h1[2].min(h2[2])]);
            let (i1, s1) = points_in(&pts[k1], lo, hi, r);
            let (i2, s2) = points_in(&pts[k2], lo, hi, r);
            if i1.is_empty() || i2.is_empty() {
                continue;
            }
            for (i, j) in pairs::between_sets(&s1, &s2, r) {
                pr.push((k1, i1[i], k2, i2[j]));
            }
        }
    }
    // めり込んでいる組だけ（同じ構築物で結合しているボクセルどうしは除く）
    struct Hit {
        ka: usize,
        ia: usize,
        kb: usize,
        ib: usize,
        n: [f64; 3],
        pen: f64,
    }
    let mut hits: Vec<Hit> = Vec::new();
    for (ka, ia, kb, ib) in pr {
        let pa = &pts[ka][3 * ia..3 * ia + 3];
        let pb = &pts[kb][3 * ib..3 * ib + 3];
        let d = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let mind = 0.46 * (items[ka].p.size + items[kb].p.size);
        if !(dist < mind) {
            continue;
        }
        if ka == kb {
            let key = if ia < ib { (ia, ib) } else { (ib, ia) };
            if items[ka].p.links.contains(&key) {
                continue;
            }
        }
        let l = dist.max(1e-9);
        hits.push(Hit { ka, ia, kb, ib, n: [d[0] / l, d[1] / l, d[2] / l], pen: mind - dist });
    }
    if hits.is_empty() {
        return out;
    }
    // 別の構築物どうしの接触：動いている相手と触れている間は静止扱いにしない。
    // 剛体として動いている構築物が速くぶつかったら、ブロックごとの計算に戻す（壊れ方を残す）
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let vels: Vec<[f64; 3]> = items.iter().map(velocity).collect();
    let mut mo: std::collections::HashMap<usize, ([f64; 3], f64)> = Default::default();
    for h in &hits {
        if h.ka == h.kb || !seen.insert((h.ka, h.kb)) {
            continue;
        }
        let (va, vb) = (vels[h.ka], vels[h.kb]);
        let rel = ((va[0] - vb[0]).powi(2) + (va[1] - vb[1]).powi(2) + (va[2] - vb[2]).powi(2)).sqrt();
        for (s, o) in [(h.ka, h.kb), (h.kb, h.ka)] {
            let (vo, w) = *mo.entry(o).or_insert_with(|| motion(&items[o]));
            // 2 つの重心の動きから見る（相手から見ると、軽い物どうしがぶつかるたびに跳ね返って速くなって行く）
            let mass = |k: usize| items[k].p.mass.iter().sum::<f64>();
            let f = if items[o].fixed { 1.0 } else { mass(o) / (mass(s) + mass(o)).max(1e-9) };
            let vo = [0, 1, 2].map(|a| vels[s][a] + (vo[a] - vels[s][a]) * f);
            let w = w * f;
            let d2 = |u: [f64; 3]| (0..3).map(|a| (u[a] - vels[s][a]).powi(2)).sum::<f64>();
            if out.with[s].map_or(true, |(u, _)| d2(vo) > d2(u)) {
                out.with[s] = Some((vo, w));
            }
        }
        if rel > 0.05 {
            out.touch[h.ka] = true;
            out.touch[h.kb] = true;
        }
        if rel > 2.0 {
            for o in [h.ka, h.kb] {
                if items[o].rigid {
                    out.want_soft[o] = true;
                }
            }
        }
    }
    // 押し出す（点に重みを持つボクセルの8頂点を動かす）
    fn shift(it: &mut Item, prow: usize, v: [f64; 3]) {
        let p = it.p;
        for q in p.indptr[prow]..p.indptr[prow + 1] {
            let j = p.indices[q];
            for k in 0..8 {
                for a in 0..3 {
                    it.pos[3 * (8 * j + k) + a] += v[a];
                }
            }
        }
    }
    // 剛体として押す：接触点は、押される向きと反対の側にいちばん出ている頂点
    fn corner(it: &Item, prow: usize, n: [f64; 3]) -> usize {
        let j = it.p.indices[it.p.indptr[prow]];
        let along = |k: usize| (0..3).map(|a| it.pos[3 * (8 * j + k) + a] * n[a]).sum::<f64>();
        (0..8).min_by(|&a, &b| along(a).total_cmp(&along(b))).map_or(8 * j, |k| 8 * j + k)
    }
    let minv: Vec<f64> = items.iter().map(|it| 1.0 / it.p.mass.iter().sum::<f64>().max(1e-9)).collect();
    let mut woke = vec![false; nc];
    for h in &hits {
        if h.ka != h.kb {
            // 押し出す量を重さで分け、剛体の分は接触点として返す
            let w = |k: usize, i: usize| {
                let it = &items[k];
                if it.fixed || (k >= n_active && h.pen < 0.01 * it.p.size) { 0.0 } else if it.collect || it.rigid { minv[k] } else { it.p.inv[i] }
            };
            let (wa, wb) = (w(h.ka, h.ia), w(h.kb, h.ib));
            let ws = (wa + wb).max(1e-300);
            for (k, i, wk, s) in [(h.ka, h.ia, wa, -1.0), (h.kb, h.ib, wb, 1.0)] {
                if wk <= 0.0 {
                    continue;
                }
                let d = h.pen * wk / ws;
                let n = [h.n[0] * s, h.n[1] * s, h.n[2] * s];
                if items[k].collect {
                    let v = corner(&items[k], i, n);
                    out.push[k].push((v, d, n));
                } else {
                    shift(&mut items[k], i, [n[0] * d, n[1] * d, n[2] * d]);
                }
                if k >= n_active {
                    woke[k] = true;
                }
            }
            continue;
        }
        let corr = [h.n[0] * h.pen, h.n[1] * h.pen, h.n[2] * h.pen];
        let neg = [-corr[0], -corr[1], -corr[2]];
        let (wa, wb) = (items[h.ka].p.inv[h.ia], items[h.kb].p.inv[h.ib]);
        let ws = wa + wb;
        shift(&mut items[h.ka], h.ia, [neg[0] * wa / ws, neg[1] * wa / ws, neg[2] * wa / ws]);
        shift(&mut items[h.kb], h.ib, [corr[0] * wb / ws, corr[1] * wb / ws, corr[2] * wb / ws]);
    }
    out.woke = (0..nc).filter(|&k| woke[k]).collect();
    out
}
