//! 遊ぶ画面の中のパネル（前の panels・screens・screens_dev・camera_mode・touch_ui・import_ui・block_editor・
//! script_panel・map_screen・seat_screen）。どれも `Screen<PlayCtx>` で、遊ぶ画面の `Ui<PlayCtx>` に開く。
//!
//! # 開き方（遊ぶ画面が呼ぶ）
//! | キー・場面 | 関数 |
//! |---|---|
//! | I（持ち物） | [`inventory`]`(play, sel)` |
//! | 座っている間の I | [`seat_screen`]`(play)` |
//! | P（機器の設定） | [`device_panel`]`(play, cid, idx)`：機器の種類で、アクチュエーター・コンピューター・名前の画面を選ぶ |
//! | P（名前だけ） | [`name_panel`]`(play, cid, idx)` |
//! | P（アクチュエーター） | [`actuator_panel`]`(play, cid, idx)` |
//! | P（コンピューター） | [`script_panel`]`(play, cid, idx)` |
//! | ブロックで編集 | [`block_editor`]`(play, cid, idx)` |
//! | F8（読み込み） | [`import_panel`]`(play)` |
//! | F1（操作とキー設定） | [`keys_panel_play`]`(extra_help)`、メニューからは [`keys_panel_menu`]`()` |
//! | C（カメラモード） | [`camera_mode`]`(play, emotes)` |
//! | B（塗る色） | [`paint_panel`]`(play, aimed)` |
//! | K（マップ） | [`map_screen`]`(play, select, openable)` |
//!
//! # 遊ぶ画面への頼みごと
//! パネルは `&mut PlayCtx` しか持たないので、遊ぶ画面にしか出来ないこと（MOD の画面を開く・カメラを動かす・
//! 音・ホットバーの選択など）は [`PanelReq`] にして積む。遊ぶ画面は毎フレーム [`take_reqs`] で受け取って行う。
//!
//! # 開いている間
//! どのパネルも、開いている間はマウスを放す（grab しない）こと。カメラモードだけは別（[`camera::CameraMode`] の説明）。
//! パネルはキーを全部受け取る（`Ui::event` が true を返す）。

pub mod actuator;
pub mod blocks;
pub mod camera;
pub mod clip;
pub mod device;
pub mod editor;
pub mod import;
pub mod inventory;
pub mod keys;
pub mod map;
pub mod paint;
pub mod script;
pub mod seat;
pub mod w;

use std::cell::RefCell;
use std::collections::HashSet;

use crate::client::addon::{ClientReq, PlayCtx};
use crate::client::ui::Screen;
use crate::util::{Val, ValExt};

/// パネルから遊ぶ画面への頼みごと（[`take_reqs`] で受け取る）
pub enum PanelReq {
    /// MOD の口と同じ頼みごと（画面を開く・音・地図・カメラ・HUD を隠す）
    Client(ClientReq),
    /// アイテムバーの選んでいる欄を変える（インベントリで欄を押した）
    SetSel(usize),
    /// MOD の「くわしい画面」を開く（地図の場所。遊ぶ画面が `ClientAddon::map_open` を呼ぶ）
    MapOpen(String),
    /// カメラモードを終わる（遊ぶ画面が `PlayCtx.camera_mode` を false にし、カメラ・HUD を戻す）
    ExitCamera,
    /// 狙っているブロックの枠を出す・隠す（カメラモード）
    BlockOutline(bool),
    /// 写真を保存した（遊ぶ画面が MOD の `on_photo` に渡す。ファイルのパス）
    Photo(String),
    /// アクチュエーターを今すぐ動かす（参加しているときはホストに頼む。ホストではパネルが自分で動かす）
    ActuatorRun(String, usize),
    /// キーを押したことにする（タッチのボタン。キーの名前。遊ぶ画面が自分の input に渡す）
    Key(String),
    /// キーを押している・放した（タッチの「押している間」のボタン）
    Hold(String, bool),
    /// 狙っている機器の設定を開く（P と同じ。タッチの歯車）
    OpenEditor,
    /// 降りる・使う（world.interact(None)。タッチの「降りる」）
    Interact,
    /// カメラモードに入る（タッチの「カメラ」）
    EnterCamera,
    /// 掘る・置く（タッチのボタン。押している間くり返す）
    Remove,
    Place,
    /// LAN に公開する（一時停止メニュー）
    Host,
    /// 見ている構築物を OBJ で出力する（一時停止メニュー）
    Export,
}

thread_local! {
    static REQS: RefCell<Vec<PanelReq>> = const { RefCell::new(Vec::new()) };
}

/// 頼みごとを積む
pub fn push(r: PanelReq) {
    REQS.with(|q| q.borrow_mut().push(r));
}
/// 音（sauce/sounds の名前）
pub fn sfx(name: &str) {
    push(PanelReq::Client(ClientReq::Sfx(name.to_string())));
}
/// 積んだ頼みごとを全部受け取る（遊ぶ画面が毎フレーム）
pub fn take_reqs() -> Vec<PanelReq> {
    REQS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// パネルの仕組みの用意（今は何もしない。遊ぶ画面を作る前に呼んでおく）
pub fn install() {}

// ---------------------------------------------------------------------------
// 開き方
// ---------------------------------------------------------------------------

/// 持ち物（I）。sel：アイテムバーの今の欄（0〜8。色を変えるだけ）。座っている間は [`seat_screen`]
pub fn inventory(play: &mut PlayCtx, sel: usize) -> Box<dyn Screen<PlayCtx>> {
    Box::new(inventory::Inventory::new(play, sel))
}

/// 操縦席のホットバー（座っている間の I）
pub fn seat_screen(_play: &mut PlayCtx) -> Box<dyn Screen<PlayCtx>> {
    Box::new(seat::SeatBar::new())
}

/// P：その機器の画面。アクチュエーターは動作の設定、コンピューターはプログラム、ほかは名前（と開き具合）。
/// 機器が無ければ None
pub fn device_panel(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Box<dyn Screen<PlayCtx>>> {
    let c = play.world.constructs.get(cid)?;
    let d = c.devs.get(idx)?.as_ref()?;
    let t = c.reg.device_type(&d.def).unwrap_or("").to_string();
    match t.as_str() {
        "actuator" => actuator_panel(play, cid, idx),
        "computer" => script_panel(play, cid, idx),
        _ => name_panel(play, cid, idx),
    }
}

/// 機器の名前の画面（バルブは開き具合も）
pub fn name_panel(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Box<dyn Screen<PlayCtx>>> {
    device::DevicePanel::new(play, cid, idx).map(|p| Box::new(p) as Box<dyn Screen<PlayCtx>>)
}

/// アクチュエーターの動作の設定
pub fn actuator_panel(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Box<dyn Screen<PlayCtx>>> {
    actuator::ActuatorPanel::new(play, cid, idx).map(|p| Box::new(p) as Box<dyn Screen<PlayCtx>>)
}

/// コンピューターのプログラムの画面
pub fn script_panel(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Box<dyn Screen<PlayCtx>>> {
    script::ScriptPanel::new(play, cid, idx).map(|p| Box::new(p) as Box<dyn Screen<PlayCtx>>)
}

/// ブロック（ノード）プログラムの画面
pub fn block_editor(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Box<dyn Screen<PlayCtx>>> {
    blocks::BlockEditor::new(play, cid, idx).map(|p| Box::new(p) as Box<dyn Screen<PlayCtx>>)
}

/// 読み込み（F8）
pub fn import_panel(play: &mut PlayCtx) -> Box<dyn Screen<PlayCtx>> {
    Box::new(import::ImportPanel::new(play))
}

/// 操作とキー設定（遊ぶ画面から）。extra_help：MOD の help_text の行
pub fn keys_panel_play(extra_help: Vec<String>) -> Box<dyn Screen<PlayCtx>> {
    Box::new(keys::KeysPanel::new(extra_help))
}

/// 操作とキー設定（メニューのゲーム設定から）
pub fn keys_panel_menu() -> Box<dyn Screen<crate::client::menu::MenuCtx>> {
    Box::new(keys::KeysPanel::new(vec![]))
}

/// カメラモード（C）。emotes：MOD のモーションの (id, 名前)。開く前に遊ぶ画面が `play.camera_mode = true` にする
pub fn camera_mode(play: &mut PlayCtx, emotes: Vec<(String, String)>) -> Box<dyn Screen<PlayCtx>> {
    Box::new(camera::CameraMode::new(play, emotes))
}

/// 塗る色（B）。aimed：見ているブロックの色（"rrggbb"）
pub fn paint_panel(play: &mut PlayCtx, aimed: Option<String>) -> Box<dyn Screen<PlayCtx>> {
    Box::new(paint::PaintPanel::new(play, aimed))
}

/// マップ（K）。select：最初に選ぶ場所。openable：MOD の「くわしい画面」がある場所の id（遊ぶ画面が map_can_open で調べる）
pub fn map_screen(play: &mut PlayCtx, select: Option<String>, openable: HashSet<String>) -> Box<dyn Screen<PlayCtx>> {
    Box::new(map::MapScreen::new(play, select, openable))
}

// ---------------------------------------------------------------------------
// 共通
// ---------------------------------------------------------------------------

/// キーの表示名（space → Space、e → E など）
pub fn key_name(k: &str) -> String {
    match k {
        "" => String::new(),
        "space" => "Space".into(),
        "left control" | "control" => "Ctrl".into(),
        "left shift" | "shift" => "Shift".into(),
        "escape" => "Esc".into(),
        "left alt" | "alt" => "Alt".into(),
        "up arrow" => "↑".into(),
        "down arrow" => "↓".into(),
        "left arrow" => "←".into(),
        "right arrow" => "→".into(),
        "tab" => "Tab".into(),
        "enter" => "Enter".into(),
        "backspace" => "BS".into(),
        _ if k.chars().count() <= 3 => k.to_uppercase(),
        _ => k.into(),
    }
}

/// 窓のキーの名前 → 設定のキーの名前（窓は "control"、設定は "left control"）
pub fn cfg_key(k: &str) -> String {
    match k {
        "control" => "left control".into(),
        "shift" => "left shift".into(),
        "alt" => "left alt".into(),
        k => k.into(),
    }
}

/// 設定の操作のキー（無ければ空）
pub fn control(cfg: &Val, action: &str) -> String {
    cfg.get("controls").map(|c| c.s(action, "").to_string()).unwrap_or_default()
}

/// 長い文字を n 文字に（はみ出したら …）
pub fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n.saturating_sub(1)).collect::<String>() + "…"
    }
}

/// 折り返し（n 文字ごと。改行はそのまま）
pub fn wrap_chars(s: &str, n: usize) -> String {
    let mut out = vec![];
    for line in s.split('\n') {
        let cs: Vec<char> = line.chars().collect();
        if cs.is_empty() {
            out.push(String::new());
        }
        for ch in cs.chunks(n.max(1)) {
            out.push(ch.iter().collect());
        }
    }
    out.join("\n")
}
