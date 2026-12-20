//! Alpedia の入り口。
//!
//!     alpedia [--world 名前] [--new]                    画面で遊ぶ（メニューから。--world でそのワールドをすぐ開く）
//!     alpedia --join IP[:ポート]                          LAN で公開中のワールドにすぐ参加する
//!     alpedia --headless --steps N [--world 名前] [--new]  画面なしでワールドを N ティック進める（動作の確かめ）

use alpedia::core::world::World;
use alpedia::util::{config, log as alog, paths, ValExt};

struct Args {
    headless: bool,
    steps: i64,
    world: Option<String>,
    new: bool,
    join: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args { headless: false, steps: 600, world: None, new: false, join: None };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--headless" => a.headless = true,
            "--new" => a.new = true,
            "--join" => a.join = Some(it.next().ok_or("--join の後にホストの IP（IP:ポート）を書いてください")?),
            "--steps" => a.steps = it.next().and_then(|v| v.parse().ok()).ok_or("--steps の後に数を書いてください")?,
            "--world" => a.world = Some(it.next().ok_or("--world の後にワールドの名前を書いてください")?),
            "-h" | "--help" => {
                println!("使い方: alpedia [--headless --steps N] [--world 名前] [--new] [--join IP[:ポート]]");
                std::process::exit(0);
            }
            s => return Err(format!("知らない引数です: {s}")),
        }
    }
    Ok(a)
}

/// 画面なしでワールドを読み込んで steps ティック進める（元の app_run_headless）
fn run_headless(name: &str, new: bool, steps: i64, cfg: serde_json::Value) -> Result<(), String> {
    if !paths::world_dir(name).join("world.json").exists() && !new {
        log::info!(target: "headless", "ワールド '{name}' が無いので新しく作ります");
    }
    alpedia::core::newworld::prepare_world(name, new)?;
    let mut w = World::load(name, cfg.clone()).map_err(|e| e.to_string())?;
    let rate = cfg.get("physics").map_or(60.0, |p| p.f("tick_rate", 60.0)).max(1.0);
    let dt = 1.0 / rate;
    let t0 = std::time::Instant::now();
    for k in 0..steps {
        w.step(dt, [0.0; 3], false, [0.0; 3]);
        if k % 120 == 0 {
            let nv: usize = w.constructs.values().map(|c| c.pos.len()).sum();
            log::info!(target: "headless", "t={:.1}s 構築物 {} 頂点 {nv}", w.time, w.constructs.len());
        }
    }
    let el = t0.elapsed().as_secs_f64();
    log::info!(target: "headless", "{steps} ステップ {el:.2} 秒（1ステップ {:.1} ms）", el / steps.max(1) as f64 * 1000.0);
    // 元と同じ：構築物ごとに (名前, ボクセルの数, 速さ, 重心)
    for c in w.constructs.values() {
        let v = c.velocity();
        let com = c.center_of_mass();
        let r1 = |x: f64| (x * 10.0).round_ties_even() / 10.0;
        log::info!(target: "headless", "  {}: ボクセル {}, 速度 {:.2} m/s, 位置 [{:?}, {:?}, {:?}]", c.name, c.n(), alpedia::util::v3::norm(v),
            r1(com[0]), r1(com[1]), r1(com[2]));
    }
    let p = w.local_player();
    log::info!(target: "headless", "  プレイヤー: 位置 [{:.1}, {:.1}, {:.1}] 地面 {}", p.pos[0], p.pos[1], p.pos[2], p.on_ground);
    Ok(())
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    paths::ensure_dirs();
    let cfg = config::load();
    alog::setup(cfg.s("log_level", "INFO"), true);
    if !args.headless {
        log::info!(target: "main", "alpedia {}", env!("CARGO_PKG_VERSION"));
        if args.new {
            if let Some(w) = &args.world {
                if let Err(e) = alpedia::core::newworld::prepare_world(w, true) {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        if let Err(e) = alpedia::client::app::run_with(cfg, args.world.clone(), args.join.clone()) {
            log::error!(target: "main", "{e}");
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let name = args.world.clone().unwrap_or_else(|| {
        cfg.get("game").map(|g| g.s("default_world", "scenario").to_string()).unwrap_or_else(|| "scenario".into())
    });
    if !paths::valid_world_name(&name) {
        eprintln!("ワールドの名前が正しくありません: {name}");
        std::process::exit(2);
    }
    log::info!(target: "headless", "Alpedia 起動: ワールド '{name}'（ヘッドレス）");
    if let Err(e) = run_headless(&name, args.new, args.steps, cfg) {
        log::error!(target: "headless", "{e}");
        eprintln!("{e}");
        std::process::exit(1);
    }
}
