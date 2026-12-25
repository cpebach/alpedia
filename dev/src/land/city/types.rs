//! 街（City）とその部品の型。

use std::rc::Rc;

use crate::core::buildkit::Vox;
use crate::util::v3::{self, M3, V3};
use crate::util::Val;

use super::util::*;

pub const DAMAGE_SPEED: f64 = 7.0;
pub const DESTROY_SPEED: f64 = 18.0;
pub const STATION_DENSITY: f64 = 40.0;

/// E で使う印（家具・床の光る四角）
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    /// 部屋の収納箱（家の id）
    Chest(String),
    /// 工場の置き場（番号）
    Pad(usize),
    /// 工場の装置（番号）
    Machine(usize),
}

impl Tag {
    pub fn kind(&self) -> &'static str {
        match self {
            Tag::Chest(_) => "chest",
            Tag::Pad(_) => "pad",
            Tag::Machine(_) => "machine",
        }
    }
    pub fn index(&self) -> usize {
        match self {
            Tag::Pad(k) | Tag::Machine(k) => *k,
            Tag::Chest(_) => 0,
        }
    }
}

/// 街の箱 1 つ（街のローカル座標。A は行が軸）
#[derive(Clone, Debug)]
pub struct Part {
    pub c: V3,
    pub a: M3,
    pub e: V3,
    pub color: V3,
    pub neon: Option<V3>,
    pub collide: bool,
    /// 建物の番号（-1 は建物でない：地面・階段など）
    pub bld: i64,
    /// body / wall / glass / door / furn / stair / ground / neon / sign / decor / walk / found
    pub kind: String,
    /// 機能ブロックにする家具（{"def", "dir", "name", "state"}）
    pub dev: Option<Val>,
    pub tag: Option<Tag>,
}

/// NPC
#[derive(Clone, Debug)]
pub struct Npc {
    pub id: String,
    pub name: String,
    pub role: String,
    pub pos: V3,
    pub face: V3,
    pub up: V3,
    pub bld: i64,
    pub color: V3,
    pub visor: V3,
    pub wander: f64,
    pub phase: f64,
    pub speed: f64,
    pub talk: i64,
    pub talk_set: String,
    pub gossip: bool,
    /// 中にいる大都市圏の建物の id（大都市圏）
    pub inside: Option<String>,
}

/// 部屋
#[derive(Clone, Debug)]
pub struct Home {
    pub id: String,
    pub name: String,
    pub bld: i64,
    /// 戸口（街ローカル）
    pub door: V3,
    /// normal / station / view
    pub grade: String,
    pub inside: Option<String>,
}

/// ブロックにする箱：(中心, 軸, 半分の大きさ, 扉か, 素材, 機器)
#[derive(Clone, Debug)]
pub struct BBox {
    pub c: V3,
    pub a: M3,
    pub e: V3,
    pub door: bool,
    pub mat: Option<String>,
    pub dev: Option<Val>,
}

/// 崖の町の家 1 軒（i, j, 床, 土台の下, 階数, 壁, 扉の向き, バルコニー, 教会, 種）
#[derive(Clone, Debug)]
pub struct CliffHouse {
    pub i: i64,
    pub j: i64,
    pub base: i64,
    pub lo: i64,
    pub stories: i64,
    pub wall: String,
    /// 扉の向き（通りに面していない家は None）
    pub door: Option<(i64, i64)>,
    pub balcony: bool,
    pub church: bool,
    /// 坑道の入り口（崖の鉱山町）。山の中へ進む向き (x, z)
    pub adit: Option<(f64, f64)>,
    pub seed: i64,
}

/// 地下都市の家 1 軒（i, j, 階数, 壁, 扉の向き, 種）
#[derive(Clone, Debug)]
pub struct UnderHouse {
    pub i: i64,
    pub j: i64,
    pub stories: i64,
    pub wall: String,
    pub door: (i64, i64),
    pub seed: i64,
}

/// ブロックの構築物にする建物の中身
#[derive(Clone, Debug)]
pub enum BlockKind {
    /// 箱から作る（ビル・壁・家具・階段）。kind は body / wall / glass / furn / stair
    Boxes { kind: String, boxes: Vec<BBox> },
    /// 集落の建物（近くに来たときに形を作る）：(種類, x, z, 向き, 種)
    Lazy { kind: String, x: f64, z: f64, yaw: f64, seed: i64 },
    /// 崖の町の家並み（5×5 区画）
    Cliff { houses: Vec<CliffHouse>, ox: f64, oz: f64, y0: i64, style: String },
    /// 地下都市の家並み
    Under { houses: Vec<UnderHouse>, lamps: Vec<(i64, i64)>, tower: Option<i64>, ox: i64, oz: i64 },
    /// 層を重ねた町（多層の街・水上の町・海上リグ・地下街）の 5×5 区画
    Stack { town: Rc<super::stacked::Plan>, ci: usize, cj: usize },
    /// できあがったボクセル（原点・回転（列が軸）は街ローカル）
    Voxels { voxels: Rc<Vec<Vox>>, rot: M3, size: f64, name: String },
}

/// ブロックの構築物にする建物 1 つ
#[derive(Clone, Debug)]
pub struct BlockEntry {
    pub bld: i64,
    pub kind: BlockKind,
    /// 置き場所（街ローカル。Lazy・Cliff・Under・Voxels）と、近さの判定の半径
    pub origin: Option<V3>,
    pub radius: f64,
}

/// 区画の段差の階段（地図・案内用の覚え）
#[derive(Clone, Debug)]
pub struct Stair {
    pub kind: String,
    pub start: V3,
    pub e: V3,
    pub lo: f64,
    pub hi: f64,
    pub run: f64,
}

/// 壊れ具合を反映した、街のローカル座標の箱
#[derive(Clone, Debug, Default)]
pub struct Geom {
    pub c: Vec<V3>,
    pub e: Vec<V3>,
    pub live: Vec<bool>,
    pub st: Vec<i64>,
}

/// 世界座標の箱（当たり判定）：中心・軸・半分の大きさ・部品の番号
#[derive(Clone, Debug, Default)]
pub struct WorldBoxes {
    pub c: Vec<V3>,
    pub a: Vec<M3>,
    pub e: Vec<V3>,
    pub idx: Vec<usize>,
}

/// 大空洞（地下都市）
#[derive(Clone, Debug)]
pub struct Cavern {
    pub c: V3,
    pub a: f64,
    pub b: f64,
    pub fo: f64,
    pub entry: V3,
    pub rt: f64,
}

/// 街 1 つ。建物は街のローカル座標の箱。世界座標 = x + R @ local
#[derive(Clone, Debug)]
pub struct City {
    pub id: String,
    pub name: String,
    /// surface / orbit / wreck（墜落して止まったステーション）/ under
    pub kind: String,
    /// 生成元の天体（world.planets の番号）
    pub host: usize,
    pub x: V3,
    pub r: M3,
    pub v: V3,
    pub w: V3,
    pub parts: Vec<Part>,
    pub npcs: Vec<Npc>,
    pub homes: Vec<Home>,
    pub region: String,
    /// 建物ごとの状態 0=無事 1=壊れた 2=消えた（finish で数が決まる）
    pub state: Option<Vec<i64>>,
    pub version: u64,
    pub force: V3,
    pub torque: V3,
    pub impulse: V3,
    pub ang_impulse: V3,
    // ---- 種類ごとの欄（元は動的な属性）
    /// 集落・崖の町・地下都市・大都市圏の種類（village / farm / ... / cliff / under / metro / works）
    pub stype: String,
    /// 地域の計画の、元になった集落（年表と名前に使う）
    pub origin: Option<crate::land::region::chronicle::Origin>,
    pub fallen: bool,
    /// 惑星の番号（元の c.home）
    pub home: usize,
    /// 集落・崖の町の向き（行が軸）
    pub f: Option<M3>,
    pub blocks: Vec<BlockEntry>,
    /// 地面のくり抜き（惑星ローカルのカプセル (a, b, 半径)。坑道と、崖の折り返し階段の所）
    pub bores: Vec<(V3, V3, f64)>,
    pub links: Vec<((i64, i64), Option<(i64, i64)>, String)>,
    pub stairs: Vec<Stair>,
    /// 区画 → (台の高さ, 桟橋か)
    pub cells: Vec<((i64, i64), f64, bool)>,
    /// 消えない台座の建物番号（ステーション）
    pub core: Option<i64>,
    pub style: String,
    pub scenic: f64,
    /// 衰え 0..1（0.35 から空き家が崩れ始め、0.7 からは人が住まない）
    pub decay: f64,
    pub lots: usize,
    pub cavern: Option<Cavern>,
    /// 建物を含めた半径の代わり（大都市圏の街）
    pub block_radius: Option<f64>,
    // ---- finish で決まる
    pub radius: f64,
    pub mass: f64,
    pub inertia: M3,
    pub bldv: Vec<i64>,
    pub col: Vec<bool>,
    // ---- 覚え
    pub prices_cache: Option<indexmap::IndexMap<String, (f64, f64)>>,
    pub hc: Option<V3>,
    geom_cache: Option<(u64, Rc<Geom>)>,
    wb_cache: Option<(u64, V3, Rc<WorldBoxes>)>,
}

impl City {
    pub fn new(id: &str, name: &str, kind: &str, host: usize) -> City {
        City {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            host,
            x: [0.0; 3],
            r: v3::eye(),
            v: [0.0; 3],
            w: [0.0; 3],
            parts: vec![],
            npcs: vec![],
            homes: vec![],
            region: "plain".into(),
            state: None,
            version: 0,
            force: [0.0; 3],
            torque: [0.0; 3],
            impulse: [0.0; 3],
            ang_impulse: [0.0; 3],
            stype: String::new(),
            origin: None,
            fallen: false,
            home: host,
            f: None,
            blocks: vec![],
            bores: vec![],
            links: vec![],
            stairs: vec![],
            cells: vec![],
            core: None,
            style: String::new(),
            scenic: 0.0,
            decay: 0.0,
            lots: 0,
            cavern: None,
            block_radius: None,
            radius: 60.0,
            mass: 1e4,
            inertia: v3::eye(),
            bldv: vec![],
            col: vec![],
            prices_cache: None,
            hc: None,
            geom_cache: None,
            wb_cache: None,
        }
    }

    /// 箱を足す（街ローカル）。番号を返す
    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, c: V3, a: M3, e: V3, color: V3, neon: Option<V3>, collide: bool, bld: i64, kind: &str) -> usize {
        self.parts.push(Part { c, a, e, color, neon, collide, bld, kind: kind.into(), dev: None, tag: None });
        self.parts.len() - 1
    }

    /// 箱を並べ終えた：状態・質量などを作る
    pub fn finish(&mut self) {
        let n_b = self.parts.iter().map(|p| p.bld).max().unwrap_or(-1).max(-1) + 1;
        if self.state.is_none() {
            self.state = Some(vec![0; n_b as usize]);
        }
        self.bldv = self.parts.iter().map(|p| p.bld).collect();
        self.col = self.parts.iter().map(|p| p.collide).collect();
        let mut rad = f64::NEG_INFINITY;
        for p in &self.parts {
            rad = rad.max(norm(p.c) + norm(p.e));
        }
        self.radius = if self.parts.is_empty() { 1.0 } else { rad + 1.0 };
        let mut vol_sum = 0.0;
        let mut iner = 0.0;
        for p in self.parts.iter().filter(|p| p.collide) {
            let vol = 8.0 * p.e[0] * p.e[1] * p.e[2];
            vol_sum += vol;
            iner += vol * STATION_DENSITY * (p.c[0] * p.c[0] + p.c[1] * p.c[1] + p.c[2] * p.c[2]);
        }
        self.mass = (vol_sum * STATION_DENSITY).max(1e4);
        let i = iner.max(1e4);
        self.inertia = [[i, 0.0, 0.0], [0.0, i, 0.0], [0.0, 0.0, i]];
        self.geom_cache = None;
        self.wb_cache = None;
    }

    pub fn state(&self) -> &[i64] {
        self.state.as_deref().unwrap_or(&[])
    }
    pub fn state_mut(&mut self) -> &mut Vec<i64> {
        self.state.get_or_insert_with(Vec::new)
    }
    pub fn n_buildings(&self) -> usize {
        self.state().len()
    }
    /// 残っている建物の数
    pub fn alive(&self) -> usize {
        self.state().iter().filter(|&&s| s < 2).count()
    }
    pub fn is_moving(&self) -> bool {
        self.kind == "orbit"
    }
    pub fn point_velocity(&self, p: V3) -> V3 {
        add(self.v, cross(self.w, sub(p, self.x)))
    }
    /// 街ローカル → 世界
    pub fn to_world(&self, p: V3) -> V3 {
        add(self.x, v3::mv(&self.r, p))
    }
    /// 部品の建物の状態（建物でなければ 0）
    pub fn part_state(&self, k: usize) -> i64 {
        let b = self.parts[k].bld;
        if b < 0 {
            0
        } else {
            self.state().get(b as usize).copied().unwrap_or(0)
        }
    }

    /// 壊れ具合を反映した、街のローカル座標の箱（全部品）
    pub fn geom(&mut self) -> Rc<Geom> {
        if let Some((k, g)) = &self.geom_cache {
            if *k == self.version {
                return g.clone();
            }
        }
        let n = self.parts.len();
        let mut g = Geom { c: Vec::with_capacity(n), e: Vec::with_capacity(n), live: vec![true; n], st: vec![0; n] };
        for k in 0..n {
            let p = &self.parts[k];
            let st = self.part_state(k);
            g.st[k] = st;
            let (mut c, mut e) = (p.c, p.e);
            if st >= 2 {
                g.live[k] = false;
            }
            if st == 1 {
                let up = p.a[1];
                let h = e[1];
                let base = sub(c, scl(up, h));
                let nh = h * 0.55;
                c = add(base, scl(up, nh));
                e[1] = nh;
                if !matches!(p.kind.as_str(), "body" | "wall" | "furn") {
                    g.live[k] = false;
                }
            }
            g.c.push(c);
            g.e.push(e);
        }
        let g = Rc::new(g);
        self.geom_cache = Some((self.version, g.clone()));
        g
    }

    /// 世界座標の箱（collide_only：当たる物だけ）
    pub fn world_boxes(&mut self) -> Rc<WorldBoxes> {
        if !self.is_moving() {
            if let Some((k, x, wb)) = &self.wb_cache {
                if *k == self.version && *x == self.x {
                    return wb.clone();
                }
            }
        }
        let g = self.geom();
        let mut wb = WorldBoxes::default();
        for k in 0..self.parts.len() {
            if !g.live[k] || !self.col[k] {
                continue;
            }
            wb.c.push(add(self.x, v3::mv(&self.r, g.c[k])));
            let a = self.parts[k].a;
            wb.a.push([v3::mv(&self.r, a[0]), v3::mv(&self.r, a[1]), v3::mv(&self.r, a[2])]);
            wb.e.push(g.e[k]);
            wb.idx.push(k);
        }
        let wb = Rc::new(wb);
        if !self.is_moving() {
            self.wb_cache = Some((self.version, self.x, wb.clone()));
        }
        wb
    }

    /// 損傷：部品 part に速さ speed で当たった。状態が変わったら true
    pub fn hit(&mut self, part: usize, speed: f64) -> bool {
        let b = self.bldv.get(part).copied().unwrap_or(-1);
        if b < 0 || speed < DAMAGE_SPEED {
            return false;
        }
        let s = self.state().get(b as usize).copied().unwrap_or(0);
        let mut new = if speed >= DESTROY_SPEED || s == 1 { 2 } else { 1 };
        if Some(b) == self.core {
            new = 1;
        }
        if new > s {
            if let Some(x) = self.state_mut().get_mut(b as usize) {
                *x = new;
            }
            self.version += 1;
            return true;
        }
        false
    }

    /// 保存の形 {"b": {建物: 状態}, (動く街は) "kind", "x", "v", "R", "w"}
    pub fn to_state(&self) -> Val {
        let mut b = crate::util::Dict::new();
        for (k, &v) in self.state().iter().enumerate() {
            if v != 0 {
                b.insert(k.to_string(), Val::from(v));
            }
        }
        let mut d = crate::util::Dict::new();
        d.insert("b".into(), Val::Object(b));
        if self.kind != "surface" {
            d.insert("kind".into(), Val::from(self.kind.clone()));
            d.insert("x".into(), v3_val(self.x));
            d.insert("v".into(), v3_val(self.v));
            d.insert("R".into(), m3_val(&self.r));
            d.insert("w".into(), v3_val(self.w));
        }
        Val::Object(d)
    }

    pub fn load_state(&mut self, d: &Val) {
        if let Some(b) = d.get("b").and_then(|b| b.as_object()) {
            for (k, v) in b {
                let (Ok(k), Some(v)) = (k.parse::<usize>(), crate::util::val::as_i64(v)) else { continue };
                if let Some(x) = self.state_mut().get_mut(k) {
                    *x = v;
                }
            }
        }
        if d.get("x").is_some() {
            if let Some(k) = d.get("kind").and_then(|k| k.as_str()) {
                self.kind = k.into();
            }
            self.x = crate::util::val::as_v3(&d["x"]).unwrap_or(self.x);
            self.v = d.get("v").and_then(crate::util::val::as_v3).unwrap_or(self.v);
            self.r = d.get("R").and_then(as_m3).unwrap_or(self.r);
            self.w = d.get("w").and_then(crate::util::val::as_v3).unwrap_or(self.w);
        }
        self.version += 1;
    }
}

pub fn v3_val(p: V3) -> Val {
    crate::util::val::v3_val(p)
}
pub fn m3_val(m: &M3) -> Val {
    Val::Array(m.iter().map(|r| v3_val(*r)).collect())
}
pub fn as_m3(v: &Val) -> Option<M3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some([crate::util::val::as_v3(&a[0])?, crate::util::val::as_v3(&a[1])?, crate::util::val::as_v3(&a[2])?])
}
