//! Windows の実行ファイルにアイコンと版の情報を入れる（assets/windows/alpedia.rc）。

fn main() {
    println!("cargo:rerun-if-changed=assets/windows/alpedia.rc");
    println!("cargo:rerun-if-changed=assets/windows/alpedia.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/windows/alpedia.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
