//! 操作の説明とキー設定の画面（一時停止メニュー・F1・メニューのゲーム設定から開く。前の panels.rs の KeysPanel）。
//!
//! キーのボタンを押してから、割り当てたいキーを押すと変わる（Esc でやめる）。ほかの操作と同じキーなら入れ替える。
//! 設定は config/settings.json の controls に保存する。遊ぶ画面からもメニューからも開けるよう、
//! 画面の中身は [`KeysHost`]（設定を持つ物）だけを使う。

use crate::client::addon::PlayCtx;
use crate::client::menu::MenuCtx;
use crate::client::ui::{color, Act, Builder, Cx, Screen};
use crate::util::{config, Val};

use super::w::{dim, rgb, ub, ut, GREY};
use super::{cfg_key, key_name};

/// 操作の名前と表示（並べる順）
pub const ACTIONS: [(&str, &str); 23] = [
    ("forward", "前へ"), ("back", "後ろへ"), ("left", "左へ"), ("right", "右へ"),
    ("jump", "ジャンプ・上昇"), ("down", "下降"), ("jetpack", "ジェットパック"),
    ("interact", "使う・座る／降りる"), ("edit_script", "機器の設定・プログラム"),
    ("rotate", "置く向きを変える"), ("new_construct", "空中に置く"), ("inventory", "持ち物"), ("paint_menu", "塗る色を選ぶ"),
    ("third_person", "視点（一人称／三人称）"), ("camera_mode", "カメラモード"), ("save", "保存"), ("export", "OBJ 出力"), ("import", "読み込み"),
    ("city_marker", "目印（街）"), ("map", "マップ（地図・軌道）"), ("story_menu", "ストーリーの章"),
    ("toggle_help", "この画面"), ("debug_hud", "開発用の表示"),
];

/// そのほかの操作の説明
pub const OTHER: &str = "・マウス：視点
・左クリック：壊す・掘る
・右クリック：置く
・ホイールクリック：塗る（押したままなぞれる）
・左 Shift＋ホイールクリック：色を取る
・ホイール・1〜9：アイテムバーの選択
・Esc：一時停止メニュー
・Alt を押している間：
　カーソルが出て、画面のボタンを押せる
・操縦席：機器に割り当てたキー
　（推進機は Space、アクチュエーターは X など）
・使える物（操縦席・機器・お店・NPC）に
　近づくと、画面右にボタンが出る
　（E でいちばん上を使う）
・仮想ジョイスティック ON：
　左下のスティックで移動、
　ほかの所をなぞって視点";

/// キー設定の画面を開ける物（設定を持っている）
pub trait KeysHost: 'static {
    fn keys_cfg(&mut self) -> &mut Val;
}
impl KeysHost for PlayCtx {
    fn keys_cfg(&mut self) -> &mut Val {
        &mut self.cfg
    }
}
impl KeysHost for MenuCtx {
    fn keys_cfg(&mut self) -> &mut Val {
        &mut self.cfg
    }
}

/// 操作とキー設定の画面
pub struct KeysPanel {
    /// キーを待っている操作
    waiting: Option<String>,
    status: String,
    extra: Vec<String>,
}

const WAIT_COLOR: [f32; 4] = [0.75, 0.5, 0.15, 1.0];

impl KeysPanel {
    pub fn new(extra_help: Vec<String>) -> Self {
        KeysPanel { waiting: None, status: String::new(), extra: extra_help }
    }

    fn controls(cfg: &mut Val) -> &mut serde_json::Map<String, Val> {
        if !cfg.get("controls").map_or(false, |c| c.is_object()) {
            if let Some(o) = cfg.as_object_mut() {
                o.insert("controls".into(), Val::Object(Default::default()));
            }
        }
        cfg.get_mut("controls").and_then(|c| c.as_object_mut()).expect("controls は辞書")
    }

    fn save<C: KeysHost>(&mut self, cx: &mut Cx<'_, C>) {
        if let Err(e) = config::save(cx.app.keys_cfg()) {
            self.status = format!("保存できません: {e}");
        }
    }

    /// 操作 a にキー k を割り当てる（同じキーの操作とは入れ替え）
    fn assign<C: KeysHost>(&mut self, cx: &mut Cx<'_, C>, a: &str, k: &str) {
        let c = Self::controls(cx.app.keys_cfg());
        let old = c.get(a).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let mut swapped = None;
        for (other, _) in ACTIONS.iter() {
            if *other != a && c.get(*other).and_then(|v| v.as_str()) == Some(k) {
                c.insert(other.to_string(), Val::String(old.clone()));
                swapped = Some(*other);
            }
        }
        c.insert(a.to_string(), Val::String(k.to_string()));
        let name = |id: &str| ACTIONS.iter().find(|(x, _)| *x == id).map(|(_, n)| *n).unwrap_or(id).to_string();
        self.status = match swapped {
            Some(o) => format!("「{}」を {} にしました（「{}」と入れ替え：{}）", name(a), key_name(k), name(o), key_name(&old)),
            None => format!("「{}」を {} にしました", name(a), key_name(k)),
        };
        log::info!(target: "keys", "キー設定: {a} = {k}");
        self.save(cx);
    }

    fn reset<C: KeysHost>(&mut self, cx: &mut Cx<'_, C>) {
        let d = config::defaults();
        let c = Self::controls(cx.app.keys_cfg());
        if let Some(dc) = d.get("controls").and_then(|x| x.as_object()) {
            for (a, _) in ACTIONS.iter() {
                if let Some(v) = dc.get(*a) {
                    c.insert(a.to_string(), v.clone());
                }
            }
        }
        self.waiting = None;
        self.status = "初期値に戻しました".into();
        self.save(cx);
    }
}

impl<C: KeysHost> Screen<C> for KeysPanel {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut C) {
        dim(b, 0.5);
        b.panel(0.0, 0.0, 1.5, 0.92, rgb(0.07, 0.08, 0.11));
        ut(b, "操作とキー設定", 0.0, 0.42, 1.4, (0.0, 0.0), color::WHITE);
        ut(b, "キーのボタンを押してから、割り当てたいキーを押します（Esc でやめる）", 0.0, 0.37, 0.65, (0.0, 0.0), color::LIGHT_GRAY);
        let cfg = app.keys_cfg().clone();
        for (k, (a, label)) in ACTIONS.iter().enumerate() {
            let (col, row) = (k / 11, k % 11);
            let x = -0.68 + col as f64 * 0.5;
            let y = 0.31 - row as f64 * 0.052;
            ut(b, label, x, y, 0.7, (-0.5, 0.0), color::WHITE);
            let waiting = self.waiting.as_deref() == Some(*a);
            let key = super::control(&cfg, a);
            let txt = if waiting { "…".to_string() } else { key_name(&key) };
            let a2 = a.to_string();
            ub(b, &txt, x + 0.36, y, 0.13, 0.042, if waiting { WAIT_COLOR } else { color::BUTTON }, 0.7,
               Act::on(move |s: &mut KeysPanel, cx: &mut Cx<'_, C>| {
                   s.waiting = if s.waiting.as_deref() == Some(a2.as_str()) { None } else { Some(a2.clone()) };
                   s.status = if s.waiting.is_some() { "割り当てたいキーを押してください（Esc でやめる）".into() } else { String::new() };
                   cx.rebuild();
               }));
        }
        let mut help = format!("[そのほかの操作]\n{OTHER}");
        for e in &self.extra {
            for line in e.lines().filter(|l| !l.trim().is_empty()) {
                help += &format!("\n・{}", line.trim_start_matches('・'));
            }
        }
        ut(b, &help, 0.3, 0.33, 0.62, (-0.5, 0.5), rgb(0.85, 0.88, 0.92));
        ut(b, &self.status, 0.0, -0.335, 0.7, (0.0, 0.0), color::ORANGE);
        ub(b, "初期値に戻す", -0.15, -0.4, 0.22, 0.05, color::QUIET, 0.75, Act::on(|s: &mut KeysPanel, cx: &mut Cx<'_, C>| {
            s.reset(cx);
            cx.rebuild();
        }));
        ub(b, "閉じる", 0.15, -0.4, 0.22, 0.05, color::OK, 0.75, Act::on(|_: &mut KeysPanel, cx: &mut Cx<'_, C>| cx.close()));
        let _ = GREY;
    }

    fn on_key(&mut self, cx: &mut Cx<'_, C>, key: &str) -> bool {
        if key.ends_with(" up") || key.ends_with(" hold") || key.contains("mouse") || key.starts_with("scroll") {
            return true;
        }
        let Some(a) = self.waiting.clone() else {
            if key == "escape" {
                cx.close();
            }
            return true;
        };
        self.waiting = None;
        if key == "escape" {
            self.status = "やめました".into();
        } else {
            self.assign(cx, &a, &cfg_key(key));
        }
        cx.rebuild();
        true
    }
}
