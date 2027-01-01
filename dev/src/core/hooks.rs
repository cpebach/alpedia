//! コアに機能を足す口（MOD のプログラム）。
//!
//! コア（ワールド・構築物・物理）は、街・経済・資源のルールなどの具体的な中身を知らない。
//! MOD のプログラムは `Addon` を実装し、必要な口だけを書く（どれも何もしない既定の実装を持つ）。
//! MOD は本体に組み込まれる（`crate::mods`）。`mods/<id>/mod.json` の id で、どの MOD のプログラムを使うかが決まる。
//!
//! 呼び出し方：ワールドは `Vec<AddonRef>`（`Rc<RefCell<dyn Addon>>`）を持ち、口を呼ぶときは一覧を写してから
//! 1 つずつ `borrow_mut` して `&mut World` と一緒に渡す。だから口の中から `world.addon::<T>("名前")` で
//! ほかの MOD に触れる（自分自身には触れない。自分の値は `self` で触る）。

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::core::world::World;
use crate::util::v3::{M3, V3};
use crate::util::Val;

pub type AddonRef = Rc<RefCell<dyn Addon>>;

/// 当たり判定の箱の持ち主（動く物なら、点の速度を出せるように速度と回転の中心を持つ）
#[derive(Clone, Debug, Default)]
pub struct Owner {
    /// 持ち主の MOD の名前（Addon::name）
    pub addon: String,
    /// MOD の中の物の名前（景色の箱の id など）
    pub id: String,
    pub moving: bool,
    /// 並進の速度と角速度（回転の中心 origin のまわり）
    pub vel: V3,
    pub ang_vel: V3,
    pub origin: V3,
}

impl Owner {
    pub fn fixed(addon: &str, id: &str) -> Owner {
        Owner { addon: addon.into(), id: id.into(), ..Default::default() }
    }
    pub fn is_moving(&self) -> bool {
        self.moving
    }
    /// 点 p の速度
    pub fn point_velocity(&self, p: V3) -> V3 {
        use crate::util::v3::*;
        add(self.vel, cross(self.ang_vel, sub(p, self.origin)))
    }
}

/// 当たり判定に使う向きつきの箱（中心 c・軸 a（行が軸）・半分の大きさ e）
#[derive(Clone, Debug)]
pub struct Collider {
    pub owner: Owner,
    pub c: V3,
    pub a: M3,
    pub e: V3,
    pub part: i64,
}

/// 視線・クリックの当たり（ワールドの raycast と MOD の raycast の結果）
#[derive(Clone, Debug, Default)]
pub struct Hit {
    /// "voxel" | "terrain" | "water" | MOD の決めた種類（"scenery" など）
    pub kind: String,
    pub t: f64,
    pub point: V3,
    pub normal: V3,
    /// kind == "voxel"：構築物の id・ブロックの番号・面（0..6）
    pub construct: Option<String>,
    pub index: usize,
    pub face: usize,
    /// kind == "terrain" | "water"：惑星の番号
    pub planet: Option<usize>,
    /// MOD の当たりの名前（MOD が自分で使う。景色の箱の id など）
    pub addon: Option<String>,
    /// MOD が足す値
    pub extra: Val,
}

/// 球（プレイヤー）を押し出す量
#[derive(Clone, Debug)]
pub struct Push {
    pub push: V3,
    pub normal: V3,
    pub owner: Owner,
}

/// 地図に出す場所
#[derive(Clone, Debug, Default)]
pub struct MapPlace {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub planet: usize,
    pub pos: V3,
    pub radius: f64,
}

/// 地図に出す路線
#[derive(Clone, Debug, Default)]
pub struct MapRoute {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub a: String,
    pub b: String,
    pub planet: usize,
    pub pts: Vec<V3>,
}

/// 置く物（アイテムバーの 1 つ）
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Material(String),
    Device(String),
}

impl Item {
    pub fn kind(&self) -> &'static str {
        match self {
            Item::Material(_) => "material",
            Item::Device(_) => "device",
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Item::Material(s) | Item::Device(s) => s,
        }
    }
}

/// 費用（資源の名前 → 量）
pub type Cost = indexmap::IndexMap<String, f64>;

/// 拡張の口。どれも既定は何もしない
#[allow(unused_variables)]
pub trait Addon: Any {
    /// MOD の中で決めた名前（`world.addon::<T>(名前)` で探す）
    fn name(&self) -> &str;
    /// この拡張を入れた MOD の id
    fn mod_id(&self) -> &str {
        ""
    }
    /// world.json に書く自分の項目の名前（保存形式の検査で使う）
    fn settings_keys(&self) -> &[&'static str] {
        &[]
    }
    /// true の拡張が入っていると「クリエイティブ」ではなくなる
    fn resource_rules(&self) -> bool {
        false
    }
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    // --- 読み込み・保存 ---
    /// ワールドを読み込んだ直後（構築物・プレイヤーは読み込み済み）
    fn on_load(&mut self, world: &mut World) {}
    /// 保存する直前。world.settings に自分の状態を書く
    fn on_save(&mut self, world: &mut World) {}
    /// 保存しない構築物の id（近づけばまた作る物。A-25）
    fn save_skip(&mut self, world: &mut World) -> HashSet<String> {
        HashSet::new()
    }

    // --- 1 ティックごと ---
    /// 物理計算の前。物理で動かさない（この拡張が位置を決める）構築物の id
    fn before_physics(&mut self, world: &mut World, dt: f64) -> HashSet<String> {
        HashSet::new()
    }
    /// 範囲 (lo, hi)±margin にある、当たり判定用の箱
    fn colliders(&mut self, world: &World, lo: V3, hi: V3, margin: f64) -> Vec<Collider> {
        vec![]
    }
    /// 物理計算の後。cons の各構築物の ext_events を処理する
    fn after_physics(&mut self, world: &mut World, cons: &[String]) {}

    // --- 問い合わせ・操作 ---
    /// 視線などの交差
    fn raycast(&mut self, world: &World, o: V3, d: V3, max_t: f64) -> Option<Hit> {
        None
    }
    /// 球（プレイヤー）を押し出す
    fn push_sphere(&mut self, world: &World, center: V3, r: f64) -> Vec<Push> {
        vec![]
    }
    /// E で構築物のブロック（機器以外）を触った。メッセージを返したら、そこで処理済み
    fn interact(&mut self, world: &mut World, cid: &str, i: usize) -> Option<String> {
        None
    }
    /// hit（この拡張の raycast の結果）の上に新しい構築物を置いた
    fn on_placed(&mut self, world: &mut World, hit: &Hit, cid: &str) {}
    /// 景色の箱の触れる物を E で触った
    fn on_scenery_talk(&mut self, world: &mut World, place: &str, tag: &str) -> Option<String> {
        None
    }
    /// リスポーンで戻る場所（世界座標）
    fn respawn_point(&mut self, world: &mut World, player: usize) -> Option<V3> {
        None
    }
    /// リスポーンした（メッセージを返すと出す）
    fn on_respawn(&mut self, world: &mut World, player: usize) -> Option<String> {
        None
    }
    /// アイテムを使ってよいか（None は決めない）
    fn item_allowed(&mut self, world: &World, item: &Item) -> Option<bool> {
        None
    }
    fn blueprints_allowed(&mut self, world: &World) -> Option<bool> {
        None
    }
    /// ブロックプログラムで使えるブロックの分類（None は決めない）
    fn block_categories(&mut self, world: &World) -> Option<HashSet<String>> {
        None
    }
    fn block_allowed(&mut self, world: &World, kind: &str) -> Option<bool> {
        None
    }
    /// ブロックプログラムのヒント（光らせる所）
    fn block_hint(&mut self, world: &World, blocks_file: &str) -> Option<Val> {
        None
    }
    fn on_npc_talk(&mut self, world: &mut World, key: &str) -> Option<String> {
        None
    }
    /// 木を切った・草の茂った地面を掘った（items：採れた物。X-82）
    fn on_harvest(&mut self, world: &mut World, items: &[(&str, f64)]) {}
    /// 機器を E で触った（コアの処理より先）。メッセージを返したら処理済み
    fn interact_device(&mut self, world: &mut World, cid: &str, i: usize) -> Option<String> {
        None
    }

    // --- 資源のルール ---
    fn pay(&mut self, world: &mut World, cost: &Cost) -> bool {
        true
    }
    fn refund(&mut self, world: &mut World, cost: &Cost) {}
    fn on_device_placed(&mut self, world: &mut World, cid: &str, i: usize) {}
    fn on_dig(&mut self, world: &mut World, hit: &Hit, resource: &str) {}
    fn on_water(&mut self, world: &mut World, hit: &Hit) -> bool {
        false
    }
    /// ジェットパック（使えるか, 向き）。None は決めない（既定はプレイヤーの jetpack のまま）
    fn jetpack(&mut self, world: &mut World, player: usize, dt: f64, thrust_dir: V3) -> Option<(bool, V3)> {
        None
    }

    // --- マルチプレイ ---
    fn on_player_join(&mut self, world: &mut World, player: usize) {}
    /// ホストから参加者へ送る状態
    fn net_state(&mut self, world: &World) -> Option<Val> {
        None
    }
    fn net_apply(&mut self, world: &mut World, state: &Val) {}
    fn net_client_tick(&mut self, world: &mut World, dt: f64) {}

    /// 名前で呼ぶ操作（画面・通信から。参加者の操作はホストへ送ってここで動かす）。
    /// path は "buy" などの操作の名前、args は値。知らない名前なら None
    fn call(&mut self, world: &mut World, path: &str, args: &[Val]) -> Option<Val> {
        None
    }

    /// この拡張の景色の箱（月の港など）。ワールドの公転の処理が毎ティック `Scenery::follow` を呼ぶ（元の addon.scenes）
    fn scenes_mut(&mut self) -> Option<&mut Vec<crate::core::scenery::Scenery>> {
        None
    }

    /// 公転する天体（月など）の近くに置いた物を、天体といっしょに動かす。moved(位置) は動いたあとの位置（毎ティック、物理の前に呼ぶ）
    fn on_orbit(&mut self, _moved: &dyn Fn(V3) -> V3) {}

    // --- 地図 ---
    fn map_places(&mut self, world: &World) -> Vec<MapPlace> {
        vec![]
    }
    fn map_routes(&mut self, world: &World) -> Vec<MapRoute> {
        vec![]
    }
    fn map_detail(&mut self, world: &World, place_id: &str) -> Option<Vec<String>> {
        None
    }
    /// 操縦席で読むキー（プログラムの代わりに MOD が読む）
    fn seat_keys(&mut self, world: &World, cid: &str) -> Option<Vec<String>> {
        None
    }
    /// 機器の behavior（MOD の機器）のスクリプト用の値・操作（`d.名前`）。知らなければ None
    fn device_prop(&mut self, world: &World, behavior: &str, cid: &str, i: usize, prop: &str) -> Option<Val> {
        None
    }
    fn device_method(&mut self, world: &mut World, behavior: &str, cid: &str, i: usize, method: &str, args: &[Val]) -> Option<Result<Val, String>> {
        None
    }
    /// スクリプトの api に足す関数（`api.名前(...)`）。知らなければ None
    fn api_func(&mut self, world: &mut World, cid: &str, name: &str, args: &[Val]) -> Option<Result<Val, String>> {
        None
    }
}

/// `impl Addon` の as_any・as_any_mut を書く
#[macro_export]
macro_rules! addon_any {
    () => {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    };
}
