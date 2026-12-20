//! 遊ぶ画面と MOD の画面側の口（前の addon_hooks.ClientAddon）。
//!
//! - [`PlayCtx`]：遊ぶ画面の中身（ワールド・設定・通信・知らせ）。遊ぶ画面の [`crate::client::ui::Ui`] は `Ui<PlayCtx>`。
//!   MOD が開く画面（お店・会話・地図など）も `Screen<PlayCtx>` として作り、`ClientCx::open` で開く。
//! - [`ClientAddon`]：MOD の画面側。ワールド側の拡張（`crate::core::hooks::Addon`）と組で使う。
//!   ゲーム画面は拡張の中身を知らず、この口だけを呼ぶ。拡張はワールドの中身を直接いじらず、
//!   自分のワールド側の問い合わせ（`world.addon::<T>(名前)` か `world.call_addon(名前, path, args)`）を使う。
//! - [`ClientCx`]：口に渡す物。描画（gfx）・遊ぶ画面の中身（play）・HUD の重なり（hud）・浮動原点（origin）と、
//!   遊ぶ画面への頼みごと（画面を開く・音・知らせ）。
//!
//! 欄は遊ぶ画面の担当が足してよい（足した欄はここに説明を書く）。MOD は書いてある欄だけを使う。

use std::any::Any;

use crate::client::gfx::Gfx;
use crate::client::ui::Overlay;
use crate::client::ui::Screen;
use crate::core::hooks::Hit;
use crate::core::world::World;
use crate::util::v3::V3;
use crate::util::Val;

/// 遊ぶ画面の中身
pub struct PlayCtx {
    /// 遊んでいるワールド（マルチプレイの参加なら、ホストから写した物）
    pub world: World,
    /// ゲーム設定（config/settings.json）
    pub cfg: Val,
    /// マルチプレイで参加している（ワールドを進めるのはホスト）
    pub is_client: bool,
    /// カメラモード中
    pub camera_mode: bool,
    /// 遊ぶ画面から出たい（"menu" / "play:名前" / "quit"）。遊ぶ画面が毎フレーム見る。
    /// 後ろに "!nosave" で保存しない、"|文" でメニューに出す知らせ
    pub leave: Option<String>,
    /// 画面（パネル・ムービーなど）が開いている（遊ぶ画面が毎フレーム書く）
    pub ui_open: bool,
    /// 世界の時間を止める（ムービーを流している間。マルチプレイ中は止めない）
    pub hold: bool,
    /// 遊ぶ画面の担当が使う、そのほかの覚え（MOD は触らない）
    pub extra: Box<dyn Any>,
}

/// 遊ぶ画面への頼みごと（口の中から出す。呼んだあとに遊ぶ画面が順に行う）
pub enum ClientReq {
    /// 画面を開く（重ねる）
    Open(Box<dyn Screen<PlayCtx>>),
    /// いちばん上の画面を閉じる
    CloseTop,
    /// 効果音（sauce/sounds の名前）
    Sfx(String),
    /// 地図（K）を開いて、この場所を選ぶ
    OpenMap(Option<String>),
    /// カメラを一時的にこの位置・向きに置く（None で戻す）。ムービー・会話の演出
    CameraOverride(Option<(V3, V3, V3, f64)>),
    /// HUD（アイテムバー・照準など）を隠す・出す
    HideHud(bool),
    /// カメラモードを抜ける
    ExitCamera,
}

/// 口に渡す物
pub struct ClientCx<'a> {
    pub gfx: &'a mut Gfx,
    pub play: &'a mut PlayCtx,
    /// HUD の重なり（MOD の目標の箱・会話の箱・目印など。拡張ごとに作ってよい）
    pub hud: &'a mut Overlay,
    /// カメラの位置（浮動原点。描画する物は「世界の位置 - origin」に置く）
    pub origin: V3,
    /// カメラの向き（前・上）
    pub cam_fwd: V3,
    pub cam_up: V3,
    /// 画面の大きさ（ピクセル）
    pub screen: (u32, u32),
    pub reqs: &'a mut Vec<ClientReq>,
}

impl<'a> ClientCx<'a> {
    pub fn world(&self) -> &World {
        &self.play.world
    }
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.play.world
    }
    /// 画面を開く
    pub fn open(&mut self, s: Box<dyn Screen<PlayCtx>>) {
        self.reqs.push(ClientReq::Open(s));
    }
    pub fn sfx(&mut self, name: &str) {
        self.reqs.push(ClientReq::Sfx(name.to_string()));
    }
    /// ワールドの知らせ（左下の文）
    pub fn message(&mut self, s: &str) {
        self.play.world.message(s);
    }
}

/// 近くの触れる物（画面右のボタン）
#[derive(Clone, Debug)]
pub struct Nearby {
    pub label: String,
    /// interact に渡す物
    pub hit: Hit,
    /// "e" など
    pub kind: String,
    pub dist: f64,
    /// UI アイコンの名前（"interact" など）
    pub icon: String,
}

/// 体の見た目（プレイヤーの体を引き受けるとき）
pub trait PlayerBody {
    /// 毎フレーム。player は world.players の番号
    fn update(&mut self, cx: &mut ClientCx<'_>, player: usize, shown: bool, dt: f64);
    fn destroy(&mut self, gfx: &mut Gfx);
}

/// モーション：秒 t → 骨の名前ごとの向き（mods/README.md の「モーション」の書き方の辞書）
pub type Pose = Box<dyn Fn(f64) -> Val>;

/// MOD の画面側
#[allow(unused_variables)]
pub trait ClientAddon: Any {
    /// 名前（ワールド側の拡張と同じ）
    fn name(&self) -> &str;
    /// 操作説明に足す行
    fn help_text(&self) -> &str {
        ""
    }
    /// 作った直後（ワールドを開いたとき）
    fn start(&mut self, cx: &mut ClientCx<'_>) {}
    /// キーが押された。使ったら true
    fn on_key(&mut self, cx: &mut ClientCx<'_>, key: &str) -> bool {
        false
    }
    /// E で hit（視線の先・近くのボタン）を使う。使ったら true（コアの操作はしない）
    fn interact(&mut self, cx: &mut ClientCx<'_>, hit: &Hit) -> bool {
        false
    }
    /// 視線の先の説明。(文, ブロックを置ける面なら true)。この拡張の物でなければ None
    fn aim(&mut self, cx: &ClientCx<'_>, hit: &Hit) -> Option<(String, bool)> {
        None
    }
    /// カメラモードで選べるモーション（表示名, pose）
    fn emotes(&self) -> Vec<(String, std::rc::Rc<dyn Fn(f64) -> Val>)> {
        vec![]
    }
    /// 今流したい BGM：(曲の ID, 始める秒)。いちばん先に Some を返した拡張の曲が流れる。毎フレーム
    fn bgm(&mut self, cx: &ClientCx<'_>) -> Option<(String, f64)> {
        None
    }
    /// カメラモードで写真を保存した
    fn on_photo(&mut self, cx: &mut ClientCx<'_>, path: &str) {}
    /// カメラモードに入った・終わった
    fn on_camera(&mut self, cx: &mut ClientCx<'_>, on: bool) {}
    /// プレイヤーの近く（pos から radius m 以内）の、この拡張の触れる物
    fn nearby(&mut self, cx: &ClientCx<'_>, pos: V3, radius: f64) -> Vec<Nearby> {
        vec![]
    }
    /// 近くのボタンの並び順の補正（小さいほど上）
    fn nearby_priority(&self, cx: &ClientCx<'_>, hit: &Hit) -> f64 {
        0.0
    }
    /// プレイヤー（world.players の番号）の体の見た目を引き受けるなら作って返す
    fn player_body(&mut self, cx: &mut ClientCx<'_>, player: usize) -> Option<Box<dyn PlayerBody>> {
        None
    }
    /// 座っている構築物が遠隔操作の台なら、カメラで追う構築物の id
    fn seat_camera(&mut self, cx: &ClientCx<'_>, construct: &str) -> Option<String> {
        None
    }
    /// 毎フレームの描画・更新（far：遠くまで描く設定の距離 m）
    fn update(&mut self, cx: &mut ClientCx<'_>, dt: f64, far: f64) {}
    /// 地図（K）の場所をこの拡張が開けるか・開く（お店の一覧など）
    fn map_can_open(&self, cx: &ClientCx<'_>, place_id: &str) -> bool {
        false
    }
    fn map_open(&mut self, cx: &mut ClientCx<'_>, place_id: &str) {}
    /// 遊ぶ画面を閉じる（作った物を消す）
    fn destroy(&mut self, gfx: &mut Gfx, hud: &mut Overlay) {}
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// `as_any` / `as_any_mut` を書く手間を省く（`impl ClientAddon for X { client_any!(); ... }`）
#[macro_export]
macro_rules! client_any {
    () => {
        fn as_any(&self) -> &dyn ::std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn ::std::any::Any {
            self
        }
    };
}
