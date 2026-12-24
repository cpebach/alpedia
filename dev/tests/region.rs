//! 地域の計画（X-46。集落 → 街道 → 町の成長）：川を正しく知る・水のそばに集落・町の大きさの差・街道と橋。
//! `ALPEDIA_REGION_OUT` を付けると、見下ろしの図の元（JSON）をそのファイルの名前の先に書く
use std::collections::BTreeMap;

use alpedia::core::world::{self, World};
use alpedia::land::city::cities::hamlet_of;
use alpedia::land::megalopolis::{build, np, plan as P};
use alpedia::land::region::{self, road};
use alpedia::util::{v3, Val};
use serde_json::json;

type V3 = [f64; 3];

fn load(tag: &str, planet: &str, seed: Option<i64>) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_region_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    if let Some(v) = seed {
        s.insert("seed".into(), json!(v));
    }
    s.insert("planets".into(), Val::Array(world::default_bodies(planet, false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    let w = World::load_dir("t", d.clone(), alpedia::util::config::defaults(), None).unwrap_or_else(|e| panic!("{:?}", e.errors));
    let _ = std::fs::remove_dir_all(&d);
    w
}

fn km(a: V3, b: V3, r: f64) -> f64 {
    v3::dot(a, b).clamp(-1.0, 1.0).acos() * r
}

/// 終点の分岐器の長さ（m）は、振れるレールが届く範囲
fn switch_spans(plan: &P::Plan) {
    for l in plan.lines.iter().filter(|l| !l.single) {
        let s = np::cumlen(&l.p);
        for i in l.sw.iter().flatten() {
            let len = s[i + 2] - s[*i];
            assert!(len > 14.0 && len < 34.0, "{} の分岐器の長さ {len:.1} m", l.name);
        }
    }
}

fn check(tag: &str, planet: &str, seed: Option<i64>) {
    let t0 = std::time::Instant::now();
    let w = load(tag, planet, seed);
    println!("[{tag}] 読み込み {:.1} 秒", t0.elapsed().as_secs_f64());
    let pl = &w.planets[0];
    let r = pl.radius;
    let rg = region::of(pl).expect("地域の計画がある");
    let f = &rg.field;
    let wet = pl.has_water();
    // 川の横断：辺の途中を細かく調べた答えと比べる
    if wet {
        let (mut hit, mut miss, mut wrong) = (0, 0, 0);
        for e in (0..f.ends.len()).step_by(11) {
            let (a, b) = f.ends[e];
            if f.grid.water[a] || f.grid.water[b] {
                continue;
            }
            let pts: Vec<V3> = (1..42).map(|q| { let t = q as f64 / 42.0; v3::unit(v3::add(v3::scl(f.grid.d[a], 1.0 - t), v3::scl(f.grid.d[b], t))) }).collect();
            let (g, wl) = P::ground(pl, &pts);
            let rv = pl.shape().river_side(&pts);
            // 川の水（池・海は除く）
            let river = (0..41).any(|q| wl[q] > g[q] + 0.2 && rv[q].abs() < 0.0066);
            let any = (0..41).any(|q| wl[q] > g[q] + 0.2);
            if river && f.cross[e] { hit += 1 }
            if river && !f.cross[e] { miss += 1 }
            if !any && f.cross[e] { wrong += 1 }
        }
        println!("[{tag}] 川の横断 見つけた {hit} 見落とし {miss} 誤り {wrong}");
        assert!(hit as f64 >= 0.9 * (hit + miss) as f64, "川の横断の 9 割以上を見つける");
        assert!(wrong <= hit / 50, "無い川を見つけない（{wrong}）");
    }
    let hs = &rg.hamlets;
    let lived: Vec<_> = hs.iter().filter(|h| h.role.plain()).collect();
    let water = lived.iter().filter(|h| f.by_river[h.node] || f.by_sea[h.node]).count();
    let mut sz: Vec<f64> = lived.iter().map(|h| h.size).collect();
    sz.sort_by(f64::total_cmp);
    let (top, med) = (sz[sz.len() - 1], sz[sz.len() / 2]);
    println!("[{tag}] 集落 {} 水のそば {water} 最大/中央 {:.1} 街道 {:.0} km", hs.len(), top / med, rg.road_km());
    if wet {
        assert!(water as f64 >= 0.7 * lived.len() as f64, "集落の 7 割以上が水のそば");
    }
    assert!(top / med >= 5.0, "最大の町が中央値の 5 倍以上（{:.1}）", top / med);
    // 同じ種なら同じ計画
    let t0 = std::time::Instant::now();
    let again = region::Region::build(pl);
    println!("[{tag}] 計画 {:.1} 秒", t0.elapsed().as_secs_f64());
    assert_eq!(again.is_road, rg.is_road);
    assert!(again.hamlets.iter().zip(hs).all(|(a, b)| a.node == b.node && a.size == b.size));
    // 町は集落の場所に、街道は町まで
    let ca = w.city().unwrap();
    let m = w.mega().unwrap();
    let plan = m.plan().unwrap();
    switch_spans(plan);
    let towns: Vec<(V3, usize, String, f64)> = ca.cities.cities.iter().filter(|c| c.host == 0 && c.kind == "surface")
        .filter_map(|c| Some((v3::unit(v3::sub(c.x, pl.center)), hamlet_of(&c.id)?, c.stype.clone(), c.radius))).collect();
    let mut kinds: BTreeMap<&str, usize> = Default::default();
    for t in &towns {
        *kinds.entry(t.2.as_str()).or_default() += 1;
        // 鉱山の町は、近く（1.8 km まで）の洞窟の口か崖に寄る
        let far = km(t.0, hs[t.1].d, r);
        assert!(far < if t.2 == "mine" { 1900.0 } else { 310.0 }, "町は集落の場所にある（{} {far:.0} m）", t.2);
        assert!(plan.sites.iter().all(|s| km(t.0, s.d, r) > s.r + 200.0), "大都市の中に町を作らない");
    }
    let nb: usize = plan.roads.iter().map(|x| x.bridges.len()).sum();
    let gap: usize = plan.roads.iter().map(|x| {
        let mut on = vec![false; x.d.len()];
        for b in &x.bridges {
            for q in b.from..=b.to { on[q] = true }
        }
        (0..x.d.len()).filter(|&q| !x.dry[q] && !on[q]).count()
    }).sum();
    println!("[{tag}] 町 {} {kinds:?} 道 {} 橋 {nb} 水で切れた長さ {} m", towns.len(), plan.roads.len(), gap as f64 * road::STEP);
    let near_road = towns.iter().filter(|t| plan.roads.iter().any(|x| [x.d[0], x.d[x.d.len() - 1]].iter().any(|q| km(*q, t.0, r) < t.3 + 60.0))).count();
    println!("[{tag}] 街道のある町 {near_road} / {}", towns.len());
    assert!(near_road as f64 > 0.8 * towns.len() as f64, "ほとんどの町に街道が来る");
    if let Some(t) = plan.sites.iter().find(|s| s.kind == "tokyo") {
        let k = (0..hs.len()).min_by(|a, b| km(hs[*a].d, t.d, r).total_cmp(&km(hs[*b].d, t.d, r))).unwrap();
        println!("[{tag}] 東京の集落 {:?} 大きさ {:.2}（最大 {top:.2}）", hs[k].role, hs[k].size);
        // 街を作れる（平らで、水が少なく、出現地点から近い）集落の中で、大きい方
        let near: Vec<&region::history::Hamlet> = lived.iter().copied().filter(|h| (P::DIST.0..=P::DIST.1).contains(&km(h.d, [0.0, 1.0, 0.0], r))).collect();
        let (rel, wet, _) = P::probe(pl, &near.iter().map(|h| h.d).collect::<Vec<_>>(), 900.0);
        let mut fit: Vec<f64> = (0..near.len()).filter(|&i| rel[i] <= 90.0 && wet[i] <= 0.12).map(|i| near[i].size).collect();
        fit.sort_by(f64::total_cmp);
        println!("[{tag}] 街を作れる近くの集落 {fit:.1?}");
        assert!(fit.is_empty() || hs[k].size >= fit[fit.len() / 2], "東京は育った集落の場所");
    }
    if let Ok(out) = std::env::var("ALPEDIA_REGION_OUT") {
        dump(&format!("{out}{tag}.json"), pl, &rg, plan, &towns);
    }
    // 点の間が飛ばず、橋は短く、床は水の上で岸の高さから始まる
    for x in &plan.roads {
        assert!(x.d.windows(2).all(|p| km(p[0], p[1], r) < 3.0 * road::STEP), "道 {} がつながっている", x.id);
        // 高速道路の高架は tests/history.rs で確かめる
        for b in x.bridges.iter().filter(|_| !x.id.starts_with('H')) {
            assert!(b.len() <= road::BRIDGE_MAX + 1.0);
            let dirs: Vec<V3> = b.p.iter().map(|p| v3::unit(*p)).collect();
            let (g, wl) = P::ground(pl, &dirs);
            for i in 0..b.p.len() {
                let h = v3::norm(b.p[i]);
                assert!(h > wl[i] - 0.3 || g[i] >= wl[i], "橋の床は水の上（{} {:.2}）", x.id, h - wl[i]);
            }
            let l = b.p.len() - 1;
            assert!((v3::norm(b.p[0]) - g[0]).abs() < 0.3 && (v3::norm(b.p[l]) - g[l]).abs() < 0.3, "橋は岸の地面から始まる");
        }
    }
}

fn dump(out: &str, pl: &alpedia::core::planet::Planet, rg: &region::Region, plan: &P::Plan, towns: &[(V3, usize, String, f64)]) {
    let r = pl.radius;
    let up = [0.0, 1.0, 0.0];
    let ff = P::frame(up, None);
    let pj = |d: V3| {
        let u = v3::unit(d);
        let a = km(u, up, r);
        let (x, z) = (v3::dot(u, ff[0]), v3::dot(u, ff[2]));
        let h = x.hypot(z).max(1e-12);
        [(x / h * a).round(), (z / h * a).round()]
    };
    let q = 500;
    let mut rp = vec![];
    for i in 0..q {
        for j in 0..q {
            let (x, z) = ((j as f64 / (q - 1) as f64 - 0.5) * 30000.0, (i as f64 / (q - 1) as f64 - 0.5) * 30000.0);
            let h = x.hypot(z).max(1e-9);
            let t = v3::add(v3::scl(ff[0], x / h), v3::scl(ff[2], z / h));
            rp.push(v3::unit(v3::add(v3::scl(up, (h / r).cos()), v3::scl(t, (h / r).sin()))));
        }
    }
    let (g, w) = P::ground(pl, &rp);
    let js = json!({"q": q, "h": g.iter().map(|x| (x - r).round()).collect::<Vec<_>>(), "w": g.iter().zip(&w).map(|(a, b)| (*b > a + 0.2) as u8).collect::<Vec<_>>(),
        "lines": plan.lines.iter().map(|l| l.p.iter().step_by(3).map(|x| pj(*x)).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "sites": plan.sites.iter().map(|s| json!([pj(s.d), s.kind, s.r])).collect::<Vec<_>>(),
        "towns": towns.iter().map(|t| json!([pj(t.0), t.2, rg.hamlets[t.1].size])).collect::<Vec<_>>(),
        "roads": plan.roads.iter().map(|x| json!([x.d.iter().step_by(4).map(|p| pj(*p)).collect::<Vec<_>>(), x.flow])).collect::<Vec<_>>(),
        "bridges": plan.roads.iter().flat_map(|x| x.bridges.iter().map(|b| pj(b.p[0]))).collect::<Vec<_>>()});
    std::fs::write(out, js.to_string()).unwrap();
}

#[test]
fn earth_seed3_region() {
    check("earth3", "earth", None);
}

#[test]
fn earth_seed7_region() {
    check("earth7", "earth", Some(7));
}

#[test]
fn earth_seed99_region() {
    check("earth99", "earth", Some(99));
}

#[test]
fn road_bridge_blocks() {
    let v = build::road_bridge(24, 2.5, 4.0, true, true);
    assert!(v.iter().all(|x| x.1 == "wood"), "小さな街道の橋は木");
    let w = build::road_bridge_w(2.5);
    let at: std::collections::HashSet<[i64; 3]> = v.iter().map(|x| x.0).collect();
    assert_eq!(at.len(), v.len(), "重なるブロックが無い");
    assert!((1..w - 1).all(|x| !at.contains(&[x, 1, 5])), "床の上は空いている");
    assert!(at.contains(&[1, -8, 0]), "橋脚が川底まで届く");
}
