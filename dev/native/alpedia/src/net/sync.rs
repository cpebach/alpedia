//! マルチプレイで、ホストと参加者が同じ形で使う「状態の送り方・受け方」（前の netsync.rs・main/netsync.py）。
//!
//! - 構築物：形（ボクセル・結合）が変わったら丸ごと（`to_save` + `spawn_save`）、剛体として動いている間は (R, x, v, w)、
//!   ブロックごとに動いている間は頂点の位置、止まったら最後の位置を 1 回だけ送る（止まっている間は何も送らない）。
//!   頂点の位置は「基準の点（f64）＋そこからのずれ（f32 の並び）」で送る（前は世界座標のまま f32 にしていて、
//!   惑星の半径が大きいと数 mm ずれた）。
//! - 機器・資源・電力などの中身（メタ）：変わったときだけ。
//! - プログラムのファイル（scripts/）：変わったファイルだけ（どちらの PC で書き換えても相手に届く）。
//! - プレイヤー：ほかの人に見せる状態（描画用）と、参加者が自分の体を知らせる「me」。
//! - 参加者のワールドの操作（置く・壊す・掘る・E・キー・読み込み）をホストへ回す（[`forward_act`]）。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::json;

use super::msg::Msg;
use crate::core::construct::{Construct, Device, Mode, PowerStatus, RigidState};
use crate::core::hooks::{Hit, Item};
use crate::core::objio::{ImportData, Voxel};
use crate::core::player::Player;
use crate::core::world::{NetRole, World};
use crate::util::v3::{self, V3};
use crate::util::val::{as_f64, as_i3, i3_val, num, v3_val};
use crate::util::{Dict, Val, ValExt};

/// 機器の状態のうち送らないもの（"_" で始まるものも送らない）
pub const PRIVATE: [&str; 1] = ["memory"];
/// 更新が来ない間、速度のまま進めてよい時間（これより長く来なければ止めて待つ）
pub const EXTRAPOLATE: f64 = 0.08;
/// 送り合うプログラムのファイルの種類
pub const TEXT_SUFFIXES: [&str; 4] = [".py", ".json", ".txt", ".md"];
/// 送り合うプログラムのファイルの大きさの上限
pub const FILE_MAX: u64 = 4_000_000;

fn private(k: &str) -> bool {
    k.starts_with('_') || PRIVATE.contains(&k)
}

/// 変わったかどうかを比べるための文字（JSON）
pub fn key_of(v: &Val) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn v3_of(v: Option<&Val>) -> Option<V3> {
    v.and_then(crate::util::val::as_v3)
}

fn seat_val(s: &Option<(String, [i64; 3])>) -> Val {
    match s {
        Some((c, cell)) => json!([c, i3_val(*cell)]),
        None => Val::Null,
    }
}

fn seat_of(v: Option<&Val>) -> Option<(String, [i64; 3])> {
    let a = v?.as_array()?;
    Some((a.first()?.as_str()?.to_string(), as_i3(a.get(1)?)?))
}

// ---------------------------------------------------------------- 頂点の並び（基準の点 + f32 のずれ）

/// 頂点の位置を msg に載せた値：{"o": [基準], "d": f32 の目印}
pub fn put_points(msg: &mut Msg, pts: &[V3]) -> Val {
    let o = pts.first().copied().unwrap_or([0.0; 3]);
    let mut a = Vec::with_capacity(pts.len() * 3);
    for p in pts {
        for k in 0..3 {
            a.push((p[k] - o[k]) as f32);
        }
    }
    let d = msg.put_f32s(&a);
    json!({"o": v3_val(o), "d": d})
}

/// put_points で載せた値を読む
pub fn get_points(msg: &Msg, v: &Val) -> Option<Vec<V3>> {
    let o = v3_of(v.get("o"))?;
    let a = msg.f32s(v.get("d")?)?;
    if a.len() % 3 != 0 {
        return None;
    }
    Some(a.chunks_exact(3).map(|c| [o[0] + c[0] as f64, o[1] + c[1] as f64, o[2] + c[2] as f64]).collect())
}

fn put_f32_v3s(msg: &mut Msg, pts: &[V3]) -> Val {
    let a: Vec<f32> = pts.iter().flat_map(|p| p.iter().map(|x| *x as f32)).collect();
    msg.put_f32s(&a)
}

fn get_f32_v3s(msg: &Msg, v: &Val) -> Option<Vec<V3>> {
    let a = msg.f32s(v)?;
    if a.len() % 3 != 0 {
        return None;
    }
    Some(a.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect())
}

// ---------------------------------------------------------------- 構築物

#[derive(Clone, Debug, Default)]
struct Sent {
    ver: u64,
    /// 最後に送った眠りの回数（眠っていなければ None）
    sleep: Option<u64>,
    /// 最後に送った剛体の回数（剛体でなければ None）
    rb: Option<u64>,
}

/// ホスト：前に送った構築物の状態を覚えておき、変わった分だけの送り物を作る
#[derive(Default)]
pub struct ConsTracker {
    sent: HashMap<String, Sent>,
}

impl ConsTracker {
    pub fn new() -> ConsTracker {
        ConsTracker::default()
    }
    /// 前に送った物を忘れる（次は全部を丸ごと送る）
    pub fn reset(&mut self) {
        self.sent.clear();
    }

    /// 変わった構築物の送り物（生のデータは msg に載せる）と、無くなった構築物の id
    pub fn diff(&mut self, world: &World, msg: &mut Msg) -> (Vec<Val>, Vec<String>) {
        let mut out = vec![];
        for c in world.constructs.values() {
            if c.n() == 0 {
                continue;
            }
            let asleep = c.asleep;
            let fresh = self.sent.get(&c.id).map_or(true, |s| s.ver != c.version);
            if fresh {
                let mut e = Dict::new();
                e.insert("id".into(), Val::from(c.id.clone()));
                e.insert("full".into(), c.to_save());
                e.insert("spawn".into(), c.spawn_save());
                let mut s = Sent { ver: c.version, sleep: None, rb: None };
                if asleep {
                    e.insert("sleep".into(), Val::Bool(true));
                    s.sleep = Some(c.phys.sleep_epoch);
                }
                self.sent.insert(c.id.clone(), s);
                out.push(Val::Object(e));
                if asleep {
                    continue;
                }
            }
            let s = self.sent.get_mut(&c.id).unwrap();
            if asleep {
                if s.sleep != Some(c.phys.sleep_epoch) {
                    let p = put_points(msg, &c.pos);
                    out.push(json!({"id": c.id, "sleep": p}));
                    s.sleep = Some(c.phys.sleep_epoch);
                    s.rb = None;
                }
                continue;
            }
            s.sleep = None;
            match (&c.phys.rb, c.mode) {
                (Some(rb), Mode::Rigid | Mode::Rails) => {
                    let mut e = Dict::new();
                    e.insert("id".into(), Val::from(c.id.clone()));
                    let mut a = Vec::with_capacity(18);
                    for row in rb.r {
                        a.extend_from_slice(&row);
                    }
                    a.extend_from_slice(&rb.x);
                    a.extend_from_slice(&rb.v);
                    a.extend_from_slice(&rb.w);
                    e.insert("rb".into(), msg.put_f64s(&a));
                    if s.rb != Some(c.phys.rb_epoch) {
                        e.insert("local".into(), put_f32_v3s(msg, &rb.local));
                        s.rb = Some(c.phys.rb_epoch);
                    }
                    out.push(Val::Object(e));
                }
                _ => {
                    s.rb = None;
                    let p = put_points(msg, &c.pos);
                    out.push(json!({"id": c.id, "pos": p}));
                }
            }
        }
        let gone: Vec<String> = self
            .sent
            .keys()
            .filter(|k| world.constructs.get(*k).map_or(true, |c| c.n() == 0))
            .cloned()
            .collect();
        for k in &gone {
            self.sent.remove(k);
        }
        (out, gone)
    }
}

/// 構築物を眠らせる（参加者の手元）
fn sleep_c(c: &mut Construct) {
    c.vel.iter_mut().for_each(|v| *v = [0.0; 3]);
    c.asleep = true;
    c.phys.sleep_epoch += 1;
}

/// 参加者：構築物ごとの「最後に更新が来てからの時間」
#[derive(Default)]
pub struct NetAges {
    pub age: HashMap<String, f64>,
}

/// 参加者：構築物の更新を 1 つ当てる（dt_since：ホストの前の送りからの時間）
pub fn apply_construct(world: &mut World, ages: &mut NetAges, msg: &Msg, e: &Val, dt_since: f64) {
    let Some(cid) = e.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()) else { return };
    if let Some(full) = e.get("full") {
        let sp = e.get("spawn").cloned().unwrap_or(Val::Object(Dict::new()));
        match Construct::from_save(world.registry.clone(), full, &sp) {
            Ok(mut c) => {
                c.id = cid.clone();
                if c.anchor_to.is_none() {
                    if let Some(old) = world.constructs.get(&cid) {
                        c.anchor_to = old.anchor_to.clone();
                    }
                }
                if e.b("sleep", false) {
                    sleep_c(&mut c);
                }
                world.constructs.insert(cid.clone(), c);
                ages.age.insert(cid, 0.0);
            }
            Err(er) => log::warn!(target: "netclient", "構築物 {cid} を作れません: {er}"),
        }
        return;
    }
    let Some(c) = world.constructs.get_mut(&cid) else { return };
    ages.age.insert(cid.clone(), 0.0);
    if let Some(sv) = e.get("sleep") {
        if let Some(p) = get_points(msg, sv) {
            if p.len() == c.pos.len() {
                c.pos = p;
            }
        }
        if c.mode == Mode::Rails || c.mode == Mode::Rigid {
            c.mode = Mode::Soft;
        }
        c.phys.rb = None;
        sleep_c(c);
    } else if let Some(rbv) = e.get("rb") {
        let Some(a) = msg.f64s(rbv).filter(|a| a.len() == 18) else { return };
        let r = [[a[0], a[1], a[2]], [a[3], a[4], a[5]], [a[6], a[7], a[8]]];
        let (x, v, w) = ([a[9], a[10], a[11]], [a[12], a[13], a[14]], [a[15], a[16], a[17]]);
        let local = e.get("local").and_then(|l| get_f32_v3s(msg, l));
        if local.is_some() || c.phys.rb.is_none() || c.mode != Mode::Rails {
            // 届く前に作り直したとき（local が無い）は今の位置から作る（次の版で揃う）
            let loc = local.unwrap_or_else(|| c.pos.iter().map(|p| v3::vm(v3::sub(*p, x), &r)).collect());
            let mut rb = RigidState::new(loc, r, x, v, w, v3::eye());
            rb.ext = rb.ext.max(1.0);
            c.phys.rb = Some(rb);
            c.phys.rb_epoch += 1;
        }
        c.mode = Mode::Rails;
        if let Some(rb) = c.phys.rb.as_mut() {
            rb.r = r;
            rb.x = x;
            rb.v = v;
            rb.w = w;
            if rb.local.len() != c.pos.len() {
                // 形と合わない（作り直しの途中）：位置は次の丸ごとで揃う
                return;
            }
        }
        c.rails_sync();
        c.asleep = false;
    } else if let Some(pv) = e.get("pos") {
        let Some(p) = get_points(msg, pv) else { return };
        if p.len() != c.pos.len() {
            return;
        }
        if c.mode == Mode::Rails {
            c.mode = Mode::Soft;
            c.phys.rb = None;
            c.vel = vec![[0.0; 3]; p.len()];
        } else if dt_since > 1e-3 && !c.asleep {
            c.vel = p.iter().zip(&c.pos).map(|(a, b)| v3::scl(v3::sub(*a, *b), 1.0 / dt_since)).collect();
        } else {
            c.vel = vec![[0.0; 3]; p.len()];
        }
        c.pos = p;
        c.asleep = false;
    }
}

/// 参加者：次の更新が届くまでの間、構築物を速度のまま進める（動きをなめらかにする）
pub fn advance(world: &mut World, ages: &mut NetAges, dt: f64) {
    for c in world.constructs.values_mut() {
        if c.asleep || c.n() == 0 {
            continue;
        }
        let a = ages.age.entry(c.id.clone()).or_insert(0.0);
        let age = *a;
        *a += dt;
        if age >= EXTRAPOLATE {
            continue;
        }
        if c.mode == Mode::Rails && c.phys.rb.is_some() {
            let ok = {
                let rb = c.phys.rb.as_mut().unwrap();
                rb.x = v3::madd(rb.x, rb.v, dt);
                let wn = v3::norm(rb.w);
                if wn > 1e-9 {
                    rb.r = v3::mm(&v3::rot_axis(v3::scl(rb.w, 1.0 / wn), wn * dt), &rb.r);
                }
                rb.local.len() == c.pos.len()
            };
            if ok {
                c.rails_sync();
            }
        } else if c.vel.len() == c.pos.len() {
            for (p, v) in c.pos.iter_mut().zip(&c.vel) {
                *p = v3::madd(*p, *v, dt);
            }
        }
    }
}

// ---------------------------------------------------------------- 機器・資源など（メタ）

/// 機器の、相手に見せる部分（名前と状態。"_" で始まるものと memory は除く）
pub fn dev_public(d: &Device) -> (String, Dict) {
    let st: Dict = d.state.iter().filter(|(k, _)| !private(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    (d.name.clone(), st)
}

fn status_val(s: &PowerStatus) -> Val {
    json!({"production": num(s.production), "demand": num(s.demand), "stored": num(s.stored), "capacity": num(s.capacity), "ratio": num(s.ratio)})
}

fn status_of(v: Option<&Val>) -> PowerStatus {
    let v = v.cloned().unwrap_or(Val::Null);
    PowerStatus { production: v.f("production", 0.0), demand: v.f("demand", 0.0), stored: v.f("stored", 0.0), capacity: v.f("capacity", 0.0), ratio: v.f("ratio", 0.0) }
}

/// 構築物のメタ（名前・機器・電力・資源・固定先・空洞の空気）
pub fn meta_of(c: &Construct) -> Val {
    let devs: Vec<Val> = c
        .devs
        .iter()
        .enumerate()
        .filter_map(|(i, d)| d.as_ref().map(|d| (i, dev_public(d))))
        .map(|(i, (n, st))| json!([i, n, Val::Object(st)]))
        .collect();
    let mut cav: Vec<(&[i64; 3], &f64)> = c.cavity_air.iter().collect();
    cav.sort_by_key(|x| *x.0);
    json!({
        "name": c.name, "devs": devs, "status": status_val(&c.status), "storage": Val::Object(c.storage.clone()),
        "powered": c.powered, "anchor": c.anchor_to,
        "cav": cav.into_iter().map(|(k, v)| json!([i3_val(*k), num(*v)])).collect::<Vec<_>>(),
    })
}

/// ホスト：前に送ったメタを覚えておき、変わった構築物の分だけ作る
#[derive(Default)]
pub struct MetaTracker {
    sent: HashMap<String, String>,
}

impl MetaTracker {
    pub fn new() -> MetaTracker {
        MetaTracker::default()
    }
    pub fn reset(&mut self) {
        self.sent.clear();
    }
    pub fn diff(&mut self, world: &World) -> Vec<Val> {
        let mut out = vec![];
        for c in world.constructs.values() {
            let m = meta_of(c);
            let key = key_of(&m);
            if self.sent.get(&c.id) != Some(&key) {
                self.sent.insert(c.id.clone(), key);
                let mut e = Dict::new();
                e.insert("id".into(), Val::from(c.id.clone()));
                if let Val::Object(o) = m {
                    e.extend(o);
                }
                out.push(Val::Object(e));
            }
        }
        self.sent.retain(|k, _| world.constructs.contains_key(k));
        out
    }
}

/// 参加者：メタを当てる（devices = false なら機器はそのまま。機器の画面で触っている間）
pub fn apply_meta(c: &mut Construct, m: &Val, devices: bool) {
    if let Some(n) = m.get("name").and_then(|x| x.as_str()) {
        c.name = n.to_string();
    }
    c.status = status_of(m.get("status"));
    c.storage = m.get("storage").and_then(|x| x.as_object()).cloned().unwrap_or_default();
    c.powered = m.b("powered", false);
    c.anchor_to = m.get("anchor").and_then(|x| x.as_str()).map(|s| s.to_string());
    c.cavity_air = m
        .list("cav")
        .iter()
        .filter_map(|kv| {
            let a = kv.as_array()?;
            Some((as_i3(a.first()?)?, as_f64(a.get(1)?)?))
        })
        .collect();
    if !devices {
        return;
    }
    let n = c.devs.len();
    for e in m.list("devs") {
        let Some(a) = e.as_array() else { continue };
        let Some(i) = a.first().and_then(|x| x.as_u64()).map(|x| x as usize).filter(|i| *i < n) else { continue };
        let Some(d) = c.devs[i].as_mut() else { continue };
        if let Some(nm) = a.get(1).and_then(|x| x.as_str()) {
            d.name = nm.to_string();
        }
        let mut st: Dict = a.get(2).and_then(|x| x.as_object()).cloned().unwrap_or_default();
        for (k, v) in &d.state {
            if private(k) {
                st.insert(k.clone(), v.clone());
            }
        }
        d.state = st;
    }
}

/// 機器の画面を開いたときの、見せる部分の一覧（番号 → (名前, 状態)）
pub type DevBase = HashMap<usize, (String, Dict)>;

pub fn dev_base(c: &Construct) -> DevBase {
    c.devs.iter().enumerate().filter_map(|(i, d)| d.as_ref().map(|d| (i, dev_public(d)))).collect()
}

/// 参加者：機器の画面で変えた分（base は開いたときの dev_base）。[{cell, name, set, del}]
pub fn dev_patch(c: &Construct, base: &DevBase) -> Vec<Val> {
    let mut out = vec![];
    for (i, d) in c.devs.iter().enumerate() {
        let (Some(d), Some((bname, bst))) = (d, base.get(&i)) else { continue };
        let (name, st) = dev_public(d);
        let chg: Dict = st.iter().filter(|(k, v)| bst.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let rm: Vec<Val> = bst.keys().filter(|k| !st.contains_key(*k)).map(|k| Val::from(k.clone())).collect();
        if name != *bname || !chg.is_empty() || !rm.is_empty() {
            out.push(json!({"cell": i3_val(c.cells[i]), "name": name, "set": Val::Object(chg), "del": rm}));
        }
    }
    out
}

/// ホスト：参加者が機器の画面で変えた分を当てる
pub fn apply_dev_patch(world: &mut World, cid: &str, patches: &[Val]) {
    let Some(c) = world.constructs.get_mut(cid) else { return };
    for p in patches {
        let Some(cell) = p.get("cell").and_then(as_i3) else { continue };
        let Some(&i) = c.index.get(&cell) else { continue };
        let Some(d) = c.devs.get_mut(i).and_then(|d| d.as_mut()) else { continue };
        if let Some(nm) = p.get("name").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
            d.name = nm.to_string();
        }
        let set = p.get("set").and_then(|x| x.as_object()).cloned().unwrap_or_default();
        for (k, v) in &set {
            if !private(k) {
                d.state.insert(k.clone(), v.clone());
            }
        }
        for k in p.list("del") {
            if let Some(k) = k.as_str().filter(|k| !private(k)) {
                d.state.shift_remove(k);
            }
        }
        if ["running", "script", "blocks"].iter().any(|k| set.contains_key(*k)) {
            d.state.shift_remove("_env"); // プログラムを変えた・実行し直した：最初から
        }
    }
}

// ---------------------------------------------------------------- プログラムのファイル

fn text_name(n: &str) -> bool {
    TEXT_SUFFIXES.iter().any(|s| n.ends_with(s))
}

/// 相手から届いたファイル名として使ってよいか（フォルダを含まない・送り合う種類）
pub fn safe_script_name(n: &str) -> bool {
    super::game::safe_seg(n) && text_name(n)
}

/// フォルダの中のファイル（プログラム）の変化を見張る。相手から受け取ったものは送り返さない
pub struct FileSync {
    pub dir: PathBuf,
    known: HashMap<String, String>,
    stat: HashMap<String, (std::time::SystemTime, u64)>,
}

fn stat_key(p: &Path) -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl FileSync {
    pub fn new(dir: PathBuf) -> FileSync {
        FileSync { dir, known: HashMap::new(), stat: HashMap::new() }
    }

    fn list(&self) -> Vec<(String, PathBuf)> {
        let mut out = vec![];
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return out };
        for e in rd.flatten() {
            let p = e.path();
            let Some(n) = p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()) else { continue };
            if p.is_file() && text_name(&n) {
                out.push((n, p));
            }
        }
        out.sort();
        out
    }

    /// 今あるファイル全部（名前, 中身）
    pub fn all(&self) -> Vec<(String, Vec<u8>)> {
        self.list()
            .into_iter()
            .filter(|(_, p)| std::fs::metadata(p).map_or(false, |m| m.len() < FILE_MAX))
            .filter_map(|(n, p)| std::fs::read(&p).ok().map(|b| (n, b)))
            .collect()
    }

    /// 今あるファイルを「知っている」にする（はじめに。変わったと数えない）
    pub fn mark_all(&mut self) {
        for (n, p) in self.list() {
            if let Ok(b) = std::fs::read(&p) {
                self.known.insert(n.clone(), super::sha1_hex(&b));
                if let Some(k) = stat_key(&p) {
                    self.stat.insert(n, k);
                }
            }
        }
    }

    /// 前に見たときから変わったファイル（名前, 中身）
    pub fn changes(&mut self) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![];
        for (n, p) in self.list() {
            let Some(k) = stat_key(&p) else { continue };
            if self.stat.get(&n) == Some(&k) {
                continue;
            }
            self.stat.insert(n.clone(), k);
            if k.1 >= FILE_MAX {
                continue;
            }
            let Ok(b) = std::fs::read(&p) else { continue };
            let h = super::sha1_hex(&b);
            if self.known.get(&n) != Some(&h) {
                self.known.insert(n.clone(), h);
                out.push((n, b));
            }
        }
        out
    }

    /// 相手から受け取ったファイルを書く（名前にフォルダは含めない）。書いたら true
    pub fn put(&mut self, name: &str, data: &[u8]) -> bool {
        if !safe_script_name(name) {
            return false;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        let p = self.dir.join(name);
        if std::fs::write(&p, data).is_err() {
            return false;
        }
        self.known.insert(name.to_string(), super::sha1_hex(data));
        if let Some(k) = stat_key(&p) {
            self.stat.insert(name.to_string(), k);
        }
        true
    }
}

/// ファイルの一覧を msg に載せた値 {名前: バイト列の目印}
pub fn put_files(msg: &mut Msg, files: Vec<(String, Vec<u8>)>) -> Val {
    let mut d = Dict::new();
    for (n, b) in files {
        let m = msg.put_bytes(b);
        d.insert(n, m);
    }
    Val::Object(d)
}

/// put_files で載せた値を読む
pub fn get_files(msg: &Msg, v: Option<&Val>) -> Vec<(String, Vec<u8>)> {
    let Some(o) = v.and_then(|x| x.as_object()) else { return vec![] };
    o.iter().filter_map(|(n, m)| msg.bytes(m).map(|b| (n.clone(), b.to_vec()))).collect()
}

// ---------------------------------------------------------------- OBJ 読み込みの結果（参加者 → ホスト）

pub fn pack_import(d: &ImportData) -> Val {
    let vox: Vec<Val> = d.voxels.iter().map(|v| json!([i3_val(v.cell), v.mat, v.dev.clone().unwrap_or(Val::Null)])).collect();
    let links = d.links.as_ref().map(|l| l.iter().map(|k| json!([i3_val(k.0), i3_val(k.1)])).collect::<Vec<_>>());
    json!({"name": d.name, "size": num(d.size), "voxels": vox, "links": links, "storage": Val::Object(d.storage.clone()),
           "scripts": d.scripts.iter().map(|(k, v)| (k.clone(), Val::from(v.clone()))).collect::<Dict>()})
}

pub fn unpack_import(v: &Val) -> ImportData {
    let voxels = v
        .list("voxels")
        .iter()
        .filter_map(|x| {
            let a = x.as_array()?;
            let dev = a.get(2).filter(|d| !d.is_null()).cloned();
            Some(Voxel::new(as_i3(a.first()?)?, a.get(1)?.as_str()?, dev))
        })
        .collect();
    let links = v.get("links").and_then(|l| l.as_array()).map(|l| {
        l.iter()
            .filter_map(|k| {
                let a = k.as_array()?;
                Some(crate::core::construct::link_key(as_i3(a.first()?)?, as_i3(a.get(1)?)?))
            })
            .collect()
    });
    let scripts = v
        .get("scripts")
        .and_then(|s| s.as_object())
        .map(|o| o.iter().filter(|(k, _)| safe_script_name(k)).filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).collect())
        .unwrap_or_default();
    ImportData {
        name: v.s("name", "").to_string(),
        size: v.f("size", 0.5),
        voxels,
        links,
        storage: v.get("storage").and_then(|s| s.as_object()).cloned().unwrap_or_default(),
        scripts,
    }
}

// ---------------------------------------------------------------- プレイヤー

/// ほかの人に見せるプレイヤーの状態（描画用）
pub fn player_public(p: &Player, pid: u32, name: &str) -> Val {
    json!({
        "pid": pid, "name": name, "def": p.defn.s("id", "default"),
        "pos": v3_val(p.pos), "up": v3_val(p.up), "vel": v3_val(p.vel), "gv": v3_val(p.ground_vel),
        "og": p.on_ground, "jp": p.jetpack, "fl": p.flying, "wt": num(p.in_water), "seat": seat_val(&p.seated),
        "fwd": v3_val(p.look_fwd), "pitch": num(p.pitch), "emote": p.emote, "face": p.face_dir.map(v3_val),
    })
}

fn now_s() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// 参加者：ほかの人の状態を当てる
pub fn apply_player_public(world: &World, p: &mut Player, d: &Val) {
    let def = d.s("def", "default");
    if p.defn.s("id", "") != def {
        p.defn = world.player_def(def);
    }
    p.pos = d.v3("pos").unwrap_or(p.pos);
    p.up = d.v3("up").unwrap_or(p.up);
    p.vel = d.v3("vel").unwrap_or([0.0; 3]);
    p.ground_vel = d.v3("gv").unwrap_or([0.0; 3]);
    p.look_fwd = d.v3("fwd").unwrap_or([0.0, 0.0, 1.0]);
    p.on_ground = d.b("og", false);
    p.jetpack = d.b("jp", false);
    p.flying = d.b("fl", false);
    p.in_water = d.f("wt", 0.0);
    p.pitch = d.f("pitch", 0.0);
    p.name = d.s("name", "").to_string();
    p.pid = d.i("pid", 0).max(0) as u32;
    p.seated = seat_of(d.get("seat"));
    let em = d.s("emote", "");
    if em != p.emote {
        p.emote = em.to_string();
        p.emote_t0 = now_s();
    }
    p.face_dir = d.v3("face");
}

fn hotbar_val(hb: &Option<Vec<Option<Item>>>) -> Val {
    match hb {
        Some(h) => Val::Array(h.iter().map(|x| x.as_ref().map_or(Val::Null, |it| json!([it.kind(), it.id()]))).collect()),
        None => Val::Null,
    }
}

fn hotbar_of(v: &Val) -> Option<Vec<Option<Item>>> {
    let a = v.as_array()?;
    Some(
        a.iter()
            .map(|x| {
                let x = x.as_array()?;
                let (k, id) = (x.first()?.as_str()?, x.get(1)?.as_str()?.to_string());
                match k {
                    "material" => Some(Item::Material(id)),
                    "device" => Some(Item::Device(id)),
                    _ => None,
                }
            })
            .collect(),
    )
}

/// 参加者：自分の体の状態（「me」。hotbar は変わったときだけ入れる）
pub fn me_msg(world: &World, hotbar_key: &mut Option<String>) -> Val {
    let p = world.local_player();
    let mut keys: Vec<&String> = world.input_keys.iter().collect();
    keys.sort();
    let mut m = json!({
        "t": "me", "pos": v3_val(p.pos), "vel": v3_val(p.vel), "up": v3_val(p.up), "gv": v3_val(p.ground_vel),
        "og": p.on_ground, "jp": p.jetpack, "fl": p.flying, "thrust": v3_val(p.thrust), "wt": num(p.in_water),
        "keys": keys, "fwd": v3_val(p.look_fwd), "pitch": num(p.pitch), "def": p.defn.s("id", "default"),
        "stand": seat_val(&p.stand), "emote": p.emote, "face": p.face_dir.map(v3_val),
    });
    let hb = hotbar_val(&p.hotbar);
    let k = key_of(&hb);
    if hotbar_key.as_deref() != Some(k.as_str()) {
        *hotbar_key = Some(k);
        m["hotbar"] = hb;
    }
    m
}

/// ホスト：参加者の「me」を当てる（k は world.players の番号）
pub fn apply_me(world: &mut World, k: usize, m: &Val) {
    let def = m.s("def", "");
    let newdef = (!def.is_empty() && world.players[k].defn.s("id", "") != def).then(|| world.player_def(def));
    let seated_gone = {
        let p = &world.players[k];
        p.seated.as_ref().map_or(false, |s| !world.constructs.contains_key(&s.0))
    };
    let p = &mut world.players[k];
    if let Some(d) = newdef {
        p.defn = d;
    }
    p.pos = m.v3("pos").unwrap_or(p.pos);
    p.vel = m.v3("vel").unwrap_or(p.vel);
    p.up = m.v3("up").unwrap_or(p.up);
    p.ground_vel = m.v3("gv").unwrap_or([0.0; 3]);
    p.on_ground = m.b("og", false);
    p.jetpack = m.b("jp", false);
    p.flying = m.b("fl", false);
    p.thrust = m.v3("thrust").unwrap_or([0.0; 3]);
    p.in_water = m.f("wt", 0.0);
    p.input_keys = m.list("keys").iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<HashSet<_>>();
    p.look_fwd = m.v3("fwd").unwrap_or([0.0, 0.0, 1.0]);
    p.pitch = m.f("pitch", 0.0);
    p.stand = seat_of(m.get("stand"));
    let em = m.s("emote", "");
    if em != p.emote {
        p.emote = em.to_string();
        p.emote_t0 = now_s();
    }
    p.face_dir = m.v3("face");
    if let Some(hb) = m.get("hotbar") {
        p.hotbar = hotbar_of(hb);
    }
    if seated_gone {
        p.seated = None;
    }
}

/// ホスト：参加者の持ち物など（「you」の中身）
pub fn you_val(p: &Player) -> Val {
    let inv: Dict = p.inventory.iter().map(|(k, v)| (k.clone(), num(*v))).collect();
    json!({"inventory": inv, "seated": seat_val(&p.seated), "starter_given": p.starter_given,
           "credits_given": p.credits_given, "out_of_fuel": p.out_of_fuel})
}

/// 参加者：「you」を当てる
pub fn apply_you(world: &mut World, m: &Val) {
    let p = world.local_player_mut();
    p.inventory = match m.get("inventory") {
        Some(Val::Object(o)) => o.iter().filter_map(|(k, v)| Some((k.clone(), as_f64(v)?))).collect(),
        _ => Default::default(),
    };
    p.seated = seat_of(m.get("seated"));
    p.starter_given = m.b("starter_given", false);
    p.credits_given = m.b("credits_given", false);
    p.out_of_fuel = m.b("out_of_fuel", false);
    for t in m.list("msgs") {
        if let Some(s) = t.as_str() {
            world.message(s);
        }
    }
}

// ---------------------------------------------------------------- 参加者のワールドの操作をホストへ回す

/// このワールドが参加者のもの（操作はホストへ送る）か
pub fn is_client(w: &World) -> bool {
    w.net.as_ref().map_or(false, |n| n.role() == NetRole::Client)
}

/// 参加者：操作 a をホストへ送る（{"t": "act", "a", "eye", "look", ...extra}）。ホストのワールドで同じ操作をする
pub fn forward_act(w: &mut World, a: &str, look: Option<V3>, extra: Val) {
    let eye = w.local_player().eye();
    let look = look.unwrap_or(w.local_player().look_fwd);
    let mut m = json!({"t": "act", "a": a, "eye": v3_val(eye), "look": v3_val(look)});
    if let (Val::Object(o), Val::Object(x)) = (&mut m, extra) {
        o.extend(x);
    }
    if let Some(n) = w.net.as_mut() {
        n.send(m);
    }
}

/// 参加者：hit を狙った向き（目から当たった点へ）
pub fn look_at(w: &World, hit: Option<&Hit>) -> Option<V3> {
    let h = hit?;
    let d = v3::sub(h.point, w.local_player().eye());
    (v3::norm(d) > 1e-9).then(|| v3::unit(d))
}

/// 参加者の interact の行き先（ボクセルなら {"target": {id, cell}}、無ければ {"none": true}）
pub fn interact_extra(w: &World, hit: Option<&Hit>) -> Val {
    if let Some(h) = hit.filter(|h| h.kind == "voxel") {
        if let Some(c) = h.construct.as_ref().and_then(|id| w.constructs.get(id)) {
            if let Some(cell) = c.cells.get(h.index) {
                return json!({"target": {"id": c.id, "cell": i3_val(*cell)}});
            }
        }
    }
    json!({"none": hit.is_none()})
}
