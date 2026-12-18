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
pub mod places;
pub mod seatbar;
pub mod decouple;
pub mod players;

use std::cell::{Ref, RefMut};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use indexmap::IndexMap;

use crate::core::construct::Construct;
use crate::core::hooks::{Addon, AddonRef};
use crate::core::planet::Planet;
use crate::core::player::Player;
use crate::core::registry::Registry;
use crate::util::{Dict, Val};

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
pub struct WorldCache {}

impl World {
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
