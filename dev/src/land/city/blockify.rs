//! A-03：街・集落の建物をブロックの構築物にする。
//!
//! - 箱（"body"・"wall"）で作った建物：ビルは中が空いた殻（1〜2 m のブロック、窓はガラス）、店・住宅の壁は 0.5 m のブロック。
//!   箱は街から抜き出す（当たり判定・描画はブロックの構築物が受け持つ）。看板・ネオン・明かり・舗装は今までどおり箱。
//! - 家具（"furn"）と建物の入口の階段（"stair"）も 0.5 m のブロック。ベッド・エレベーターは機能ブロック（部品の dev）。
//!   E で使う印（tag）のある家具（収納箱・装置）は箱のまま。
//! - Kit で作った建物（集落・崖の町・地下都市）：近くに来たときに形を作って置く。
//! - どの建物もアンカーで固定。近くにプレイヤーがいる街だけ作り（NEAR m）、離れたら（FAR m）片付ける。
//!   プレイヤーが手を加えた建物は残す。壊されて無くなった建物は作り直さない。
//! - 作るのはホストだけ。作った物・残した物・無くなった物は settings["city_blocks"] に保存。

use crate::core::paint::mats;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use indexmap::IndexMap;

use crate::core::buildkit::{self, Vox};
use crate::core::construct::build::{DevIn, Spawn, VoxelIn};
use crate::core::construct::Construct;
use crate::core::planet::Planet;
use crate::core::world::{NetRole, World};
use crate::util::v3::{self, M3, V3};
use crate::util::val::json;
use crate::util::Val;

use super::cities::CityManager;
use super::types::*;
use super::util::*;

pub const NEAR: f64 = 1200.0;
pub const FAR: f64 = 1800.0;
pub const CHECK: f64 = 1.0;
pub const CHECK_BUSY: f64 = 0.2;
pub const PER_CHECK: usize = 2;
pub const TOWER_MATS: [&str; 5] = [mats::ALU_DARK, mats::ALU_NAVY, mats::ALU_BLACK, "concrete", mats::ALU_TEAL];
pub const WALL_MAT: &str = "concrete";
pub const STAIR_MAT: &str = "concrete";
pub const FURN_BRIGHT: f64 = 1.3;

/// 家具の素材：箱の色にいちばん近い物
pub const FURN_MATS: [(&str, V3); 12] = [("wood", [0.6, 0.42, 0.25]), (mats::ALU_DARK, [0.22, 0.23, 0.26]), (mats::ALU_WHITE, [0.93, 0.94, 0.95]),
    (mats::CLOTH_RED, [0.62, 0.12, 0.14]), (mats::CLOTH_BLUE, [0.2, 0.28, 0.55]), (mats::ALU_NAVY, [0.14, 0.2, 0.4]), ("concrete", [0.66, 0.66, 0.64]),
    (mats::ALU_BLACK, [0.1, 0.1, 0.12]), (mats::ALU_TEAL, [0.2, 0.62, 0.62]), (mats::ALU_GOLD, [0.86, 0.68, 0.25]), (mats::WOOD_RED, [0.85, 0.2, 0.15]),
    (mats::ALU_GREEN, [0.3, 0.75, 0.35])];

pub fn furn_mat(color: V3) -> &'static str {
    let c = [(color[0] * FURN_BRIGHT).clamp(0.0, 1.0), (color[1] * FURN_BRIGHT).clamp(0.0, 1.0), (color[2] * FURN_BRIGHT).clamp(0.0, 1.0)];
    let mut best = 0;
    let mut bd = f64::INFINITY;
    for (k, (_, m)) in FURN_MATS.iter().enumerate() {
        let d = norm(sub(*m, c));
        if d < bd {
            bd = d;
            best = k;
        }
    }
    FURN_MATS[best].0
}

/// ブロックにする部品か：(グループの種類, 箱)
fn to_block(p: &Part) -> Option<(&'static str, BBox)> {
    if p.bld < 0 {
        return None;
    }
    let bb = |door: bool, mat: Option<String>, dev: Option<Val>| BBox { c: p.c, a: p.a, e: p.e, door, mat, dev };
    match p.kind.as_str() {
        "body" => Some(("body", bb(false, None, None))),
        "wall" => Some(("wall", bb(false, None, None))),
        "glass" => Some(("glass", bb(false, None, None))),
        "door" => Some(("wall", bb(true, None, None))),
        "furn" if p.tag.is_none() => Some(("furn", bb(false, Some(furn_mat(p.color).into()), p.dev.clone()))),
        "stair" => Some(("stair", bb(false, Some(STAIR_MAT.into()), None))),
        _ => None,
    }
}

/// city.parts から建物の箱・家具・入口の階段を抜き出して city.blocks に入れる（finish の前に呼ぶ）。地表の街だけ
pub fn extract(city: &mut City) {
    if city.kind != "surface" {
        return;
    }
    let mut keep = vec![];
    let mut groups: BTreeMap<(i64, &'static str), Vec<BBox>> = BTreeMap::new();
    for p in std::mem::take(&mut city.parts) {
        if let Some((k, bx)) = to_block(&p) {
            groups.entry((p.bld, k)).or_default().push(bx);
        } else if p.kind != "door" {
            keep.push(p);
        }
    }
    city.parts = keep;
    for ((b, kind), mut boxes) in groups {
        boxes.sort_by_key(|bx| bx.door || bx.dev.is_some());
        city.blocks.push(BlockEntry { bld: b, kind: BlockKind::Boxes { kind: kind.into(), boxes }, origin: None, radius: 10.0 });
    }
}

/// 建物を含めた街の半径（街の中心から）
pub fn extent(city: &City) -> f64 {
    let mut r: f64 = 0.0;
    for bl in &city.blocks {
        if let BlockKind::Boxes { boxes, .. } = &bl.kind {
            for bx in boxes {
                r = r.max(norm(bx.c) + norm(bx.e));
            }
        }
        if let Some(o) = bl.origin {
            r = r.max(norm(o) + bl.radius);
        }
    }
    r
}

/// 向きつきの箱 → (セル, 素材, None) のリスト・原点（セル (0,0,0) の角、街ローカル）
fn box_voxels(c: V3, a: &M3, e: V3, s: f64, mat: &str, shell: bool, floor: bool) -> (Vec<([i64; 3], String)>, V3) {
    let n: Vec<i64> = (0..3).map(|k| round_i(2.0 * e[k] / s).max(1)).collect();
    let half = [n[0] as f64 * s / 2.0, if floor { e[1] } else { n[1] as f64 * s / 2.0 }, n[2] as f64 * s / 2.0];
    let mut sum = [0.0; 3];
    for k in 0..3 {
        sum = add(sum, scl(a[k], half[k]));
    }
    let org = sub(c, sum);
    let (nx, ny, nz) = (n[0], n[1], n[2]);
    let mut vox = vec![];
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let edge = i == 0 || i == nx - 1 || k == 0 || k == nz - 1;
                if shell && !(edge || j == 0 || j == ny - 1) {
                    continue;
                }
                let mut m = mat;
                if shell && edge && 0 < j && j < ny - 1 && j % 2 == 1 && !((i == 0 || i == nx - 1) && (k == 0 || k == nz - 1)) {
                    m = "glass";
                }
                vox.push(([i, j, k], m.to_string()));
            }
        }
    }
    (vox, org)
}

/// 街の建物 b のビルの素材（ビルと、その 1 階の店・住宅の壁で同じになる）
pub fn tower_mat(city: &City, b: i64) -> &'static str {
    TOWER_MATS[rng_of(&format!("blk|{}|b{b}", city.id)).integers(0, 5) as usize]
}

/// 店・住宅の前と後ろの壁の窓（ビルの窓と同じガラスの帯。セル 0.5 m）
fn shop_windows(v: &mut [([i64; 3], String)]) {
    let hi = v.iter().fold([0; 3], |m: [i64; 3], c| [0, 1, 2].map(|a| m[a].max(c.0[a])));
    if hi[2] > 0 || hi[1] < 5 || hi[0] < 3 {
        return;
    }
    for (c, m) in v.iter_mut().filter(|c| (2..=4).contains(&c.0[1]) && c.0[0] > 0 && c.0[0] < hi[0]) {
        if c[0] % 4 != 0 {
            *m = "glass".into();
        }
    }
}

/// 置く建物 1 つ：(ID, 建物番号, ボクセル, 原点（世界）, 回転（列が軸）, セルの大きさ, 名前)
#[derive(Clone)]
pub struct PlanItem {
    pub id: String,
    pub bld: i64,
    pub vox: Rc<Vec<Vox>>,
    pub origin: V3,
    pub rot: M3,
    pub size: f64,
    pub name: String,
}

/// 街の建物ごとの置き方（毎回同じ結果）
pub fn plan(city: &City, planet: &Planet) -> Vec<PlanItem> {
    let mut out = vec![];
    let r = city.r;
    for (k, bl) in city.blocks.iter().enumerate() {
        let cid = format!("blk-{}-{}", city.id, k);
        let realized = match &bl.kind {
            BlockKind::Lazy { .. } => Some(super::settlements::realize(city, bl, planet)),
            BlockKind::Cliff { .. } => Some(super::cliffside::realize(city, bl)),
            BlockKind::Under { .. } => Some(super::undercity::realize(city, bl)),
            BlockKind::Stack { town, ci, cj } => Some(super::stacked::realize(city, town, *ci, *cj)),
            BlockKind::Voxels { voxels, rot, size, name } => {
                Some(Some((voxels.as_ref().clone(), bl.origin.unwrap_or([0.0; 3]), *rot, *size, name.clone())))
            }
            BlockKind::Boxes { .. } => None,
        };
        if let Some(rz) = realized {
            if let Some((v, org, rot, s, name)) = rz {
                out.push(PlanItem { id: cid, bld: bl.bld, vox: Rc::new(v), origin: city.to_world(org), rot: v3::mm(&r, &rot), size: s, name });
            }
            continue;
        }
        let BlockKind::Boxes { kind, boxes } = &bl.kind else { continue };
        let (s, mat, shell) = match kind.as_str() {
            "body" => {
                let big = boxes.iter().map(|bx| 2.0 * bx.e[0].max(bx.e[1]).max(bx.e[2])).fold(f64::NEG_INFINITY, f64::max);
                let s = if big <= 24.0 { 1.0 } else { 2.0 };
                (s, tower_mat(city, bl.bld), true)
            }
            "glass" => (0.5, "glass", false),
            // 店・住宅の壁は、上に載るビルと同じ素材（X-63）
            "wall" => (0.5, tower_mat(city, bl.bld), false),
            _ => (0.5, WALL_MAT, false),
        };
        let floor = kind == "furn" || kind == "stair";
        let a0 = boxes[0].a;
        let mut vox: IndexMap<[i64; 3], (String, Option<Val>)> = IndexMap::new();
        let mut org0: Option<V3> = None;
        for bx in boxes {
            let (mut v, org) = box_voxels(bx.c, &a0, bx.e, s, bx.mat.as_deref().unwrap_or(mat), shell, floor);
            if kind == "wall" && !bx.door {
                shop_windows(&mut v);
            }
            let o0 = *org0.get_or_insert(org);
            let rel = v3::mv(&a0, sub(org, o0));
            let off = [round_i(rel[0] / s), round_i(rel[1] / s), round_i(rel[2] / s)];
            for (cell, m) in v {
                let key = [cell[0] + off[0], cell[1] + off[1], cell[2] + off[2]];
                let val = if bx.door {
                    ("steel".to_string(), Some(json!({"def": "door", "dir": 4})))
                } else if let Some(d) = &bx.dev {
                    (m, Some(d.clone()))
                } else {
                    (m, None)
                };
                vox.insert(key, val);
            }
        }
        let v: Vec<Vox> = vox.into_iter().map(|(c, (m, d))| (c, m, d)).collect();
        let v = buildkit::anchored(&v, if s < 1.0 { 4 } else { 3 });
        let name = match kind.as_str() {
            "body" => "ビル",
            "glass" => "ガラスの壁",
            "furn" => "家具",
            "stair" => "階段",
            _ => "建物",
        };
        let o0 = org0.unwrap_or([0.0; 3]);
        out.push(PlanItem { id: cid, bld: bl.bld, vox: Rc::new(v), origin: city.to_world(o0), rot: v3::mm(&r, &v3::transpose(&a0)), size: s,
                            name: name.into() });
    }
    out
}

/// ボクセルから構築物（id・名前つき）
pub fn make_construct(world: &World, it: &PlanItem, name: &str) -> Construct {
    let vin: Vec<VoxelIn> =
        it.vox.iter().map(|(cell, mat, dev)| VoxelIn { cell: *cell, mat: mat.clone(), dev: dev.as_ref().and_then(DevIn::from_val) }).collect();
    let sp = Spawn { origin: it.origin, rotation: it.rot, ..Default::default() };
    let mut c = Construct::from_voxels(world.registry.clone(), &vin, &sp, it.size, None, false);
    c.name = name.to_string();
    c.id = it.id.clone();
    c
}

/// 近くの街の建物を作り、遠くなったら片付ける
#[derive(Default)]
pub struct Streamer {
    pub kept: HashSet<String>,
    pub gone: HashSet<String>,
    /// ID → 作ったときの版（まだ手を加えていない物。None は作った直後）
    pub made: IndexMap<String, Option<u64>>,
    pub t: f64,
    plans: HashMap<String, Rc<Vec<PlanItem>>>,
    last: Option<f64>,
    busy: bool,
    adopted: bool,
}

impl Streamer {
    pub fn new(world: &mut World) -> Streamer {
        let st = crate::util::val::obj_mut(&mut world.settings, "city_blocks").clone();
        let set = |k: &str| -> HashSet<String> {
            st.get(k).and_then(|v| v.as_array()).map_or(HashSet::new(), |a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        };
        Streamer { kept: set("kept"), gone: set("gone"), ..Default::default() }
    }

    pub fn save(&self, world: &mut World) {
        let mut k: Vec<&String> = self.kept.iter().collect();
        k.sort();
        let mut g: Vec<&String> = self.gone.iter().collect();
        g.sort();
        world.settings.insert("city_blocks".into(), json!({"kept": k, "gone": g}));
    }

    /// 保存しない建物（A-25）：置いたまま手を加えていない物
    pub fn save_skip(&self, world: &World) -> HashSet<String> {
        self.made
            .iter()
            .filter(|(cid, ver)| world.constructs.get(*cid).map_or(false, |c| ver.map_or(true, |v| v == c.version)))
            .map(|(k, _)| k.clone())
            .collect()
    }

    pub fn plan_of(&mut self, city: &City, planet: &Planet) -> Rc<Vec<PlanItem>> {
        if let Some(p) = self.plans.get(&city.id) {
            return p.clone();
        }
        let p = Rc::new(plan(city, planet));
        self.plans.insert(city.id.clone(), p.clone());
        p
    }

    /// 建物の ID（blk-街の ID-番号）→ 街の ID
    pub fn city_of(cid: &str) -> &str {
        let s = cid.get(4..).unwrap_or("");
        s.rsplit_once('-').map_or(s, |x| x.0)
    }

    /// dt を渡さなければワールドの時刻で CHECK 秒ごと（テストは dt を渡して強制できる）
    pub fn update(&mut self, world: &mut World, cm: &CityManager, dt: Option<f64>) {
        if world.net.as_ref().map_or(false, |n| n.role() == NetRole::Client) {
            return;
        }
        match dt {
            None => {
                if let Some(last) = self.last {
                    if world.time - last < if self.busy { CHECK_BUSY } else { CHECK } {
                        return;
                    }
                }
                self.last = Some(world.time);
            }
            Some(dt) => {
                self.t += dt;
                if self.t < CHECK {
                    return;
                }
                self.t = 0.0;
            }
        }
        let pp: Vec<V3> = world.players.iter().map(|p| p.pos).collect();
        if pp.is_empty() {
            return;
        }
        if !self.adopted {
            self.adopted = true;
            for (cid, c) in world.constructs.iter() {
                if cid.starts_with("blk-") && !self.kept.contains(cid) {
                    self.made.insert(cid.clone(), Some(c.version));
                }
            }
        }
        let ids: Vec<String> = self.made.keys().cloned().collect();
        for cid in ids {
            let ver = self.made[&cid];
            match world.constructs.get(&cid) {
                None => {
                    self.gone.insert(cid.clone());
                    self.made.shift_remove(&cid);
                }
                Some(c) => match ver {
                    None => {
                        self.made.insert(cid.clone(), Some(c.version));
                    }
                    Some(v) if v != c.version => {
                        self.kept.insert(cid.clone());
                        self.made.shift_remove(&cid);
                    }
                    _ => {}
                },
            }
        }
        let dist = |c: &City| pp.iter().map(|p| norm(sub(*p, c.x))).fold(f64::INFINITY, f64::min) - c.block_radius.unwrap_or(c.radius);
        let ids: Vec<String> = self.made.keys().cloned().collect();
        for cid in ids {
            let Some(city) = cm.get(Self::city_of(&cid)) else { continue };
            let ver = self.made[&cid];
            if dist(city) > FAR && world.constructs.get(&cid).map_or(false, |c| ver.map_or(true, |v| v == c.version)) {
                world.constructs.shift_remove(&cid);
                self.made.shift_remove(&cid);
            }
        }
        let mut near: Vec<(f64, usize)> =
            cm.cities.iter().enumerate().filter(|(_, c)| !c.blocks.is_empty()).map(|(i, c)| (dist(c), i)).filter(|x| x.0 < NEAR).collect();
        near.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut left = PER_CHECK;
        let mut busy = false;
        for (_, i) in near {
            let city = &cm.cities[i];
            let Some(planet) = world.planets.get(city.host) else { continue };
            let plan = self.plan_of(city, planet);
            self.on_state_plan(world, city, &plan);
            for it in plan.iter() {
                if world.constructs.contains_key(&it.id) || self.gone.contains(&it.id) || self.kept.contains(&it.id) {
                    continue;
                }
                if it.bld >= 0 && city.state().get(it.bld as usize).map_or(false, |s| *s >= 2) {
                    continue;
                }
                if left == 0 {
                    busy = true;
                    break;
                }
                let c = make_construct(world, it, &format!("{}の{}", city.name, it.name));
                world.add_construct(c);
                self.made.insert(it.id.clone(), None);
                left -= 1;
            }
            if busy {
                break;
            }
        }
        self.busy = busy;
    }

    /// 建物の状態が変わった（2 = 消えた）：その建物のブロックも片付ける
    pub fn on_state(&mut self, world: &mut World, city: &City) {
        let Some(planet) = world.planets.get(city.host) else { return };
        let plan = self.plan_of(city, planet);
        self.on_state_plan(world, city, &plan);
    }

    fn on_state_plan(&mut self, world: &mut World, city: &City, plan: &[PlanItem]) {
        for it in plan {
            if it.bld >= 0
                && city.state().get(it.bld as usize).map_or(false, |s| *s >= 2)
                && world.constructs.contains_key(&it.id)
                && self.made.contains_key(&it.id)
            {
                world.constructs.shift_remove(&it.id);
                self.made.shift_remove(&it.id);
                self.gone.insert(it.id.clone());
            }
        }
    }
}
