//! まだ取り込んでいないスクリプトの担当（`core::objio`・`core::modmeta`・`core::content`・`script::runner`）の仮の入口。
//!
//! 名前・引数は、スクリプトの担当が作っている本物と同じにしてある。本物を取り込んだら、このファイルを消して
//! `use super::pending::xxx` を `use crate::core::xxx`（runner は `crate::script::runner`）に置き換える。
//! 要る：core::objio・core::modmeta・core::content・script::runner（担当：スクリプト）

#![allow(unused_variables)]

/// 要る：core::modmeta（MOD の mod.json・依存）
pub mod modmeta {
    use std::path::Path;

    /// 依存を足した並び
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Resolved {
        /// 読み込む順（依存する方が先）
        pub order: Vec<String>,
        /// 足した MOD
        pub added: Vec<String>,
        /// 見つからない MOD：(MOD, 必要とした MOD)
        pub missing: Vec<(String, String)>,
    }

    /// 仮：依存は足さない（選んだ順のまま）
    pub fn resolve(enabled: &[String], mods_dir: Option<&Path>) -> Resolved {
        Resolved { order: enabled.to_vec(), ..Default::default() }
    }

    /// 仮：MOD の表示名は ID のまま
    pub fn name_of(mod_id: &str, mods_dir: Option<&Path>) -> String {
        mod_id.to_string()
    }
}

/// 要る：core::content（scripts/README.txt の中身など）
pub mod content {
    /// 仮：空（空なら README.txt を書かない）
    pub const SCRIPT_README: &str = "";
}

/// 要る：core::objio（設計図・OBJ の読み書き）
pub mod objio {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use indexmap::IndexMap;

    use crate::core::construct::{Construct, LinkKey};
    use crate::core::registry::Registry;
    use crate::util::{Dict, Val};

    /// 置く 1 ボクセル（セル・素材・機器）。機器は {"def", "dir", "name", "state"} の辞書
    #[derive(Clone, Debug, PartialEq)]
    pub struct Voxel {
        pub cell: [i64; 3],
        pub mat: String,
        pub dev: Option<Val>,
    }

    impl Voxel {
        pub fn new(cell: [i64; 3], mat: &str, dev: Option<Val>) -> Voxel {
            Voxel { cell, mat: mat.into(), dev }
        }
    }

    /// 読み込んだ構築物（World::place_import に渡す）
    #[derive(Clone, Debug, Default)]
    pub struct ImportData {
        pub name: String,
        /// ボクセルの大きさ（m）
        pub size: f64,
        pub voxels: Vec<Voxel>,
        /// 結合（None は隣どうし全部）
        pub links: Option<BTreeSet<LinkKey>>,
        pub storage: Dict,
        /// 一緒に入っていたプログラム（ファイル名 → 中身）
        pub scripts: IndexMap<String, String>,
    }

    /// 仮：まだ読めない
    pub fn import_construct(reg: &Registry, obj_or_json: &Path, voxel_size: Option<f64>, scale: Option<f64>, default_material: Option<&str>,
                            max_cells: i64) -> Result<ImportData, String> {
        Err(format!("設計図の読み込みはまだできません（{}）", obj_or_json.display()))
    }

    /// 仮：まだ書けない
    pub fn export_construct(c: &Construct, out_dir: &Path, name: &str, scripts_dir: Option<&Path>) -> Result<PathBuf, String> {
        Err("OBJ の書き出しはまだできません".into())
    }
}

/// 要る：script::runner（コンピューターのプログラム）
pub mod runner {
    use std::path::{Path, PathBuf};

    use crate::core::world::World;

    /// 仮：プログラムは動かさない（本物は ScriptRunner::tick(world, cid, dt)）
    pub fn tick(world: &mut World, cid: &str, dt: f64) {}

    /// scripts/ の中のプログラムのパス（半角英数字・- _ . で .py で終わる名前だけ）
    pub fn script_path(world_dir: &Path, name: &str) -> Result<PathBuf, String> {
        let ok = name.len() > 3
            && name.ends_with(".py")
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
            && !name.starts_with('.');
        if !ok {
            return Err(format!("ファイル名が不正です: '{name}'（半角英数字・- _ . で、.py で終わる名前）"));
        }
        Ok(world_dir.join("scripts").join(name))
    }
}
