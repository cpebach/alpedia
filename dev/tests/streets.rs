//! 東京型の通り・街区・敷地（X-48）：どの敷地も道に面する・旧道が端から端まで残る・建物が道にはみ出さない。
//! `ALPEDIA_STREETS_OUT` を付けると、見下ろしの図の元（JSON）をそのファイルの名前の先に書く

use alpedia::core::planet::Planet;
use alpedia::core::world::{self, World};
use alpedia::land::megalopolis::system::near_b;
use alpedia::land::megalopolis::{build, np, plan as P};
use alpedia::land::region::streets::{self as T, Zone};
use alpedia::land::region::zoning::{self as Z, Use};
use alpedia::util::{v3, Val};
use serde_json::json;

type V3 = [f64; 3];

fn load(tag: &str, planet: &str, seed: Option<i64>) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_streets_{tag}_{}", std::process::id()));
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

/// 向き yaw の四角の、角と辺の上の点（1 m おき）
fn rim(x: f64, z: f64, w: f64, d: f64, yaw: f64) -> Vec<T::P2> {
    let (s, c) = yaw.sin_cos();
    let at = |a: f64, b: f64| [x + c * a + s * b, z - s * a + c * b];
    let mut v = vec![];
    for k in 0..=(w.ceil() as i64) {
        let a = (k as f64).min(w) - w / 2.0;
        v.extend([at(a, -d / 2.0), at(a, d / 2.0)]);
    }
    for k in 0..=(d.ceil() as i64) {
        let b = (k as f64).min(d) - d / 2.0;
        v.extend([at(-w / 2.0, b), at(w / 2.0, b)]);
    }
    v
}

fn check(tag: &str, planet: &str, seed: Option<i64>) {
    let w = load(tag, planet, seed);
    let pl = &w.planets[0];
    let m = w.mega().unwrap();
    let plan = m.plan().unwrap();
    assert!(plan.sites.iter().any(|s| s.kind == "tokyo"), "東京型の街");
    for (k, site) in plan.sites.iter().enumerate() {
        let tag = if site.kind == "tokyo" { tag.to_string() } else { format!("{tag}-{}{k}", site.kind) };
        streets_ok(&tag, pl, plan, site);
        life_ok(&tag, plan, site);
        heights_ok(&tag, plan, site);
        if site.kind == "industrial" {
            plants_ok(&tag, plan, site, pl.radius);
        }
    }
}

/// 段階 4：駅に近いほど平均の高さが高い。広い敷地の高層ビルのほかは、前の通りの幅で決まる高さより低い
fn heights_ok(tag: &str, plan: &P::Plan, site: &P::Site) {
    let t = site.town.as_ref().unwrap();
    if plan.lines.is_empty() {
        return;
    }
    #[allow(non_snake_case)]
    let RP = v3::norm(plan.lines[0].p[0]);
    let mut rings = [(0.0, 0usize); 4];
    let mut ranks = [(0.0, 0usize); 4];
    let mut uses: std::collections::BTreeMap<String, usize> = Default::default();
    let stations: Vec<T::P2> = plan.lines.iter().flat_map(|l| l.stations.iter().map(move |s| (l, s))).map(|(l, s)| {
        let c = np::cumlen(&l.p);
        let k = c.partition_point(|x| *x < s.s).min(l.p.len() - 1);
        np::unit(l.p[k])
    }).filter(|q| P::angdist(*q, site.d, RP) < site.r * 1.2).map(|q| {
        let k = RP / v3::dot(q, site.d);
        [k * v3::dot(q, site.f[0]), k * v3::dot(q, site.f[2])]
    }).collect();
    let mut tall = 0;
    let mut n = 0;
    for b in plan.buildings.iter().filter(|b| b.site == site.id && b.houses.is_empty()) {
        let Some(l) = t.lots.iter().find(|l| l.poly.contains([b.x, b.z]) && !matches!(l.usage, Use::Plant | Use::Vacant)) else { continue };
        *uses.entry(format!("{:?}", l.usage)).or_default() += 1;
        n += 1;
        let rank = t.streets[l.street as usize].rank;
        if l.usage == Use::Tower {
            assert!(l.poly.area() >= Z::PLAZA || site.kind == "newyork", "高層ビルの敷地は広い（{:.0} m²）", l.poly.area());
        } else {
            let k = if site.kind == "newyork" { Z::SLANT_NY } else { Z::SLANT };
            let lim = k * (Z::width(rank) + 2.0 * Z::setback(t, l, (b.x, b.z, b.w, b.d)));
            assert!(b.h <= lim.max(6.0) + 0.01, "{} が道幅の決まりより高い（{:.0} > {lim:.0} m）", b.id, b.h);
        }
        let d = stations.iter().map(|q| T::dist(*q, [b.x, b.z])).fold(f64::INFINITY, f64::min);
        let k = [200.0, 400.0, 700.0].iter().filter(|x| d > **x).count();
        rings[k] = (rings[k].0 + b.h, rings[k].1 + 1);
        ranks[rank as usize] = (ranks[rank as usize].0 + b.h, ranks[rank as usize].1 + 1);
        tall += (b.h > 100.0) as usize;
    }
    let mean = |x: &(f64, usize)| x.0 / x.1.max(1) as f64;
    println!("[{tag}] 使い方 {uses:?} 100 m より高い {tall}");
    println!("[{tag}] 駅からの距離ごとの平均の高さ {:?}・通りの格ごと {:?}", rings.map(|x| (mean(&x).round(), x.1)), ranks.map(|x| (mean(&x).round(), x.1)));
    if site.kind != "tokyo" {
        return;
    }
    assert!(n > 100);
    let full: Vec<f64> = rings.iter().filter(|x| x.1 >= 15).map(mean).collect();
    assert!(full.len() >= 2 && full.windows(2).all(|w| w[0] > w[1]), "駅に近いほど高い {full:?}");
    assert!(mean(&ranks[T::ALLEY as usize]) < mean(&ranks[T::AVENUE as usize]), "路地の奥は大通りより低い");
}

/// 区画の一生・城壁・計画街区（X-56・X-57）：古い社が残り、城壁は輪になって門があり、廃れた区画がある街には壊れた建物がある
fn life_ok(tag: &str, plan: &P::Plan, site: &P::Site) {
    use alpedia::land::region::life::State;
    let t = site.town.as_ref().unwrap();
    let mine = |style: &str| plan.buildings.iter().filter(|b| b.site == site.id && b.style == style).count();
    let of = |s: State| t.lots.iter().filter(|l| l.life.state == s).count();
    let (ruin, rebuilt, grown) = (of(State::Ruin), of(State::Rebuilt), of(State::Grown));
    let worn = plan.buildings.iter().filter(|b| b.site == site.id && b.decay > 0.5).count();
    println!("[{tag}] {}：城壁 {} 計画街区 {} 災い {} 区画 {} 育った {grown} 建て直し {rebuilt} 廃れた {ruin}・社 {} 壊れた建物 {worn}", site.kind,
             t.wall.is_some(), t.plans.len(), t.shocks.len(), t.lots.len(), mine("shrine"));
    assert!(t.lots.iter().all(|l| (0.0..=1.0).contains(&l.life.act) && (0.0..=1.0).contains(&l.life.hold)));
    match &t.wall {
        Some(w) => {
            assert!(mine("wall") > 20, "城壁が建つ {}", mine("wall"));
            assert!(!w.gates.is_empty() && w.ring.len() > 8, "門がある");
        }
        None => assert_eq!(mine("wall"), 0),
    }
    assert!(ruin < 40 || worn > 0, "廃れた区画の建物は壊れている");
    if site.kind == "tokyo" {
        assert!(mine("shrine") > 0, "古い社が残る");
        assert!(grown > 0, "育った区画がある");
    }
}

/// 段階 5：どの工場も岸か線路か国道につながる
fn plants_ok(tag: &str, plan: &P::Plan, site: &P::Site, r: f64) {
    let t = site.town.as_ref().unwrap();
    let mine: Vec<&P::Building> = plan.buildings.iter().filter(|b| b.site == site.id).collect();
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    assert!(site.plants.len() >= 3, "工場がある（{}）", site.plants.len());
    for p in &site.plants {
        *kinds.entry(format!("{} {:?}", p.kind, p.link)).or_default() += 1;
        let l = &t.lots[p.lot];
        assert_eq!(p.via.first(), Some(&l.street), "門の前の通りから始まる");
        assert!(p.via.windows(2).all(|w| t.joined(w[0] as usize, w[1] as usize)), "道が途切れない {:?}", p.via);
        let last = &t.streets[*p.via.last().unwrap() as usize];
        match p.link {
            P::Link::Road => assert_eq!(last.rank, T::OLD, "国道まで続く"),
            P::Link::Quay => {
                let q = site.dock.expect("港");
                let road = plan.roads.iter().find(|x| x.id == format!("C{}-dock", site.id));
                let at = |d: V3| { let k = r / v3::dot(d, site.d); [k * v3::dot(d, site.f[0]), k * v3::dot(d, site.f[2])] };
                match road {
                    Some(x) => {
                        assert!(T::line_dist(at(x.d[0]), &last.p) < 3.0 && T::dist(at(x.d[x.d.len() - 1]), q) < 3.0, "港の道が通りから岸まで続く");
                    }
                    None => assert!(T::line_dist(q, &last.p) < 9.0, "通りが岸に着いている"),
                }
                assert!(mine.iter().any(|b| b.style == "quay" && T::dist([b.x, b.z], q) < 140.0), "{tag} の港 {q:?} に岸壁がある（{:?}）", mine.iter().filter(|b| b.style == "quay").map(|b| (b.x, b.z)).collect::<Vec<_>>());
            }
            P::Link::Rail => {
                assert!(l.poly.contains(p.end), "荷役場は敷地の中");
                assert!(mine.iter().any(|b| b.style == "siding" && T::dist([b.x, b.z], p.end) < 1.0));
                let d = plan.lines.iter().map(|l| np::units(&l.p).iter().map(|q| P::angdist(*q, P::along(site.d, &site.f, p.end[0], p.end[1], r), r)).fold(f64::INFINITY, f64::min)).fold(f64::INFINITY, f64::min);
                assert!(d < 30.0, "荷役場は線路のそば（{d:.0} m）");
            }
        }
    }
    // 工場の建物は、どれもつながりのある工場の物
    for b in mine.iter().filter(|b| b.style == "factory") {
        assert!(site.plants.iter().any(|p| t.lots[p.lot].poly.contains([b.x, b.z])), "{} がどの工場の物でもない", b.id);
    }
    println!("[{tag}] 工場 {kinds:?} 岸壁 {}", mine.iter().filter(|b| b.style == "quay").count());
}

fn streets_ok(tag: &str, pl: &Planet, plan: &P::Plan, site: &P::Site) {
    let r = pl.radius;
    let t = site.town.as_ref().expect("通りと敷地");
    let dir = |q: T::P2| P::along(site.d, &site.f, q[0], q[1], r);
    let bs: Vec<&P::Building> = plan.buildings.iter().filter(|b| b.site == site.id).collect();
    // 建物の足もと：(四角, 1 軒ごと)
    let mut feet: Vec<(f64, f64, f64, f64, f64)> = vec![];
    for b in &bs {
        if b.houses.is_empty() && !matches!(b.style, "quay" | "stone") {
            let (s, nx, _, nz) = build::dims(b);
            feet.push((b.x, b.z, nx as f64 * s, nz as f64 * s, b.yaw));
        }
        for h in &b.houses {
            let q = T::HOUSE_S;
            let (u, v) = ((h.x as f64 + h.nx as f64 / 2.0) * q, (h.z as f64 + h.nz as f64 / 2.0) * q);
            let (s, c) = b.yaw.sin_cos();
            feet.push((b.x + c * u + s * v, b.z - s * u + c * v, h.nx as f64 * q, h.nz as f64 * q, b.yaw));
        }
    }
    let count = |z: Zone| t.lots.iter().filter(|l| l.zone == z).count();
    println!("[{tag}] 通り {} 街区 {} 敷地 {}（旧市街 {} 都心 {} 中層 {} 戸建て {} 工場 {}） 建物 {} 構築物 {}", t.streets.len(), t.blocks.len(), t.lots.len(),
             count(Zone::Core), count(Zone::Center), count(Zone::Mid), count(Zone::House), count(Zone::Works), feet.len(), bs.len());
    if let Ok(out) = std::env::var("ALPEDIA_STREETS_OUT") {
        // 高さも（家は 6 m）
        let mut hs = vec![];
        for b in &bs {
            if b.houses.is_empty() && !matches!(b.style, "quay" | "stone") {
                hs.push(b.h);
            }
            hs.extend(b.houses.iter().map(|_| 6.0));
        }
        dump(&format!("{out}{tag}.json"), t, &feet, &hs, plan, site, r);
    }

    // どの敷地も通りに面し、建物は面した通りを向く
    let mut turned = 0;
    for l in &t.lots {
        let front: f64 = (0..l.poly.v.len()).filter(|&i| l.poly.e[i] != T::NONE).map(|i| T::dist(l.poly.v[i], l.poly.v[(i + 1) % l.poly.v.len()])).sum();
        assert!(front >= T::FRONT_MIN, "敷地が通りに面する（{front:.1} m）");
        assert!(l.poly.e.contains(&l.street));
        // 面した辺は本当にその通りの上にある
        for i in (0..l.poly.v.len()).filter(|&i| l.poly.e[i] != T::NONE) {
            let (a, b) = (l.poly.v[i], l.poly.v[(i + 1) % l.poly.v.len()]);
            let d = T::line_dist([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], &t.streets[l.poly.e[i] as usize].p);
            // 当たった先の通りまで少し（4 m 延ばし、6 m まで寄せて）つなぐ
            assert!(d < 6.5, "辺が通りの上にある（{d:.2} m）{a:?} {b:?} {:?}", t.streets[l.poly.e[i] as usize]);
        }
        if let Some(f) = l.foot {
            // 表から前へ進むと、面した通りに着く
            let (s, c) = l.yaw.sin_cos();
            let hit = (0..30).any(|k| {
                let v = f.3 / 2.0 + k as f64;
                T::line_dist([f.0 + s * v, f.1 + c * v], &t.streets[l.street as usize].p) < 3.0
            });
            turned += !hit as usize;
        }
    }
    let nf = t.lots.iter().filter(|l| l.foot.is_some()).count();
    println!("[{tag}] 建物の置ける敷地 {nf} 表の先に面した通りが無い建物 {turned}");
    assert!(turned as f64 <= 0.04 * nf as f64, "建物は面した通りを向く");
    assert!(nf as f64 > 0.7 * t.lots.len() as f64, "ほとんどの敷地に建物が置ける");

    // 旧道：1 本は街の端から端まで、ほかも端か別の旧道まで続き、上に建物が無い
    let old: Vec<&T::Street> = t.streets.iter().filter(|s| s.rank == T::OLD).collect();
    let edge = |q: T::P2| q[0].hypot(q[1]) > 0.8 * site.r;
    println!("[{tag}] 旧道 {}", old.len());
    let round = site.kind != "newyork";
    assert!(!round || old.iter().any(|s| edge(s.p[0]) && edge(s.p[s.p.len() - 1])), "端から端までの旧道がある");
    for (k, s) in old.iter().enumerate().filter(|_| round) {
        for q in [s.p[0], s.p[s.p.len() - 1]] {
            assert!(edge(q) || old.iter().enumerate().any(|(j, o)| j != k && T::line_dist(q, &o.p) < 2.0), "旧道の端が切れている {q:?}");
        }
        assert!(s.p.windows(2).all(|p| T::dist(p[0], p[1]) < 40.0), "旧道の点が飛ばない");
    }
    // 街の外の街道とつながる
    for x in plan.roads.iter().filter(|x| x.id.starts_with('R')) {
        for q in [x.d[0], x.d[x.d.len() - 1]] {
            if round && (P::angdist(q, site.d, r) - site.r).abs() < 15.0 {
                let near = t.streets.iter().filter(|s| s.rank == T::OLD).flat_map(|s| T::resample(&s.p, 5.0)).map(|p| P::angdist(dir(p), q, r)).fold(f64::INFINITY, f64::min);
                assert!(near < 45.0, "街道 {} が街の旧道につながる（{near:.0} m）", x.id);
            }
        }
    }
    // 舗装：旧道はずっとアスファルト（水の上は橋）
    let shape = pl.shape();
    let mut bare = 0;
    let mut all = 0;
    for x in plan.roads.iter().filter(|x| x.id.starts_with(&format!("C{}", site.id))) {
        let pv = shape.pave_at(&x.d);
        for i in 0..x.d.len() {
            all += 1;
            let on = x.bridges.iter().any(|b| b.from <= i && i <= b.to);
            if pv[i][3] < 0.9 && !on {
                bare += 1;
                println!("[{tag}] 途切れ {} {i}/{} 乾き {} {:.0}m", x.id, x.d.len(), x.dry[i], P::angdist(x.d[i], site.d, r));
            }
        }
    }
    println!("[{tag}] 旧道の点 {all} 途切れ {bare}");
    assert!(all > 100);
    assert!(bare == 0, "旧道が途切れない（{bare} / {all}）");

    // 建物は通りにはみ出さず、重ならない
    let cell = 40.0;
    let key = |q: T::P2| ((q[0] / cell).floor() as i64, (q[1] / cell).floor() as i64);
    let mut st: std::collections::HashMap<(i64, i64), Vec<(T::P2, T::P2, f64)>> = Default::default();
    for s in &t.streets {
        let p = T::resample(&s.p, 10.0);
        // T 字路の先へは塗らないので、端は手前で止める
        let half = T::HALF[s.rank as usize];
        for (i, w) in p.windows(2).enumerate() {
            if i == 0 || i + 2 == p.len() {
                continue;
            }
            st.entry(key(w[0])).or_default().push((w[0], w[1], half));
        }
    }
    let mut over = 0;
    let mut worst = 0.0f64;
    // 城壁は細い通りを行き止まりにしてよいが、大通りと旧道（門）はふさがない
    let walls: Vec<T::P2> = bs.iter().filter(|b| b.style == "wall").map(|b| [b.x, b.z]).collect();
    let main = T::HALF[T::AVENUE as usize].min(T::HALF[T::OLD as usize]);
    for f in &feet {
        let wall = walls.contains(&[f.0, f.1]);
        let mut bad = 0.0f64;
        for q in rim(f.0, f.1, f.2, f.3, f.4) {
            let k = key(q);
            for i in k.0 - 1..=k.0 + 1 {
                for j in k.1 - 1..=k.1 + 1 {
                    for (a, b, h) in st.get(&(i, j)).into_iter().flatten().filter(|x| !wall || x.2 >= main) {
                        bad = bad.max(h - T::seg_dist(q, *a, *b));
                    }
                }
            }
        }
        if bad > 0.8 {
            over += 1;
            let s = t.streets.iter().enumerate().min_by(|x, y| T::line_dist([f.0, f.1], &x.1.p).total_cmp(&T::line_dist([f.0, f.1], &y.1.p))).unwrap();
            println!("[{tag}] はみ出し {bad:.1} m {f:.0?} 通り {} 格 {} {:.0?} {:.0?} 点 {}", s.0, s.1.rank, s.1.p[0], s.1.p[s.1.p.len() - 1], s.1.p.len());
        }
        worst = worst.max(bad);
    }
    println!("[{tag}] 車道に 0.8 m 以上はみ出す建物 {over}（最大 {worst:.1} m）");
    assert!(over == 0, "建物が車道にはみ出さない（{over}・{worst:.1} m）");
    let mut hash: std::collections::HashMap<(i64, i64), Vec<usize>> = Default::default();
    for (i, f) in feet.iter().enumerate() {
        hash.entry(key([f.0, f.1])).or_default().push(i);
    }
    let inside = |q: T::P2, f: &(f64, f64, f64, f64, f64), m: f64| {
        let (dx, dz) = (q[0] - f.0, q[1] - f.1);
        let (s, c) = f.4.sin_cos();
        (dx * c - dz * s).abs() < f.2 / 2.0 - m && (dx * s + dz * c).abs() < f.3 / 2.0 - m
    };
    let mut lap = 0;
    for (i, f) in feet.iter().enumerate() {
        let k = key([f.0, f.1]);
        let rm = rim(f.0, f.1, f.2, f.3, f.4);
        for a in k.0 - 2..=k.0 + 2 {
            for b in k.1 - 2..=k.1 + 2 {
                for &j in hash.get(&(a, b)).into_iter().flatten() {
                    lap += (i != j && rm.iter().any(|q| inside(*q, &feet[j], 1.0))) as usize;
                }
            }
        }
    }
    println!("[{tag}] 重なる建物 {lap}");
    assert!(lap == 0, "建物が重ならない（{lap}）");

    // 近くに置く構築物の数（どこに立っても）とブロックの数
    let vox: Vec<usize> = bs.iter().map(|b| build::realize(b, site, pl).map_or(0, |v| v.0.len())).collect();
    let (mut most, mut mv) = (0, 0);
    for x in -4..=4 {
        for z in -4..=4 {
            let q = [x as f64 * 240.0, z as f64 * 240.0];
            let near: Vec<usize> = (0..bs.len()).filter(|&i| T::dist([bs[i].x, bs[i].z], q) < near_b(bs[i])).collect();
            most = most.max(near.len());
            mv = mv.max(near.iter().map(|&i| vox[i]).sum());
        }
    }
    println!("[{tag}] 近くに置く構築物 最大 {most}・ブロック 最大 {mv}（全部で {}）", vox.iter().sum::<usize>());
    assert!(most <= 250, "近くの構築物が多すぎない（{most}）");
    // 急な通り（10% より急な所の割合）
    let (mut steep, mut sum) = (0.0, 0.0);
    for s in &t.streets {
        for w in T::resample(&s.p, 20.0).windows(2) {
            let l = T::dist(w[0], w[1]);
            sum += l;
            if (t.relief.height(w[0]) - t.relief.height(w[1])).abs() > 0.1 * l {
                steep += l;
            }
        }
    }
    println!("[{tag}] 通り {:.0} km・10% より急 {:.1}%", sum / 1000.0, 100.0 * steep / sum);
}

fn dump(out: &str, t: &T::Town, feet: &[(f64, f64, f64, f64, f64)], hs: &[f64], plan: &P::Plan, site: &P::Site, r: f64) {
    let flat = |q: V3| { let k = r / v3::dot(q, site.d); [k * v3::dot(q, site.f[0]), k * v3::dot(q, site.f[2])] };
    let near = |p: Vec<V3>| -> Vec<T::P2> { p.into_iter().filter(|q| P::angdist(*q, site.d, r) < site.r + 400.0).map(flat).collect() };
    let v = json!({
        "streets": t.streets.iter().map(|s| json!([s.p, s.rank])).collect::<Vec<_>>(),
        "blocks": t.blocks.iter().map(|b| json!([b.poly.v, format!("{:?}", b.zone)])).collect::<Vec<_>>(),
        "lots": t.lots.iter().map(|l| json!([l.poly.v, format!("{:?}", l.zone)])).collect::<Vec<_>>(),
        "feet": feet.iter().zip(hs).map(|(f, h)| [f.0, f.1, f.2, f.3, f.4, *h]).collect::<Vec<_>>(),
        "wet": (0..12100).map(|k| [(k / 110) as f64 * 20.0 - 1090.0, (k % 110) as f64 * 20.0 - 1090.0]).filter(|q| t.relief.wet(*q)).collect::<Vec<_>>(),
        "h": (0..56).map(|i| (0..56).map(|k| t.relief.height([i as f64 * 40.0 - 1100.0, k as f64 * 40.0 - 1100.0])).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "lines": plan.lines.iter().map(|l| near(np::units(&l.p))).collect::<Vec<_>>(),
        "roads": plan.roads.iter().filter(|x| x.id.starts_with('R')).map(|x| near(x.d.clone())).collect::<Vec<_>>(),
        "access": plan.access.iter().map(|x| near(x.p.clone())).collect::<Vec<_>>(),
        "bridges": plan.roads.iter().flat_map(|x| &x.bridges).map(|b| near(np::units(&b.p))).collect::<Vec<_>>(),
        "centers": t.centers,
    });
    std::fs::write(out, v.to_string()).unwrap();
}

#[test]
fn earth_seed3() {
    check("earth3", "earth", None);
}

#[test]
fn earth_seed7() {
    check("earth7", "earth", Some(7));
}

#[test]
fn earth_seed99() {
    check("earth99", "earth", Some(99));
}

#[test]
fn earth_seed12345() {
    check("earth12345", "earth", Some(12345));
}
