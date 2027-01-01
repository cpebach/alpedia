//! ワールドの操作（画面に依存しない部分）：一覧・設定の読み書き・削除とゴミ箱・ゲーム設定の保存・窓の設定。

use std::path::Path;

use crate::client::gfx::Gfx;
use crate::util::val::{read_json, write_json};
use crate::util::{paths, Val, ValExt};

/// 消しきれなかったワールドの置き場（一覧には出ない。次回起動時に片付ける）
pub const TRASH: &str = ".trash";

/// 一覧の 1 行
#[derive(Clone, Debug, Default)]
pub struct WorldInfo {
    pub name: String,
    pub constructs: i64,
    pub mods: Vec<String>,
    pub mtime: f64,
    pub time: f64,
    pub mode: String,
    /// ストーリーの進み具合（巻の id と、world.json のその欄）
    pub story: Option<(&'static str, Val)>,
    /// world.json が壊れている
    pub broken: bool,
}

fn mtime(p: &Path) -> f64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// saves/ のワールドの一覧（新しい順）
pub fn list_worlds() -> Vec<WorldInfo> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(paths::saves()) else { return out };
    for e in rd.flatten() {
        let d = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let wj = d.join("world.json");
        if !d.is_dir() || !wj.is_file() || name.starts_with('.') {
            continue;
        }
        let mut info = WorldInfo { name, mode: "creative".into(), ..Default::default() };
        match read_json(&wj) {
            Ok(s) => {
                info.time = s.f("time", 0.0);
                info.story = crate::core::newworld::story_state(&s).map(|(b, v)| (b.id, v.clone()));
                // 構築物の数は world.json の要約から（constructs.json は大きいので開かない。A-25）
                info.constructs = s.get("summary").map(|x| x.i("constructs", 0)).unwrap_or(0);
                info.mode = s.s("mode", "creative").to_string();
            }
            Err(_) => info.broken = true,
        }
        if let Ok(m) = read_json(&d.join("mods.json")) {
            info.mods = m.list("enabled").iter().filter_map(|x| x.as_str().map(String::from)).collect();
        }
        let mut mt = 0.0f64;
        if let Ok(rd2) = std::fs::read_dir(&d) {
            for f in rd2.flatten() {
                let p = f.path();
                if p.extension().map_or(false, |x| x == "json") {
                    mt = mt.max(mtime(&p));
                }
            }
        }
        info.mtime = if mt > 0.0 { mt } else { mtime(&wj) };
        out.push(info);
    }
    out.sort_by(|a, b| b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// 一覧に出す遊び方：ストーリーなら今の章、ほかはサバイバル／クリエイティブと構築物の数
pub fn world_mode_text(w: &WorldInfo) -> String {
    if let Some((id, st)) = &w.story {
        let Some(b) = crate::mods::story::flow::BOOKS.iter().find(|b| b.id == *id) else { return "ストーリー".into() };
        let n = if st.b("done", false) {
            "クリア"
        } else if !st.b("built", false) {
            "はじめから"
        } else {
            // 章の題「第2章　先生」の番号だけ
            let k = st.get("ch").and_then(crate::util::val::as_i64).unwrap_or(0).max(0) as usize;
            (b.script)().chapters.get(k).map_or("", |c| c.title.split('　').next().unwrap_or(""))
        };
        return format!("{}：{n}", b.title);
    }
    let mode = if w.mode == "survival" { "サバイバル" } else { "クリエイティブ" };
    format!("{mode}  /  構築物 {}", w.constructs)
}

/// ワールド設定の既定値（world.json に無い項目。`core::world::default_settings`）
pub fn default_world_settings() -> Val {
    Val::Object(crate::core::world::default_settings())
}

/// (設定, MOD)
pub fn read_world_settings(name: &str) -> (Val, Vec<String>) {
    let d = paths::world_dir(name);
    let defaults = default_world_settings();
    let raw = read_json(&d.join("world.json")).unwrap_or(Val::Object(Default::default()));
    let mods: Vec<String> = read_json(&d.join("mods.json")).map(|m| m.list("enabled").iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let mut s = defaults.clone();
    if let (Some(so), Some(ro)) = (s.as_object_mut(), raw.as_object()) {
        for (k, v) in ro {
            so.insert(k.clone(), v.clone());
        }
    }
    let cl = crate::util::val::merge(&defaults["cleanup"], s.get("cleanup").unwrap_or(&Val::Null));
    let cl = if cl.is_object() { cl } else { defaults["cleanup"].clone() };
    s["cleanup"] = cl;
    (s, mods)
}

/// 設定と MOD を書く
pub fn write_world_settings(name: &str, settings: &Val, mods: &[String]) -> Result<(), String> {
    let d = paths::world_dir(name);
    write_json(&d.join("world.json"), settings)?;
    write_json(&d.join("mods.json"), &serde_json::json!({"enabled": mods}))?;
    log::info!(target: "menu", "ワールド設定を保存: {name}");
    Ok(())
}

/// OneDrive などの同期ソフトが一瞬つかんでいて「アクセスが拒否されました」になることがあるので、
/// 読み取り専用を外して少し待ちながら何度かやり直して消す
pub fn rmtree_retry(d: &Path, tries: u32) -> std::io::Result<()> {
    let mut last = None;
    for k in 0..=tries {
        match std::fs::remove_dir_all(d) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                clear_readonly(d);
                last = Some(e);
                if k < tries {
                    std::thread::sleep(std::time::Duration::from_millis(100 * (k as u64 + 1)));
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("消せません")))
}

fn clear_readonly(d: &Path) {
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            if let Ok(m) = std::fs::metadata(&p) {
                let mut perm = m.permissions();
                if perm.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    let _ = std::fs::set_permissions(&p, perm);
                }
                if m.is_dir() {
                    clear_readonly(&p);
                }
            }
        }
    }
}

/// ワールドを削除する。消しきれないものが残ったら、ゴミ箱フォルダへ移して一覧から消す。
/// 戻り値：Ok(true) 完全に削除・Ok(false) ゴミ箱に移した（次回起動時に片付ける）
pub fn delete_world(name: &str) -> Result<bool, String> {
    if !paths::valid_world_name(name) {
        return Err("不正なワールド名です".into());
    }
    let d = paths::world_dir(name);
    match rmtree_retry(&d, 6) {
        Ok(()) => {
            log::info!(target: "menu", "ワールド削除: {name}");
            return Ok(true);
        }
        Err(e) => {
            if !d.exists() {
                return Ok(true);
            }
            log::warn!(target: "menu", "ワールド {name} を消しきれませんでした（{e}）。ゴミ箱フォルダへ移します");
        }
    }
    let trash = paths::saves().join(TRASH);
    let _ = std::fs::create_dir_all(&trash);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let dst = trash.join(format!("{name}_{t}"));
    std::fs::rename(&d, &dst).map_err(|e| format!("ファイルが使用中です（OneDrive の同期中など）。少し待ってからもう一度削除してください: {e}"))?;
    log::info!(target: "menu", "ワールド {name} をゴミ箱フォルダへ移しました: {}", dst.display());
    Ok(false)
}

/// 前回消しきれなかったワールドを片付ける（失敗しても気にしない）
pub fn purge_trash() {
    let trash = paths::saves().join(TRASH);
    if !trash.is_dir() {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(&trash) {
        for e in rd.flatten() {
            let _ = rmtree_retry(&e.path(), 2);
        }
    }
    let _ = std::fs::remove_dir(&trash);
}

/// config/settings.json に保存
pub fn save_config(cfg: &Val) -> Result<(), String> {
    crate::util::config::save(cfg)?;
    log::info!(target: "menu", "ゲーム設定を保存しました");
    Ok(())
}

/// マルチプレイの名前の初期値
pub fn default_name() -> String {
    "player1".into()
}

/// 使われていない名前（base1, base2, …）
pub fn free_name(base: &str) -> String {
    let names: Vec<String> = list_worlds().into_iter().map(|w| w.name).collect();
    let mut k = 1;
    loop {
        let n = format!("{base}{k}");
        if !names.contains(&n) && !paths::world_dir(&n).exists() {
            return n;
        }
        k += 1;
    }
}

/// 距離の表示（0 は「全部」）
pub fn dist_text(v: f64) -> String {
    if v == 0.0 {
        "全部".into()
    } else {
        format!("{v:.0} m")
    }
}

/// 設定の窓（解像度・全画面）を入れる。prev（前の設定の window）と同じなら何もしない
/// （手で大きさを変えた・最大化した窓を、設定の保存で元に戻さないため）
pub fn apply_window_settings(gfx: &mut Gfx, cfg: &Val, prev: Option<&Val>) {
    let w = cfg.get("window").cloned().unwrap_or(Val::Null);
    if let Some(p) = prev {
        if ["width", "height", "fullscreen"].iter().all(|k| p.get(*k) == w.get(*k)) {
            return;
        }
    }
    let fs = w.b("fullscreen", false);
    if gfx.fullscreen() != fs {
        gfx.set_fullscreen(fs);
    }
    if !fs {
        gfx.set_size(w.i("width", 1280).max(64) as u32, w.i("height", 720).max(64) as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn texts() {
        assert_eq!(dist_text(0.0), "全部");
        assert_eq!(dist_text(400.0), "400 m");
        let w = WorldInfo { name: "a".into(), mode: "survival".into(), constructs: 3, ..Default::default() };
        assert_eq!(world_mode_text(&w), "サバイバル  /  構築物 3");
        let w = WorldInfo { story: Some(("story", serde_json::json!({"built": true, "ch": 2}))), ..Default::default() };
        assert_eq!(world_mode_text(&w), "ストーリー vol.1：第2章");
        let w = WorldInfo { story: Some(("story2", serde_json::json!({"built": true, "ch": 0}))), ..Default::default() };
        assert_eq!(world_mode_text(&w), "ストーリー vol.2：序章");
        let w = WorldInfo { story: Some(("story3", serde_json::json!({"built": true, "ch": 5}))), ..Default::default() };
        assert_eq!(world_mode_text(&w), "ストーリー vol.3：第5章");
    }
}

/// 時刻（UNIX 時刻の秒）を、この PC の時刻で "YYYY-MM-DD HH:MM" に
pub fn fmt_local_time(t: f64) -> String {
    let (y, mo, d, h, m, _) = crate::util::log::civil(t as i64 + crate::util::log::local_offset_secs());
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
}
