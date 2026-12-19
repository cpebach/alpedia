//! マルチプレイ（LAN）のゲームの同期のテスト（dev/tests/test_net.py の写し）：同じ PC・同じプロセスの中で
//! ホストと参加者（ワールド 2 つ）をつなぎ、同じ世界が見えること・参加者の操作がホストで行われることを確かめる（画面なし）。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use alpedia::addon_any;
use alpedia::core::construct::{DevIn, VoxelIn};
use alpedia::core::hooks::{Addon, AddonRef, Item};
use alpedia::core::world::World;
use alpedia::net::client::{load_joined_world, ClientSession, JoinCfg, JoinResult, Joiner};
use alpedia::net::game::{HostCfg, HostSession};
use alpedia::net::{self, Msg, NetEvent};
use alpedia::util::v3::{self, V3};
use alpedia::util::{Dict, Val, ValExt};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("alpedia_netgame_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---------------------------------------------------------------- 試しの拡張（MOD の操作・状態の行き来）

/// call("add", [n]) で数を足し（ホストだけ）、net_state で参加者へ送る
struct Counter {
    n: f64,
}

impl Addon for Counter {
    addon_any!();
    fn name(&self) -> &str {
        "counter"
    }
    fn call(&mut self, world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        if path != "add" {
            return None;
        }
        if !alpedia::net::sync::is_client(world) {
            self.n += args.first().and_then(|x| x.as_f64()).unwrap_or(1.0);
            world.message(&format!("足しました: {}", self.n));
        }
        Some(json!(self.n))
    }
    fn net_state(&mut self, _world: &World) -> Option<Val> {
        Some(json!({"n": self.n}))
    }
    fn net_apply(&mut self, _world: &mut World, state: &Val) {
        self.n = state.f("n", self.n);
    }
}

fn counter() -> Vec<AddonRef> {
    vec![Rc::new(RefCell::new(Counter { n: 0.0 })) as AddonRef]
}

// ---------------------------------------------------------------- ホスト・参加者の組

struct Case {
    dir: PathBuf,
    hw: World,
    host: Option<HostSession>,
    cw: Option<World>,
    client: Option<ClientSession>,
}

/// ホストのワールドを作る（scripts/a.py・鋼のブロックとコンピューターを置く）
fn make_host(tag: &str, mods: &[&str], password: &str, mods_root: Option<&Path>, addons: Option<Vec<AddonRef>>) -> Case {
    let dir = tmp(tag);
    let wd = dir.join("h");
    std::fs::create_dir_all(wd.join("scripts")).unwrap();
    let mut s = alpedia::core::world::default_settings();
    s.insert("name".into(), json!("h"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), json!([{"def": "terra", "position": [0, 0, 0], "craters": []}]));
    alpedia::util::val::write_json(&wd.join("world.json"), &Val::Object(s)).unwrap();
    alpedia::util::val::write_json(&wd.join("mods.json"), &json!({"enabled": mods})).unwrap();
    std::fs::write(wd.join("scripts").join("a.py"), "def tick(api):\n    pass\n").unwrap();
    alpedia::util::paths::set_mods_override(mods_root.map(|p| p.to_path_buf()));
    let r = World::load_dir("h", wd, cfg(), addons);
    alpedia::util::paths::set_mods_override(None);
    let mut hw = r.expect("ホストのワールドを読み込める");
    for _ in 0..30 {
        hw.step(DT, [0.0; 3], false, [0.0; 3]);
    }
    // 地面の上に置く
    let pl = &hw.planets[0];
    let up = [0.0, 1.0, 0.0];
    let r = pl.surface_radius(&[up])[0];
    let p = v3::madd(pl.center, up, r + 0.6);
    let vox = vec![VoxelIn::new([0, 0, 0], "steel"), VoxelIn::with_dev([1, 0, 0], "steel", DevIn::new("computer", 2))];
    let c = alpedia::core::world::edit::make_construct(&mut hw, &vox, p, &v3::eye(), 0.5, "台", None);
    hw.add_construct(c);
    let c2 = alpedia::core::world::edit::make_construct(&mut hw, &[VoxelIn::new([0, 0, 0], "steel")], v3::add(p, [4.0, 0.0, 0.0]), &v3::eye(), 0.5, "箱", None);
    hw.add_construct(c2);
    let mut hc = HostCfg::from_cfg(&cfg());
    hc.port = 0;
    hc.name = "host".into();
    hc.password = password.into();
    hc.announce = false;
    hc.mods_dir = mods_root.map(|p| p.to_path_buf());
    let host = HostSession::open(&mut hw, hc).expect("公開できる");
    Case { dir, hw, host: Some(host), cw: None, client: None }
}

impl Case {
    fn host(&mut self) -> &mut HostSession {
        self.host.as_mut().unwrap()
    }

    fn join_cfg(&self, name: &str, password: &str) -> JoinCfg {
        let mut jc = JoinCfg::new("127.0.0.1", self.host.as_ref().unwrap().port(), name, password);
        jc.my_mods = Some(self.dir.join("my_mods"));
        jc.cache_dir = Some(self.dir.join("cache"));
        jc.net_dir = Some(self.dir.join("net"));
        jc.timeout = 20.0;
        jc
    }

    /// 参加の準備（ホストを進めながら待つ）。consent：聞かれたときの答え（聞かれたら Some(一覧) を返す）
    fn try_join(&mut self, jc: JoinCfg, consent: Option<bool>) -> (Result<JoinResult, String>, Option<Vec<String>>) {
        let j = Joiner::start(jc);
        let mut asked = None;
        let (hw, host) = (&mut self.hw, self.host.as_mut().unwrap());
        let r = j.wait(Duration::from_secs(40), |j| {
            if asked.is_none() {
                if let (Some(c), Some(a)) = (j.consent(), consent) {
                    asked = Some(c);
                    j.answer_consent(a);
                }
            }
            hw.step(DT, [0.0; 3], false, [0.0; 3]);
            host.tick(hw, DT);
        });
        (r, asked)
    }

    fn join(&mut self, name: &str, addons: Option<Vec<AddonRef>>) {
        let jc = self.join_cfg(name, "");
        let (r, _) = self.try_join(jc, None);
        let res = r.expect("参加できる");
        let mut cw = load_joined_world(&res, cfg(), addons, false).expect("受け取ったワールドを読み込める");
        let client = ClientSession::new(res, &mut cw);
        self.cw = Some(cw);
        self.client = Some(client);
    }

    fn run_frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    fn run_secs(&mut self, secs: f64) {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            self.frame();
        }
    }

    fn frame(&mut self) {
        self.hw.step(DT, [0.0; 3], false, [0.0; 3]);
        self.host.as_mut().unwrap().tick(&mut self.hw, DT);
        if let (Some(c), Some(cw)) = (self.client.as_mut(), self.cw.as_mut()) {
            c.tick_world(cw, DT);
            c.step_player(cw, DT, [0.0; 3], false, [0.0; 3]);
        }
        std::thread::sleep(Duration::from_millis(3));
    }

    /// 条件が満たされるまで進める（秒まで）
    fn until(&mut self, secs: f64, mut f: impl FnMut(&Case) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            if f(self) {
                return true;
            }
            self.frame();
        }
        f(self)
    }

    fn cw(&mut self) -> &mut World {
        self.cw.as_mut().unwrap()
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        if let (Some(c), Some(cw)) = (self.client.take(), self.cw.as_mut()) {
            c.close(cw);
        }
        if let Some(h) = self.host.take() {
            h.close(&mut self.hw);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn max_diff(a: &[V3], b: &[V3]) -> f64 {
    a.iter().zip(b).map(|(x, y)| v3::norm(v3::sub(*x, *y))).fold(0.0, f64::max)
}

// ---------------------------------------------------------------- テスト

#[test]
fn join_and_see_same_world() {
    let mut cs = make_host("same", &["example_mod"], "", None, None);
    cs.join("bob", None);
    cs.run_frames(60);
    let ok = cs.until(10.0, |c| {
        let cw = c.cw.as_ref().unwrap();
        c.hw.constructs.keys().all(|k| cw.constructs.contains_key(k)) && c.hw.constructs.len() == cw.constructs.len()
    });
    assert!(ok, "参加者にも同じ構築物");
    // 止まるまで進めてから位置を比べる
    cs.until(15.0, |c| c.hw.constructs.values().all(|x| x.asleep));
    cs.run_frames(30);
    for (cid, c) in &cs.hw.constructs {
        let cc = &cs.cw.as_ref().unwrap().constructs[cid];
        assert_eq!(cc.pos.len(), c.pos.len());
        assert!(max_diff(&cc.pos, &c.pos) < 0.02, "{cid} の位置が違う: {}", max_diff(&cc.pos, &c.pos));
    }
    // MOD を受け取った（SHA-1 も同じ）
    let got = cs.dir.join("cache").join("example_mod").join("mod.json");
    assert!(got.exists(), "MOD を受け取った");
    let orig = alpedia::util::paths::mods().join("example_mod").join("mod.json");
    assert_eq!(net::sha1_file(&got).unwrap(), net::sha1_file(&orig).unwrap());
    assert!(cs.cw.as_ref().unwrap().registry.get("materials", "titanium").is_some(), "受け取った MOD の定義を読んだ");
    // プログラムのファイル
    assert!(cs.cw.as_ref().unwrap().dir.join("scripts").join("a.py").exists());
    // ホストに参加者がいる・参加者にホストが見える
    let pid = cs.client.as_ref().unwrap().pid;
    assert_eq!(cs.hw.players.len(), 2);
    assert_eq!(cs.hw.players[1].pid, pid);
    assert_eq!(cs.hw.players[1].name, "bob");
    assert_eq!(cs.cw.as_ref().unwrap().players.len(), 2, "ホストが見える");
    assert_eq!(cs.cw.as_ref().unwrap().players[1].name, "host");
    assert_eq!(cs.host().peers().len(), 1);
    // 参加者の体の位置がホストに届く
    let ok = cs.until(5.0, |c| v3::dist(c.hw.players[1].pos, c.cw.as_ref().unwrap().players[0].pos) < 0.5);
    assert!(ok, "参加者の体の位置がホストに届く");
    assert!(cs.cw.as_ref().unwrap().net.as_ref().map_or(false, |n| !n.can_save()), "参加者は保存しない");
}

#[test]
fn password_is_checked() {
    let mut cs = make_host("pw", &[], "あいことば", None, None);
    let info = { let hw = &cs.hw; cs.host.as_ref().expect("ホスト").info(hw) };
    assert!(info.b("locked", false));
    let jc = cs.join_cfg("bob", "");
    let (r, _) = cs.try_join(jc, None);
    assert!(r.as_ref().err().map_or(false, |e| e.contains("合言葉が要ります")), "{:?}", r.err());
    let jc = cs.join_cfg("bob", "ちがう");
    let (r, _) = cs.try_join(jc, None);
    assert!(r.as_ref().err().map_or(false, |e| e.contains("合言葉が違います")), "{:?}", r.err());
    let jc = cs.join_cfg("bob", "あいことば");
    let (r, _) = cs.try_join(jc, None);
    assert!(r.is_ok(), "{:?}", r.err());
}

#[test]
fn client_actions_run_on_host() {
    let mut cs = make_host("act", &[], "", None, None);
    cs.join("bob", None);
    cs.run_frames(20);
    let n0 = cs.hw.constructs.len();
    // 何も無い所（目の前 3 m）に置く：ホストのワールドで置かれ、参加者にも届く
    let look = v3::unit([0.0, 0.3, 1.0]);
    cs.cw().place(None, &Item::Material("steel".into()), 2, look);
    assert_eq!(cs.cw.as_ref().unwrap().constructs.len(), n0, "参加者の手元では置かない");
    let ok = cs.until(5.0, |c| c.hw.constructs.len() == n0 + 1 && c.cw.as_ref().unwrap().constructs.len() == n0 + 1);
    assert!(ok, "ホストに置かれ、参加者に届く（{} / {}）", cs.hw.constructs.len(), cs.cw.as_ref().unwrap().constructs.len());
    // 置いた物は参加者の前（ホストのプレイヤーの前ではない）
    let new_id = cs.hw.constructs.keys().last().unwrap().clone();
    let com = cs.hw.constructs[&new_id].center_of_mass();
    assert!(v3::dist(com, cs.hw.players[1].pos) < 6.0, "参加者の前に置かれた");
    // E（ボクセルの機器を触る）：ホストで行われる（エラーにならない）
    let (cid, i) = cs
        .cw
        .as_ref()
        .unwrap()
        .constructs
        .values()
        .find_map(|c| c.devs.iter().position(|d| d.is_some()).map(|i| (c.id.clone(), i)))
        .unwrap();
    let hit = alpedia::core::hooks::Hit { kind: "voxel".into(), construct: Some(cid), index: i, face: 2, ..Default::default() };
    cs.cw().interact(Some(&hit));
    cs.run_frames(10);
}

#[test]
fn addon_call_round_trip() {
    let mut cs = make_host("addon", &[], "", None, Some(counter()));
    cs.join("bob", Some(counter()));
    cs.run_frames(10);
    let r = cs.cw().call_addon("counter", "add", &[json!(5)]);
    assert_eq!(r, Some(json!(0.0)), "参加者の手元では数は変わらない");
    let ok = cs.until(5.0, |c| c.hw.addon_ref::<Counter>("counter").map_or(false, |a| a.n == 5.0));
    assert!(ok, "ホストで MOD の操作が行われた");
    let ok = cs.until(5.0, |c| c.cw.as_ref().unwrap().addon_ref::<Counter>("counter").map_or(false, |a| a.n == 5.0));
    assert!(ok, "MOD の状態が参加者に届いた");
    // 結果のメッセージはホストの画面に出ない（参加者へ）
    assert!(!cs.hw.msgs.iter().any(|m| m.1.contains("足しました")));
    // _ で始まる名前は呼べない
    cs.cw().net.as_mut().unwrap().send(json!({"t": "call", "addon": "counter", "path": "_secret", "args": []}));
    cs.run_frames(10);
    assert_eq!(cs.hw.addon_ref::<Counter>("counter").unwrap().n, 5.0);
}

#[test]
fn leave_and_rejoin_keeps_state() {
    let mut cs = make_host("leave", &[], "", None, None);
    cs.join("carol", None);
    cs.run_frames(10);
    assert!(cs.cw.as_ref().unwrap().msgs.iter().all(|m| !m.1.contains("carol が参加")), "自分の参加の知らせは自分には来ない");
    assert!(cs.hw.msgs.iter().any(|m| m.1.contains("carol が参加しました")));
    cs.hw.players[1].inventory.insert("steel".into(), 42.0);
    let ok = cs.until(5.0, |c| c.cw.as_ref().unwrap().players[0].inventory.get("steel") == Some(&42.0));
    assert!(ok, "持ち物が参加者に届く");
    // 参加者が抜ける
    let c = cs.client.take().unwrap();
    let mut cw = cs.cw.take().unwrap();
    c.close(&mut cw);
    let ok = cs.until(5.0, |c| c.hw.players.len() == 1);
    assert!(ok, "参加者がワールドから消えた");
    assert!(cs.hw.msgs.iter().any(|m| m.1.contains("carol が退出しました")));
    assert!(cs.host().known_names().contains(&"carol".to_string()));
    cs.hw.save();
    let pj = alpedia::util::val::read_json(&cs.hw.dir.join("players.json")).unwrap();
    assert!(pj.get("carol").is_some(), "players.json に参加した人の状態");
    // 戻ったら続きから
    cs.join("carol", None);
    cs.run_frames(10);
    assert_eq!(cs.cw.as_ref().unwrap().players[0].inventory.get("steel"), Some(&42.0));
}

#[test]
fn host_close_and_drop_are_handled() {
    let mut cs = make_host("bye", &[], "", None, None);
    cs.join("dave", None);
    cs.run_frames(10);
    // 参加者のつながりがいきなり切れる（bye 無し）：ホストは参加者を消す
    cs.client.as_ref().unwrap().conn.close(None);
    let ok = cs.until(5.0, |c| c.hw.players.len() == 1);
    assert!(ok, "切れた参加者を消した");
    cs.client = None;
    cs.cw = None;
    // もう一度参加して、ホストが閉じる
    cs.join("dave", None);
    cs.run_frames(10);
    let host = cs.host.take().unwrap();
    host.close(&mut cs.hw);
    assert!(cs.hw.net.is_none());
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end && cs.client.as_ref().unwrap().closed().is_none() {
        let (c, cw) = (cs.client.as_mut().unwrap(), cs.cw.as_mut().unwrap());
        c.tick_world(cw, DT);
        std::thread::sleep(Duration::from_millis(5));
    }
    let why = cs.client.as_ref().unwrap().closed().map(|s| s.to_string());
    assert!(why.as_deref().map_or(false, |w| w.contains("ホストがワールドを閉じました")), "{why:?}");
    // Drop で host を閉じないように、空のホストを作り直しておく
    let mut hc = HostCfg::from_cfg(&cfg());
    hc.port = 0;
    hc.announce = false;
    cs.host = Some(HostSession::open(&mut cs.hw, hc).unwrap());
}

/// 試しの MOD（mod.json・素材・プログラム・大きなファイル）を mods_root に作る
fn make_mod(root: &Path) -> Vec<u8> {
    let d = root.join("netmod");
    std::fs::create_dir_all(d.join("code")).unwrap();
    std::fs::create_dir_all(d.join("data")).unwrap();
    std::fs::write(d.join("mod.json"), r#"{"id": "netmod", "name": "通信の試し", "version": "1.0", "type": "addon"}"#).unwrap();
    std::fs::write(d.join("code").join("hello.py"), "print('hello')\n").unwrap();
    // CHUNK（512 KB）より大きい：分けて送る
    let big: Vec<u8> = (0..1_300_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    std::fs::write(d.join("data").join("big.bin"), &big).unwrap();
    big
}

#[test]
fn mod_files_transfer_with_consent() {
    let dir = tmp("modroot");
    let hm = dir.join("host_mods");
    let big = make_mod(&hm);
    let mut cs = make_host("mods", &["netmod"], "", Some(&hm), None);
    // 自分の mods/ が空：ホストの MOD のプログラムは「違う」ので聞かれる。断ると参加しない
    let jc = cs.join_cfg("bob", "");
    let (r, asked) = cs.try_join(jc, Some(false));
    let asked = asked.expect("聞かれた");
    assert!(asked.iter().any(|a| a.contains("netmod")), "{asked:?}");
    assert!(r.as_ref().err().map_or(false, |e| e.contains("動かさない")), "{:?}", r.err());
    assert!(!cs.dir.join("cache").join("netmod").join("code").exists(), "断ったのにプログラムを受け取った");
    // 動かしてよいと答えると、ファイルを全部受け取る（SHA-1 が同じ）
    let jc = cs.join_cfg("bob", "");
    let (r, asked) = cs.try_join(jc, Some(true));
    assert!(asked.is_some());
    let res = r.expect("参加できる");
    let got = std::fs::read(res.mods_dir.join("netmod").join("data").join("big.bin")).unwrap();
    assert_eq!(net::sha1_hex(&got), net::sha1_hex(&big));
    assert!(res.mods_dir.join("netmod").join("code").join("hello.py").exists());
    let cw = load_joined_world(&res, cfg(), None, false).expect("読み込める");
    assert!(cw.registry.loaded_mods.contains(&"netmod".to_string()), "受け取った MOD を読み込んだ");
    drop(res);
    // 自分の mods/ と同じ物なら聞かない（写すだけ）
    let _ = std::fs::remove_dir_all(cs.dir.join("cache"));
    let mut jc = cs.join_cfg("bob", "");
    jc.my_mods = Some(hm.clone());
    let (r, asked) = cs.try_join(jc, Some(false));
    assert!(asked.is_none(), "同じ物なのに聞かれた");
    assert!(r.is_ok(), "{:?}", r.err());
    drop(cs);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn host_only_sends_listed_mod_files() {
    let mut cs = make_host("listed", &["example_mod"], "", None, None);
    let conn = net::connect("127.0.0.1", cs.host().port(), Duration::from_secs(5), None).unwrap();
    let pump = |cs: &mut Case, secs: f64| -> Vec<Msg> {
        let mut out = vec![];
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            cs.host.as_mut().unwrap().tick(&mut cs.hw, DT);
            if let Some((_, NetEvent::Msg(m))) = conn.inbox().get(Some(Duration::from_millis(20))) {
                out.push(m);
            }
        }
        out
    };
    let bad = json!([["..", "main/config.py"], ["example_mod", "../../main/config.py"], ["C:", "run.py"]]);
    let mut m = Msg::typed("get_files");
    m.set("files", bad.clone());
    conn.send(&m).unwrap();
    assert!(pump(&mut cs, 0.5).iter().all(|m| m.t() != "file"), "受け付ける前にファイルを送った");
    let mut h = Msg::typed("hello");
    h.set("name", "eve").set("proto", net::PROTO);
    conn.send(&h).unwrap();
    pump(&mut cs, 0.3);
    let mut files = bad.as_array().unwrap().clone();
    files.push(json!(["example_mod", "mod.json"]));
    let mut m = Msg::typed("get_files");
    m.set("files", Val::Array(files));
    conn.send(&m).unwrap();
    let got: Vec<Msg> = pump(&mut cs, 1.0).into_iter().filter(|m| m.t() == "file").collect();
    assert_eq!(got.len(), 4);
    for g in &got {
        let ok = g.v.s("mod", "") == "example_mod" && g.v.s("rel", "") == "mod.json";
        assert_eq!(g.v.b("missing", false), !ok, "{:?}", g.v);
        if !ok {
            assert_eq!(g.bytes_of("data"), Some(&[][..]));
        }
    }
    conn.close(None);
}

#[test]
fn script_files_and_device_edits_sync() {
    let mut cs = make_host("files", &[], "", None, None);
    cs.join("bob", None);
    cs.run_frames(10);
    let (cid, i) = cs
        .cw
        .as_ref()
        .unwrap()
        .constructs
        .values()
        .find_map(|c| c.devs.iter().position(|d| d.is_some()).map(|i| (c.id.clone(), i)))
        .unwrap();
    // 機器の画面で名前・設定を変える
    cs.client.as_mut().unwrap().set_editing(Some(cid.clone()));
    cs.run_frames(2);
    {
        let d = cs.cw().constructs.get_mut(&cid).unwrap().devs[i].as_mut().unwrap();
        d.name = "メイン".into();
        d.state.insert("script".into(), json!("a.py"));
    }
    std::fs::write(cs.cw.as_ref().unwrap().dir.join("scripts").join("b.py"), "X = 1\n").unwrap();
    cs.client.as_mut().unwrap().set_editing(None);
    let hb = cs.hw.dir.join("scripts").join("b.py");
    let ok = cs.until(5.0, |c| {
        let d = c.hw.constructs[&cid].devs[i].as_ref().unwrap();
        d.name == "メイン" && d.state.s("script", "") == "a.py" && hb.exists()
    });
    assert!(ok, "機器の設定・プログラムのファイルがホストに届く");
    assert_eq!(std::fs::read_to_string(&hb).unwrap(), "X = 1\n");
    // ホストで変えたファイルも参加者に届く
    std::fs::write(cs.hw.dir.join("scripts").join("c.py"), "Y = 2\n").unwrap();
    let cp = cs.cw.as_ref().unwrap().dir.join("scripts").join("c.py");
    assert!(cs.until(5.0, |_| cp.exists()), "ホストのファイルが参加者に届く");
    let _: Dict = Dict::new();
}
