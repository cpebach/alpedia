//! VRM の見た目 MOD（mod.json の id は "skinmodel(dummy)"。前の mods/skinmodel(dummy)/code）。
//! VRM のモデルをプレイヤーの見た目にする（三人称で表示）。
//!
//! - [`vrm`]：VRM（glTF バイナリ）を読む
//! - [`motion`]：手で書いた簡単なモーション
//! - [`spring`]：揺れもの（スプリングボーン）
//! - [`view`]：画面で描く（骨の行列を渡して画面が曲げる）
//!
//! ほかの MOD（登場人物など）は [`model`] で読み込み済みのモデルを取り、[`view::VrmBody`] で体を作れる。
//! モーション（カメラモードの動き）は [`register_emote`] で名前ごとに入れておき、体は Player::emote の名前で探す。
//! Player::emote_t0 は [`mono`]（この時計の秒）で入れる。

pub mod motion;
pub mod spring;
pub mod view;
pub mod vrm;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::client::addon::{ClientAddon, ClientCx, PlayerBody};
use crate::client::gfx::Gfx;
use crate::core::hooks::{Addon, AddonRef};
use crate::util::v3::V3;
use crate::util::{Val, ValExt};

pub use view::{BodyState, VrmBody, VrmModel};

/// mod.json の id
pub const MOD_ID: &str = "skinmodel(dummy)";

/// 光の向き（遊ぶ画面の SUN と同じ）
pub fn sun() -> V3 {
    crate::util::v3::unit([0.35, 0.85, 0.4])
}

/// モーションの時計（秒。プロセスを始めてから）。Player::emote_t0 はこの時計で入れる
pub fn mono() -> f64 {
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// モーション（秒 → 骨の向きの辞書）
pub type EmoteFn = Rc<dyn Fn(f64) -> Val>;

thread_local! {
    static MODELS: RefCell<HashMap<String, Rc<VrmModel>>> = RefCell::new(HashMap::new());
    static EMOTES: RefCell<HashMap<String, EmoteFn>> = RefCell::new(HashMap::new());
}

/// モーションを名前で入れる（カメラモードの表示名と同じ名前。登場人物の MOD・かわいいモーション MOD が使う）
pub fn register_emote(name: &str, f: EmoteFn) {
    EMOTES.with(|e| {
        e.borrow_mut().insert(name.to_string(), f);
    });
}

/// 名前のモーション
pub fn emote(name: &str) -> Option<EmoteFn> {
    EMOTES.with(|e| e.borrow().get(name).cloned())
}

/// 見た目の定義（players）の model が .vrm なら、読み込んだモデル（まだなら今読む）。.vrm でなければ Ok(None)
pub fn model(gfx: &mut Gfx, defn: &Val) -> Result<Option<Rc<VrmModel>>, String> {
    let path = defn.s("model", "").to_string();
    if path.is_empty() || !path.to_lowercase().ends_with(".vrm") {
        return Ok(None);
    }
    if let Some(m) = MODELS.with(|m| m.borrow().get(&path).cloned()) {
        return Ok(Some(m));
    }
    let v = vrm::Vrm::load(&path)?;
    let meta = &v.meta;
    let title = [meta.s("title", ""), meta.s("name", "")].into_iter().find(|s| !s.is_empty()).unwrap_or("?").to_string();
    let author = match meta.s("author", "") {
        "" => meta.list("authors").iter().filter_map(|a| a.as_str()).collect::<Vec<_>>().join(", "),
        a => a.to_string(),
    };
    log::info!(target: "skinmodel", "VRM を読み込み: {}（{title}、作者 {}、骨 {}、頂点 {}）", defn.s("id", "?"),
               if author.is_empty() { "?" } else { &author }, v.joint_node.len(), v.meshes.iter().map(|m| m.pos.len()).sum::<usize>());
    let m = Rc::new(VrmModel::new(gfx, defn, v, sun())?);
    MODELS.with(|mm| mm.borrow_mut().insert(path, m.clone()));
    Ok(Some(m))
}

/// ワールド側（中身は無い。名前だけ）
pub struct SkinModel;

impl Addon for SkinModel {
    fn name(&self) -> &str {
        "skinmodel"
    }
    fn mod_id(&self) -> &str {
        MOD_ID
    }
    crate::addon_any!();
}

pub fn world_addon() -> Result<AddonRef, String> {
    Ok(Rc::new(RefCell::new(SkinModel)))
}

/// 画面側：見た目の "model" が .vrm のプレイヤーの体を引き受ける。
/// ワールドを始めるときに、定義にある VRM を全部読み込んでおく（ゲーム中にファイルを読みに行かない）
pub struct SkinClient;

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    let defs: Vec<Val> = cx.play.world.registry.defs.get("players").map(|d| d.values().cloned().collect()).unwrap_or_default();
    for d in defs {
        model(cx.gfx, &d)?; // 読めなければここでエラー
    }
    Ok(Box::new(SkinClient))
}

/// プレイヤーの体（VRM）
pub struct SkinBody {
    pub body: VrmBody,
}

impl PlayerBody for SkinBody {
    fn update(&mut self, cx: &mut ClientCx<'_>, player: usize, shown: bool, dt: f64) {
        let Some(p) = cx.play.world.players.get(player) else { return };
        let st = BodyState::of_player(p);
        self.body.update(cx.gfx, cx.origin, &st, shown, dt);
    }
    fn destroy(&mut self, gfx: &mut Gfx) {
        self.body.destroy(gfx);
    }
}

impl ClientAddon for SkinClient {
    fn name(&self) -> &str {
        "skinmodel"
    }
    crate::client_any!();

    fn player_body(&mut self, cx: &mut ClientCx<'_>, player: usize) -> Option<Box<dyn PlayerBody>> {
        let defn = cx.play.world.players.get(player)?.defn.clone();
        let m = match model(cx.gfx, &defn) {
            Ok(Some(m)) => m,
            Ok(None) => return None,
            Err(e) => {
                log::error!(target: "skinmodel", "VRM を読めません: {e}");
                return None;
            }
        };
        match VrmBody::new(cx.gfx, crate::client::gfx::ROOT, m) {
            Ok(b) => Some(Box::new(SkinBody { body: b })),
            Err(e) => {
                log::error!(target: "skinmodel", "VRM の体を作れません: {e}");
                None
            }
        }
    }
}
