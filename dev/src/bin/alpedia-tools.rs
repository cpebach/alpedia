//! 道具（効果音・草木の絵・滝の絵・配布用のパッケージ）。`alpedia-tools <道具> [引数]`

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(name) = args.first() else {
        eprintln!("使い方：alpedia-tools <道具> [引数]");
        for (n, help, _) in alpedia::tools::TOOLS {
            eprintln!("  {n:<22} {help}");
        }
        std::process::exit(2);
    };
    if let Err(e) = alpedia::tools::run(name, &args[1..]) {
        eprintln!("エラー：{e}");
        std::process::exit(1);
    }
}
