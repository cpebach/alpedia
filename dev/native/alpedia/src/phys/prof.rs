//! 物理1回の内訳（開発用。F3 とログで使う）。
//!
//! dev 機器 / prog プログラム / player 人 / prep 前処理 / core 物理のまとめ（下の c_* に分かれる）/ sub 残りのサブステップ /
//! post 後処理 / etc ほか ／ core の中：c_job 構築物の用意・c_sl 眠っている物の用意・c_rs 計算・c_post 結果を戻す ／
//! c_rs の中：r_conv 受け渡し・r_begin 前半・r_end 後半（どちらも構築物ごとに並べて計算。A-23）・r_cont 構築物どうし

use std::sync::Mutex;
use std::time::Instant;

/// 内訳の名前（add の番号はこの並びの番号）
pub const PARTS: [&str; 25] = ["dev", "prog", "player", "prep", "core", "sub", "post", "etc", "c_job", "c_sl", "c_rs", "c_post",
                               "r_conv", "r_begin", "r_end", "r_art", "r_cont",
                               "a_pred", "a_gnd", "a_solve", "a_end",
                               "p_scan", "p_ext", "p_near", "e_loop"];

static P: Mutex<[f64; 25]> = Mutex::new([0.0; 25]);

/// 番号 i（PARTS の並び）に、t から今までの時間を足し、t を今にする
pub fn add(i: usize, t: &mut Instant) {
    let now = Instant::now();
    if let Ok(mut p) = P.lock() {
        if let Some(x) = p.get_mut(i) {
            *x += (now - *t).as_secs_f64();
        }
    }
    *t = now;
}

/// たまった内訳 [(名前, 秒)] を取り出して 0 に戻す
pub fn take() -> Vec<(String, f64)> {
    let mut p = P.lock().unwrap_or_else(|e| e.into_inner());
    let out = PARTS.iter().zip(p.iter()).map(|(k, v)| (k.to_string(), *v)).collect();
    *p = [0.0; 25];
    out
}
