//! ムービーを 1 本読み解いて、t=1 秒と t=5 秒の絵を PNG に保存し、絵と音の長さを出す（見た目の確かめ）。
//! `cargo run --example movie_shot -- [動画.mp4] [出力のフォルダ]`
use std::path::PathBuf;

use alpedia::media::{decode_audio, VideoStream};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "../../mods/story/movies/01_prologue.mp4".into()));
    let out = PathBuf::from(args.get(2).cloned().unwrap_or_else(|| ".".into()));
    let t0 = std::time::Instant::now();
    let pcm = match decode_audio(&path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("音：{e}");
            None
        }
    };
    let ta = t0.elapsed().as_secs_f64();
    match &pcm {
        Some(p) => println!("音：{:.3} 秒（{} ch・{} Hz・読み解き {:.2} 秒）", p.duration(), p.channels, p.rate, ta),
        None => println!("音：なし"),
    }
    let mut vs = match VideoStream::open(&path, 1280, 4) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("絵：{e}");
            std::process::exit(1);
        }
    };
    println!("絵：{}x{} → {}x{}・長さ {:.3} 秒", vs.src_width, vs.src_height, vs.width, vs.height, vs.duration);
    let t1 = std::time::Instant::now();
    let mut n = 0usize;
    let mut last_pts = 0.0;
    let mut prev = -1.0;
    let mut out_of_order = 0;
    let mut want = vec![1.0, 5.0];
    while let Some(f) = vs.next_blocking() {
        n += 1;
        if f.pts < prev {
            out_of_order += 1;
        }
        prev = f.pts;
        last_pts = f.pts;
        if let Some(&w) = want.first() {
            if f.pts >= w - 1e-6 {
                let p = out.join(format!("movie_t{w:.0}.png"));
                let img = image::RgbaImage::from_raw(vs.width, vs.height, f.rgba).expect("大きさ");
                img.save(&p).expect("PNG を書けません");
                println!("保存：{}（pts {:.3}）", p.display(), f.pts);
                want.remove(0);
            }
        }
    }
    if let Some(e) = &vs.error {
        println!("絵のエラー：{e}");
    }
    let tv = t1.elapsed().as_secs_f64();
    println!("絵：{n} 枚・最後の pts {last_pts:.3}・順が逆 {out_of_order}・読み解き {tv:.2} 秒（{:.0} 枚/秒）", n as f64 / tv.max(1e-9));
}
