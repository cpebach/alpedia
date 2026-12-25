//! 定義の読み込み（資源・素材・機器・惑星・プレイヤー）。sauce/base と MOD の JSON を重ねる。担当：機器。
//!
//! 本体の基本定義は sauce/base/<分類>/*.json、MOD は mods/<MOD名>/<分類>/*.json に同じ形で置く。
//! 定義に "extends": "<今ある ID>" を書くと、その定義を引き継いで違う所だけ書き換えられる。
//! 足りない項目は分類ごとの既定値（DEFAULTS_JSON）で埋める。

use std::path::{Component, Path, PathBuf};

use indexmap::IndexMap;

use super::paint;

use crate::util::val::{as_f64, read_json, truthy};
use crate::util::{paths, Dict, Val, ValExt};

pub const CATEGORIES: [&str; 5] = ["resources", "materials", "devices", "planets", "players"];

/// 機器の定義の type に使える物
pub const REQUIRED_TYPES: [&str; 20] = [
    "thruster", "tank", "pipe", "valve", "battery", "generator", "crank", "computer", "actuator", "processor", "seat",
    "air_vent", "antenna", "anchor", "light", "decoupler", "custom", "rail", "wheel", "door",
];

/// 分類ごとの既定値（足りない項目はここから補う）
const DEFAULTS_JSON: &str = r#"{
 "resources": {"name": "", "density": 1000.0, "fluid": false, "color": [0.8, 0.8, 0.8]},
 "materials": {"name": "", "color": [0.7, 0.7, 0.7], "texture": null, "opacity": 1.0, "density": 1000.0,
   "stiffness": 0.8, "joint_stiffness": 0.8, "break_distance": 0.05, "yield_strain": 0.1, "plasticity": 0.0,
   "damping": 0.02, "friction": 0.6, "rebond": false, "rebond_distance": 0.2, "cost": {}},
 "devices": {"name": "", "type": "pipe", "material": "steel", "color": [0.5, 0.5, 0.55], "texture": null,
   "power": "none", "power_use": 0.0, "pipe_port": false, "directional": false, "params": {}, "cost": {}},
 "planets": {"name": "", "radius": 500.0, "surface_gravity": 9.81, "color": [0.45, 0.55, 0.35], "texture": null,
   "noise_amp": 8.0, "noise_freq": 3.0, "seed": 0, "dig_resource": "ore", "atmosphere_pressure": 101.3, "terrain": "sphere"},
 "players": {"name": "", "color": [0.9, 0.75, 0.6], "model": null, "texture": null, "height": 1.8, "radius": 0.35,
   "walk_speed": 5.0, "jump_speed": 5.0, "jetpack_accel": 15.0, "jetpack_fuel_rate": 1.0, "reach": 8.0}
}"#;

/// 分類ごとの既定値
pub fn defaults() -> Val {
    serde_json::from_str(DEFAULTS_JSON).unwrap_or(Val::Null)
}

/// base に over を深く重ねた新しい辞書（"extends"・"override" は捨てる）
pub fn deep_merge(base: &Val, over: &Dict) -> Dict {
    let mut out = base.as_object().cloned().unwrap_or_default();
    for (k, v) in over {
        if k == "extends" || k == "override" {
            continue;
        }
        let nv = match (v.as_object(), out.get(k).and_then(|c| c.as_object())) {
            // 値段は継ぎ足さずに置き換える（コンクリートに岩の値段が足されないように。X-82）
            (Some(vd), Some(_)) if k != "cost" => Val::Object(deep_merge(&out[k], vd)),
            _ => v.clone(),
        };
        out.insert(k.clone(), nv);
    }
    out
}

/// 素材の物理の値（よく使うので型つきで持つ）
#[derive(Clone, Debug, Default)]
pub struct MaterialDef {
    pub stiffness: f64,
    pub joint_stiffness: f64,
    pub break_distance: f64,
    pub yield_strain: f64,
    pub plasticity: f64,
    pub density: f64,
    pub damping: f64,
    pub friction: f64,
    pub rebond: bool,
    pub rebond_distance: f64,
}

impl MaterialDef {
    /// 素材の定義（辞書）から
    pub fn of(d: &Val) -> MaterialDef {
        let dflt = defaults();
        let m = &dflt["materials"];
        let f = |k: &str| d.get(k).and_then(as_f64).unwrap_or_else(|| m.f(k, 0.0));
        MaterialDef {
            stiffness: f("stiffness"),
            joint_stiffness: f("joint_stiffness"),
            break_distance: f("break_distance"),
            yield_strain: f("yield_strain"),
            plasticity: f("plasticity"),
            density: f("density"),
            damping: f("damping"),
            friction: f("friction"),
            rebond: d.b("rebond", false),
            rebond_distance: f("rebond_distance"),
        }
    }
}

/// 定義の一覧（読み込んだ後は変えない。`Arc<Registry>` で共有する）
pub struct Registry {
    /// 分類 → id → 定義
    pub defs: IndexMap<String, IndexMap<String, Val>>,
    pub loaded_mods: Vec<String>,
    pub errors: Vec<String>,
    pub mats: std::collections::HashMap<String, MaterialDef>,
}

impl Default for Registry {
    fn default() -> Self {
        Registry::new()
    }
}

/// pathlib と同じように "." を消した文字列
fn norm_path(p: &Path) -> String {
    let mut out = PathBuf::new();
    for c in p.components() {
        if c != Component::CurDir {
            out.push(c.as_os_str());
        }
    }
    out.to_string_lossy().into_owned()
}

/// Python の str(値)（エラーの文に使う）
fn py_str(v: &Val) -> String {
    match v {
        Val::Null => "None".into(),
        Val::Bool(b) => if *b { "True".into() } else { "False".into() },
        Val::String(s) => s.clone(),
        o => o.to_string(),
    }
}

/// 定義の id を文字にする（数の id も使えるように）
fn id_str(v: &Val) -> String {
    match v {
        Val::String(s) => s.clone(),
        o => py_str(o),
    }
}

static ROCK: std::sync::OnceLock<MaterialDef> = std::sync::OnceLock::new();
static ROCK_VAL: std::sync::OnceLock<Val> = std::sync::OnceLock::new();

impl Registry {
    /// 空の一覧（分類だけある）
    pub fn new() -> Registry {
        let mut defs = IndexMap::new();
        for c in CATEGORIES {
            defs.insert(c.to_string(), IndexMap::new());
        }
        Registry { defs, loaded_mods: vec![], errors: vec![], mats: Default::default() }
    }

    /// sauce/base と、有効な MOD（mods/<名前>/）の定義を読む
    pub fn load(enabled_mods: &[String]) -> Registry {
        let mut r = Registry::new();
        r.load_tree(&paths::base_defs(), "base", true);
        let mods_root = paths::mods();
        for m in enabled_mods {
            let mdir = mods_root.join(m);
            if !mdir.is_dir() {
                r.err(format!("MOD '{m}' が mods/ に見つかりません"));
                continue;
            }
            let mut meta = Val::Object(Dict::new());
            let mj = mdir.join("mod.json");
            if mj.exists() {
                match read_json(&mj) {
                    Ok(v) => {
                        if v.is_object() {
                            meta = v;
                        }
                    }
                    Err(e) => {
                        r.err(format!("MOD '{m}' の mod.json が読めません: {e}"));
                        continue;
                    }
                }
            }
            log::info!(target: "registry", "MOD 読み込み開始: {} {}", meta.s("name", m), py_str(meta.get("version").unwrap_or(&Val::from(""))));
            let n = r.load_tree(&mdir, m, false);
            r.loaded_mods.push(m.clone());
            log::info!(target: "registry", "MOD 読み込み完了: {m}（{n} 件）");
        }
        let counts: Vec<String> = CATEGORIES.iter().map(|c| format!("'{c}': {}", r.defs[*c].len())).collect();
        log::info!(target: "registry", "定義数: {{{}}}", counts.join(", "));
        r.refresh_materials();
        r
    }

    /// 素材の型つきの値を作り直す（定義を足した後に呼ぶ）
    pub fn refresh_materials(&mut self) {
        self.mats = self.defs["materials"].iter().map(|(k, v)| (k.clone(), MaterialDef::of(v))).collect();
    }

    fn err(&mut self, msg: String) {
        log::error!(target: "registry", "{msg}");
        self.errors.push(msg);
    }

    fn load_tree(&mut self, root: &Path, source: &str, allow_override: bool) -> usize {
        let mut count = 0;
        for cat in CATEGORIES {
            let d = root.join(cat);
            if !d.is_dir() {
                continue;
            }
            let mut files: Vec<PathBuf> = std::fs::read_dir(&d)
                .map(|it| it.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().map_or(false, |x| x == "json") && p.is_file()).collect())
                .unwrap_or_default();
            #[cfg(windows)]
            files.sort_by_key(|p| p.to_string_lossy().to_lowercase()); // Windows の pathlib と同じ順（大文字・小文字を区別しない）
            #[cfg(not(windows))]
            files.sort();
            for f in files {
                let fname = f.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                let data = match std::fs::read(&f) {
                    Ok(b) => {
                        let text = String::from_utf8_lossy(&b).into_owned();
                        let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
                        match serde_json::from_str::<Val>(&text) {
                            Ok(v) => v,
                            Err(e) => {
                                self.err(format!("[{source}] {fname} の JSON 解析に失敗: {e}"));
                                continue;
                            }
                        }
                    }
                    Err(e) => {
                        self.err(format!("[{source}] {fname} の JSON 解析に失敗: {e}"));
                        continue;
                    }
                };
                let items = match data {
                    Val::Array(l) => l,
                    v => vec![v],
                };
                for item in items {
                    if self.add(cat, &item, root, source, allow_override, &fname) {
                        count += 1;
                    }
                }
            }
        }
        count
    }

    /// 定義を 1 つ足す（MOD・テストから使ってもよい）。足せたら true
    pub fn add(&mut self, cat: &str, item: &Val, root: &Path, source: &str, allow_override: bool, fname: &str) -> bool {
        let Some(item) = item.as_object().filter(|d| d.contains_key("id")) else {
            self.err(format!("[{source}] {cat}/{fname}: 'id' のない定義をスキップ"));
            return false;
        };
        let ids = id_str(&item["id"]);
        if !self.defs.contains_key(cat) {
            self.defs.insert(cat.to_string(), IndexMap::new());
        }
        let mut merged = if let Some(ext) = item.get("extends") {
            match self.defs[cat].get(&id_str(ext)) {
                None => {
                    self.err(format!("[{source}] {cat}/{ids}: 継承元 '{}' が存在しません", py_str(ext)));
                    return false;
                }
                Some(parent) => deep_merge(parent, item),
            }
        } else {
            let d = defaults();
            deep_merge(d.get(cat).unwrap_or(&Val::Null), item)
        };
        let over = item.get("override").map_or(false, truthy);
        if self.defs[cat].contains_key(&ids) && !(allow_override || over) {
            self.err(format!("[{source}] {cat}/{ids}: 既存IDと重複（上書きするには \"override\": true）"));
            return false;
        }
        if cat == "devices" {
            let t = merged.get("type");
            let ok = t.and_then(|t| t.as_str()).map_or(false, |s| REQUIRED_TYPES.contains(&s));
            if !ok {
                let tn = t.map(py_str).unwrap_or_else(|| "None".into());
                self.err(format!("[{source}] devices/{ids}: 未知の type '{tn}'"));
                return false;
            }
        }
        // テクスチャ・モデルのパスを解決
        for key in ["texture", "model"] {
            let Some(v) = item.get(key) else { continue };
            if !truthy(v) {
                continue;
            }
            let vs = py_str(v);
            let vp = Path::new(&vs);
            let mut p: Option<PathBuf> = Some(if vp.is_absolute() { vp.to_path_buf() } else { root.join(vp) });
            if !p.as_ref().map_or(false, |x| x.exists()) {
                let p2 = paths::sauce().join(vp);
                if p2.exists() {
                    p = Some(p2);
                } else if cat == "players" {
                    // 人物の見た目（VRM など）が無いだけなら止めない：箱の体で遊べるようにする
                    log::warn!(target: "registry", "[{source}] {cat}/{ids}: {key} '{vs}' が見つかりません（箱の体で表示します）");
                    p = None;
                } else {
                    self.err(format!("[{source}] {cat}/{ids}: {key} '{vs}' が見つかりません"));
                    p = None;
                }
            }
            merged.insert(key.to_string(), match p {
                Some(p) => Val::String(norm_path(&p)),
                None => Val::Null,
            });
        }
        let name = match merged.get("name") {
            Some(n) if truthy(n) => n.clone(),
            _ => item["id"].clone(),
        };
        merged.insert("name".into(), name);
        merged.insert("_source".into(), Val::String(source.to_string()));
        if cat == "materials" {
            self.mats.insert(ids.clone(), MaterialDef::of(&Val::Object(merged.clone())));
        }
        self.defs.get_mut(cat).unwrap().insert(ids, Val::Object(merged));
        true
    }

    /// 定義（無ければ None）。塗った素材（"素材#rrggbb"。X-80）は元の素材の定義
    pub fn get(&self, cat: &str, id: &str) -> Option<&Val> {
        self.defs.get(cat)?.get(if cat == "materials" { paint::base(id) } else { id })
    }

    /// 素材の定義（無ければ "rock"）
    pub fn material_val(&self, id: &str) -> &Val {
        let m = &self.defs["materials"];
        if let Some(x) = m.get(paint::base(id)) {
            if truthy(x) {
                return x;
            }
        }
        m.get("rock").unwrap_or_else(|| ROCK_VAL.get_or_init(|| defaults()["materials"].clone()))
    }

    /// 素材の色（塗ってあれば塗った色）
    pub fn material_color(&self, id: &str) -> [f64; 3] {
        paint::color(id).or_else(|| self.material_val(id).v3("color")).unwrap_or([0.6; 3])
    }

    /// 素材の物理の値（無ければ "rock"、それも無ければ既定値）
    pub fn material(&self, id: &str) -> &MaterialDef {
        if let Some(m) = self.mats.get(paint::base(id)) {
            return m;
        }
        if let Some(m) = self.mats.get("rock") {
            return m;
        }
        ROCK.get_or_init(|| MaterialDef::of(&defaults()["materials"]))
    }

    /// 機器の定義（無ければ None）
    pub fn device(&self, id: &str) -> Option<&Val> {
        self.defs.get("devices")?.get(id)
    }

    /// 機器の種類（定義の type）
    pub fn device_type(&self, id: &str) -> Option<&str> {
        self.device(id).and_then(|d| d.get("type")).and_then(|t| t.as_str())
    }

    /// 資源 ID → 表示名（硫黄鉱石 など）
    pub fn res_name(&self, id: &str) -> String {
        if let Some(r) = self.get("resources", id) {
            if truthy(r) {
                return match r.get("name") {
                    Some(n) => py_str(n),
                    None => id.to_string(),
                };
            }
        }
        id.to_string()
    }

    /// {資源ID: 量} → 「鉄 100、機械部品 5」（量が 0 の物は書かない）
    pub fn res_text<'a>(&self, amounts: impl IntoIterator<Item = (&'a String, &'a f64)>, sep: &str) -> String {
        let mut parts = Vec::new();
        for (k, v) in amounts {
            if *v != 0.0 {
                parts.push(format!("{} {:.0}", self.res_name(k), v));
            }
        }
        parts.join(sep)
    }

    /// 建築用の選択肢（素材 → 機器の順）：(種類, id)
    pub fn palette(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![];
        for k in self.defs["materials"].keys() {
            out.push(("material", k.clone()));
        }
        for k in self.defs["devices"].keys() {
            out.push(("device", k.clone()));
        }
        out
    }

    /// その資源が流れる物（燃料・空気・水など）か
    pub fn is_fluid(&self, res: &str) -> bool {
        if let Some(r) = self.get("resources", res) {
            if truthy(r) {
                return r.b("fluid", false);
            }
        }
        res == "fuel" || res == "air" || res == "water"
    }

    /// 資源 1 単位の重さ（kg。資源の "unit_mass"、無ければ 1）
    pub fn unit_mass(&self, res: &str) -> f64 {
        match self.get("resources", res) {
            Some(d) if !d.is_null() => match d.get("unit_mass") {
                Some(u) if !u.is_null() => as_f64(u).unwrap_or(1.0),
                _ => 1.0,
            },
            _ => 1.0,
        }
    }

    /// 資源の中身の重さ（kg）
    pub fn contents_mass(&self, cont: &Dict) -> f64 {
        cont.iter().map(|(k, v)| as_f64(v).unwrap_or(0.0).max(0.0) * self.unit_mass(k)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn merge_and_extends() {
        let mut r = Registry::new();
        let root = PathBuf::from(".");
        assert!(r.add("devices", &json!({"id": "thruster", "type": "thruster", "params": {"thrust": 10, "fuel": "fuel"}}), &root, "t", true, "x"));
        assert!(r.add("devices", &json!({"id": "jet", "extends": "thruster", "params": {"thrust": 5}}), &root, "t", true, "x"));
        let j = r.device("jet").unwrap();
        assert_eq!(j["params"]["thrust"], 5);
        assert_eq!(j["params"]["fuel"], "fuel");
        assert_eq!(j["name"], "thruster", "名前も引き継ぐ（元と同じ）");
        assert!(j.get("extends").is_none());
        assert!(!r.add("devices", &json!({"id": "bad", "type": "zzz"}), &root, "t", true, "x"));
        assert!(!r.add("devices", &json!({"id": "jet", "type": "pipe"}), &root, "m", false, "x"), "重複");
        assert!(r.add("devices", &json!({"id": "jet", "type": "pipe", "override": true}), &root, "m", false, "x"));
        assert_eq!(r.errors.len(), 2);
        assert_eq!(r.material("nothing").density, 1000.0);
    }

    #[test]
    fn res_text_skips_zero() {
        let mut r = Registry::new();
        r.add("resources", &json!({"id": "iron", "name": "鉄"}), Path::new("."), "t", true, "x");
        let mut m = IndexMap::new();
        m.insert("iron".to_string(), 100.4);
        m.insert("parts".to_string(), 0.0);
        m.insert("ore".to_string(), 5.0);
        assert_eq!(r.res_text(&m, "、"), "鉄 100、ore 5");
    }
}
