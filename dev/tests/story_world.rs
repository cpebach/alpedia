//! シナリオモード（mods/story「それでも」）のテスト。
//!
//! - シナリオのワールドを作ると、依存する MOD も入り、舞台が組み立てられて序章から始まる
//! - 章の一覧の「ここから」（jump）で、どの章からでも始められる（ポートの章だけ月、ほかはガイア）
//! - 保存して読み込み直しても、進み具合はそのまま（構築物を作り直さない）
//! - 章の始めに自動で保存して、「保存から」で戻せる
//!
//! 序章から終章までの通し（test_playthrough_on_terra など）は tests/story_play.rs。

use std::collections::HashSet;
use std::path::PathBuf;

use alpedia::core::newworld;
use alpedia::core::world::World;
use alpedia::mods::story::addon::{chapter_saves, restore_chapter, StoryAddon};
use alpedia::mods::story::script::script;
use alpedia::util::paths;
use alpedia::util::Val;

const DT: f64 = 1.0 / 60.0;

fn cfg() -> Val {
    alpedia::util::config::defaults()
}

/// テストごとの名前でシナリオのワールドを作る（終わったら消す）
struct Tmp {
    name: String,
    dir: PathBuf,
}

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let name = format!("t_story_{tag}_{}", std::process::id());
        let dir = paths::world_dir(&name);
        let _ = std::fs::remove_dir_all(&dir);
        newworld::create_world(&name, &["story".to_string()], None, "earth").expect("シナリオのワールドを作れる");
        Tmp { name, dir }
    }
    fn load(&self) -> World {
        World::load(&self.name, cfg()).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        alpedia::util::bg::wait(); // 裏で書いている章の保存が終わってから消す
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run_for(w: &mut World, sec: f64) {
    for _ in 0..(sec / DT).round() as usize {
        w.step(DT, [0.0; 3], false, [0.0; 3]);
    }
}

fn ix(cid: &str) -> usize {
    script().chapter_ids.iter().position(|c| c == cid).unwrap_or_else(|| panic!("章 {cid} が無い"))
}

fn ch(w: &World) -> usize {
    w.addon_ref::<StoryAddon>("story").expect("物語の MOD").st["ch"].as_u64().unwrap() as usize
}

fn jump(w: &mut World, k: usize) {
    w.call_addon("story", "jump", &[serde_json::json!(k)]).expect("物語の MOD の jump");
}

#[test]
fn world_is_built_and_starts_at_prologue() {
    let t = Tmp::new("built");
    let w = t.load();
    let mods: HashSet<&str> = w.mods.iter().map(|s| s.as_str()).collect();
    let want: HashSet<&str> = ["story", "scenario_blocks", "soredemo_cast", "skinmodel(dummy)", "lunaport", "amatsu"].into_iter().collect();
    assert_eq!(mods, want, "依存する MOD も入る");
    {
        let s = w.addon_ref::<StoryAddon>("story").unwrap();
        assert!(s.active && s.st["built"].as_bool().unwrap_or(false), "舞台を組み立てた");
        assert_eq!(s.st["movies"], serde_json::json!(["01_prologue"]), "序章のムービーを流す");
        let roles = s.st["ids"].as_object().map_or(0, |o| o.len());
        assert!(roles > 10, "舞台の構築物 {roles}");
        assert!(w.constructs.len() >= roles);
    }
    assert_eq!(ch(&w), ix("wake"));
    assert_eq!(w.player().defn["id"], "towa", "見た目はトワ");
    for f in ["moon.py", "moon.blocks.json", "bike.py", "beacon.py", "power.py", "kadai.blocks.json", "otehon.py", "crane.blocks.json",
              "factory.py", "intercept.blocks.json", "robot.blocks.json", "reaccel.blocks.json"] {
        assert!(t.dir.join("scripts").join(f).exists(), "{f} がある");
    }
}

#[test]
fn jump_to_every_chapter() {
    let t = Tmp::new("jump");
    let mut w = t.load();
    for (k, c) in script().chapters.iter().enumerate() {
        jump(&mut w, k);
        run_for(&mut w, 0.3);
        assert_eq!(ch(&w), k, "{}", c.id);
        let pi = w.nearest_planet(w.player().pos).expect("近くの惑星");
        let want = if c.id == "port" { "luna" } else { "earth" };
        assert_eq!(w.planets[pi].id, want, "{}", c.id);
    }
}

#[test]
fn save_and_reload_keeps_progress() {
    let t = Tmp::new("save");
    let mut w = t.load();
    jump(&mut w, ix("factory"));
    run_for(&mut w, 0.5);
    let n = w.constructs.len();
    w.save();
    drop(w);
    let w2 = t.load();
    let s2 = w2.addon_ref::<StoryAddon>("story").unwrap();
    assert_eq!(s2.st["ch"].as_u64(), Some(ix("factory") as u64));
    assert_eq!(s2.st["lights"].as_bool(), Some(true));
    assert_eq!(w2.constructs.len(), n, "構築物を作り直さない");
}

#[test]
fn chapter_autosave_and_restore() {
    let t = Tmp::new("auto");
    let mut w = t.load();
    run_for(&mut w, 0.2);
    jump(&mut w, ix("power"));
    run_for(&mut w, 0.3);
    let saves = chapter_saves(&w.dir);
    assert!(saves.contains_key(&0), "序章の保存");
    assert!(saves.contains_key(&ix("power")), "第2章の保存");
    jump(&mut w, ix("drone"));
    run_for(&mut w, 0.3);
    w.save();
    drop(w);
    restore_chapter(&t.dir, ix("power")).expect("戻せる");
    let w2 = t.load();
    assert_eq!(ch(&w2), ix("power"));
    assert!(t.dir.join("chapters").join("_before").join("world.json").exists(), "戻す前のファイルも残す");
}
