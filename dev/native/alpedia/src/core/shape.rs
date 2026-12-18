//! 構築物の「形」（担当：構築物）：ボクセルを球として扱い、結合したボクセルの間を埋める。
//! 形 = 芯（ボクセル中心の点・結合の線・2×2×2 で結合しているボクセル群の凸包の三角形）を半径 r でなぞった和集合。
//! 描画（ローポリのメッシュをボクセルの 8 頂点で変形）と当たり判定の両方で使う。
//!
//! メッシュは `ShapeMesh`（格子座標＝セル単位）。大きい構築物のメッシュは裏のスレッド（2 本）で作る：
//! `request_mesh` で頼み、`mesh_ready`・`cached_mesh` で受け取る。`mesh_for` はその場で作る。

use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex, OnceLock};

use crate::core::construct::{Cell, Construct, Csr, Topo, CORNER_BITS};
use crate::util::v3::{cross, sub, V3};
use crate::util::val::as_f64;

mod tables {
    include!("shape_tables.rs");
}
pub use tables::{HULL_START, HULL_TRIS};

/// 描画用のメッシュ（格子座標＝セル単位）
#[derive(Clone, Debug, Default)]
pub struct ShapeMesh {
    /// 頂点の元の位置（セル単位）
    pub rest: Vec<V3>,
    /// 三角形（頂点の番号）
    pub faces: Vec<[i64; 3]>,
    /// 頂点の持ち主のボクセル
    pub owner: Vec<usize>,
    /// 頂点ごとの、持ち主のボクセルの 8 頂点の重み（3 線形補間）
    pub w: Vec<[f64; 8]>,
    /// 頂点ごとの、持ち主のボクセルの 8 頂点の番号（構築物の pos の番号）
    pub vidx: Vec<[i64; 8]>,
    /// 三角形ごとの「閉じた空洞の方を向いている」（遠くからは描かない。A-14）
    pub inner: Vec<bool>,
    /// 作ったときの構築物の版
    pub version: u64,
    /// 平らなメッシュ（遠く用）か
    pub flat: bool,
}

/// メッシュを作るのに要る値の写し（裏のスレッドに渡す）
#[derive(Clone, Debug)]
pub struct MeshInput {
    pub cells: Vec<Cell>,
    pub kind: Vec<i64>,
    pub clear: Vec<bool>,
    pub open: Vec<bool>,
    /// ローターで別に動く部分の番号（ローターが無ければ None）
    pub part: Option<Vec<usize>>,
    /// ローターの (a, b)
    pub rotors: Vec<(usize, usize)>,
    /// 車輪 (ボクセル, 車軸 0..2)
    pub wheels: Vec<(usize, usize)>,
    pub topo: Topo,
    pub version: u64,
}

/// 2×2×2 の窓の中の結合成分 → 三角形 の表：(始まり (257,), 三角形 (m,3))
pub fn hull_table() -> (Vec<i64>, Vec<[i64; 3]>) {
    (HULL_START.iter().map(|x| *x as i64).collect(), HULL_TRIS.iter().map(|t| [t[0] as i64, t[1] as i64, t[2] as i64]).collect())
}

/// ブロックの種類の番号（素材ごと。機器は機器の種類ごと）。階段状の隙間を埋めるのは同じ種類どうしだけ
pub fn block_kinds(c: &Construct) -> Vec<i64> {
    let mut names: HashMap<(bool, &str), i64> = HashMap::new();
    let mut out = Vec::with_capacity(c.n());
    for (m, d) in c.mats.iter().zip(&c.devs) {
        let key = match d {
            Some(d) => (true, d.def.as_str()),
            None => (false, m.as_str()),
        };
        let n = names.len() as i64;
        out.push(*names.entry(key).or_insert(n));
    }
    out
}

/// ボクセルごとの「開いている扉」（形・当たり判定・気密から外す。A-14）
pub fn open_doors(c: &Construct) -> Vec<bool> {
    c.devs
        .iter()
        .map(|d| {
            let Some(d) = d else { return false };
            let Some(dd) = c.reg.get("devices", &d.def) else { return false };
            dd.get("type").and_then(|x| x.as_str()) == Some("door") && d.state.get("open").and_then(as_f64).unwrap_or(0.0) > 0.5
        })
        .collect()
}

/// 車輪（A-53）：(ボクセル, 車軸の向き 0..2)。ローターの先に付いた車輪の軸はローターの軸
pub fn wheel_axes(c: &Construct) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (i, d) in c.devs.iter().enumerate() {
        let Some(d) = d else { continue };
        if c.reg.get("devices", &d.def).and_then(|x| x.get("type")).and_then(|x| x.as_str()) == Some("wheel") {
            out.push((i, d.dir.min(5) / 2));
        }
    }
    for r in &c.rotors {
        for w in out.iter_mut() {
            if w.0 == r.b {
                w.1 = r.d.min(5) / 2;
            }
        }
    }
    out
}

/// ボクセルごとの「角ばった見た目にするか」（素材の facet）
pub fn facet_voxels(c: &Construct) -> Vec<bool> {
    c.mats
        .iter()
        .map(|m| c.reg.get("materials", m).and_then(|d| d.get("facet")).map_or(false, crate::util::val::truthy))
        .collect()
}

/// ボクセルごとの「透けるか」（素材の opacity が 1 未満。ガラスなど。機器は透けない）
pub fn clear_voxels(c: &Construct) -> Vec<bool> {
    c.mats
        .iter()
        .zip(&c.devs)
        .map(|(m, d)| {
            if d.is_some() {
                return false;
            }
            let op = match c.reg.mats.get(m) {
                Some(_) => c.reg.get("materials", m).and_then(|d| d.get("opacity")).and_then(as_f64).unwrap_or(1.0),
                None => 1.0,
            };
            op < 0.999
        })
        .collect()
}

/// 閉じた空洞（外とつながっていない空きマス）ごとのセル。
// 要る：機器の担当の airtight::find_cavities（同じ中身。できたらそちらを使う）
pub fn find_cavities(cells: &[Cell]) -> Vec<Vec<Cell>> {
    if cells.len() < 6 {
        return vec![];
    }
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for c in cells {
        for a in 0..3 {
            lo[a] = lo[a].min(c[a] - 1);
            hi[a] = hi[a].max(c[a] + 1);
        }
    }
    let dims = [(hi[0] - lo[0] + 1) as usize, (hi[1] - lo[1] + 1) as usize, (hi[2] - lo[2] + 1) as usize];
    let n = dims[0] * dims[1] * dims[2];
    if n > 4_000_000 {
        return vec![]; // 大きすぎる場合は省略
    }
    let idx = |x: usize, y: usize, z: usize| (x * dims[1] + y) * dims[2] + z;
    let mut solid = vec![false; n];
    for c in cells {
        solid[idx((c[0] - lo[0]) as usize, (c[1] - lo[1]) as usize, (c[2] - lo[2]) as usize)] = true;
    }
    let (lab, count) = crate::phys::geomx::label_empty(&solid, dims);
    if count <= 1 {
        return vec![];
    }
    let mut border = vec![false; count as usize + 1];
    let mut out: Vec<Vec<Cell>> = vec![vec![]; count as usize + 1];
    for x in 0..dims[0] {
        for y in 0..dims[1] {
            for z in 0..dims[2] {
                let k = lab[idx(x, y, z)];
                if k <= 0 {
                    continue;
                }
                if x == 0 || y == 0 || z == 0 || x == dims[0] - 1 || y == dims[1] - 1 || z == dims[2] - 1 {
                    border[k as usize] = true;
                }
                out[k as usize].push([x as i64 + lo[0], y as i64 + lo[1], z as i64 + lo[2]]);
            }
        }
    }
    out.into_iter().enumerate().filter(|(k, v)| *k > 0 && !border[*k] && !v.is_empty()).map(|(_, v)| v).collect()
}

/// 形を作る図形の一覧（点・線・三角形。ボクセル番号）。開いている扉は入れない
pub fn topology(c: &Construct) -> Topo {
    let pairs = |keys: &mut dyn Iterator<Item = &crate::core::construct::LinkKey>| -> Vec<[i64; 2]> {
        keys.filter_map(|k| Some([*c.index.get(&k.0)? as i64, *c.index.get(&k.1)? as i64])).collect()
    };
    let l = pairs(&mut c.links.iter());
    let e = pairs(&mut c.extras.keys());
    let kind = block_kinds(c);
    let (hs, ht) = hull_table();
    let (mut p, mut s, mut t) = match crate::phys::topology(&c.cells, &l, &e, &kind, &hs, &ht) {
        Ok(x) => x,
        Err(err) => {
            log::warn!(target: "construct", "形の芯を作れません（{}）：{}", c.name, err);
            ((0..c.n() as i64).collect(), vec![], vec![])
        }
    };
    // 開いている扉は形に入れない（見えない・通れる。A-14）
    let open = open_doors(c);
    if open.iter().any(|x| *x) {
        let o = |i: i64| open[i as usize];
        p.retain(|&i| !o(i));
        s.retain(|x| !o(x[0]) && !o(x[1]));
        t.retain(|x| !o(x[0]) && !o(x[1]) && !o(x[2]));
        // 開いた扉のセルをまたいで斜めに埋める三角形・線も外す（扉の穴の角をふさがない。A-24）
        let cells = &c.cells;
        let doors: HashSet<Cell> = cells.iter().zip(&open).filter(|(_, o)| **o).map(|(q, _)| *q).collect();
        let spans_door = |ids: &[i64]| -> bool {
            let mut lo = [i64::MAX; 3];
            let mut hi = [i64::MIN; 3];
            for &i in ids {
                for a in 0..3 {
                    lo[a] = lo[a].min(cells[i as usize][a]);
                    hi[a] = hi[a].max(cells[i as usize][a]);
                }
            }
            if (0..3).filter(|&a| hi[a] > lo[a]).count() < 2 {
                return false; // 軸に沿った線：扉をまたがない
            }
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        if doors.contains(&[x, y, z]) {
                            return true;
                        }
                    }
                }
            }
            false
        };
        s.retain(|x| !spans_door(x));
        t.retain(|x| !spans_door(x));
    }
    Topo {
        points: p.into_iter().map(|x| x as usize).collect(),
        segs: s.into_iter().map(|x| [x[0] as usize, x[1] as usize]).collect(),
        tris: t.into_iter().map(|x| [x[0] as usize, x[1] as usize, x[2] as usize]).collect(),
    }
}

/// 地面などとの当たり判定に使う球（半径 r）: 各ボクセル中心・結合の中点・三角形の重心。重み行列（P × ボクセル数）
pub fn collision_proxies(c: &Construct) -> Csr {
    let n = c.n();
    let t = &c.phys.topo;
    let (ns, nt) = (t.segs.len(), t.tris.len());
    let (mut rows, mut cols, mut vals) = (vec![], vec![], vec![]);
    for i in 0..n {
        rows.push(i);
        cols.push(i);
        vals.push(1.0);
    }
    for (q, s) in t.segs.iter().enumerate() {
        for k in 0..2 {
            rows.push(n + q);
            cols.push(s[k]);
            vals.push(0.5);
        }
    }
    for (q, tr) in t.tris.iter().enumerate() {
        for k in 0..3 {
            rows.push(n + ns + q);
            cols.push(tr[k]);
            vals.push(1.0 / 3.0);
        }
    }
    Csr::build(rows, cols, vals, (n + ns + nt, n))
}

/// 点 p から形（表面）への最短：(距離, 最近点, 近いボクセル番号)。距離は「芯からの距離 − r」
pub fn closest_on_shape(c: &mut Construct, p: V3, max_dist: f64) -> Option<(f64, V3, usize)> {
    if c.n() == 0 {
        return None;
    }
    let mut cen = c.centers_cached();
    // 開いた扉は通り抜けられる（形の線・三角形からは外れているので、ブロックの中心の点も遠くへ。A-24）
    for (i, o) in open_doors(c).iter().enumerate() {
        if *o {
            cen[i] = [1e12; 3];
        }
    }
    let t = &c.phys.topo;
    let (d, q, i) = crate::phys::closest_on_shape(&cen, &t.segs_i64(), &t.tris_i64(), p, max_dist, c.size).ok().flatten()?;
    Some((d, q, i.max(0) as usize))
}

/// 点（セル単位）が属するボクセル：そのセルのボクセル、無ければいちばん近いボクセル（allowed があればその中から）
pub fn owner_of(cells: &[Cell], centers: &[V3], p: &[V3], allowed: Option<&[bool]>) -> Vec<usize> {
    let map: HashMap<Cell, usize> = cells.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    let mut owner: Vec<i64> = p
        .iter()
        .map(|q| {
            let cell = [q[0].floor() as i64, q[1].floor() as i64, q[2].floor() as i64];
            match map.get(&cell) {
                Some(&i) if allowed.map(|a| a[i]).unwrap_or(true) => i as i64,
                _ => -1,
            }
        })
        .collect();
    let miss: Vec<usize> = (0..p.len()).filter(|&i| owner[i] < 0).collect();
    if !miss.is_empty() {
        let cand: Vec<usize> = match allowed {
            None => (0..centers.len()).collect(),
            Some(a) => (0..a.len()).filter(|&i| a[i]).collect(),
        };
        let cc: Vec<V3> = cand.iter().map(|&i| centers[i]).collect();
        let pp: Vec<V3> = miss.iter().map(|&i| p[i]).collect();
        let nn = crate::phys::nearest(&cc, &pp);
        for (q, &i) in miss.iter().enumerate() {
            owner[i] = if nn[q] >= 0 { cand[nn[q] as usize] as i64 } else { -1 };
        }
    }
    owner.into_iter().map(|x| x.max(0) as usize).collect()
}

/// 車輪の円盤（半径 1 マス・厚さ 1.04 マス。ブロックの真ん中が中心）をメッシュに足す。頂点の持ち主は車輪のボクセル
fn push_disks(cells: &[Cell], wheels: &[(usize, usize)], pall: &mut Vec<V3>, fall: &mut Vec<[i64; 3]>, oall: &mut Vec<usize>) -> usize {
    const N: usize = 20;
    let (rad, hw) = (1.0f64, 0.52f64);
    let before = fall.len();
    for &(i, a) in wheels {
        let q = cells[i];
        let cen = [q[0] as f64 + 0.5, q[1] as f64 + 0.5, q[2] as f64 + 0.5];
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        let base = pall.len() as i64;
        // 0..N：-a 側の縁、N..2N：+a 側の縁、2N：-a の真ん中、2N+1：+a の真ん中
        for side in [-hw, hw] {
            for k in 0..N {
                let t = std::f64::consts::TAU * k as f64 / N as f64;
                let mut p = cen;
                p[a] += side;
                p[u] += rad * t.cos();
                p[v] += rad * t.sin();
                pall.push(p);
                oall.push(i);
            }
        }
        for side in [-hw, hw] {
            let mut p = cen;
            p[a] += side;
            pall.push(p);
            oall.push(i);
        }
        let (n, cb, ct) = (N as i64, base + 2 * N as i64, base + 2 * N as i64 + 1);
        for k in 0..n {
            let k1 = (k + 1) % n;
            let (b0, b1, t0, t1) = (base + k, base + k1, base + n + k, base + n + k1);
            fall.push([ct, t0, t1]);
            fall.push([cb, b1, b0]);
            fall.push([b0, b1, t1]);
            fall.push([b0, t1, t0]);
        }
    }
    fall.len() - before
}

/// 頂点ごとの 3 線形補間の重みと、持ち主のボクセルの 8 頂点の番号
fn skin(cells: &[Cell], pall: &[V3], oall: &[usize]) -> (Vec<[f64; 8]>, Vec<[i64; 8]>) {
    let mut w = vec![[1.0f64; 8]; pall.len()];
    for (q, p) in pall.iter().enumerate() {
        let o = cells[oall[q]];
        let u = [p[0] - o[0] as f64, p[1] - o[1] as f64, p[2] - o[2] as f64];
        for k8 in 0..8 {
            let bits = CORNER_BITS[k8];
            for a in 0..3 {
                w[q][k8] *= if bits[a] > 0.0 { u[a] } else { 1.0 - u[a] };
            }
        }
    }
    let vidx = oall.iter().map(|o| std::array::from_fn(|k| (8 * o + k) as i64)).collect();
    (w, vidx)
}

impl MeshInput {
    /// 構築物から写す
    pub fn of(c: &Construct) -> MeshInput {
        let part = if c.rotors.is_empty() { None } else { Some(c.art_groups()) };
        MeshInput {
            cells: c.cells.clone(),
            kind: block_kinds(c),
            clear: clear_voxels(c),
            open: open_doors(c),
            part,
            rotors: c.rotors.iter().map(|r| (r.a, r.b)).collect(),
            wheels: wheel_axes(c),
            topo: c.phys.topo.clone(),
            version: c.version,
        }
    }

    fn part_of(&self, i: usize) -> usize {
        self.part.as_ref().map(|g| g[i]).unwrap_or(0)
    }

    fn closed_cells(&self) -> Vec<Cell> {
        self.cells.iter().zip(&self.open).filter(|(_, o)| !**o).map(|(q, _)| *q).collect()
    }

    /// 平らなメッシュ（A-15・A-16）：ブロックの外に出ている面だけを、同じ見た目・向き・内外・動く部分（ローター）ごとに大きな四角にまとめる。
    /// 遠くの構築物用。頂点はそれぞれ 1 つのボクセルの角に付ける。
    /// ガラスと透けないブロックの間は、透けないブロックの面だけ作る（ガラス越しに見える）。ガラスどうし・ガラスの裏には作らない
    pub fn flat_mesh(&self) -> Option<ShapeMesh> {
        let cells = &self.cells;
        if cells.is_empty() {
            return None;
        }
        let (kind, clear, open) = (&self.kind, &self.clear, &self.open);
        let part: Vec<usize> = (0..cells.len()).map(|i| self.part_of(i)).collect();
        let index: HashMap<Cell, usize> = cells.iter().enumerate().filter(|(i, _)| !open[*i]).map(|(i, q)| (*q, i)).collect();
        let cav: HashSet<Cell> = find_cavities(&self.closed_cells()).into_iter().flatten().collect();
        let mut lo = [i64::MAX; 3];
        let mut hi = [i64::MIN; 3];
        for q in cells {
            for a in 0..3 {
                lo[a] = lo[a].min(q[a]);
                hi[a] = hi[a].max(q[a]);
            }
        }
        let mut pall: Vec<V3> = vec![];
        let mut fall: Vec<[i64; 3]> = vec![];
        let mut oall: Vec<usize> = vec![];
        let mut inner: Vec<bool> = vec![];
        for ax in 0..3usize {
            let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
            let (nu, nv) = ((hi[u] - lo[u] + 1) as usize, (hi[v] - lo[v] + 1) as usize);
            for sgn in [1i64, -1] {
                for sl in lo[ax]..=hi[ax] {
                    // この面の層のマス：(見た目の番号 + 1, 内側か, ボクセル)。0 は面なし
                    let mut mask: Vec<(i64, bool, usize)> = vec![(0, false, 0); nu * nv];
                    let mut any = false;
                    for iu in 0..nu {
                        for iv in 0..nv {
                            let mut q = [0i64; 3];
                            q[ax] = sl;
                            q[u] = lo[u] + iu as i64;
                            q[v] = lo[v] + iv as i64;
                            let Some(&i) = index.get(&q) else { continue };
                            let mut nq = q;
                            nq[ax] += sgn;
                            let show = match index.get(&nq) {
                                None => true,
                                Some(&j) => part[i] != part[j] || (!clear[i] && clear[j]),
                            };
                            if show {
                                let inn = cav.contains(&nq);
                                // 見た目と動く部分の組を 1 つの番号に
                                mask[iu * nv + iv] = (((kind[i] + 1) << 16) | part[i] as i64, inn, i);
                                any = true;
                            }
                        }
                    }
                    if !any {
                        continue;
                    }
                    // まとめる（横に伸ばしてから縦に伸ばす）
                    let same = |a: &(i64, bool, usize), b: &(i64, bool, usize)| a.0 == b.0 && a.1 == b.1;
                    for iu in 0..nu {
                        let mut iv = 0;
                        while iv < nv {
                            let m0 = mask[iu * nv + iv];
                            if m0.0 == 0 {
                                iv += 1;
                                continue;
                            }
                            let mut w = 1;
                            while iv + w < nv && same(&mask[iu * nv + iv + w], &m0) {
                                w += 1;
                            }
                            let mut h = 1;
                            'grow: while iu + h < nu {
                                for k in 0..w {
                                    if !same(&mask[(iu + h) * nv + iv + k], &m0) {
                                        break 'grow;
                                    }
                                }
                                h += 1;
                            }
                            for a in 0..h {
                                for k in 0..w {
                                    mask[(iu + a) * nv + iv + k].0 = 0;
                                }
                            }
                            // 四角の 4 つの角（面の位置・u・v）と、その角に触れるボクセル
                            let plane = (sl + if sgn > 0 { 1 } else { 0 }) as f64;
                            let corners = [(iu, iv), (iu + h, iv), (iu + h, iv + w), (iu, iv + w)];
                            let base = pall.len() as i64;
                            for &(cu, cv) in &corners {
                                let mut p = [0.0; 3];
                                p[ax] = plane;
                                p[u] = (lo[u] + cu as i64) as f64;
                                p[v] = (lo[v] + cv as i64) as f64;
                                let ou = if cu > iu { cu - 1 } else { cu };
                                let ov = if cv > iv { cv - 1 } else { cv };
                                let mut q = [0i64; 3];
                                q[ax] = sl;
                                q[u] = lo[u] + ou as i64;
                                q[v] = lo[v] + ov as i64;
                                oall.push(*index.get(&q).unwrap_or(&m0.2));
                                pall.push(p);
                            }
                            // 外向き（+ax なら u→v の順で反時計回り）
                            let (t1, t2) = if sgn > 0 { ([0, 1, 2], [0, 2, 3]) } else { ([0, 2, 1], [0, 3, 2]) };
                            fall.push([base + t1[0], base + t1[1], base + t1[2]]);
                            fall.push([base + t2[0], base + t2[1], base + t2[2]]);
                            inner.push(m0.1);
                            inner.push(m0.1);
                            iv += w;
                        }
                    }
                }
            }
        }
        if pall.is_empty() {
            return None;
        }
        let nd = push_disks(cells, &self.wheels, &mut pall, &mut fall, &mut oall);
        inner.extend(std::iter::repeat(false).take(nd));
        let (w, vidx) = skin(cells, &pall, &oall);
        Some(ShapeMesh { rest: pall, faces: fall, owner: oall, w, vidx, inner, version: self.version, flat: true })
    }

    /// なめらかな（ローポリの）メッシュ。ブロックが無ければ None
    pub fn smooth_mesh(&self) -> Option<ShapeMesh> {
        let cells = &self.cells;
        let n = cells.len();
        if n == 0 {
            return None;
        }
        let topo = &self.topo;
        let centers: Vec<V3> = cells.iter().map(|q| [q[0] as f64 + 0.5, q[1] as f64 + 0.5, q[2] as f64 + 0.5]).collect();
        let rotor_gid = self.part.as_ref();
        // 透ける素材（ガラス）と透けない素材は 1 つの形にする（窓と壁が同じ面でつながる。A-17）。
        // 別の形に分けるのは、ローター（アクチュエーター）で別に動く部分だけ
        let clear = &self.clear;
        let open = &self.open;
        let part = |i: usize| rotor_gid.map(|g| g[i]).unwrap_or(0);
        let index: HashMap<Cell, usize> = cells.iter().enumerate().filter(|(i, _)| !open[*i]).map(|(i, q)| (*q, i)).collect();
        // (芯の頂点, 部分, 持ち主のブロック)。2×2×2 が全部埋まっている所は、中身の詰まった立方体 1 つの芯
        let mut cubes: HashSet<Cell> = HashSet::new();
        let mut prims: Vec<(Vec<V3>, usize, usize)> = vec![];
        for (i, q) in cells.iter().enumerate() {
            if open[i] {
                continue;
            }
            let full = (0..8).all(|k| {
                let o = [q[0] + (k & 1) as i64, q[1] + ((k >> 1) & 1) as i64, q[2] + ((k >> 2) & 1) as i64];
                matches!(index.get(&o), Some(&j) if part(j) == part(i))
            });
            if full {
                cubes.insert(*q);
            }
        }
        // 埋まった立方体は、となり合うものを大きな直方体にまとめる（和の形は同じ。芯が少ないほど速い）
        {
            let mut keys: Vec<Cell> = cubes.iter().copied().collect();
            keys.sort_unstable_by_key(|k| (k[2], k[1], k[0]));
            let pc = |k: &Cell| part(index[k]);
            let mut seen: HashSet<Cell> = HashSet::new();
            let free = |k: Cell, p: usize, seen: &HashSet<Cell>| cubes.contains(&k) && !seen.contains(&k) && pc(&k) == p;
            for k0 in keys {
                if seen.contains(&k0) {
                    continue;
                }
                let p = pc(&k0);
                let mut w = 1;
                while free([k0[0] + w, k0[1], k0[2]], p, &seen) {
                    w += 1;
                }
                let mut h = 1;
                while (0..w).all(|x| free([k0[0] + x, k0[1] + h, k0[2]], p, &seen)) {
                    h += 1;
                }
                let mut d = 1;
                while (0..w).all(|x| (0..h).all(|y| free([k0[0] + x, k0[1] + y, k0[2] + d], p, &seen))) {
                    d += 1;
                }
                for x in 0..w {
                    for y in 0..h {
                        for z in 0..d {
                            seen.insert([k0[0] + x, k0[1] + y, k0[2] + z]);
                        }
                    }
                }
                let mut kv = vec![];
                for z in [0, d] {
                    for y in [0, h] {
                        for x in [0, w] {
                            kv.push([(k0[0] + x) as f64 + 0.5, (k0[1] + y) as f64 + 0.5, (k0[2] + z) as f64 + 0.5]);
                        }
                    }
                }
                prims.push((kv, p, index[&k0]));
            }
        }
        // ブロックの集まりが、どれかの埋まった立方体に入っているか
        let in_cube = |ids: &[usize]| -> bool {
            let mut lo = [i64::MAX; 3];
            let mut hi = [i64::MIN; 3];
            for &j in ids {
                for a in 0..3 {
                    lo[a] = lo[a].min(cells[j][a]);
                    hi[a] = hi[a].max(cells[j][a]);
                }
            }
            let rng = |a: usize| (hi[a] - 1).max(lo[a] - 1)..=lo[a];
            for x in rng(0) {
                for y in rng(1) {
                    for z in rng(2) {
                        if hi[0] <= x + 1 && hi[1] <= y + 1 && hi[2] <= z + 1 && cubes.contains(&[x, y, z]) {
                            return true;
                        }
                    }
                }
            }
            false
        };
        let mut used = vec![false; n];
        let mut tri_edges: HashSet<(usize, usize)> = HashSet::new();
        // 軸に平らな 1×1 の正方形（4 つのブロック）を埋める三角形は、正方形にまとめ、さらに同じ平面でとなり合う正方形を長方形にまとめる
        type SqMap = HashMap<(usize, usize, i64), HashMap<(i64, i64), (u8, Vec<[usize; 3]>)>>;
        let mut squares: SqMap = HashMap::new();
        for t in &topo.tris {
            if part(t[0]) == part(t[1]) && part(t[0]) == part(t[2]) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    tri_edges.insert((a.min(b), a.max(b)));
                }
                for &j in t {
                    used[j] = true;
                }
                if in_cube(t) {
                    continue;
                }
                let q3 = [cells[t[0]], cells[t[1]], cells[t[2]]];
                let flat_ax = (0..3).find(|&a| q3[0][a] == q3[1][a] && q3[0][a] == q3[2][a]);
                let mut done = false;
                if let Some(ax) = flat_ax {
                    let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
                    let u0 = q3.iter().map(|q| q[u]).min().unwrap_or(0);
                    let v0 = q3.iter().map(|q| q[v]).min().unwrap_or(0);
                    if q3.iter().all(|q| q[u] - u0 <= 1 && q[v] - v0 <= 1) {
                        let e = squares.entry((part(t[0]), ax, q3[0][ax])).or_default().entry((u0, v0)).or_insert((0, vec![]));
                        for q in &q3 {
                            e.0 |= 1 << ((q[u] - u0) + 2 * (q[v] - v0));
                        }
                        e.1.push(*t);
                        done = true;
                    }
                }
                if !done {
                    prims.push((vec![centers[t[0]], centers[t[1]], centers[t[2]]], part(t[0]), t[0]));
                }
            }
        }
        // 4 つとも使われた正方形は長方形にまとめる。3 つだけの正方形は三角形のまま
        let mut sq_keys: Vec<(usize, usize, i64)> = squares.keys().copied().collect();
        sq_keys.sort_unstable();
        for key in sq_keys {
            let (p, ax, coord) = key;
            let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
            let m = &squares[&key];
            let cell_at = |a: i64, b: i64| -> Cell {
                let mut q = [0i64; 3];
                q[ax] = coord;
                q[u] = a;
                q[v] = b;
                q
            };
            let full: HashSet<(i64, i64)> = m.iter().filter(|(_, b)| b.0 == 15).map(|(k, _)| *k).collect();
            let mut ks: Vec<(i64, i64)> = full.iter().copied().collect();
            ks.sort_unstable_by_key(|k| (k.1, k.0));
            let mut seen: HashSet<(i64, i64)> = HashSet::new();
            for k0 in ks {
                if seen.contains(&k0) {
                    continue;
                }
                let mut w = 1;
                while full.contains(&(k0.0 + w, k0.1)) && !seen.contains(&(k0.0 + w, k0.1)) {
                    w += 1;
                }
                let mut h = 1;
                while (0..w).all(|x| full.contains(&(k0.0 + x, k0.1 + h)) && !seen.contains(&(k0.0 + x, k0.1 + h))) {
                    h += 1;
                }
                for x in 0..w {
                    for y in 0..h {
                        seen.insert((k0.0 + x, k0.1 + y));
                    }
                }
                let kv: Vec<V3> = [(0, 0), (w, 0), (w, h), (0, h)]
                    .iter()
                    .map(|(a, b)| {
                        let q = cell_at(k0.0 + a, k0.1 + b);
                        [q[0] as f64 + 0.5, q[1] as f64 + 0.5, q[2] as f64 + 0.5]
                    })
                    .collect();
                prims.push((kv, p, index[&cell_at(k0.0, k0.1)]));
            }
            let mut part_sq: Vec<&(u8, Vec<[usize; 3]>)> = m.values().filter(|x| x.0 != 15).collect();
            part_sq.sort_by_key(|x| x.1[0]);
            for (_, ts) in part_sq {
                for t in ts {
                    prims.push((vec![centers[t[0]], centers[t[1]], centers[t[2]]], p, t[0]));
                }
            }
        }
        for s in &topo.segs {
            if part(s[0]) == part(s[1]) {
                used[s[0]] = true;
                used[s[1]] = true;
                if !tri_edges.contains(&(s[0].min(s[1]), s[0].max(s[1]))) && !in_cube(s) {
                    prims.push((vec![centers[s[0]], centers[s[1]]], part(s[0]), s[0]));
                }
            }
        }
        for &p in &topo.points {
            if !used[p] && !in_cube(&[p]) {
                prims.push((vec![centers[p]], part(p), p));
            }
        }
        if let Some(g) = rotor_gid {
            // 回転ジョイント（アクチュエーター）や部分をまたぐ結合は、両側から真ん中まで伸ばして、つながった形を保つ
            let mut rotor_pairs: Vec<(usize, usize)> = vec![];
            for &(a, b) in &self.rotors {
                let key = (a.min(b), a.max(b));
                if !rotor_pairs.contains(&key) {
                    rotor_pairs.push(key);
                }
            }
            for s in &topo.segs {
                if g[s[0]] != g[s[1]] {
                    let key = (s[0].min(s[1]), s[0].max(s[1]));
                    if !rotor_pairs.contains(&key) {
                        rotor_pairs.push(key);
                    }
                }
            }
            for &(a, b) in &rotor_pairs {
                for (x, y) in [(a, b), (b, a)] {
                    if g[x] != g[y] {
                        let (cx, cy) = (centers[x], centers[y]);
                        prims.push((vec![cx, [(cx[0] + cy[0]) * 0.5, (cx[1] + cy[1]) * 0.5, (cx[2] + cy[2]) * 0.5]], g[x], x));
                    }
                }
            }
        }
        let geo: Vec<(Vec<V3>, usize)> = prims.iter().map(|(v, g, _)| (v.clone(), *g)).collect();
        // 軸の面はブロックの境より少し内側（0.485。となりの物やガラスの面と重ならないように）
        let out = crate::phys::polyu::union_mesh(&geo, 0.485);
        let mut pall: Vec<V3> = out.verts;
        let mut fall: Vec<[i64; 3]> = out.faces;
        let mut oall: Vec<usize> = out.vert_prim.iter().map(|&i| prims[i].2).collect();
        if pall.is_empty() || fall.is_empty() {
            return None;
        }
        // 三角形の持ち主は、重心のあるブロック。頂点はブロックごとに分ける（となりのブロックの色がにじまないように。A-18）
        {
            let idx: HashMap<Cell, usize> = cells.iter().enumerate().map(|(i, q)| (*q, i)).collect();
            let mut np: Vec<V3> = Vec::with_capacity(pall.len());
            let mut no: Vec<usize> = Vec::with_capacity(pall.len());
            let mut seen: HashMap<(i64, usize), i64> = HashMap::with_capacity(pall.len());
            for f in fall.iter_mut() {
                let (a, b, c3) = (pall[f[0] as usize], pall[f[1] as usize], pall[f[2] as usize]);
                let cc = [(a[0] + b[0] + c3[0]) / 3.0, (a[1] + b[1] + c3[1]) / 3.0, (a[2] + b[2] + c3[2]) / 3.0];
                let g = [cc[0].floor() as i64, cc[1].floor() as i64, cc[2].floor() as i64];
                let o0 = oall[f[0] as usize];
                let same_part = |o: usize| rotor_gid.map(|r| r[o] == r[o0]).unwrap_or(true);
                let own = match idx.get(&g) {
                    // ローターで別に動く部分の三角形は、その部分のブロックだけ（違う部分なら頂点の持ち主のまま）
                    Some(&o) if same_part(o) => o,
                    Some(_) => o0,
                    None => {
                        // 斜面を埋めた三角形（空いたマスの中）：重心にいちばん近いまわりのブロック（境がギザギザにならない。A-19）
                        let mut best = (f64::INFINITY, o0);
                        for dx in -1..=1 {
                            for dy in -1..=1 {
                                for dz in -1..=1 {
                                    if let Some(&o) = idx.get(&[g[0] + dx, g[1] + dy, g[2] + dz]) {
                                        let q = cells[o];
                                        let d2 = (q[0] as f64 + 0.5 - cc[0]).powi(2) + (q[1] as f64 + 0.5 - cc[1]).powi(2) + (q[2] as f64 + 0.5 - cc[2]).powi(2);
                                        if d2 < best.0 && same_part(o) {
                                            best = (d2, o);
                                        }
                                    }
                                }
                            }
                        }
                        best.1
                    }
                };
                for k in 0..3 {
                    let v = f[k];
                    let nv = *seen.entry((v, own)).or_insert_with(|| {
                        np.push(pall[v as usize]);
                        no.push(own);
                        np.len() as i64 - 1
                    });
                    f[k] = nv;
                }
            }
            pall = np;
            oall = no;
        }
        // ガラスと接した透けないブロックの面（形の中なのでできていない）：ブロックの境の平らな四角（ガラス越しに見える。A-17）
        if clear.iter().any(|x| *x) {
            for (i, q) in cells.iter().enumerate() {
                if clear[i] || open[i] {
                    continue;
                }
                for ax in 0..3usize {
                    for sgn in [1i64, -1] {
                        let mut nq = *q;
                        nq[ax] += sgn;
                        let Some(&j) = index.get(&nq) else { continue };
                        if !clear[j] || part(i) != part(j) {
                            continue;
                        }
                        let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
                        let plane = (q[ax] + if sgn > 0 { 1 } else { 0 }) as f64;
                        let base = pall.len() as i64;
                        // 少し内側に縮める（なめらかな表面はブロックの境より少し内側にあるので、はみ出さないように）
                        for (cu, cv) in [(0.03, 0.03), (0.97, 0.03), (0.97, 0.97), (0.03, 0.97)] {
                            let mut p = [0.0; 3];
                            p[ax] = plane;
                            p[u] = q[u] as f64 + cu;
                            p[v] = q[v] as f64 + cv;
                            pall.push(p);
                            oall.push(i);
                        }
                        let (t1, t2) = if sgn > 0 { ([0, 1, 2], [0, 2, 3]) } else { ([0, 2, 1], [0, 3, 2]) };
                        fall.push([base + t1[0], base + t1[1], base + t1[2]]);
                        fall.push([base + t2[0], base + t2[1], base + t2[2]]);
                    }
                }
            }
        }
        // 車輪の円盤（A-53）
        push_disks(cells, &self.wheels, &mut pall, &mut fall, &mut oall);
        let (w, vidx) = skin(cells, &pall, &oall);
        // 閉じた空洞（気密の空洞と同じ。開いた扉は空き）の方を向いた面：遠くからは描かない（A-14）
        let cav: HashSet<Cell> = find_cavities(&self.closed_cells()).into_iter().flatten().collect();
        let inner: Vec<bool> = if cav.is_empty() {
            vec![false; fall.len()]
        } else {
            fall.iter()
                .map(|f| {
                    let (a, b, c3) = (pall[f[0] as usize], pall[f[1] as usize], pall[f[2] as usize]);
                    let nn = cross(sub(b, a), sub(c3, a));
                    let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt();
                    if l < 1e-12 {
                        return false;
                    }
                    let q = [0, 1, 2].map(|k| (a[k] + b[k] + c3[k]) / 3.0 + nn[k] / l * 0.35);
                    cav.contains(&[q[0].floor() as i64, q[1].floor() as i64, q[2].floor() as i64])
                })
                .collect()
        };
        Some(ShapeMesh { rest: pall, faces: fall, owner: oall, w, vidx, inner, version: self.version, flat: false })
    }

    pub fn build(&self, smooth: bool) -> Option<ShapeMesh> {
        if smooth {
            self.smooth_mesh()
        } else {
            self.flat_mesh()
        }
    }
}

/// 形の表面メッシュを作る（格子座標＝セル単位）。smooth=false なら遠く用の平らなメッシュ。ブロックが無ければ None
pub fn build_mesh(c: &Construct, smooth: bool) -> Option<ShapeMesh> {
    MeshInput::of(c).build(smooth)
}

// ---------------------------------------------------------------- 裏での読み込み（大きい構築物のメッシュは別のスレッドで作る）

type Job = Box<dyn FnOnce() + Send + 'static>;

/// メッシュを作る裏のスレッド（2 本）に仕事を渡す口
fn pool() -> &'static Mutex<mpsc::Sender<Job>> {
    static POOL: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    POOL.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for k in 0..2 {
            let rx = rx.clone();
            let _ = std::thread::Builder::new().name(format!("mesh{}", k)).spawn(move || loop {
                let job = match rx.lock() {
                    Ok(r) => r.recv(),
                    Err(_) => return,
                };
                match job {
                    Ok(f) => f(),
                    Err(_) => return,
                }
            });
        }
        Mutex::new(tx)
    })
}

/// 空のメッシュ（ブロックが無い・作れなかった）
fn empty_mesh(version: u64, flat: bool) -> ShapeMesh {
    ShapeMesh { version, flat, ..Default::default() }
}

impl Construct {
    /// メッシュの鍵：(版, ボクセルの数, 扉の開け閉めの回数)
    pub fn mesh_key(&self) -> (u64, usize, u64) {
        (self.version, self.n(), self.door_ver)
    }
    /// 描き直しの目安：(版, 扉の開け閉めの回数)
    pub fn draw_ver(&self) -> (u64, u64) {
        (self.version, self.door_ver)
    }
    fn slot(smooth: bool) -> usize {
        if smooth {
            0
        } else {
            1
        }
    }
    /// 作ってあるメッシュ（形が変わっていなければ）。無ければ None。三角形が無いメッシュは「空」
    pub fn cached_mesh(&self, smooth: bool) -> Option<Arc<ShapeMesh>> {
        match &self.phys.mesh.cache[Self::slot(smooth)] {
            Some((k, m)) if *k == self.mesh_key() => Some(m.clone()),
            _ => None,
        }
    }
    pub fn mesh_ready(&self, smooth: bool) -> bool {
        self.cached_mesh(smooth).is_some()
    }
    /// メッシュを裏で作り始める（もう作ってある・作っている途中なら何もしない）。できていれば true
    pub fn request_mesh(&mut self, smooth: bool) -> bool {
        if self.mesh_ready(smooth) {
            return true;
        }
        let key = self.mesh_key();
        let s = Self::slot(smooth);
        if let Some((k, rx)) = &self.phys.mesh.jobs[s] {
            if *k == key {
                match rx.try_recv() {
                    Ok(m) => {
                        self.phys.mesh.jobs[s] = None;
                        self.phys.mesh.cache[s] = Some((key, m));
                        return true;
                    }
                    Err(mpsc::TryRecvError::Empty) => return false,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        // 作っている途中で失敗した：もう一度頼む
                        self.phys.mesh.jobs[s] = None;
                    }
                }
            }
        }
        let inp = MeshInput::of(self);
        let (tx, rx) = mpsc::channel();
        let job: Job = Box::new(move || {
            let m = inp.build(smooth).unwrap_or_else(|| empty_mesh(inp.version, !smooth));
            let _ = tx.send(Arc::new(m));
        });
        match pool().lock() {
            Ok(p) => {
                if p.send(job).is_err() {
                    log::warn!(target: "construct", "メッシュの裏のスレッドが止まっています");
                    return false;
                }
            }
            Err(_) => return false,
        }
        self.phys.mesh.jobs[s] = Some((key, rx));
        false
    }
    /// 描画用のメッシュ：作ってあればそれを、無ければ今作る
    pub fn mesh_for(&mut self, smooth: bool) -> Arc<ShapeMesh> {
        if let Some(m) = self.cached_mesh(smooth) {
            return m;
        }
        let m = Arc::new(build_mesh(self, smooth).unwrap_or_else(|| empty_mesh(self.version, !smooth)));
        self.phys.mesh.cache[Self::slot(smooth)] = Some((self.mesh_key(), m.clone()));
        m
    }
}
