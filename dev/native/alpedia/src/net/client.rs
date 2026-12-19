//! マルチプレイ（LAN）の参加者側（前の netgame.rs の Joiner・Client、main/netclient.py）。
//!
//! 参加の流れ（[`Joiner`]、別スレッド）：
//!     つなぐ → 名前を送る（合言葉の問いに答える）→ MOD のファイルの一覧を受け取り、足りない物だけ受け取る
//!     （自分の mods/ に同じ物があれば写す。自分の物と違うプログラム（.py）があれば、動かしてよいかを先に聞く）
//!     → ワールドの中身を受け取って、この PC の saves/.net/world に書く
//! その後、メインスレッドで [`load_joined_world`] でそのワールドを読み込み（MOD は受け取った物から）、
//! [`ClientSession::new`] でつないで遊ぶ。
//!
//! 遊んでいる間（[`ClientSession`]）：
//!     自分の体（歩く・跳ぶ）だけ自分の PC で動かしてホストへ知らせる。構築物・ほかの人・MOD の状態はホストから受け取る。
//!     置く・壊す・掘る・E などの操作は World の同じ名前のメソッドがホストへ送る（World.net が参加者のとき）。
//!     MOD の操作（`world.call_addon`）も手元で行ってから、ホストへ送る。
//!
//! ## 遊ぶ画面からの使い方（参加者）
//!
//! ```ignore
//! // アプリの JoinedOpener の中で
//! let res: JoinResult = *result.downcast::<JoinResult>()?;
//! let mut world = load_joined_world(&res, cfg.clone(), None, true)?;   // true：MOD の場所をこのスレッドで受け取った物にしたまま
//! let client = ClientSession::new(res, &mut world);
//! // 毎フレーム：world.step の「代わりに」
//! client.step_player(&mut world, dt, mv, jump, thrust);   // 自分の体（物理の刻みごと）
//! client.tick_world(&mut world, dt);                       // または client.tick(&mut play, dt)
//! if let Some(why) = client.closed() { /* メニューへ（why を出す） */ }
//! // 機器・プログラムの画面を開いている間
//! client.set_editing(Some(cid));   // 閉じたら None
//! // 終わり
//! client.close(&mut world);
//! ```

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::game::{safe_rel, safe_seg};
use super::sync::{self, DevBase, FileSync, NetAges};
use super::{Conn, ConnectError, Msg, NetEvent};
use crate::client::addon::PlayCtx;
use crate::client::menu;
use crate::core::hooks::AddonRef;
use crate::core::player::Player;
use crate::core::world::load::LoadError;
use crate::core::world::{NetLink, NetRole, World};
use crate::util::v3::V3;
use crate::util::{paths, Dict, Val, ValExt};

/// 自分の体を知らせる回数（毎秒）
pub const ME_HZ: f64 = 20.0;
/// 機器の画面で変えた分を送る回数（毎秒）
pub const EDIT_HZ: f64 = 2.0;
/// プログラムのファイルを見る回数（毎秒）
pub const FILE_HZ: f64 = 1.0;

/// 参加者の PC のマルチプレイ用のフォルダ（saves/.net）
pub fn net_dir() -> PathBuf {
    paths::saves().join(".net")
}

/// ホストから受け取った MOD を置く所（cache/net_mods）
pub fn mods_cache() -> PathBuf {
    paths::cache().join("net_mods")
}

// ---------------------------------------------------------------- 参加の準備

/// 参加の設定
#[derive(Clone, Debug)]
pub struct JoinCfg {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub password: String,
    /// プレイヤーの見た目（None ならホストのワールドの既定）
    pub skin: Option<String>,
    /// 自分の mods/（同じ物は写す・違うプログラムは聞く）。None ならゲームの mods/
    pub my_mods: Option<PathBuf>,
    /// 受け取った MOD を置く所。None なら cache/net_mods
    pub cache_dir: Option<PathBuf>,
    /// ワールドを書く所（この下の world/）。None なら saves/.net
    pub net_dir: Option<PathBuf>,
    /// つなぐ・返事を待つ時間（秒）
    pub timeout: f64,
}

impl JoinCfg {
    pub fn new(host: &str, port: u16, name: &str, password: &str) -> JoinCfg {
        JoinCfg {
            host: host.to_string(),
            port,
            name: name.to_string(),
            password: password.to_string(),
            skin: None,
            my_mods: None,
            cache_dir: None,
            net_dir: None,
            timeout: 60.0,
        }
    }
}

/// 参加の準備ができた物（[`Joiner::take_result`] が `Box<dyn Any>` で返す）
pub struct JoinResult {
    pub conn: Conn,
    pub pid: u32,
    /// ホストが決めた自分の名前（同じ名前の人がいれば番号が付く）
    pub name: String,
    pub world: String,
    /// 受け取ったワールドのフォルダ
    pub dir: PathBuf,
    pub host: String,
    pub mods: Vec<String>,
    /// 受け取った MOD の置き場所（ワールドを読み込むときの mods/）
    pub mods_dir: PathBuf,
    /// 書き出し（F9）の置き場所
    pub exports: PathBuf,
}

#[derive(Default)]
struct JoinState {
    status: String,
    done: bool,
    error: Option<String>,
    cancelled: bool,
    consent: Option<Vec<String>>,
    consent_answer: Option<bool>,
    result: Option<JoinResult>,
    conn: Option<Conn>,
}

/// 参加の準備（別スレッドで進める）。メニューの [`menu::Joiner`] を実装する
pub struct Joiner {
    st: Arc<Mutex<JoinState>>,
}

struct JoinErr(String);

impl Joiner {
    /// 別スレッドで参加の準備を始める
    pub fn start(cfg: JoinCfg) -> Joiner {
        let st = Arc::new(Mutex::new(JoinState { status: format!("{}:{} につないでいます…", cfg.host, cfg.port), ..Default::default() }));
        // このスレッドの mods/（参加者の override が入っていない物）を先に決めておく
        let mut cfg = cfg;
        if cfg.my_mods.is_none() {
            cfg.my_mods = Some(paths::mods());
        }
        if cfg.cache_dir.is_none() {
            cfg.cache_dir = Some(mods_cache());
        }
        if cfg.net_dir.is_none() {
            cfg.net_dir = Some(net_dir());
        }
        let s2 = st.clone();
        let spawned = std::thread::Builder::new().name("net-join".into()).spawn(move || run(s2, cfg));
        if let Err(e) = spawned {
            st.lock().unwrap().error = Some(format!("参加のスレッドを始められません: {e}"));
        }
        Joiner { st }
    }

    pub fn status(&self) -> String {
        self.st.lock().unwrap().status.clone()
    }
    pub fn done(&self) -> bool {
        self.st.lock().unwrap().done
    }
    pub fn error(&self) -> Option<String> {
        self.st.lock().unwrap().error.clone()
    }
    /// ホストの MOD に、自分の物と違うプログラムがあるとき、その MOD の名前
    pub fn consent(&self) -> Option<Vec<String>> {
        self.st.lock().unwrap().consent.clone()
    }
    pub fn answer_consent(&self, yes: bool) {
        self.st.lock().unwrap().consent_answer = Some(yes);
    }
    pub fn cancel(&self) {
        let mut s = self.st.lock().unwrap();
        s.cancelled = true;
        if let Some(c) = &s.conn {
            c.close(None);
        }
    }
    pub fn cancelled(&self) -> bool {
        self.st.lock().unwrap().cancelled
    }
    /// 受け取った物（済んでいなければ None）
    pub fn take(&self) -> Option<JoinResult> {
        self.st.lock().unwrap().result.take()
    }
    /// 済むかエラーになるまで待つ（テスト・画面の無いとき）。pump は待つ間に呼ぶ（同じスレッドのホストを進めるなど）
    pub fn wait(&self, timeout: Duration, mut pump: impl FnMut(&Joiner)) -> Result<JoinResult, String> {
        let end = Instant::now() + timeout;
        loop {
            if let Some(e) = self.error() {
                return Err(e);
            }
            if self.done() {
                return self.take().ok_or_else(|| "受け取った物がありません".to_string());
            }
            if Instant::now() > end {
                return Err(format!("時間切れ（{}）", self.status()));
            }
            pump(self);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl menu::Joiner for Joiner {
    fn status(&self) -> String {
        Joiner::status(self)
    }
    fn consent(&self) -> Option<Vec<String>> {
        Joiner::consent(self)
    }
    fn answer_consent(&mut self, yes: bool) {
        Joiner::answer_consent(self, yes)
    }
    fn cancel(&mut self) {
        Joiner::cancel(self)
    }
    fn cancelled(&self) -> bool {
        Joiner::cancelled(self)
    }
    fn error(&self) -> Option<String> {
        Joiner::error(self)
    }
    fn done(&self) -> bool {
        Joiner::done(self)
    }
    fn take_result(&mut self) -> Option<Box<dyn Any>> {
        self.take().map(|r| Box::new(r) as Box<dyn Any>)
    }
}

fn set_status(st: &Arc<Mutex<JoinState>>, s: String) {
    st.lock().unwrap().status = s;
}

fn run(st: Arc<Mutex<JoinState>>, cfg: JoinCfg) {
    log::info!(target: "netclient", "参加を試みます: {}:{}（名前 {}）", cfg.host, cfg.port, cfg.name);
    match join(&st, &cfg) {
        Ok(res) => {
            let mut s = st.lock().unwrap();
            s.result = Some(res);
            s.done = true;
            log::info!(target: "netclient", "参加の準備ができました: {}:{}", cfg.host, cfg.port);
        }
        Err(JoinErr(e)) => {
            let mut s = st.lock().unwrap();
            log::warn!(target: "netclient", "参加できません（{}:{}、{}）: {e}", cfg.host, cfg.port, s.status);
            if let Some(c) = &s.conn {
                c.close(None);
            }
            if !s.cancelled {
                s.error = Some(e);
            }
        }
    }
}

/// types のどれかのメッセージを待つ（error・切断ならエラー）
fn wait_for(st: &Arc<Mutex<JoinState>>, conn: &Conn, types: &[&str], timeout: f64) -> Result<Msg, JoinErr> {
    let end = Instant::now() + Duration::from_secs_f64(timeout);
    let ib = conn.inbox();
    loop {
        if st.lock().unwrap().cancelled {
            return Err(JoinErr("やめました".into()));
        }
        let Some((_, ev)) = ib.get(Some(Duration::from_millis(200))) else {
            if Instant::now() > end {
                return Err(JoinErr("ホストから返事がありません".into()));
            }
            continue;
        };
        let m = match ev {
            NetEvent::Msg(m) => m,
            NetEvent::Closed(why) => {
                let why = why.map(|w| format!("（{w}）")).unwrap_or_default();
                return Err(JoinErr(format!("ホストとのつながりが切れました{why}。ホストがワールドを閉じた・ホストの PC のセキュリティソフトが切った などが考えられます")));
            }
            NetEvent::Open(_) => continue,
        };
        match m.t() {
            "error" => return Err(JoinErr(m.v.s("text", "参加できません").to_string())),
            "bye" => {
                let why = match m.v.s("text", "") {
                    "" => String::new(),
                    t => format!("（{t}）"),
                };
                return Err(JoinErr(format!("ホストとのつながりが切れました{why}。ホストがワールドを閉じた・ホストの PC のセキュリティソフトが切った などが考えられます")));
            }
            t if types.contains(&t) => return Ok(m),
            _ => {}
        }
    }
}

fn file_ok(p: &Path, size: u64, sha: &str) -> bool {
    p.is_file() && std::fs::metadata(p).map_or(false, |m| m.len() == size) && super::sha1_file(p).map_or(false, |h| h == sha)
}

fn join(st: &Arc<Mutex<JoinState>>, cfg: &JoinCfg) -> Result<JoinResult, JoinErr> {
    let (hs, port) = (cfg.host.as_str(), cfg.port);
    let conn = match super::connect(hs, port, Duration::from_secs(5), None) {
        Ok(c) => c,
        Err(ConnectError::Refused(e)) => {
            return Err(JoinErr(format!("{hs}:{port} につなげません（相手が受け付けていません：{e}）。ホストが「LAN に公開」しているか、IP・ポートが合っているかを確かめてください")));
        }
        Err(ConnectError::NoAnswer(e)) => {
            return Err(JoinErr(format!("{hs}:{port} につなげません（返事がありません：{e}）。ホストの PC のファイアウォールで止められていることが多いです（ホストの PC で「LANで公開できるようにする.bat」を実行）")));
        }
    };
    st.lock().unwrap().conn = Some(conn.clone());
    let send = |m: &Msg| conn.send(m).map_err(JoinErr);
    let mut hello = Msg::typed("hello");
    hello.set("name", cfg.name.as_str()).set("proto", super::PROTO);
    send(&hello)?;
    set_status(st, "ホストの返事を待っています…".into());
    let mut w = wait_for(st, &conn, &["welcome", "challenge"], cfg.timeout)?;
    if w.t() == "challenge" {
        let pw = cfg.password.trim();
        if pw.is_empty() {
            return Err(JoinErr("このワールドには合言葉が要ります（マルチプレイの画面の「合言葉」に、ホストから聞いた合言葉を入れてください）".into()));
        }
        let mut a = Msg::typed("auth");
        a.set("mac", super::auth_mac(pw, w.v.s("nonce", "")));
        send(&a)?;
        set_status(st, "合言葉を確かめています…".into());
        w = wait_for(st, &conn, &["welcome"], cfg.timeout)?;
    }
    let wv = w.v.clone();
    // ホストから届いた MOD の名前・ファイルの場所を確かめる（「..」などで、この PC のどこにでも書けないように）
    let manifest: Vec<(String, Vec<(String, u64, String)>)> = wv
        .get("manifest")
        .and_then(|m| m.as_object())
        .map(|o| {
            o.iter()
                .map(|(mid, files)| {
                    let fl = files
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|f| {
                                    let f = f.as_array()?;
                                    Some((f.first()?.as_str()?.to_string(), f.get(1)?.as_u64()?, f.get(2)?.as_str()?.to_string()))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    (mid.clone(), fl)
                })
                .collect()
        })
        .unwrap_or_default();
    for (mid, files) in &manifest {
        if !safe_seg(mid) {
            return Err(JoinErr(format!("ホストから届いた MOD の名前が正しくありません（{mid}）")));
        }
        for (rel, _, _) in files {
            if !safe_rel(rel) {
                return Err(JoinErr(format!("ホストから届いた MOD のファイルの場所が正しくありません（{mid}/{rel}）")));
            }
        }
    }
    let my_mods = cfg.my_mods.clone().unwrap_or_else(paths::mods);
    let cache = cfg.cache_dir.clone().unwrap_or_else(mods_cache);
    // 自分の mods/ と違う（か、自分に無い）プログラム（.py）を持つ MOD は、動かしてよいかを先に聞く
    let mut foreign = vec![];
    for (mid, files) in &manifest {
        let mut n_py = 0;
        let mut differ = false;
        for (rel, size, sha) in files {
            if !rel.to_lowercase().ends_with(".py") {
                continue;
            }
            n_py += 1;
            differ |= !file_ok(&my_mods.join(mid).join(rel), *size, sha);
        }
        if n_py > 0 && differ {
            foreign.push(format!("{mid}（プログラム {n_py} 個）"));
        }
    }
    if !foreign.is_empty() {
        {
            let mut s = st.lock().unwrap();
            s.consent = Some(foreign);
            s.consent_answer = None;
            s.status = "ホストの MOD のプログラムを動かしてよいか、確かめてください".into();
        }
        loop {
            let (c, a) = {
                let s = st.lock().unwrap();
                (s.cancelled, s.consent_answer)
            };
            if c {
                return Err(JoinErr("やめました".into()));
            }
            match a {
                Some(false) => return Err(JoinErr("やめました（ホストの MOD のプログラムを動かさないことにしました）".into())),
                Some(true) => break,
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        st.lock().unwrap().consent = None;
    }
    // MOD：足りない物だけ受け取る
    let mut need: Vec<Val> = vec![];
    let mut asked: HashSet<(String, String)> = HashSet::new();
    let mut total = 0u64;
    for (mid, files) in &manifest {
        let dst = cache.join(mid);
        let want: HashSet<&str> = files.iter().map(|f| f.0.as_str()).collect();
        if dst.is_dir() {
            for (rel, _, p) in super::game::mod_files(&dst) {
                if !want.contains(rel.as_str()) {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        for (rel, size, sha) in files {
            let t = dst.join(rel);
            if file_ok(&t, *size, sha) {
                continue;
            }
            let mine = my_mods.join(mid).join(rel);
            if file_ok(&mine, *size, sha) {
                if let Some(par) = t.parent() {
                    let _ = std::fs::create_dir_all(par);
                }
                if std::fs::copy(&mine, &t).is_ok() {
                    continue;
                }
            }
            asked.insert((mid.clone(), rel.clone()));
            need.push(json!([mid, rel]));
            total += size;
        }
    }
    if !need.is_empty() {
        let _ = std::fs::create_dir_all(&cache);
        let mut got = 0u64;
        set_status(st, format!("MOD を受け取っています… 0 / {:.1} MB", total as f64 / 1e6));
        let mut g = Msg::typed("get_files");
        g.set("files", Val::Array(need));
        send(&g)?;
        let mut parts: HashMap<(String, String), std::fs::File> = HashMap::new();
        loop {
            let m = wait_for(st, &conn, &["file", "files_done"], 120.0)?;
            if m.t() == "files_done" {
                break;
            }
            let key = (m.v.s("mod", "").to_string(), m.v.s("rel", "").to_string());
            if !asked.contains(&key) {
                continue; // 頼んでいないファイルは書かない
            }
            let (md, rel) = (&key.0, &key.1);
            let fin = cache.join(md).join(rel);
            let tmp = cache.join(md).join(format!("{rel}.part"));
            if let Some(par) = tmp.parent() {
                std::fs::create_dir_all(par).map_err(|e| JoinErr(format!("{}: {e}", par.display())))?;
            }
            use std::io::Write;
            if !parts.contains_key(&key) {
                let f = std::fs::File::create(&tmp).map_err(|e| JoinErr(format!("{}: {e}", tmp.display())))?;
                parts.insert(key.clone(), f);
            }
            let data = m.bytes_of("data").unwrap_or(&[]);
            parts.get_mut(&key).unwrap().write_all(data).map_err(|e| JoinErr(format!("{}: {e}", tmp.display())))?;
            got += data.len() as u64;
            set_status(st, format!("MOD を受け取っています… {:.1} / {:.1} MB", got as f64 / 1e6, total as f64 / 1e6));
            if m.v.b("last", false) {
                drop(parts.remove(&key));
                if m.v.b("missing", false) {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(JoinErr(format!("ホストの MOD のファイル {md}/{rel} を受け取れません")));
                }
                std::fs::rename(&tmp, &fin).map_err(|e| JoinErr(format!("{}: {e}", fin.display())))?;
            }
        }
        // 受け取った物を確かめる（SHA-1）
        for (mid, files) in &manifest {
            for (rel, size, sha) in files {
                if asked.contains(&(mid.clone(), rel.clone())) && !file_ok(&cache.join(mid).join(rel), *size, sha) {
                    return Err(JoinErr(format!("受け取った MOD のファイル {mid}/{rel} が壊れています（もう一度参加してください）")));
                }
            }
        }
    }
    set_status(st, "ワールドを受け取っています…".into());
    let mut r = Msg::typed("ready");
    r.set("def", cfg.skin.clone().map(Val::from).unwrap_or(Val::Null));
    send(&r)?;
    let m = wait_for(st, &conn, &["world"], 120.0)?;
    let nd = cfg.net_dir.clone().unwrap_or_else(net_dir);
    let wd = nd.join("world");
    if wd.exists() {
        let _ = std::fs::remove_dir_all(&wd);
    }
    std::fs::create_dir_all(wd.join("scripts")).map_err(|e| JoinErr(format!("{}: {e}", wd.display())))?;
    if let Some(o) = m.v.get("files").and_then(|f| f.as_object()) {
        for (fname, data) in o {
            if !safe_seg(fname) || !fname.ends_with(".json") {
                continue; // ワールドのファイルは、フォルダを含まない .json だけ
            }
            crate::util::val::write_json(&wd.join(fname), data).map_err(JoinErr)?;
        }
    }
    for (name, data) in sync::get_files(&m, m.v.get("scripts")) {
        if sync::safe_script_name(&name) {
            let _ = std::fs::write(wd.join("scripts").join(&name), data);
        }
    }
    let exports = nd.join("exports");
    let _ = std::fs::create_dir_all(&exports);
    set_status(st, "ワールドを読み込んでいます…".into());
    Ok(JoinResult {
        conn,
        pid: wv.i("pid", 0).max(0) as u32,
        name: wv.s("name", &cfg.name).to_string(),
        world: wv.s("world", "world").to_string(),
        dir: wd,
        host: wv.s("host", "").to_string(),
        mods: wv.list("mods").iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
        mods_dir: cache,
        exports,
    })
}

/// 受け取ったワールドを読み込む（MOD は受け取った物から）。addons を渡すと MOD のプログラムの代わりに使う（テスト用）。
/// keep_mods：読み込んだ後も、このスレッドの MOD の場所を受け取った物にしておく（遊ぶ間の絵・音のため。ClientSession::close で戻す）
pub fn load_joined_world(res: &JoinResult, cfg: Val, addons: Option<Vec<AddonRef>>, keep_mods: bool) -> Result<World, LoadError> {
    paths::set_mods_override(Some(res.mods_dir.clone()));
    let r = World::load_dir(&res.world, res.dir.clone(), cfg, addons);
    if !keep_mods {
        paths::set_mods_override(None);
    }
    r
}

// ---------------------------------------------------------------- 遊んでいる間

/// 参加者のワールドの World.net（操作をホストへ送る）
pub struct ClientLink {
    pub conn: Conn,
}

impl NetLink for ClientLink {
    fn role(&self) -> NetRole {
        NetRole::Client
    }
    fn send(&mut self, msg: Val) {
        let _ = self.conn.send(&Msg::new(msg));
    }
    fn can_save(&self) -> bool {
        false
    }
}

/// 参加して遊んでいる間
pub struct ClientSession {
    pub conn: Conn,
    pub pid: u32,
    pub name: String,
    pub host_name: String,
    /// 書き出し（F9）の置き場所（参加者の PC の saves/.net/exports）
    pub exports: PathBuf,
    files: FileSync,
    closed: Option<String>,
    ages: NetAges,
    /// 機器の画面で触っている構築物（id, 開いたときの状態, 次に送る時刻）
    edit: Option<(String, DevBase, Instant)>,
    editing: Option<String>,
    /// この時刻まで、その構築物の機器はホストの値で上書きしない（id → 時刻）
    frozen_until: HashMap<String, Instant>,
    t_me: Option<Instant>,
    t_file: Option<Instant>,
    hotbar_key: Option<String>,
}

impl ClientSession {
    /// 読み込んだワールドにつなぐ（world.net に ClientLink が入る）
    pub fn new(res: JoinResult, world: &mut World) -> ClientSession {
        let mut files = FileSync::new(world.dir.join("scripts"));
        files.mark_all();
        let _ = files.changes();
        world.net = Some(Box::new(ClientLink { conn: res.conn.clone() }));
        world.players[0].name = res.name.clone();
        world.players[0].pid = res.pid;
        log::info!(target: "netclient", "参加中: {}（ホスト {}）", world.name, res.host);
        ClientSession {
            conn: res.conn,
            pid: res.pid,
            name: res.name,
            host_name: res.host,
            exports: res.exports,
            files,
            closed: None,
            ages: NetAges::default(),
            edit: None,
            editing: None,
            frozen_until: HashMap::new(),
            t_me: None,
            t_file: None,
            hotbar_key: None,
        }
    }

    /// ホストとのつながりが切れた（わけ）。遊ぶ画面はメニューへ戻る
    pub fn closed(&self) -> Option<&str> {
        self.closed.as_deref()
    }

    /// 機器・プログラムの画面で触っている構築物（閉じたら None）。変えた分を 2 回/秒ホストへ送る
    pub fn set_editing(&mut self, cid: Option<String>) {
        self.editing = cid;
    }

    /// 自分の体を動かす（物理の刻みごと。world.step の代わり）
    pub fn step_player(&mut self, world: &mut World, dt: f64, mv: V3, jump: bool, thrust_dir: V3) {
        Player::update(world, 0, dt, mv, jump, thrust_dir);
        // 体重は手元では使わない（ホストで伝える）
        for c in world.constructs.values_mut() {
            c.clear_force();
        }
    }

    /// チャットを送る（ホストが全員に出す）
    pub fn chat(&mut self, world: &mut World, text: &str) {
        world.message(&format!("{}: {text}", self.name));
        let mut m = Msg::typed("chat");
        m.set("text", text);
        let _ = self.conn.send(&m);
    }

    /// アクチュエーターの画面の「実行」：設定を先に送ってから、ホストで実行する
    pub fn actuator_run(&mut self, world: &World, cid: &str, i: usize) {
        self.flush_edit(world);
        let Some(c) = world.constructs.get(cid) else { return };
        let Some(cell) = c.cells.get(i) else { return };
        let _ = self.conn.send(&Msg::new(json!({"t": "act", "a": "actuator", "id": cid, "cell": cell})));
    }

    /// 毎フレーム（遊ぶ画面の中身ごと）
    pub fn tick(&mut self, play: &mut PlayCtx, dt: f64) {
        self.tick_world(&mut play.world, dt);
    }

    /// 毎フレーム：届いた物を当て、構築物を進め、自分の体・変えた物をホストへ送る（world.step の代わり）
    pub fn tick_world(&mut self, world: &mut World, dt: f64) {
        self.process(world);
        if self.closed.is_some() {
            return;
        }
        sync::advance(world, &mut self.ages, dt);
        world.time += dt;
        world.orbit_tick(true); // 公転。時刻だけで決まるので、ホストと同じ位置になる
        world.each_addon(|a, w| a.net_client_tick(w, dt));
        let now = Instant::now();
        self.edit_sync(world, now);
        if self.t_me.map_or(true, |t| now.duration_since(t).as_secs_f64() >= 1.0 / ME_HZ) {
            self.t_me = Some(now);
            let m = sync::me_msg(world, &mut self.hotbar_key);
            let _ = self.conn.send(&Msg::new(m));
        }
        if self.t_file.map_or(true, |t| now.duration_since(t).as_secs_f64() >= 1.0 / FILE_HZ) {
            self.t_file = Some(now);
            let ch = self.files.changes();
            if !ch.is_empty() {
                let mut m = Msg::typed("files");
                let f = sync::put_files(&mut m, ch);
                m.set("files", f);
                let _ = self.conn.send(&m);
            }
        }
    }

    fn edit_sync(&mut self, world: &World, now: Instant) {
        let cur = self.editing.clone().filter(|c| world.constructs.contains_key(c));
        match cur {
            Some(cid) => {
                let same = self.edit.as_ref().map_or(false, |e| e.0 == cid);
                if !same {
                    self.flush_edit(world);
                    let base = sync::dev_base(&world.constructs[&cid]);
                    self.edit = Some((cid.clone(), base, now + Duration::from_secs_f64(1.0 / EDIT_HZ)));
                } else if self.edit.as_ref().map_or(false, |e| now >= e.2) {
                    self.flush_edit(world);
                    if let Some(e) = self.edit.as_mut() {
                        e.2 = now + Duration::from_secs_f64(1.0 / EDIT_HZ);
                    }
                }
                self.frozen_until.insert(cid, now + Duration::from_millis(1500));
            }
            None => {
                if self.edit.is_some() {
                    self.flush_edit(world);
                    self.edit = None;
                }
            }
        }
    }

    fn flush_edit(&mut self, world: &World) {
        let Some((cid, base, _)) = self.edit.as_mut() else { return };
        let Some(c) = world.constructs.get(cid.as_str()) else { return };
        let patches = sync::dev_patch(c, base);
        if !patches.is_empty() {
            let _ = self.conn.send(&Msg::new(json!({"t": "dev", "id": cid, "patches": patches})));
            *base = sync::dev_base(c);
        }
        self.frozen_until.insert(cid.clone(), Instant::now() + Duration::from_millis(1500));
    }

    // --- 受け取り ---
    fn process(&mut self, world: &mut World) {
        let ib = self.conn.inbox();
        for _ in 0..5000 {
            let Some((_, ev)) = ib.try_get() else { break };
            let m = match ev {
                NetEvent::Msg(m) => m,
                NetEvent::Closed(why) => {
                    self.closed = Some(why.unwrap_or_else(|| "ホストとのつながりが切れました".into()));
                    log::warn!(target: "netclient", "ホストとのつながりが切れました: {}", self.closed.as_deref().unwrap_or(""));
                    return;
                }
                NetEvent::Open(_) => continue,
            };
            match m.t() {
                "s" => self.state(world, &m),
                "m" => {
                    let now = Instant::now();
                    for e in m.v.list("c") {
                        let cid = e.s("id", "");
                        let devices = self.frozen_until.get(cid).map_or(true, |t| *t < now);
                        if let Some(c) = world.constructs.get_mut(cid) {
                            sync::apply_meta(c, e, devices);
                        }
                    }
                }
                "a" => {
                    if let Some(o) = m.v.get("s").and_then(|s| s.as_object()) {
                        for (name, st) in o {
                            let a = world.addons.iter().find(|a| a.try_borrow().map_or(false, |b| b.name() == name)).cloned();
                            if let Some(a) = a {
                                if let Ok(mut b) = a.try_borrow_mut() {
                                    b.net_apply(world, st);
                                }
                            }
                        }
                    }
                }
                "you" => sync::apply_you(world, &m.v),
                "files" => {
                    for (name, data) in sync::get_files(&m, m.v.get("files")) {
                        if self.files.put(&name, &data) {
                            world.runner.invalidate(&name);
                        }
                    }
                }
                "note" => world.message(m.v.s("text", "")),
                "bye" => {
                    self.closed = Some(match m.v.s("text", "") {
                        "" => "ホストとのつながりが切れました".into(),
                        t => t.to_string(),
                    });
                    self.conn.close(None);
                    return;
                }
                _ => {}
            }
        }
    }

    fn state(&mut self, world: &mut World, m: &Msg) {
        world.time = m.v.f("time", world.time);
        let dt = m.v.f("dt", 0.05);
        for e in m.v.list("c") {
            sync::apply_construct(world, &mut self.ages, m, e, dt);
        }
        for cid in m.v.list("gone") {
            if let Some(cid) = cid.as_str() {
                world.constructs.shift_remove(cid);
                self.ages.age.remove(cid);
            }
        }
        for cr in m.v.list("craters") {
            let k = cr.i("p", -1);
            if k < 0 || k as usize >= world.planets.len() {
                continue;
            }
            let pl = &mut world.planets[k as usize];
            let from = (cr.i("from", 0).max(0) as usize).min(pl.craters.len());
            pl.craters.truncate(from);
            for x in cr.list("list") {
                if let Some(a) = x.as_array() {
                    let f: Vec<f64> = a.iter().filter_map(crate::util::val::as_f64).collect();
                    if f.len() >= 4 {
                        pl.craters.push([f[0], f[1], f[2], f[3]]);
                    }
                }
            }
            pl.craters_changed();
        }
        // ほかの人（world.players[1..]、pid で見分ける）
        let mut seen: HashSet<u32> = HashSet::new();
        for d in m.v.list("pl") {
            let pid = d.i("pid", -1);
            if pid < 0 || pid as u32 == self.pid {
                continue;
            }
            let pid = pid as u32;
            seen.insert(pid);
            let k = match world.players.iter().skip(1).position(|p| p.pid == pid) {
                Some(k) => k + 1,
                None => {
                    let mut p = world.make_player(d.s("def", "default"), d.v3("pos"));
                    p.pid = pid;
                    world.players.push(p);
                    world.players.len() - 1
                }
            };
            let mut p = std::mem::replace(&mut world.players[k], Player::new(Val::Null, [0.0; 3]));
            sync::apply_player_public(world, &mut p, d);
            world.players[k] = p;
        }
        let mut k = 1;
        while k < world.players.len() {
            if seen.contains(&world.players[k].pid) {
                k += 1;
            } else {
                world.players.remove(k);
            }
        }
        if world.actor >= world.players.len() {
            world.actor = 0;
        }
    }

    /// ほかの人（ホストと参加者。名前の一覧の画面に）
    pub fn others<'a>(&self, world: &'a World) -> Vec<&'a Player> {
        world.players.iter().skip(1).collect()
    }

    /// 参加をやめる（ホストに知らせて切る。MOD の場所を元に戻す）
    pub fn close(self, world: &mut World) {
        let _ = self.conn.send(&Msg::typed("bye"));
        let t0 = Instant::now();
        while self.conn.pending() > 0 && t0.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.conn.close(None);
        world.net = None;
        paths::set_mods_override(None);
        log::info!(target: "netclient", "参加を終了");
    }
}
