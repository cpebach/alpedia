//! ストーリー vol.2（mods/story2「二号」）のテスト。章のまとまりごとに分けて、序章から終章までを実際の操作で進める。
//! 道具は tests/story_play.rs（vol.1）と同じ考え方：E で使う・左クリックで外す・右クリックで置く・座ってキーを押す。

use std::collections::HashSet;
use std::path::PathBuf;

use alpedia::core::construct::DIRS;
use alpedia::core::hooks::{Hit, Item};
use alpedia::core::newworld;
use alpedia::core::world::World;
use alpedia::mods::soredemo_cast::CastAddon;
use alpedia::mods::story::addon::{chapter_saves, restore_chapter};
use alpedia::mods::story::programs;
use alpedia::mods::story2::addon::Story2Addon;
use alpedia::mods::story2::script::{ix, script};
use alpedia::mods::story2::stage;
use alpedia::script::blocks;
use alpedia::util::v3::{self, V3};
use alpedia::util::{paths, Val};
use serde_json::json;

struct Tmp {
    name: String,
    dir: PathBuf,
}
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let name = format!("t_s2_{tag}_{}", std::process::id());
        let dir = paths::world_dir(&name);
        let _ = std::fs::remove_dir_all(&dir);
        newworld::create_world(&name, &["story2".to_string()], None, "earth").expect("vol.2 のワールドを作れる");
        Tmp { name, dir }
    }
    fn load(&self) -> World {
        World::load(&self.name, alpedia::util::config::defaults()).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        alpedia::util::bg::wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run(w: &mut World, sec: f64) {
    for _ in 0..(sec * 60.0).round() as usize {
        w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]);
    }
}
fn story(w: &World) -> std::cell::Ref<'_, Story2Addon> {
    w.addon_ref::<Story2Addon>("story2").expect("vol.2 の MOD")
}
fn ch(w: &World) -> String {
    story(w).cid().to_string()
}
fn goal(w: &World, g: &str) -> bool {
    story(w).goal(g)
}
fn jump(w: &mut World, cid: &str) {
    w.call_addon("story2", "jump", &[json!(ix(cid))]).expect("jump");
    run(w, 0.5);
}
fn movies(w: &World) -> Vec<String> {
    story(w).st["movies"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn said(w: &World) -> String {
    story(w).st["log"].as_array().unwrap().iter().filter_map(|x| x[2].as_str()).collect::<Vec<_>>().join("\n")
}
fn cid(w: &World, role: &str) -> String {
    story(w).con(w, role).unwrap_or_else(|| panic!("{role} が無い")).id.clone()
}
fn vhit(c: &str, i: usize, face: usize) -> Hit {
    Hit { kind: "voxel".into(), construct: Some(c.to_string()), index: i, face, ..Default::default() }
}
/// 役の艦のマスを左クリックで外す
fn remove(w: &mut World, role: &str, cell: [i64; 3]) {
    let id = cid(w, role);
    let i = w.constructs[&id].index[&cell];
    assert!(w.remove(Some(&vhit(&id, i, 2))));
}
fn use_all(w: &mut World, role: &str, def: &str) {
    let id = cid(w, role);
    let n: Vec<usize> = (0..w.constructs[&id].n()).filter(|&i| w.constructs[&id].devs[i].as_ref().map_or(false, |d| d.def == def)).collect();
    assert!(!n.is_empty(), "{role} に {def} が無い");
    for i in n {
        w.interact(Some(&vhit(&id, i, 2)));
    }
}
fn place_on(w: &mut World, role: &str, cell: [i64; 3], item: Item) -> bool {
    let id = cid(w, role);
    for (f, d) in DIRS.iter().enumerate() {
        if let Some(&k) = w.constructs[&id].index.get(&[cell[0] - d[0], cell[1] - d[1], cell[2] - d[2]]) {
            return w.place(Some(&vhit(&id, k, f)), &item, 0, [0.0, 0.0, 1.0]);
        }
    }
    false
}
fn npc(w: &mut World, key: &str) -> String {
    let m = w.call_addon("cast", "talk", &[json!(key)]).and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    run(w, 0.4);
    m
}
fn tag(w: &mut World, t: &str) -> String {
    let m = w.call_addon("story2", "talk", &[json!(t)]).and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    run(w, 0.4);
    m
}
fn choose(w: &mut World, k: &str) {
    w.call_addon("story2", "choose", &[json!(k)]);
    run(w, 0.4);
}
fn npc_pos(w: &World, k: &str) -> V3 {
    w.addon_ref::<CastAddon>("cast").unwrap().npcs.get(k).unwrap_or_else(|| panic!("{k} がいない")).pos
}
fn until(w: &mut World, sec: f64, f: impl Fn(&World) -> bool) -> bool {
    for _ in 0..(sec * 4.0) as usize {
        if f(w) {
            return true;
        }
        run(w, 0.25);
    }
    f(w)
}

/// 台本・判定・目印・ムービー・曲の名前に抜けが無い
#[test]
fn script_is_consistent() {
    let s = script();
    assert_eq!(s.chapters.len(), 11);
    for (k, c) in s.chapters.iter().enumerate() {
        assert!(c.hints.keys().all(|h| c.goals.iter().any(|g| &g.id == h)), "{}：ヒントの目標", c.id);
        assert!(c.movie_in.iter().chain(&c.movie_out).all(|m| s.movies.contains_key(m)), "{}：ムービー", c.id);
        assert!(s.bgm_chapters.contains_key(&c.id), "{}：曲", c.id);
        assert!(k == 0 || c.title.contains('　'));
        for st in stage::stands(&c.id) {
            assert!(s.talk[&c.id].contains_key(st.0), "{}：{} のセリフ", c.id, st.0);
        }
    }
    let used: HashSet<&String> = s.chapters.iter().flat_map(|c| c.movie_in.iter().chain(&c.movie_out)).collect();
    assert_eq!(used.len(), s.movies.len(), "どのムービーも流れる");
    assert!(s.movies.keys().all(|m| s.bgm_movies.contains_key(m)));
    assert!(s.choices.values().all(|c| c.ok.is_empty() || c.options.iter().any(|o| o.0 == c.ok)));
    for m in s.movies.keys() {
        assert!(alpedia::mods::story::movie::movie_path("story2", m).exists(), "ムービー {m}.mp4");
    }
    // 赤は「外してよい物」だけ
    use alpedia::core::paint::mats::ALU_RED;
    for (v, n) in [(stage::scrap(), 6), (stage::wreck(), 4), (stage::rebel(), 8)] {
        assert_eq!(v.iter().filter(|x| x.1 == ALU_RED).count(), n);
    }
}

#[test]
fn jump_save_and_restore() {
    let t = Tmp::new("jump");
    let mut w = t.load();
    assert_eq!(w.player().defn["id"], "nemuri");
    assert_eq!(movies(&w), vec!["01_number"]);
    for c in script().chapter_ids.iter() {
        jump(&mut w, c);
        assert_eq!(&ch(&w), c);
        let p = w.player().pos;
        run(&mut w, 1.5);
        assert!(v3::dist(w.player().pos, p) < 400.0 * 2.0);
        let pi = w.nearest_planet(w.player().pos).unwrap();
        assert_eq!(w.planets[pi].id, if c == "star" { "earth" } else { "luna" }, "{c}");
        // 最初の目標に目印がある（遠すぎない）
        let g = &script().chapter_ids.iter().position(|x| x == c).map(|k| &script().chapters[k].goals[0]).unwrap();
        let m = story(&w).where_(&w, g.mark.as_deref().unwrap()).unwrap_or_else(|| panic!("{c} の目印 {:?}", g.mark));
        let d = v3::dist(m, w.player().pos);
        assert!(d < 60.0, "{c}：目印まで {d:.0} m");
    }
    // あとの章から前の章へ戻ると、留め具も元どおり
    jump(&mut w, "scrap");
    assert_eq!(story(&w).progress(&w, "rivets"), "0/6");
    let n = w.constructs.len();
    w.save();
    drop(w);
    assert!(chapter_saves(&t.dir).contains_key(&ix("water")));
    let w = t.load();
    assert_eq!(ch(&w), "scrap");
    assert_eq!(w.constructs.len(), n, "作り直さない");
    drop(w);
    restore_chapter(&t.dir, ix("water")).unwrap();
    assert_eq!(ch(&t.load()), "water");
}

#[test]
fn part1_number_to_rescue() {
    let t = Tmp::new("p1");
    let mut w = t.load();
    run(&mut w, 0.5);
    assert!(npc(&mut w, "omiku").contains("オミク「"));
    assert!(goal(&w, "omiku"));
    use_all(&mut w, "radio", "computer");
    run(&mut w, 0.5);
    assert_eq!(ch(&w), "scrap");
    // 第1章：赤くない所を外すと元に戻る。6 つ外すと艦が分かれる
    npc(&mut w, "kingi");
    remove(&mut w, "scrap", stage::SCRAP_CLAMPS[0]);
    let n = w.constructs[&cid(&w, "scrap")].n();
    remove(&mut w, "scrap", [0, 4, 14]);
    run(&mut w, 0.5);
    assert_eq!(w.constructs[&cid(&w, "scrap")].n(), n, "元どおり");
    assert!(said(&w).contains("解体と破壊は別もん"));
    let nc = w.constructs.len();
    for c in &stage::SCRAP_CLAMPS[1..] {
        remove(&mut w, "scrap", *c);
    }
    assert!(w.constructs.len() > nc, "切り離した");
    run(&mut w, 0.5);
    assert_eq!(ch(&w), "water");
    assert!(movies(&w).contains(&"02_breaker".to_string()));
    // 第2章
    npc(&mut w, "nekosa");
    assert!(tag(&mut w, "melter").contains("電気"));
    use_all(&mut w, "power", "valve");
    use_all(&mut w, "power", "fusion_thruster");
    assert!(until(&mut w, 5.0, |w| goal(w, "engine")), "発電機に火がつく");
    assert!(tag(&mut w, "melter").contains("氷が足りない"));
    let m = story(&w).map.clone().unwrap();
    for k in 0..3 {
        let (p, up) = m.ground(stage::ICE.0 + k as f64 * 2.0, stage::ICE.1, 0.0);
        let pi = m.planet;
        let hit = Hit { kind: "terrain".into(), planet: Some(pi), point: p, normal: up, ..Default::default() };
        w.dig(Some(&hit), 1.0);
    }
    run(&mut w, 0.4);
    assert!(goal(&w, "ice"), "氷 {}", story(&w).progress(&w, "ice"));
    tag(&mut w, "melter");
    run(&mut w, 0.4);
    assert_eq!(ch(&w), "rescue");
    // 第3章：運搬車で走れる（発電機と同じ、空気の要らない推進機）
    let bike = cid(&w, "bike");
    let i = w.constructs[&bike].devs.iter().position(|d| d.as_ref().map_or(false, |d| d.def == "seat")).unwrap();
    let cell = w.constructs[&bike].cells[i];
    w.player_mut().seated = Some((bike.clone(), cell));
    run(&mut w, 2.0);
    assert!(goal(&w, "ride"));
    // 月は公転で動くので、墜落地点の今の位置から測る
    let far = |w: &World| v3::dist(w.constructs[&bike].center_of_mass(), w.constructs[&cid(w, "wreck")].center_of_mass());
    let d0 = far(&w);
    w.input_keys = ["w".to_string()].into_iter().collect();
    run(&mut w, 12.0);
    w.input_keys.clear();
    let d1 = far(&w);
    assert!(d1 < d0 - 45.0, "W で墜落地点に近づく（{d0:.0} → {d1:.0} m）");
    run(&mut w, 10.0);
    let d2 = far(&w);
    run(&mut w, 1.0);
    assert!((far(&w) - d2).abs() < 3.0, "離すと止まる");
    w.player_mut().seated = None;
    let (p, up) = m.ground(stage::WRECK.0 - 8.0, stage::WRECK.1, 1.0);
    w.player_mut().pos = p;
    w.player_mut().up = up;
    run(&mut w, 0.4);
    assert!(goal(&w, "reach"));
    assert!(npc(&mut w, "sirotsu").is_empty(), "がれきをどけるまで話せない");
    for c in stage::HATCH {
        remove(&mut w, "wreck", c);
    }
    run(&mut w, 0.4);
    assert!(goal(&w, "hatch"));
    assert!(npc(&mut w, "sirotsu").contains("少尉"));
    assert_eq!(ch(&w), "council");
    assert!(movies(&w).contains(&"03_forty".to_string()));
}

#[test]
fn part2_council_to_revolt() {
    let t = Tmp::new("p2");
    let mut w = t.load();
    jump(&mut w, "council");
    for (city, bad, ok) in [("rain", "water", "name"), ("storm", "disarm", "crew"), ("sunny", "gold", "book")] {
        tag(&mut w, city);
        choose(&mut w, bad);
        assert!(!goal(&w, city), "外れの答えでは進まない");
        tag(&mut w, city);
        assert!(until(&mut w, 30.0, |w| story(w).choice_ready().is_some()), "もう一度選べる");
        choose(&mut w, ok);
    }
    assert_eq!(ch(&w), "fleet");
    for h in stage::FLAG_HOLES {
        assert!(place_on(&mut w, "flagship", h, Item::Material(alpedia::core::paint::mats::ALU_BLACK.into())), "{h:?}");
    }
    for h in stage::FLAG_MODULES {
        assert!(place_on(&mut w, "flagship", h, Item::Device("rocket_module".into())), "{h:?}");
    }
    run(&mut w, 0.4);
    assert!(goal(&w, "hull") && goal(&w, "modules"), "{} {}", story(&w).progress(&w, "hull"), story(&w).progress(&w, "modules"));
    use_all(&mut w, "flagship", "computer");
    run(&mut w, 1.0);
    assert_eq!(ch(&w), "revolt");
    assert!(movies(&w).contains(&"04_fleet".to_string()));
    npc(&mut w, "sirotsu");
    let sd = w.dir.join("scripts");
    let p = programs::intercept_solution();
    blocks::save(&sd.join("intercept.blocks.json"), &p).unwrap();
    std::fs::write(sd.join("intercept.py"), blocks::to_python(&p, "intercept.blocks.json").unwrap()).unwrap();
    w.runner.invalidate("intercept.py");
    use_all(&mut w, "battery", "computer");
    assert!(until(&mut w, 75.0, |w| ch(w) != "revolt"), "撃ち落とした数 {} {}", story(&w).progress(&w, "shots"), story(&w).st["goals"]);
    assert!(movies(&w).contains(&"05_revolt".to_string()));
}

#[test]
fn part3_breaker_to_star() {
    let t = Tmp::new("p3");
    let mut w = t.load();
    jump(&mut w, "breaker");
    npc(&mut w, "kingi");
    tag(&mut w, "captain");
    assert!(!goal(&w, "captain"), "切り離す前は話にならない");
    for c in stage::REBEL_CLAMPS {
        remove(&mut w, "rebel", c);
    }
    run(&mut w, 0.5);
    assert!(goal(&w, "clamps"));
    tag(&mut w, "captain");
    assert_eq!(ch(&w), "parting");
    // 第8章：記録を読むまで、オミクは答えない
    npc(&mut w, "omiku");
    assert!(!goal(&w, "omiku"));
    for k in 1..4 {
        tag(&mut w, &format!("record{k}"));
    }
    npc(&mut w, "omiku");
    assert!(goal(&w, "omiku"));
    assert!(story(&w).choice_ready().is_none(), "話が終わってから選ぶ");
    choose(&mut w, "talk");
    assert_eq!(ch(&w), "founding");
    assert!(movies(&w).contains(&"06_parting".to_string()));
    assert!(tag(&mut w, "podium").contains("まだ早い"));
    for k in ["kingi", "nekosa", "sirotsu"] {
        npc(&mut w, k);
    }
    tag(&mut w, "podium");
    choose(&mut w, "truth");
    assert_eq!(ch(&w), "star");
    // 終章：ガイアの高軌道の甲板に、みんなと立っている
    run(&mut w, 10.0);
    let b = story(&w).bridge.clone().unwrap();
    assert!(v3::dist(w.player().pos, b.point(0.0, -3.0, 0.0)) < 1.5, "甲板の上で滑らない");
    for (what, p) in [("ネムリ", w.player().pos), ("キンギ", npc_pos(&w, "kingi"))] {
        let h = v3::dot(v3::sub(p, b.top), b.col(1));
        assert!((0.1..1.3).contains(&h), "{what}は甲板の上（{h:.2} m）");
    }
    tag(&mut w, "order");
    assert!(!goal(&w, "order"));
    tag(&mut w, "scope");
    for k in ["kingi", "nekosa", "sirotsu"] {
        npc(&mut w, k);
    }
    tag(&mut w, "order");
    assert_eq!(ch(&w), "end");
    let st: Val = story(&w).st.clone();
    assert!(st["credits"] == json!(true) && movies(&w).contains(&"08_amatsu".to_string()));
    w.call_addon("story2", "credits_done", &[]);
    run(&mut w, 0.5);
    assert!(npc(&mut w, "kingi").contains("キンギ「"), "クリアのあとも話せる");
}
