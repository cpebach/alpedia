//! ゲーム内スクリプト（ScriptRunner）のテスト：サンドボックス・エラーの行・時間切れ・表示・ログ。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpedia::core::construct::{Construct, Device, Mode, PowerStatus};
use alpedia::core::registry::Registry;
use alpedia::core::world::World;
use alpedia::script::ScriptRunner;
use alpedia::util::{Dict, Val};
use indexmap::IndexMap;
use serde_json::json;

fn registry() -> Registry {
    let mut r = Registry::default();
    let mut devs = IndexMap::new();
    devs.insert("computer".to_string(), json!({"id": "computer", "type": "computer", "params": {"interval": 0.05}}));
    r.defs.insert("devices".into(), devs);
    r
}

fn construct(reg: &Arc<Registry>, script: &str) -> Construct {
    let mut st = Dict::new();
    st.insert("script".into(), Val::from(script));
    st.insert("running".into(), Val::Bool(true));
    Construct {
        id: "c1".into(),
        name: "テスト".into(),
        size: 0.5,
        cells: vec![[0, 0, 0]],
        mats: vec!["steel".into()],
        devs: vec![Some(Device { def: "computer".into(), dir: 2, name: "".into(), state: st })],
        links: BTreeSet::new(),
        extras: BTreeMap::new(),
        pos: vec![[0.0; 3]; 8],
        rest: vec![[[0.0; 3]; 8]],
        storage: Dict::new(),
        cavity_air: HashMap::new(),
        anchor_to: None,
        soft_ok: false,
        reg: reg.clone(),
        vel: vec![[0.0; 3]; 8],
        act_scale: vec![[1.0; 3]],
        far_time: 0.0,
        version: 1,
        powered: true,
        status: PowerStatus { production: 10.0, demand: 1.0, stored: 10.0, capacity: 10.0, ratio: 1.0 },
        index: HashMap::from([([0, 0, 0], 0)]),
        mode: Mode::default(),
        no_contact: false,
        ext_colliders: vec![],
        ext_events: vec![],
        asleep: false,
        sleep_t: 0.0,
        frame: -1,
        force: vec![[0.0; 3]; 8],
        mass: vec![1.0; 8],
        inv_mass: vec![1.0; 8],
        rotors: vec![],
        dirty: false,
        notes: vec![],
        settle: 0.0,
        stage_req: false,
        door_ver: 0,
        slow_dt: 0.0,
        phys: Default::default(),
        devc: Default::default(),
    }
}

fn world(dir: &Path, script: &str) -> World {
    let reg = Arc::new(registry());
    let mut constructs = IndexMap::new();
    constructs.insert("c1".to_string(), construct(&reg, script));
    World {
        name: "t".into(),
        cfg: json!({}),
        dir: dir.to_path_buf(),
        net: None,
        time: 0.0,
        time_scale: 1.0,
        constructs,
        planets: vec![],
        players: vec![],
        actor: 0,
        msgs: VecDeque::new(),
        input_keys: HashSet::new(),
        registry: reg,
        settings: Dict::new(),
        city: None,
        mega: None,
        addons: vec![],
        mods: vec![],
        substeps: 1,
        iters: 1,
        runner: ScriptRunner::default(),
        radio: Default::default(),
        cache: Default::default(),
    }
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("alpedia_script_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    d
}

/// スクリプトを書いて 1 回動かし、コンピューターの状態を返す
fn run(tag: &str, src: &str, ticks: usize) -> (Dict, World) {
    let d = tmpdir(tag);
    std::fs::write(d.join("scripts").join("s.py"), src).unwrap();
    let mut w = world(&d, "s.py");
    for _ in 0..ticks {
        ScriptRunner::tick(&mut w, "c1", 0.05);
    }
    let st = w.constructs["c1"].devs[0].as_ref().unwrap().state.clone();
    (st, w)
}

fn err(st: &Dict) -> String {
    st.get("error").and_then(|e| e.as_str()).unwrap_or("").to_string()
}

#[test]
fn normal_script_with_allowed_modules() {
    let src = "import math, random, statistics\n\
               def tick(api):\n    \
                   api.memory['n'] = api.memory.get('n', 0) + 1\n    \
                   api.log('ok', int(math.sqrt(25)), statistics.mean([1, 2, 3]))\n    \
                   api.display('こんにちは')\n";
    let (st, w) = run("ok", src, 3);
    assert_eq!(err(&st), "", "{st:?}");
    assert_eq!(st["memory"]["n"], json!(3));
    let logs = st["_log"].as_array().unwrap();
    assert_eq!(logs.last().unwrap(), "[0.0] ok 5 2");
    assert!(st.get("display").is_some(), "{st:?}");
    assert!(w.msgs.iter().any(|(_, m)| m.contains("ok 5 2")));
}

#[test]
fn print_goes_to_log() {
    let (st, _) = run("print", "def tick(api):\n    print('a', 1)\n", 1);
    assert_eq!(err(&st), "");
    assert_eq!(st["_log"].as_array().unwrap().last().unwrap(), "[0.0] a 1");
}

#[test]
fn missing_tick_and_error_line() {
    let (st, _) = run("notick", "x = 1\n", 1);
    assert!(err(&st).contains("tick(api) 関数がありません"), "{}", err(&st));
    let (st, w) = run("errline", "def tick(api):\n    a = 1\n    b = a / 0\n", 1);
    assert!(err(&st).starts_with("ZeroDivisionError"), "{}", err(&st));
    assert_eq!(st["error_line"], json!(3));
    assert_eq!(st["running"], json!(false));
    assert!(w.msgs.iter().any(|(_, m)| m.starts_with("スクリプトエラー")));
    let (st, _) = run("syntax", "def tick(api):\n    if\n", 1);
    assert!(err(&st).starts_with("SyntaxError"), "{}", err(&st));
    assert_eq!(st["error_line"], json!(2));
}

#[test]
fn infinite_loop_is_stopped() {
    let t0 = std::time::Instant::now();
    let (st, _) = run("loop", "def tick(api):\n    while True:\n        pass\n", 1);
    assert!(err(&st).contains("時間がかかりすぎたので止めました"), "{}", err(&st));
    assert!(t0.elapsed().as_secs_f64() < 5.0);
}

#[test]
fn no_power_stops() {
    let d = tmpdir("power");
    std::fs::write(d.join("scripts").join("s.py"), "def tick(api):\n    pass\n").unwrap();
    let mut w = world(&d, "s.py");
    w.constructs["c1"].status.ratio = 0.0;
    ScriptRunner::tick(&mut w, "c1", 0.05);
    let st = &w.constructs["c1"].devs[0].as_ref().unwrap().state;
    assert_eq!(err(st), "電力不足");
}

#[test]
fn sandbox_escapes_fail() {
    let cases = [
        ("dunder", "def tick(api):\n    x = ().__class__\n"),
        ("dunder_name", "def tick(api):\n    __import__('os')\n"),
        ("getattr", "def tick(api):\n    getattr((), '__class__')\n"),
        ("hasattr", "def tick(api):\n    api.log(hasattr((), '__class__'))\n    getattr(api, '_p')\n"),
        ("fstring", "def tick(api):\n    f'{().__class__}'\n"),
        ("os", "import os\ndef tick(api):\n    pass\n"),
        ("sys_via_stats", "import statistics\ndef tick(api):\n    statistics.sys\n"),
        ("random_os", "import random\ndef tick(api):\n    random._os\n"),
        ("api_p", "def tick(api):\n    api._p\n"),
        ("builtins", "def tick(api):\n    __builtins__\n"),
        ("open", "def tick(api):\n    open('x.txt', 'w')\n"),
        ("eval", "def tick(api):\n    eval('1')\n"),
        ("gi_frame", "def g():\n    yield 1\ndef tick(api):\n    g().gi_frame\n"),
    ];
    for (tag, src) in cases {
        let (st, _) = run(&format!("esc_{tag}"), src, 1);
        assert!(!err(&st).is_empty(), "{tag}: 逃げられた {st:?}");
        assert_eq!(st["running"], json!(false), "{tag}");
    }
}

#[test]
fn removing_env_resets() {
    let d = tmpdir("env");
    std::fs::write(d.join("scripts").join("s.py"), "n = 0\ndef tick(api):\n    global n\n    n += 1\n    api.memory['n'] = n\n").unwrap();
    let mut w = world(&d, "s.py");
    for _ in 0..3 {
        ScriptRunner::tick(&mut w, "c1", 0.05);
    }
    assert_eq!(w.constructs["c1"].devs[0].as_ref().unwrap().state["memory"]["n"], json!(3));
    ScriptRunner::reset_state(&mut w.constructs["c1"].devs[0].as_mut().unwrap().state);
    ScriptRunner::tick(&mut w, "c1", 0.05);
    assert_eq!(w.constructs["c1"].devs[0].as_ref().unwrap().state["memory"]["n"], json!(1));
}
