//! ストーリーの章を開いて、画面を何枚か PNG に撮る（セリフの欄・章の文字カット・ムービーの見た目の確かめ）。
//! `cargo run --example story_shot -- <章の番号 0〜> <出力の頭> [秒,秒,…] [choice]`
//! 巻は環境変数 ALPEDIA_STORY（story ＝ vol.1（既定）・story2 ＝ vol.2・story3 ＝ vol.3）。
//! 章 0 は始めから（ムービーが流れる。環境変数 ALPEDIA_AUTOKEYS="40:escape" で飛ばせる）。
//! 確かめ用のワールドを作り、終わったら消す。choice：終章の前の選ぶ画面を出す（章の番号はロボットの章）。
use alpedia::client::app::App;
use alpedia::core::newworld;
use alpedia::core::world::World;
use alpedia::util::paths;
use serde_json::{json, Value};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ch: i64 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(1);
    let out = a.get(2).cloned().unwrap_or_else(|| "story".into());
    let mut at: Vec<f64> = a.get(3).map_or("0.6,4,12".into(), |s| s.clone()).split(',').filter_map(|x| x.parse().ok()).collect();
    let vol = std::env::var("ALPEDIA_STORY").unwrap_or_else(|_| "story".into());
    alpedia::util::log::setup("info", false);
    let cfg = alpedia::util::config::load();
    let name = format!("t_shot_{}", std::process::id());
    let dir = paths::world_dir(&name);
    newworld::create_world(&name, &[vol.clone()], None, "earth").expect("ワールドを作れる");
    {
        let mut w = World::load(&name, cfg.clone()).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors));
        if ch > 0 {
            w.call_addon(&vol, "jump", &[json!(ch)]);
        }
        w.save();
    }
    if a.get(4).map_or(false, |x| x == "choice") {
        let p = dir.join("world.json");
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        v["story"]["goals"]["clash"] = json!(true);
        std::fs::write(&p, v.to_string()).unwrap();
    }
    alpedia::client::app::set_world_opener(alpedia::client::play::open_world);
    let mut app = App::new(cfg).expect("窓を開ける");
    app.play(&name);
    let (t0, mut k) = (std::time::Instant::now(), 0);
    while !at.is_empty() {
        if t0.elapsed().as_secs_f64() > at[0] {
            let p = format!("{out}_{ch}_{k}.png");
            app.ctx.gfx.screenshot(&p);
            println!("{p}");
            at.remove(0);
            k += 1;
        }
        if !app.frame() {
            break;
        }
    }
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}
