//! 旅の動画（movies/travel）の下見：シード値の世界の、町・大都市・線路・フェリー・名所を書き出す。
//! `cargo run --release --example travel_scout -- ワールドのフォルダ シード値`
use alpedia::core::world::World;
use alpedia::util::v3;
use alpedia::util::{Dict, Val};
use serde_json::json;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let seed: i64 = a[2].parse().unwrap();
    alpedia::util::log::setup("WARN", false);
    let mut s: Dict = alpedia::core::world::default_settings();
    s.insert("name".into(), json!("travel"));
    s.insert("format".into(), json!(3));
    s.insert("mode".into(), json!("creative"));
    s.insert("towns".into(), json!(true));
    s.insert("full_rigid".into(), json!(true));
    s.insert("seed".into(), json!(seed));
    s.insert("planets".into(), Val::Array(alpedia::core::world::default_bodies("earth", true, false)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("world.json"), Val::Object(s).to_string()).unwrap();
    std::fs::write(dir.join("mods.json"), json!({"enabled": ["skinmodel(dummy)", "soredemo_cast", "cute_motions"]}).to_string()).unwrap();
    let mut w = match World::load_dir("travel", dir, alpedia::util::config::defaults(), None) {
        Ok(w) => w,
        Err(e) => panic!("{:?}", e.errors),
    };
    for _ in 0..240 {
        w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]);
        if w.mega().map_or(false, |m| m.plan.is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    println!("# seed {seed} 出現 {:.0?}", w.player().pos);
    let pl = &w.planets[0];
    let alt = |d: v3::V3| pl.surface_radius(&[d])[0] - pl.radius;
    for f in pl.landmarks() {
        println!("名所 {} r={:.0} d=[{:.4},{:.4},{:.4}] alt={:.0}", f.name, f.radius, f.dir[0], f.dir[1], f.dir[2], alt(f.dir));
    }
    for c in &w.city().unwrap().cities.cities {
        if c.host != 0 { continue; }
        let d = v3::unit(v3::sub(c.x, pl.center));
        println!("町 {} {} {} d=[{:.4},{:.4},{:.4}] alt={:.0}", c.id, c.stype, c.name, d[0], d[1], d[2], alt(d));
    }
    let m = w.mega().unwrap();
    let Some(p) = m.plan() else { println!("計画なし"); return };
    for s in &p.sites {
        println!("大 {} {} {} r={:.0} d=[{:.4},{:.4},{:.4}]", s.id, s.kind, s.name, s.r, s.d[0], s.d[1], s.d[2]);
    }
    for (i, l) in p.lines.iter().enumerate() {
        let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
        for k in &l.kinds { *kinds.entry(k.to_string()).or_default() += 1; }
        let st: Vec<String> = l.stations.iter().map(|s| format!("{}<{}>@{:.0}", s.name, s.node, s.s)).collect();
        println!("線 {i} {} {} tier{} {:.0}m long={} {:?} :: {}", l.id, l.name, l.tier, m.route_tracks[i].len, m.is_long(i), kinds, st.join(" - "));
    }
    for (i, f) in p.ferries.iter().enumerate() {
        let len: f64 = f.p.windows(2).map(|q| v3::dist(q[0], q[1])).sum();
        println!("船 {i} {} {} → {} {:.0}m wide={}", f.name, f.a, f.b, len, f.wide);
    }
    for f in &p.ports { println!("港 {} {} d=[{:.4},{:.4},{:.4}]", f.id, f.name, f.d[0], f.d[1], f.d[2]); }
}
