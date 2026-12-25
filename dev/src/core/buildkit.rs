//! ブロックで建物・船・飾りを組み立てる道具（シナリオ・場所の MOD が使う）。担当：惑星。
//!
//! `Kit` にセル（整数の (x, y, z)。+Y が上、+Z が前）ごとに素材・機器を置いていき、`voxels()` で構築物のボクセルの
//! リスト [(セル, 素材, 機器)] にする。あとから置いた物が前の物を上書きする。clear で消す。
//!
//! - 形：fill（詰まった箱）・shell（壁・床・天井だけの箱）・dome（半球）・ellipsoid（だ円体）・cylinder（円柱）
//! - 開口：door（壁に扉）・windows（壁の一部をガラスに）
//! - 家具：desk・chair・table・sofa・bed・shelf・console（表示つきのコンピューター）・planter・crates・light・battery・rug
//! - anchored(V)：足もとの下にアンカーを足す（動かない物）
//! - spawn(world, V, ...)：ワールドの姿勢に置く。spawn_on_map：地図の場所に置く。ensure(world, key, items)：無ければ作る（MOD 用）

use crate::core::paint::mats;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;

use crate::core::construct::{Cell, Construct, DevIn, Spawn, VoxelIn};
use crate::core::registry::Registry;
use crate::core::scenery::{box_sdf_min, Map, Scenery};
use crate::core::world::{NetRole, World};
use crate::util::v3::{self, M3, V3};
use crate::util::val::{json, obj_mut};
use crate::util::{Val, ValExt};

/// 構築物のボクセル 1 つ：(セル, 素材, 機器（{"def", "dir", "name", "state"}）か None)
pub type Vox = (Cell, String, Option<Val>);

const N6: [Cell; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// 機器の向き（dir）：+X 0, -X 1, +Y 2, -Y 3, +Z 4, -Z 5
pub fn facing(f: &str) -> Result<usize, String> {
    Ok(match f {
        "+x" => 0,
        "-x" => 1,
        "+y" => 2,
        "-y" => 3,
        "+z" => 4,
        "-z" => 5,
        _ => return Err(format!("向き {f} がありません")),
    })
}

/// 前の向き f → (横の向き, 前の向き)（セルの差）
pub fn axes(f: &str) -> Result<(Cell, Cell), String> {
    let fw: Cell = match f {
        "+z" => [0, 0, 1],
        "-z" => [0, 0, -1],
        "+x" => [1, 0, 0],
        "-x" => [-1, 0, 0],
        _ => return Err(format!("向き {f} がありません")),
    };
    let ax = if fw[0] != 0 { [fw[2], 0, -fw[0]] } else { [if fw[2] > 0 { 1 } else { -1 }, 0, 0] };
    Ok((ax, fw))
}

/// p + d × k（セル）
pub fn add(p: Cell, d: Cell, k: i64) -> Cell {
    [p[0] + d[0] * k, p[1] + d[1] * k, p[2] + d[2] * k]
}

/// int(min(a, b)) ..= int(max(a, b))
pub fn rng(a: f64, b: f64) -> std::ops::RangeInclusive<i64> {
    (a.min(b) as i64)..=(a.max(b) as i64)
}

fn inside(c: Cell, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> bool {
    let (x, y, z) = (c[0] as f64, c[1] as f64, c[2] as f64);
    x0.min(x1) <= x && x <= x0.max(x1) && y0.min(y1) <= y && y <= y0.max(y1) && z0.min(z1) <= z && z <= z0.max(z1)
}

/// アンカーの機器
pub fn anchor_dev() -> Val {
    json!({"def": "anchor", "dir": 2, "name": "アンカー"})
}

fn dev_is(d: &Option<Val>, names: &[&str]) -> bool {
    d.as_ref().map_or(false, |d| names.contains(&d.s("def", "")))
}

/// 床・天井の素材（shell）
#[derive(Clone, Debug)]
pub enum Side {
    /// 壁と同じ
    Wall,
    /// 作らない
    Skip,
    Mat(String),
}

/// ライトの指定（light）
#[derive(Clone, Debug, Default)]
pub struct LightOpt {
    /// 光の色
    pub color: Option<V3>,
    /// まとめて点ける名前
    pub group: Option<String>,
    /// 点滅の周期（秒。0 で無し）
    pub blink: f64,
    /// 消えた状態で置く
    pub off: bool,
    pub name: Option<String>,
}

/// セルごとに素材・機器を置いていく
#[derive(Clone, Debug, Default)]
pub struct Kit {
    /// セル → (素材, 機器)
    pub v: BTreeMap<Cell, (String, Option<Val>)>,
}

impl Kit {
    pub fn new() -> Kit {
        Kit::default()
    }
    pub fn len(&self) -> usize {
        self.v.len()
    }
    pub fn is_empty(&self) -> bool {
        self.v.is_empty()
    }
    fn set(&mut self, c: Cell, mat: &str, dev: Option<Val>) {
        let dev = dev.filter(crate::util::val::truthy);
        self.v.insert(c, (mat.to_string(), dev));
    }
    pub fn put(&mut self, x: i64, y: i64, z: i64, mat: &str, dev: Option<Val>) -> &mut Self {
        self.set([x, y, z], mat, dev);
        self
    }
    pub fn get(&self, x: i64, y: i64, z: i64) -> Option<&(String, Option<Val>)> {
        self.v.get(&[x, y, z])
    }
    pub fn clear(&mut self, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> &mut Self {
        self.v.retain(|c, _| !inside(*c, x0, y0, z0, x1, y1, z1));
        self
    }
    /// 両端を含む箱を詰める
    pub fn fill(&mut self, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64, mat: &str) -> &mut Self {
        for x in rng(x0, x1) {
            for y in rng(y0, y1) {
                for z in rng(z0, z1) {
                    self.set([x, y, z], mat, None);
                }
            }
        }
        self
    }
    /// 壁・床・天井だけの箱（中は空き）
    #[allow(clippy::too_many_arguments)]
    pub fn shell(&mut self, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64, wall: &str, floor: Side, roof: Side) -> &mut Self {
        let pick = |s: &Side| match s {
            Side::Mat(m) if !m.is_empty() => m.clone(),
            _ => wall.to_string(),
        };
        let (fl, rf) = (matches!(floor, Side::Skip), matches!(roof, Side::Skip));
        let (fm, rm) = (pick(&floor), pick(&roof));
        for x in rng(x0, x1) {
            for y in rng(y0, y1) {
                for z in rng(z0, z1) {
                    let (xf, yf, zf) = (x as f64, y as f64, z as f64);
                    let side = xf == x0 || xf == x1 || zf == z0 || zf == z1;
                    if yf == y0 && !fl {
                        self.set([x, y, z], &fm, None);
                    } else if yf == y1 && !rf {
                        self.set([x, y, z], &rm, None);
                    } else if side && y0 <= yf && yf <= y1 {
                        self.set([x, y, z], wall, None);
                    }
                }
            }
        }
        self
    }
    /// 範囲の中の今あるブロック（機器の無いもの）の素材を替える（only：その素材のものだけ）
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&mut self, mat: &str, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64, only: Option<&str>) -> &mut Self {
        for (c, (m, d)) in self.v.iter_mut() {
            if inside(*c, x0, y0, z0, x1, y1, z1) && d.is_none() && only.map_or(true, |o| m == o) {
                *m = mat.to_string();
            }
        }
        self
    }
    /// 壁に出入り口：範囲の今あるブロック（機器の無いもの）を扉にする（閉じている。E で開ける。A-51）
    pub fn door(&mut self, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> &mut Self {
        for (c, (m, d)) in self.v.iter_mut() {
            if inside(*c, x0, y0, z0, x1, y1, z1) && d.is_none() {
                *m = "steel".into();
                *d = Some(json!({"def": "door", "dir": 4}));
            }
        }
        self
    }
    /// 範囲の壁をガラスに（mat：None なら glass）
    #[allow(clippy::too_many_arguments)]
    pub fn windows(&mut self, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64, mat: Option<&str>) -> &mut Self {
        self.paint(mat.unwrap_or("glass"), x0, y0, z0, x1, y1, z1, None)
    }
    /// 半球の殻（中心 (cx, cy, cz)、半径 r セル）
    pub fn dome(&mut self, cx: f64, cy: f64, cz: f64, r: f64, mat: &str, thick: f64) -> &mut Self {
        let (cx, cy, cz) = (cx as i64, cy as i64, cz as i64);
        let rr = r.ceil() as i64;
        for x in -rr..=rr {
            for y in 0..=rr {
                for z in -rr..=rr {
                    let d = ((x * x + y * y + z * z) as f64).sqrt();
                    if r - thick <= d && d <= r {
                        self.set([cx + x, cy + y, cz + z], mat, None);
                    }
                }
            }
        }
        self
    }
    /// だ円体（半径 a・b・c セル。X・Y・Z の向き）。殻だけ（solid で詰める）。thick の既定は 1.2
    #[allow(clippy::too_many_arguments)]
    pub fn ellipsoid(&mut self, cx: f64, cy: f64, cz: f64, a: f64, b: f64, c: f64, mat: &str, thick: f64, solid: bool) -> &mut Self {
        let (cx, cy, cz) = (cx as i64, cy as i64, cz as i64);
        let (aa, bb, cc) = (a.ceil() as i64, b.ceil() as i64, c.ceil() as i64);
        for x in -aa..=aa {
            for y in -bb..=bb {
                for z in -cc..=cc {
                    let (xf, yf, zf) = (x as f64, y as f64, z as f64);
                    let q = (xf / a).powi(2) + (yf / b).powi(2) + (zf / c).powi(2);
                    if q > 1.0 {
                        continue;
                    }
                    if !solid {
                        let s = a.min(b).min(c);
                        let inner = (xf / (a - thick).max(0.5)).powi(2) + (yf / (b - thick).max(0.5)).powi(2) + (zf / (c - thick).max(0.5)).powi(2);
                        if inner <= 1.0 && s > thick {
                            continue;
                        }
                    }
                    self.set([cx + x, cy + y, cz + z], mat, None);
                }
            }
        }
        self
    }
    /// 円柱（底の中心 (cx, y0, cz)、半径 r、高さ h。hollow で中を空ける）
    #[allow(clippy::too_many_arguments)]
    pub fn cylinder(&mut self, cx: f64, y0: f64, cz: f64, r: f64, h: i64, mat: &str, hollow: bool) -> &mut Self {
        let (cx, y0, cz) = (cx as i64, y0 as i64, cz as i64);
        let rr = r.ceil() as i64;
        for x in -rr..=rr {
            for z in -rr..=rr {
                let d = (x as f64).hypot(z as f64);
                if d > r || (hollow && d < r - 1.0) {
                    continue;
                }
                for y in y0..y0 + h {
                    self.set([cx + x, y, cz + z], mat, None);
                }
            }
        }
        self
    }
    /// ほかの Kit を (dx, dy, dz) ずらして重ねる
    pub fn merge(&mut self, other: &Kit, dx: i64, dy: i64, dz: i64) -> &mut Self {
        for (k, md) in &other.v {
            self.v.insert([k[0] + dx, k[1] + dy, k[2] + dz], md.clone());
        }
        self
    }
    /// 構築物のボクセルのリスト [(セル, 素材, 機器)]（セルの順）
    pub fn voxels(&self) -> Vec<Vox> {
        self.v.iter().map(|(c, (m, d))| (*c, m.clone(), d.clone())).collect()
    }

    // --- 家具（向き：f は前の向き "+z"・"-z"・"+x"・"-x"） ---------------------
    /// 机：天板（横 w）と両端の脚（既定 f="+z", mat="wood", w=3）
    pub fn desk(&mut self, x: i64, y: i64, z: i64, f: &str, mat: &str, w: i64) -> Result<&mut Self, String> {
        let (ax, _) = axes(f)?;
        for k in 0..w {
            let p = add([x, y, z], ax, k);
            self.set([p[0], p[1] + 1, p[2]], mat, None);
        }
        for k in [0, w - 1] {
            self.set(add([x, y, z], ax, k), mat, None);
        }
        Ok(self)
    }
    /// 椅子：座面と背もたれ（f の向きに座る。既定 mat="aluminum#383b42"）
    pub fn chair(&mut self, x: i64, y: i64, z: i64, f: &str, mat: &str) -> Result<&mut Self, String> {
        let (_, fw) = axes(f)?;
        self.set([x, y, z], mat, None);
        let b = add([x, y, z], fw, -1);
        self.set([b[0], y + 1, b[2]], mat, None);
        Ok(self)
    }
    /// テーブル（既定 w=2, d=2, mat="wood"）
    pub fn table(&mut self, x: i64, y: i64, z: i64, w: i64, d: i64, mat: &str) -> &mut Self {
        for i in 0..w {
            for j in 0..d {
                self.set([x + i, y + 1, z + j], mat, None);
            }
        }
        self.set([x, y, z], mat, None);
        self.set([x + w - 1, y, z + d - 1], mat, None);
        self
    }
    /// ソファ（既定 w=3, mat="cloth#9e1f24"）
    pub fn sofa(&mut self, x: i64, y: i64, z: i64, f: &str, w: i64, mat: &str) -> Result<&mut Self, String> {
        let (ax, fw) = axes(f)?;
        for k in 0..w {
            let p = add([x, y, z], ax, k);
            self.set(p, mat, None);
            let b = add(p, fw, -1);
            self.set([b[0], y, b[2]], mat, None);
            self.set([b[0], y + 1, b[2]], mat, None);
        }
        Ok(self)
    }
    /// ベッド：1×3 の敷き布団と枕元の板（既定 mat="cloth", frame="wood"）
    pub fn bed(&mut self, x: i64, y: i64, z: i64, f: &str, mat: &str, frame: &str) -> Result<&mut Self, String> {
        let (_, fw) = axes(f)?;
        for k in 0..3 {
            self.set(add([x, y, z], fw, k), mat, None);
        }
        let h = add([x, y, z], fw, -1);
        self.set(h, frame, None);
        self.set([h[0], y + 1, h[2]], frame, None);
        Ok(self)
    }
    /// 棚：背板と、段ごとに品物（既定 w=3, h=4, mat="wood", goods=None）
    #[allow(clippy::too_many_arguments)]
    pub fn shelf(&mut self, x: i64, y: i64, z: i64, f: &str, w: i64, h: i64, mat: &str, goods: Option<&[&str]>) -> Result<&mut Self, String> {
        let goods: Vec<&str> = goods.map(|g| g.to_vec()).filter(|g| !g.is_empty()).unwrap_or_else(|| vec![mats::ALU_RED, mats::ALU_BLUE, mats::ALU_YELLOW, "cloth"]);
        let (ax, _) = axes(f)?;
        for k in 0..w {
            let p = add([x, y, z], ax, k);
            for j in 0..h {
                let m = if j % 2 == 0 { mat } else { goods[((k + j) as usize) % goods.len()] };
                self.set([p[0], y + j, p[2]], m, None);
            }
        }
        Ok(self)
    }
    /// 操作盤：台と、表示つきのコンピューター（f の向きに表示。既定 mat="aluminum#383b42", width=1.2, color=(0.6, 1.0, 0.8)）
    #[allow(clippy::too_many_arguments)]
    pub fn console(&mut self, x: i64, y: i64, z: i64, f: &str, text: &str, mat: &str, width: f64, color: V3) -> Result<&mut Self, String> {
        let face = facing(f)?;
        self.set([x, y, z], mat, None);
        let st = if text.is_empty() {
            json!({})
        } else {
            json!({"display": {"text": text, "face": face, "width": width, "color": [color[0], color[1], color[2]],
                               "background": [0.02, 0.05, 0.06, 0.92]}})
        };
        self.set([x, y + 1, z], "steel", Some(json!({"def": "computer", "dir": face, "name": "操作盤", "state": st})));
        Ok(self)
    }
    /// 植木鉢・畑：土の箱と、その上の植物（既定 w=2, d=1, h=2）
    pub fn planter(&mut self, x: i64, y: i64, z: i64, w: i64, d: i64, h: i64) -> &mut Self {
        for i in 0..w {
            for j in 0..d {
                self.set([x + i, y, z + j], "soil", None);
                for k in 1..h {
                    self.set([x + i, y + k, z + j], "plant", None);
                }
            }
        }
        self
    }
    /// 木箱を積む（既定 n=3, mat="wood"）
    pub fn crates(&mut self, x: i64, y: i64, z: i64, n: usize, mat: &str) -> &mut Self {
        let spots = [[0, 0, 0], [1, 0, 0], [0, 0, 1], [0, 1, 0], [1, 0, 1]];
        for d in spots.iter().take(n) {
            self.set([x + d[0], y + d[1], z + d[2]], mat, None);
        }
        self
    }
    /// ライト（電力で光るブロック）
    pub fn light(&mut self, x: i64, y: i64, z: i64, o: &LightOpt) -> &mut Self {
        let mut st = crate::util::Dict::new();
        st.insert("enabled".into(), Val::Bool(!o.off));
        if let Some(c) = o.color {
            st.insert("color".into(), json!([c[0], c[1], c[2]]));
        }
        if let Some(g) = o.group.as_ref().filter(|g| !g.is_empty()) {
            st.insert("group".into(), Val::String(g.clone()));
        }
        if o.blink != 0.0 {
            st.insert("blink".into(), json!(o.blink));
        }
        let name = o.name.clone().unwrap_or_else(|| "明かり".into());
        self.set([x, y, z], "glass", Some(json!({"def": "light", "dir": 2, "name": name, "state": Val::Object(st)})));
        self
    }
    /// 明かりなどの電源（満タンのバッテリー。既定 charge=2.0e7）
    pub fn battery(&mut self, x: i64, y: i64, z: i64, charge: f64) -> &mut Self {
        self.set([x, y, z], "steel", Some(json!({"def": "battery", "dir": 2, "name": "バッテリー", "state": {"charge": charge}})));
        self
    }
    /// じゅうたん（mat：None なら cloth#9e1f24）
    pub fn rug(&mut self, x0: f64, y: f64, z0: f64, x1: f64, z1: f64, mat: Option<&str>) -> &mut Self {
        self.fill(x0, y, z0, x1, y, z1, mat.unwrap_or(mats::CLOTH_RED))
    }
}

// ---------------------------------------------------------------------------
// アンカー
// ---------------------------------------------------------------------------

/// アクチュエーターに動かされない部分（どのアクチュエーターの出力の先でもない部分）のセル
pub fn root_cells(vox: &[Vox]) -> HashSet<Cell> {
    let cells: HashSet<Cell> = vox.iter().map(|v| v.0).collect();
    let mut outs: Vec<(Cell, Cell)> = Vec::new();
    for v in vox {
        if dev_is(&v.2, &["actuator", "piston", "hinge"]) {
            let d = v.2.as_ref().map_or(2, |d| d.i("dir", 2));
            let n = N6[d.rem_euclid(6) as usize];
            outs.retain(|x| x.0 != v.0);
            outs.push((v.0, add(v.0, n, 1)));
        }
    }
    let cut: HashSet<(Cell, Cell)> = outs.iter().flat_map(|&(a, b)| [(a, b), (b, a)]).collect();
    let list: Vec<Cell> = cells.iter().copied().collect();
    let idx: HashMap<Cell, usize> = list.iter().enumerate().map(|(k, c)| (*c, k)).collect();
    let mut parent: Vec<usize> = (0..list.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for (k, c) in list.iter().enumerate() {
        for n in N6 {
            let nb = add(*c, n, 1);
            if let Some(&j) = idx.get(&nb) {
                if !cut.contains(&(*c, nb)) {
                    let (a, b) = (find(&mut parent, k), find(&mut parent, j));
                    parent[a] = b;
                }
            }
        }
    }
    let driven: HashSet<usize> = outs.iter().filter_map(|(_, b)| idx.get(b).copied()).map(|j| find(&mut parent, j)).collect();
    let roots: Vec<usize> = (0..list.len()).map(|k| find(&mut parent, k)).collect();
    list.iter().enumerate().filter(|(k, _)| !driven.contains(&roots[*k])).map(|(_, c)| *c).collect()
}

/// 足もと（x, z）から、四隅にいちばん近い所と step おきの所
fn pick_corners(foot: &[(i64, i64)], step: i64) -> BTreeSet<(i64, i64)> {
    let x0 = foot.iter().map(|c| c.0).min().unwrap_or(0);
    let x1 = foot.iter().map(|c| c.0).max().unwrap_or(0);
    let z0 = foot.iter().map(|c| c.1).min().unwrap_or(0);
    let z1 = foot.iter().map(|c| c.1).max().unwrap_or(0);
    let step = step.max(1);
    let mut pick: BTreeSet<(i64, i64)> =
        foot.iter().copied().filter(|c| (c.0 - x0).rem_euclid(step) == 0 && (c.1 - z0).rem_euclid(step) == 0).collect();
    if foot.is_empty() {
        return pick;
    }
    for cx in [x0, x1] {
        for cz in [z0, z1] {
            // 四隅にいちばん近い所（同じ近さなら並びの最初）
            let mut best = foot[0];
            let mut bd = i64::MAX;
            for c in foot {
                let d = (c.0 - cx).pow(2) + (c.1 - cz).pow(2);
                if d < bd {
                    bd = d;
                    best = *c;
                }
            }
            pick.insert(best);
        }
    }
    pick
}

/// V の足もと（いちばん下の段で、アクチュエーターに動かされない部分）の下に置くアンカーのセル
pub fn anchor_cells(vox: &[Vox], step: i64) -> Vec<Cell> {
    let root = root_cells(vox);
    let Some(y0) = root.iter().map(|c| c[1]).min() else { return vec![] };
    let mut foot: Vec<Cell> = root.iter().copied().filter(|c| c[1] == y0).collect();
    foot.sort();
    let f2: Vec<(i64, i64)> = foot.iter().map(|c| (c[0], c[2])).collect();
    pick_corners(&f2, step).into_iter().map(|(x, z)| [x, y0 - 1, z]).collect()
}

/// V にアンカーを足したもの（足もとの下に埋める。step の既定は 2）
pub fn anchored(vox: &[Vox], step: i64) -> Vec<Vox> {
    let mut out = vox.to_vec();
    for c in anchor_cells(vox, step) {
        out.push((c, "steel".into(), Some(anchor_dev())));
    }
    out
}

/// V の中のセル cells をアンカーに置き換えたもの（宇宙の構築物など、下に地面がないとき）
pub fn anchored_inside(vox: &[Vox], cells: &[Cell]) -> Vec<Vox> {
    let set: HashSet<Cell> = cells.iter().copied().collect();
    vox.iter()
        .map(|(c, m, d)| if set.contains(c) && d.is_none() { (*c, "steel".into(), Some(anchor_dev())) } else { (*c, m.clone(), d.clone()) })
        .collect()
}

/// 真ん中あたりの、機器の無いブロック 1 つをアンカーに（宇宙に浮かぶ船など）
pub fn anchor_center(vox: &[Vox]) -> Vec<Vox> {
    let cells: Vec<Cell> = vox.iter().filter(|x| x.2.is_none()).map(|x| x.0).collect();
    if cells.is_empty() {
        return vox.to_vec();
    }
    let n = cells.len() as f64;
    let m = cells.iter().fold([0.0; 3], |a, c| [a[0] + c[0] as f64, a[1] + c[1] as f64, a[2] + c[2] as f64]);
    let m = v3::scl(m, 1.0 / n);
    let mut best = 0;
    let mut bd = f64::INFINITY;
    for (k, c) in cells.iter().enumerate() {
        let d = v3::dist([c[0] as f64, c[1] as f64, c[2] as f64], m);
        if d < bd {
            bd = d;
            best = k;
        }
    }
    anchored_inside(vox, &[cells[best]])
}

/// 足もとと地面のすき間を土台のブロックで埋め、その下にアンカーを置き直した V（坂に置いても浮かない）。
/// r, t：格子の座標（セル × 大きさ）→ ワールド（r は列が 右・上・前）。sdf(P)：点の地面からの高さ（中は負）。
/// mat：土台の素材（None なら真上のブロックと同じ）
pub fn grounded(vox: &[Vox], r: &M3, t: V3, size: f64, sdf: &dyn Fn(&[V3]) -> Vec<f64>, mat: Option<&str>, step: i64) -> Vec<Vox> {
    let base: Vec<Vox> = vox.iter().filter(|x| !dev_is(&x.2, &["anchor"])).cloned().collect();
    let root = root_cells(&base);
    let Some(y0) = root.iter().map(|c| c[1]).min() else { return vox.to_vec() };
    let mats: HashMap<Cell, &str> = base.iter().map(|x| (x.0, x.1.as_str())).collect();
    let mut foot: Vec<Cell> = root.iter().copied().filter(|c| c[1] == y0).collect();
    foot.sort();
    let pts: Vec<V3> =
        foot.iter().map(|c| v3::add(v3::mv(r, [(c[0] as f64 + 0.5) * size, y0 as f64 * size, (c[2] as f64 + 0.5) * size]), t)).collect();
    let h = sdf(&pts);
    let mut out = base.clone();
    let mut deep: HashMap<(i64, i64), i64> = HashMap::new();
    for (c, hh) in foot.iter().zip(h.iter()) {
        let n = (hh.max(0.0) / size - 0.15).ceil() as i64;
        for k in 1..=n {
            let m = match mat.filter(|m| !m.is_empty()) {
                Some(m) => m.to_string(),
                None => mats.get(&[c[0], y0, c[2]]).map(|s| s.to_string()).unwrap_or_else(|| "concrete".into()),
            };
            out.push(([c[0], y0 - k, c[2]], m, None));
        }
        deep.insert((c[0], c[2]), y0 - n);
    }
    let f2: Vec<(i64, i64)> = foot.iter().map(|c| (c[0], c[2])).collect();
    for (x, z) in pick_corners(&f2, step) {
        out.push(([x, deep[&(x, z)] - 1, z], "steel".into(), Some(anchor_dev())));
    }
    out
}

// ---------------------------------------------------------------------------
// 明かりのまとまり
// ---------------------------------------------------------------------------

/// 構築物 c のライト（group が名前ならそのまとまりだけ）の機器の番号
pub fn light_devices(c: &Construct, group: Option<&str>) -> Vec<usize> {
    (0..c.devs.len())
        .filter(|&i| c.dev_type(i) == Some("light"))
        .filter(|&i| match group {
            None => true,
            Some(g) => c.devs[i].as_ref().map_or(false, |d| d.state.s("group", "\u{0}") == g),
        })
        .collect()
}

/// まとまり group のライトを全部点ける・消す。変えた数を返す
pub fn set_light_group(world: &mut World, group: &str, on: bool) -> usize {
    let mut n = 0;
    for c in world.constructs.values_mut() {
        let mut touched = false;
        for i in light_devices(c, Some(group)) {
            if let Some(d) = c.devs[i].as_mut() {
                if d.state.b("enabled", true) != on {
                    d.state.insert("enabled".into(), Val::Bool(on));
                    touched = true;
                    n += 1;
                }
            }
        }
        if touched {
            c.slow_dt = 1.0;
        }
    }
    n
}

// ---------------------------------------------------------------- 置く（地図の場所・ワールドの姿勢に）

/// ボクセルから構築物を作る。origin：格子の原点の場所、r：向き（列が 右・上・前）
pub fn construct_from_voxels(reg: &Arc<Registry>, vox: &[Vox], origin: V3, r: &M3, size: f64, name: &str, id: Option<&str>) -> Result<Construct, String> {
    if vox.is_empty() {
        return Err(format!("{name}：ブロックがありません"));
    }
    let vin: Vec<VoxelIn> = vox
        .iter()
        .map(|(cell, mat, dev)| VoxelIn { cell: *cell, mat: mat.clone(), dev: dev.as_ref().and_then(DevIn::from_val) })
        .collect();
    let sp = Spawn { origin, rotation: *r, ..Default::default() };
    let mut c = Construct::from_voxels(reg.clone(), &vin, &sp, size, None, false);
    c.name = name.to_string();
    if let Some(id) = id {
        c.id = id.to_string();
    }
    Ok(c)
}

/// アンカーのボクセルの番号
fn anchor_index(c: &Construct) -> Vec<usize> {
    (0..c.devs.len()).filter(|&i| c.devs[i].as_ref().map_or(false, |d| d.def == "anchor")).collect()
}

/// 足もとの真ん中（ワールドの向き r で回した、格子の原点からのずれ）
fn foot_offset(vox: &[Vox], rm: &M3, size: f64) -> V3 {
    let all: Vec<Cell> = vox.iter().map(|v| v.0).collect();
    let mut body: Vec<Cell> = vox.iter().filter(|v| !dev_is(&v.2, &["anchor"])).map(|v| v.0).collect();
    if body.is_empty() {
        body = all;
    }
    let Some(y0) = body.iter().map(|c| c[1]).min() else { return [0.0; 3] };
    let foot: Vec<Cell> = body.into_iter().filter(|c| c[1] == y0).collect();
    let n = foot.len() as f64;
    let mx = foot.iter().map(|c| c[0] as f64).sum::<f64>() / n;
    let mz = foot.iter().map(|c| c[2] as f64).sum::<f64>() / n;
    v3::mv(rm, [(mx + 0.5) * size, y0 as f64 * size, (mz + 0.5) * size])
}

/// アンカー以外の頂点の番号（持ち上げの判定用）
fn non_anchor_rows(c: &Construct) -> Vec<usize> {
    let anc: HashSet<usize> = anchor_index(c).into_iter().collect();
    (0..c.pos.len()).filter(|r| !anc.contains(&(r / 8))).collect()
}

fn shift_pos(c: &mut Construct, up: V3, k: f64) {
    for p in c.pos.iter_mut() {
        *p = v3::madd(*p, up, k);
    }
}

/// アンカー以外のブロックがすべて地面の外（> 0.03）に出るまで up の向きに持ち上げる（8 回まで）
fn lift(c: &mut Construct, up: V3, sdf: &dyn Fn(&[V3]) -> Vec<f64>) {
    let rows = non_anchor_rows(c);
    for _ in 0..8 {
        let pts: Vec<V3> = rows.iter().map(|&r| c.pos[r]).collect();
        let dmin = sdf(&pts).into_iter().fold(f64::INFINITY, f64::min);
        if dmin >= 0.03 {
            break;
        }
        shift_pos(c, up, 0.03 - dmin + 0.01);
    }
}

/// spawn の細かい指定
#[derive(Default)]
pub struct SpawnOpt<'a> {
    /// ボクセルの大きさ（0 ならワールドの voxel_size）
    pub size: f64,
    pub name: Option<&'a str>,
    /// p を足もとの真ん中にする
    pub center: bool,
    /// あれば、アンカー以外のブロックが地面の外に出るまで持ち上げる
    pub lift_sdf: Option<&'a dyn Fn(&[V3]) -> Vec<f64>>,
    pub id: Option<&'a str>,
}

fn voxel_size(world: &World, size: f64) -> f64 {
    if size > 0.0 {
        size
    } else {
        world.settings.f("voxel_size", 0.5)
    }
}

/// ボクセルを置く。p：足もとの基準点（center なら足もとの真ん中）、r：向き（列が 右・上・前）。入れた構築物の id を返す
pub fn spawn(world: &mut World, vox: &[Vox], p: V3, r: &M3, o: &SpawnOpt) -> Result<String, String> {
    let size = if o.size > 0.0 { o.size } else { 0.5 };
    let mut pp = p;
    if o.center {
        pp = v3::sub(pp, foot_offset(vox, r, size));
    }
    let reg = world.registry.clone();
    let mut c = construct_from_voxels(&reg, vox, pp, r, size, o.name.unwrap_or("建物"), o.id)?;
    if let Some(f) = o.lift_sdf {
        lift(&mut c, [r[0][1], r[1][1], r[2][1]], f);
    }
    Ok(world.add_construct(c))
}

/// 作る関数（ensure の items）：作った構築物の id（作らなければ None）
pub type MakeFn<'a> = Box<dyn FnOnce(&mut World) -> Result<Option<String>, String> + 'a>;

/// MOD の建物：まだ無ければ作る（ワールドに 1 回だけ。壊されて無くなった物は作り直さない）。
/// items：[(役, 作る関数)]。作った物の ID は world.settings["blocks"][key] に残す。戻り値：役 → 作った物の id
pub fn ensure(world: &mut World, key: &str, items: Vec<(&str, MakeFn<'_>)>) -> IndexMap<String, String> {
    let mut made = IndexMap::new();
    if world.net.as_ref().map_or(false, |n| n.role() == NetRole::Client) {
        return made;
    }
    for (role, make) in items {
        let done = obj_mut(obj_mut(&mut world.settings, "blocks"), key).contains_key(role);
        if done {
            continue;
        }
        match make(world) {
            Ok(Some(id)) => {
                obj_mut(obj_mut(&mut world.settings, "blocks"), key).insert(role.to_string(), Val::String(id.clone()));
                made.insert(role.to_string(), id);
            }
            Ok(None) => {}
            Err(e) => log::error!(target: "buildkit", "建物を作れません: {key}/{role}: {e}"),
        }
    }
    made
}

/// 地図 m の惑星の地面と、景色の箱（床・台）を合わせた「地面からの高さ」
pub fn ground_height(m: &Map, scenes: &[Scenery], p: &[V3]) -> Vec<f64> {
    let mut d = m.shape.sdf(p);
    for (a, b) in d.iter_mut().zip(box_sdf_min(scenes, p)) {
        *a = a.min(b);
    }
    d
}

/// 土台の素材（spawn_on_map）
#[derive(Clone, Debug, Default)]
pub enum Foundation {
    /// 足もとが広ければコンクリート、狭ければ真上のブロックと同じ
    #[default]
    Auto,
    /// 真上のブロックと同じ
    Same,
    Mat(String),
}

/// spawn_on_map の細かい指定
#[derive(Default)]
pub struct MapSpawnOpt<'a> {
    pub scenes: &'a [Scenery],
    /// ボクセルの大きさ（0 ならワールドの voxel_size）
    pub size: f64,
    pub center: bool,
    /// 持ち上げない
    pub sink: bool,
    pub id: Option<&'a str>,
    pub foundation: Foundation,
}

/// 地図 m の場所 place = (x, z, 向き（度）, 高さ) に置く。地面と景色の箱にめり込まないように持ち上げ、
/// center なら足もとの真ん中を場所に合わせ、坂で浮いた所は土台で埋めてアンカーをその下に置き直す。入れた構築物の id を返す
pub fn spawn_on_map(world: &mut World, vox: &[Vox], m: &Map, place: (f64, f64, f64, f64), name: &str, o: &MapSpawnOpt) -> Result<String, String> {
    let (x, z, yaw, lift_h) = place;
    let p0 = m.ground(x, z, lift_h).0;
    let rm = m.frame_matrix(x, z, yaw);
    let size = voxel_size(world, o.size);
    let mut p = p0;
    if o.center {
        p = v3::sub(p, foot_offset(vox, &rm, size));
    }
    let reg = world.registry.clone();
    let mut c = construct_from_voxels(&reg, vox, p, &rm, size, name, o.id)?;
    let gh = |q: &[V3]| ground_height(m, o.scenes, q);
    let anc_n = anchor_index(&c).len();
    let up = [rm[0][1], rm[1][1], rm[2][1]];
    if !o.sink {
        lift(&mut c, up, &gh);
    }
    if o.center && !o.sink && anc_n > 0 {
        let (rl, tl) = c.rigid_fit(None);
        let body: Vec<Cell> = vox.iter().filter(|v| !dev_is(&v.2, &["anchor"])).map(|v| v.0).collect();
        let y0 = body.iter().map(|b| b[1]).min().unwrap_or(0);
        let wide: HashSet<(i64, i64)> = body.iter().filter(|c| c[1] == y0).map(|c| (c[0], c[2])).collect();
        let fmat: Option<String> = match &o.foundation {
            Foundation::Mat(f) => Some(f.clone()),
            Foundation::Same => None,
            Foundation::Auto => (wide.len() > 6).then(|| "concrete".to_string()),
        };
        let vox2 = grounded(vox, &rl, tl, size, &gh, fmat.as_deref(), 2);
        c = construct_from_voxels(&reg, &vox2, tl, &rl, size, name, o.id)?;
    }
    Ok(world.add_construct(c))
}
