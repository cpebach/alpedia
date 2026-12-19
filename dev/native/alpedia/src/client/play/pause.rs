//! 一時停止メニュー（Esc。前の screens.rs の Pause）。

use crate::client::addon::PlayCtx;
use crate::client::panels::{self, PanelReq};
use crate::client::sound;
use crate::client::ui::{Act, Builder, Cx, Screen};
use crate::util::{config, Val, ValExt};

use crate::client::panels::w::{dim, rgb, ub, ut};

/// 一時停止メニュー
pub struct Pause {
    /// リスポーンをもう一度押すと資源をなくして戻る（サバイバル）
    armed: bool,
}

impl Pause {
    pub fn new() -> Pause {
        Pause { armed: false }
    }
}

impl Default for Pause {
    fn default() -> Self {
        Self::new()
    }
}

fn audio(cfg: &mut Val) -> &mut serde_json::Map<String, Val> {
    if !cfg.get("audio").map_or(false, |a| a.is_object()) {
        if let Some(o) = cfg.as_object_mut() {
            o.insert("audio".into(), Val::Object(Default::default()));
        }
    }
    cfg.get_mut("audio").and_then(|a| a.as_object_mut()).expect("audio は辞書")
}

fn save_cfg(cfg: &Val) {
    if let Err(e) = config::save(cfg) {
        log::warn!(target: "pause", "設定を保存できません: {e}");
    }
}

type C<'a> = Cx<'a, PlayCtx>;

fn act(f: impl Fn(&mut Pause, &mut C<'_>) + 'static) -> Act {
    Act::on(f)
}

impl Screen<PlayCtx> for Pause {
    fn build(&mut self, b: &mut Builder<'_>, app: &mut PlayCtx) {
        dim(b, 0.45);
        let client = app.is_client;
        let hosting = app.world.net.is_some() && !client;
        let mut items: Vec<(&str, Act)> = vec![("続ける", act(|_, cx| cx.close()))];
        if client {
            items.push(("ワールドから抜けてメニューへ", act(|_, cx| cx.app.leave = Some("menu".into()))));
            items.push(("ワールドから抜けて終了", act(|_, cx| cx.app.leave = Some("quit".into()))));
        } else {
            items.push(("保存する（F5）", act(|_, cx| {
                cx.app.world.save();
                cx.app.world.message("保存しました");
            })));
            items.push(("保存してメニューへ", act(|_, cx| cx.app.leave = Some("menu".into()))));
            items.push(("保存せずにメニューへ", act(|_, cx| cx.app.leave = Some("menu!nosave".into()))));
            items.push(("保存して終了", act(|_, cx| cx.app.leave = Some("quit".into()))));
            if !hosting {
                items.push(("LAN に公開（マルチプレイ）", act(|_, cx| {
                    panels::push(PanelReq::Host);
                    cx.close();
                })));
            }
        }
        let top = 0.3;
        let n_right = 8usize;
        let bottom = top - items.len().max(n_right) as f64 * 0.08 - 0.05 - if hosting { 0.05 } else { 0.0 };
        let (x0, x1, y0, y1) = (-0.62, 0.62, bottom, top + 0.1);
        b.panel((x0 + x1) / 2.0, (y0 + y1) / 2.0, x1 - x0, y1 - y0, rgb(0.07, 0.08, 0.11));
        ut(b, "一時停止", 0.0, top + 0.07, 1.4, (0.0, 0.0), [1.0; 4]);
        let (xl, xr) = (-0.31, 0.31);
        let n_items = items.len();
        for (k, (label, a)) in items.into_iter().enumerate() {
            let c = if k == 0 { rgb(0.2, 0.45, 0.3) } else { rgb(0.22, 0.25, 0.32) };
            ub(b, label, xl, top - 0.04 - k as f64 * 0.08, 0.5, 0.06, c, 0.95, a);
        }
        if hosting {
            let addr = app.extra.downcast_ref::<Vec<String>>().map(|v| v.iter().take(2).cloned().collect::<Vec<_>>().join("  ")).unwrap_or_default();
            ut(b, &format!("LAN に公開中: {addr}"), xl, top - 0.04 - n_items as f64 * 0.08 + 0.01, 0.8, (0.0, 0.0), [1.0; 4]);
        }
        // 右の列：キー設定・読み込み・出力・音量・見た目・リスポーン
        let blue = rgb(0.22, 0.3, 0.42);
        let au = app.cfg.get("audio").cloned().unwrap_or(Val::Null);
        let touch = app.cfg.get("controls").map_or(false, |c| c.b("touch", false));
        let right: Vec<(String, Act)> = vec![
            ("操作とキー設定".into(), act(|_, cx| {
                cx.close();
                let extra = vec![];
                cx.open(panels::keys_panel_play(extra));
            })),
            ("読み込み（設計図・OBJ）".into(), act(|_, cx| {
                cx.close();
                let s = panels::import_panel(cx.app);
                cx.open(s);
            })),
            ("見ている構築物を OBJ で出力".into(), act(|_, cx| {
                cx.close();
                panels::push(PanelReq::Export);
            })),
            (format!("BGM {} %（押すと +10）", au.f("bgm", 0.0) as i64), act(|s, cx| s.volume(cx, "bgm"))),
            (format!("効果音 {} %（押すと +10）", au.f("sfx", 0.0) as i64), act(|s, cx| s.volume(cx, "sfx"))),
            (format!("仮想ジョイスティック {}", if touch { "ON" } else { "OFF" }), act(|_, cx| {
                let on = !cx.app.cfg.get("controls").map_or(false, |c| c.b("touch", false));
                if let Some(c) = cx.app.cfg.get_mut("controls").and_then(|c| c.as_object_mut()) {
                    c.insert("touch".into(), Val::Bool(on));
                }
                save_cfg(&cx.app.cfg);
                cx.app.world.message(&format!("タッチ操作（仮想ジョイスティック） {}", if on { "ON" } else { "OFF" }));
                cx.rebuild();
            })),
        ];
        let n_right = right.len();
        for (k, (label, a)) in right.into_iter().enumerate() {
            ub(b, &label, xr, top - 0.04 - k as f64 * 0.08, 0.5, 0.06, blue, 0.9, a);
        }
        let y = top - 0.04 - n_right as f64 * 0.08;
        let defn = &app.world.local_player().defn;
        let nm = defn.s("name", defn.s("id", "")).to_string();
        ut(b, &format!("見た目: {nm}"), xr, y, 0.9, (0.0, 0.0), [1.0; 4]);
        if app.world.registry.defs.get("players").map_or(0, |p| p.len()) > 1 {
            for (dx, d, t) in [(-0.22, -1i64, "◀"), (0.22, 1, "▶")] {
                ub(b, t, xr + dx, y, 0.045, 0.045, blue, 0.8, act(move |_, cx| skin(cx, d)));
            }
        }
        if !client {
            let armed = self.armed;
            let label = if armed { "もう一度：資源をなくして戻る" } else { "リスポーン（戻る）" };
            let c = if armed { rgb(0.6, 0.3, 0.2) } else { rgb(0.4, 0.3, 0.2) };
            ub(b, label, xr, y - 0.08, 0.5, 0.06, c, 0.9, act(|s, cx| {
                if !cx.app.world.creative() && !s.armed {
                    s.armed = true;
                    cx.rebuild();
                    return;
                }
                cx.close();
                cx.app.world.respawn(None);
            }));
        }
    }

    fn on_key(&mut self, _cx: &mut C<'_>, _key: &str) -> bool {
        // Esc をもう一度押しても何もしない（戻るのは「続ける」だけ）
        true
    }
}

impl Pause {
    fn volume(&mut self, cx: &mut C<'_>, key: &str) {
        let a = audio(&mut cx.app.cfg);
        let x = a.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
        let v = if x >= 100 { 0 } else { 100.min((x.div_euclid(10) + 1) * 10) };
        a.insert(key.into(), Val::from(v));
        sound::apply(&cx.app.cfg);
        if key == "sfx" {
            panels::sfx("click");
        }
        save_cfg(&cx.app.cfg);
        cx.rebuild();
    }
}

/// 見た目を変える（ワールドに入っている MOD の見た目から）
fn skin(cx: &mut C<'_>, step: i64) {
    let w = &mut cx.app.world;
    let ids: Vec<String> = w.registry.defs.get("players").map(|p| p.keys().cloned().collect()).unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    let cur = w.local_player().defn.s("id", "").to_string();
    let i = ids.iter().position(|x| *x == cur).unwrap_or(0) as i64;
    let n = ids.len() as i64;
    let d = w.player_def(&ids[(i + step).rem_euclid(n) as usize]);
    let name = d.s("name", "").to_string();
    w.local_player_mut().defn = d;
    w.message(&format!("見た目: {name}"));
    cx.rebuild();
}
