//! ワールド：読み込み・保存・シミュレーション・編集操作。担当：ワールド。
//!
//! saves/<ワールド名>/
//!     world.json       ワールド設定（惑星・自動削除・クリエイティブ等）
//!     constructs.json  構築物のデータ（ボクセル・機器・結合・資源）
//!     spawn.json       構築物の初期位置・初期速度・向き
//!     mods.json        このワールドに適用する MOD
//!     player.json      プレイヤーの状態
//!     scripts/         コンピューター用 Python スクリプト
//!     exports/         OBJ 出力先
//!     imports/         OBJ 読み込み元

pub mod load;
pub mod step;
pub mod edit;
pub mod interact;
pub mod query;
pub mod space;
pub mod orbit;
pub mod sun;
pub mod places;
pub mod seatbar;
pub mod flight;
pub mod decouple;
pub mod players;


use std::cell::{Ref, RefCell, RefMut};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;

use crate::core::construct::Construct;
use crate::core::hooks::{Addon, AddonRef};
use crate::core::planet::Planet;
use crate::core::player::Player;
use crate::core::registry::Registry;
use crate::land::{city::CitySystem, megalopolis::MegaSystem};
use crate::util::{v3, Dict, Val};

/// マルチプレイの役（ホスト・参加者）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetRole {
    Host,
    Client,
}

/// マルチプレイのつなぎ（`crate::net` が実装する）
pub trait NetLink {
    fn role(&self) -> NetRole;
    /// 参加者からホストへ（またはホストから全員へ）メッセージを送る
    fn send(&mut self, msg: Val);
    /// このワールドを保存してよいか（参加者は保存しない）
    fn can_save(&self) -> bool;
    /// 保存のときに足す物（ホスト：参加した人の players.json）
    fn save_extra(&mut self, world: &World) {
        let _ = world;
    }
}

/// ワールド
pub struct World {
    pub name: String,
    /// config/settings.json
    pub cfg: Val,
    pub dir: PathBuf,
    pub net: Option<Box<dyn NetLink>>,
    pub time: f64,
    pub time_scale: f64,
    /// 構築物（id → 構築物。入れた順）
    pub constructs: IndexMap<String, Construct>,
    pub planets: Vec<Planet>,
    /// プレイヤー。0 番がこの PC の人、ほかは参加した人
    pub players: Vec<Player>,
    /// 今の操作の主（players の番号。参加した人の操作をするときに入れ替える）
    pub actor: usize,
    /// メッセージ（時刻, 文）。8 個まで
    pub msgs: VecDeque<(f64, String)>,
    /// この PC の人が座っている間に押しているキー
    pub input_keys: HashSet<String>,
    pub registry: Arc<Registry>,
    /// world.json（既定値に重ねた物）
    pub settings: Dict,
    /// 街と集落（world.json の "towns" が false なら無い）
    pub city: Option<Rc<RefCell<CitySystem>>>,
    /// 大都市圏と鉄道・港（同じ）
    pub mega: Option<Rc<RefCell<MegaSystem>>>,
    /// 口（core::hooks）で動く物：陸の仕組み（crate::land）・サバイバル・レール・MOD
    pub addons: Vec<AddonRef>,
    pub mods: Vec<String>,
    pub substeps: usize,
    pub iters: usize,
    /// ゲーム内のプログラムを動かす仕組み（`crate::script`）
    pub runner: crate::script::ScriptRunner,
    /// 無線（アンテナ）
    pub radio: crate::core::radio::RadioBus,
    /// 計算の覚え（中身は担当が決める）
    pub cache: WorldCache,
}

/// ワールドの計算の覚え（担当：ワールド）
#[derive(Default)]
pub struct WorldCache {
    /// 構築物の外側の球（このティックの間は使い回す。0.25 秒ごとに作り直す）
    pub bnd: Option<Bounds>,
    pub bnd_t: Option<f64>,
    /// 機能処理の距離より遠い構築物（0.25 秒ごとに見直す）
    pub far: std::collections::HashSet<String>,
    pub far_t: Option<f64>,
    pub far_n: Option<usize>,
    pub far_prev: std::collections::HashSet<String>,
    /// 結合のつなぎ直し・自動削除の時計
    pub rebond_t: f64,
    pub cleanup_t: f64,
    /// マップの訪れた場所を見る時計
    pub visit_t: f64,
    /// プログラムの中のキーの名前（パス → (更新時刻, キー)）
    pub script_keys: std::collections::HashMap<PathBuf, (std::time::SystemTime, Vec<String>)>,
    /// テストなどで拡張を渡して読み込んだ（MOD のプログラムを読まない・mods.json を書かない）
    pub given_addons: bool,
}

/// 構築物の外側の球の一覧
#[derive(Clone, Debug, Default)]
pub struct Bounds {
    /// 作ったときの構築物の数
    pub n: usize,
    /// 空でない構築物の id
    pub ids: Vec<String>,
    /// 中心・半径＋ボクセルの大きさ・半径
    pub c: Vec<crate::util::v3::V3>,
    pub rr: Vec<f64>,
    pub r0: Vec<f64>,
    /// id → 番号
    pub at: std::collections::HashMap<String, usize>,
}

/// world.json の既定値
pub fn default_settings() -> Dict {
    let v = serde_json::json!({
        "voxel_size": 0.5,
        "gravity_scale": 1.0,
        "cleanup": {"enabled": true, "distance": 1500.0, "seconds": 60.0, "max_vertices": 400, "check_interval": 5.0},
        "player": "default",
        "planets": [{"def": "earth", "position": [0, 0, 0]}],
        // 完全剛体モード（構築物は丸ごと1つの剛体）が既定：やわらかいブロックの計算は重いので、ローエンドでも遊べるように
        "full_rigid": true,
        // 街・村・大都市・線路・道路を作る（false なら自然だけの惑星）
        "towns": true,
    });
    match v {
        Val::Object(d) => d,
        _ => Dict::new(),
    }
}

/// 新しいワールドの月（ルナ）
pub fn moon() -> Val {
    serde_json::json!({"def": "luna", "position": [0, 0, 60000], "craters": []})
}

/// 新しいワールドの小惑星 3 つ。月・小惑星・洞窟のいちばん奥では星鉱石が採れる
pub fn asteroids() -> Vec<Val> {
    vec![
        serde_json::json!({"def": "asteroid", "position": [78000, 22500, -45000], "craters": [], "override": {"name": "小惑星A", "seed": 21}}),
        serde_json::json!({"def": "asteroid", "position": [-87000, -12000, 39000], "craters": [],
                           "override": {"name": "小惑星B", "seed": 22, "radius": 300}}),
        serde_json::json!({"def": "asteroid", "position": [37500, 52500, 97500], "craters": [],
                           "override": {"name": "小惑星C", "seed": 23, "radius": 550}}),
    ]
}

/// 太陽の、アースから見た距離（m）と 1 周の秒数。1 周＝アースの 1 公転＝1 日（アースは自転しない）。
/// 周期を短くしすぎると、アースが月（60 km 先）をつなぎとめておける範囲（ヒル半径。60 分で約 75 km）が月より狭くなる
pub const SUN_DIST: f64 = 4.0e6;
pub const SUN_PERIOD: f64 = 3600.0;

/// 太陽。読み込みのとき、恒星の無いワールドの天体の最後に足す（core/world/load.rs）。
/// アースを親にした円軌道だが、天動説ではない（core/world/orbit.rs の「座標の考え方」）。
/// 始めは午前（昼の景色の陰影と同じ向き）。軸はほぼ水平：出現地点（北極 +Y）にも昼と夜が来るように
pub fn sun() -> Val {
    let d = v3::scl(v3::unit([0.35, 0.85, 0.4]), SUN_DIST);
    serde_json::json!({"def": "sun", "position": d, "craters": [],
                       "orbit": {"around": 0, "axis": [-0.4, -0.15, 0.35], "period": SUN_PERIOD}})
}

/// 新しいワールドの天体：選んだ惑星＋月＋小惑星 3 つ
pub fn default_bodies(main: &str, moon_: bool, asteroids_: bool) -> Vec<Val> {
    let mut out = vec![serde_json::json!({"def": main, "position": [0, 0, 0], "craters": []})];
    if moon_ {
        out.push(moon());
    }
    if asteroids_ {
        out.extend(asteroids());
    }
    out
}

/// JSON を読む（無ければ既定値。壊れていればログに出して既定値）
pub fn read_json(path: &std::path::Path, default: Val) -> Val {
    if !path.exists() {
        return default;
    }
    match crate::util::val::read_json(path) {
        Ok(v) => v,
        Err(e) => {
            log::error!(target: "world", "{} の読み込みに失敗: {e}", path.file_name().and_then(|n| n.to_str()).unwrap_or("?"));
            default
        }
    }
}

/// JSON を書く（別名に書いてから置き換える）
pub fn write_json(path: &std::path::Path, v: &Val) -> Result<(), String> {
    crate::util::val::write_json(path, v)
}

/// ワールドが使っているのに定義が無いもの（MOD を外した・MOD の ID が変わった など）
pub fn missing_references(reg: &Registry, settings: &Dict, cons: &[Val]) -> Vec<String> {
    use crate::util::ValExt;
    let mut out = vec![];
    let hint = "（その MOD を入れ直すか、MOD を外す前のバックアップに戻してください）";
    for pd in settings.list("planets") {
        let def = pd.get("def").cloned().unwrap_or(Val::Null);
        let id = def.as_str().map(|s| s.to_string()).unwrap_or_else(|| def.to_string());
        if reg.get("planets", &id).is_none() {
            out.push(format!("惑星 '{id}' の定義がありません{hint}"));
        }
    }
    for cd in cons {
        let mut mats = std::collections::BTreeSet::new();
        let mut devs = std::collections::BTreeSet::new();
        for v in cd.list("voxels") {
            let Some(a) = v.as_array() else { continue };
            if a.len() > 3 {
                let m = a[3].as_str().map(|s| s.to_string()).unwrap_or_else(|| a[3].to_string());
                if reg.get("materials", &m).is_none() {
                    mats.insert(m);
                }
            }
            if a.len() > 4 && crate::util::val::truthy(&a[4]) {
                let def = a[4].get("def").cloned().unwrap_or(Val::Null);
                let d = def.as_str().map(|s| s.to_string()).unwrap_or_else(|| def.to_string());
                if reg.get("devices", &d).is_none() {
                    devs.insert(d);
                }
            }
        }
        let name = cd.get("name").or_else(|| cd.get("id")).map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string()))
            .unwrap_or_default();
        if !mats.is_empty() {
            out.push(format!("構築物「{name}」の素材 {} の定義がありません{hint}", mats.into_iter().collect::<Vec<_>>().join(", ")));
        }
        if !devs.is_empty() {
            out.push(format!("構築物「{name}」の機器 {} の定義がありません{hint}", devs.into_iter().collect::<Vec<_>>().join(", ")));
        }
    }
    out
}

impl World {
    /// 街と集落（無い・使用中なら None）
    pub fn city(&self) -> Option<Ref<'_, CitySystem>> {
        self.city.as_ref()?.try_borrow().ok()
    }
    pub fn city_mut(&self) -> Option<RefMut<'_, CitySystem>> {
        self.city.as_ref()?.try_borrow_mut().ok()
    }
    /// 大都市圏と鉄道・港（無い・使用中なら None）
    pub fn mega(&self) -> Option<Ref<'_, MegaSystem>> {
        self.mega.as_ref()?.try_borrow().ok()
    }
    pub fn mega_mut(&self) -> Option<RefMut<'_, MegaSystem>> {
        self.mega.as_ref()?.try_borrow_mut().ok()
    }
    /// 名前で MOD の拡張を探して借りる（無い・型が違う・使用中なら None）
    pub fn addon<T: Addon + 'static>(&self, name: &str) -> Option<RefMut<'_, T>> {
        for a in &self.addons {
            let Ok(b) = a.try_borrow_mut() else { continue };
            if b.name() != name {
                continue;
            }
            return RefMut::filter_map(b, |x| x.as_any_mut().downcast_mut::<T>()).ok();
        }
        None
    }
    /// 名前で MOD の拡張を探して読む
    pub fn addon_ref<T: Addon + 'static>(&self, name: &str) -> Option<Ref<'_, T>> {
        for a in &self.addons {
            let Ok(b) = a.try_borrow() else { continue };
            if b.name() != name {
                continue;
            }
            return Ref::filter_map(b, |x| x.as_any().downcast_ref::<T>()).ok();
        }
        None
    }
    /// その名前の拡張が入っているか
    pub fn has_addon(&self, name: &str) -> bool {
        self.addons.iter().any(|a| a.try_borrow().map_or(true, |b| b.name() == name))
    }
    /// 全部の拡張に順に f を当てる（一覧を写してから。f の中から world.addon でほかの拡張に触れる）
    pub fn each_addon(&mut self, mut f: impl FnMut(&mut dyn Addon, &mut World)) {
        let list: Vec<AddonRef> = self.addons.clone();
        for a in list {
            if let Ok(mut b) = a.try_borrow_mut() {
                f(&mut *b, self);
            }
        }
    }
    /// 拡張に順に聞き、最初に Some を返した物を返す
    pub fn ask_addons<T>(&mut self, mut f: impl FnMut(&mut dyn Addon, &mut World) -> Option<T>) -> Option<T> {
        let list: Vec<AddonRef> = self.addons.clone();
        for a in list {
            if let Ok(mut b) = a.try_borrow_mut() {
                if let Some(r) = f(&mut *b, self) {
                    return Some(r);
                }
            }
        }
        None
    }
    /// 今の操作の主
    pub fn player(&self) -> &Player {
        &self.players[self.actor.min(self.players.len() - 1)]
    }
    pub fn player_mut(&mut self) -> &mut Player {
        let i = self.actor.min(self.players.len() - 1);
        &mut self.players[i]
    }
    /// この PC の人
    pub fn local_player(&self) -> &Player {
        &self.players[0]
    }
    pub fn local_player_mut(&mut self) -> &mut Player {
        &mut self.players[0]
    }
    /// 参加者の操作をする間だけ、操作の主を入れ替える
    pub fn as_player<T>(&mut self, idx: usize, f: impl FnOnce(&mut World) -> T) -> T {
        let old = self.actor;
        self.actor = idx;
        let r = f(self);
        self.actor = old;
        r
    }
}
