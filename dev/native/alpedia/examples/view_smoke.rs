//! 画面（alpedia::view）の試し：窓を開き、色の四角・テクスチャの四角・立体の板・文字を 2 秒ほど描いて終わる（音は鳴らさない）。
//! cargo run --example view_smoke

use std::time::{Duration, Instant};

use alpedia::view::View;

/// 四角 1 枚の頂点（12 個ずつ）と三角形。z=0 の面、中心 (cx, cy)、幅・高さ、色
fn quad(cx: f32, cy: f32, w: f32, h: f32, col: [f32; 4]) -> (Vec<f32>, Vec<u32>) {
    let (x0, y0, x1, y1) = (cx - w * 0.5, cy - h * 0.5, cx + w * 0.5, cy + h * 0.5);
    let mut v = Vec::new();
    for (x, y, u, t) in [(x0, y0, 0.0, 0.0), (x1, y0, 1.0, 0.0), (x1, y1, 1.0, 1.0), (x0, y1, 0.0, 1.0)] {
        v.extend_from_slice(&[x, y, 0.0, 0.0, 0.0, 1.0, col[0], col[1], col[2], col[3], u, t]);
    }
    (v, vec![0, 1, 2, 0, 2, 3])
}

fn main() {
    let mut view = match View::new(960, 540, "alpedia view_smoke", true, true) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("窓を開けません: {e}");
            std::process::exit(1);
        }
    };
    view.set_clear(0.2, 0.3, 0.45);

    // 市松模様のテクスチャ（RGBA・上の行から）
    let n = 64u32;
    let mut px = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let on = ((x / 8) + (y / 8)) % 2 == 0;
            px.extend_from_slice(if on { &[250, 200, 60, 255] } else { &[40, 90, 200, 255] });
        }
    }
    let tex = view.tex_rgba(n, n, &px, true).expect("テクスチャ");

    // 画面の上（overlay）：色の四角とテクスチャの四角
    let ui = view.node_new(View::ROOT).unwrap();
    let m1 = view.mesh_new(ui).unwrap();
    let (v, t) = quad(-0.5, 0.2, 0.3, 0.3, [1.0, 0.3, 0.3, 1.0]);
    view.mesh_set(m1, &v, Some(&t)).unwrap();
    view.mesh_overlay(m1, true).unwrap();
    let m2 = view.mesh_new(ui).unwrap();
    let (v, t) = quad(-0.1, 0.2, 0.3, 0.3, [1.0, 1.0, 1.0, 1.0]);
    view.mesh_set(m2, &v, Some(&t)).unwrap();
    view.mesh_tex(m2, 0, Some(tex)).unwrap();
    view.mesh_overlay(m2, true).unwrap();

    // 立体：回る板（テクスチャつき・半透明の板）
    let spin = view.node_new(View::ROOT).unwrap();
    let m3 = view.mesh_new(spin).unwrap();
    let (v, t) = quad(0.0, 0.0, 2.0, 2.0, [1.0, 1.0, 1.0, 1.0]);
    view.mesh_set(m3, &v, Some(&t)).unwrap();
    view.mesh_tex(m3, 0, Some(tex)).unwrap();
    let glass = view.node_new(View::ROOT).unwrap();
    view.node_pos(glass, 1.0, 0.5, -1.0).unwrap();
    let m4 = view.mesh_new(glass).unwrap();
    let (v, t) = quad(0.0, 0.0, 1.5, 1.0, [0.3, 1.0, 0.5, 0.5]);
    view.mesh_set(m4, &v, Some(&t)).unwrap();
    view.mesh_props(m4, true, false, true, 0, 1).unwrap();

    // 文字（Windows のフォント。無ければ文字は描かない）
    let fonts = ["C:/Windows/Fonts/meiryo.ttc", "C:/Windows/Fonts/msgothic.ttc", "C:/Windows/Fonts/arial.ttf",
                 "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"];
    let font_ok = fonts.iter().any(|f| view.font_load(f, 0, 40.0).is_ok());
    if font_ok {
        let tn = view.node_new(View::ROOT).unwrap();
        view.node_pos(tn, -0.8, -0.1, 0.0).unwrap();
        let tm = view.mesh_new(tn).unwrap();
        let (w, h) = view.text_mesh(tm, "Alpedia の画面（Rust）\nview_smoke", 0.08, [1.0, 1.0, 1.0, 1.0], 0.0, 0, 1.25).unwrap();
        view.mesh_overlay(tm, true).unwrap();
        println!("文字の大きさ: {w:.3} x {h:.3}");
    } else {
        println!("フォントが見つからないので文字は描きません");
    }

    let t0 = Instant::now();
    let mut frames = 0u32;
    let mut drawn = 0usize;
    'run: while t0.elapsed() < Duration::from_secs(2) {
        for ev in view.pump() {
            if ev.kind == "close" || ev.kind == "key:escape" {
                break 'run;
            }
        }
        let t = t0.elapsed().as_secs_f64();
        let (s, c) = (t.sin(), t.cos());
        // z 軸のまわりに回す（行ベクトル形式）
        view.node_mat(spin, &[c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 1.0]).unwrap();
        // 目は z の正の側から原点を見下ろす（前・上を渡す）
        view.camera([0.0, 0.0, 6.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], 60.0, 0.1);
        // 環境変数 ALPEDIA_SMOKE_SHOT があれば、1 秒ごろの画面をその名前の PNG に保存する
        if frames == 30 {
            if let Ok(p) = std::env::var("ALPEDIA_SMOKE_SHOT") {
                view.screenshot(&p);
            }
        }
        drawn = view.render();
        frames += 1;
    }
    println!("{frames} フレーム描きました（最後のフレームのメッシュ {drawn}・カリング {}）", view.culled_count());
    println!("生きているメッシュ {}", view.debug_meshes().len());
}
