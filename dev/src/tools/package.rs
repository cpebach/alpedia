//! 配布用の zip（Windows 64bit）を作る：`packages/windows/dist/Alpedia-win64.zip`。
//!
//! ```text
//!     alpedia-tools package [--zip] [--test]
//! ```
//!
//! 先に `cargo build --release` で `target/release/alpedia.exe` を作っておく。zip にする前の中身は
//! `dev/target/package/Alpedia/` に作る（毎回作り直す。遊ぶ場所ではない。遊ぶのは dev の `start.bat`）：
//!
//! ```text
//!     Alpedia/
//!         Alpedia.exe            ゲーム（窓だけ。黒い画面を出さない）
//!         Alpedia-console.exe    同じゲームを、ログを画面に出しながら起動する（調べるとき用）
//!         python3XX.dll・Lib/・DLLs/   ゲーム内のプログラムを動かす Python（このゲームをビルドした Python から写す）
//!         sauce/・mods/          ゲームのデータ（dev から。git に登録した物だけ）
//!         config/・saves/・logs/  空（遊ぶと増える）
//! ```
//!
//! 手元だけの物（自分で足した VRM・設定・セーブ）を配らないように、sauce・mods は git に登録した物だけを写す（X-84）。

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
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { zip: false, test: false };
    for a in args {
        match a.as_str() {
            "--zip" => o.zip = true,
            "--test" => o.test = true,
            _ => return Err(format!("知らない引数です：{a}")),
        }
    }
    Ok(o)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let o = parse(args)?;
    let dev = paths::root().to_path_buf();
    let win = dev.parent().ok_or("dev の上のフォルダがありません")?.join("packages").join("windows");
    let work = dev.join("target").join("package");
    let out = work.join("Alpedia");
    let exe = dev.join("target").join("release").join("alpedia.exe");
    if !exe.is_file() {
        return Err(format!("{} がありません。先に dev で cargo build --release をしてください", exe.display()));
    }
    fs::create_dir_all(&out).map_err(|e| format!("{}：{e}", out.display()))?;
    say(&format!("作る所：{}", out.display()));

    // ゲーム（窓だけの物と、ログを出す物）
    let bin = fs::read(&exe).map_err(|e| format!("{}：{e}", exe.display()))?;
    write_if_changed(&out.join("Alpedia-console.exe"), &bin)?;
    write_if_changed(&out.join("Alpedia.exe"), &with_subsystem(&bin, 2)?)?;
    say("ゲーム：Alpedia.exe・Alpedia-console.exe");

    // Python（ゲーム内のプログラム用）
    copy_python(&out)?;

    // データ（git に登録した物だけ）
    for d in ["sauce", "mods"] {
        clear(&out.join(d))?;
    }
    copy_data(&dev, &out)?;
    let lan = "LANで公開できるようにする.bat";
    copy_file(&dev.join(lan), &out.join(lan))?;
    empty_user_dirs(&out)?;

    if o.test {
        test_package(&out)?;
        // 起動のテストで増えた設定・ログは配らない
        empty_user_dirs(&out)?;
    }
    if o.zip {
        let dist = win.join("dist");
        fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
        let z = dist.join("Alpedia-win64.zip");
        let _ = fs::remove_file(&z);
        let st = Command::new("tar")
            .arg("-a").arg("-c").arg("--options").arg("hdrcharset=UTF-8").arg("-f").arg(&z)
            .arg("-C").arg(&work).arg("Alpedia")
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

fn clear(d: &Path) -> Result<(), String> {
    if d.exists() {
        fs::remove_dir_all(d).map_err(|e| format!("{} を消せません：{e}（ゲームを起動したままなら閉じてください）", d.display()))?;
    }
    Ok(())
}

/// 遊ぶと増える物を空にする
fn empty_user_dirs(out: &Path) -> Result<(), String> {
    clear(&out.join("cache"))?;
    for d in ["config", "saves", "logs"] {
        clear(&out.join(d))?;
        fs::create_dir_all(out.join(d)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// dev での git の一覧（sauce・mods の中。dev からの相対パス）
fn git_list(dev: &Path, opt: &[&str]) -> Result<Vec<String>, String> {
    let o = Command::new("git").arg("-C").arg(dev).args(["ls-files", "-z"]).args(opt).args(["--", "sauce", "mods"])
        .output().map_err(|e| format!("git を動かせません：{e}"))?;
    if !o.status.success() {
        return Err(format!("git の一覧が読めません：{}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&o.stdout).split('\0').filter(|s| !s.is_empty()).map(String::from).collect())
}

/// sauce・mods を写す。git に登録していない物は入れず、名前を知らせる
fn copy_data(dev: &Path, out: &Path) -> Result<(), String> {
    let left: Vec<String> = git_list(dev, &["--others"])?.into_iter().filter(|f| !f.contains("__pycache__")).collect();
    let mut n = 0;
    for f in &git_list(dev, &[])? {
        let s = dev.join(f);
        // 消したがまだコミットしていない物
        if s.is_file() {
            copy_file(&s, &out.join(f))?;
            n += 1;
        }
    }
    say(&format!("データ：sauce・mods（{n} 個）"));
    if !left.is_empty() {
        say("git に登録していないので、入れなかった物（入れるなら git add してください）：");
        for f in &left {
            say(&format!("  {f}"));
        }
    }
    Ok(())
}

/// このゲームが使う Python（ビルドした Python）を写す：pythonXY.dll・python3.dll・VC のランタイム・Lib・DLLs
fn copy_python(out: &Path) -> Result<(), String> {
    use pyo3::prelude::*;
    let (base, minor, ver) = Python::with_gil(|py| -> PyResult<(String, u8, String)> {
        let (sys, v) = (py.import_bound("sys")?, py.version_info());
        Ok((sys.getattr("base_prefix")?.extract()?, v.minor, format!("{}.{}.{}", v.major, v.minor, v.patch)))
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
    say(&format!("Python {ver}：{}", base.display()));
    // 配る物に入る Python は、作る PC の物の写し。版が違うと中身も変わる（X-85）
    let want = fs::read_to_string(paths::root().join(".python-version")).unwrap_or_default();
    if want.trim() != ver {
        say(&format!("注意：公開している zip は Python {} で作っています。同じ物を作るには、その版を使ってください", want.trim()));
    }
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
