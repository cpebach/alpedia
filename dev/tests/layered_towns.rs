//! 層を重ねた町（多層の街・水上の町・海上リグ）と、鉱山・崖・洞窟、港と海辺、関所・秘境の町。

use alpedia::core::world::{self, World};
use alpedia::land::city::blockify::{plan, Streamer};
use alpedia::land::city::cities::{CityManager, GenCtx};
use alpedia::land::city::types::{BlockKind, City};
use alpedia::land::region::decks::Use;
use alpedia::util::{v3, val, Val};
use serde_json::json;

fn world_of(seed: i64) -> World {
    // 同じ種を使うテストが並んで動くので、呼ぶたびに別のフォルダにする
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let k = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("alpedia_layer_{seed}_{}_{k}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), Val::Array(world::default_bodies("earth", true, false)));
    s.insert("seed".into(), json!(seed));
    val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    World::load_dir("t", d, alpedia::util::config::defaults(), Some(vec![])).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
}

fn lazy<'a>(c: &'a City, k: &'a str) -> impl Iterator<Item = (f64, f64)> + 'a {
    c.blocks.iter().filter_map(move |b| match &b.kind { BlockKind::Lazy { kind, x, z, .. } if kind == k => Some((*x, *z)), _ => None })
}

fn look(seed: i64) {
    let w = world_of(seed);
    let t = std::time::Instant::now();
    let m = CityManager::new(&w);
    let pl = &w.planets[0];
    // 多層の街は大都市のそばにできる：線路の計画を待たずに、大都市の場所だけを決めて作る
    let mut m = m;
    {
        use alpedia::land::megalopolis::plan as P;
        let rg = alpedia::land::region::of(pl).unwrap();
        let mega: Vec<(v3::V3, f64)> = P::choose_sites(pl, &P::Seed::of(pl), &[], Some(&rg)).iter().map(|s| (s.d, s.r)).collect();
        let mut names = Default::default();
        let mut g = GenCtx { planets: &w.planets, spawn: w.default_spawn(), used_names: &mut names, mega: &mega };
        let s = alpedia::land::city::stacked::generate(&m.cities, pl, 0, &CityManager::seed_key(pl), &rg, &mut g);
        m.cities.extend(s.into_iter().filter(|c| c.stype == "slum"));
    }
    let of = |k: &str| m.cities.iter().filter(|c| c.host == 0 && c.stype == k).collect::<Vec<_>>();
    let mut n = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    for c in m.cities.iter().filter(|c| c.host == 0) {
        let e = n.entry(if c.stype.is_empty() { &c.kind } else { &c.stype }).or_default();
        e.0 += 1;
        e.1 += (c.decay >= 0.7) as usize;
    }
    eprintln!("[{seed}] {:.1} 秒 (数, 廃れた数) {n:?}", t.elapsed().as_secs_f64());
    // 海上リグと水上の町：水の上にあり、床は水面より上
    for k in ["rig", "water"] {
        for c in of(k) {
            let up = v3::unit(v3::sub(c.x, pl.center));
            let (g, wl) = alpedia::land::city::util::ground(pl, &[up]);
            let h = v3::norm(v3::sub(c.x, pl.center));
            eprintln!("[{seed}] {k} {} 深さ {:.1} 床 +{:.1} 区画 {}", c.name, wl[0] - g[0], h - wl[0], c.lots);
            assert!(wl[0] > g[0] + 0.5 && h > wl[0] + 1.0 && c.kind == "deck");
        }
    }
    // 多層の街：縦が安いので、広さより高く積み重なる
    assert!(!of("slum").is_empty(), "多層の街がある");
    for c in of("slum") {
        let BlockKind::Stack { town, .. } = &c.blocks.iter().find(|b| matches!(b.kind, BlockKind::Stack { .. })).unwrap().kind else { unreachable!() };
        let per: Vec<usize> = (0..town.town.role.len()).map(|k| town.town.role[k].iter().filter(|u| **u != Use::Void).count()).collect();
        eprintln!("[{seed}] {} 層ごとの区画 {per:?} 階段 {}", c.name, town.town.stairs.len());
        assert!(per.iter().filter(|x| **x > 15).count() >= 4, "4 層より多く積み重なる {per:?}");
    }
    // 関所：門が 1 つで、家は門の近くほど多い
    for c in of("border") {
        assert_eq!(lazy(c, "gate").count(), 1);
        let near = lazy(c, "house").filter(|p| p.1.abs() < 40.0).count();
        let far = lazy(c, "house").filter(|p| p.1.abs() >= 40.0).count();
        assert!(near > far, "{} 門の前 {near} 離れた所 {far}", c.name);
    }
    // 鉱山：坑口と町が 1 つ
    let mines = of("mine");
    let mouth = mines.iter().filter(|c| !c.bores.is_empty()).count();
    let cliff = mines.iter().filter(|c| c.style == "cuenca" || c.style == "santorini").count();
    eprintln!("[{seed}] 鉱山 {} うち坑道に入れる {mouth} 崖 {cliff}", mines.len());
    assert_eq!(mouth, mines.len(), "どの鉱山も中へ入れる");
    for c in mines.iter().filter(|c| c.origin.is_some()) {
        let homes = lazy(c, "house").count() + c.blocks.iter().map(|b| if let BlockKind::Cliff { houses, .. } = &b.kind { houses.len() } else { 0 }).sum::<usize>();
        assert!(homes >= 5, "{} の家 {homes}", c.name);
    }
    // 港：海辺の町と 1 つ
    for c in of("port").iter().filter(|c| c.origin.is_some()) {
        assert!(lazy(c, "house").count() >= 8, "{}", c.name);
    }
    // どれも形を作れる
    for k in ["rig", "water", "slum", "border", "hidden", "mine", "port"] {
        if let Some(c) = of(k).first() {
            let p = plan(c, pl);
            assert!(!p.is_empty() && p.iter().all(|x| !x.vox.is_empty()), "{k}");
            // 傾かずに立ち、街の範囲の中にある
            for x in &p {
                let up = v3::unit(v3::sub(x.origin, pl.center));
                let y = [x.rot[0][1], x.rot[1][1], x.rot[2][1]];
                assert!(v3::dot(up, y) > 0.99, "{k} の {} が傾いている", x.name);
                assert!(v3::dist(x.origin, c.x) < c.radius + 40.0, "{k} の {} が街から離れている", x.name);
            }
            eprintln!("[{seed}] {k} 構築物 {} ブロック {} いちばん大きい物 {}", p.len(), p.iter().map(|x| x.vox.len()).sum::<usize>(), p.iter().map(|x| x.vox.len()).max().unwrap());
        }
    }
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn seed_3() {
    look(3);
}

#[test]
fn seed_7() {
    look(7);
}

/// 多層の街のブロックが、近くに行くと置かれる
#[test]
fn stacked_blocks_stream_in() {
    let mut w = world_of(3);
    let m = CityManager::new(&w);
    let c = m.cities.iter().find(|c| c.stype == "rig" || c.stype == "slum").expect("層の町がある").clone();
    let up = v3::unit(v3::sub(c.x, w.planets[0].center));
    let mut st = Streamer::new(&mut w);
    w.player_mut().pos = v3::add(c.x, v3::scl(up, 3.0));
    for _ in 0..20 {
        st.update(&mut w, &m, Some(2.0));
    }
    let n = w.constructs.values().filter(|x| x.id.starts_with(&format!("blk-{}-", c.id))).count();
    assert!(n >= 2, "{} の構築物 {n}", c.name);
    let _ = std::fs::remove_dir_all(&w.dir);
}
