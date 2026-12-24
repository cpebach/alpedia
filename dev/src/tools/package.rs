//! 配布用のパッケージ（Windows 64bit）を作る：`packages/windows/Alpedia/`（と `dist/Alpedia-win64.zip`）。
//!
//! ```text
//!     alpedia-tools package [--zip] [--test] [--out <フォルダ>]
//! ```
//!
//! 先に `cargo build --release` で `target/release/alpedia.exe` を作っておく。できる物：
//!
//! ```text
//!     Alpedia/
//!         Alpedia.exe            ゲーム（窓だけ。黒い画面を出さない）
//!         Alpedia-console.exe    同じゲームを、ログを画面に出しながら起動する（調べるとき用）
//!         python3XX.dll・Lib/・DLLs/   ゲーム内のプログラムを動かす Python（このゲームをビルドした Python から写す）
//!         sauce/・mods/・config/  ゲームのデータ（dev から）
//!         saves/・logs/          遊ぶと増える（作り直しても消さない）
//! ```
//!
//! 作り直しても `saves/`・`logs/`・`config/settings.json`・`mods/` に自分で足した物は消さない。
//! 本体の MOD（mod.json に `"builtin": true`）は dev と同じ中身にそろえ、ほかの同梱 MOD は足りない物・新しい物だけ入れる。
//! 前は本体に入っていて今は無い MOD は消す。前の形（`game/`・`runtime/` に分けていた版）のセーブ・設定・MOD は移す。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::paths;

/// Python の標準ライブラリのうち、ゲーム内のプログラムに要らない物（入れない）
const LIB_SKIP: [&str; 9] = ["site-packages", "test", "tests", "idlelib", "tkinter", "turtledemo", "ensurepip", "venv", "__pycache__"];
/// Python の DLLs のうち要らない物（名前の始め）
const DLL_SKIP: [&str; 4] = ["_tkinter", "tcl", "tk", "_test"];

struct Opts {
    zip: bool,
    test: bool,
    out: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { zip: false, test: false, out: None };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--zip" => o.zip = true,
            "--test" => o.test = true,
            "--out" => o.out = Some(PathBuf::from(it.next().ok_or("--out の後にフォルダを書いてください")?)),
            _ => return Err(format!("知らない引数です：{a}")),
        }
    }
    Ok(o)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let o = parse(args)?;
    let dev = paths::root().to_path_buf();
    let win = dev.parent().ok_or("dev の上のフォルダがありません")?.join("packages").join("windows");
    let out = o.out.clone().unwrap_or_else(|| win.join("Alpedia"));
    let exe = dev.join("target").join("release").join("alpedia.exe");
    if !exe.is_file() {
        return Err(format!("{} がありません。先に dev で cargo build --release をしてください", exe.display()));
    }
    fs::create_dir_all(&out).map_err(|e| format!("{}：{e}", out.display()))?;
    say(&format!("作る所：{}", out.display()));
    migrate_old_layout(&out)?;

    // ゲーム（窓だけの物と、ログを出す物）
    let bin = fs::read(&exe).map_err(|e| format!("{}：{e}", exe.display()))?;
    write_if_changed(&out.join("Alpedia-console.exe"), &bin)?;
    write_if_changed(&out.join("Alpedia.exe"), &with_subsystem(&bin, 2)?)?;
    say("ゲーム：Alpedia.exe・Alpedia-console.exe");

    // Python（ゲーム内のプログラム用）
    copy_python(&out)?;

    // データ
    mirror(&dev.join("sauce"), &out.join("sauce"), &|_| false)?;
    sync_mods(&dev.join("mods"), &out.join("mods"))?;
    let cfg = out.join("config").join("settings.json");
    if !cfg.exists() {
        copy_file(&dev.join("config").join("settings.json"), &cfg)?;
    }
    let lan = "LANで公開できるようにする.bat";
    copy_file(&dev.join(lan), &out.join(lan))?;
    for d in ["saves", "logs"] {
        fs::create_dir_all(out.join(d)).map_err(|e| e.to_string())?;
    }
    say("データ：sauce・mods・config");

    if o.test {
        test_package(&out)?;
    }
    if o.zip {
        let dist = win.join("dist");
        fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
        let z = dist.join("Alpedia-win64.zip");
        let _ = fs::remove_file(&z);
        let parent = out.parent().ok_or("作る所の上のフォルダがありません")?;
        let name = out.file_name().and_then(|n| n.to_str()).ok_or("作る所の名前が読めません")?;
        let st = Command::new("tar")
            .arg("-a").arg("-c").arg("--options").arg("hdrcharset=UTF-8").arg("-f").arg(&z)
            .arg(format!("--exclude={name}/saves/*")).arg(format!("--exclude={name}/logs/*")).arg(format!("--exclude={name}/cache"))
            // 遊んでいる人の設定（前に接続した相手のアドレスなど）は配らない。無ければ起動したときに既定値で作られる
            .arg(format!("--exclude={name}/config/settings.json"))
            .arg("-C").arg(parent).arg(name)
            .status().map_err(|e| format!("tar を動かせません：{e}"))?;
        if !st.success() {
            return Err("zip を作れませんでした（tar）".into());
        }
        say(&format!("zip：{}", z.display()));
    }
    say("できました");
    Ok(())
}

fn say(s: &str) {
    println!("{s}");
}

/// 実行ファイルの種類（2 = 窓だけ、3 = コンソール）を書き換えた写し
fn with_subsystem(bin: &[u8], sub: u16) -> Result<Vec<u8>, String> {
    let bad = || "実行ファイルの形が読めません（PE）".to_string();
    if bin.len() < 0x40 || &bin[..2] != b"MZ" {
        return Err(bad());
    }
    let pe = u32::from_le_bytes(bin[0x3c..0x40].try_into().unwrap()) as usize;
    if bin.len() < pe + 24 + 70 || &bin[pe..pe + 4] != b"PE\0\0" {
        return Err(bad());
    }
    // 任意ヘッダーの 68 バイト目が Subsystem（PE32・PE32+ とも同じ所）
    let at = pe + 24 + 68;
    let mut v = bin.to_vec();
    v[at..at + 2].copy_from_slice(&sub.to_le_bytes());
    Ok(v)
}

fn write_if_changed(p: &Path, data: &[u8]) -> Result<(), String> {
    if fs::read(p).map_or(false, |old| old == data) {
        return Ok(());
    }
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    fs::write(p, data).map_err(|e| format!("{}：{e}（ゲームを起動したままなら閉じてください）", p.display()))
}

/// 中身が違えば写す（大きさと更新の時刻で比べる）
fn copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    let (ms, md) = (fs::metadata(src).map_err(|e| format!("{}：{e}", src.display()))?, fs::metadata(dst).ok());
    if let Some(md) = md {
        let same_time = match (ms.modified(), md.modified()) {
            (Ok(a), Ok(b)) => a <= b,
            _ => false,
        };
        if md.len() == ms.len() && same_time {
            return Ok(());
        }
    }
    if let Some(d) = dst.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    fs::copy(src, dst).map_err(|e| format!("{} → {}：{e}", src.display(), dst.display()))?;
    Ok(())
}

/// src を dst に写し、src に無い物は dst から消す（skip が真の名前は写さない・消す）
fn mirror(src: &Path, dst: &Path, skip: &dyn Fn(&str) -> bool) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let mut keep = std::collections::HashSet::new();
    for e in fs::read_dir(src).map_err(|e| format!("{}：{e}", src.display()))?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if skip(&name) {
            continue;
        }
        let (s, d) = (e.path(), dst.join(&name));
        if s.is_dir() {
            mirror(&s, &d, skip)?;
        } else {
            if d.is_dir() {
                let _ = fs::remove_dir_all(&d);
            }
            copy_file(&s, &d)?;
        }
        keep.insert(name);
    }
    for e in fs::read_dir(dst).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !keep.contains(&name) {
            let p = e.path();
            let _ = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
        }
    }
    Ok(())
}

/// src を dst に足す（dst にだけある物は残す）
fn overlay(src: &Path, dst: &Path) -> Result<(), String> {
    for e in fs::read_dir(src).map_err(|e| format!("{}：{e}", src.display()))?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name == "__pycache__" {
            continue;
        }
        let (s, d) = (e.path(), dst.join(&name));
        if s.is_dir() {
            overlay(&s, &d)?;
        } else {
            copy_file(&s, &d)?;
        }
    }
    Ok(())
}

fn is_builtin(mod_dir: &Path) -> bool {
    fs::read_to_string(mod_dir.join("mod.json")).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("builtin").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

/// 前は MOD で、今は本体の一部の物（パッケージに残っている古いフォルダを消す）
const MOVED: [&str; 3] = ["city", "earth", "megalopolis"];

fn sync_mods(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let mut have = std::collections::HashSet::new();
    for e in fs::read_dir(src).map_err(|e| format!("{}：{e}", src.display()))?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let (s, d) = (e.path(), dst.join(&name));
        have.insert(name.clone());
        if !s.is_dir() {
            copy_file(&s, &d)?;
            continue;
        }
        if is_builtin(&s) {
            mirror(&s, &d, &|n| n == "__pycache__")?;
        } else {
            overlay(&s, &d)?;
            // 前の版の MOD のプログラム（Python）は今は使わない
            if !s.join("code").exists() {
                let _ = fs::remove_dir_all(d.join("code"));
            }
        }
    }
    // 前は本体に入っていて今は無い MOD
    for e in fs::read_dir(dst).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !have.contains(&name) && e.path().is_dir() && (is_builtin(&e.path()) || MOVED.contains(&name.as_str())) {
            let _ = fs::remove_dir_all(e.path());
            say(&format!("前の本体の MOD を消しました：{name}"));
        }
    }
    Ok(())
}

/// 前の形（Alpedia/game/・runtime/・ランチャー）から、セーブ・設定・ログ・MOD を移し、古い物を消す
fn migrate_old_layout(out: &Path) -> Result<(), String> {
    let game = out.join("game");
    if !game.is_dir() {
        return Ok(());
    }
    for d in ["saves", "logs", "mods", "config"] {
        let (s, t) = (game.join(d), out.join(d));
        if s.is_dir() && !t.exists() {
            fs::rename(&s, &t).map_err(|e| format!("{} を移せません：{e}", s.display()))?;
        }
    }
    let _ = fs::remove_dir_all(&game);
    // Python 版の部品と、その計算の置き場（numba・シェーダー）
    for d in ["runtime", "alpedia_gpu", "cache"] {
        let _ = fs::remove_dir_all(out.join(d));
    }
    for f in ["boot.py", "launcher.log"] {
        let _ = fs::remove_file(out.join(f));
    }
    say("前の形のパッケージから、セーブ・設定・MOD を移しました");
    Ok(())
}

/// このゲームが使う Python（ビルドした Python）を写す：pythonXY.dll・python3.dll・VC のランタイム・Lib・DLLs
fn copy_python(out: &Path) -> Result<(), String> {
    use pyo3::prelude::*;
    let (base, minor) = Python::with_gil(|py| -> PyResult<(String, u8)> {
        let sys = py.import_bound("sys")?;
        Ok((sys.getattr("base_prefix")?.extract()?, py.version_info().minor))
    }).map_err(|e| format!("Python が読めません：{e}"))?;
    let base = PathBuf::from(base);
    let dll = format!("python3{minor}.dll");
    for f in [dll.as_str(), "python3.dll", "vcruntime140.dll", "vcruntime140_1.dll"] {
        let s = base.join(f);
        if s.is_file() {
            copy_file(&s, &out.join(f))?;
        } else if f == dll {
            return Err(format!("{} がありません", s.display()));
        }
    }
    mirror(&base.join("Lib"), &out.join("Lib"), &|n| LIB_SKIP.contains(&n))?;
    mirror(&base.join("DLLs"), &out.join("DLLs"), &|n| DLL_SKIP.iter().any(|p| n.starts_with(p)))?;
    say(&format!("Python 3.{minor}：{}", base.display()));
    Ok(())
}

/// 作ったパッケージを、画面なしで動かしてみる（Python は同梱の物だけを使うように、PATH から外す）
fn test_package(out: &Path) -> Result<(), String> {
    let name = "_package_test";
    let saves = out.join("saves").join(name);
    let _ = fs::remove_dir_all(&saves);
    let path = std::env::var("PATH").unwrap_or_default();
    let path: Vec<&str> = path.split(';').filter(|p| !p.to_lowercase().contains("python")).collect();
    let st = Command::new(out.join("Alpedia-console.exe"))
        .args(["--headless", "--steps", "60", "--new", "--world", name])
        .current_dir(out)
        .env("PATH", path.join(";"))
        .env_remove("PYTHONHOME")
        .env_remove("PYTHONPATH")
        .status().map_err(|e| format!("起動できません：{e}"))?;
    let _ = fs::remove_dir_all(&saves);
    if !st.success() {
        return Err(format!("起動のテストが通りませんでした（{st}）"));
    }
    say("起動のテスト：通りました");
    Ok(())
}
