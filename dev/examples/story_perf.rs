//! ストーリーの章ごとに、ワールドの 1 ティックの重さを測る（画面なし）。
//! `cargo run --release --example story_perf -- [章,章,…] [秒] [ワールドのフォルダ]`（フォルダを渡すと、その写しを章を動かさずに
//! 測る。章の並びは測る回数になる）：平均・遅い方から 5 %・最大 ms と、起きている構築物。
//! 巻は環境変数 ALPEDIA_STORY（story ＝ vol.1（既定）・story2 ＝ vol.2・story3 ＝ vol.3）。
use alpedia::core::newworld;
use alpedia::core::world::World;
use alpedia::util::paths;
use serde_json::json;

fn copy_dir(a: &std::path::Path, b: &std::path::Path) {
    std::fs::create_dir_all(b).expect("フォルダを作れる");
    for e in std::fs::read_dir(a).expect("フォルダを読める").flatten() {
        let q = b.join(e.file_name());
        if e.path().is_dir() { copy_dir(&e.path(), &q) } else { std::fs::copy(e.path(), q).map(|_| ()).expect("写せる") }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let chs: Vec<i64> = a.get(1).map_or("0,1,2,3,4,5,6,7,8".into(), |s| s.clone()).split(',').filter_map(|x| x.parse().ok()).collect();
    let sec: f64 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(4.0);
    alpedia::util::log::setup("warn", false);
    let vol = std::env::var("ALPEDIA_STORY").unwrap_or_else(|_| "story".into());
    let name = format!("t_perf_{}", std::process::id());
    match a.get(3) {
        Some(d) => copy_dir(std::path::Path::new(d), &paths::world_dir(&name)),
        None => newworld::create_world(&name, &[vol.clone()], None, "earth").map(|_| ()).expect("ワールドを作れる"),
    }
    let mut w = World::load(&name, alpedia::util::config::defaults()).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors));
    for ch in chs {
        if a.get(3).is_none() {
            w.call_addon(&vol, "jump", &[json!(ch)]);
        }
        for _ in 0..90 {
            w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]);
        }
        let mut t: Vec<f64> = (0..(sec * 60.0) as usize).map(|_| {
            let t0 = std::time::Instant::now();
            w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]);
            t0.elapsed().as_secs_f64() * 1e3
        }).collect();
        let mean = t.iter().sum::<f64>() / t.len() as f64;
        t.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("章 {ch}: 平均 {mean:.2} ms・95% {:.2} ms・最大 {:.2} ms・構築物 {}", t[t.len() * 95 / 100], t[t.len() - 1], w.constructs.len());
        // 保存の重さ（中身を集める・文字にする）
        let t0 = std::time::Instant::now();
        let snap = w.snapshot(true);
        let a = t0.elapsed().as_secs_f64() * 1e3;
        let n: usize = snap.iter().map(|(_, v)| v.to_string().len()).sum();
        println!("    保存：集める {a:.0} ms・文字にする {:.0} ms・{} KB", t0.elapsed().as_secs_f64() * 1e3 - a, n / 1024);
        let me = w.player().pos;
        for c in w.constructs.values() {
            if !c.asleep && !c.is_static() && !c.anchored() {
                println!("    起きている {}（{} ブロック・{:?}・{:.0} m）", c.name, c.n(), c.mode, alpedia::util::v3::dist(c.center_of_mass(), me));
            }
        }
    }
    let _ = std::fs::remove_dir_all(paths::world_dir(&name));
}
