//! 段階 6：村の形・バイパス・高速道路・地名・年表（X-49）。
use std::cell::RefCell;
use std::rc::Rc;

use alpedia::core::hooks::AddonRef;
use alpedia::core::world::{self, World};
use alpedia::mods::city::{settlements, CityAddon};
use alpedia::mods::megalopolis::{build, np, plan as P, MegaAddon};
use alpedia::mods::region::{chronicle, cross, streets, trunk, Role};
use alpedia::util::{v3, Val};
use serde_json::json;

type V3 = [f64; 3];

fn load(tag: &str, planet: &str, seed: Option<i64>) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_history_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    if let Some(v) = seed {
        s.insert("seed".into(), json!(v));
    }
    s.insert("planets".into(), Val::Array(world::default_bodies(planet, true, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    if planet == "earth" {
        alpedia::util::val::write_json(&d.join("mods.json"), &json!({"enabled": ["earth"]})).unwrap();
    }
    let addons: Vec<AddonRef> = vec![Rc::new(RefCell::new(CityAddon::new())), Rc::new(RefCell::new(MegaAddon::new()))];
    let w = World::load_dir("t", d.clone(), alpedia::util::config::defaults(), Some(addons)).unwrap_or_else(|e| panic!("{:?}", e.errors));
    let _ = std::fs::remove_dir_all(&d);
    w
}

fn check(tag: &str, planet: &str, seed: Option<i64>) {
    let mut w = load(tag, planet, seed);

    // どの町・大都市にも年表が 3 つ以上あり、地図の説明にも出る
    let places: Vec<(String, String)> = {
        let c = w.addon_ref::<CityAddon>("city").unwrap();
        let m = w.addon_ref::<MegaAddon>("megalopolis").unwrap();
        let mut v = vec![];
        for x in c.cities.cities.iter().filter(|x| x.kind != "wreck") {
            let e = chronicle::of(&x.id, if x.stype.is_empty() { &x.kind } else { &x.stype }, x.origin, &m.links(&format!("t:{}", x.id)));
            assert!(e.len() >= 3, "{} の年表 {e:?}", x.name);
            assert!(e.windows(2).all(|p| p[0].ago >= p[1].ago), "古い順 {e:?}");
            assert_eq!(e[0].kind, chronicle::Kind::Found, "始まりから {} {e:?}", x.name);
            v.push((format!("city:{}", x.id), x.name.clone()));
        }
        for s in &m.plan().unwrap().sites {
            let e = chronicle::of_site(&s.id, s.kind, s.origin, &m.links(&s.id), s.dock.is_some());
            assert!(e.len() >= 3 && e.windows(2).all(|p| p[0].ago >= p[1].ago));
            v.push((format!("mega:{}", s.id), s.name.clone()));
        }
        v
    };
    let mut shown = 0;
    for (id, name) in &places {
        let l = w.map_detail(id);
        let n = l.iter().filter(|x| x.contains("年前：")).count();
        assert!(n >= 3, "{name} の地図の説明に年表が出る {l:?}");
        if shown < 5 || id.starts_with("mega:") {
            println!("[{tag}] {name}\n    {}", l.join("\n    "));
        }
        shown += 1;
    }

    let c = w.addon_ref::<CityAddon>("city").unwrap();
    let m = w.addon_ref::<MegaAddon>("megalopolis").unwrap();
    let plan = m.plan().unwrap();
    let pl = &w.planets[0];
    let r = pl.radius;
    // 名前の終わりは、できた理由と合う
    let mut ends: std::collections::BTreeMap<String, usize> = Default::default();
    let mut forms: std::collections::BTreeMap<String, usize> = Default::default();
    for x in c.cities.cities.iter() {
        let Some(o) = x.origin else { continue };
        if x.stype == "village" || x.stype.is_empty() {
            let e = chronicle::suffix(o);
            assert!(x.name.trim_end_matches(|c: char| c.is_ascii_digit()).ends_with(e), "{} は {e} で終わる", x.name);
            assert_eq!(e == "橋" || e == "渡", o.role == Role::Ferry);
            *ends.entry(e.into()).or_default() += 1;
        }
        if x.stype == "village" {
            // 家が重ならない
            let h: Vec<(f64, f64)> = x.blocks.iter().filter_map(|b| match &b.kind {
                alpedia::mods::city::types::BlockKind::Lazy { kind, x, z, .. } if kind == "house" => Some((*x, *z)),
                _ => None,
            }).collect();
            for i in 0..h.len() {
                for j in 0..i {
                    assert!((h[i].0 - h[j].0).abs().max((h[i].1 - h[j].1).abs()) > 9.0, "{} の家が重なる {:?} {:?}", x.name, h[i], h[j]);
                }
            }
            // 家の所には木が生えない（地面が塗ってある）
            let f = x.f.unwrap();
            let d: Vec<V3> = h.iter().map(|q| v3::unit(v3::sub(v3::add(x.x, v3::add(v3::scl(f[0], q.0), v3::scl(f[2], q.1))), w.planets[x.host].center))).collect();
            assert!(w.planets[x.host].shape_arc().pave_at(&d).iter().all(|p| p[3] > 0.5), "{} の家の下", x.name);
            *forms.entry(format!("家 {:02}", h.len())).or_default() += 1;
        }
    }
    println!("[{tag}] 名前の終わり {ends:?} 村の家の数 {forms:?}");
    let new = plan.lines.iter().flat_map(|l| &l.stations).filter(|s| s.name.starts_with("新")).count();
    println!("[{tag}] 「新〇〇」駅 {new}");

    // バイパス：大きい街の外を回り、外の街道か旧道の端につながる
    let towns: Vec<(V3, f64)> = c.cities.cities.iter().filter(|x| x.host == 0 && x.kind == "surface" && x.origin.is_some())
        .map(|x| (v3::unit(v3::sub(x.x, pl.center)), 34.0)).collect();
    let site = plan.sites.iter().find(|s| s.kind == "tokyo").unwrap();
    let by = plan.roads.iter().find(|x| x.id == format!("B{}", site.id));
    match by {
        Some(x) => {
            let near = |q: V3| plan.roads.iter().filter(|o| o.id != x.id && !o.id.starts_with('H')).flat_map(|o| &o.d).map(|p| P::angdist(*p, q, r)).fold(f64::INFINITY, f64::min);
            let (a, b) = (near(x.d[0]), near(x.d[x.d.len() - 1]));
            println!("[{tag}] バイパス {:.1} km 橋 {} 踏切 {} 端から道まで {a:.0}・{b:.0} m 町の中の点 {}", x.d.len() as f64 * 0.01, x.bridges.len(), x.cross.len(), trunk::touches(x, &towns, r));
            assert!(a < 12.0 && b < 12.0, "両端が道につながる");
            let t = site.town.as_ref().unwrap();
            let k = |q: V3| { let k = r / v3::dot(q, site.d); [k * v3::dot(q, site.f[0]), k * v3::dot(q, site.f[2])] };
            let inside = x.d.iter().filter(|q| t.blocks.iter().any(|b| b.poly.contains(k(**q)))).count();
            assert!(inside as f64 <= 0.12 * x.d.len() as f64, "街の外を回る（中の点 {inside} / {}）", x.d.len());
        }
        None => println!("[{tag}] バイパス無し"),
    }

    // 高速道路：坂 5% まで、線路と道をまたぐ
    println!("[{tag}] 高速道路 {:?}", plan.highways.iter().map(|h| (&h.1, plan.roads[h.0].d.len() / 100)).collect::<Vec<_>>());
    let rails = cross::Rails::new(&plan.lines, r);
    for h in &plan.highways {
        let x = &plan.roads[h.0];
        let y = trunk::deck(pl, x);
        let s = np::cumarc(&x.d, r);
        let n = y.len();
        let mut worst = 0.0f64;
        for i in 1..n {
            let end = s[i].min(s[n - 1] - s[i - 1]);
            let g = (y[i] - y[i - 1]).abs() / (s[i] - s[i - 1]).max(1.0);
            if end > trunk::RAMP_END + 60.0 {
                worst = worst.max(g);
            }
        }
        let (g, _) = P::ground(pl, &x.d);
        let up = (0..n).filter(|&i| y[i] > g[i] + 0.4).count();
        println!("[{tag}] {} {:.1} km 高架 {:.0}% いちばん高い所 {:.0} m 坂 {:.1}% 町の中の点 {}", h.1, s[n - 1] / 1000.0, 100.0 * up as f64 / n as f64,
                 (0..n).map(|i| y[i] - g[i]).fold(0.0, f64::max), 100.0 * worst, trunk::touches(x, &towns, r));
        // 地面を塗る所は、地面と路面が DECK まで食い違う
        assert!(worst < trunk::GRADE + trunk::DECK / 10.0 + 0.003, "坂がゆるい（{worst:.3}）");
        assert!(y.iter().zip(&g).all(|(y, g)| y >= &(g - 0.01)), "地面にもぐらない");
        for q in [x.d[0], x.d[n - 1]] {
            let d = plan.roads.iter().filter(|o| o.id != x.id && !o.id.starts_with('H')).flat_map(|o| &o.d).map(|p| P::angdist(*p, q, r)).fold(f64::INFINITY, f64::min);
            assert!(d < 12.0, "端がふつうの道につながる（{d:.0} m）");
        }
        // 線路との交わり：上か下に離れている
        for i in 0..n - 1 {
            for (l, j) in rails.around(x.d[i]) {
                let ln = &plan.lines[l as usize];
                let mid = np::unit(np::lerp(ln.u[j as usize], ln.u[j as usize + 1], 0.5));
                if P::angdist(mid, x.d[i], r) < 6.0 {
                    let top = v3::norm(ln.p[j as usize]);
                    let tunnel = ln.kinds[j as usize] == alpedia::mods::megalopolis::transit::TUNNEL;
                    assert!(tunnel || y[i] > top + cross::OVER - 1.2 || y[i] < top - 4.0, "{} が線路に当たる（{:.1} m）", h.1, y[i] - top);
                }
            }
        }
    }
    // 碑
    let st: Vec<&P::Building> = plan.buildings.iter().filter(|b| b.style == "stone").collect();
    println!("[{tag}] 碑 {:?}", st.iter().map(|b| b.text.replace('\n', " ")).collect::<Vec<_>>());
    for b in &st {
        let s = plan.sites.iter().find(|s| s.id == b.site).unwrap();
        assert!(!b.text.is_empty() && build::realize(b, s, pl).is_some());
        let t = s.town.as_ref().unwrap();
        assert!(t.streets.iter().all(|x| streets::line_dist([b.x, b.z], &x.p) > streets::HALF[x.rank as usize] + 0.5), "碑が車道に無い");
    }
    if let Ok(out) = std::env::var("ALPEDIA_HISTORY_OUT") {
        let near = |p: &[V3]| p.iter().step_by(2).map(|q| { let q = v3::scl(*q, 1.0); [q[0], q[1], q[2]] }).collect::<Vec<_>>();
        let v = json!({
            "r": r, "center": site.d, "f": site.f,
            "roads": plan.roads.iter().map(|x| json!([x.id, near(&x.d)])).collect::<Vec<_>>(),
            "lines": plan.lines.iter().map(|l| near(&np::units(&l.p))).collect::<Vec<_>>(),
            "sites": plan.sites.iter().map(|s| json!([s.name, s.d, s.r])).collect::<Vec<_>>(),
            "towns": c.cities.cities.iter().filter(|x| x.host == 0 && x.kind == "surface").map(|x| json!([x.name, v3::unit(v3::sub(x.x, pl.center)), x.stype])).collect::<Vec<_>>(),
        });
        std::fs::write(format!("{out}{tag}.json"), v.to_string()).unwrap();
    }
    let _ = settlements::MIN_SEP;
}

#[test]
fn gaia() {
    check("gaia", "gaia", None);
}

#[test]
fn gaia7() {
    check("gaia7", "gaia", Some(7));
}

#[test]
fn terra() {
    check("terra", "terra", None);
}

#[test]
fn earth() {
    check("earth", "earth", Some(12345));
}
