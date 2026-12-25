//! P：機器の名前の画面（前の screens_dev.rs の DevicePanel と device_ui の手伝い）。
//!
//! 名前を変える（同じ名前の機器はコンピューターからまとめて動く）。バルブは開き具合、推進機は使い方の説明も。
//! 名前を変えたら、古い名前を使っていたブロックプログラムも書き換える。閉じるのはボタンだけ。

use crate::client::addon::PlayCtx;
use crate::client::ui::{color, Act, Builder, Cx, Fld, Screen, TextId};
use crate::client::play::text::{params_recipes, recipe_text};
use crate::core::construct::Construct;
use crate::core::devices;
use crate::core::world::World;
use crate::script::blocks;
use crate::util::{Val, ValExt};

use super::inventory::type_name;
use super::w::{bt, quad, rgb, rgba, t, ta, GREY, WHITE};

/// 名前の文字数の上限
pub const NAME_LIMIT: usize = 24;
const BLUE: [f32; 4] = color::BUTTON;

/// 同じ名前の機器の番号
pub fn same_named(c: &Construct, name: &str) -> Vec<usize> {
    c.devs.iter().enumerate().filter(|(_, d)| d.as_ref().map_or(false, |d| d.name == name)).map(|(i, _)| i).collect()
}

/// 同じ名前の機器に番号を振る（name1, name2 …。並びは y・z・x の順）。振った数（1 つだけなら 0）
pub fn number_same_named(c: &mut Construct, name: &str) -> usize {
    let mut idx = same_named(c, name);
    if idx.len() < 2 {
        return 0;
    }
    idx.sort_by_key(|&k| {
        let cl = c.cells[k];
        (cl[1], cl[2], cl[0])
    });
    let mut used: std::collections::HashSet<String> = c.devs.iter().flatten().map(|d| d.name.clone()).collect();
    let (mut n, mut k) = (0, 1);
    for i in idx {
        while used.contains(&format!("{name}{k}")) {
            k += 1;
        }
        let new = format!("{name}{k}");
        if let Some(Some(d)) = c.devs.get_mut(i) {
            d.name = new.clone();
        }
        used.insert(new);
        k += 1;
        n += 1;
    }
    n
}

fn replace_dev(v: &mut Val, old: &str, new: &str, hit: &mut bool) {
    match v {
        Val::Object(o) => {
            for (k, x) in o.iter_mut() {
                if k == "dev" && x.as_str() == Some(old) {
                    *x = Val::String(new.to_string());
                    *hit = true;
                } else {
                    replace_dev(x, old, new, hit);
                }
            }
        }
        Val::Array(a) => {
            for x in a {
                replace_dev(x, old, new, hit);
            }
        }
        _ => {}
    }
}

/// 構築物のブロックプログラムの中の機器の名前 old を new に変える（.blocks.json と、変換した .py を書き直す）。書き直した数
pub fn update_programs(world: &mut World, cid: &str, old: &str, new: &str) -> usize {
    let scripts = world.dir.join("scripts");
    let mut count = 0;
    let mut done = vec![];
    let Some(c) = world.constructs.get_mut(cid) else { return 0 };
    for d in c.devs.iter_mut().flatten() {
        let bn = d.state.s("blocks", "").to_string();
        if bn.is_empty() {
            continue;
        }
        let path = scripts.join(&bn);
        let Ok(mut prog) = blocks::load(&path) else { continue };
        let mut hit = false;
        replace_dev(&mut prog, old, new, &mut hit);
        if !hit {
            continue;
        }
        match blocks::save_with_python(&scripts, &bn, &prog) {
            Ok(pyname) => done.push(pyname),
            Err(e) => {
                log::warn!(target: "device", "ブロックプログラムを書き直せません: {bn}: {e}");
                continue;
            }
        }
        d.state.remove("_env");
        count += 1;
    }
    for n in done {
        world.runner.invalidate(&n);
    }
    count
}

/// 機器の名前の画面
pub struct DevicePanel {
    cid: String,
    cell: [i64; 3],
    dtype: String,
    default_name: String,
    type_name: String,
    start_name: String,
    info: Option<TextId>,
    valve: Option<TextId>,
}

impl DevicePanel {
    pub fn new(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Self> {
        let c = play.world.constructs.get(cid)?;
        let d = c.devs.get(idx)?.as_ref()?;
        let empty = Val::Object(Default::default());
        let dd = c.reg.device(&d.def).unwrap_or(&empty);
        let dtype = dd.s("type", "").to_string();
        Some(DevicePanel {
            cid: cid.to_string(),
            cell: c.cells[idx],
            default_name: dd.s("name", &d.def).to_string(),
            type_name: type_name(&dtype).unwrap_or(dd.s("type", "機器")).to_string(),
            dtype,
            start_name: d.name.clone(),
            info: None,
            valve: None,
        })
    }

    fn index(&self, w: &World) -> Option<usize> {
        let c = w.constructs.get(&self.cid)?;
        let i = *c.index.get(&self.cell)?;
        c.devs.get(i)?.as_ref().map(|_| i)
    }

    fn ok(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let name = cx.field_text("name").trim().to_string();
        if let (Some(i), false) = (self.index(&cx.app.world), name.is_empty()) {
            let w = &mut cx.app.world;
            let c = w.constructs.get_mut(&self.cid).expect("構築物");
            let d = c.devs[i].as_mut().expect("機器");
            let old = std::mem::replace(&mut d.name, name.clone());
            if old != name {
                let n = if same_named(c, &old).is_empty() { update_programs(w, &self.cid, &old, &name) } else { 0 };
                let tail = if n != 0 { format!("（ブロックプログラム {n} 個も更新）") } else { String::new() };
                w.message(&format!("名前を変更: {old} → {name}{tail}"));
            }
        }
        cx.close();
    }

    fn number_all(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let Some(i) = self.index(&cx.app.world) else { return };
        let nv = cx.field_text("name").trim().to_string();
        let w = &mut cx.app.world;
        let c = w.constructs.get_mut(&self.cid).expect("構築物");
        let d = c.devs[i].as_mut().expect("機器");
        if !nv.is_empty() {
            d.name = nv;
        }
        let name = d.name.clone();
        let n = number_same_named(c, &name);
        let now = c.devs[i].as_ref().map(|d| d.name.clone()).unwrap_or_default();
        let msg = if n > 0 { format!("「{name}」{n} 個に番号を付けました") } else { format!("「{name}」という名前の機器は1つだけです") };
        w.message(&msg);
        cx.set_field("name", &now);
    }

    fn info_text(&self, cx: &mut Cx<'_, PlayCtx>) -> (String, Option<String>) {
        let Some(i) = self.index(&cx.app.world) else { return ("機器が見つかりません".into(), None) };
        let name = cx.field_text("name").trim().to_string();
        let c = &cx.app.world.constructs[&self.cid];
        let d = c.devs[i].as_ref().expect("機器");
        let valve = match self.dtype.as_str() {
            "valve" => {
                let o = d.state.f("open", 1.0);
                Some(format!("開き具合 {:.0}%{}", o * 100.0, if o <= 0.0 { "（閉）" } else { "" }))
            }
            "thruster" => Some(format!("出力の上限 {:.0}%", crate::core::devices::thrust_limit(&d.state) * 100.0)),
            "processor" => c.reg.device(&d.def).map(|dd| {
                let rs = params_recipes(dd);
                match devices::chosen_recipe(&d.state, rs.len()) {
                    Some(k) => format!("作る物：{}", recipe_text(&c.reg, &rs[k])),
                    None => "作る物：自動（ケイ砂・水・石などは、選んだときだけ使う）".into(),
                }
            }),
            _ => None,
        };
        let dup = same_named(c, &name).into_iter().filter(|k| *k != i).count();
        let mut lines = vec![format!("構築物: {}　種類: {}（{}）", c.name, self.type_name, d.def)];
        if name.is_empty() {
            lines.push("名前が空です".into());
        } else if dup > 0 {
            lines.push(format!("⚠ 同じ名前の機器がほかに {dup} 個あります（まとめて動きます）"));
        } else {
            lines.push("この構築物の中で一つだけの名前です（個別に制御できます）".into());
        }
        lines.push(format!("コンピューターからは  api.device(\"{name}\")"));
        (lines.join("\n"), valve)
    }
}

impl Screen<PlayCtx> for DevicePanel {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        super::w::dim(b, 0.55);
        quad(b, -0.55, 0.4, 0.55, -0.4, color::PANEL);
        ta(b, &format!("{} の設定", self.type_name), 0.0, 0.37, 0.035, WHITE, (0.5, 0.0));
        t(b, "名前", -0.5, 0.265, 0.0225, WHITE);
        b.field("name", -0.26 + 0.31, 0.25, 0.62, 0.05, Fld::new(self.start_name.clone()).limit(NAME_LIMIT).size(0.024).active(true)
            .submit(Act::on(|s: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| s.ok(cx))));
        bt(b, "既定の名前", -0.27, 0.16, 0.17, 0.042, BLUE, 0.0175, Act::on(|s: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| {
            let n = s.default_name.clone();
            cx.set_field("name", &n);
        }));
        bt(b, "1文字消す", -0.09, 0.16, 0.17, 0.042, BLUE, 0.0175, Act::on(|_: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| {
            let mut v = cx.field_text("name");
            v.pop();
            cx.set_field("name", &v);
        }));
        bt(b, "全部消す", 0.09, 0.16, 0.17, 0.042, BLUE, 0.0175, Act::on(|_: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| cx.set_field("name", "")));
        bt(b, "同名に番号を振る", 0.29, 0.16, 0.2, 0.042, rgb(0.6, 0.45, 0.15), 0.0175,
           Act::on(|s: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| s.number_all(cx)));
        self.info = Some(t(b, "", -0.5, 0.09, 0.018, GREY));
        if self.dtype != "processor" {
            t(b, "同じ名前の機器は、コンピューターからまとめて動きます。\n\
              名前を分けると、ブロックの機器選択や api.device(\"名前\") で個別に制御できます。\n\
              （名前はキーボードで入力します。日本語の入力もできます）", -0.5, -0.09, 0.0155, GREY);
        }
        self.valve = None;
        if self.dtype == "valve" {
            self.valve = Some(t(b, "", -0.5, -0.23, 0.02, WHITE));
            for (k, v) in [0.0, 0.1, 0.25, 0.5, 0.75, 1.0].into_iter().enumerate() {
                bt(b, &format!("{:.0}%", v * 100.0), -0.18 + k as f64 * 0.1, -0.245, 0.085, 0.042, BLUE, 0.0175,
                   Act::on(move |s: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| {
                       let Some(i) = s.index(&cx.app.world) else { return };
                       let c = cx.app.world.constructs.get_mut(&s.cid).expect("構築物");
                       let st = &mut c.devs[i].as_mut().expect("機器").state;
                       st.insert("open".into(), serde_json::json!(v));
                       if v > 0.0 {
                           st.insert("set".into(), serde_json::json!(v));
                       }
                   }));
            }
        } else if self.dtype == "processor" {
            // 作る物を選ぶ（自動＋レシピごと。ボタンの名前は原料）
            self.valve = Some(t(b, "", -0.5, -0.06, 0.019, [1.0, 0.85, 0.5, 1.0]));
            let labels: Vec<String> = self.index(&play.world).map_or(vec![], |i| {
                let c = &play.world.constructs[&self.cid];
                let dd = c.devs[i].as_ref().and_then(|d| c.reg.device(&d.def));
                dd.map_or(vec![], |dd| params_recipes(dd).iter().map(|r| {
                    r.get("in").and_then(|v| v.as_object()).map_or(vec![], |o| o.keys().map(|k| c.reg.res_name(k)).collect()).join("＋")
                }).collect())
            });
            for (k, lab) in std::iter::once("自動".to_string()).chain(labels).enumerate() {
                let (x, y) = (-0.4 + (k % 5) as f64 * 0.2, -0.125 - (k / 5) as f64 * 0.055);
                bt(b, &lab, x, y, 0.185, 0.045, if k == 0 { rgb(0.2, 0.5, 0.3) } else { BLUE }, 0.0165,
                   Act::on(move |s: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| {
                       let Some(i) = s.index(&cx.app.world) else { return };
                       let c = cx.app.world.constructs.get_mut(&s.cid).expect("構築物");
                       let st = &mut c.devs[i].as_mut().expect("機器").state;
                       if k == 0 {
                           st.remove("recipe");
                       } else {
                           st.insert("recipe".into(), serde_json::json!(k - 1));
                       }
                       st.insert("progress".into(), serde_json::json!(0.0));
                   }));
            }
        } else if self.dtype == "thruster" {
            t(b, "E で点火（電気を少し使う）。燃えている間は発電もする。機体を傾ける・回す（スピン）には、出力の上限を下げて使う。", -0.5, -0.19, 0.0155, [1.0, 0.85, 0.5, 1.0]);
            self.valve = Some(t(b, "", -0.5, -0.23, 0.02, WHITE));
            for (k, v) in [0.02, 0.05, 0.1, 0.25, 0.5, 1.0].into_iter().enumerate() {
                bt(b, &format!("{:.0}%", v * 100.0), -0.18 + k as f64 * 0.1, -0.245, 0.085, 0.042, BLUE, 0.0175,
                   Act::on(move |s: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| {
                       let Some(i) = s.index(&cx.app.world) else { return };
                       let c = cx.app.world.constructs.get_mut(&s.cid).expect("構築物");
                       c.devs[i].as_mut().expect("機器").state.insert("limit".into(), serde_json::json!(v));
                   }));
            }
        }
        bt(b, "OK", 0.2, -0.33, 0.16, 0.042, rgb(0.2, 0.5, 0.3), 0.02, Act::on(|s: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| s.ok(cx)));
        bt(b, "キャンセル", 0.38, -0.33, 0.16, 0.042, rgb(0.3, 0.3, 0.33), 0.02, Act::on(|_: &mut DevicePanel, cx: &mut Cx<'_, PlayCtx>| cx.close()));
        let _ = rgba;
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, _dt: f64) {
        let (info, valve) = self.info_text(cx);
        if let Some(id) = self.info {
            cx.set_text(id, &info);
        }
        if let (Some(id), Some(v)) = (self.valve, valve) {
            cx.set_text(id, &v);
        }
    }

    fn on_key(&mut self, _cx: &mut Cx<'_, PlayCtx>, _key: &str) -> bool {
        true // 閉じるのはボタンだけ（A-43）
    }
}
