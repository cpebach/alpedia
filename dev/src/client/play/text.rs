//! 遊ぶ画面の説明の文（前の client_play.rs の game_device_status_text・play_aim の文・play_item_text・HELP）。

use crate::core::actuator;
use crate::core::construct::{Construct, Device, DIR_NAMES};
use crate::core::devices;
use crate::core::hooks::Item;
use crate::core::registry::Registry;
use crate::core::world::World;
use crate::util::{Val, ValExt};

/// F1 の操作の説明
pub const HELP: &str = "[操作]  （Esc →「操作とキー設定」・F1 でいつでも見られます）
WASD 移動 / Space ジャンプ・上昇 / Ctrl 下降 / F ジェットパック
マウス 視点 / 左クリック 削除・掘る / 右クリック 設置 / ホイールクリック 塗る / B 塗る色を選ぶ
I インベントリ / ホイール・数字キー アイテムバーの選択 / R 向き変更 / N 空中に新しい構築物
E 機器の操作・操縦席に座る/降りる・街に固定・NPC と話す/取引 / V 三人称
P 機器の設定（名前）／プログラム編集／アクチュエーターの動作設定
F5 保存 / F9 見ている構築物を OBJ 出力 / F8 読み込みメニュー / K マップ（地図・軌道。Tab で切り替え）
Esc 一時停止メニュー（保存・メニューへ戻る・終了）
[操縦席] 数字キー：ホットバーの機能ブロックを動かす（I で入れ替え）/ ほかのキーはコンピューターのプログラムで割り当てる";

/// 座っている間にプログラムへ渡すキー
pub const SEAT_KEYS: [&str; 21] = ["w", "a", "s", "d", "q", "e", "space", "left control", "left shift", "x", "z", "c", "g",
    "up arrow", "down arrow", "left arrow", "right arrow", "1", "2", "3", "4"];

/// 近くの物の一覧に出さない（E で触るほどの物ではない）
pub const QUIET_DEVICES: [&str; 3] = ["pipe", "battery", "anchor"];

fn params<'a>(dd: &'a Val) -> &'a Val {
    dd.get("params").unwrap_or(&Val::Null)
}

/// 素材の名前
pub fn mat_name(reg: &Registry, id: &str) -> String {
    let name = reg.get("materials", id).map(|m| m.s("name", id).to_string()).unwrap_or_else(|| id.to_string());
    match id.split_once('#') {
        Some((_, c)) => format!("{name}（塗装 #{c}）"),
        None => name,
    }
}

/// 機器の今の状態を、遊ぶ人が読める言葉で
pub fn device_status_text(c: &Construct, i: usize, d: &Device, dd: &Val) -> String {
    let st = &d.state;
    let t = dd.s("type", "");
    let reg = &c.reg;
    let cap = params(dd).f("capacity", 0.0);
    let mut out = String::new();
    match t {
        "thruster" => {
            out = if st.b("lit", false) {
                let v = st.get("throttle").or_else(|| st.get("firing")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                format!("燃えている　出力 {:.0}%", v * 100.0)
            } else {
                "止まっている".into()
            };
        }
        "valve" => {
            let o = st.f("open", 0.0);
            out = format!("開き具合 {:.0}%{}", o * 100.0, if o <= 0.001 { "（閉）" } else { "" });
        }
        "tank" => {
            let cont: Vec<(String, f64)> = st.get("contents").and_then(|x| x.as_object()).map(|m| {
                m.iter().filter_map(|(k, v)| v.as_f64().filter(|&x| x >= 0.05).map(|x| (k.clone(), x))).collect()
            }).unwrap_or_default();
            if cont.is_empty() {
                out = format!("空{}", if cap != 0.0 { format!("（{:.0} まで入る）", cap) } else { String::new() });
            } else {
                let txt = reg.res_text(cont.iter().map(|(k, v)| (k, v)), ", ");
                out = format!("中身: {}{}", txt, if cap != 0.0 { format!(" / {:.0}", cap) } else { String::new() });
            }
        }
        "battery" => {
            let ch = st.f("charge", 0.0);
            let tail = if cap != 0.0 { format!(" / {:.1} MJ（{:.0}%）", cap / 1e6, ch / cap * 100.0) } else { " MJ".into() };
            out = format!("電気 {:.2}{}", ch / 1e6, tail);
        }
        "computer" => {
            out = if st.b("running", false) { "動いている".into() } else { "止まっている".into() };
            let b = st.s("blocks", "");
            let sc = st.s("script", "");
            let nm = if !b.is_empty() { b } else { sc };
            if !nm.is_empty() {
                out += &format!("　プログラム「{}」", nm).replace(".blocks.json", "").replace(".py", "");
            }
        }
        "actuator" => {
            let m = actuator::motion(Some(d), Some(reg));
            let val = match m {
                "piston" => format!("伸び {:.2}", st.f("ext", 0.0)),
                "both" => format!("角度 {:.0}°  伸び {:.2}", st.f("angle", 0.0), st.f("ext", 0.0)),
                _ => format!("角度 {:.0}°", st.f("angle", 0.0)),
            };
            let mode = if m == "hinge" { actuator::act_mode_name(Some(d)) } else { actuator::motion_name(m).to_string() };
            let att = if actuator::is_attached(c, i) { "あり" } else { "なし" };
            let pt = actuator::act_preset_text(st, actuator::is_hinge_dev(Some(d), Some(reg)));
            out = format!("{}  {}  結合 {}\n設定: {}", mode, val, att, pt);
        }
        "processor" => {
            let store: Vec<(String, f64)> = st.get("store").and_then(|x| x.as_object()).map(|m| {
                m.iter().filter_map(|(k, v)| v.as_f64().filter(|&x| x >= 0.5).map(|x| (k.clone(), x))).collect()
            }).unwrap_or_default();
            out = if st.b("working", false) {
                "動いている".into()
            } else if !st.b("enabled", true) {
                "止めている".into()
            } else {
                "待機中".into()
            };
            let rs = params_recipes(dd);
            if let Some(r) = crate::core::devices::chosen_recipe(st, rs.len()).map(|k| &rs[k]) {
                out += &format!("　{}", recipe_text(reg, r));
            }
            if !store.is_empty() {
                out += &format!("　中: {}", reg.res_text(store.iter().map(|(k, v)| (k, v)), ", "));
            }
        }
        "custom" if matches!(dd.s("behavior", ""), "bed" | "elevator") => {}
        "generator" | "antenna" | "air_vent" | "custom" => {
            out = if st.b("enabled", true) { "ON".into() } else { "OFF".into() };
            if t == "generator" && st.b("enabled", true) && !st.b("active", true) {
                out += "　日が当たっていないので発電していません";
            }
            if t == "air_vent" {
                let txt = match st.s("mode", "") {
                    "fill" => "与圧".to_string(),
                    "drain" => "減圧".to_string(),
                    x => x.to_string(),
                };
                out += &format!("　{}", txt);
            }
        }
        _ => {}
    }
    let err = st.s("error", "");
    if !err.is_empty() {
        out = format!("{}{}⚠ {}", out, if out.is_empty() { "" } else { "\n" }, err);
    }
    out
}

/// 見ているブロックの説明（前の play_aim の voxel の文）
pub fn voxel_info(world: &mut World, cid: &str, i: usize) -> String {
    let surv = !world.creative();
    let Some(c) = world.constructs.get_mut(cid) else { return String::new() };
    let reg = c.reg.clone();
    let mut info = format!("{}  [{}]", c.name, mat_name(&reg, &c.mats[i]));
    if c.anchored() {
        info += "  ［固定中：機器以外のブロックで E を押すと切り離し］";
    }
    if let Some(d) = c.devs.get(i).and_then(|d| d.as_ref()) {
        let dd = reg.device(&d.def).cloned().unwrap_or(Val::Null);
        let t = dd.s("type", "");
        info += &format!("\n{}", d.name);
        if dd.b("directional", false) {
            info += &format!("  向き {}", DIR_NAMES[d.dir.min(5)]);
        }
        let same = c.devs.iter().flatten().filter(|x| x.name == d.name).count();
        if same > 1 {
            info += &format!("  （同じ名前が {} 個：まとめて動く）", same);
        }
        let beh = dd.s("behavior", "");
        let hint = match t {
            "computer" if d.name == crate::land::megalopolis::build::KIOSK && crate::land::megalopolis::MegaSystem::kiosk_id(cid) => "E 買い物をする",
            "computer" => "E 起動/停止・P プログラム",
            "thruster" => "E 点火・止めるのはバルブで",
            "valve" => "E 開閉・P 開き具合",
            "actuator" => "E 実行・P 動作の設定",
            "tank" => if surv { "E 手持ちの燃料を入れる" } else { "E 中身の切り替え" },
            "processor" => if surv { "E 原料を入れる・できた物を受け取る　P 作る物を選ぶ" } else { "P 設定" },
            "seat" => "E 座る",
            "custom" if beh == "bed" => "E 休む（ここからリスポーン）・P 名前",
            "custom" if beh == "elevator" => "E 同じ名前のエレベーターへ・P 名前（同じ名前どうしで行き来）",
            _ => "P 名前の設定",
        };
        info += &format!("\n［{}］", hint);
        let txt = device_status_text(c, i, d, &dd);
        if !txt.is_empty() {
            info += &format!("\n{}", txt);
        }
    }
    let s = &c.status;
    if s.capacity > 0.0 || s.production > 0.0 || s.demand > 0.0 {
        info += &format!("\n電力 {:.2}/{:.1} MJ  発電 {:.1} kW  消費 {:.1} kW", s.stored / 1e6, s.capacity / 1e6, s.production / 1e3, s.demand / 1e3);
    }
    let cav = devices::dev_cavity_report(c);
    if !cav.is_empty() {
        let parts: Vec<String> = cav.iter().map(|x| format!("{}セル {:.1}kPa", x.1, x.2)).collect();
        info += &format!("\n気密空洞: {}", parts.join(", "));
    }
    let tot = devices::dev_storage_total(c);
    if !tot.is_empty() {
        info += &format!("\n機械の中の物: {}", reg.res_text(tot.iter(), ", "));
    }
    info
}

/// アイテムバーの選んでいる枠の説明
pub fn item_text(reg: &Registry, item: Option<&Item>, sel: usize, dir_index: usize) -> String {
    match item {
        None => format!("[{}] （空）", sel + 1),
        Some(Item::Material(id)) => format!("[{}] 素材: {}", sel + 1, mat_name(reg, id)),
        Some(Item::Device(id)) => {
            let dd = reg.device(id).cloned().unwrap_or(Val::Null);
            let extra = if dd.b("directional", false) { format!("  向き {}", DIR_NAMES[dir_index.min(5)]) } else { String::new() };
            format!("[{}] 機器: {}{}", sel + 1, dd.s("name", id), extra)
        }
    }
}

/// 近くの物のボタンの文（機器の種類ごと）
pub fn nearby_label(t: &str, surv: bool) -> &'static str {
    match t {
        "seat" => "座る",
        "computer" => "起動・停止",
        "tank" => if surv { "燃料を入れる" } else { "中身を切り替える" },
        "actuator" => "動かす",
        "processor" => if surv { "原料を入れる・受け取る" } else { "ON/OFF" },
        "thruster" => "点火",
        "valve" => "開閉",
        "crank" => "回す",
        _ => "操作",
    }
}

/// 精錬機・加工機の定義のレシピ
pub fn params_recipes(dd: &Val) -> &[Val] {
    crate::core::devices::params_of(dd).list("recipes")
}

/// レシピの文：「ボーキサイト 10 → アルミニウム 4」
pub fn recipe_text(reg: &crate::core::registry::Registry, r: &Val) -> String {
    let side = |k: &str| {
        let m: Vec<(String, f64)> = r.get(k).and_then(|x| x.as_object()).map(|o| o.iter().map(|(a, b)| (a.clone(), b.as_f64().unwrap_or(0.0))).collect()).unwrap_or_default();
        reg.res_text(m.iter().map(|(k, v)| (k, v)), "、")
    };
    format!("{} → {}", side("in"), side("out"))
}
