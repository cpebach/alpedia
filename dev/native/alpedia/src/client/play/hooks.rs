//! 遊ぶ画面の外から差し込む口：マルチプレイの毎フレームの口（NetHook）

use std::cell::RefCell;

use crate::client::addon::PlayCtx;

thread_local! {
    static NET: RefCell<Option<fn(&mut PlayCtx) -> Option<Box<dyn NetHook>>>> = const { RefCell::new(None) };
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
