//! 機器の動作（担当：機器）：配管のつながり（区画とバルブ）・空洞・毎ティックの機器の計算・E キーの操作。
//!
//! 電力（配線は要らない。同じ構築物で共有）、配管（となりどうしの配管の機器が要る）とバルブ、
//! アクチュエーターも配管と同じく燃料・物資を通す（結合している出力面の先へも。分離すると通らない）、
//! 推進機（点火・燃焼・発電）・精錬機・加工機（物資の受け渡し）・通気口・気密。
//!
//! 推進機：点火のときだけ電気を使い（ignite_energy）、燃えている間は燃料を使って推力と電気（power_output）を出す。
//!   タンクと直接（配管で）つながっていると、点火したら燃料が尽きるまで全開で燃える（固体ロケットのように止められない）。
//!   あいだにバルブを入れると、バルブの開き具合で燃料の量（＝推力）を変えられ、閉じると消える。
//! 精錬機・加工機：原料は配管でつながった所（タンク・ほかの機械の作った物）から受け取り、作った物は自分の中にためる。
//!   タンクは、つながった機械が作った燃料などの流れる物を受け取る。バルブを閉じると、その先へは流れない。

use std::collections::{HashMap, HashSet, VecDeque};

use indexmap::IndexMap;

use crate::core::construct::{Cell, Construct, PowerStatus, DIRS};
use crate::core::world::World;
use crate::util::v3::{self, M3, V3};
use crate::util::val::{num, obj_mut};
use crate::util::{Dict, Val, ValExt};

// ---------------------------------------------------------------------------
// 構築物の小さな問い合わせ（機器の計算で使う）
// ---------------------------------------------------------------------------

/// ボクセル i の真ん中（8 頂点の平均）
pub fn vox_center(c: &Construct, i: usize) -> V3 {
    let mut s = [0.0; 3];
    for k in 0..8 {
        s = v3::add(s, c.pos[8 * i + k]);
    }
    v3::scl(s, 1.0 / 8.0)
}

/// ボクセル i のローカル軸（行が x, y, z 軸。単位ベクトル）
pub fn vox_frame(c: &Construct, i: usize) -> M3 {
    frame_of(&c.pos[8 * i..8 * i + 8])
}

/// 8 頂点 → 軸
pub fn frame_of(b: &[V3]) -> M3 {
    let mut out = [[0.0; 3]; 3];
    for (ax, (hi, lo)) in [([1, 3, 5, 7], [0, 2, 4, 6]), ([2, 3, 6, 7], [0, 1, 4, 5]), ([4, 5, 6, 7], [0, 1, 2, 3])].iter().enumerate() {
        let mut s = [0.0; 3];
        for q in 0..4 {
            s = v3::add(s, v3::sub(b[hi[q]], b[lo[q]]));
        }
        let e = v3::scl(s, 0.25);
        let l = v3::norm(e).max(1e-9);
        out[ax] = v3::scl(e, 1.0 / l);
    }
    out
}

/// ボクセル i の向き d の軸（世界での向き）
pub fn world_axis(c: &Construct, i: usize, d: usize) -> V3 {
    let f = vox_frame(c, i);
    let s = if d % 2 == 0 { 1.0 } else { -1.0 };
    v3::scl(f[(d / 2).min(2)], s)
}

/// その種類（定義の type）の機器のボクセル番号
pub fn dev_ids(c: &Construct, kind: &str) -> Vec<usize> {
    // 種類ごとの控え（by_type）が今の形の物なら、それを使う（機器の多い電車で毎回数えると重い。X-96）
    if let Some((k, v)) = &c.devc.bytype {
        if *k == (c.version, c.n()) {
            return v.iter().find(|x| x.0 == kind).map_or_else(Vec::new, |x| x.1.clone());
        }
    }
    (0..c.devs.len()).filter(|&i| c.dev_type(i) == Some(kind)).collect()
}

/// アンカーで固定されているか
pub fn anchored(c: &Construct) -> bool {
    !dev_ids(c, "anchor").is_empty()
}

/// 機器の定義の params（無ければ空）
pub fn params_of(dd: &Val) -> &Val {
    static EMPTY: std::sync::OnceLock<Val> = std::sync::OnceLock::new();
    match dd.get("params") {
        Some(p) if p.is_object() => p,
        _ => EMPTY.get_or_init(|| Val::Object(Dict::new())),
    }
}

// ---------------------------------------------------------------------------
// 構築物ごとの覚え
// ---------------------------------------------------------------------------

/// 配管の区画・バルブのつながりの節（区画か、バルブ）
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Node {
    S(usize),
    V(usize),
}

/// 気密の空洞
#[derive(Clone, Debug)]
pub struct Cavity {
    pub cells: Vec<Cell>,
    /// 代表のセル（いちばん小さい物）
    pub rep: Cell,
    /// 体積（m³）
    pub volume: f64,
}

/// 配管のつながり（区画とバルブ）・空洞
#[derive(Clone, Debug, Default)]
pub struct Networks {
    /// ボクセル → 区画の番号（バルブは入らない）
    pub pipe_of: HashMap<usize, usize>,
    /// 区画ごとの機器
    pub pipes: Vec<Vec<usize>>,
    /// バルブのボクセル → となりの区画・バルブ（ボクセルの番号の順）
    pub valve_adj: Vec<(usize, Vec<Node>)>,
    /// 区画 → となりのバルブ
    pub seg_adj: Vec<Vec<usize>>,
    pub cavities: Vec<Cavity>,
    /// セル → 空洞の番号
    pub cavity_of: HashMap<Cell, usize>,
}

/// 構築物ごとの機器の覚え（配管の区画・空洞・機器の計画）
#[derive(Default)]
pub struct DevCache {
    pub net: Option<Networks>,
    /// 配管を数え直した回数（計画の作り直しに使う）
    pub net_gen: u64,
    /// 種類ごとの機器の番号：((版, ボクセル数), [(種類, [番号])])
    pub bytype: Option<((u64, usize), Vec<(String, Vec<usize>)>)>,
    /// 機器の計画：((版, ボクセル数, 配管の回, 扉の版), 計画)
    pub plan: Option<((u64, usize, u64, u64), Plan)>,
}

/// 配管のつながり・空洞を数え直す（形が変わったとき）
pub fn dev_rebuild_networks(c: &mut Construct) {
    let n = c.n();
    let reg = c.reg.clone();
    let kind: Vec<Option<char>> = (0..n)
        .map(|i| {
            let d = c.devs.get(i)?.as_ref()?;
            let dd = reg.device(&d.def)?;
            if !dd.b("pipe_port", false) {
                return None;
            }
            Some(if dd.s("type", "") == "valve" { 'v' } else { 'p' })
        })
        .collect();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    // 結合（アクチュエーターで格子がずれてつないだ所 extras も含む）：配管の機器どうしなら流れる
    for k in c.links.iter().chain(c.extras.keys()) {
        let (Some(&ia), Some(&ib)) = (c.index.get(&k.0), c.index.get(&k.1)) else { continue };
        if ia >= n || ib >= n || kind[ia].is_none() || kind[ib].is_none() {
            continue;
        }
        if kind[ia] == Some('p') && kind[ib] == Some('p') {
            let (ra, rb) = (find(&mut parent, ia), find(&mut parent, ib));
            if ra != rb {
                parent[ra] = rb;
            }
        } else {
            pairs.push((ia, ib));
        }
    }
    // 区画（最初に出てきた順）
    let mut net = Networks::default();
    let mut gpos: HashMap<usize, usize> = HashMap::new();
    for i in 0..n {
        if kind[i] == Some('p') {
            let r = find(&mut parent, i);
            match gpos.get(&r) {
                Some(&g) => net.pipes[g].push(i),
                None => {
                    gpos.insert(r, net.pipes.len());
                    net.pipes.push(vec![i]);
                }
            }
        }
    }
    for (k, members) in net.pipes.iter().enumerate() {
        for &m in members {
            net.pipe_of.insert(m, k);
        }
    }
    net.seg_adj = vec![Vec::new(); net.pipes.len()];
    let mut vpos: HashMap<usize, usize> = HashMap::new();
    for i in 0..n {
        if kind[i] == Some('v') {
            vpos.insert(i, net.valve_adj.len());
            net.valve_adj.push((i, Vec::new()));
        }
    }
    for (ia, ib) in pairs {
        for (v, o) in [(ia, ib), (ib, ia)] {
            if kind[v] != Some('v') {
                continue;
            }
            let node = if kind[o] == Some('v') { Node::V(o) } else { Node::S(net.pipe_of[&o]) };
            let list = &mut net.valve_adj[vpos[&v]].1;
            if !list.contains(&node) {
                list.push(node);
            }
            if let Node::S(s) = node {
                if !net.seg_adj[s].contains(&v) {
                    net.seg_adj[s].push(v);
                }
            }
        }
    }
    // 空洞
    let vol1 = c.size.powi(3);
    let mut old_density: HashMap<Cell, f64> = HashMap::new();
    if let Some(old) = &c.devc.net {
        for cav in &old.cavities {
            let air = c.cavity_air.get(&cav.rep).copied().unwrap_or(0.0);
            let dens = air / cav.volume.max(1e-9);
            for cell in &cav.cells {
                old_density.insert(*cell, dens);
            }
        }
    }
    // 開いている扉は空き（気密が破れる。A-14）
    let open = open_doors(c);
    let cav_cells: Vec<Cell> = c.cells.iter().zip(&open).filter(|(_, o)| !**o).map(|(c, _)| *c).collect();
    let cavs = crate::core::airtight::find_cavities(&cav_cells);
    let mut new_air: HashMap<Cell, f64> = HashMap::new();
    for (k, cs) in cavs.into_iter().enumerate() {
        let rep = cs.iter().copied().min().unwrap_or([0, 0, 0]);
        let volume = cs.len() as f64 * vol1;
        let air = if !old_density.is_empty() {
            cs.iter().map(|x| old_density.get(x).copied().unwrap_or(0.0)).sum::<f64>() * vol1
        } else {
            c.cavity_air.get(&rep).copied().unwrap_or(0.0)
        };
        new_air.insert(rep, air);
        for x in &cs {
            net.cavity_of.insert(*x, k);
        }
        net.cavities.push(Cavity { cells: cs, rep, volume });
    }
    c.cavity_air = new_air;
    // 物理（浮力）にも空洞を渡す
    c.set_cavities(net.cavities.iter().map(|cv| cv.cells.clone()).collect());
    c.devc.net = Some(net);
    c.devc.net_gen += 1;
    c.dirty = false;
}

/// ボクセルごとの「開いている扉」（形・当たり判定・気密から外す。A-14）
pub use crate::core::shape::open_doors;

fn ensure_net(c: &mut Construct) {
    if c.dirty || c.devc.net.is_none() {
        dev_rebuild_networks(c);
    }
}

/// その資源が流れる物（燃料・空気・水など）か
pub fn dev_is_fluid(reg: &crate::core::registry::Registry, res: &str) -> bool {
    reg.is_fluid(res)
}

/// 扉 i と、それにつながった扉（となりどうしの扉の集まり）をまとめて開ける／閉める。形・気密を作り直す。扉の数を返す（A-14）
pub fn door_set(c: &mut Construct, i: usize, open: bool) -> usize {
    let n = c.n();
    let is_door: Vec<bool> = (0..n).map(|k| c.dev_type(k) == Some("door")).collect();
    let mut seen = vec![false; n];
    let mut stack = vec![i];
    let mut group = vec![];
    while let Some(k) = stack.pop() {
        if k >= n || seen[k] || !is_door[k] {
            continue;
        }
        seen[k] = true;
        group.push(k);
        for d in DIRS {
            let q = [c.cells[k][0] + d[0], c.cells[k][1] + d[1], c.cells[k][2] + d[2]];
            if let Some(&j) = c.index.get(&q) {
                stack.push(j);
            }
        }
    }
    let v = if open { 1.0 } else { 0.0 };
    for &k in &group {
        if let Some(d) = c.devs[k].as_mut() {
            d.state.insert("open".into(), num(v));
        }
    }
    c.refresh_shape();
    group.len()
}

/// バルブの開き具合（0〜1）
pub fn dev_valve_opening(st: &Dict) -> f64 {
    st.f("open", 1.0).clamp(0.0, 1.0)
}

fn recipes_of(dd: &Val) -> &[Val] {
    params_of(dd).list("recipes")
}

/// 選んだレシピの番号（P で選ぶ。None＝自動：原料があるものから順に。X-82）
pub fn chosen_recipe(st: &Dict, n: usize) -> Option<usize> {
    st.get("recipe").and_then(|v| v.as_i64()).filter(|k| (0..n as i64).contains(k)).map(|k| k as usize)
}

/// 今の設定で精錬機・加工機に入れる原料（自動のときは、"pick" の付いたレシピの原料を入れない：
/// ケイ砂・水・石のように、そのままでも使う物を勝手に溶かさない）
pub fn dev_proc_inputs(dd: &Val, st: &Dict) -> Vec<String> {
    let rs = recipes_of(dd);
    let pick = chosen_recipe(st, rs.len());
    let mut out: Vec<String> = vec![];
    for (j, r) in rs.iter().enumerate() {
        if !pick.map_or(!r.b("pick", false), |p| p == j) {
            continue;
        }
        for k in r.get("in").and_then(|v| v.as_object()).into_iter().flat_map(|o| o.keys()) {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
    }
    out
}

/// 区画の中のタンク（バルブの先は見ない）：(ボクセル, 中身, 容量)
pub fn dev_tanks_in(c: &Construct, net_id: Option<usize>) -> Vec<(usize, Dict, f64)> {
    let mut out = vec![];
    let (Some(s), Some(net)) = (net_id, c.devc.net.as_ref()) else { return out };
    for &i in net.pipes.get(s).map(|v| v.as_slice()).unwrap_or(&[]) {
        let Some(d) = c.devs.get(i).and_then(|d| d.as_ref()) else { continue };
        let Some(dd) = c.reg.device(&d.def) else { continue };
        if dd.s("type", "") == "tank" {
            let cap = params_of(dd).f("capacity", 0.0);
            let cont = d.state.get("contents").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            out.push((i, cont, cap));
        }
    }
    out
}

/// 区画の中のタンクの res の合計
pub fn dev_fluid_amount(c: &Construct, net_id: Option<usize>, res: &str) -> f64 {
    dev_tanks_in(c, net_id).iter().map(|t| t.1.f(res, 0.0)).sum()
}

/// 構築物の精錬機・加工機に入っている物の合計（表示・スクリプトの api.storage 用）
pub fn dev_storage_total(c: &Construct) -> IndexMap<String, f64> {
    let mut out: IndexMap<String, f64> = c.storage.iter().map(|(k, v)| (k.clone(), num_of(Some(v)).unwrap_or(0.0))).collect();
    for d in c.devs.iter().flatten() {
        if let Some(st) = d.state.get("store").and_then(|v| v.as_object()) {
            for (k, v) in st {
                let x = num_of(Some(v)).unwrap_or(0.0);
                if x > 1e-9 {
                    *out.entry(k.clone()).or_insert(0.0) += x;
                }
            }
        }
    }
    out
}

/// ボクセル i の向き d の軸（世界での向き）
pub fn dev_world_axis(c: &Construct, i: usize, d: usize) -> V3 {
    world_axis(c, i, d)
}

fn adjacent_cavity(c: &Construct, net: &Networks, i: usize) -> Option<usize> {
    let cell = c.cells[i];
    for d in DIRS {
        if let Some(&k) = net.cavity_of.get(&[cell[0] + d[0], cell[1] + d[1], cell[2] + d[2]]) {
            return Some(k);
        }
    }
    None
}

fn note(c: &mut Construct, text: String) {
    if !c.notes.contains(&text) {
        c.notes.push(text);
    }
}

/// 空洞ごとの (代表のセル, セルの数, 気圧 kPa)
pub fn dev_cavity_report(c: &mut Construct) -> Vec<(Cell, usize, f64)> {
    ensure_net(c);
    let Some(net) = &c.devc.net else { return vec![] };
    net.cavities
        .iter()
        .map(|cav| {
            let a = c.cavity_air.get(&cav.rep).copied().unwrap_or(0.0);
            (cav.rep, cav.cells.len(), crate::core::airtight::pressure_kpa(a, cav.volume))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 1 ティックの計算（電力・推進機・配管の流れ・精錬機・通気口）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum T {
    Crank,
    Battery,
    Generator,
    Thruster,
    Computer,
    Actuator,
    Processor,
    AirVent,
    Antenna,
    Light,
    Custom,
    Tank,
    Other,
}

impl T {
    pub fn of(s: &str) -> T {
        match s {
            "crank" => T::Crank,
            "battery" => T::Battery,
            "generator" => T::Generator,
            "thruster" => T::Thruster,
            "computer" => T::Computer,
            "actuator" => T::Actuator,
            "processor" => T::Processor,
            "air_vent" => T::AirVent,
            "antenna" => T::Antenna,
            "light" => T::Light,
            "custom" => T::Custom,
            "tank" => T::Tank,
            _ => T::Other,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Recipe {
    pub inp: Vec<(String, f64)>,
    pub out: Vec<(String, f64)>,
    pub time: f64,
    pub power: Option<f64>,
    /// P で選んだときだけ動かす（自動では動かさない）
    pub pick: bool,
}

/// 計画の中の機器 1 つ（形が変わるまで変わらない値）
#[derive(Clone, Debug)]
pub struct Dev {
    pub vox: usize,
    pub t: T,
    pub name: String,
    pub dir: usize,
    pub electric: bool,
    pub power_use: f64,
    pub capacity: f64,
    pub output: f64,
    /// 太陽光で発電する（夜・日陰では発電しない）
    pub solar: bool,
    pub fuel: String,
    pub fuel_rate: f64,
    pub thrust: f64,
    pub power_output: f64,
    pub ignite_energy: f64,
    pub max_flow: f64,
    pub recipes: Vec<Recipe>,
    /// 通気口
    pub rate: f64,
    /// 空気を吸う推進機（ジェット。A-01）：推力は空気の密度（地表 1）に比例し、真空では点かない
    pub air_breathing: bool,
    pub target_kpa: f64,
    /// 通気口のとなりの空洞
    pub cavity: Option<usize>,
}

/// 構築物 1 つの機器のまとめ（形が変わるまで変わらない：種類・数値の設定・配管の区画とバルブ）
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub devs: Vec<Dev>,
    /// ボクセル番号 → devs の番号
    pub at: HashMap<usize, usize>,
    pub pipe_of: HashMap<usize, usize>,
    pub pipes: Vec<Vec<usize>>,
    pub valve_adj: HashMap<usize, Vec<Node>>,
    /// バルブ（valve_adj の順）
    pub valves: Vec<usize>,
    pub seg_adj: HashMap<usize, Vec<usize>>,
    pub fluids: HashSet<String>,
    pub cav_volume: Vec<f64>,
    /// devs と同じ順のボクセル番号
    pub order: Vec<usize>,
}

const LOCAL_FRACTION: f64 = 0.15;
const ATM_KPA: f64 = 101.3;
const AIR_DENSITY_1ATM: f64 = 1.2;

/// 数の値（数と真偽だけ。Python の float の取り出しと同じ）
fn num_of(v: Option<&Val>) -> Option<f64> {
    match v? {
        Val::Number(n) => n.as_f64(),
        Val::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn gf(st: &Dict, k: &str, dflt: f64) -> f64 {
    num_of(st.get(k)).unwrap_or(dflt)
}

fn gb(st: &Dict, k: &str, dflt: bool) -> bool {
    match st.get(k) {
        Some(v) => crate::util::val::truthy(v),
        None => dflt,
    }
}

fn sf(st: &mut Dict, k: &str, v: f64) {
    st.insert(k.to_string(), num(v));
}

fn sb(st: &mut Dict, k: &str, v: bool) {
    st.insert(k.to_string(), Val::Bool(v));
}

fn pop_truthy(st: &mut Dict, k: &str) -> bool {
    st.remove(k).map_or(false, |v| crate::util::val::truthy(&v))
}

fn pop_f(st: &mut Dict, k: &str) -> f64 {
    st.remove(k).map_or(0.0, |v| num_of(Some(&v)).unwrap_or(0.0))
}

fn dsum(d: &Dict) -> f64 {
    d.values().map(|v| num_of(Some(v)).unwrap_or(0.0)).sum()
}

/// 物を出せる箱（タンクの中身か、精錬機の作った物）
#[derive(Clone, Copy)]
enum Box_ {
    Tank(usize),
    Store(usize),
}

impl Box_ {
    fn get<'a>(&self, st: &'a mut [Dict]) -> &'a mut Dict {
        match *self {
            Box_::Tank(k) => obj_mut(&mut st[k], "contents"),
            Box_::Store(k) => obj_mut(&mut st[k], "store"),
        }
    }
}

/// 1 ティックの流れ（バルブを通れる残りの量）
struct Flow<'a> {
    p: &'a Plan,
    rem: HashMap<usize, f64>,
    opened: HashSet<usize>,
}

impl<'a> Flow<'a> {
    fn new(p: &'a Plan, st: &[Dict], dt: f64) -> Self {
        let mut rem = HashMap::new();
        let mut opened = HashSet::new();
        for &v in &p.valves {
            let mf = p.at.get(&v).map(|&k| p.devs[k].max_flow).unwrap_or(6.0);
            let o = p.at.get(&v).map(|&k| gf(&st[k], "open", 1.0)).unwrap_or(1.0).clamp(0.0, 1.0);
            let r = o * mf * dt;
            rem.insert(v, r);
            if r > 0.0 {
                opened.insert(v);
            }
        }
        Flow { p, rem, opened }
    }

    /// 機器（ボクセル i）から届く区画を近い順に：[(区画, 通ったバルブ)]
    fn reach(&self, i: usize, by_open: bool) -> Vec<(usize, Vec<usize>)> {
        let p = self.p;
        let start = if let Some(&s) = p.pipe_of.get(&i) {
            Node::S(s)
        } else if p.valve_adj.contains_key(&i) {
            Node::V(i)
        } else {
            return Vec::new();
        };
        let mut seen: HashSet<Node> = HashSet::new();
        seen.insert(start);
        let mut out = Vec::new();
        let mut q: VecDeque<(Node, Vec<usize>)> = VecDeque::new();
        q.push_back((start, Vec::new()));
        while let Some((node, mut path)) = q.pop_front() {
            let nbrs: Vec<Node> = match node {
                Node::S(s) => {
                    out.push((s, path.clone()));
                    p.seg_adj.get(&s).map(|v| v.iter().map(|&x| Node::V(x)).collect()).unwrap_or_default()
                }
                Node::V(v) => {
                    if !path.contains(&v) {
                        path.push(v);
                    }
                    let closed = if by_open { !self.opened.contains(&v) } else { self.rem.get(&v).copied().unwrap_or(0.0) <= 1e-12 };
                    if closed {
                        continue;
                    }
                    p.valve_adj.get(&v).cloned().unwrap_or_default()
                }
            };
            for nb in nbrs {
                if seen.insert(nb) {
                    q.push_back((nb, path.clone()));
                }
            }
        }
        out
    }

    fn cap(&self, path: &[usize]) -> f64 {
        path.iter().map(|v| self.rem.get(v).copied().unwrap_or(0.0)).fold(f64::INFINITY, f64::min)
    }

    fn use_(&mut self, path: &[usize], amount: f64) {
        for v in path {
            if let Some(r) = self.rem.get_mut(v) {
                *r -= amount;
            }
        }
    }

    /// 区画 seg の中で res を出せる所（タンクの中身・精錬機の作った物）
    fn sources(&self, st: &[Dict], seg: usize, res: &str, tank: bool, proc_: bool, exclude: usize) -> Vec<Box_> {
        let mut out = Vec::new();
        for &i in &self.p.pipes[seg] {
            if i == exclude {
                continue;
            }
            let Some(&k) = self.p.at.get(&i) else { continue };
            let d = &self.p.devs[k];
            let has = |key: &str| st[k].get(key).and_then(|v| v.as_object()).map_or(0.0, |o| gf(o, res, 0.0)) > 0.0;
            if d.t == T::Tank && tank {
                if has("contents") {
                    out.push(Box_::Tank(k));
                }
            } else if d.t == T::Processor && proc_ && has("store") && gives(d, &st[k], res) {
                out.push(Box_::Store(k));
            }
        }
        out
    }

    fn valves_to(&self, st: &[Dict], i: usize, res: &str) -> Vec<usize> {
        for (seg, path) in self.reach(i, false) {
            if !self.sources(st, seg, res, true, true, i).is_empty() {
                let mut v = path;
                v.sort_unstable();
                v.dedup();
                return v;
            }
        }
        Vec::new()
    }

    #[allow(clippy::too_many_arguments)]
    fn pull(&mut self, st: &mut [Dict], i: usize, res: &str, amount: f64, tank: bool, proc_: bool, dry: bool) -> f64 {
        if amount <= 0.0 {
            return 0.0;
        }
        let mut got = 0.0;
        for (seg, path) in self.reach(i, dry) {
            let cap = if dry { amount - got } else { self.cap(&path).min(amount - got) };
            if cap <= 1e-12 {
                continue;
            }
            let mut took = 0.0;
            // つながったタンクからは、残りの量に比例して同時に減らす（1 つずつ空にすると、ロケットの重心が片寄る。X-76）
            let src = self.sources(st, seg, res, tank, proc_, i);
            let total: f64 = src.iter().filter(|b| matches!(b, Box_::Tank(_))).map(|b| gf(b.get(st), res, 0.0)).sum();
            let share = if total > cap { cap / total } else { 1.0 };
            for bx in src {
                let even = matches!(bx, Box_::Tank(_));
                let b = bx.get(st);
                let have = gf(b, res, 0.0);
                let t = if even { have * share } else { have }.min(cap - took);
                if t > 0.0 {
                    if !dry {
                        sf(b, res, have - t);
                    }
                    took += t;
                }
                if took >= cap - 1e-12 {
                    break;
                }
            }
            if took > 0.0 {
                if !dry {
                    self.use_(&path, took);
                }
                got += took;
            }
            if got >= amount - 1e-12 {
                break;
            }
        }
        got
    }

    fn put_tanks(&mut self, st: &mut [Dict], i: usize, res: &str, amount: f64) -> f64 {
        let mut put = 0.0;
        for (seg, path) in self.reach(i, false) {
            let cap = self.cap(&path).min(amount - put);
            if cap <= 1e-12 {
                continue;
            }
            let mut done = 0.0;
            for &kv in &self.p.pipes[seg] {
                let Some(&k) = self.p.at.get(&kv) else { continue };
                let d = &self.p.devs[k];
                if kv == i || d.t != T::Tank {
                    continue;
                }
                let cont = obj_mut(&mut st[k], "contents");
                let free = d.capacity - dsum(cont);
                let add = free.min(cap - done);
                if add > 0.0 {
                    let cur = gf(cont, res, 0.0);
                    sf(cont, res, cur + add);
                    done += add;
                }
                if done >= cap - 1e-12 {
                    break;
                }
            }
            if done > 0.0 {
                self.use_(&path, done);
                put += done;
            }
            if put >= amount - 1e-12 {
                break;
            }
        }
        put
    }
}

/// 今の設定で動かすレシピか（自動のときは "pick" の付いた物を除く）
fn usable(rs: &[Recipe], pick: Option<usize>, j: usize) -> bool {
    pick.map_or(!rs[j].pick, |p| p == j)
}

/// 精錬機・加工機が、作った物として res を配管に出すか（今の設定の原料は出さない）
fn gives(d: &Dev, st: &Dict, res: &str) -> bool {
    let pick = chosen_recipe(st, d.recipes.len());
    let has = |v: &[(String, f64)]| v.iter().any(|x| x.0 == res);
    d.recipes.iter().any(|r| has(&r.out)) && !(0..d.recipes.len()).any(|j| usable(&d.recipes, pick, j) && has(&d.recipes[j].inp))
}

fn ready_recipe<'b>(d: &'b Dev, st: &Dict) -> Option<(usize, &'b Recipe)> {
    let rs = &d.recipes;
    if rs.is_empty() {
        return None;
    }
    let store = st.get("store").and_then(|v| v.as_object());
    let get = |k: &str| store.map_or(0.0, |s| gf(s, k, 0.0));
    let total = store.map_or(0.0, dsum);
    let start = (gf(st, "next", 0.0) as i64).rem_euclid(rs.len() as i64) as usize;
    let pick = chosen_recipe(st, rs.len());
    for k in 0..rs.len() {
        let j = (start + k) % rs.len();
        if !usable(rs, pick, j) {
            continue;
        }
        let r = &rs[j];
        if !r.inp.iter().all(|(n, v)| get(n) >= *v) {
            continue;
        }
        let after = total - r.inp.iter().map(|x| x.1).sum::<f64>() + r.out.iter().map(|x| x.1).sum::<f64>();
        if after <= d.capacity + 1e-9 {
            return Some((j, r));
        }
    }
    None
}

fn busy(st: &Dict) -> bool {
    (gf(st, "ext_target", 0.0) - gf(st, "ext", 0.0)).abs() > 1e-4 || (gf(st, "angle_target", 0.0) - gf(st, "angle", 0.0)).abs() > 1e-3
}

/// ボクセル i の向き dir の軸（頂点の位置から）
fn axis_of(pos: &[V3], i: usize, dir: usize) -> V3 {
    let f = frame_of(&pos[8 * i..8 * i + 8]);
    v3::scl(f[(dir / 2).min(2)], if dir % 2 == 0 { 1.0 } else { -1.0 })
}

/// 点にかかる力を、構築物全体に剛体と同じように分けてかける（LOCAL_FRACTION だけはその場のボクセルに）
fn apply_point_forces(pos: &[V3], mass: &[f64], force: &mut [V3], forces: &[(usize, V3)]) {
    use nalgebra::{Matrix3, Vector3};
    let nv = mass.len().min(pos.len()).min(force.len());
    let msum: f64 = mass[..nv].iter().sum();
    if msum <= 0.0 {
        return;
    }
    let mut com = [0.0; 3];
    for i in 0..nv {
        com = v3::madd(com, pos[i], mass[i]);
    }
    com = v3::scl(com, 1.0 / msum);
    let mut inertia = Matrix3::identity() * 1e-6;
    for i in 0..nv {
        let d = v3::sub(pos[i], com);
        let r = Vector3::new(d[0], d[1], d[2]);
        inertia += (Matrix3::identity() * r.dot(&r) - r * r.transpose()) * mass[i];
    }
    let iinv = inertia.try_inverse().unwrap_or_else(Matrix3::zeros);
    let mut lin = Vector3::zeros();
    let mut tau = Vector3::zeros();
    let comv = Vector3::new(com[0], com[1], com[2]);
    for &(i, f) in forces {
        for k in 0..8 {
            force[8 * i + k] = v3::madd(force[8 * i + k], f, LOCAL_FRACTION / 8.0);
        }
        let fr = Vector3::new(f[0], f[1], f[2]) * (1.0 - LOCAL_FRACTION);
        lin += fr;
        let mut c = Vector3::zeros();
        for k in 0..8 {
            let p = pos[8 * i + k];
            c += Vector3::new(p[0], p[1], p[2]) / 8.0;
        }
        tau += (c - comv).cross(&fr);
    }
    let alpha = iinv * tau;
    for i in 0..nv {
        let d = v3::sub(pos[i], com);
        let r = Vector3::new(d[0], d[1], d[2]);
        let acc = lin / msum + alpha.cross(&r);
        for a in 0..3 {
            force[i][a] += mass[i] * acc[a];
        }
    }
}

/// 推進機の出力の上限（機器の設定 P で決める。0.01〜1。機体を傾ける・回すのに、弱くして使う。X-77）
pub fn thrust_limit(st: &Dict) -> f64 {
    st.f("limit", 1.0).clamp(0.01, 1.0)
}

/// 1 ティックの結果
#[derive(Clone, Debug, Default)]
pub struct TickResult {
    pub production: f64,
    pub demand: f64,
    pub stored: f64,
    pub capacity: f64,
    pub ratio: f64,
    /// 電力が来た機器のボクセル番号
    pub powered: Vec<usize>,
    pub notes: Vec<String>,
}

/// 機器の 1 ティックの本体。st：plan.devs と同じ順の状態。cav_air：空洞ごとの空気（書き換える）。air：その場の空気の密度（地表 1）。
/// sun：その場の日の当たり方（0〜1。太陽光パネルの発電）
#[allow(clippy::too_many_arguments)]
pub fn plan_update(p: &Plan, st: &mut [Dict], dt: f64, pos: &[V3], mass: &[f64], force: &mut [V3], cav_air: &mut [f64], air: f64, sun: f64) -> TickResult {
    let mut notes: Vec<String> = Vec::new();
    let mut note = |s: String| {
        if !notes.contains(&s) {
            notes.push(s);
        }
    };
    let mut flow = Flow::new(p, st, dt);
    let of = |t: T| p.devs.iter().enumerate().filter(move |(_, d)| d.t == t).map(|(k, _)| k);
    // ---- 電力（手回し・太陽光） ----
    let mut crank = 0.0;
    for k in of(T::Crank) {
        crank += pop_f(&mut st[k], "pending");
    }
    let bats: Vec<usize> = of(T::Battery).collect();
    let mut stored: f64 = bats.iter().map(|&k| gf(&st[k], "charge", 0.0)).sum::<f64>() + 0.0; // 空の和の -0 を 0 に
    let capacity: f64 = bats.iter().map(|&k| p.devs[k].capacity).sum::<f64>() + 0.0;
    let mut production = 0.0;
    for k in of(T::Generator) {
        // 太陽光パネルは、日の当たる分だけ発電する（夜は 0。X-98）
        let light = if p.devs[k].solar { sun } else { 1.0 };
        let on = gb(&st[k], "enabled", true) && light > 0.0;
        sb(&mut st[k], "active", on);
        if on {
            production += p.devs[k].output * light;
        }
    }
    // ---- 推進機 ----
    let mut ignite_cost = 0.0;
    let pool = stored + crank + production * dt;
    let mut point_forces: Vec<(usize, V3)> = Vec::new();
    let mut burning: Vec<(usize, f64)> = Vec::new();
    for k in of(T::Thruster) {
        let d = &p.devs[k];
        // 点ける：プログラム（ignite）か、操縦席のホットバーで噴射を ON にした物（manual）。キーだけでは点かない
        let want = pop_truthy(&mut st[k], "ignite") || gb(&st[k], "manual", false);
        let asked = pop_truthy(&mut st[k], "_ask");
        if want && !gb(&st[k], "lit", false) {
            let e = d.ignite_energy;
            if flow.pull(st, d.vox, &d.fuel, 1e-6, true, true, true) <= 0.0 {
                st[k].insert("error".into(), Val::from("燃料が届いていません（燃料の入ったタンクとつなぐ・間のバルブを開ける）"));
            } else if pool - ignite_cost < e {
                st[k].insert("error".into(), Val::from(format!(
                    "電気が足りず点火できません（点火に {:.0} kJ 要ります。バッテリー・太陽光パネル・手回し発電機を同じ構築物に付ける）",
                    e / 1000.0)));
            } else {
                ignite_cost += e;
                sb(&mut st[k], "lit", true);
                st[k].remove("error");
                if asked {
                    note(format!("{}: 点火しました", d.name));
                }
            }
            if asked && !gb(&st[k], "lit", false) {
                let err = st[k].s("error", "").to_string();
                note(format!("{}: {}", d.name, err));
            }
        }
        sf(&mut st[k], "firing", 0.0);
        sf(&mut st[k], "throttle", 0.0);
        if gb(&st[k], "lit", false) {
            burning.push((k, d.fuel_rate * thrust_limit(&st[k]) * dt));
        }
    }
    // バルブの開き具合は「推力の割合」：開き 0.4 なら、その先の推進機は 0.4 の推力（燃料の量は推進機ごとに違ってよい。
    // ジェットとロケットで同じバルブが使える。A-01）。同じバルブの先にいくつも推進機があるときは、開き具合を台数で分ける
    let mut through: HashMap<usize, f64> = HashMap::new();
    let mut vss: Vec<Vec<usize>> = Vec::with_capacity(burning.len());
    for &(k, _) in &burning {
        let vs = flow.valves_to(st, p.devs[k].vox, &p.devs[k].fuel);
        for &v in &vs {
            *through.entry(v).or_insert(0.0) += 1.0;
        }
        vss.push(vs);
    }
    let rem0 = flow.rem.clone();
    for (q, &(k, need)) in burning.iter().enumerate() {
        let d = &p.devs[k];
        let mut frac_max = 1.0f64;
        for v in &vss[q] {
            let mf = p.at.get(v).map(|&kv| p.devs[kv].max_flow).unwrap_or(6.0).max(1e-12);
            let open_left = rem0.get(v).copied().unwrap_or(0.0) / (mf * dt.max(1e-12));
            frac_max = frac_max.min(open_left / through[v].max(1.0));
        }
        let quota = need * frac_max.clamp(0.0, 1.0);
        if d.air_breathing && air < 0.02 {
            // ジェットは空気が無いと燃えない
            sb(&mut st[k], "lit", false);
            st[k].insert("error".into(), Val::from("空気がありません"));
            note(format!("{}: 空気がありません", d.name));
            continue;
        }
        let got = if quota > 0.0 { flow.pull(st, d.vox, &d.fuel, quota, true, true, false) } else { 0.0 };
        let frac = if need > 0.0 { got / need } else { 0.0 };
        if frac <= 1e-6 {
            sb(&mut st[k], "lit", false);
            continue;
        }
        let ax = axis_of(pos, d.vox, d.dir);
        let ak = if d.air_breathing { air.clamp(0.0, 1.2) } else { 1.0 };
        let frac = frac * thrust_limit(&st[k]);
        let th = d.thrust * frac * ak;
        point_forces.push((d.vox, v3::scl(ax, th)));
        sf(&mut st[k], "firing", frac);
        sf(&mut st[k], "throttle", frac);
        production += d.power_output * frac;
    }
    if !point_forces.is_empty() {
        apply_point_forces(pos, mass, force, &point_forces);
    }
    // ---- 電力の配分 ----
    let mut consumers: Vec<usize> = Vec::new();
    for t in [T::Computer, T::Actuator, T::Processor, T::AirVent, T::Antenna, T::Light, T::Custom] {
        for k in of(t) {
            let d = &p.devs[k];
            if !d.electric {
                continue;
            }
            let s = &st[k];
            let w = match t {
                T::Computer => gb(s, "running", false),
                T::Actuator => busy(s),
                T::Processor => gb(s, "enabled", true) && ready_recipe(d, s).is_some(),
                T::AirVent => gb(s, "enabled", true) && d.cavity.is_some(),
                _ => gb(s, "enabled", true),
            };
            if w {
                consumers.push(k);
            }
        }
    }
    let mut demand = 0.0;
    for &k in &consumers {
        let d = &p.devs[k];
        let mut u = d.power_use;
        if d.t == T::Processor {
            if let Some((_, r)) = ready_recipe(d, &st[k]) {
                if let Some(pw) = r.power {
                    u = pw;
                }
            }
        }
        demand += u;
    }
    let avail = production * dt + stored + crank - ignite_cost;
    let ratio = if demand <= 0.0 { 1.0 } else { (avail.max(0.0) / (demand * dt)).min(1.0) };
    let mut energy = production * dt + crank - demand * dt * ratio - ignite_cost;
    if !bats.is_empty() && energy.abs() >= 1e-12 {
        if energy > 0.0 {
            for &k in &bats {
                let ch = gf(&st[k], "charge", 0.0);
                let add = (p.devs[k].capacity - ch).min(energy);
                sf(&mut st[k], "charge", ch + add);
                energy -= add;
                if energy <= 0.0 {
                    break;
                }
            }
        } else {
            let mut need = -energy;
            for &k in &bats {
                let ch = gf(&st[k], "charge", 0.0);
                let take = ch.min(need);
                sf(&mut st[k], "charge", ch - take);
                need -= take;
                if need <= 0.0 {
                    break;
                }
            }
        }
    }
    stored = bats.iter().map(|&k| gf(&st[k], "charge", 0.0)).sum::<f64>() + 0.0;
    let powered: HashSet<usize> = if ratio > 0.0 { consumers.iter().copied().collect() } else { HashSet::new() };
    for k in of(T::Antenna).chain(of(T::Light)) {
        sb(&mut st[k], "active", powered.contains(&k));
    }
    for k in of(T::Custom) {
        let on = gb(&st[k], "enabled", true);
        sb(&mut st[k], "active", on && (powered.contains(&k) || !p.devs[k].electric));
    }
    // ---- 精錬機・加工機 ----
    let procs: Vec<usize> = of(T::Processor).collect();
    for &k in &procs {
        let d = &p.devs[k];
        let pick = chosen_recipe(&st[k], d.recipes.len());
        // 今の設定の原料（同じ原料を使うレシピがあれば、多く使うほうの量）
        let mut want_in: Vec<(&String, f64)> = vec![];
        for (r, amt) in (0..d.recipes.len()).filter(|&j| usable(&d.recipes, pick, j)).flat_map(|j| &d.recipes[j].inp) {
            match want_in.iter_mut().find(|x| x.0 == r) {
                Some(x) => x.1 = x.1.max(*amt),
                None => want_in.push((r, *amt)),
            }
        }
        for (r, amt) in want_in {
            let store = obj_mut(&mut st[k], "store");
            let room = d.capacity - dsum(store);
            let want = (amt * 2.0 - gf(store, r, 0.0)).min(room);
            if want > 0.0 {
                let got = flow.pull(st, d.vox, r, want, true, true, false);
                if got > 0.0 {
                    let store = obj_mut(&mut st[k], "store");
                    let cur = gf(store, r, 0.0);
                    sf(store, r, cur + got);
                }
            }
        }
    }
    for &k in &procs {
        let d = &p.devs[k];
        obj_mut(&mut st[k], "store");
        if !powered.contains(&k) {
            sb(&mut st[k], "working", false);
            continue;
        }
        let Some((j, r)) = ready_recipe(d, &st[k]) else {
            sb(&mut st[k], "working", false);
            sf(&mut st[k], "progress", 0.0);
            continue;
        };
        let s = &mut st[k];
        sb(s, "working", true);
        let prog = gf(s, "progress", 0.0) + dt * ratio;
        sf(s, "progress", prog);
        if prog >= r.time {
            sf(s, "progress", 0.0);
            s.insert("next".into(), Val::from(((j + 1) % d.recipes.len().max(1)) as i64));
            let store = obj_mut(s, "store");
            for (n, a) in &r.inp {
                let cur = gf(store, n, 0.0);
                sf(store, n, cur - a);
            }
            for (n, a) in &r.out {
                let cur = gf(store, n, 0.0);
                sf(store, n, cur + a);
            }
        }
    }
    // ---- タンク：届く精錬機・加工機の作った燃料など（流れる物）を受け取る ----
    let mut fl_out: Vec<&String> = Vec::new();
    for &k in &procs {
        for (r, _) in p.devs[k].recipes.iter().flat_map(|r| &r.out) {
            if !fl_out.contains(&r) && p.fluids.contains(r) {
                fl_out.push(r);
            }
        }
    }
    if !fl_out.is_empty() {
        for k in of(T::Tank) {
            let d = &p.devs[k];
            let mut free = d.capacity - dsum(obj_mut(&mut st[k], "contents"));
            if free <= 1e-9 {
                continue;
            }
            for r in &fl_out {
                let got = flow.pull(st, d.vox, r, free, false, true, false);
                if got > 0.0 {
                    let cont = obj_mut(&mut st[k], "contents");
                    let cur = gf(cont, r, 0.0);
                    sf(cont, r, cur + got);
                    free -= got;
                }
                if free <= 1e-9 {
                    break;
                }
            }
        }
    }
    // ---- 通気口・気密 ----
    for k in of(T::AirVent) {
        let d = &p.devs[k];
        sb(&mut st[k], "cavity", d.cavity.is_some());
        let cav = match d.cavity {
            Some(c) if powered.contains(&k) => c,
            _ => continue,
        };
        let a = cav_air[cav];
        let target = d.target_kpa / ATM_KPA * AIR_DENSITY_1ATM * p.cav_volume[cav];
        let rate = d.rate * dt * ratio;
        let mode = st[k].s("mode", "fill").to_string();
        if mode == "fill" && a < target {
            let got = flow.pull(st, d.vox, "air", rate.min(target - a), true, false, false);
            cav_air[cav] = a + got;
        } else if mode == "drain" && a > 0.0 {
            let mv = rate.min(a);
            flow.put_tanks(st, d.vox, "air", mv);
            cav_air[cav] = a - mv;
        }
    }
    let mut pw: Vec<usize> = powered.iter().map(|&k| p.devs[k].vox).collect();
    pw.sort_unstable();
    TickResult { production, demand, stored, capacity, ratio, powered: pw, notes }
}

// ---------------------------------------------------------------------------
// まとめ役
// ---------------------------------------------------------------------------

/// 種類ごとの機器の番号（形が変わったときだけ数え直す。種類は最初に出てきた順）
fn by_type(c: &mut Construct) -> Vec<(String, Vec<usize>)> {
    let key = (c.version, c.n());
    if let Some((k, v)) = &c.devc.bytype {
        if *k == key {
            return v.clone();
        }
    }
    let mut idx: Vec<(String, Vec<usize>)> = Vec::new();
    for i in 0..c.devs.len() {
        if let Some(t) = c.dev_type(i) {
            match idx.iter_mut().find(|x| x.0 == t) {
                Some(x) => x.1.push(i),
                None => idx.push((t.to_string(), vec![i])),
            }
        }
    }
    c.devc.bytype = Some((key, idx.clone()));
    idx
}

/// この構築物の機器の計画（形・扉が変わったときだけ作り直す）
fn build_plan(c: &Construct, net: &Networks, types: &[(String, Vec<usize>)]) -> Plan {
    let mut order: Vec<usize> = types.iter().flat_map(|(_, l)| l.iter().copied()).filter(|&i| c.dev_def(i).is_some()).collect();
    order.sort_unstable();
    let reg = &c.reg;
    let mut devs = Vec::with_capacity(order.len());
    let mut at = HashMap::new();
    let mut outs_all: Vec<String> = vec![];
    for (k, &i) in order.iter().enumerate() {
        let d = c.devs[i].as_ref().unwrap();
        let dd = reg.device(&d.def).unwrap();
        let p = params_of(dd);
        let t = dd.s("type", "");
        let is_proc = t == "processor";
        let pg = |k: &str, dflt: f64| p.f(k, dflt);
        let mut dv = Dev {
            vox: i,
            t: T::of(t),
            name: d.name.clone(),
            dir: d.dir,
            electric: dd.s("power", "") == "electric",
            power_use: dd.f("power_use", 0.0),
            capacity: pg("capacity", if is_proc { 400.0 } else { 0.0 }),
            output: pg("output", 0.0),
            solar: p.b("solar", false),
            fuel: p.get("fuel").map(crate::core::devstate::py_str).unwrap_or_else(|| "fuel".into()),
            fuel_rate: pg("fuel_rate", 0.0),
            thrust: pg("thrust", 0.0),
            power_output: pg("power_output", 0.0),
            ignite_energy: pg("ignite_energy", 0.0),
            max_flow: pg("max_flow", 6.0),
            recipes: vec![],
            rate: pg("rate", 1.0),
            air_breathing: p.b("air_breathing", false),
            target_kpa: pg("target_kpa", 101.3),
            cavity: None,
        };
        if is_proc {
            for r in recipes_of(dd) {
                let conv = |key: &str| -> Vec<(String, f64)> {
                    r.get(key).and_then(|v| v.as_object()).map(|o| o.iter().map(|(a, b)| (a.clone(), crate::util::val::as_f64(b).unwrap_or(0.0))).collect()).unwrap_or_default()
                };
                let power = r.get("power").and_then(crate::util::val::as_f64);
                dv.recipes.push(Recipe { inp: conv("in"), out: conv("out"), time: r.f("time", 1.0), power, pick: r.b("pick", false) });
            }
            outs_all.extend(dv.recipes.iter().flat_map(|r| r.out.iter().map(|x| x.0.clone())));
        }
        if t == "air_vent" {
            dv.cavity = adjacent_cavity(c, net, i);
        }
        at.insert(i, k);
        devs.push(dv);
    }
    let mut fluids: HashSet<String> = outs_all.into_iter().filter(|r| reg.is_fluid(r)).collect();
    for k in ["fuel", "air", "water"] {
        fluids.insert(k.to_string());
    }
    Plan {
        devs,
        at,
        pipe_of: net.pipe_of.clone(),
        pipes: net.pipes.clone(),
        valve_adj: net.valve_adj.iter().cloned().collect(),
        valves: net.valve_adj.iter().map(|x| x.0).collect(),
        seg_adj: net.seg_adj.iter().cloned().enumerate().collect(),
        fluids,
        cav_volume: net.cavities.iter().map(|c| c.volume).collect(),
        order,
    }
}

/// 機器の 1 ティック（電力・推進機・配管・精錬機・通気口、そのあとアクチュエーター）。
/// ambient_kpa：その場の空気の密度（地表を 1。ジェット用。A-01）。sun：その場の日の当たり方（0〜1。World::sunshine）
pub fn dev_update(c: &mut Construct, dt: f64, ambient_kpa: f64, sun: f64) {
    ensure_net(c);
    for f in c.force.iter_mut() {
        *f = [0.0; 3];
    }
    if c.n() == 0 {
        return;
    }
    let types = by_type(c);
    if !c.storage.is_empty() {
        if let Some((_, procs)) = types.iter().find(|x| x.0 == "processor") {
            // 前の版：構築物で共有していた資源は、最初の精錬機・加工機に入れる
            let storage = std::mem::take(&mut c.storage);
            if let Some(d) = c.devs[procs[0]].as_mut() {
                let st0 = obj_mut(&mut d.state, "store");
                for (k, v) in storage {
                    let cur = gf(st0, &k, 0.0);
                    sf(st0, &k, cur + num_of(Some(&v)).unwrap_or(0.0));
                }
            }
        }
    }
    let key = (c.version, c.n(), c.devc.net_gen, c.door_ver);
    if c.devc.plan.as_ref().map_or(true, |(k, _)| *k != key) {
        let plan = build_plan(c, c.devc.net.as_ref().unwrap(), &types);
        c.devc.plan = Some((key, plan));
    }
    let (_, plan) = c.devc.plan.take().unwrap();
    // 状態をいったん取り出して計算する
    let mut states: Vec<Dict> = plan.order.iter().map(|&i| std::mem::take(&mut c.devs[i].as_mut().unwrap().state)).collect();
    let reps: Vec<Cell> = c.devc.net.as_ref().unwrap().cavities.iter().map(|cv| cv.rep).collect();
    let mut cav: Vec<f64> = reps.iter().map(|r| c.cavity_air.get(r).copied().unwrap_or(0.0)).collect();
    if c.force.len() < c.pos.len() {
        c.force.resize(c.pos.len(), [0.0; 3]);
    }
    let res = plan_update(&plan, &mut states, dt, &c.pos, &c.mass, &mut c.force, &mut cav, ambient_kpa, sun);
    for (&i, st) in plan.order.iter().zip(states) {
        c.devs[i].as_mut().unwrap().state = st;
    }
    c.devc.plan = Some((key, plan));
    for (r, a) in reps.iter().zip(cav) {
        c.cavity_air.insert(*r, a);
    }
    c.powered = res.stored > 1.0 || res.production > 0.0;
    c.status = PowerStatus { production: res.production, demand: res.demand, stored: res.stored, capacity: res.capacity, ratio: res.ratio };
    for n in res.notes {
        note(c, n);
    }
    if let Some((_, acts)) = types.iter().find(|x| x.0 == "actuator") {
        for &i in acts {
            if let Some(dd) = c.dev_def(i).cloned() {
                crate::core::actuator::act_step(c, i, &dd, dt, res.powered.binary_search(&i).is_ok(), res.ratio);
            }
        }
    }
    // タンクの中身の重さ（A-01）：使った・入れた分が全体の重さの 2% を超えたら、頂点の質量を計算し直す
    if let Some((_, tanks)) = types.iter().find(|x| x.0 == "tank") {
        let reg = c.reg.clone();
        let mut m = 0.0;
        for &i in tanks {
            if let Some(d) = c.devs.get(i).and_then(|d| d.as_ref()) {
                m += d.state.get("contents").and_then(|v| v.as_object()).map_or(0.0, |o| reg.contents_mass(o));
            }
        }
        let (r, tot) = (c.phys.mass_ref, c.phys.mass_total);
        if (m - r).abs() > (tot * 0.02).max(1.0) {
            c.refresh_mass();
        }
    }
}

fn pct0(v: f64) -> String {
    format!("{:.0}%", v * 100.0)
}

/// E キーで機器を操作。メッセージを返す（推進機の点火の結果は次のティックで知らせるので None）
pub fn dev_interact(world: &mut World, cid: &str, i: usize) -> Option<String> {
    let c = world.constructs.get_mut(cid)?;
    interact_construct(c, i)
}

/// E キーで構築物 c の機器 i を操作
pub fn interact_construct(c: &mut Construct, i: usize) -> Option<String> {
    let d = c.devs.get(i)?.as_ref()?;
    let Some(dd) = c.reg.device(&d.def).cloned() else {
        return Some(format!("未定義の機器: {}", d.def));
    };
    let t = dd.s("type", "").to_string();
    let name = d.name.clone();
    if t == "door" {
        let open = gf(&d.state, "open", 0.0) <= 0.5;
        let n = door_set(c, i, open);
        return Some(format!("{name}: {}{}", if open { "開けました" } else { "閉めました" }, if n > 1 { format!("（扉 {n} 個）") } else { String::new() }));
    }
    if t == "anchor" {
        return Some(format!("{name}: {} を惑星に固定しています（ブロック {} 個。アクチュエーターの先は動けます。アンカーとはなれた部分は動きます）", c.name, c.n()));
    }
    let st = &mut c.devs[i].as_mut().unwrap().state;
    Some(match t.as_str() {
        "valve" => {
            let o = dev_valve_opening(st);
            if o > 0.0 {
                sf(st, "set", o);
                sf(st, "open", 0.0);
            } else {
                let s = gf(st, "set", 1.0);
                sf(st, "open", if s != 0.0 { s } else { 1.0 });
            }
            let op = gf(st, "open", 0.0);
            format!("{name}: {}", if op <= 0.0 { "閉".to_string() } else { format!("開（{}。開き具合は P で）", pct0(op)) })
        }
        "crank" => {
            let e = params_of(&dd).f("energy_per_use", 5000.0);
            let cur = gf(st, "pending", 0.0);
            sf(st, "pending", cur + e);
            format!("{name}: {:.1} kJ 発電", e / 1000.0)
        }
        "computer" => {
            let running = !gb(st, "running", false);
            sb(st, "running", running);
            st.remove("error");
            let scs = match st.get("script") {
                Some(v) if crate::util::val::truthy(v) => crate::core::devstate::py_str(v),
                _ => "スクリプト未設定".into(),
            };
            format!("{name}: {}（{scs}）", if running { "起動" } else { "停止" })
        }
        "generator" | "processor" | "air_vent" | "antenna" | "light" | "custom" => {
            if t == "air_vent" && gb(st, "enabled", true) {
                let m = if st.s("mode", "fill") == "fill" { "drain" } else { "fill" };
                st.insert("mode".into(), Val::from(m));
                return Some(format!("{name}: モード {m}"));
            }
            let en = !gb(st, "enabled", true);
            sb(st, "enabled", en);
            format!("{name}: {}", if en { "ON" } else { "OFF" })
        }
        "thruster" => {
            if gb(st, "lit", false) {
                format!("{name}: 燃焼中（止める・出力を変えるには、つながるバルブで）")
            } else {
                sb(st, "ignite", true);
                sb(st, "_ask", true); // 結果（点火した・できない理由）は次のティックで知らせる
                return None;
            }
        }
        "tank" => {
            let parts: Vec<String> = st
                .get("contents")
                .and_then(|v| v.as_object())
                .map(|o| o.iter().map(|(k, v)| format!("{k} {:.0}kg", num_of(Some(v)).unwrap_or(0.0))).collect())
                .unwrap_or_default();
            format!("{name}: {}", if parts.is_empty() { "空".to_string() } else { parts.join(", ") })
        }
        "battery" => format!("{name}: {:.2} MJ", gf(st, "charge", 0.0) / 1e6),
        _ => name,
    })
}
