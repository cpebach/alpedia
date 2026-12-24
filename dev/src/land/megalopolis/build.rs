//! 大都市圏のブロックの形：建物・線路の区間・駅・電車の車両・桟橋・フェリー・駅の階段。
//!
//! どれも (セル, 素材, 機器) のリスト。建物のセルは足もとの真ん中が (0, 0, 0)（x：横、y：上、z：前）。

use indexmap::IndexMap;
use serde_json::json;

use crate::core::buildkit::{self, Kit, Side, Vox};
use crate::core::planet::Planet;
use crate::land::city::util::round_i;
use crate::land::region::streets::HOUSE_S;
use crate::util::rng::Rng;
use crate::util::v3::{M3, V3};
use crate::util::Val;

use super::forms;
use super::np::{add, cross, dot, norm, scl, sub, unit};
use super::plan::{self as P, Building, Site};

pub const TOWER_SKINS: [(&str, &str, &str); 4] = [("glass", "steel", "hull_dark"), ("glass", "hull_navy", "hull_black"), ("glass", "aluminum", "hull_dark"),
                                                  ("glass", "hull_teal", "steel")];
pub const LINE_COLORS: [&str; 6] = ["hull_teal", "hull_red", "hull_yellow", "hull_green", "hull_blue", "hull_orange"];

fn door() -> Val {
    json!({"def": "door", "dir": 4})
}

pub fn cell_size(style: &str, h: f64) -> f64 {
    match style {
        "tower" => if h <= 80.0 { 2.0 } else if h <= 200.0 { 3.0 } else { 4.0 },
        "tank" | "chimney" => if h < 80.0 { 1.0 } else { 2.0 },
        "stone" => 0.5,
        x if forms::fine(x) => 1.0,
        _ => 2.0,
    }
}

/// 列が 右・上・前 の回転
pub fn cols(right: V3, up: V3, front: V3) -> M3 {
    [[right[0], up[0], front[0]], [right[1], up[1], front[1]], [right[2], up[2], front[2]]]
}

/// 建物 b → (ボクセル, セルの大きさ, 名前)
pub fn building(b: &Building) -> (Vec<Vox>, f64, &'static str) {
    if !b.houses.is_empty() {
        return (houses(b), HOUSE_S, if b.houses[0].old { "町家" } else { "住宅" });
    }
    if let Some(x) = forms::special(b) {
        return x;
    }
    let mut r = Rng::new(b.seed);
    let (st, h) = (b.style, b.h);
    let s = cell_size(st, h);
    let nx = 3.max(round_i(b.w / s)) as i64;
    let nz = 3.max(round_i(b.d / s)) as i64;
    let ny = 2.max(round_i(h / s)) as i64;
    if st == "tank" || st == "chimney" {
        let mut k = Kit::new();
        if st == "tank" {
            let rad = 2.max(nx / 2) as f64;
            k.cylinder(0.0, 0.0, 0.0, rad, ny, "hull_white", true);
            k.dome(0.0, ny as f64, 0.0, rad, "hull_white", 1.0);
            return (k.voxels(), s, "タンク");
        }
        let rad = 1.max(nx / 2) as f64;
        k.cylinder(0.0, 0.0, 0.0, rad, ny, "concrete", true);
        k.paint("hull_red", -rad - 1.0, ny as f64 - 6.0, -rad - 1.0, rad + 1.0, ny as f64 - 4.0, rad + 1.0, None);
        return (k.voxels(), s, "煙突");
    }
    let (x0, z0) = (-(nx / 2), -(nz / 2));
    // 殻のセル（np.meshgrid indexing="ij" の順：x, y, z）
    struct C {
        x: i64,
        y: i64,
        z: i64,
        ix: i64,
        iz: i64,
        sx: bool,
        sz: bool,
        floor: bool,
        roof: bool,
    }
    let mut cs = vec![];
    for ix in 0..nx {
        for y in 0..ny {
            for iz in 0..nz {
                let sx = ix == 0 || ix == nx - 1;
                let sz = iz == 0 || iz == nz - 1;
                let (floor, roof) = (y == 0, y == ny - 1);
                if sx || sz || floor || roof {
                    cs.push(C { x: ix + x0, y, z: iz + z0, ix, iz, sx, sz, floor, roof });
                }
            }
        }
    }
    let mut mat: Vec<&str> = vec![""; cs.len()];
    let mut extra: Vec<Vox> = vec![];
    let rf;
    let name;
    match st {
        "tower" => {
            let (wall, frame_, rf_) = TOWER_SKINS[r.integers(0, TOWER_SKINS.len() as i64) as usize];
            for (k, c) in cs.iter().enumerate() {
                let wall_ = c.sx || c.sz;
                let col = (c.sz && c.ix % 4 == 0) || (c.sx && c.iz % 4 == 0) || (c.sx && c.sz);
                mat[k] = if wall_ && (col || c.y % 4 == 0) { frame_ } else { wall };
            }
            rf = rf_;
            name = "高層ビル";
        }
        "office" | "apartment" | "mixed" | "slab" | "dept" | "store" | "workshop" => {
            let sk = forms::skin(st, b.era, &mut r).expect("様式");
            let (x1, z1) = (x0 + nx - 1, z0 + nz - 1);
            for (k, c) in cs.iter().enumerate() {
                mat[k] = if c.sx || c.sz {
                    forms::wall(st, b.era, &forms::Wall { x: c.x, z: c.z, y: c.y, ny, sx: c.sx, sz: c.sz, front: c.iz == nz - 1 }, sk)
                } else {
                    sk.0
                };
            }
            extra = forms::top(st, b.era, (x0, x1), (z0, z1), ny, sk.2);
            rf = sk.1;
            name = sk.3;
        }
        "factory" => {
            rf = "hull_dark";
            for (k, c) in cs.iter().enumerate() {
                let wall_ = c.sx || c.sz;
                let corner = c.sx && c.sz;
                let win = wall_ && !corner && c.y == ny - 2 && ((c.ix % 3 == 1 && c.sz) || (c.iz % 3 == 1 && c.sx));
                mat[k] = if win { "glass" } else { "steel" };
            }
            name = "工場";
        }
        _ => {
            // 古い倉庫はれんが
            let m = if b.era == 0 { "clay" } else { ["hull_navy", "hull_dark", "aluminum"][r.integers(0, 3) as usize] };
            for x in mat.iter_mut() {
                *x = m;
            }
            rf = "hull_dark";
            name = "倉庫";
        }
    }
    for (k, c) in cs.iter().enumerate() {
        if c.floor {
            mat[k] = "concrete";
        }
        if c.roof {
            mat[k] = rf;
        }
    }
    let (dw, door_h) = door_cells(st, s, ny);
    let zmax = cs.iter().map(|c| c.z).max().unwrap_or(0);
    let mut v: Vec<Vox> = cs.iter().enumerate().map(|(k, c)| {
        let hole = c.z == zmax && c.x.abs() <= dw && c.y >= 1 && c.y <= door_h && !c.roof;
        ([c.x, c.y, c.z], if hole { "steel".to_string() } else { mat[k].to_string() }, if hole { Some(door()) } else { None })
    }).collect();
    v.extend(extra);
    if st == "tower" && nx > 6 && nz > 6 {
        for i in [-1, 0, 1] {
            for j in [ny, ny + 1] {
                for k in [-1, 0, 1] {
                    v.push(([i, j, k], "steel".into(), None));
                }
            }
        }
    }
    if st == "factory" {
        let xmin = cs.iter().map(|c| c.x).min().unwrap_or(0);
        let xmax = cs.iter().map(|c| c.x).max().unwrap_or(0);
        let zmin = cs.iter().map(|c| c.z).min().unwrap_or(0);
        for cx in [xmin + 3, xmax - 3] {
            let hgt = r.integers(4, 10);
            for j in 0..hgt {
                v.push(([cx, ny + j, zmin + 3], "concrete".into(), None));
            }
        }
    }
    (v, s, name)
}

pub const ROOFS: [&str; 4] = ["hull_dark", "hull_navy", "hull_black", "clay"];

/// 戸建て・町家をまとめた物。セル [0, 0, 0] の角が足もとの真ん中。中は空で、入口は閉まっている
fn houses(b: &Building) -> Vec<Vox> {
    let mut v: IndexMap<[i64; 3], &str> = IndexMap::new();
    let bottom = b.houses.iter().map(|h| h.low).min().unwrap_or(0) - 2;
    for h in &b.houses {
        let wall = if h.old { ["wood", "wood", "hull_cream", "clay"] } else { ["hull_white", "hull_cream", "concrete", "aluminum"] }[(h.seed % 4) as usize];
        let roof = ROOFS[(h.seed / 4 % if h.old { 3 } else { 4 }) as usize];
        let (x1, z1) = (h.x + h.nx - 1, h.z + h.nz - 1);
        for x in h.x..=x1 {
            for z in h.z..=z1 {
                let (sx, sz) = (x == h.x || x == x1, z == h.z || z == z1);
                v.insert([x, h.y + h.ny, z], roof);
                // 寄せ棟
                if !sx && !sz {
                    v.insert([x, h.y + h.ny + 1, z], roof);
                }
                if !sx && !sz {
                    continue;
                }
                for y in bottom..h.y {
                    v.insert([x, y, z], "concrete");
                }
                // 表の側か・その辺に沿った位置
                let (front, along, mid) = match h.face {
                    0 => (z == z1, x - h.x, h.nx / 2),
                    1 => (x == x1, z - h.z, h.nz / 2),
                    2 => (z == h.z, x - h.x, h.nx / 2),
                    _ => (x == h.x, z - h.z, h.nz / 2),
                };
                for y in 0..h.ny {
                    let win = y % 2 == 1 && !(sx && sz) && (x + z).rem_euclid(2) == 0;
                    let m = if front && y == 0 && along == mid { "steel" } else if front && h.old && y == 0 && !(sx && sz) { "wood" } else if win { "glass" } else { wall };
                    v.insert([x, h.y + y, z], m);
                }
            }
        }
    }
    // 土台の底どうしを地面の中でつなぐ
    for w in b.houses.windows(2) {
        let (mut x, mut z) = (w[0].x, w[0].z);
        while x != w[1].x {
            x += (w[1].x - x).signum();
            v.entry([x, bottom, z]).or_insert("concrete");
        }
        while z != w[1].z {
            z += (w[1].z - z).signum();
            v.entry([x, bottom, z]).or_insert("concrete");
        }
    }
    v.into_iter().map(|(c, m)| (c, m.to_string(), None)).collect()
}

/// 建物 b の (セルの大きさ, nx, ny, nz)
pub fn dims(b: &Building) -> (f64, i64, i64, i64) {
    let s = cell_size(b.style, b.h);
    (s, 3.max(round_i(b.w / s)), 2.max(round_i(b.h / s)), 3.max(round_i(b.d / s)))
}

/// 建物の置き場所
pub struct Place {
    pub foot: V3,
    pub right: V3,
    pub up: V3,
    pub front: V3,
    pub top: f64,
    pub low: f64,
}

/// 建物 b の置き場所か None（水の中・急すぎる坂）
pub fn place(b: &Building, site: &Site, pl: &Planet) -> Option<Place> {
    let up = b.dir;
    let f = P::frame(up, Some(site.front(b.yaw)));
    let (right, front) = (f[0], f[2]);
    let (hw, hd) = (b.w / 2.0, b.d / 2.0);
    let r = pl.radius;
    let mut d = vec![];
    for dx in [-hw, 0.0, hw] {
        for dz in [-hd, 0.0, hd] {
            d.push(unit(add(add(scl(up, r), scl(right, dx)), scl(front, dz))));
        }
    }
    let (g, w) = P::ground(pl, &d);
    if w[4] > g[4] + 0.3 {
        return None;
    }
    let top = g.iter().cloned().fold(f64::MIN, f64::max);
    let low = g.iter().cloned().fold(f64::MAX, f64::min);
    if top - low > 30.0 {
        return None;
    }
    Some(Place { foot: add(pl.center, scl(up, top)), right, up, front, top, low })
}

/// 入口の (半幅のセル数, 高さのセル数)
pub fn door_cells(st: &str, s: f64, ny: i64) -> (i64, i64) {
    let mut door_h = if s >= 2.0 { 1 } else { 2 };
    if st == "factory" || st == "warehouse" {
        door_h = 2.min(ny - 2);
    }
    (if st != "warehouse" { 1 } else { 3 }, door_h)
}

/// 岸壁：床の高さは水面から決まる。杭を底まで立てる
fn quay(b: &Building, site: &Site, pl: &Planet, mut v: Vec<Vox>, s: f64, name: &'static str) -> (Vec<Vox>, V3, M3, f64, &'static str) {
    let f = P::frame(b.dir, Some(site.front(b.yaw)));
    let (a, c) = (round_i(b.w) as i64 / 2, round_i(b.d) as i64 / 2);
    let at: Vec<(i64, i64)> = (-a..=a).step_by(forms::PILE as usize).flat_map(|x| [-c, 0, c].map(|z| (x, z))).collect();
    let d: Vec<V3> = at.iter().map(|(x, z)| unit(add(add(scl(b.dir, b.g), scl(f[0], *x as f64)), scl(f[2], *z as f64)))).collect();
    let (g, _) = P::ground(pl, &d);
    for (k, (x, z)) in at.iter().enumerate() {
        for y in 1..=((b.g - g[k]).ceil() as i64 + 1).clamp(1, 40) {
            v.push(([*x, -y, *z], "concrete".into(), None));
        }
    }
    let org = sub(sub(add(pl.center, scl(b.dir, b.g - s)), scl(f[0], 0.5 * s)), scl(f[2], 0.5 * s));
    (buildkit::anchored(&v, 3), org, cols(f[0], f[1], f[2]), s, name)
}

/// 建物 b を建てる：(ボクセル, 原点（世界）, 回転, セルの大きさ, 名前)。水の中・急すぎる坂なら None
pub fn realize(b: &Building, site: &Site, pl: &Planet) -> Option<(Vec<Vox>, V3, M3, f64, &'static str)> {
    let (mut v, s, name) = building(b);
    crate::land::city::settlements::crumble(&mut v, b.decay, &mut Rng::new(b.seed + 1));
    if !b.houses.is_empty() {
        let f = P::frame(b.dir, Some(site.front(b.yaw)));
        return Some((buildkit::anchored(&v, 4), add(pl.center, scl(b.dir, b.g)), cols(f[0], f[1], f[2]), s, name));
    }
    if b.style == "quay" {
        return Some(quay(b, site, pl, v, s, name));
    }
    let pp = place(b, site, pl)?;
    let depth = ((pp.top - pp.low) / s).ceil() as i64 + 1;
    let xs: Vec<i64> = v.iter().map(|c| c.0[0]).collect();
    let zs: Vec<i64> = v.iter().map(|c| c.0[2]).collect();
    let (xa, xb) = (*xs.iter().min()?, *xs.iter().max()?);
    let (za, zb) = (*zs.iter().min()?, *zs.iter().max()?);
    let mut found: Vec<Vox> = vec![];
    for i in xa..=xb {
        for k in za..=zb {
            if i == xa || i == xb || k == za || k == zb {
                for j in 1..=depth {
                    found.push(([i, -j, k], "concrete".into(), None));
                }
            }
        }
    }
    found.extend(v);
    let v = buildkit::anchored(&found, 3);
    let rot = cols(pp.right, pp.up, pp.front);
    let org = sub(sub(pp.foot, scl(pp.right, 0.5 * s)), scl(pp.front, 0.5 * s));
    Some((v, org, rot, s, name))
}

// ---------------------------------------------------------------------------
// 線路の区間（複線。セル 0.5 m）
// ---------------------------------------------------------------------------
pub const SEG_S: f64 = 0.5;
pub const SEG_W: i64 = 18;
pub const RAIL_X: [i64; 4] = [3, 6, 11, 14];
pub const RAIL_TOP: f64 = 1.5;
pub const TUN_IN: f64 = 4.55;
pub const PORTAL_R: f64 = 8.5;
pub const SHELF_BRACKET: i64 = 6;
pub const SHELF_WALL_MAX: i64 = 16;
pub const SHELF_DROP_MAX: i64 = 24;

/// 単線の区間の幅（セル）
pub const SINGLE_W: i64 = 10;

/// 区間のレールの並べ方
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lay {
    /// 複線（幅 SEG_W）
    Double,
    /// 複線の幅の真ん中に 1 本（終点の駅のホームの線。A-57）
    Center,
    /// レールなし（終点の分岐器の下。レールは分岐器のほうにある）
    Empty,
    /// 単線（幅 SINGLE_W）
    Single,
}

impl Lay {
    pub fn width(self) -> i64 {
        if self == Lay::Single { SINGLE_W } else { SEG_W }
    }
    pub fn rails(self) -> &'static [i64] {
        match self {
            Lay::Double => &RAIL_X,
            Lay::Center => &[7, 10],
            Lay::Empty => &[],
            Lay::Single => &[3, 6],
        }
    }
}

/// 長さ n_len セルの区間（kind：ground・viaduct・bridge・cut・tunnel・shelf）
pub fn segment(n_len: i64, pier_depth: f64, ballast: &str, kind: &str, portal: (bool, bool), shelf: Option<(i64, f64, f64)>, lay: Lay) -> Vec<Vox> {
    let w = lay.width();
    let mut v: IndexMap<[i64; 3], &str> = IndexMap::new();
    for i in 0..n_len {
        for x in 0..w {
            v.insert([x, 0, i], ballast);
        }
        for &x in lay.rails() {
            v.insert([x, 2, i], "rail");
        }
    }
    if let (true, Some((down, drop, wall))) = (kind == "shelf", shelf) {
        let (xe, xw) = if down > 0 { (w - 1, 0) } else { (0, w - 1) };
        let inward = if down > 0 { -1 } else { 1 };
        let nw = ((wall.max(0.0) / SEG_S).ceil() as i64).min(SHELF_WALL_MAX);
        let nd = ((drop.max(0.0) / SEG_S).ceil() as i64).min(SHELF_DROP_MAX);
        for i in 0..n_len {
            for y in [1, 2] {
                v.insert([xe, y, i], "concrete");
            }
            for y in 1..=nw {
                v.insert([xw, y, i], "concrete");
            }
            v.insert([xe, -1, i], "concrete");
            if i % SHELF_BRACKET < 2 {
                for j in 0..nd {
                    v.insert([xe + inward * j, -1 - j, i], "concrete");
                    v.insert([xe + inward * (j + 1), -1 - j, i], "concrete");
                }
            }
        }
    }
    if kind == "viaduct" || kind == "bridge" {
        let rail = if kind == "bridge" { "steel" } else { "concrete" };
        for i in 0..n_len {
            for x in [0, w - 1] {
                let ys: &[i64] = if kind == "bridge" { &[1, 2, 3] } else { &[1, 2] };
                for &y in ys {
                    v.insert([x, y, i], rail);
                }
            }
            if kind == "bridge" {
                for x in [0, 1, w - 2, w - 1] {
                    v.insert([x, -1, i], "steel");
                }
            }
        }
    }
    if kind == "tunnel" {
        let yc = RAIL_TOP + super::transit::BORE_UP;
        for (end, on) in [(0, portal.0), (n_len - 1, portal.1)] {
            if !on {
                continue;
            }
            let pr = (PORTAL_R / SEG_S) as i64;
            for x in (-pr + w / 2)..(pr + w / 2) {
                for y in 0..((yc + PORTAL_R) / SEG_S) as i64 {
                    let xm = (x as f64 + 0.5) * SEG_S - w as f64 * SEG_S / 2.0;
                    let ym = (y as f64 + 0.5) * SEG_S;
                    if xm.hypot(ym - yc) >= TUN_IN && (ym >= 0.5 || xm.abs() > w as f64 * SEG_S / 2.0) {
                        v.insert([x, y, end], "concrete");
                    }
                }
            }
        }
    }
    if pier_depth > 0.5 {
        let n = (pier_depth / SEG_S).ceil() as i64;
        let xs = if w == SINGLE_W { 3..7 } else if kind == "bridge" { 5..13 } else { 6..12 };
        for j in 1..=n {
            for x in xs.clone() {
                for i in 0..3 {
                    v.insert([x, -j, i], "concrete");
                }
            }
        }
    }
    v.into_iter()
        .map(|(c, m)| if m == "rail" { (c, "steel".to_string(), Some(json!({"def": "rail", "dir": 4}))) } else { (c, m.to_string(), None) })
        .collect()
}

/// 踏切：区間 v の、z の範囲 fills のレールの間と両わきを板で埋める（板の上面はレールの上面）
pub fn crossing_fill(v: &mut Vec<Vox>, n_len: i64, lay: Lay, fills: &[(i64, i64)]) {
    let w = lay.width();
    let on = |z: i64| fills.iter().any(|f| z >= f.0 && z < f.1);
    v.retain(|x| x.2.is_some() || !((1..=3).contains(&x.0[1]) && on(x.0[2])));
    for z in (0..n_len).filter(|z| on(*z)) {
        for x in 0..w {
            v.push(([x, 1, z], "concrete".into(), None));
            if !lay.rails().contains(&x) {
                v.push(([x, 2, z], "concrete".into(), None));
            }
        }
    }
}

/// 遮断機のセルの大きさ（m）と、棒の付け根の高さ（セル）・開いたときの角度（度）
pub const GATE_S: f64 = 0.25;
const GATE_Y: i64 = 4;
pub const GATE_OPEN: f64 = 80.0;

/// 遮断機：足もとの台・警報機の柱・道の幅 width m を横切る棒（+z へ。ヒンジで上がる）。depth：台の下の深さ（m）
pub fn gate(width: f64, depth: f64, closed: bool) -> Vec<Vox> {
    let mut v: Vec<Vox> = vec![];
    for y in -((depth / GATE_S).ceil() as i64) - 2..GATE_Y {
        for x in 0..3 {
            for z in -2..1 {
                v.push(([x, y, z], "concrete".into(), None));
            }
        }
    }
    v.push(([1, GATE_Y, -1], "steel".into(), Some(json!({"def": "battery", "dir": 2, "state": {"charge": 1.0e7}}))));
    v.push(([1, GATE_Y, 0], "steel".into(), Some(json!({"def": "hinge", "dir": 4, "name": "遮断機",
        "state": {"hinge": 2, "angle": 0.0, "angle_target": if closed { 0.0 } else { GATE_OPEN }, "rot_speed": 25.0}}))));
    for z in 1..=(width / GATE_S).round() as i64 {
        v.push(([1, GATE_Y, z], if (z - 1) / 3 % 2 == 0 { "hull_yellow" } else { "hull_black" }.into(), None));
    }
    // 警報機：柱と 2 つの赤い明かり、いちばん上に × の印
    for y in GATE_Y + 1..GATE_Y + 9 {
        v.push(([1, y, -2], if y / 2 % 2 == 0 { "hull_yellow" } else { "hull_black" }.into(), None));
    }
    v.push(([1, GATE_Y, -2], "steel".into(), None));
    for x in [0, 2] {
        v.push(([x, GATE_Y + 7, -2], "glass".into(), Some(json!({"def": "light", "dir": 2, "name": "警報機",
            "state": {"enabled": closed, "color": [1.0, 0.1, 0.05], "blink": 1.0}}))));
    }
    for (x, y) in [(1, 9), (0, 10), (2, 10), (1, 11), (0, 12), (2, 12), (1, 10), (1, 12)] {
        v.push(([x, GATE_Y + y, -2], if x == 1 { "hull_black" } else { "hull_yellow" }.into(), None));
    }
    let y0 = -((depth / GATE_S).ceil() as i64) - 2;
    crate::core::buildkit::anchored_inside(&v, &[[0, y0, -2], [2, y0, -2], [0, y0, 0], [2, y0, 0]])
}

/// 遮断機の (原点, 回転)：足もとの点 foot（世界）・上 up・棒の向き across
pub fn gate_place(foot: V3, up: V3, across: V3) -> (V3, M3) {
    let z = unit(sub(across, scl(up, dot(across, up))));
    let x = cross(up, z);
    (sub(foot, scl(x, 1.5 * GATE_S)), cols(x, up, z))
}

/// 道路橋の幅（セル。half：道の半分の幅 m。両側に手すり）
pub fn road_bridge_w(half: f64) -> i64 {
    (2.0 * half / SEG_S).round() as i64 + 2
}

/// 道路橋の区切り 1 つ（長さ n_len セル）：床（y=0。上面が道の高さ）・手すり・始まりの所の橋脚。小さな街道の橋は木
/// hand：手すりを付ける（踏切の坂には付けない）
pub fn road_bridge(n_len: i64, half: f64, pier_depth: f64, wood: bool, hand: bool) -> Vec<Vox> {
    let w = road_bridge_w(half);
    let (deck, rail) = if wood { ("wood", "wood") } else { ("concrete", "steel") };
    let mut v: Vec<Vox> = vec![];
    for i in 0..n_len {
        for x in 0..w {
            v.push(([x, 0, i], deck.into(), None));
        }
        for x in if hand { vec![0, w - 1] } else { vec![] } {
            v.push(([x, 1, i], rail.into(), None));
            if i % 4 == 0 {
                v.push(([x, 2, i], rail.into(), None));
            }
        }
    }
    if pier_depth > 1.0 {
        for j in 1..=((pier_depth / SEG_S).ceil() as i64 + 1) {
            for x in [1, 2, w - 3, w - 2] {
                for i in 0..2 {
                    v.push(([x, -j, i], if wood { "wood" } else { "concrete" }.into(), None));
                }
            }
        }
    }
    v
}

/// 道路橋の区切り P0 → P1（世界。床の上面の真ん中）の (原点, 回転, 長さのセル数)
pub fn road_bridge_place(p0: V3, p1: V3, u0: V3, half: f64) -> (V3, M3, i64) {
    let (org, rot, n) = segment_place(p0, p1, u0, road_bridge_w(half));
    let up = [rot[0][1], rot[1][1], rot[2][1]];
    (add(org, scl(up, RAIL_TOP - SEG_S)), rot, n)
}

/// 世界の点 P0 → P1（真ん中・レールの上面）の幅 w セルの区間の (原点, 回転, 長さのセル数)
pub fn segment_place(p0: V3, p1: V3, u0: V3, w: i64) -> (V3, M3, i64) {
    let fwd = unit(sub(p1, p0));
    let up = unit(sub(u0, scl(fwd, dot(u0, fwd))));
    let right = cross(up, fwd);
    let n = (norm(sub(p1, p0)) / SEG_S).ceil() as i64 + 1;
    let org = sub(sub(p0, scl(up, RAIL_TOP)), scl(right, w as f64 * SEG_S / 2.0));
    (org, cols(right, up, fwd), n)
}

// ---------------------------------------------------------------------------
// 終点の分岐器（A-57）：ホームの 1 本の線から、到着の線・出発の線へ、レールの区間をヒンジで振って切り替える。
// 区間と同じ並び（セル 0.5 m・幅 SEG_W）。z = 0 がホームの側（かかと）、z = n_len - 1 が複線の側（先）
// ---------------------------------------------------------------------------
/// ヒンジのセル（z）。0〜SW_HINGE - 1 は固定の台とレール、SW_HINGE + 1 から先が振れる区間
pub const SW_HINGE: i64 = 2;
/// 振れる区間の振れ方：ヒンジの角度 + でレールの先が左（-x）へ（tests/megalopolis.rs の switch_moves_rails で確かめる）
pub const SW_SIGN: f64 = -1.0;
/// 切り替えの速さ（度/秒）
pub const SW_SPEED: f64 = 2.5;

/// 振れる区間の先を、区間の終わりより手前で止めるセル数（振れても次の区間のレールに重ならない。重なると車輪が当たって止まる）
pub const SW_TOE_CUT: i64 = 3;

/// 振れる区間のセルの終わり（含まない）
fn switch_end(n_len: i64) -> i64 {
    (n_len - SW_TOE_CUT).max(SW_HINGE + 3)
}

/// 振れる区間の長さ（ヒンジの軸からレールの先の端まで m）
pub fn switch_reach(n_len: i64) -> f64 {
    (switch_end(n_len) - (SW_HINGE + 1)) as f64 * SEG_S
}

/// レールの先を横へ off m 寄せるヒンジの角度（度）
pub fn switch_angle(n_len: i64, off: f64) -> f64 {
    SW_SIGN * (off / switch_reach(n_len)).clamp(-1.0, 1.0).asin().to_degrees()
}

/// 分岐器のブロック（まっすぐの形で作り、ヒンジが angle 度へ振る）
pub fn switch(n_len: i64, angle: f64) -> Vec<Vox> {
    let mut v: Vec<Vox> = vec![];
    let rails = Lay::Center.rails();
    // 固定の台（かかとの側）とレール
    for z in 0..SW_HINGE {
        for x in 4..14 {
            v.push(([x, 1, z], "concrete".into(), None));
        }
        for &x in rails {
            v.push(([x, 2, z], "steel".into(), Some(json!({"def": "rail", "dir": 4}))));
        }
    }
    v.push(([2, 1, 0], "steel".into(), Some(json!({"def": "battery", "dir": 2, "state": {"charge": 1.0e7}}))));
    v.push(([3, 1, 0], "concrete".into(), None));
    // ヒンジ：線路の真ん中（セル 8 の +x の辺）を縦の軸に、振れる区間を左右へ振る
    v.push(([8, 1, SW_HINGE], "steel".into(), Some(json!({"def": "hinge", "dir": 4, "name": "分岐器",
        "state": {"hinge": 1, "angle": 0.0, "angle_target": angle, "rot_speed": SW_SPEED}}))));
    for z in (SW_HINGE + 1)..switch_end(n_len) {
        for x in 6..12 {
            v.push(([x, 1, z], "steel".into(), None));
        }
        for &x in rails {
            v.push(([x, 2, z], "steel".into(), Some(json!({"def": "rail", "dir": 4}))));
        }
    }
    let base: Vec<[i64; 3]> = vec![[4, 1, 0], [13, 1, 0], [4, 1, SW_HINGE - 1], [13, 1, SW_HINGE - 1]];
    crate::core::buildkit::anchored_inside(&v, &base)
}

// ---------------------------------------------------------------------------
// 駅（線路の両側のホームと屋根。セル 1 m）
// ---------------------------------------------------------------------------
pub const STATION_LEN: i64 = 120;
pub const STATION_TOWER: (i64, i64) = (25, 26);

pub fn sign_cell(side: i64, len: i64) -> [i64; 3] {
    if side > 0 {
        [5, 3, len / 2 + 6]
    } else {
        [-5, 3, len / 2 + 6]
    }
}

/// 駅の形
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StationShape {
    /// 都心の駅ビル
    pub enclosed: bool,
    /// 線路が 1 本（真ん中）：ホームを線路に寄せる（単線・終点。A-57）
    pub near: bool,
    /// 長さ（m）
    pub len: i64,
    /// 斜面の駅：谷側（+1 右・-1 左）のホームの下に支えを張り出す。0 は平らな所
    pub ledge: i64,
}

/// 駅（ホームの上面がレールの上面より 1 m 上）
pub fn station(sh: StationShape) -> Vec<Vox> {
    let mut k = Kit::new();
    let len = sh.len;
    let l = len as f64;
    let inner = if sh.near { 2.0 } else { 4.0 };
    for side in [-1, 1] {
        let (xa, xb) = if side > 0 { (inner, 8.0) } else { (-8.0, -inner) };
        let edge = if side > 0 { xa } else { xb };
        k.fill(xa, 0.0, 0.0, xb, 0.0, l - 1.0, "concrete");
        k.paint("hull_yellow", edge, 0.0, 0.0, edge, 0.0, l - 1.0, None);
        let x = if side > 0 { xb - 1.0 } else { xa + 1.0 };
        let mut z = 4;
        while z < len {
            k.fill(x, 1.0, z as f64, x, 4.0, z as f64, "steel");
            z += 12;
        }
        k.fill(xa, 5.0, 0.0, xb, 5.0, l - 1.0, "hull_dark");
        // 斜面の駅：谷側のホームを斜めの支えで張り出す（高い柱の上に載せない）
        if sh.ledge == side {
            let mut z = 2;
            while z < len - 1 {
                for j in 0..7 {
                    let xo = 8.0 - j as f64;
                    let xs = if side > 0 { xo } else { -xo };
                    k.fill(xs, -1.0 - j as f64, z as f64, xs, -1.0 - j as f64, z as f64 + 1.0, "concrete");
                }
                z += 8;
            }
            k.fill(if side > 0 { 8.0 } else { -8.0 }, 1.0, 0.0, if side > 0 { 8.0 } else { -8.0 }, 1.0, l - 1.0, "steel");
        }
    }
    let enclosed = sh.enclosed;
    let m = (len / 2) as f64;
    k.fill(-8.0, 7.0, m - 2.0, 8.0, 7.0, m + 2.0, "concrete");
    k.fill(-8.0, 8.0, m - 2.0, 8.0, 8.0, m - 2.0, "glass");
    k.fill(-8.0, 8.0, m + 2.0, 8.0, 8.0, m + 2.0, "glass");
    for x in [-7.0, 7.0] {
        k.fill(x, 1.0, m + 3.0, x, 6.0, m + 3.0, "steel");
    }
    if enclosed {
        station_building(&mut k, l, m);
    }
    let mut v: Vec<Vox> = k.voxels().into_iter().filter(|x| x.0 != sign_cell(1, len) && x.0 != sign_cell(-1, len)).collect();
    for side in [1, -1] {
        v.push((sign_cell(side, len), "steel".into(), Some(json!({"def": "computer", "dir": if side > 0 { 1 } else { 0 }, "name": "発車案内"}))));
    }
    v
}

fn station_building(k: &mut Kit, l: f64, m: f64) {
    let (w, h) = (9.0, 10.0);
    for x in [-w, w] {
        k.fill(x, 0.0, 0.0, x, h - 1.0, l - 1.0, "concrete");
        k.paint("glass", x, 4.0, 2.0, x, 7.0, l - 3.0, None);
        for zc in [20.0, m, l - 21.0] {
            k.door(x, 1.0, zc - 3.0, x, 3.0, zc + 3.0);
            k.paint("hull_yellow", x, 4.0, zc - 3.0, x, 4.0, zc + 3.0, None);
        }
    }
    k.fill(-w, h, 0.0, w, h, l - 1.0, "hull_dark");
    let (hz, th) = (STATION_TOWER.0 as f64, STATION_TOWER.1 as f64);
    let (z0, z1) = ((m - hz).max(1.0), (m + hz).min(l - 2.0));
    k.shell(-w, h + 1.0, z0, w, h + th, z1, "hull_cream", Side::Mat("concrete".into()), Side::Mat("hull_dark".into()));
    let mut y = h + 2.0;
    while y < h + th {
        k.paint("glass", -w, y, z0 + 1.0, -w, y, z1 - 1.0, None);
        k.paint("glass", w, y, z0 + 1.0, w, y, z1 - 1.0, None);
        k.paint("glass", -w + 1.0, y, z0, w - 1.0, y, z0, None);
        k.paint("glass", -w + 1.0, y, z1, w - 1.0, y, z1, None);
        y += 2.0;
    }
    k.paint("hull_teal", -w, h + th - 2.0, z0, w, h + th - 2.0, z1, None);
}

/// 駅の真ん中の点 P・上 U・線路の向き T・長さ len m → (原点, 回転)
pub fn station_place(p: V3, u: V3, t: V3, len: i64) -> (V3, M3) {
    let up = unit(sub(u, scl(t, dot(u, t))));
    let right = cross(up, t);
    let org = sub(sub(p, scl(t, len as f64 / 2.0)), scl(right, 0.5));
    (org, cols(right, up, t))
}

// ---------------------------------------------------------------------------
// 電車の車両（セル 0.5 m。長さ 19 m・幅 3 m・高さ 4 m）
// ---------------------------------------------------------------------------
pub const CAR_S: f64 = 0.5;
pub const CAR_N: (i64, i64, i64) = (6, 9, 38);
pub const CAR_LEN: f64 = CAR_N.2 as f64 * CAR_S;
pub const CAR_GAP: f64 = 1.0;
pub const GAP_N: i64 = 2;
pub const CAR_STRIDE: i64 = CAR_N.2 + GAP_N;
pub const WHEEL_X: (i64, i64) = (1, 4);
pub const AXLE_Z: [i64; 2] = [3, CAR_N.2 - 4];
/// 車両の真ん中から車軸まで（m）
pub const AXLE_HALF: f64 = (AXLE_Z[1] - AXLE_Z[0]) as f64 * CAR_S / 2.0;
pub const COUPLER_X: i64 = 2;
pub const BATTERY_CELL: [i64; 3] = [2, 1, CAR_N.2 / 2];
pub const WHEEL_LIFT: f64 = 0.25;

/// 向き → 車内の案内のセル
pub fn car_signs() -> [(i64, [i64; 3]); 2] {
    [(0, [0, CAR_N.1 - 3, CAR_N.2 / 2]), (1, [CAR_N.0 - 1, CAR_N.1 - 3, CAR_N.2 / 2 + 1])]
}

/// 車両。y=0 は車輪の段、床が y=1。車輪はローターの先（駆動輪。A-55）
pub fn car(color: &str, lead: bool, tail: bool) -> Vec<Vox> {
    let (nx, ny, nz) = CAR_N;
    let mut v: IndexMap<[i64; 3], String> = IndexMap::new();
    let mut doors = std::collections::HashSet::new();
    for zc in [8, nz - 10] {
        for dz in 0..2 {
            doors.insert(zc + dz);
        }
    }
    for z in 0..nz {
        for x in 0..nx {
            v.insert([x, 1, z], "steel".into());
            v.insert([x, ny - 1, z], "hull_white".into());
        }
        for y in 2..ny - 1 {
            for x in [0, nx - 1] {
                if doors.contains(&z) && y < ny - 2 {
                    continue;
                }
                let m = if (4..=5).contains(&y) { "glass" } else if y <= 3 { color } else { "hull_white" };
                v.insert([x, y, z], m.into());
            }
        }
    }
    for z in [0, nz - 1] {
        for x in 1..nx - 1 {
            for y in 2..ny - 1 {
                let front = (z == 0 && tail) || (z == nz - 1 && lead);
                let m = if front && (4..=6).contains(&y) { "glass" } else if (1 < x && x < nx - 2) || y > 3 { "aluminum" } else { color };
                v.insert([x, y, z], m.into());
            }
        }
    }
    for (_, cell) in car_signs() {
        v.shift_remove(&cell);
    }
    let mut out: Vec<Vox> = v.into_iter().map(|(c, m)| (c, m, None)).collect();
    for (d, cell) in car_signs() {
        out.push((cell, "steel".into(), Some(json!({"def": "computer", "dir": d, "name": "車内の案内"}))));
    }
    let mut z = 12;
    while z < nz - 12 {
        for (x, _d) in [(1, 0), (nx - 2, 1)] {
            out.retain(|v| v.0 != [x, 2, z]);
            out.push(([x, 2, z], "steel".into(), Some(json!({"def": "seat", "dir": 4}))));
        }
        z += 3;
    }
    let (a, b) = WHEEL_X;
    let holes: Vec<[i64; 3]> = [a, b].iter().flat_map(|&x| AXLE_Z.iter().map(move |&z| [x, 1, z])).collect();
    out.retain(|v| !holes.contains(&v.0));
    out.retain(|v| v.0 != BATTERY_CELL);
    out.push((BATTERY_CELL, "steel".into(), Some(json!({"def": "battery", "dir": 2, "name": "電車のバッテリー"}))));
    for z in AXLE_Z {
        out.push(([a + 1, 0, z], "steel".into(), Some(json!({"def": "actuator", "dir": 1}))));
        out.push(([b - 1, 0, z], "steel".into(), Some(json!({"def": "actuator", "dir": 0}))));
        out.push(([a, 0, z], "steel".into(), Some(json!({"def": "wheel", "dir": 1}))));
        out.push(([b, 0, z], "steel".into(), Some(json!({"def": "wheel", "dir": 0}))));
    }
    out
}

/// n 両の編成（1 つの構築物。A-55）：車両 j はセル z を CAR_STRIDE·j ずらす（0 が後ろ、n-1 が先頭）
pub fn train(color: &str, n: i64) -> Vec<Vox> {
    let mut out = vec![];
    for j in 0..n {
        let z0 = j * CAR_STRIDE;
        for (c, m, d) in car(color, j == n - 1, j == 0) {
            out.push(([c[0], c[1], c[2] + z0], m, d));
        }
        if j < n - 1 {
            let ze = z0 + CAR_N.2;
            // 左右（カーブ）と上下（坂の変わり目）の 2 つのヒンジ。左右だけだと編成が 1 本の棒になり、坂の変わり目で車輪が浮いて外れる
            for (k, side) in [(0, 0), (1, 2)] {
                out.push(([COUPLER_X, 1, ze + k], "steel".into(), Some(json!({"def": "hinge", "dir": 4, "name": "連結器", "state": {"hinge": side, "torque": 0.0}}))));
            }
        }
    }
    out
}

/// 編成のセル z が何両目の物か
pub fn car_of_z(z: i64, n: i64) -> i64 {
    (n - 1).min(0.max((z + GAP_N - 1).div_euclid(CAR_STRIDE)))
}

/// 編成の原点の、車両 j の真ん中・レールの上面からのずれ（右・上・前）
pub fn car_origin_local(j: i64) -> V3 {
    let (nx, _, nz) = CAR_N;
    [-(nx as f64) * CAR_S / 2.0, WHEEL_LIFT, -((j * CAR_STRIDE) as f64 + nz as f64 / 2.0) * CAR_S]
}

// ---------------------------------------------------------------------------
// 港の桟橋とフェリー（A-24。セル 1 m）
// ---------------------------------------------------------------------------
pub const PORT_S: f64 = 1.0;
pub const PIER_W: i64 = 6;
pub const PIER_TOP: f64 = 1.6;

/// 桟橋：幅 PIER_W・長さ n_len セル。depths：杭の所（6 m ごと）の、床から海底までの深さ（m）
pub fn pier(n_len: i64, depths: &[f64]) -> Vec<Vox> {
    let mut v: IndexMap<[i64; 3], &str> = IndexMap::new();
    for z in 0..n_len {
        for x in 0..PIER_W {
            v.insert([x, 0, z], "wood");
        }
        if z % 2 == 0 {
            for x in [0, PIER_W - 1] {
                v.insert([x, 1, z], "steel");
            }
        }
    }
    for (k, d) in depths.iter().enumerate() {
        let z = (k as i64 * 6).min(n_len - 1);
        for x in [0, PIER_W - 1] {
            for y in 1..=(d.ceil() as i64) {
                v.insert([x, -y, z], "concrete");
            }
        }
    }
    for z in 2..10 {
        for x in 0..PIER_W {
            v.insert([x, 4, z], "hull_white");
        }
    }
    for z in [2, 9] {
        for x in [0, PIER_W - 1] {
            for y in [1, 2, 3] {
                v.insert([x, y, z], "steel");
            }
        }
    }
    for x in [1, PIER_W - 2] {
        v.insert([x, 1, n_len - 1], "hull_black");
    }
    let mut out: Vec<Vox> = v.into_iter().map(|(c, m)| (c, m.to_string(), None)).collect();
    for z in [4, 7] {
        out.retain(|x| x.0 != [1, 1, z]);
        out.push(([1, 1, z], "wood".into(), Some(json!({"def": "seat", "dir": 0}))));
    }
    out
}

/// 桟橋の (原点, 回転)：P_land は岸の海面の点（世界）、out_dir は沖の向き
pub fn pier_place(p_land: V3, u: V3, out_dir: V3) -> (V3, M3) {
    let up = unit(u);
    let fwd = unit(sub(out_dir, scl(up, dot(out_dir, up))));
    let right = cross(up, fwd);
    let org = sub(add(p_land, scl(up, PIER_TOP - PORT_S)), scl(right, PIER_W as f64 * PORT_S / 2.0));
    (org, cols(right, up, fwd))
}

pub const FERRY_N: (i64, i64, i64) = (10, 7, 32);
pub const FERRY_LEN: f64 = FERRY_N.2 as f64 * PORT_S;

/// フェリー（船体・甲板・客室）。甲板の上面が y=3（海面から PIER_TOP）
pub fn ferry() -> Vec<Vox> {
    let (nx, _ny, nz) = FERRY_N;
    let mut v: IndexMap<[i64; 3], &str> = IndexMap::new();
    for z in 0..nz {
        let bow = 0.max(z - (nz - 6));
        let (x0, x1) = (bow / 2, nx - 1 - bow / 2);
        for x in x0 + 1..x1 {
            v.insert([x, 0, z], "hull_black");
        }
        for y in [0, 1] {
            v.insert([x0, y, z], if y == 1 { "hull_red" } else { "hull_black" });
            v.insert([x1, y, z], if y == 1 { "hull_red" } else { "hull_black" });
        }
        for x in x0..=x1 {
            v.insert([x, 2, z], "wood");
        }
        if z % 2 == 0 && z > 1 {
            v.insert([x0, 3, z], "steel");
            v.insert([x1, 3, z], "steel");
        }
    }
    for z in 0..2 {
        v.insert([0, 1, z], "hull_red");
        v.insert([nx - 1, 1, z], "hull_red");
    }
    for z in 10..20 {
        for x in 2..nx - 2 {
            v.insert([x, 6, z], "hull_white");
        }
        for y in [3, 4, 5] {
            for x in [2, nx - 3] {
                if (z == 14 || z == 15) && y < 5 {
                    continue;
                }
                v.insert([x, y, z], if y == 4 { "glass" } else { "hull_white" });
            }
        }
        if z == 10 || z == 19 {
            for x in 3..nx - 3 {
                for y in [3, 4, 5] {
                    v.insert([x, y, z], if y == 4 { "glass" } else { "hull_white" });
                }
            }
        }
    }
    let mut out: Vec<Vox> = v.into_iter().map(|(c, m)| (c, m.to_string(), None)).collect();
    for z in [12, 17] {
        for x in [3, nx - 4] {
            out.push(([x, 3, z], "steel".into(), Some(json!({"def": "seat", "dir": 4}))));
        }
    }
    out
}

/// フェリーの原点の、船の真ん中・海面からのずれ（右・上・前）
pub fn ferry_origin_local() -> V3 {
    let (nx, _, nz) = FERRY_N;
    [-(nx as f64) * PORT_S / 2.0, PIER_TOP - 3.0 * PORT_S, -(nz as f64) * PORT_S / 2.0]
}

// ---------------------------------------------------------------------------
// 駅の階段（A-25・A-45。セル 0.5 m）
// ---------------------------------------------------------------------------
pub const STAIR_S: f64 = 0.5;

/// ホームの外の縁から地上までの階段（長さ run m）。legs：柱 [(セル j, 段の下から下へのセルの数)]
pub fn stair(run: f64, legs: &[(i64, i64)]) -> Vec<Vox> {
    let w = round_i(super::transit::STAIR_W / STAIR_S);
    let n = (run / STAIR_S).ceil() as i64 + 2;
    let mut v: IndexMap<[i64; 3], &str> = IndexMap::new();
    for j in 0..n {
        let y = j.div_euclid(2);
        for x in 0..w {
            v.insert([x, y, j], "concrete");
            if y > 0 {
                v.insert([x, y - 1, j], "concrete");
            }
        }
        if j % 2 == 0 {
            for x in [0, w - 1] {
                v.insert([x, y + 2, j], "steel");
            }
        }
    }
    for &(j, k) in legs {
        let y0 = j.div_euclid(2) - 2;
        for y in y0 - k..=y0 {
            for x in [w / 2 - 1, w / 2] {
                for z in [j, j + 1] {
                    v.entry([x, y, z]).or_insert("concrete");
                }
            }
        }
    }
    v.into_iter().map(|(c, m)| (c, m.to_string(), None)).collect()
}

/// 階段の (原点, 回転)：p はホームの外の縁（世界・ホームの上面）、out_dir は外向き
pub fn stair_place(p: V3, u: V3, out_dir: V3) -> (V3, M3) {
    let up = unit(u);
    let fwd = unit(sub(out_dir, scl(up, dot(out_dir, up))));
    let right = cross(up, fwd);
    let org = sub(sub(p, scl(up, STAIR_S)), scl(right, super::transit::STAIR_W / 2.0));
    (org, cols(right, up, fwd))
}
