//! X-52：大都市圏の計画をワールドの cache/ に覚えておき、同じ条件なら読むだけにする

use std::path::Path;

use alpedia::core::world::{self, World};
use alpedia::land::megalopolis::store;
use alpedia::util::Val;
use serde_json::json;

fn load(d: &Path) -> World {
    World::load_dir("t", d.to_path_buf(), alpedia::util::config::defaults(), None).unwrap_or_else(|e| panic!("{:?}", e.errors))
}

fn text(w: &World) -> String {
    serde_json::to_string(w.mega().unwrap().plan().unwrap()).unwrap()
}

#[test]
fn plan_is_kept_and_remade() {
    let d = std::env::temp_dir().join(format!("alpedia_plan_cache_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("planets".into(), Val::Array(world::default_bodies("earth", false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();

    let a = load(&d);
    let f = d.join("cache").join("plan.json.gz");
    let t0 = std::fs::metadata(&f).expect("計画を覚える").modified().unwrap();
    let first = text(&a);
    let b = load(&d);
    assert_eq!(std::fs::metadata(&f).unwrap().modified().unwrap(), t0, "2 回目は作り直さない");
    assert!(first == text(&b), "読んだ計画は、作った計画とまったく同じ");

    // 条件（ここでは町の並び）が違えば作り直す。壊れたファイルでも作り直す
    let plan = b.mega().unwrap().plan().unwrap().clone();
    let pl = &b.planets[0];
    let mut made = 0;
    let _ = store::plan(&d, pl, &[], || { made += 1; plan.clone() });
    assert_eq!(made, 1, "町が違えば作り直す");
    let _ = store::plan(&d, pl, &[], || { made += 1; plan.clone() });
    assert_eq!(made, 1, "同じ条件なら読む");
    std::fs::write(&f, b"broken").unwrap();
    let _ = store::plan(&d, pl, &[], || { made += 1; plan.clone() });
    assert_eq!(made, 2, "壊れていれば作り直す");
    let _ = std::fs::remove_dir_all(&d);
}
