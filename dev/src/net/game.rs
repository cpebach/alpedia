//! マルチプレイ（LAN）のゲームの同期：ホスト側。
//! 参加者側は [`crate::net::client`]（Joiner・ClientSession）、メニューの口は [`crate::net::menuhost`]。
//!
//! ホストの PC がワールド（セーブ・MOD）を持ち、物理・プログラム・MOD の決まりを全部動かす。
//! 参加者の PC は結果を受け取って描き、自分の体（歩く・跳ぶ）だけを自分で動かして知らせてくる。
//! 参加者の操作（置く・壊す・掘る・E・機器の設定・プログラム・MOD の操作）はホストに送られ、ホストのワールドで行う。
//!
//! ## 遊ぶ画面からの使い方（ホスト）
//!
//! ```ignore
//! // ポーズメニューの「LAN に公開」
//! let host = HostSession::open(&mut world, HostCfg::from_cfg(&cfg))?;   // world.net に HostLink が入る
//! // 毎フレーム：物理を進めた「後」に
//! world.step(dt, mv, jump, thrust);
//! host.tick(&mut world, dt);
//! // 遊ぶ画面を閉じる（保存はその前に world.save()。参加した人の状態は players.json に書かれる）
//! host.close(&mut world);
//! ```
//!
//! ## 参加者とホストのメッセージ（`Msg` の "t"）
//!
//! 参加の流れ：`hello{name, proto}` →（合言葉があれば `challenge{nonce}` → `auth{mac}`）→ `welcome{pid, name, world, mods,
//! loaded, manifest, host}` → `get_files{files: [[mod, rel]]}` → `file{mod, rel, data(バイト列), last, missing?}` × n →
//! `files_done` → `ready{def}` → `world{files: {名前: JSON}, scripts: {名前: バイト列}, craters_from}`。
//! 遊んでいる間：ホスト → 参加者 `s`（構築物・プレイヤー・掘削跡）・`m`（メタ）・`a`（MOD の状態）・`you`（持ち物など）・
//! `files`・`note`・`bye`。参加者 → ホスト `me`・`act{a: place|remove|dig|interact|key|import|actuator}`・`dev`・`files`・
//! `call{addon, path, args}`・`chat{text}`・`bye`。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::json;

use super::sync::{self, ConsTracker, FileSync, MetaTracker};
use super::{Announcer, Conn, Inbox, Listener, Msg, NetEvent};
use crate::core::hooks::{Hit, Item};
use crate::core::world::{NetLink, NetRole, World};
use crate::util::v3::{self, V3};
use crate::util::val::{as_i3, v3_val};
use crate::util::{paths, Dict, Val, ValExt};

/// 構築物・プレイヤーの位置を送る回数（毎秒）
pub const STATE_HZ: f64 = 20.0;
/// 機器・資源など
pub const META_HZ: f64 = 8.0;
/// MOD の状態
pub const ADDON_HZ: f64 = 10.0;
/// プログラムのファイル
pub const FILE_HZ: f64 = 1.0;
/// MOD のファイルを分けて送る大きさ
pub const CHUNK: usize = 512 * 1024;

// ---------------------------------------------------------------- 名前の確かめ

/// 相手から届いたファイル名・フォルダ名の 1 つ分として使ってよいか（区切り・ドライブ・「..」を含まない）
pub fn safe_seg(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && !s.chars().any(|c| matches!(c, '/' | '\\' | ':' | '\0' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
}

/// 相手から届いた相対パス（a/b/c）として使ってよいか
pub fn safe_rel(s: &str) -> bool {
    !s.is_empty() && s.len() <= 400 && !s.starts_with('/') && s.split('/').all(safe_seg)
}

/// p が root の中か（実際の場所で確かめる。名前の確かめに加えて念のため）
pub fn inside(root: &Path, p: &Path) -> bool {
    let (Ok(r), Ok(q)) = (root.canonicalize(), p.canonicalize()) else { return false };
    q != r && q.starts_with(&r)
}

/// この PC の人の名前（設定に無いとき）
pub fn default_name() -> String {
    let n = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).or_else(|_| std::env::var("COMPUTERNAME")).unwrap_or_else(|_| "player1".into());
    n.chars().take(24).collect()
}

// ---------------------------------------------------------------- MOD のファイルの一覧

thread_local! {
    static SHA_CACHE: RefCell<HashMap<(PathBuf, std::time::SystemTime, u64), String>> = RefCell::new(HashMap::new());
}

/// ファイルの SHA-1（場所・更新時刻・大きさが同じなら覚えた物）
pub fn sha1_cached(f: &Path) -> Result<String, String> {
    let m = std::fs::metadata(f).map_err(|e| format!("{}: {e}", f.display()))?;
    let key = (f.to_path_buf(), m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len());
    if let Some(h) = SHA_CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return Ok(h);
    }
    let h = super::sha1_file(f)?;
    SHA_CACHE.with(|c| c.borrow_mut().insert(key, h.clone()));
    Ok(h)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().map_or(false, |n| n == "__pycache__") {
                continue;
            }
            walk(&p, out);
        } else if p.is_file() {
            out.push(p);
        }
    }
}

/// MOD のフォルダの中のファイル（相対パス, 大きさ）。並びは名前の順
pub fn mod_files(root: &Path) -> Vec<(String, u64, PathBuf)> {
    let mut all = vec![];
    walk(root, &mut all);
    let mut out: Vec<(String, u64, PathBuf)> = all
        .into_iter()
        .filter(|p| !matches!(p.extension().and_then(|e| e.to_str()), Some("pyc" | "pyo")))
        .filter(|p| !p.to_string_lossy().ends_with(".part"))
        .filter_map(|p| {
            let rel = p.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
            let size = std::fs::metadata(&p).ok()?.len();
            Some((rel, size, p))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// MOD のファイルの一覧 {MOD名: [[相対パス, 大きさ, sha1], ...]}（参加者が足りない物だけ受け取るため）
pub fn mod_manifest(mods_dir: &Path, mod_ids: &[String]) -> Val {
    let mut out = Dict::new();
    for mid in mod_ids {
        let root = mods_dir.join(mid);
        let files: Vec<Val> = if root.is_dir() {
            mod_files(&root)
                .into_iter()
                .filter_map(|(rel, size, p)| Some(json!([rel, size, sha1_cached(&p).ok()?])))
                .collect()
        } else {
            vec![]
        };
        out.insert(mid.clone(), Val::Array(files));
    }
    Val::Object(out)
}

// ---------------------------------------------------------------- ホスト

/// ホストの設定
#[derive(Clone, Debug)]
pub struct HostCfg {
    /// 受け付けるポート（0 なら空いているポート）
    pub port: u16,
    /// ホストの人の名前
    pub name: String,
    /// 合言葉（空なら誰でも参加できる）
    pub password: String,
    /// LAN に知らせる（UDP のブロードキャスト）
    pub announce: bool,
    pub discovery_port: u16,
    /// MOD のファイルを送る元（None ならゲームの mods/）
    pub mods_dir: Option<PathBuf>,
}

impl HostCfg {
    /// ゲーム設定（config/settings.json の multiplayer）から
    pub fn from_cfg(cfg: &Val) -> HostCfg {
        let mp = cfg.get("multiplayer").cloned().unwrap_or(Val::Null);
        let name = match mp.s("name", "").trim() {
            "" => default_name(),
            n => n.chars().take(24).collect(),
        };
        HostCfg {
            port: mp.i("port", super::PORT as i64).clamp(0, 65535) as u16,
            name,
            password: mp.s("password", "").trim().to_string(),
            announce: true,
            discovery_port: super::DISCOVERY_PORT,
            mods_dir: None,
        }
    }
}

/// ホストと World.net（HostLink）が共に持つ物
#[derive(Default)]
pub struct HostShared {
    /// 前に参加した人の状態（名前 → player.json の形）。players.json に保存する
    pub known: Dict,
    /// ワールドの中から全員へ送りたいメッセージ（NetLink::send）
    pub outbox: Vec<Val>,
}

/// ホストのワールドの World.net
pub struct HostLink {
    pub shared: Rc<RefCell<HostShared>>,
}

impl NetLink for HostLink {
    fn role(&self) -> NetRole {
        NetRole::Host
    }
    fn send(&mut self, msg: Val) {
        self.shared.borrow_mut().outbox.push(msg);
    }
    fn can_save(&self) -> bool {
        true
    }
    fn save_extra(&mut self, world: &World) {
        let mut sh = self.shared.borrow_mut();
        for p in world.players.iter().skip(1) {
            if !p.name.is_empty() {
                sh.known.insert(p.name.clone(), p.to_save());
            }
        }
        if !sh.known.is_empty() {
            if let Err(e) = crate::util::val::write_json(&world.dir.join("players.json"), &Val::Object(sh.known.clone())) {
                log::error!(target: "netserver", "players.json を書けません: {e}");
            }
        }
    }
}

/// 参加者 1 人（つながり 1 本）
struct Peer {
    conn: Conn,
    addr: String,
    name: Option<String>,
    pid: Option<u32>,
    ready: bool,
    you_key: String,
    nonce: Option<String>,
    hello: Option<Val>,
    authed: bool,
}

/// 遊ぶ画面に出す、参加している人
#[derive(Clone, Debug)]
pub struct PeerInfo {
    pub pid: u32,
    pub name: String,
    pub addr: String,
}

/// ホスト（LAN に公開しているワールド）
pub struct HostSession {
    pub cfg: HostCfg,
    inbox: Inbox,
    listener: Listener,
    announcer: Option<Announcer>,
    port: u16,
    mods_dir: PathBuf,
    peers: HashMap<u64, Peer>,
    next_pid: u32,
    cons: ConsTracker,
    meta: MetaTracker,
    craters: Vec<usize>,
    felled: Vec<usize>,
    addon_sent: HashMap<String, String>,
    files: FileSync,
    shared: Rc<RefCell<HostShared>>,
    manifest: Option<Val>,
    t: [Option<Instant>; 4],
    last_state: f64,
}

fn note(text: &str) -> Msg {
    let mut m = Msg::typed("note");
    m.set("text", text);
    m
}

fn error_msg(text: &str) -> Msg {
    let mut m = Msg::typed("error");
    m.set("text", text);
    m
}

/// players[k] の番号（pid で探す）
fn player_index(world: &World, pid: u32) -> Option<usize> {
    world.players.iter().enumerate().skip(1).find(|(_, p)| p.pid == pid).map(|(k, _)| k)
}

impl HostSession {
    /// ワールドを LAN に公開する（受け付け・知らせを始め、world.net に HostLink を入れる）
    pub fn open(world: &mut World, cfg: HostCfg) -> Result<HostSession, String> {
        let inbox = Inbox::new();
        let listener = Listener::new(cfg.port, &inbox)?;
        let port = listener.port();
        let mut files = FileSync::new(world.dir.join("scripts"));
        files.mark_all();
        let _ = files.changes();
        let known = crate::util::val::read_json(&world.dir.join("players.json")).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let shared = Rc::new(RefCell::new(HostShared { known, outbox: vec![] }));
        let mods_dir = cfg.mods_dir.clone().unwrap_or_else(paths::mods);
        let mut me = HostSession {
            inbox,
            listener,
            announcer: None,
            port,
            mods_dir,
            peers: HashMap::new(),
            next_pid: 1,
            cons: ConsTracker::new(),
            meta: MetaTracker::new(),
            craters: world.planets.iter().map(|p| p.craters.len()).collect(),
            felled: world.planets.iter().map(|p| p.felled.len()).collect(),
            addon_sent: HashMap::new(),
            files,
            shared: shared.clone(),
            manifest: None,
            t: [None; 4],
            last_state: world.time,
            cfg,
        };
        if me.cfg.announce {
            match Announcer::new(me.info(world), me.cfg.discovery_port) {
                Ok(a) => me.announcer = Some(a),
                Err(e) => log::warn!(target: "netserver", "LAN への知らせを始められません（IP アドレスでは参加できます）: {e}"),
            }
        }
        world.net = Some(Box::new(HostLink { shared }));
        world.players[0].name = me.cfg.name.clone();
        let addrs = super::local_addresses();
        log::info!(target: "netserver",
            "LAN に公開: {} ポート {port}（{}）。参加できないときは、この PC のファイアウォールで TCP {port}・UDP {} を許可してください（LANで公開できるようにする.bat）",
            world.name, addrs.join(", "), me.cfg.discovery_port);
        world.message(&format!("LAN に公開しました（{}）", me.addresses().join(", ")));
        Ok(me)
    }

    /// 受け付けているポート
    pub fn port(&self) -> u16 {
        self.port
    }

    /// LAN の知らせの中身
    pub fn info(&self, world: &World) -> Val {
        json!({"world": world.name, "host": self.cfg.name, "port": self.port, "players": 1 + self.ready_count(),
               "locked": !self.cfg.password.is_empty(), "mods": world.mods})
    }

    /// 参加する人に伝える「IP:ポート」
    pub fn addresses(&self) -> Vec<String> {
        super::local_addresses().into_iter().map(|ip| format!("{ip}:{}", self.port)).collect()
    }

    /// 遊んでいる参加者（プレイヤーの一覧の画面に）
    pub fn peers(&self) -> Vec<PeerInfo> {
        let mut v: Vec<PeerInfo> = self
            .peers
            .values()
            .filter(|p| p.ready)
            .map(|p| PeerInfo { pid: p.pid.unwrap_or(0), name: p.name.clone().unwrap_or_default(), addr: p.addr.clone() })
            .collect();
        v.sort_by_key(|p| p.pid);
        v
    }

    /// 前に参加した人の名前
    pub fn known_names(&self) -> Vec<String> {
        self.shared.borrow().known.keys().cloned().collect()
    }

    fn ready_count(&self) -> usize {
        self.peers.values().filter(|p| p.ready).count()
    }

    fn ready_conns(&self, except: Option<u64>, alive: bool) -> Vec<Conn> {
        self.peers
            .iter()
            .filter(|(id, p)| Some(**id) != except && p.ready && (!alive || p.conn.alive()))
            .map(|(_, p)| p.conn.clone())
            .collect()
    }

    fn broadcast(conns: &[Conn], m: &Msg) {
        for c in conns {
            let _ = c.send(m);
        }
    }

    /// ホストの人のチャット（全員に出す）
    pub fn chat(&mut self, world: &mut World, text: &str) {
        let line = format!("{}: {text}", self.cfg.name);
        world.message(&line);
        Self::broadcast(&self.ready_conns(None, true), &note(&line));
    }

    fn due(&mut self, k: usize, hz: f64, now: Instant) -> bool {
        match self.t[k] {
            Some(t) if now.duration_since(t).as_secs_f64() < 1.0 / hz => false,
            _ => {
                self.t[k] = Some(now);
                true
            }
        }
    }

    /// 毎フレーム（world.step の後）：届いた物を処理し、参加者へ状態を送る
    pub fn tick(&mut self, world: &mut World, dt: f64) {
        let _ = dt;
        self.process(world);
        if let Some(a) = &self.announcer {
            a.set_info(self.info(world));
        }
        let out = std::mem::take(&mut self.shared.borrow_mut().outbox);
        let ready = self.ready_conns(None, true);
        for v in out {
            Self::broadcast(&ready, &Msg::new(v));
        }
        if ready.is_empty() {
            self.last_state = world.time;
            return;
        }
        let now = Instant::now();
        if self.due(0, STATE_HZ, now) {
            self.send_state(world, &ready);
        }
        if self.due(1, META_HZ, now) {
            let m = self.meta.diff(world);
            if !m.is_empty() {
                let mut msg = Msg::typed("m");
                msg.set("c", Val::Array(m));
                Self::broadcast(&ready, &msg);
            }
        }
        if self.due(2, ADDON_HZ, now) {
            self.send_addons(world, &ready);
        }
        if self.due(3, FILE_HZ, now) {
            let ch = self.files.changes();
            if !ch.is_empty() {
                let mut msg = Msg::typed("files");
                let f = sync::put_files(&mut msg, ch);
                msg.set("files", f);
                Self::broadcast(&ready, &msg);
            }
        }
        let ids: Vec<u64> = self.peers.iter().filter(|(_, p)| p.ready).map(|(k, _)| *k).collect();
        for id in ids {
            self.send_you(world, id);
        }
    }

    fn send_state(&mut self, world: &World, ready: &[Conn]) {
        let mut msg = Msg::typed("s");
        let (c, gone) = self.cons.diff(world, &mut msg);
        let mut pls = vec![sync::player_public(&world.players[0], 0, &self.cfg.name)];
        for p in world.players.iter().skip(1) {
            pls.push(sync::player_public(p, p.pid, &p.name));
        }
        let mut craters = vec![];
        for (k, pl) in world.planets.iter().enumerate() {
            // 切った木：増えたら全部送る（数は少ない）
            if self.felled.get(k).is_some_and(|n| *n != pl.felled.len()) {
                self.felled[k] = pl.felled.len();
                craters.push(json!({"p": k, "from": pl.craters.len(), "felled": pl.felled}));
            }
            let n = pl.craters.len();
            let n0 = self.craters.get(k).copied().unwrap_or(0);
            if n != n0 {
                let start = n0.min(n);
                let list: Vec<Val> = pl.craters[start..n].iter().map(|c| json!(c)).collect();
                craters.push(json!({"p": k, "from": start, "list": list}));
                if k < self.craters.len() {
                    self.craters[k] = n;
                }
            }
        }
        msg.set("time", world.time).set("dt", world.time - self.last_state).set("c", Val::Array(c)).set("gone", json!(gone)).set("pl", Val::Array(pls));
        if !craters.is_empty() {
            msg.set("craters", Val::Array(craters));
        }
        self.last_state = world.time;
        Self::broadcast(ready, &msg);
    }

    fn send_addons(&mut self, world: &mut World, ready: &[Conn]) {
        let mut out = Dict::new();
        let mut states: Vec<(String, Val)> = vec![];
        let list = world.addons.clone();
        for a in list {
            let Ok(mut b) = a.try_borrow_mut() else { continue };
            if let Some(st) = b.net_state(world) {
                states.push((b.name().to_string(), st));
            }
        }
        for (name, st) in states {
            let key = sync::key_of(&st);
            if self.addon_sent.get(&name) != Some(&key) {
                self.addon_sent.insert(name.clone(), key);
                out.insert(name, st);
            }
        }
        if !out.is_empty() {
            let mut msg = Msg::typed("a");
            msg.set("s", Val::Object(out));
            Self::broadcast(ready, &msg);
        }
    }

    fn send_you(&mut self, world: &mut World, id: u64) {
        let Some(peer) = self.peers.get_mut(&id) else { return };
        let Some(k) = peer.pid.and_then(|pid| player_index(world, pid)) else { return };
        let you = sync::you_val(&world.players[k]);
        let key = sync::key_of(&you);
        let msgs = std::mem::take(&mut world.players[k].msgs);
        if key != peer.you_key || !msgs.is_empty() {
            peer.you_key = key;
            let mut m = Msg::typed("you");
            if let Val::Object(o) = you {
                for (kk, v) in o {
                    m.set(&kk, v);
                }
            }
            m.set("msgs", json!(msgs));
            let _ = peer.conn.send(&m);
        }
    }

    // --- 受け取り ---
    fn process(&mut self, world: &mut World) {
        for _ in 0..2000 {
            let Some((conn, ev)) = self.inbox.try_get() else { break };
            match ev {
                NetEvent::Open(ip) => {
                    log::info!(target: "netserver", "つながりを受け付けました: {ip}");
                    self.peers.insert(conn.id(), Peer {
                        conn, addr: ip, name: None, pid: None, ready: false, you_key: String::new(), nonce: None, hello: None, authed: false,
                    });
                }
                NetEvent::Closed(why) => self.leave(world, conn.id(), why),
                NetEvent::Msg(m) => self.handle(world, &conn, &m),
            }
        }
    }

    fn handle(&mut self, world: &mut World, conn: &Conn, m: &Msg) {
        let id = conn.id();
        let Some(peer) = self.peers.get(&id) else { return };
        let (has_pid, ready) = (peer.pid.is_some(), peer.ready);
        match m.t() {
            "bye" => self.leave(world, id, None),
            "hello" => self.hello(world, id, &m.v),
            "auth" => self.auth(world, id, m),
            // 受け付ける前（名前・合言葉の前）は、ファイルも準備も受け付けない
            "get_files" | "ready" if !has_pid => {}
            "get_files" => self.send_files(id, m.v.list("files")),
            "ready" => self.ready(world, id, &m.v),
            _ if ready => self.game_msg(world, id, m),
            _ => {}
        }
    }

    fn hello(&mut self, world: &mut World, id: u64, m: &Val) {
        let Some(peer) = self.peers.get_mut(&id) else { return };
        log::info!(target: "netserver", "参加の申し込み: {}（{}）", m.s("name", "?"), peer.addr);
        if m.i("proto", -1) != super::PROTO {
            let _ = peer.conn.send(&error_msg("ゲームの版が違うので参加できません（ホストと同じ版にしてください）"));
            return;
        }
        if !self.cfg.password.is_empty() && !peer.authed {
            // 合言葉があるワールド：問い（毎回違う乱数）を送り、答え（auth）が合ってから受け付ける
            let nonce = super::new_nonce();
            let mut c = Msg::typed("challenge");
            c.set("nonce", nonce.as_str());
            peer.nonce = Some(nonce);
            peer.hello = Some(m.clone());
            let _ = peer.conn.send(&c);
            return;
        }
        if peer.pid.is_some() {
            return; // 2 回目の申し込みは無視
        }
        let mut name: String = m.s("name", "").trim().chars().take(24).collect();
        if name.is_empty() {
            name = "player".into();
        }
        let mut used: HashSet<String> = HashSet::new();
        used.insert(self.cfg.name.clone());
        for p in self.peers.values() {
            if let Some(n) = &p.name {
                used.insert(n.clone());
            }
        }
        let base = name.clone();
        let mut k = 2;
        while used.contains(&name) {
            name = format!("{base}{k}");
            k += 1;
        }
        let pid = self.next_pid;
        self.next_pid += 1;
        let loaded = world.registry.loaded_mods.clone();
        if self.manifest.is_none() {
            self.manifest = Some(mod_manifest(&self.mods_dir, &loaded));
        }
        let peer = self.peers.get_mut(&id).unwrap();
        peer.name = Some(name.clone());
        peer.pid = Some(pid);
        let mut w = Msg::typed("welcome");
        w.set("pid", pid).set("name", name.as_str()).set("world", world.name.as_str()).set("mods", json!(world.mods))
            .set("loaded", json!(loaded)).set("manifest", self.manifest.clone().unwrap_or(Val::Null)).set("host", self.cfg.name.as_str());
        let _ = peer.conn.send(&w);
    }

    /// 合言葉の答え。合えば申し込み（hello）の続き、違えば断って切る
    fn auth(&mut self, world: &mut World, id: u64, m: &Msg) {
        let Some(peer) = self.peers.get_mut(&id) else { return };
        let Some(nonce) = peer.nonce.take() else { return }; // 1 つの問いに答えは 1 回だけ
        if !super::auth_check(&self.cfg.password, &nonce, m.v.s("mac", "")) {
            log::warn!(target: "netserver", "合言葉が違うので断りました: {}", peer.addr);
            let _ = peer.conn.send(&error_msg("合言葉が違います"));
            let c = peer.conn.clone();
            // 送り終わってから閉じる（届く前に切らない）
            let t0 = Instant::now();
            while c.pending() > 0 && t0.elapsed() < Duration::from_millis(500) {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(30));
            c.close(None);
            self.peers.remove(&id);
            return;
        }
        peer.authed = true;
        let hello = peer.hello.take().unwrap_or(Val::Null);
        self.hello(world, id, &hello);
    }

    fn send_files(&mut self, id: u64, files: &[Val]) {
        let Some(peer) = self.peers.get(&id) else { return };
        let conn = peer.conn.clone();
        for it in files {
            let a = it.as_array();
            let mid = a.and_then(|a| a.first()).map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_else(|| x.to_string())).unwrap_or_default();
            let rel = a.and_then(|a| a.get(1)).map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_else(|| x.to_string())).unwrap_or_default();
            // 参加者が頼めるのは、このワールドの MOD の一覧（manifest）に載っているファイルだけ（名前も場所も確かめる）
            let listed = safe_seg(&mid)
                && safe_rel(&rel)
                && self.manifest.as_ref().and_then(|mf| mf.get(&mid)).and_then(|l| l.as_array()).map_or(false, |l| {
                    l.iter().any(|e| e.get(0).and_then(|x| x.as_str()) == Some(rel.as_str()))
                });
            let root = self.mods_dir.join(&mid);
            let f = root.join(&rel);
            let ok = listed && inside(&root, &f) && inside(&self.mods_dir, &root) && f.is_file();
            let data = if ok { std::fs::read(&f).ok() } else { None };
            match data {
                None => {
                    let mut m = Msg::typed("file");
                    m.set("mod", mid.as_str()).set("rel", rel.as_str()).set_bytes("data", vec![]).set("last", true).set("missing", true);
                    let _ = conn.send(&m);
                }
                Some(d) => {
                    let n = d.len();
                    let mut off = 0;
                    loop {
                        let end = (off + CHUNK).min(n);
                        let mut m = Msg::typed("file");
                        m.set("mod", mid.as_str()).set("rel", rel.as_str()).set_bytes("data", d[off..end].to_vec()).set("last", end >= n);
                        let _ = conn.send(&m);
                        off = end;
                        if off >= n {
                            break;
                        }
                    }
                }
            }
        }
        let _ = conn.send(&Msg::typed("files_done"));
    }

    fn ready(&mut self, world: &mut World, id: u64, m: &Val) {
        let Some(peer) = self.peers.get(&id) else { return };
        if peer.ready {
            return;
        }
        let (pname, pid) = (peer.name.clone().unwrap_or_default(), peer.pid.unwrap_or(0));
        let old = self.shared.borrow().known.get(&pname).cloned();
        let mut p = match &old {
            Some(o) => {
                let d = match o.s("def", "") {
                    "" => m.s("def", "").to_string(),
                    d => d.to_string(),
                };
                let mut p = world.make_player(&d, None);
                p.load_save(o);
                p
            }
            None => {
                let lp = world.local_player();
                let side = v3::cross(lp.up, lp.look_fwd);
                let at = v3::add(lp.pos, v3::add(v3::scl(side, 1.5), v3::scl(lp.up, 0.2)));
                let up = lp.up;
                let mut p = world.make_player(m.s("def", ""), Some(at));
                p.up = up;
                p
            }
        };
        p.name = pname.clone();
        p.pid = pid;
        p.seated = None;
        world.players.push(p);
        let k = world.players.len() - 1;
        world.as_player(k, |w| w.each_addon(|a, w| a.on_player_join(w, k)));
        let mut snap = world.snapshot(false);
        for (f, v) in snap.iter_mut() {
            if f == "player.json" {
                *v = world.players[k].to_save();
            }
        }
        let mut msg = Msg::typed("world");
        let files: Dict = snap.into_iter().collect();
        msg.set("files", Val::Object(files));
        let sc = sync::put_files(&mut msg, self.files.all());
        msg.set("scripts", sc);
        msg.set("craters_from", json!(world.planets.iter().map(|p| p.craters.len()).collect::<Vec<_>>()));
        let peer = self.peers.get_mut(&id).unwrap();
        let _ = peer.conn.send(&msg);
        peer.ready = true;
        let addr = peer.addr.clone();
        world.message(&format!("{pname} が参加しました"));
        log::info!(target: "netserver", "参加: {pname}（{addr}）");
        Self::broadcast(&self.ready_conns(Some(id), false), &note(&format!("{pname} が参加しました")));
    }

    fn leave(&mut self, world: &mut World, id: u64, why: Option<String>) {
        let Some(peer) = self.peers.remove(&id) else { return };
        peer.conn.close(None);
        if !peer.ready {
            log::info!(target: "netserver", "参加の途中で切れました: {}（{}）{}", peer.addr, peer.name.as_deref().unwrap_or("名前の前"), why.unwrap_or_default());
            return;
        }
        let nm = peer.name.unwrap_or_default();
        if let Some(k) = peer.pid.and_then(|pid| player_index(world, pid)) {
            let p = world.players.remove(k);
            if world.actor >= world.players.len() {
                world.actor = 0;
            }
            self.shared.borrow_mut().known.insert(nm.clone(), p.to_save());
        }
        world.message(&format!("{nm} が退出しました"));
        log::info!(target: "netserver", "退出: {nm}");
        Self::broadcast(&self.ready_conns(None, false), &note(&format!("{nm} が退出しました")));
    }

    // --- 参加者の操作 ---
    fn game_msg(&mut self, world: &mut World, id: u64, m: &Msg) {
        let Some(pid) = self.peers.get(&id).and_then(|p| p.pid) else { return };
        let Some(k) = player_index(world, pid) else { return };
        let v = &m.v;
        match m.t() {
            "me" => sync::apply_me(world, k, v),
            "act" => world.as_player(k, |w| act(w, k, v)),
            "dev" => sync::apply_dev_patch(world, v.s("id", ""), v.list("patches")),
            "files" => {
                let fs = sync::get_files(m, v.get("files"));
                let mut fwd = Msg::typed("files");
                let mut ok = vec![];
                for (name, data) in fs {
                    if self.files.put(&name, &data) {
                        world.runner.invalidate(&name);
                        ok.push((name, data));
                    }
                }
                // ほかの参加者へも（送った人には送り返さない）
                if !ok.is_empty() {
                    let f = sync::put_files(&mut fwd, ok);
                    fwd.set("files", f);
                    Self::broadcast(&self.ready_conns(Some(id), false), &fwd);
                }
            }
            "call" => {
                let n0 = world.players[k].msgs.len();
                let args: Vec<Val> = v.list("args").to_vec();
                let _ = world.run_addon_call(k, v.s("addon", ""), v.s("path", ""), &args);
                // 結果のメッセージは参加者の PC が先に出している
                if let Some(p) = world.players.get_mut(k) {
                    p.msgs.truncate(n0);
                }
            }
            "chat" => {
                let name = world.players[k].name.clone();
                let line = format!("{name}: {}", v.s("text", ""));
                world.message(&line);
                Self::broadcast(&self.ready_conns(Some(id), false), &note(&line));
            }
            _ => {}
        }
    }

    /// 公開をやめる（参加者に知らせて切る。参加した人はワールドから消える）
    pub fn close(mut self, world: &mut World) {
        let conns: Vec<Conn> = self.peers.values().map(|p| p.conn.clone()).collect();
        let mut bye = Msg::typed("bye");
        bye.set("text", "ホストがワールドを閉じました");
        Self::broadcast(&conns, &bye);
        let t0 = Instant::now();
        while conns.iter().any(|c| c.pending() > 0) && t0.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(5));
        }
        for c in &conns {
            c.close(None);
        }
        // 参加した人の状態を覚えてから消す（あとで保存すれば players.json に入る）
        for p in world.players.iter().skip(1) {
            if !p.name.is_empty() {
                self.shared.borrow_mut().known.insert(p.name.clone(), p.to_save());
            }
        }
        world.players.truncate(1);
        world.actor = 0;
        self.peers.clear();
        self.listener.close();
        if let Some(a) = self.announcer.take() {
            a.close();
        }
        world.net = None;
        log::info!(target: "netserver", "LAN への公開を終了");
    }
}

fn hit_from(w: &mut World, k: usize, v: &Val) -> Option<Hit> {
    let p = &w.players[k];
    let eye = v.v3("eye").unwrap_or_else(|| p.eye());
    let look = v.v3("look").unwrap_or([0.0, 0.0, 1.0]);
    let reach = p.defn.f("reach", 8.0);
    w.raycast_aim(eye, look, reach)
}

/// 参加者 k の操作をホストのワールドで行う（world.actor は k）
fn act(w: &mut World, k: usize, v: &Val) {
    let look: V3 = v.v3("look").unwrap_or([0.0, 0.0, 1.0]);
    match v.s("a", "") {
        "remove" => {
            if let Some(h) = hit_from(w, k, v).filter(|h| h.kind == "voxel") {
                w.remove(Some(&h));
            }
        }
        "paint" => {
            if let Some(h) = hit_from(w, k, v) {
                w.paint(Some(&h), v.s("color", ""));
            }
        }
        "dig" => {
            if let Some(h) = hit_from(w, k, v).filter(|h| ["terrain", "water", "tree"].contains(&h.kind.as_str())) {
                w.dig(Some(&h), 0.8);
            }
        }
        "place" => {
            let h = if v.b("air", false) { None } else { hit_from(w, k, v) };
            let it = v.list("item");
            let (kind, id) = (it.first().and_then(|x| x.as_str()).unwrap_or(""), it.get(1).and_then(|x| x.as_str()).unwrap_or(""));
            let item = match kind {
                "material" => Item::Material(id.to_string()),
                "device" => Item::Device(id.to_string()),
                _ => return,
            };
            let dir = v.i("dir", 2).clamp(0, 5) as usize;
            w.place(h.as_ref(), &item, dir, look);
        }
        "interact" => {
            if let Some(tg) = v.get("target").filter(|t| t.is_object()) {
                let (cid, cell) = (tg.s("id", "").to_string(), tg.get("cell").and_then(as_i3));
                let hit = w.constructs.get(&cid).and_then(|c| {
                    let i = *c.index.get(&cell?)?;
                    Some(Hit { kind: "voxel".into(), construct: Some(cid.clone()), index: i, face: 2, point: c.voxel_center(i), ..Default::default() })
                });
                if let Some(h) = hit {
                    w.interact(Some(&h));
                }
                return;
            }
            let h = if v.b("none", false) { None } else { hit_from(w, k, v) };
            w.interact(h.as_ref());
        }
        "key" => w.key_pressed(v.s("key", ""), Some(k)),
        "import" => {
            let data = sync::unpack_import(v.get("data").unwrap_or(&Val::Null));
            w.place_import(data, None, Some(look));
        }
        "actuator" => {
            let cid = v.s("id", "").to_string();
            let i = v.get("cell").and_then(as_i3).and_then(|cell| w.constructs.get(&cid).and_then(|c| c.index.get(&cell).copied()));
            if let Some(i) = i {
                let msg = crate::core::actuator::act_execute_preset(w, &cid, i);
                if !msg.is_empty() {
                    w.message(&msg);
                }
            }
        }
        _ => {}
    }
}
