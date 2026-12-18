//! Alpedia の入り口。
//!
//! `alpedia`：メニューから始める。`alpedia --world <名前>`：そのワールドをすぐ開く。
fn main() {
    let args: Vec<String> = std::env::args().collect();
    alpedia::util::log::setup("info", true);
    log::info!(target: "main", "alpedia {}", env!("CARGO_PKG_VERSION"));
    let world = args.iter().position(|a| a == "--world").and_then(|i| args.get(i + 1)).cloned();
    let cfg = alpedia::util::config::load();
    if let Err(e) = alpedia::client::run(cfg, world) {
        log::error!(target: "main", "{e}");
        eprintln!("{e}");
        std::process::exit(1);
    }
}
