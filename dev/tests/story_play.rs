//! シナリオモード（mods/story「それでも」）の通しのテスト。
//!
//! - 序章 → 第8章（ルミナス号の修理）まで、ガイアで遊んで進める
//! - 第8章の給油 → 第9章の発進で給油口を切り離す
//! - 第9章（月への自動飛行）→ 第10章（ミカガに会う → ムービー2本）
//! - 第11章（迎撃のプログラム）→ 第12章（ロボット）→ 終章（再加速）
//! - エピローグ（記念写真 → 打ち上げ → 軌道 → エンドロール）
//! - ドローン・ホバーバイクはブロックプログラムで飛ぶ

use std::collections::HashSet;
use std::path::PathBuf;

use alpedia::core::construct::DIRS;
use alpedia::core::hooks::{Hit, Item};
use alpedia::core::newworld;
use alpedia::core::world::World;
use alpedia::mods::scenario_blocks::WeaponsAddon;
use alpedia::mods::soredemo_cast::CastAddon;
use alpedia::mods::story::addon::{cell_world, StoryAddon};
use alpedia::mods::story::script::script;
use alpedia::mods::story::{programs, sites, space};
use alpedia::script::blocks;
use alpedia::util::paths;
use alpedia::util::v3::{self, V3};
use alpedia::util::Val;
use serde_json::json;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

/// テストごとの名前でシナリオのワールドを作る（終わったら消す）
struct Tmp {
    name: String,
    dir: PathBuf,
}

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let name = format!("t_play_{tag}_{}", std::process::id());
        let dir = paths::world_dir(&name);
        let _ = std::fs::remove_dir_all(&dir);
        newworld::create_world(&name, &["story".to_string()], None, "earth").expect("シナリオのワールドを作れる");
        Tmp { name, dir }
    }
    fn load(&self) -> World {
        World::load(&self.name, cfg()).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        alpedia::util::bg::wait(); // 裏で書いている章の保存が終わってから消す
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ---------------------------------------------------------------------- 道具

fn run_for(w: &mut World, sec: f64, dt: f64) {
    for _ in 0..(sec / dt).round() as usize {
        w.step(dt, [0.0; 3], false, [0.0; 3]);
    }
}

fn run(w: &mut World, sec: f64) {
    run_for(w, sec, 1.0 / 60.0);
}

fn story(w: &World) -> std::cell::Ref<'_, StoryAddon> {
    w.addon_ref::<StoryAddon>("story").expect("物語の MOD")
}

fn ix(cid: &str) -> usize {
    script().chapter_ids.iter().position(|c| c == cid).unwrap_or_else(|| panic!("章 {cid} が無い"))
}

/// 今の章の ID（終わっていれば "end"）
fn ch(w: &World) -> String {
    let k = story(w).st["ch"].as_u64().unwrap() as usize;
    script().chapter_ids.get(k).cloned().unwrap_or_else(|| "end".into())
}

fn jump(w: &mut World, cid: &str) {
    w.call_addon("story", "jump", &[json!(ix(cid))]).expect("物語の MOD の jump");
}

fn goal(w: &World, g: &str) -> bool {
    story(w).goal(g)
}

fn st(w: &World) -> Val {
    story(w).st.clone()
}

fn movies(w: &World) -> Vec<String> {
    st(w)["movies"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn con_id(w: &World, role: &str) -> Option<String> {
    story(w).con(w, role).map(|c| c.id.clone())
}

fn dev(w: &World, role: &str, def: &str, name: Option<&str>) -> Option<(String, usize)> {
    story(w).dev(w, role, Some(def), name).map(|(c, i)| (c.id.clone(), i))
}

fn com(w: &World, cid: &str) -> V3 {
    w.constructs[cid].center_of_mass()
}

fn map_xz(w: &World, p: V3) -> (f64, f64) {
    story(w).map_xz(w, p)
}

fn ground(w: &World, x: f64, z: f64, lift: f64) -> (V3, V3) {
    story(w).map.as_ref().expect("地図").ground(x, z, lift)
}

fn terra(w: &World) -> usize {
    story(w).map.as_ref().expect("地図").planet
}

fn point(w: &World, k: &str) -> V3 {
    *story(w).points.get(k).unwrap_or_else(|| panic!("目印 {k} が無い"))
}

fn tp(w: &mut World, x: f64, z: f64) {
    let (p, up) = ground(w, x, z, 1.2);
    let pl = w.player_mut();
    pl.pos = p;
    pl.vel = [0.0; 3];
    pl.up = up;
    pl.seated = None;
}

fn vhit(cid: &str, i: usize, face: usize) -> Hit {
    Hit { kind: "voxel".into(), construct: Some(cid.to_string()), index: i, face, ..Default::default() }
}

fn use_(w: &mut World, role: &str, def: &str, name: Option<&str>) {
    let (c, i) = dev(w, role, def, name).unwrap_or_else(|| panic!("{role} の {def}"));
    w.interact(Some(&vhit(&c, i, 2)));
}

fn sit(w: &mut World, role: &str) {
    let (c, i) = dev(w, role, "seat", None).unwrap_or_else(|| panic!("{role} の席"));
    let cell = w.constructs[&c].cells[i];
    w.player_mut().seated = Some((c, cell));
}

fn place_on(w: &mut World, role: &str, cell: [i64; 3], item: Item) -> bool {
    let Some(cid) = con_id(w, role) else { return false };
    for (f, d) in DIRS.iter().enumerate() {
        let nb = [cell[0] - d[0], cell[1] - d[1], cell[2] - d[2]];
        if let Some(&k) = w.constructs[&cid].index.get(&nb) {
            return w.place(Some(&vhit(&cid, k, f)), &item, 0, [0.0, 0.0, 1.0]);
        }
    }
    false
}

fn save_prog(w: &mut World, base: &str, prog: &Val) {
    let sd = w.dir.join("scripts");
    let bf = format!("{base}.blocks.json");
    blocks::save(&sd.join(&bf), prog).expect("ブロックを保存");
    std::fs::write(sd.join(format!("{base}.py")), blocks::to_python(prog, &bf).expect("py にする")).unwrap();
    w.runner.invalidate(&format!("{base}.py"));
}

fn until_goal(w: &mut World, gid: &str, sec: f64) -> bool {
    for _ in 0..(sec * 4.0) as usize {
        run(w, 0.25);
        if goal(w, gid) {
            return true;
        }
    }
    false
}

/// 章 cid が終わるまで（最大 sec 秒）進める。keys は 1 秒ごとに押すキーを決める
fn until(w: &mut World, cid: &str, sec: f64, dt: f64, keys: Option<&dyn Fn(&mut World) -> HashSet<String>>) -> bool {
    for _ in 0..sec as usize {
        if let Some(k) = keys {
            w.input_keys = k(w);
        }
        run_for(w, 1.0, dt);
        if ch(w) != cid {
            return true;
        }
    }
    let mut extra = String::new();
    if cid == "launch" {
        if let Some(sid) = con_id(w, "ship") {
            let c = &w.constructs[&sid];
            let rel = v3::sub(c.center_of_mass(), point(w, "pad"));
            let u = point(w, "pad_up");
            let h = v3::dot(rel, u);
            let side = v3::norm(v3::madd(rel, u, -h));
            let ph = story(w).computer_var(w, "ship", "段階");
            extra = format!(" 発着場から 高さ {h:.2} 横 {side:.2} 速さ {:.2} 飛行 {} 段階 {ph:?} {:?}", v3::norm(c.velocity()), st(w)["moonflight"], c.mode);
        }
    }
    eprintln!("章 {cid} が終わらない：目標 {}{extra}", st(w)["goals"]);
    false
}

fn keys(k: &[&str]) -> HashSet<String> {
    k.iter().map(|s| s.to_string()).collect()
}

fn n_vox(w: &World, cid: &str) -> usize {
    w.constructs[cid].n()
}

fn dev_dir(w: &World, cid: &str, cell: [i64; 3]) -> usize {
    let c = &w.constructs[cid];
    c.devs[c.index[&cell]].as_ref().expect("機器").dir
}

fn computer_state(w: &World, role: &str, name: Option<&str>) -> Val {
    let (c, i) = dev(w, role, "computer", name).expect("コンピューター");
    json!(w.constructs[&c].devs[i].as_ref().unwrap().state)
}

fn cast_talk(w: &mut World, key: &str) -> String {
    w.call_addon("cast", "talk", &[json!(key)]).and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn story_talk(w: &mut World, tag: &str) -> String {
    w.call_addon("story", "talk", &[json!(tag)]).and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn npcs(w: &World) -> Vec<String> {
    w.addon_ref::<CastAddon>("cast").map(|c| c.npcs.keys().cloned().collect()).unwrap_or_default()
}

fn planet_id(w: &World, p: V3) -> String {
    let k = w.nearest_planet(p).expect("近い天体");
    w.planets[k].defn["id"].as_str().unwrap_or("").to_string()
}

/// 第8章の給油：給油車から配管を2つ → 給油口を E で結合 → 燃料ポンプを E → 満タン
fn fuel_up(w: &mut World) {
    let cart = con_id(w, "cart").expect("給油車がある");
    assert!(story(w).anchored_set(w).contains(&cart), "給油が済むまで給油車は動かない");
    for h in sites::HOSE.iter().rev() {
        assert!(place_on(w, "cart", *h, Item::Device("pipe".into())), "{h:?}");
    }
    run(w, 0.4);
    assert!(goal(w, "hose"));
    use_(w, "ship", "actuator", Some("給油口"));
    run(w, 0.4);
    assert!(goal(w, "couple"), "給油口で結合");
    assert!(con_id(w, "cart").is_none(), "給油車は船とひとつになる");
    use_(w, "ship", "fuel_pump", None);
    for _ in 0..80 {
        run_for(w, 1.0, 1.0 / 30.0);
        if ch(w) != "repair" {
            break;
        }
    }
    assert_ne!(ch(w), "repair", "ポンプで船のタンクが満タンになる");
}

fn repair_ship(w: &mut World) {
    for h in sites::SHIP_HOLES {
        let sid = con_id(w, "ship").unwrap();
        if !w.constructs[&sid].index.contains_key(&h) {
            assert!(place_on(w, "ship", h, Item::Material("steel".into())), "{h:?}");
        }
    }
    for t in sites::SHIP_THRUSTERS {
        let sid = con_id(w, "ship").unwrap();
        if !w.constructs[&sid].index.contains_key(&t) {
            assert!(place_on(w, "ship", t, Item::Device("thruster".into())), "{t:?}");
        }
    }
}

// ---------------------------------------------------------------------- テスト

#[test]
fn playthrough_on_terra() {
    let t = Tmp::new("terra");
    let mut w = t.load();
    // 序章：見回す・ビーコンまで歩く・起動
    for k in 0..20 {
        let a = k as f64 * 0.15;
        w.player_mut().look_fwd = [a.sin(), 0.0, a.cos()];
        run(&mut w, 0.05);
    }
    let b = con_id(&w, "beacon").unwrap();
    let (x, z) = map_xz(&w, com(&w, &b));
    tp(&mut w, x, z);
    run(&mut w, 0.4);
    use_(&mut w, "beacon", "computer", None);
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "valley");
    // 第1章：サクラと話す（トワと名付けられる）・掘る・落石に通り道をあける・段差を越える
    assert!(npcs(&w).contains(&"sakura".to_string()));
    assert!(!movies(&w).contains(&"02_naming".to_string()));
    assert!(cast_talk(&mut w, "sakura").contains("トワ"));
    assert!(movies(&w).contains(&"02_naming".to_string())); // 名付けのムービーは、話しかけたとき
    let (p, up) = ground(&w, 0.0, 12.0, 0.0);
    let tr = terra(&w);
    for _ in 0..3 {
        w.dig(Some(&Hit { kind: "terrain".into(), planet: Some(tr), point: p, normal: up, ..Default::default() }), 0.8);
    }
    run(&mut w, 0.4);
    let rocks = con_id(&w, "rocks").unwrap();
    let rm: Vec<usize> = {
        let c = &w.constructs[&rocks];
        (0..c.n()).filter(|&i| {
            let m = c.pos[8 * i..8 * i + 8].iter().fold([0.0; 3], |a, p| v3::add(a, *p));
            map_xz(&w, v3::scl(m, 1.0 / 8.0)).0.abs() < 0.7
        }).collect()
    };
    for i in rm.into_iter().rev() {
        w.remove(Some(&vhit(&rocks, i, 0)));
    }
    run(&mut w, 0.6);
    assert!(goal(&w, "rocks"));
    tp(&mut w, 0.0, 42.0);
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "power");
    // 第2章：バルブ → 背中合わせの推進機2つに点火（発電）→ 古い端末（ミカガの声）
    let pc = con_id(&w, "power").unwrap();
    let thr: Vec<usize> = w.constructs[&pc].devs.iter().enumerate()
        .filter(|(_, d)| d.as_ref().map_or(false, |d| d.def == "thruster" || d.def == "jet")).map(|(i, _)| i).collect();
    w.interact(Some(&vhit(&pc, thr[0], 2)));
    run(&mut w, 0.3);
    let lit = |w: &World, i: usize| w.constructs[&pc].devs[i].as_ref().unwrap().state.get("lit").map_or(false, |v| v.as_bool().unwrap_or(false) || v.as_f64().map_or(false, |x| x != 0.0));
    assert!(!lit(&w, thr[0]), "バルブが閉じていると点火できない");
    use_(&mut w, "power", "valve", None);
    for &i in &thr {
        w.interact(Some(&vhit(&pc, i, 2)));
    }
    let p0 = com(&w, &pc);
    run(&mut w, 0.6);
    assert!(st(&w)["lights"].as_bool().unwrap_or(false), "明かりがつく");
    assert_eq!(ch(&w), "power", "端末に触れるまでは終わらない");
    story_talk(&mut w, "terminal");
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "openloop");
    run(&mut w, 2.0);
    assert!(v3::dist(com(&w, &pc), p0) < 0.05, "発電用の推進機で電源が動いた");
    // 第3章：見本（扉の開け閉め）を動かす → クレーンの手順を足して3回運ぶ → 風で荷物が落ちる
    use_(&mut w, "crane", "computer", None);
    run(&mut w, 9.0);
    assert!(goal(&w, "door"), "待つブロックで扉が2回開け閉めされる");
    save_prog(&mut w, "crane", &programs::crane_solution());
    assert!(until(&mut w, "openloop", 60.0, 1.0 / 60.0, None), "クレーンで3回運ぶ");
    assert!(w.constructs.values().any(|c| c.name.contains("荷物")), "荷物が落ちる");
    // 第4章：お手本を見る・課題（お手本と同じプログラムにして棒を立てる）
    assert_eq!(ch(&w), "control");
    let m = con_id(&w, "model").unwrap();
    let (x, z) = map_xz(&w, com(&w, &m));
    tp(&mut w, x, z);
    let (c, i) = dev(&w, "task", "computer", Some("課題")).unwrap();
    {
        let s = &mut w.constructs.get_mut(&c).unwrap().devs[i].as_mut().unwrap().state;
        s.insert("script".into(), json!("otehon.py"));
        s.insert("blocks".into(), json!("otehon.blocks.json"));
        s.insert("running".into(), json!(true));
    }
    assert!(until(&mut w, "control", 15.0, 1.0 / 60.0, None));
    // 第5章：操縦台に座る・ドローンで輪をくぐる → キンギのドローンのムービー
    sit(&mut w, "console");
    run(&mut w, 0.4);
    let d = con_id(&w, "drone").unwrap();
    let off = v3::sub(point(&w, "ring"), com(&w, &d));
    for p in w.constructs.get_mut(&d).unwrap().pos.iter_mut() {
        *p = v3::add(*p, off);
    }
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "factory");
    assert!(movies(&w).contains(&"03_watch".to_string()));
    w.player_mut().seated = None;
    // 第6章：採掘 → 精錬機に入れる → 配管を切られる → 直す → バルブを開けて燃料 → 部品
    for key in ["quarry_ore", "quarry_sulfur"] {
        let q = point(&w, key);
        let up = w.planets[tr].up(q);
        for _ in 0..3 {
            w.dig(Some(&Hit { kind: "terrain".into(), planet: Some(tr), point: q, normal: up, ..Default::default() }), 0.8);
        }
    }
    run(&mut w, 0.4);
    assert!(goal(&w, "ore") && goal(&w, "sulfur"));
    use_(&mut w, "factory", "refiner", None);
    run(&mut w, 10.0);
    assert!(story(&w).flagb("pipe_cut"), "キンギのドローンが配管を切る");
    assert!(con_id(&w, "kdrone").is_some());
    assert!(place_on(&mut w, "factory", sites::FACTORY_CUT, Item::Device("pipe".into())));
    use_(&mut w, "factory", "valve", None);
    assert!(until(&mut w, "factory", 60.0, 1.0 / 60.0, None));
    assert!(con_id(&w, "kdrone").is_none(), "章が終わるとドローンはいなくなる");
    // 第7章：遮断機・バイクに乗る（ドローンが追ってくる）・船まで行く
    assert_eq!(ch(&w), "bike");
    use_(&mut w, "gate", "actuator", None);
    run(&mut w, 4.0);
    assert!(goal(&w, "gate"));
    sit(&mut w, "bike");
    run(&mut w, 3.0);
    assert!(con_id(&w, "kdrone").is_some(), "バイクに乗ると黒いドローンが追ってくる");
    assert!(st(&w)["events"].as_array().map_or(false, |a| a.iter().any(|x| x == "chase")));
    tp(&mut w, 0.0, 141.0);
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "repair");
    // 第8章：穴をふさぐ・推進機（向きは自動で上向き）・燃料
    for h in sites::SHIP_HOLES {
        assert!(place_on(&mut w, "ship", h, Item::Material("steel".into())), "{h:?}");
    }
    for t in sites::SHIP_THRUSTERS {
        assert!(place_on(&mut w, "ship", t, Item::Device("thruster".into())), "{t:?}");
    }
    let sh = con_id(&w, "ship").unwrap();
    let dirs: Vec<usize> = sites::SHIP_THRUSTERS.iter().map(|t| dev_dir(&w, &sh, *t)).collect();
    assert_eq!(dirs, vec![2; sites::SHIP_THRUSTERS.len()]);
    fuel_up(&mut w);
    assert_eq!(ch(&w), "launch");
    assert_eq!(computer_state(&w, "ship", None)["script"], "moon.py");
}

#[test]
fn fueling_and_liftoff() {
    let t = Tmp::new("fuel");
    let mut w = t.load();
    jump(&mut w, "repair");
    run(&mut w, 0.5);
    repair_ship(&mut w);
    fuel_up(&mut w);
    assert_eq!(ch(&w), "launch");
    let n_ship = sites::ship_voxels(false, true).len();
    let sid = con_id(&w, "ship").unwrap();
    assert!(n_vox(&w, &sid) > n_ship, "給油車がついたまま");
    use_(&mut w, "ship", "computer", None);
    sit(&mut w, "ship");
    run_for(&mut w, 8.0, 1.0 / 30.0);
    let sid = con_id(&w, "ship").unwrap();
    let nb = sites::ship_voxels(false, false).len();
    // ブースターは燃料を使いきると切り離す：留め具は本体に残る
    let n = n_vox(&w, &sid);
    assert!([n_ship, nb, nb + 2].contains(&n), "発進で給油口を切り離す（{n}）");
    assert!(!story(&w).port_attached(&w));
    let c = &w.constructs[&sid];
    let up = w.planets[terra(&w)].up(c.center_of_mass());
    assert!(v3::dot(c.velocity(), up) > 3.0, "上がっていく");
    let carts: Vec<&str> = w.constructs.values().filter(|c| c.devs.iter().any(|d| d.as_ref().map_or(false, |d| d.def == "fuel_pump")))
        .map(|c| c.id.as_str()).collect();
    assert_eq!(carts.len(), 1);
    assert!(v3::norm(w.constructs[carts[0]].velocity()) < 2.0, "給油車は地上に残る");
}

#[test]
fn flight_to_the_moon_and_port() {
    let t = Tmp::new("moon");
    let mut w = t.load();
    jump(&mut w, "launch");
    run(&mut w, 0.5);
    use_(&mut w, "ship", "computer", None);
    run(&mut w, 1.0);
    let sid = con_id(&w, "ship").unwrap();
    assert!(v3::norm(w.constructs[&sid].velocity()) < 0.3, "座るまでは飛ばない");
    sit(&mut w, "ship");
    run_for(&mut w, 6.0, 1.0 / 30.0);
    let cs = computer_state(&w, "ship", None);
    assert!(cs.get("error").map_or(true, |e| e.is_null()), "{:?}", cs.get("error"));
    assert_eq!(cs["_arrows"].as_object().map_or(0, |o| o.len()), 3, "飛んでいる間は矢印（行きたい速度・推力の向き・重力）を見せる");
    assert!(movies(&w).contains(&"04_launch".to_string()), "発進のムービー");
    assert!(until(&mut w, "launch", 170.0, 1.0 / 30.0, None));
    assert_eq!(ch(&w), "port");
    let sid = con_id(&w, "ship").unwrap();
    assert_eq!(n_vox(&w, &sid), sites::ship_voxels(false, false).len() + 2, "ブースターは途中で切り離す（留め具は本体に残る）");
    let boosters = w.constructs.values()
        .filter(|c| c.devs.iter().any(|d| d.as_ref().map_or(false, |d| d.name.contains("のタンク") && d.name.contains("ブースター")))).count();
    assert_eq!(boosters, 2, "切り離したブースター（前・後）");
    let said: String = st(&w)["log"].as_array().unwrap().iter().filter_map(|x| x[2].as_str()).collect::<Vec<_>>().join(" ");
    let chap = &script().chapters[ix("launch")];
    for k in ["lift", "space", "rutero", "half", "near"] {
        assert!(said.contains(&chap.events[k].1), "{k}");
    }
    w.player_mut().seated = None;
    assert!(npcs(&w).contains(&"mikaga".to_string()));
    // 月の公転で置いていかれない（時間がたっても受付のそばにいる）
    run(&mut w, 5.0);
    let (desk, mk) = (story(&w).points["desk"], w.addon::<CastAddon>("cast").unwrap().npcs["mikaga"].pos);
    assert!(v3::dist(desk, mk) < 3.0, "ミカガは月といっしょに動く（{:.0} m 離れた）", v3::dist(desk, mk));
    cast_talk(&mut w, "mikaga");
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "port", "ミカガに会っただけでは終わらない（ポッドの記録を見る）");
    assert!(story_talk(&mut w, "record").contains("脱出ポッドの記録"));
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "fleet");
    let mv = movies(&w);
    assert!(mv.contains(&"05_declaration".to_string()) && mv.contains(&"06_interlude".to_string()));
    let pp = w.player().pos;
    assert_eq!(planet_id(&w, pp), "earth", "迎撃艦（アマツの宙域）へ");
    // 月の公転の速さを持ったまま放り出されない
    run(&mut w, 2.0);
    let far = v3::dist(w.player().pos, pp);
    assert!(far < 3.0, "迎撃艦の甲板に立ったまま（{far:.0} m 動いた）");
}

#[test]
fn space_chapters() {
    let t = Tmp::new("space");
    let mut w = t.load();
    jump(&mut w, "fleet");
    run(&mut w, 2.0);
    let ship = con_id(&w, "interceptor").unwrap();
    {
        let c = &w.constructs[&ship];
        let (r, _) = c.rigid_fit(None);
        let h = v3::dot(v3::sub(w.player().pos, cell_world(c, [6, 0, 8])), [r[0][1], r[1][1], r[2][1]]);
        assert!(0.2 < h && h < 1.0, "迎撃艦の甲板に立っている（{h:.2} m）");
    }
    cast_talk(&mut w, "kensu");
    run(&mut w, 6.0);
    assert!(w.addon_ref::<WeaponsAddon>("weapons").unwrap().missiles.len() > 0, "ケンスと話すとミサイルが来る");
    save_prog(&mut w, "intercept", &programs::intercept_starter());
    use_(&mut w, "interceptor", "computer", None);
    run(&mut w, 3.0);
    assert!(!goal(&w, "intercept_prog"), "見本のままでは迎撃にならない");
    save_prog(&mut w, "intercept", &programs::intercept_solution());
    assert!(until(&mut w, "fleet", 60.0, 1.0 / 60.0, None));
    assert!(movies(&w).contains(&"07_fleet".to_string()));
    // 第12章：迎撃艦の甲板でツバメに座っている → ロケットで発進 → アマツの甲板に降りる → 進む → かわす → 組みつく
    assert_eq!(ch(&w), "robot");
    let rb = con_id(&w, "robot").expect("ロボット");
    assert_eq!(w.constructs[&rb].name, "変形ロボット ツバメ");
    assert_eq!(w.player().seated.as_ref().map(|s| s.0.clone()), Some(rb.clone()), "発進の時点でツバメに座っている");
    let nv = n_vox(&w, &rb);
    let form = |w: &World| story(w).computer_var(w, "robot", "変形").and_then(|v| v.as_f64()).unwrap_or(-1.0);
    run(&mut w, 2.0);
    w.input_keys = keys(&["q"]);
    run(&mut w, 0.2);
    w.input_keys.clear();
    run(&mut w, 3.5); // 変形が済むまで
    assert_eq!(form(&w), 1.0, "Q でロケットに");
    w.input_keys = keys(&["space"]);
    assert!(until_goal(&mut w, "takeoff", 8.0), "迎撃艦から発進した");
    w.input_keys.clear();
    // アマツまでの飛行は省いて、甲板の上空へ運ぶ（人型に戻して下りる）
    w.input_keys = keys(&["q"]);
    run(&mut w, 0.2);
    w.input_keys.clear();
    run(&mut w, 3.5);
    let target = story(&w).deck.as_ref().expect("甲板").point(space::ROBOT_START.0, space::ROBOT_START.1, 5.0);
    let off = v3::sub(target, com(&w, &rb));
    {
        let c = w.constructs.get_mut(&rb).unwrap();
        for p in c.pos.iter_mut() {
            *p = v3::add(*p, off);
        }
        for v in c.vel.iter_mut() {
            *v = [0.0; 3];
        }
    }
    assert_eq!(form(&w), 0.0);
    w.input_keys = keys(&["left shift"]);
    assert!(until_goal(&mut w, "arrive", 15.0), "アマツの甲板に降りた");
    w.input_keys.clear();
    let pick = |w: &mut World| -> HashSet<String> {
        if !goal(w, "robot_walk") {
            return keys(&["w"]);
        }
        if !goal(w, "dodge") {
            return if (w.time as i64) / 2 % 2 == 1 { keys(&["a"]) } else { keys(&["d"]) };
        }
        if goal(w, "clash") && !story(w).flagb("choice") {
            w.call_addon("story", "choose", &[json!("talk")]); // ネムリの前で選ぶ
        }
        HashSet::new()
    };
    let ok = until(&mut w, "robot", 90.0, 1.0 / 60.0, Some(&pick));
    assert!(ok, "ロボットの章が終わる {} {}", st(&w)["goals"], st(&w)["cnt"]);
    assert!(story(&w).slow_ticks > 0, "ミサイルが近いとスローモーション");
    let rb = con_id(&w, "robot").unwrap();
    assert_eq!(n_vox(&w, &rb), nv, "ロボットは壊れない");
    let mv = movies(&w);
    assert!(mv.contains(&"08_duel".to_string()) && mv.contains(&"09_dialogue".to_string()));
    assert_eq!(story(&w).flag("choice"), &json!("talk"));
    w.input_keys.clear();
    // 終章：推進モジュール4基 → 点火してバルブをそろえる → 航法に目標の地点 → 上昇
    assert_eq!(ch(&w), "reaccel");
    w.player_mut().seated = None;
    for cell in space::UNIT_SLOTS {
        assert!(place_on(&mut w, "unit", cell, Item::Device("rocket_module".into())), "{cell:?}");
    }
    let u = con_id(&w, "unit").unwrap();
    let dirs: Vec<usize> = space::UNIT_SLOTS.iter().map(|c| dev_dir(&w, &u, *c)).collect();
    assert_eq!(dirs, vec![2; 4]);
    for c in space::UNIT_SLOTS {
        let k = w.constructs[&u].index[&c];
        w.interact(Some(&vhit(&u, k, 2)));
    }
    // バルブをそろえるのに時間がかかっても、燃料が切れて火が消えることはない
    run(&mut w, 60.0);
    let lit = w.constructs[&u].devs.iter().flatten().filter(|d| d.def == "rocket_module" && d.state.get("lit") == Some(&json!(true))).count();
    assert_eq!(lit, 4, "1 分たっても 4 基とも燃えている");
    assert!(!goal(&w, "thrust"), "最初のバルブはばらばら");
    for d in w.constructs.get_mut(&u).unwrap().devs.iter_mut().flatten() {
        if d.def == "valve" {
            d.state.insert("open".into(), json!(0.8));
        }
    }
    run(&mut w, 0.6);
    assert!(goal(&w, "thrust"));
    let mut prog = programs::reaccel_starter();
    let tp_ = story(&w).target_point().expect("目標の地点");
    prog["scripts"][0]["body"][0]["value"] = programs::vto(tp_);
    save_prog(&mut w, "reaccel", &prog);
    use_(&mut w, "unit", "computer", Some("再加速の航法"));
    assert!(until(&mut w, "reaccel", 20.0, 1.0 / 60.0, None));
    assert_eq!(ch(&w), "depart");
    let mv = movies(&w);
    assert!(mv.contains(&"10_reaccel".to_string()) && mv.contains(&"11_epilogue".to_string()));
    let pp = w.player().pos;
    assert_eq!(planet_id(&w, pp), "earth", "エピローグはガイアの発射台へ");
    assert!(npcs(&w).len() >= 8, "みんなが発射台の広場にいる");
    assert!(con_id(&w, "rocket").is_some());
    for name in movies(&w) {
        w.call_addon("story", "movie_done", &[json!(name)]);
    }
    assert!(movies(&w).is_empty());
}

/// 第12章：迎撃艦からアマツの甲板まで、キーだけで飛んで降りられる（目的地の方を向いた W/S/A/D・Space・Q・Shift）
#[test]
fn swallow_flies_to_the_deck_by_keys() {
    let t = Tmp::new("swallow");
    let mut w = t.load();
    run(&mut w, 0.2);
    jump(&mut w, "robot");
    run(&mut w, 2.0);
    let rb = con_id(&w, "robot").expect("ロボット");
    let tap_q = |w: &mut World| {
        w.input_keys = keys(&["q"]);
        run(w, 0.2);
        w.input_keys.clear();
        run(w, 3.5);
    };
    tap_q(&mut w);
    w.input_keys = keys(&["space"]);
    run(&mut w, 3.0);
    let mut t = 0.0;
    let mut near = false;
    while t < 90.0 && !near {
        let g = story(&w).deck.as_ref().expect("甲板").point(space::ROBOT_START.0, space::ROBOT_START.1, 14.0);
        let c = &w.constructs[&rb];
        let (r, _) = c.rigid_fit(None);
        let (d, v) = (v3::sub(g, c.center_of_mass()), c.velocity());
        // 機体は傾いて飛ぶ：右・上・前は、惑星の上の向きと機体の前から（水平に）作る
        let up = w.planets[w.nearest_planet(c.center_of_mass()).expect("近くの惑星")].up(c.center_of_mass());
        let z = [r[0][2], r[1][2], r[2][2]];
        let fwd = v3::unit(v3::madd(z, up, -v3::dot(z, up)));
        let ax = |k: usize| [v3::cross(up, fwd), up, fwd][k];
        if (t * 60.0) as usize % 180 == 0 {
            println!("{t:.0} 秒：右 {:.0}・上 {:.0}・前 {:.0} m、速さ {:.1} m/s、回転 {:.0} 度/秒", v3::dot(d, ax(0)), v3::dot(d, ax(1)), v3::dot(d, ax(2)),
                     v3::norm(v), v3::norm(c.angular_velocity()).to_degrees());
        }
        let far = v3::dot(d, ax(0)).hypot(v3::dot(d, ax(2))) > 25.0; // 真上に着くまでは、下りない（途中の艦や建物をよける）
        // 残りの距離に合った速さより遅ければ押す・速ければ離す（離すと自動で止まる）
        let k = |i: usize, plus: &'static str, minus: &'static str| {
            let (x, u) = (v3::dot(d, ax(i)), v3::dot(v, ax(i)));
            if x.abs() < 4.0 || (i == 1 && far && x < 0.0) || u * x.signum() > (x.abs() * 0.1).min(12.0) { None } else { Some(if x > 0.0 { plus } else { minus }) }
        };
        w.input_keys = [k(0, "d", "a"), k(1, "space", "left shift"), k(2, "w", "s")].into_iter().flatten().map(String::from).collect();
        run_for(&mut w, 1.0 / 60.0, 1.0 / 60.0);
        t += 1.0 / 60.0;
        near = v3::norm(d) < 12.0;
    }
    assert!(near, "甲板の上空に着く");
    println!("{t:.0} 秒で着いた");
    // キーを離すと、止まってまっすぐ立つ
    let tilt = |w: &World| {
        let c = &w.constructs[&rb];
        let (r, _) = c.rigid_fit(None);
        v3::dot([r[0][1], r[1][1], r[2][1]], story(w).deck.as_ref().unwrap().col(1)).clamp(-1.0, 1.0).acos().to_degrees()
    };
    w.input_keys.clear();
    let (mut calm, mut worst) = (0.0, 0.0f64);
    while calm < 25.0 && (v3::norm(w.constructs[&rb].velocity()) > 1.0 || tilt(&w) > 15.0) {
        run(&mut w, 0.25);
        calm += 0.25;
        worst = worst.max(tilt(&w));
    }
    println!("離してから {calm:.1} 秒で止まった（傾きは最大 {worst:.0} 度）");
    assert!(calm < 25.0, "キーを離すと止まって立つ（速さ {:.1} m/s・傾き {:.0} 度）", v3::norm(w.constructs[&rb].velocity()), tilt(&w));
    tap_q(&mut w);
    w.input_keys = keys(&["left shift"]);
    assert!(until_goal(&mut w, "arrive", 20.0), "甲板に降りる");
    // 甲板に倒れても、少しすると立っている
    w.input_keys.clear();
    {
        let d = story(&w).deck.clone().unwrap();
        let c = w.constructs.get_mut(&rb).unwrap();
        let ((r, _), x) = (c.rigid_fit(None), c.center_of_mass());
        let lie = v3::mm(&v3::rot_axis(d.col(2), std::f64::consts::FRAC_PI_2), &r);
        c.hold_in_frame(r, x, [0.0; 3], [0.0; 3]);
        c.move_with_frame(lie, x, [0.0; 3], [0.0; 3]);
        c.release_frame();
    }
    assert!(tilt(&w) > 80.0, "倒した");
    for _ in 0..12 {
        run(&mut w, 1.0);
        let c = &w.constructs[&rb];
        let q = v3::sub(c.center_of_mass(), story(&w).deck.as_ref().unwrap().top);
        println!("傾き {:.0} 度・速さ {:.1}・高さ {:.1}", tilt(&w), v3::norm(c.velocity()), v3::dot(q, story(&w).deck.as_ref().unwrap().col(1)));
    }
    assert!(tilt(&w) < 30.0, "起きている（傾き {:.0} 度）", tilt(&w));
}

#[test]
fn epilogue_launch_and_credits() {
    let t = Tmp::new("epi");
    let mut w = t.load();
    jump(&mut w, "depart");
    run(&mut w, 0.5);
    let rocket = con_id(&w, "rocket").expect("ロケット");
    assert!(story(&w).anchored_set(&w).contains(&rocket));
    assert!(story_talk(&mut w, "rocket").contains("まだ"), "話して写真を撮るまでは乗れない");
    for key in ["sakura", "mikaga", "kingi"] {
        assert!(npcs(&w).contains(&key.to_string()), "{key}");
        cast_talk(&mut w, key);
    }
    w.call_addon("story", "posing", &[json!(true)]);
    let emote = w.addon_ref::<CastAddon>("cast").unwrap().npcs["sakura"].emote.clone().unwrap_or_default();
    assert!(["wave", "cheer"].contains(&emote.as_str()), "カメラを向けると手をふる（{emote}）");
    w.call_addon("story", "photo_taken", &[]);
    w.call_addon("story", "posing", &[json!(false)]);
    run(&mut w, 0.4);
    assert!(goal(&w, "talk3") && goal(&w, "photo"));
    story_talk(&mut w, "rocket");
    run(&mut w, 0.4);
    assert!(goal(&w, "embark"));
    let pad = com(&w, &rocket);
    let n0 = w.constructs.len();
    run_for(&mut w, 10.0, 1.0 / 30.0);
    assert!(st(&w)["flight"]["alt"].as_f64().unwrap_or(0.0) > 30.0, "上がっていく");
    assert_eq!(w.player().seated.as_ref().map(|s| s.0.clone()), Some(rocket.clone()), "乗ったまま");
    run_for(&mut w, 9.0, 1.0 / 30.0);
    assert!(st(&w)["flight"]["sep"].as_bool().unwrap_or(false));
    assert_eq!(w.constructs.len(), n0 + 2, "ブースター2本が分かれる");
    assert_eq!(w.constructs.values().filter(|c| c.name == "ブースター").count(), 2);
    assert!(until(&mut w, "depart", 40.0, 1.0 / 30.0, None));
    let s = st(&w);
    assert!(s["done"].as_bool().unwrap_or(false) && s["credits"].as_bool().unwrap_or(false), "軌道に乗るとエンドロール");
    let tc = w.planets[terra(&w)].center;
    let p = com(&w, &rocket);
    let r = v3::dist(p, tc);
    assert!(r - w.planets[terra(&w)].radius > 100.0);
    let v: Vec<f64> = s["flight"]["vel"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let g = v3::norm(w.gravity(p));
    let sp = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    assert!((sp - (g * r).sqrt()).abs() < 3.0, "円い軌道の速さ {sp:.2} {:.2}", (g * r).sqrt());
    run_for(&mut w, 3.0, 1.0 / 30.0);
    assert!(st(&w)["flight"]["orbit"].as_bool().unwrap_or(false), "エンドロールの間も回り続ける");
    let p = com(&w, &rocket);
    assert!(v3::dist(p, tc) - w.planets[terra(&w)].radius > 100.0, "エンドロールの間も回り続ける");
    w.call_addon("story", "credits_done", &[]);
    assert!(!st(&w)["credits"].as_bool().unwrap_or(false));
    assert!(w.player().seated.is_none());
    assert!(v3::dist(w.player().pos, pad) < 40.0, "発射台の広場に戻る");
    let rk = con_id(&w, "rocket").unwrap();
    assert!(v3::dist(com(&w, &rk), pad) < 1.0, "ロケットは発射台に戻る");
}

#[test]
fn vehicles_fly_with_block_programs() {
    let t = Tmp::new("veh");
    let mut w = t.load();
    for role in ["bike", "drone", "console"] {
        let cs = computer_state(&w, role, None);
        let b = cs["blocks"].as_str().unwrap_or("").to_string();
        assert!(b.ends_with(".blocks.json"), "{role}");
        assert!(w.dir.join("scripts").join(&b).exists());
    }
    let alt = |w: &World, cid: &str| {
        let p = com(w, cid);
        let (x, z) = map_xz(w, p);
        let (g, up) = ground(w, x, z, 0.0);
        v3::dot(v3::sub(p, g), up)
    };
    let go = |w: &mut World, sec: f64, k: &[&str]| {
        w.input_keys = keys(k);
        run(w, sec);
    };
    jump(&mut w, "drone");
    sit(&mut w, "console");
    let d = con_id(&w, "drone").unwrap();
    let z0 = map_xz(&w, com(&w, &d)).1;
    go(&mut w, 1.0, &[]);
    go(&mut w, 4.0, &["space"]);
    assert!(alt(&w, &d) > 7.0, "Space で上がる（{:.2}）", alt(&w, &d));
    go(&mut w, 3.0, &["w"]);
    assert!(map_xz(&w, com(&w, &d)).1 > z0 + 4.0, "W で前（+Z）へ進む");
    go(&mut w, 1.0, &["x"]);
    go(&mut w, 18.0, &[]);
    assert!(alt(&w, &d) < 1.0, "X で着陸する（{:.2}）", alt(&w, &d));
    w.player_mut().seated = None;
    jump(&mut w, "bike");
    use_(&mut w, "gate", "actuator", None); // 遮断機を上げてから
    go(&mut w, 3.0, &[]);
    let b = con_id(&w, "bike").unwrap();
    sit(&mut w, "bike");
    let z0 = map_xz(&w, com(&w, &b)).1;
    go(&mut w, 2.0, &[]);
    assert!(alt(&w, &b) > 1.5, "座ると浮く（{:.2}）", alt(&w, &b));
    go(&mut w, 3.0, &["w"]);
    assert!(map_xz(&w, com(&w, &b)).1 > z0 + 8.0, "W で前へ進む");
    w.player_mut().seated = None;
    go(&mut w, 9.0, &[]);
    assert!(alt(&w, &b) < 1.0, "降りると止まって、ゆっくり着地する（{:.2}）", alt(&w, &b));
    assert_eq!(n_vox(&w, &b), sites::bike_voxels().len());
    for cid in [&b, &d] {
        let c = &w.constructs[cid.as_str()];
        let i = c.devs.iter().position(|d| d.as_ref().map_or(false, |d| d.def == "computer")).unwrap();
        assert!(c.devs[i].as_ref().unwrap().state.get("error").map_or(true, |e| e.is_null()));
    }
}

/// 傾いて着いたロケットの席から降りても、壁に挟まらずに歩き出せる（X-116）
#[test]
fn leaving_a_tilted_ship_never_traps() {
    let t = Tmp::new("exit");
    let mut w = t.load();
    w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]);
    w.call_addon("story", "jump", &[json!(ix("port"))]);
    run(&mut w, 1.0);
    let id = story(&w).con(&w, "ship").expect("ルミナス号").id.clone();
    for (k, deg) in [0.0f64, 12.0, 24.0, 40.0].iter().enumerate() {
        let up = w.player().up;
        let c = w.constructs.get_mut(&id).unwrap();
        let ((r, _), x) = (c.rigid_fit(None), c.center_of_mass());
        let ax = v3::unit(v3::cross(up, [0.3, 0.9, 0.2]));
        let lean = v3::mm(&v3::rot_axis(ax, deg.to_radians()), &r);
        c.hold_in_frame(r, x, [0.0; 3], [0.0; 3]);
        c.move_with_frame(lean, v3::madd(x, up, 0.3 * k as f64), [0.0; 3], [0.0; 3]);
        c.release_frame();
        let seat = c.devs.iter().position(|d| d.as_ref().map_or(false, |d| d.def.contains("seat"))).expect("席");
        let cell = c.cells[seat];
        w.player_mut().seated = Some((id.clone(), cell));
        w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]);
        w.interact(None);
        assert!(w.player().seated.is_none(), "降りた");
        run(&mut w, 1.0);
        // 8 方向のどれかへ歩き出せる
        let at = |w: &World| v3::sub(w.player().pos, w.planets[w.nearest_planet(w.player().pos).unwrap()].center); // 月から見た場所
        let mut moved = 0.0f64;
        for a in 0..8 {
            let up = w.player().up;
            let e = v3::unit(v3::cross(up, [0.3, 0.2, 0.9]));
            let n = v3::cross(up, e);
            let a = a as f64 * std::f64::consts::PI / 4.0;
            let mv = v3::add(v3::scl(e, a.cos()), v3::scl(n, a.sin()));
            let p0 = at(&w);
            for _ in 0..60 {
                w.step(1.0 / 60.0, mv, false, [0.0; 3]);
            }
            moved = moved.max(v3::dist(at(&w), p0));
        }
        println!("傾き {deg:.0} 度：{moved:.1} m 歩けた");
        assert!((2.0..12.0).contains(&moved), "傾き {deg:.0} 度で出られない（{moved:.2} m）");
    }
}
