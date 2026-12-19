//! 遊ぶ画面の外から差し込む口：パネルを開く関数（PanelOpeners）と、マルチプレイの毎フレームの口（NetHook）
//!
//! パネル（インベントリ・機器の設定・地図など）は別の持ち主が作る。作った側は起動のはじめに
//! `set_panel_openers` で関数を渡す。渡されていないキーを押したときは、遊ぶ画面がやさしいメッセージを出す。

use std::cell::RefCell;

use crate::client::addon::PlayCtx;
use crate::client::ui::Screen;

/// 開いた画面（遊ぶ画面の UI の上に積む）
pub type PanelBox = Box<dyn Screen<PlayCtx>>;

/// パネルを開く関数。どれも None なら「まだ使えません」のメッセージを出す
#[derive(Clone, Copy, Default)]
pub struct PanelOpeners {
    /// I：インベントリ（ホットバーの入れ替え・素材と機器の一覧）
    pub inventory: Option<fn(&mut PlayCtx) -> Option<PanelBox>>,
    /// I（座っているとき）：操縦席のホットバー（機能ブロックの入れ替え）。cid：座っている構築物
    pub seat_bar: Option<fn(&mut PlayCtx, &str) -> Option<PanelBox>>,
    /// P：機器の設定（見ている機器。種類で開く画面を選ぶのは開く側：コンピューター→スクリプト、アクチュエーター→動きの設定など）
    pub device: Option<fn(&mut PlayCtx, &str, usize) -> Option<PanelBox>>,
    /// K：地図。place：最初に選ぶ場所（MOD の ClientReq::OpenMap から）
    pub map: Option<fn(&mut PlayCtx, Option<&str>) -> Option<PanelBox>>,
    /// F8：設計図・OBJ の読み込み
    pub import: Option<fn(&mut PlayCtx) -> Option<PanelBox>>,
    /// 設定（一時停止メニューの「設定」）
    pub settings: Option<fn(&mut PlayCtx) -> Option<PanelBox>>,
    /// キーの割り当ての一覧（F1 のヘルプから）
    pub keys: Option<fn(&mut PlayCtx) -> Option<PanelBox>>,
    /// C：カメラ（写真）モード
    pub camera: Option<fn(&mut PlayCtx) -> Option<PanelBox>>,
    /// タッチ操作の HUD（タッチの入力があったときに 1 回だけ）
    pub touch_hud: Option<fn(&mut PlayCtx) -> Option<PanelBox>>,
}

thread_local! {
    static OPENERS: RefCell<PanelOpeners> = RefCell::new(PanelOpeners::default());
    static NET: RefCell<Option<fn(&mut PlayCtx) -> Option<Box<dyn NetHook>>>> = const { RefCell::new(None) };
}

/// パネルを開く関数を渡す（起動のはじめに 1 回。前の物は置き換わる）
pub fn set_panel_openers(o: PanelOpeners) {
    OPENERS.with(|x| *x.borrow_mut() = o);
}

/// 今のパネルを開く関数
pub fn panel_openers() -> PanelOpeners {
    OPENERS.with(|x| *x.borrow())
}

/// マルチプレイの毎フレームの口。
///
/// 遊ぶ画面は毎フレーム、入力を World に入れたあと（物理の前）に `tick` を呼ぶ。
/// 参加者（`PlayCtx::is_client`）のときは遊ぶ画面は `world.step` を呼ばないので、
/// ホストから届いた状態を当てはめたり、入力を送ったりするのはここで行う。
/// ホストのときは `world.step` のあとに状態を送る、など自由に使ってよい。
pub trait NetHook {
    /// 毎フレーム（物理の前）。dt：このフレームの秒数
    fn tick(&mut self, play: &mut PlayCtx, dt: f64);
    /// 毎フレーム（物理のあと）。既定は何もしない
    fn after_step(&mut self, play: &mut PlayCtx, dt: f64) {
        let _ = (play, dt);
    }
    /// HUD に出す行（相手の数・遅れなど）
    fn hud_lines(&self, play: &PlayCtx) -> Vec<String> {
        let _ = play;
        vec![]
    }
    /// 遊ぶ画面を閉じるとき（つながりを切る）
    fn close(&mut self, play: &mut PlayCtx) {
        let _ = play;
    }
}

/// ワールドを開くたびに NetHook を作る関数を渡す（マルチプレイの持ち主が使う）。
/// 作る関数は PlayCtx（world.net・is_client など）を見て、要らなければ None を返す
pub fn set_net_hook_factory(f: Option<fn(&mut PlayCtx) -> Option<Box<dyn NetHook>>>) {
    NET.with(|x| *x.borrow_mut() = f);
}

pub(crate) fn make_net_hook(play: &mut PlayCtx) -> Option<Box<dyn NetHook>> {
    let f = NET.with(|x| *x.borrow());
    f.and_then(|f| f(play))
}
