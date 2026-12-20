//! 効果音（sauce/sounds/*.wav）を数式で作る（録音素材は使わない）。
//!
//! ```text
//!     alpedia-tools make-sounds [--out <フォルダ>]
//! ```
//!
//! どれも短いモノラル 22.05kHz。_loop の付く物はつなぎ目なく繰り返せる（推進機・ジェットパック・アクチュエーターの音）。
//! 乱数は前の版（numpy の default_rng(7)）と同じ並びなので、前と同じ音（同じバイト）ができる。

use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use crate::util::nprand::Rng;

const SR: f64 = 22050.0;

/// 音を作る道具（乱数をひとつ持ち回す）
struct Synth {
    rng: Rng,
}

fn n_of(dur: f64) -> usize {
    (dur * SR) as usize
}

/// 0, 1/SR, 2/SR, … の時刻
fn t(dur: f64) -> Vec<f64> {
    (0..n_of(dur)).map(|k| k as f64 / SR).collect()
}

/// numpy の linspace(0, 1, n)
fn linspace01(n: usize) -> Vec<f64> {
    if n == 0 {
        return vec![];
    }
    if n == 1 {
        return vec![0.0];
    }
    let step = 1.0 / (n - 1) as f64;
    let mut v: Vec<f64> = (0..n).map(|k| k as f64 * step + 0.0).collect();
    v[n - 1] = 1.0;
    v
}

fn map(x: &[f64], f: impl Fn(f64) -> f64) -> Vec<f64> {
    x.iter().map(|&v| f(v)).collect()
}

fn zip(a: &[f64], b: &[f64], f: impl Fn(f64, f64) -> f64) -> Vec<f64> {
    a.iter().zip(b).map(|(&x, &y)| f(x, y)).collect()
}

/// 周波数 hz の正弦波（2π·hz を先に掛ける。numpy の式と同じ順）
fn sine(hz: f64, tt: &[f64]) -> Vec<f64> {
    let w = 2.0 * PI * hz;
    map(tt, |v| (w * v).sin())
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

impl Synth {
    fn noise(&mut self, dur: f64) -> Vec<f64> {
        (0..n_of(dur)).map(|_| self.rng.uniform(-1.0, 1.0)).collect()
    }
}

/// 1 次のローパス（2 回かけて少し急に）
fn lowpass(x: &[f64], f: f64) -> Vec<f64> {
    let a = (-2.0 * PI * f / SR).exp();
    let mut x = x.to_vec();
    for _ in 0..2 {
        let mut acc = 0.0;
        for v in x.iter_mut() {
            acc = (1.0 - a) * *v + a * acc;
            *v = acc;
        }
    }
    x
}

fn highpass(x: &[f64], f: f64) -> Vec<f64> {
    zip(x, &lowpass(x, f), |a, b| a - b)
}

fn decay(dur: f64, k: f64) -> Vec<f64> {
    map(&t(dur), |v| (-v * k).exp())
}

/// 始めの ms ミリ秒を 0 から立ち上げる
fn attack(x: &[f64], ms: f64) -> Vec<f64> {
    let n = ((SR * ms / 1000.0) as usize).max(1);
    let w = linspace01(n);
    let mut x = x.to_vec();
    for (v, k) in x.iter_mut().zip(w) {
        *v *= k;
    }
    x
}

fn norm(x: &[f64], peak: f64) -> Vec<f64> {
    let m = x.iter().fold(0.0f64, |m, v| m.max(v.abs())) + 1e-9;
    map(x, |v| v / m * peak)
}

/// 終わりを始めに重ねて、繰り返してもつなぎ目が鳴らないようにする
fn loopable(x: &[f64], fade: f64) -> Vec<f64> {
    let n = (fade * SR) as usize;
    let len = x.len();
    let w = linspace01(n);
    let mut out: Vec<f64> = (0..n).map(|k| x[len - n + k] * (1.0 - w[k]) + x[k] * w[k]).collect();
    out.extend_from_slice(&x[n..len - n]);
    out
}

fn add(a: &mut [f64], b: &[f64]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
}

fn mul(a: &[f64], b: &[f64]) -> Vec<f64> {
    zip(a, b, |x, y| x * y)
}

fn scale(a: &[f64], k: f64) -> Vec<f64> {
    map(a, |x| x * k)
}

/// ブロックを置く：コトッ（低い短い音＋こすれ）
fn place(s: &mut Synth) -> Vec<f64> {
    let d = 0.16;
    let tt = t(d);
    let w = 2.0 * PI * 140.0;
    let mut x = mul(&map(&tt, |v| (w * v * (1.0 - 0.3 * v / d)).sin()), &decay(d, 38.0));
    let n = s.noise(d);
    add(&mut x, &scale(&mul(&lowpass(&n, 1800.0), &decay(d, 60.0)), 0.6));
    norm(&attack(&x, 3.0), 0.75)
}

/// 機器を置く：カチャッ（金属）
fn device(s: &mut Synth) -> Vec<f64> {
    let d = 0.22;
    let tt = t(d);
    let tone = zip(&scale(&sine(1320.0, &tt), 0.5), &scale(&sine(2210.0, &tt), 0.3), |a, b| a + b);
    let mut x = mul(&tone, &decay(d, 30.0));
    add(&mut x, &scale(&mul(&sine(120.0, &tt), &decay(d, 40.0)), 0.8));
    let n = s.noise(d);
    add(&mut x, &scale(&mul(&highpass(&n, 2500.0), &decay(d, 90.0)), 0.4));
    norm(&attack(&x, 3.0), 0.7)
}

/// ブロックを壊す：ガシャッ（砕ける）
fn brk(s: &mut Synth) -> Vec<f64> {
    let d = 0.3;
    let n = s.noise(d);
    let mut x = mul(&lowpass(&n, 2600.0), &decay(d, 16.0));
    for k in 0..4 {
        // 小さな破片の音
        let st = ((0.03 + 0.05 * k as f64) * SR) as usize;
        let n = s.noise(0.06);
        let g = scale(&mul(&lowpass(&n, 3500.0), &decay(0.06, 70.0)), 0.5);
        let len = x.len();
        add(&mut x[st.min(len)..], &g);
    }
    add(&mut x, &scale(&mul(&sine(90.0, &t(d)), &decay(d, 25.0)), 0.6));
    norm(&attack(&x, 3.0), 0.8)
}

/// 地面を掘る：ザクッ
fn dig(s: &mut Synth) -> Vec<f64> {
    let d = 0.24;
    let n1 = s.noise(d);
    let mut x = mul(&lowpass(&n1, 1200.0), &decay(d, 20.0));
    let n2 = s.noise(d);
    add(&mut x, &scale(&mul(&highpass(&n2, 3000.0), &decay(d, 45.0)), 0.3));
    norm(&attack(&x, 6.0), 0.7)
}

/// 機器を使う・画面のボタン：カチッ
fn click(s: &mut Synth) -> Vec<f64> {
    let d = 0.06;
    let mut x = mul(&sine(1800.0, &t(d)), &decay(d, 120.0));
    let n = s.noise(d);
    add(&mut x, &scale(&mul(&highpass(&n, 4000.0), &decay(d, 200.0)), 0.3));
    norm(&attack(&x, 1.0), 0.55)
}

/// 操縦席に座る・降りる：ガチャン（ベルト）
fn seat(_s: &mut Synth) -> Vec<f64> {
    let d = 0.3;
    let tt = t(d);
    let mut x = scale(&mul(&sine(95.0, &tt), &decay(d, 18.0)), 0.8);
    let tone = zip(&sine(980.0, &tt), &scale(&sine(1530.0, &tt), 0.6), |a, b| a + b);
    add(&mut x, &scale(&mul(&tone, &decay(d, 35.0)), 0.35));
    norm(&attack(&x, 3.0), 0.7)
}

/// 点火：ボッ（立ち上がる炎）
fn ignite(s: &mut Synth) -> Vec<f64> {
    let d = 0.7;
    let tt = t(d);
    let env = mul(&map(&tt, |v| (v / 0.05).min(1.0)), &decay(d, 4.5));
    let n = s.noise(d);
    let mut x = mul(&lowpass(&n, 700.0), &env);
    add(&mut x, &scale(&mul(&sine(55.0, &tt), &env), 0.5));
    norm(&x, 0.85)
}

/// 推進機が燃えている音（ゴーッ）：低いノイズとうなり
fn thruster_loop(s: &mut Synth) -> Vec<f64> {
    let d = 1.6 + 0.08;
    let n1 = s.noise(d);
    let mut x = lowpass(&n1, 420.0);
    let n2 = s.noise(d);
    add(&mut x, &scale(&lowpass(&n2, 1500.0), 0.25));
    let w = 2.0 * PI * 7.5;
    let x = zip(&x, &t(d), |v, tv| v * (1.0 + 0.12 * (w * tv).sin()));
    norm(&loopable(&x, 0.08), 0.8)
}

/// ジェットパック（シューッ）：高めのノイズ
fn jetpack_loop(s: &mut Synth) -> Vec<f64> {
    let d = 1.2 + 0.08;
    let n = s.noise(d);
    let x = highpass(&lowpass(&n, 3500.0), 600.0);
    norm(&loopable(&x, 0.08), 0.6)
}

/// アクチュエーターが動いている音（ウィーン）：モーターのうなりとギアの細かい音
fn motor_loop(s: &mut Synth) -> Vec<f64> {
    let d = 1.25 + 0.08; // 1.25 秒は 80 Hz の倍数の周期になる長さ（ループでうなりがずれない）
    let tt = t(d);
    let a = scale(&sine(240.0, &tt), 0.5);
    let b = scale(&sine(480.0, &tt), 0.25);
    let c = scale(&map(&sine(80.0, &tt), sign), 0.12);
    let mut x: Vec<f64> = (0..tt.len()).map(|k| a[k] + b[k] + c[k]).collect();
    let n = s.noise(d);
    add(&mut x, &scale(&highpass(&n, 2500.0), 0.08));
    let w = 2.0 * PI * 12.0;
    let x = zip(&x, &tt, |v, tv| v * (1.0 + 0.1 * (w * tv).sin()));
    norm(&loopable(&lowpass(&x, 3000.0), 0.08), 0.55)
}

/// できない：ブッブー（低い2回）
fn error(_s: &mut Synth) -> Vec<f64> {
    let d = 0.32;
    let x = scale(&map(&sine(180.0, &t(d)), sign), 0.4);
    let mut x = lowpass(&x, 1200.0);
    let (a, b) = ((0.13 * SR) as usize, (0.18 * SR) as usize);
    for v in &mut x[a..b] {
        *v = 0.0;
    }
    let x = mul(&x, &decay(d, 4.0));
    norm(&attack(&x, 3.0), 0.45)
}

type SoundFn = fn(&mut Synth) -> Vec<f64>;

/// 音の名前と作り方（この順に乱数を使う）
const SOUNDS: [(&str, SoundFn); 11] = [
    ("place", place),
    ("device", device),
    ("break", brk),
    ("dig", dig),
    ("click", click),
    ("seat", seat),
    ("ignite", ignite),
    ("thruster_loop", thruster_loop),
    ("jetpack_loop", jetpack_loop),
    ("motor_loop", motor_loop),
    ("error", error),
];

/// モノラル 16 ビットの WAV を書く（Python の wave と同じ 44 バイトの頭）
fn write_wav(path: &Path, x: &[f64]) -> Result<(), String> {
    let n = x.len() as u32;
    let mut b = Vec::with_capacity(44 + 2 * x.len());
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + 2 * n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // モノラル
    b.extend_from_slice(&(SR as u32).to_le_bytes());
    b.extend_from_slice(&(SR as u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(2 * n).to_le_bytes());
    for &v in x {
        b.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, b).map_err(|e| format!("{} を書けません：{e}", path.display()))
}

/// 全部の音を作って書く。`--out <フォルダ>` で書く所を変えられる（既定は sauce/sounds）
pub fn run(args: &[String]) -> Result<(), String> {
    let out = super::out_dir(args)?.unwrap_or_else(crate::util::paths::sounds);
    make_all(&out)
}

pub fn make_all(out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{} を作れません：{e}", out.display()))?;
    let mut s = Synth { rng: Rng::new(7) };
    for (name, f) in SOUNDS {
        let x = f(&mut s);
        let p: PathBuf = out.join(format!("{name}.wav"));
        write_wav(&p, &x)?;
        println!("{name}.wav  {:.2} 秒", x.len() as f64 / SR);
    }
    Ok(())
}
