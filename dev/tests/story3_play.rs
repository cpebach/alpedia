//! ストーリー vol.3（mods/story3「夜会」）のテスト。章のまとまりごとに分けて、序章から終章までを実際の操作で進める。
//! 道具は tests/story_play.rs（vol.1）と同じ考え方：E で使う・左クリックで外す・右クリックで置く・座ってキーを押す。

use std::collections::HashSet;
use std::path::PathBuf;

use alpedia::core::hooks::Hit;
use alpedia::core::newworld;
use alpedia::core::world::World;
use alpedia::mods::soredemo_cast::CastAddon;
use alpedia::mods::story::addon::{chapter_saves, restore_chapter};
use alpedia::mods::story3::addon::Story3Addon;
use alpedia::mods::story3::battle::{self, Kind};
use alpedia::mods::story3::script::{ix, script};
use alpedia::mods::story3::stage;
use alpedia::util::v3::{self, V3};
use alpedia::util::paths;
use serde_json::json;

struct Tmp {
    name: String,
    dir: PathBuf,
}
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let name = format!("t_s3_{tag}_{}", std::process::id());
        let dir = paths::world_dir(&name);
        let _ = std::fs::remove_dir_all(&dir);
        newworld::create_world(&name, &["story3".to_string()], None, "earth").expect("vol.3 のワールドを作れる");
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
fn story(w: &World) -> std::cell::Ref<'_, Story3Addon> {
    w.addon_ref::<Story3Addon>("story3").expect("vol.3 の MOD")
}
fn ch(w: &World) -> String {
    story(w).cid().to_string()
}
fn goal(w: &World, g: &str) -> bool {
    story(w).goal(g)
}
fn jump(w: &mut World, cid: &str) {
    w.call_addon("story3", "jump", &[json!(ix(cid))]).expect("jump");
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
fn npc(w: &mut World, key: &str) -> String {
    let m = w.call_addon("cast", "talk", &[json!(key)]).and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    run(w, 0.4);
    m
}
fn tag(w: &mut World, t: &str) -> String {
    let m = w.call_addon("story3", "talk", &[json!(t)]).and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    run(w, 0.4);
    m
}
fn choose(w: &mut World, k: &str) {
    w.call_addon("story3", "choose", &[json!(k)]);
    run(w, 0.4);
}
fn npc_pos(w: &World, k: &str) -> V3 {
    w.addon_ref::<CastAddon>("cast").unwrap().npcs.get(k).unwrap_or_else(|| panic!("{k} がいない")).pos
}

/// 世界の点の方を見る
fn look_at(w: &mut World, p: V3) {
    let pl = w.local_player_mut();
    let d = v3::unit(v3::sub(p, pl.pos));
    let s = v3::dot(d, pl.up).clamp(-0.99, 0.99);
    pl.look_fwd = v3::unit(v3::madd(d, pl.up, -s));
    pl.pitch = s.asin();
}
fn keys(w: &mut World, ks: &[&str]) {
    w.input_keys = ks.iter().map(|k| k.to_string()).collect();
}
/// いまの目標 g が済むまで戦う：近い敵を見て Q、横に流しながら寄る。hold：撃たない。戻り値：かかった秒
fn fight(w: &mut World, c: &str, g: &str, limit: f64) -> f64 {
    let mut t = 0.0;
    while ch(w) == c && !goal(w, g) {
        assert!(t < limit, "{c} の {g} が {limit} 秒で済まない：{}", story(w).progress(w, g));
        let (tgt, far) = {
            let s = story(w);
            let b = s.battle.as_ref().expect("戦いの場");
            let p = if g == "escape" { Some(stage::EXIT) } else if g == "scan" { b.foes.first().map(|f| f.p) } else {
                b.foes.iter().min_by(|x, y| v3::dist(x.p, b.p).total_cmp(&v3::dist(y.p, b.p))).map(|f| f.p)
            };
            let want = if b.spec.radius > 3.0 { 110.0 } else { 26.0 };
            let want = match g { "escape" => 0.0, "scan" => 30.0, _ => want };
            (p.map(|p| battle::to_world(&b.f, p)), p.map_or(false, |p| v3::dist(p, b.p) > want))
        };
        if let Some(p) = tgt {
            look_at(w, p);
        }
        let mut ks = vec![if (t / 1.1) as i64 % 2 == 0 { "a" } else { "d" }];
        if matches!(g, "escape" | "scan") {
            ks.clear();
        }
        if far {
            ks.push("w");
        }
        let (me, to) = { let s = story(w); let b = s.battle.as_ref().unwrap(); (b.p, tgt.map(|p| battle::to_local(&b.f, p))) };
        if let Some(q) = to.filter(|_| matches!(g, "escape" | "scan")) {
            if q[1] > me[1] + 2.0 { ks.push("space") } else if q[1] < me[1] - 2.0 { ks.push("left shift") }
        }
        if !matches!(g, "escape" | "scan") {
            ks.push("q");
        }
        keys(w, &ks);
        run(w, 1.0 / 60.0);
        t += 1.0 / 60.0;
    }
    keys(w, &[]);
    t
}

/// 台本・判定・目印・ムービー・曲の名前に抜けが無い
#[test]
fn script_is_consistent() {
    let s = script();
    assert_eq!(s.chapters.len(), 11);
    for c in s.chapters.iter() {
        assert!(c.hints.keys().all(|h| c.goals.iter().any(|g| &g.id == h)), "{}：ヒントの目標", c.id);
        assert!(c.movie_in.iter().chain(&c.movie_out).all(|m| s.movies.contains_key(m)), "{}：ムービー", c.id);
        assert!(s.bgm_chapters.contains_key(&c.id), "{}：曲", c.id);
        assert!(c.title.contains('　'));
        for st in stage::stands(&c.id) {
            assert!(s.talk[&c.id].contains_key(st.1), "{}：{} のセリフ", c.id, st.1);
        }
        // 同じ場所に 2 人立たない
        let p: Vec<_> = stage::stands(&c.id);
        for a in 0..p.len() {
            for b in 0..a {
                assert!(p[a].0 != p[b].0 || (p[a].2 - p[b].2).hypot(p[a].3 - p[b].3) > 1.2, "{}：{} と {}", c.id, p[a].1, p[b].1);
            }
        }
    }
    let used: HashSet<&String> = s.chapters.iter().flat_map(|c| c.movie_in.iter().chain(&c.movie_out)).collect();
    assert_eq!(used.len(), s.movies.len(), "どのムービーも流れる");
    assert!(s.movies.keys().all(|m| s.bgm_movies.contains_key(m)));
    assert!(s.choices.values().all(|c| c.ok.is_empty() || c.options.iter().any(|o| o.0 == c.ok)));
    for m in s.movies.keys() {
        assert!(alpedia::mods::story::movie::movie_path("story3", m).exists(), "ムービー {m}.mp4");
    }
    // 赤は「外してよい物」だけ
    use alpedia::core::paint::mats::ALU_RED;
    for (v, n) in [(stage::relay(), 6), (stage::bomb(), 1), (stage::pod(), 0)] {
        assert_eq!(v.iter().filter(|x| x.1 == ALU_RED).count(), n);
    }
}

#[test]
fn jump_save_and_restore() {
    let t = Tmp::new("jump");
    let mut w = t.load();
    assert_eq!(w.player().defn["id"], "siyama");
    assert_eq!(movies(&w), vec!["01_soiree"]);
    for c in script().chapter_ids.iter() {
        jump(&mut w, c);
        assert_eq!(&ch(&w), c);
        assert_eq!(w.player().defn["id"], stage::hero(c), "{c} の主役");
        let p = w.player().pos;
        run(&mut w, 1.0);
        assert!(v3::dist(w.player().pos, p) < 3.0, "{c}：落ちたり押し出されたりしない {:.1}", v3::dist(w.player().pos, p));
        let g = &script().chapters[ix(c)].goals[0];
        let m = story(&w).where_(&w, g.mark.as_deref().unwrap()).unwrap_or_else(|| panic!("{c} の目印 {:?}", g.mark));
        let d = v3::dist(m, w.player().pos);
        assert!(d < 110.0, "{c}：目印まで {d:.0} m");
        let fight = matches!(c.as_str(), "mask" | "guard" | "fleet" | "nocturne");
        assert_eq!(story(&w).battle.is_some(), fight, "{c}");
        let names: Vec<&str> = w.constructs.values().map(|c| c.name.as_str()).collect();
        assert!(fight || !names.iter().any(|n| matches!(*n, "無人艦" | "無人機" | "旗艦アルテミス" | "シラサギ")), "{c}：戦いの物は片付ける");
    }
    // 戦いの途中で保存して読み込むと、その場面の始めから。乗り物も敵も増えない
    jump(&mut w, "nocturne");
    assert!(w.constructs[&cid(&w, "nocturne")].is_static(), "ノクターンは固定（動くと物理がとても重い）");
    let n = w.constructs.len();
    w.save();
    drop(w);
    assert!(chapter_saves(&t.dir).contains_key(&ix("hearing")));
    let mut w = t.load();
    run(&mut w, 0.5);
    assert_eq!(ch(&w), "nocturne");
    assert_eq!(w.constructs.len(), n, "増えない");
    assert!(w.player().seated.is_some(), "乗ったところから");
    drop(w);
    restore_chapter(&t.dir, ix("hearing")).unwrap();
    assert_eq!(ch(&t.load()), "hearing");
}

#[test]
fn part1_soiree_to_workshop() {
    let t = Tmp::new("p1");
    let mut w = t.load();
    run(&mut w, 0.5);
    assert!(npc(&mut w, "donachi").contains("ドナチ「"));
    assert!(tag(&mut w, "shelf").contains("来賓"), "順番");
    tag(&mut w, "ledger");
    assert!(!goal(&w, "ledger"), "棚が開くまで写せない");
    for k in 1..4 {
        tag(&mut w, &format!("guest{k}"));
    }
    assert!(goal(&w, "guests"));
    tag(&mut w, "shelf");
    choose(&mut w, "neko");
    assert!(!goal(&w, "shelf"));
    tag(&mut w, "shelf");
    choose(&mut w, "iji");
    assert!(goal(&w, "shelf") && said(&w).contains("開いた"));
    tag(&mut w, "ledger");
    assert_eq!(ch(&w), "flight");
    // 第1章：ホバーカーで輪をくぐる（実際に運転する）
    use_all(&mut w, "bike", "seat");
    run(&mut w, 0.5);
    assert!(goal(&w, "ride"));
    let mut sec = 0.0f64;
    while ch(&w) == "flight" {
        let p = { let s = story(&w); s.where_(&w, if s.goal("gates") { "garage" } else { "gate" }).or_else(|| s.where_(&w, "garage")).unwrap() };
        // 行き先を見て W
        let id = cid(&w, "bike");
        let (r, _) = w.constructs[&id].rigid_fit(None);
        let to = v3::sub(p, w.constructs[&id].center_of_mass());
        let (fwd, right) = (v3::dot(to, [r[0][2], r[1][2], r[2][2]]), v3::dot(to, [r[0][0], r[1][0], r[2][0]]));
        look_at(&mut w, p);
        let ks = ["w"];
        keys(&mut w, &ks);
        run(&mut w, 0.1);
        sec += 0.1;
        if std::env::var("TRACE").is_ok() && (sec * 10.0).round() as i64 % 10 == 0 {
            let c = &w.constructs[&id];
            println!("{sec:.0} fwd {fwd:.0} right {right:.0} d {:.0} v {:.1} up {:.2} {:?}", v3::norm(to), v3::norm(c.vel[0]), v3::dot([r[0][1], r[1][1], r[2][1]], w.player().up), ks);
        }
        assert!(sec < 120.0, "輪 {}・残り {:.0} m", story(&w).progress(&w, "gates"), v3::norm(to));
    }
    keys(&mut w, &[]);
    println!("逃げ道 {sec:.0} 秒");
    assert!(said(&w).contains("発砲を許可"));
    // 第2章
    assert_eq!(ch(&w), "workshop");
    assert_eq!(w.player().defn["id"], "dabai");
    for k in 1..4 {
        tag(&mut w, &format!("part{k}"));
    }
    run(&mut w, 0.5);
    assert!(goal(&w, "parts") && story(&w).progress(&w, "bombs").contains("残り"));
    remove(&mut w, "bomb0", stage::BOMB);
    remove(&mut w, "bomb3", stage::BOMB);
    run(&mut w, 82.0);
    assert!(said(&w).contains("不発"), "時間切れ");
    assert_eq!(story(&w).bombs_left(&w).len(), 5, "やり直し");
    for k in 0..5 {
        remove(&mut w, &format!("bomb{k}"), stage::BOMB);
    }
    run(&mut w, 0.5);
    assert!(goal(&w, "bombs"));
    tag(&mut w, "order");
    npc(&mut w, "siyama");
    run(&mut w, 0.5);
    assert_eq!(ch(&w), "hearing");
    assert!(movies(&w).contains(&"02_blueprint".to_string()));
}

#[test]
fn part2_hearing_to_mask() {
    let t = Tmp::new("p2");
    let mut w = t.load();
    jump(&mut w, "hearing");
    assert!(tag(&mut w, "stand").contains("まだ早い"));
    npc(&mut w, "siyama");
    for (k, ng) in [("sank", "legend"), ("count", "law"), ("silent", "name")] {
        tag(&mut w, "stand");
        choose(&mut w, ng);
        tag(&mut w, "stand");
        choose(&mut w, k);
    }
    assert!(goal(&w, "q3"));
    tag(&mut w, "box");
    run(&mut w, 0.5);
    assert_eq!(ch(&w), "lobby");
    for (who, k) in [("tani", "amatsu"), ("hama", "keep"), ("ishi", "norequest")] {
        tag(&mut w, who);
        choose(&mut w, k);
    }
    tag(&mut w, "vote");
    assert!(!goal(&w, "vote"), "ケンスと話してから");
    npc(&mut w, "kensu");
    tag(&mut w, "vote");
    assert_eq!(ch(&w), "mask");
    assert!(said(&w).contains("賛成、百一"));
    // 第5章：艦から落ちたら、操舵席のそばへ戻る
    {
        let pl = w.local_player_mut();
        pl.pos = v3::madd(pl.pos, pl.up, -90.0);
    }
    run(&mut w, 0.2);
    {
        let s = story(&w);
        let b = s.battle.as_ref().unwrap();
        assert!(v3::dist(battle::to_local(&b.f, w.player().pos), b.p) < 20.0, "落ちたら戻る");
    }
    // 調べるまで撃てない
    use_all(&mut w, "artemis", "seat");
    run(&mut w, 0.5);
    assert!(goal(&w, "helm"));
    keys(&mut w, &["q"]);
    run(&mut w, 2.0);
    assert_eq!(story(&w).battle.as_ref().unwrap().foes[0].hp, 6, "調べるまで撃たない");
    let a = fight(&mut w, "mask", "scan", 60.0);
    let b = fight(&mut w, "mask", "sink", 200.0);
    println!("第5章：調べる {a:.0} 秒・沈める {b:.0} 秒");
    assert_eq!(ch(&w), "guard");
    assert_eq!(w.player().defn["id"], "donachi");
}

#[test]
fn part3_guard_and_house() {
    let t = Tmp::new("p3");
    let mut w = t.load();
    // 建物の中に木が生えていない
    {
        let m = story(&w).map.clone().unwrap();
        let pl = &w.planets[m.planet];
        let fl = alpedia::core::flora::Flora::new(pl);
        for (role, _, x, z, _) in stage::BUILDINGS {
            let p = v3::sub(m.ground(x, z, 0.0).0, pl.center);
            let near = fl.plants(p, 9.0, false).len();
            assert_eq!(near, 0, "{role} の中に木");
        }
    }
    jump(&mut w, "guard");
    npc(&mut w, "rutero");
    use_all(&mut w, "heron", "seat");
    run(&mut w, 0.5);
    let a = fight(&mut w, "guard", "drones", 150.0);
    let b = fight(&mut w, "guard", "copy", 90.0);
    println!("第6章：無人機 {a:.0} 秒・写しの機体 {b:.0} 秒");
    // 第7章
    assert_eq!(ch(&w), "house");
    let id = cid(&w, "relay");
    run(&mut w, 1.0);
    assert_eq!(cid(&w, "relay"), id, "触っていない中継塔は作り直さない");
    tag(&mut w, "clock");
    assert!(!goal(&w, "clock"));
    let n = story(&w).con(&w, "relay").unwrap().n();
    remove(&mut w, "relay", stage::RELAY_CLAMPS[0]);
    run(&mut w, 0.5);
    assert_eq!((story(&w).con(&w, "relay").unwrap().n(), story(&w).clamps_left(&w).len()), (n, 6), "錠を開ける前は元に戻る");
    for k in ["stop", "before", "still"] {
        tag(&mut w, "father");
        choose(&mut w, k);
    }
    tag(&mut w, "clock");
    assert!(goal(&w, "clock"));
    remove(&mut w, "relay", stage::RELAY_CLAMPS[0]);
    let n = w.constructs[&cid(&w, "relay")].n();
    remove(&mut w, "relay", [0, 9, 0]);
    run(&mut w, 0.5);
    assert_eq!(w.constructs[&cid(&w, "relay")].n(), n, "赤くない所は元どおり");
    for c in &stage::RELAY_CLAMPS[1..] {
        remove(&mut w, "relay", *c);
    }
    run(&mut w, 0.5);
    assert_eq!(ch(&w), "fleet");
}

#[test]
fn part4_fleet() {
    let t = Tmp::new("p4");
    let mut w = t.load();
    jump(&mut w, "fleet");
    use_all(&mut w, "artemis", "seat");
    run(&mut w, 0.5);
    let a = fight(&mut w, "fleet", "sink", 300.0);
    let b = fight(&mut w, "fleet", "shield", 150.0);
    println!("第8章：護衛艦 {a:.0} 秒・盾 {b:.0} 秒");
    assert_eq!(ch(&w), "nocturne");
    assert!(story(&w).con(&w, "nocturne").is_some());
}

#[test]
fn part5_nocturne_to_end() {
    let t = Tmp::new("p5");
    let mut w = t.load();
    jump(&mut w, "nocturne");
    assert!(w.player().seated.is_some());
    // 当てられて耐久が無くなっても、始めの場所から続く
    {
        let mut s = w.addon::<Story3Addon>("story3").unwrap();
        let b = s.battle.as_mut().unwrap();
        b.hull = 1.0;
        let ev = b.missile_hit(1.0e6);
        assert!(ev.contains(&battle::Ev::Down) && b.hull == 100.0);
        assert_eq!(b.alive(Kind::Gun), 6);
    }
    let a = fight(&mut w, "nocturne", "guns", 150.0);
    let b = fight(&mut w, "nocturne", "cores", 120.0);
    let c = fight(&mut w, "nocturne", "copy", 120.0);
    let d = fight(&mut w, "nocturne", "escape", 60.0);
    println!("第9章：砲台 {a:.0} 秒・冷却柱 {b:.0} 秒・写しの機体 {c:.0} 秒・脱出 {d:.0} 秒");
    assert_eq!(ch(&w), "testimony");
    assert!(w.player().seated.is_none());
    for k in ["kensu", "dabai", "donachi"] {
        npc(&mut w, k);
    }
    for (bad, k) in [("ledger", "letters"), ("letters", "box"), ("box", "ledger")] {
        tag(&mut w, "podium");
        choose(&mut w, bad);
        tag(&mut w, "podium");
        choose(&mut w, k);
    }
    tag(&mut w, "vote");
    assert!(!goal(&w, "final"));
    tag(&mut w, "podium");
    choose(&mut w, "father");
    tag(&mut w, "vote");
    assert_eq!(ch(&w), "end");
    assert!(movies(&w).contains(&"10_testimony".to_string()));
    w.call_addon("story3", "credits_done", &[]);
    run(&mut w, 0.5);
    assert!(npc(&mut w, "sirotsu").contains("シロツ「"));
    let p = npc_pos(&w, "kensu");
    assert!(v3::dist(p, w.player().pos) < 12.0);
}
