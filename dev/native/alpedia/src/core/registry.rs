//! 定義の読み込み（資源・素材・機器・惑星・プレイヤー）。sauce/base と MOD の JSON を重ねる。担当：機器。

use crate::util::Val;
use indexmap::IndexMap;

pub const CATEGORIES: [&str; 5] = ["resources", "materials", "devices", "planets", "players"];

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

/// 定義の一覧（読み込んだ後は変えない。`Arc<Registry>` で共有する）
#[derive(Default)]
pub struct Registry {
    /// 分類 → id → 定義
    pub defs: IndexMap<String, IndexMap<String, Val>>,
    pub loaded_mods: Vec<String>,
    pub errors: Vec<String>,
    pub mats: std::collections::HashMap<String, MaterialDef>,
}

impl Registry {
    pub fn get(&self, cat: &str, id: &str) -> Option<&Val> {
        self.defs.get(cat)?.get(id)
    }
}
