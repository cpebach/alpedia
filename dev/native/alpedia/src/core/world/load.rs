//! ワールド：作る・読み込む（MOD・定義・惑星・構築物・プレイヤー）。担当：ワールド。

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;

use super::needs::{self, ConstructNeeds, PlanetNeeds, RegistryNeeds};
use super::{default_settings, missing_references, read_json, write_json, World, WorldCache};
use crate::core::construct::Construct;
use crate::core::hooks::AddonRef;
use crate::core::planet::Planet;
use crate::core::player::Player;
use crate::core::registry::Registry;
use crate::util::v3::{self, V3};
use crate::util::{Dict, Val, ValExt};

/// 読み込みの失敗（MOD・定義のエラーの一覧。1 つでもあればワールドを始めない）
#[derive(Clone, Debug)]
pub struct LoadError {
    pub errors: Vec<String>,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ワールドを読み込めません:\n{}", self.errors.join("\n"))
    }
}

impl From<LoadError> for String {
    fn from(e: LoadError) -> String {
        e.to_string()
    }
}

impl World {
    /// 中身の無いワールド（読み込む前・テスト用）。プレイヤーは原点に 1 人
    pub fn new(name: &str, dir: PathBuf, cfg: Val) -> World {
        let ph = cfg.get("physics").cloned().unwrap_or(Val::Null);
        let substeps = ph.i("substeps", 3).max(1) as usize;
        let iters = ph.i("iterations", 2).max(1) as usize;
        let mut reg = Registry::default();
        // プレイヤーの見た目の既定（定義を読み込む前でも動けるように）
        let mut players = IndexMap::new();
        players.insert("default".to_string(), default_player_def());
        reg.defs.insert("players".into(), players);
        let reg = Arc::new(reg);
        let p = Player::new(default_player_def(), [0.0; 3]);
        World {
            name: name.to_string(),
            cfg,
            dir,
            net: None,
            time: 0.0,
            time_scale: 1.0,
            constructs: IndexMap::new(),
            planets: vec![],
            players: vec![p],
            actor: 0,
            msgs: VecDeque::new(),
            input_keys: HashSet::new(),
            registry: reg,
            settings: default_settings(),
            addons: vec![],
            mods: vec![],
            substeps,
            iters,
            runner: Default::default(),
            radio: Default::default(),
            cache: WorldCache::default(),
        }
    }

    /// saves/<name> を読み込む
    pub fn load(name: &str, cfg: Val) -> Result<World, LoadError> {
        World::load_dir(name, crate::util::paths::world_dir(name), cfg, None)
    }

    /// dir のワールドを読み込む。addons を渡すと MOD のプログラムの代わりにそれを使う（テスト用。mods.json も書かない）
    pub fn load_dir(name: &str, dir: PathBuf, cfg: Val, addons: Option<Vec<AddonRef>>) -> Result<World, LoadError> {
        let err = |m: String| LoadError { errors: vec![m] };
        if !dir.exists() {
            return Err(err(format!("ワールド '{name}' がありません: {}", dir.display())));
        }
        let mut w = World::new(name, dir.clone(), cfg);
        for sub in ["scripts", "exports", "imports"] {
            let _ = std::fs::create_dir_all(dir.join(sub));
        }
        let given = addons.is_some();
        w.cache.given_addons = given;
        let s = read_json(&dir.join("world.json"), Val::Object(Dict::new()));
        let mods0: Vec<String> = read_json(&dir.join("mods.json"), serde_json::json!({"enabled": []}))
            .list("enabled").iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
        // 依存する MOD（mod.json の requires）を足す
        let (mods, added, missing) = needs::modmeta::resolve(&mods0);
        if !added.is_empty() && !given {
            log::info!(target: "world", "依存する MOD を足しました: {added:?}");
            let _ = write_json(&dir.join("mods.json"), &serde_json::json!({"enabled": mods}));
        }
        w.mods = mods.clone();
        // MOD はここで一括で読み込む（定義・プログラム）。エラーがあればワールドを始めない
        let mut reg = Registry::load(&mods);
        for (mid, parent) in &missing {
            reg.errors.push(format!("MOD '{}' に必要な MOD '{mid}' が mods/ にありません", needs::modmeta::name_of(parent)));
        }
        let mut errors = std::mem::take(&mut reg.errors);
        let loaded = reg.loaded_mods.clone();
        let reg = Arc::new(reg);
        w.registry = reg.clone();
        match addons {
            Some(a) => w.addons = a,
            None => match crate::mods::world_addons(&loaded) {
                Ok(a) => w.addons = a,
                Err(e) => errors.extend(e),
            },
        }
        let sd = s.as_object().cloned().unwrap_or_default();
        if needs::survival::mode_of(&sd) == "survival" && !w.has_addon("survival") {
            w.addons.insert(0, needs::survival::rules()); // 本体の遊び方（MOD ではない）
        }
        if !w.has_addon("rail") {
            // レールと車輪（本体の機能。MOD ではない）：車輪のある構築物をレールに沿って走らせる
            w.addons.push(needs::rail::addon());
        }
        let mut extra: Vec<String> = vec![];
        for a in &w.addons {
            if let Ok(b) = a.try_borrow() {
                extra.extend(b.settings_keys().iter().map(|k| k.to_string()));
            }
        }
        for m in crate::core::savefmt::check_world(&s, &extra) {
            log::warn!(target: "world", "保存形式: {m}");
        }
        // 既定値に重ねる（cleanup は中まで）
        let mut settings = default_settings();
        let dcl = settings.get("cleanup").cloned().unwrap_or(Val::Null);
        for (k, v) in &sd {
            settings.insert(k.clone(), v.clone());
        }
        let mut cl = dcl.as_object().cloned().unwrap_or_default();
        if let Some(Val::Object(o)) = sd.get("cleanup") {
            for (k, v) in o {
                cl.insert(k.clone(), v.clone());
            }
        }
        settings.insert("cleanup".into(), Val::Object(cl));
        w.time = settings.f("time", 0.0);
        w.settings = settings;
        let cons_v = read_json(&dir.join("constructs.json"), Val::Array(vec![]));
        let cons: Vec<Val> = cons_v.as_array().cloned().unwrap_or_default();
        errors.extend(missing_references(&reg, &w.settings, &cons));
        if !errors.is_empty() {
            return Err(LoadError { errors });
        }
        // 惑星
        let entries: Vec<Val> = w.settings.list("planets").to_vec();
        for pd in &entries {
            let id = pd.s("def", "");
            let base = reg.get("planets", id).cloned().unwrap_or(Val::Null);
            let ov = pd.get("override").cloned().unwrap_or(Val::Null);
            let pos = pd.v3("position").unwrap_or([0.0; 3]);
            let mut p = Planet::make(&base, pos, &ov).map_err(err)?;
            p.craters = pd.list("craters").iter().filter_map(|c| {
                let a = c.as_array()?;
                (a.len() >= 4).then(|| [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0),
                                        a[3].as_f64().unwrap_or(0.0)])
            }).collect();
            p.defn_override = ov;
            w.planets.push(p);
        }
        w.setup_orbits(&entries);
        // 構築物
        let spawn = read_json(&dir.join("spawn.json"), Val::Object(Dict::new()));
        for cd in &cons {
            for m in crate::core::savefmt::check_construct(cd) {
                log::warn!(target: "world", "保存形式: {m}");
            }
        }
        for m in crate::core::savefmt::check_spawn(&spawn) {
            log::warn!(target: "world", "保存形式: {m}");
        }
        for cd in &cons {
            let id = cd.s("id", "").to_string();
            let sp = spawn.get(&id).cloned().unwrap_or(Val::Object(Dict::new()));
            match Construct::from_save(reg.clone(), cd, &sp) {
                Ok(c) => {
                    w.constructs.insert(c.id.clone(), c);
                }
                Err(e) => log::error!(target: "world", "構築物 {id} の読み込みに失敗: {e}"),
            }
        }
        // プレイヤー：見た目は 保存されていたもの → ワールド設定の見た目 → 宇宙飛行士 の順に、定義があるもの
        let pj = read_json(&dir.join("player.json"), Val::Null);
        let cands = [pj.s("def", "").to_string(), w.settings.s("player", "").to_string(), "default".to_string()];
        let pick = cands.into_iter().find(|d| !d.is_empty() && reg.get("players", d).is_some()).unwrap_or_else(|| "default".into());
        let mut player = w.make_player(&pick, None);
        if crate::util::val::truthy(&pj) {
            for m in crate::core::savefmt::check_player(&pj) {
                log::warn!(target: "world", "保存形式: {m}");
            }
            player.load_save(&pj);
        }
        w.players = vec![player];
        w.actor = 0;
        w.each_addon(|a, w| a.on_load(w));
        if w.settings.remove("starter_sample").map_or(false, |v| crate::util::val::truthy(&v)) {
            w.place_starter_sample();
        }
        w.refresh_script_readme();
        log::info!(target: "world", "ワールド '{}' を読み込み: 構築物 {}, 惑星 {}, MOD {:?}", w.name, w.constructs.len(), w.planets.len(), w.mods);
        w.message(&format!("ワールド「{}」を読み込みました", w.name));
        if !added.is_empty() && !given {
            let names: Vec<String> = added.iter().map(|m| needs::modmeta::name_of(m)).collect();
            w.message(&format!("必要な MOD を足しました: {}", names.join("、")));
        }
        Ok(w)
    }

    /// 中身の無いワールドを作る（惑星＋月＋小惑星、クリエイティブ、MOD 無し）。
    /// 要る：新しいワールドの作り方の本体は newworld（スクリプトの担当。MOD の world の設定も使う）
    pub fn create_empty(dir: &Path, name: &str) -> Result<(), String> {
        std::fs::create_dir_all(dir.join("scripts")).map_err(|e| e.to_string())?;
        let mut s = default_settings();
        s.insert("name".into(), Val::from(name));
        s.insert("format".into(), Val::from(crate::core::savefmt::FORMAT));
        s.insert("planets".into(), Val::Array(super::default_bodies("terra", true, true)));
        s.insert("starter_sample".into(), Val::Bool(true));
        write_json(&dir.join("world.json"), &Val::Object(s))?;
        write_json(&dir.join("mods.json"), &serde_json::json!({"enabled": []}))
    }

    /// scripts/README.txt を今の版の説明に合わせる（古いワールドに古い説明が残らないように）
    pub fn refresh_script_readme(&self) {
        let Some(text) = needs::content::script_readme() else { return };
        let p = self.dir.join("scripts").join("README.txt");
        if !p.parent().map_or(false, |d| d.is_dir()) {
            return;
        }
        if std::fs::read_to_string(&p).ok().as_deref() != Some(text) {
            if let Err(e) = std::fs::write(&p, text) {
                log::warn!(target: "world", "README.txt を更新できません: {e}");
            }
        }
    }

    /// 新しく始めたクリエイティブ：出現地点のそばに見本の「はじめのロケット」を置く
    pub fn place_starter_sample(&mut self) {
        let bp = crate::util::paths::sauce().join("blueprints").join("starter_rocket.alp.json");
        if !bp.exists() {
            return;
        }
        let data = match needs::objio::import_construct(&self.registry, &bp) {
            Ok(d) => d,
            Err(e) => {
                log::error!(target: "world", "見本のロケットを置けません: {e}");
                return;
            }
        };
        let ppos = self.player().pos;
        let pl = self.nearest_planet(ppos);
        let up = pl.map_or([0.0, 1.0, 0.0], |i| self.planets[i].up(ppos));
        let mut side = v3::cross(up, [0.0, 0.0, 1.0]);
        if v3::norm(side) < 1e-6 {
            side = v3::cross(up, [1.0, 0.0, 0.0]);
        }
        let side = v3::unit(side);
        let mut pos: V3 = [ppos[0] + side[0] * 4.0, ppos[1] + side[1] * 4.0, ppos[2] + side[2] * 4.0 + 3.0];
        if let Some(i) = pl {
            let d = self.planets[i].sdf(&[pos])[0];
            pos = v3::add(v3::madd(pos, up, -d), v3::scl(up, 0.3));
        }
        if self.place_import(data, Some(pos), None).is_some() {
            self.message("見本の「はじめのロケット」を置きました。座って Space で点火（F8 の設計図にもあります）");
        }
    }
}

/// プレイヤーの定義の既定（registry の defaults と同じ）
pub fn default_player_def() -> Val {
    serde_json::json!({"id": "default", "name": "default", "color": [0.9, 0.9, 0.9], "model": null, "texture": null, "height": 1.8,
                       "radius": 0.35, "walk_speed": 5.0, "jump_speed": 5.0, "jetpack_accel": 15.0, "jetpack_fuel_rate": 1.0, "reach": 8.0})
}
