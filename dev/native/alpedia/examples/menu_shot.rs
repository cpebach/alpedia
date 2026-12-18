//! メニューを 2 秒ほど開いて、画面を PNG に撮る（見た目の確かめ）。
//! `cargo run --example menu_shot -- [出力.png] [ページ]`。ページ：main（既定）・new・settings・multi・mods
use alpedia::client::app::App;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "menu_shot.png".into());
    let page = args.get(2).cloned().unwrap_or_else(|| "main".into());
    alpedia::util::log::setup("info", false);
    let cfg = alpedia::util::config::load();
    let mut app = match App::new(cfg) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    app.open_menu(None);
    if page != "main" {
        app.goto_page(&page);
    }
    let t0 = std::time::Instant::now();
    let mut shot = false;
    while app.frame() {
        let t = t0.elapsed().as_secs_f64();
        if t > 2.0 && !shot {
            app.ctx.gfx.screenshot(&out);
            shot = true;
        }
        if t > 2.5 {
            break;
        }
    }
    println!("撮りました: {out}");
}
