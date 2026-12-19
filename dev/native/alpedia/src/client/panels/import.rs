//! F8：読み込み（設計図・OBJ・構築物。前の import_ui.rs）。
//!
//! 左に読み込めるファイルの一覧（ワールドの imports・exports、設計図、ほかのワールド）、右にくわしい中身と
//! 置いたときの大きさ・ボクセル数・費用。外部の OBJ は大きさ・細かさ・素材を選べる。
//! 「OK（目の前に置く）」で world.place_import。閉じるのはボタンだけ（ホイールでページ送り）。

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::client::addon::PlayCtx;
use crate::client::ui::{color, Act, Btn, Builder, Cx, Screen, TEXT_UNIT};
use crate::core::modmeta;
use crate::core::objio::{self, ImportData, ImportInfo};
use crate::util::{paths, ValExt};

use super::w::{rgb, rgba, ub, ut};

const ROWS: usize = 13;
const VOXEL_SIZES: [f64; 3] = [0.25, 0.5, 1.0];
const WARN_VOXELS: usize = 20000;

fn fmt_len(x: f64) -> String {
    if x < 10.0 { format!("{x:.2}") } else { format!("{x:.1}") }
}

/// 読み込みの画面
pub struct ImportPanel {
    sources: Vec<(String, PathBuf)>,
    sel: Option<usize>,
    page: usize,
    info: Option<ImportInfo>,
    error: String,
    status: String,
    voxel_size: f64,
    material: String,
    longest: f64,
    data: Option<ImportData>,
    data_key: String,
    data_err: String,
    can_place: bool,
    bp_names: BTreeMap<PathBuf, String>,
}

impl ImportPanel {
    pub fn new(play: &mut PlayCtx) -> Self {
        let vs = play.world.settings.f("voxel_size", 0.5);
        let mut s = ImportPanel { sources: vec![], sel: None, page: 0, info: None, error: String::new(), status: String::new(), voxel_size: vs,
                                  material: "steel".into(), longest: 1.0, data: None, data_key: String::new(), data_err: String::new(), can_place: false,
                                  bp_names: BTreeMap::new() };
        s.rescan(play);
        s
    }

    fn usable(play: &mut PlayCtx, src: &(String, PathBuf)) -> bool {
        if !src.0.starts_with("設計図") {
            return true;
        }
        if !play.world.blueprints_allowed() {
            return false;
        }
        let Ok((meta, _, _)) = objio::resolve(&src.1) else { return true };
        meta.list("requires").iter().filter_map(|r| r.as_str()).all(|r| play.world.mods.iter().any(|m| m == r))
    }

    fn rescan(&mut self, play: &mut PlayCtx) {
        let all = objio::list_sources(&play.world.dir, &paths::saves(), &play.world.mods);
        let srcs: Vec<(String, PathBuf)> = all.into_iter().filter(|x| Self::usable(play, x)).collect();
        let cur = self.sel.and_then(|k| self.sources.get(k)).map(|x| x.1.clone());
        self.sources = srcs;
        self.sel = cur.and_then(|c| self.sources.iter().position(|x| x.1 == c));
        if self.sel.is_none() && !self.sources.is_empty() {
            self.select(play, 0);
        }
    }

    fn bp_name(&mut self, p: &PathBuf) -> String {
        if let Some(n) = self.bp_names.get(p) {
            return n.clone();
        }
        let fname = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let n = std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|j| j.get("name").and_then(|n| n.as_str()).filter(|s| !s.is_empty()).map(String::from)).unwrap_or(fname);
        self.bp_names.insert(p.clone(), n.clone());
        n
    }

    fn select(&mut self, play: &mut PlayCtx, k: usize) {
        self.sel = Some(k);
        self.page = k / ROWS;
        self.info = None;
        self.data = None;
        self.data_key.clear();
        self.error.clear();
        self.status.clear();
        let p = self.sources[k].1.clone();
        let reg = play.world.registry.clone();
        match objio::inspect(&reg, &p) {
            Ok(i) => self.info = Some(i),
            Err(e) => {
                log::warn!(target: "import_ui", "読み込みの下調べに失敗: {}: {e}", p.display());
                self.error = format!("このファイルは読み込めません: {e}");
            }
        }
        if let Some(inf) = self.info.as_ref().filter(|i| i.kind == "obj") {
            let mx = inf.extent.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let orig = if mx != 0.0 { mx } else { 1.0 };
            self.voxel_size = inf.voxel_size.unwrap_or_else(|| play.world.settings.f("voxel_size", 0.5));
            self.longest = if inf.meta.get("scale").is_some_and(|s| !s.is_null()) {
                orig * inf.scale
            } else if (0.5..=40.0).contains(&orig) {
                orig
            } else {
                8.0 // mm 単位で作られた OBJ などはとりあえず 8 m に
            };
            let dm = inf.default_material.clone().unwrap_or_default();
            self.material = if reg.get("materials", &dm).is_some() { dm } else { "steel".into() };
        }
    }

    fn changed(&mut self) {
        self.data = None;
        self.data_key.clear();
        self.status.clear();
    }

    /// 置く物をボクセルにする（選んだ物・大きさ・細かさ・素材が変わったときだけ）
    fn prepare(&mut self, play: &mut PlayCtx) {
        let Some(inf) = self.info.as_ref() else { return };
        if !self.error.is_empty() {
            return;
        }
        let Some(k) = self.sel else { return };
        let p = self.sources[k].1.clone();
        let (key, vs, scale, mat) = if inf.kind == "voxels" {
            (format!("v:{}", p.display()), None, None, None)
        } else {
            let mx = inf.extent.iter().copied().fold(f64::NEG_INFINITY, f64::max).max(1e-9);
            let scale = self.longest / mx;
            (format!("o:{}:{:.6}:{}:{}", p.display(), scale, self.voxel_size, self.material), Some(self.voxel_size), Some(scale), Some(self.material.clone()))
        };
        if key == self.data_key {
            return;
        }
        self.data_key = key;
        self.data = None;
        let reg = play.world.registry.clone();
        match objio::import_construct(&reg, &p, vs, scale, mat.as_deref(), 200_000) {
            Ok(d) => {
                self.data = Some(d);
                self.data_err.clear();
            }
            Err(e) => {
                log::warn!(target: "import_ui", "ボクセル化できません: {e}");
                self.data_err = e;
            }
        }
    }

    /// 右のくわしい中身と費用
    fn detail(&mut self, play: &mut PlayCtx) -> (String, String) {
        let mut lines: Vec<String> = vec![];
        let mut cost_lines: Vec<String> = vec![];
        self.can_place = false;
        let Some(k) = self.sel.filter(|_| !self.sources.is_empty()) else { return ("左の一覧から置くものを選んでください".into(), String::new()) };
        if !self.error.is_empty() {
            return (self.error.clone(), String::new());
        }
        self.prepare(play);
        let reg = play.world.registry.clone();
        let matname = |m: &str| reg.material_val(m).s("name", m).to_string();
        let (group, p) = self.sources[k].clone();
        let Some(inf) = self.info.as_ref() else { return (String::new(), String::new()) };
        lines.push(format!("名前: {}", inf.name));
        lines.push(format!("場所: {}/{}", group, p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
        if !inf.description.is_empty() {
            lines.push(inf.description.clone());
        }
        let need = inf.requires.iter().filter(|r| !play.world.mods.contains(r)).count();
        if !inf.requires.is_empty() {
            let names: Vec<String> = inf.requires.iter().map(|r| modmeta::name_of(r, None)).collect();
            lines.push(format!("必要な MOD: {}{}", names.join("、"),
                               if need == 0 { "" } else { "（このワールドに入っていません。ワールド設定の「MOD を選ぶ」で入れてください）" }));
        }
        if inf.kind == "voxels" {
            lines.push("種類: ゲーム内で作った構築物（ボクセル・機器をそのまま再現）".into());
            let n_sc = self.data.as_ref().map_or(0, |d| d.scripts.len());
            if n_sc > 0 {
                lines.push(format!("プログラム {n_sc} 個も一緒に入ります（scripts フォルダへ）"));
            }
        } else {
            let e = inf.extent;
            lines.push(format!("種類: 外部の OBJ（三角形 {} 個をボクセルに変換）", inf.n_tris));
            lines.push(format!("元の大きさ: {} × {} × {}（OBJ の単位）", fmt_len(e[0]), fmt_len(e[1]), fmt_len(e[2])));
            if !inf.mapping.is_empty() {
                let parts: Vec<String> = inf.mapping.iter().take(4).map(|(a, b)| format!("{a}→{}", matname(b))).collect();
                lines.push(format!("素材の対応: {}", parts.join("、")));
            }
        }
        match &self.data {
            None => lines.push(format!("※ ボクセルにできません: {}", self.data_err)),
            Some(data) if data.voxels.is_empty() => lines.push("※ ボクセルが 0 個です（小さすぎるか、閉じていないメッシュです）".into()),
            Some(data) => {
                let mut lo = [i64::MAX; 3];
                let mut hi = [i64::MIN; 3];
                let mut n_dev = 0;
                let mut mats: indexmap::IndexMap<String, usize> = Default::default();
                for v in &data.voxels {
                    for i in 0..3 {
                        lo[i] = lo[i].min(v.cell[i]);
                        hi[i] = hi[i].max(v.cell[i]);
                    }
                    if v.dev.as_ref().is_some_and(crate::util::val::truthy) {
                        n_dev += 1;
                    } else {
                        *mats.entry(v.mat.clone()).or_default() += 1;
                    }
                }
                let ext: Vec<f64> = (0..3).map(|i| (hi[i] - lo[i] + 1) as f64 * data.size).collect();
                let nv = data.voxels.len();
                lines.push(format!("置いたときの大きさ: {} × {} × {} m（ボクセル {} m）", fmt_len(ext[0]), fmt_len(ext[1]), fmt_len(ext[2]),
                                   crate::script::pyfmt::fmt_g(data.size)));
                lines.push(format!("ボクセル {nv} 個{}", if n_dev > 0 { format!("・機器 {n_dev} 個") } else { String::new() }));
                if !mats.is_empty() {
                    let mut top: Vec<(String, usize)> = mats.into_iter().collect();
                    top.sort_by_key(|kv| std::cmp::Reverse(kv.1));
                    let parts: Vec<String> = top.iter().take(5).map(|(m, n)| format!("{} {n}", matname(m))).collect();
                    lines.push(format!("素材: {}", parts.join("、")));
                }
                if nv > WARN_VOXELS {
                    lines.push(format!("※ ボクセルが多いので動きが重くなります（{WARN_VOXELS} 個までがおすすめ）"));
                }
                let mut can = need == 0;
                if !play.world.creative() {
                    let cost = play.world.voxels_cost(&data.voxels);
                    let inv = &play.world.local_player().inventory;
                    cost_lines.push("必要な資源（サバイバル）".into());
                    if cost.is_empty() {
                        cost_lines.push("　なし".into());
                    }
                    for (k, v) in &cost {
                        let have = inv.get(k).copied().unwrap_or(0.0);
                        let ok = have >= *v;
                        cost_lines.push(format!("・{} {:.0}（手持ち {:.0}）{}", reg.res_name(k), v, have,
                                                if ok { "　足りています".to_string() } else { format!("　{:.0} 足りません", v - have) }));
                        if !ok {
                            can = false;
                        }
                    }
                } else {
                    cost_lines.push("クリエイティブ：資源は要りません".into());
                }
                self.can_place = can;
            }
        }
        (lines.join("\n"), cost_lines.join("\n"))
    }

    fn ok(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let data = match (&self.data, self.can_place) {
            (Some(d), true) => d.clone(),
            _ => {
                self.status = "置けません（上の ※ や「足りません」を確認してください）".into();
                cx.rebuild();
                return;
            }
        };
        let look = cx.app.world.local_player().look_fwd;
        if cx.app.world.place_import(data, None, Some(look)).is_none() {
            self.status = cx.app.world.msgs.back().map(|m| m.1.clone()).unwrap_or_else(|| "置けませんでした".into());
            cx.rebuild();
            return;
        }
        cx.close();
    }

    fn set_page(&mut self, page: i64) {
        let n_pages = self.sources.len().div_ceil(ROWS).max(1) as i64;
        self.page = page.clamp(0, n_pages - 1) as usize;
    }
}

fn on(f: impl Fn(&mut ImportPanel, &mut PlayCtx) + 'static) -> Act {
    Act::on(move |s: &mut ImportPanel, cx: &mut Cx<'_, PlayCtx>| {
        f(s, cx.app);
        cx.rebuild();
    })
}

impl Screen<PlayCtx> for ImportPanel {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        super::w::dim(b, 0.55);
        b.panel(0.0, 0.0, 1.56, 0.92, rgb(0.07, 0.08, 0.11));
        ut(b, "読み込み（設計図・OBJ・構築物）", -0.75, 0.425, 1.3, (-0.5, 0.5), color::WHITE);
        // 一覧
        let (x0, y0) = (-0.5, 0.35);
        let n = self.sources.len();
        if n == 0 {
            ut(b, "読み込めるファイルがありません。\n\n\
                   saves/<ワールド>/imports に .obj（と .alp.json）を\n置いて「一覧を更新」を押してください。\n\
                   F9 で出力した構築物は exports に入り、\nここに自動で出てきます。", -0.74, 0.3, 0.68, (-0.5, 0.5), color::LIGHT_GRAY);
        } else {
            let start = self.page * ROWS;
            let mut last_group: Option<String> = None;
            for (row, k) in (start..(start + ROWS).min(n)).enumerate() {
                let (group, p) = self.sources[k].clone();
                let y = y0 - row as f64 * 0.05;
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let mut label = if name.chars().count() <= 30 { name } else { name.chars().take(28).collect::<String>() + "…" };
                if group.starts_with("設計図") {
                    label = self.bp_name(&p);
                }
                if last_group.as_deref() != Some(group.as_str()) {
                    label = format!("[{group}] {label}");
                    last_group = Some(group);
                }
                let col = if self.sel == Some(k) { rgb(0.3, 0.45, 0.65) } else { rgb(0.16, 0.18, 0.23) };
                b.button(&label, x0, y, 0.5, 0.044, Btn::new().color(col).text_size(TEXT_UNIT * 0.62).left(0.015), on(move |s, p| s.select(p, k)));
            }
            let n_pages = n.div_ceil(ROWS);
            if n_pages > 1 {
                let yb = y0 - ROWS as f64 * 0.05;
                let pg = self.page as i64;
                ub(b, "▲", -0.66, yb, 0.06, 0.042, color::BUTTON, 0.7, on(move |s, _| s.set_page(pg - 1)));
                ut(b, &format!("{}/{}", self.page + 1, n_pages), -0.6, yb, 0.7, (-0.5, 0.0), color::LIGHT_GRAY);
                ub(b, "▼", -0.34, yb, 0.06, 0.042, color::BUTTON, 0.7, on(move |s, _| s.set_page(pg + 1)));
            }
        }
        // くわしい中身
        let (detail, cost) = self.detail(play);
        ut(b, &detail, -0.17, 0.36, 0.72, (-0.5, 0.5), color::LIGHT_GRAY);
        ut(b, &cost, -0.17, -0.2, 0.72, (-0.5, 0.5), color::WHITE);
        // OBJ の大きさ・細かさ・素材
        if self.info.as_ref().is_some_and(|i| i.kind == "obj") && self.error.is_empty() {
            let reg = play.world.registry.clone();
            let mut y = -0.03;
            ut(b, "大きさ（いちばん長い辺）", -0.17, y + 0.045, 0.7, (-0.5, 0.0), color::WHITE);
            ut(b, &format!("{} m", fmt_len(self.longest)), -0.17, y, 0.8, (-0.5, 0.0), color::WHITE);
            let items: [(&str, f64); 5] = [("×½", 0.5), ("−10%", 1.0 / 1.1), ("+10%", 1.1), ("×2", 2.0), ("元の大きさ", 0.0)];
            for (k, (lab, f)) in items.into_iter().enumerate() {
                let x = k as f64 * 0.085 + if k == 4 { 0.02 } else { 0.0 };
                ub(b, lab, x, y, if k < 4 { 0.08 } else { 0.1 }, 0.042, color::BUTTON, 0.7, on(move |s, _| {
                    if f == 0.0 {
                        s.longest = s.info.as_ref().map_or(1.0, |i| i.extent.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                    } else {
                        s.longest = (s.longest * f).clamp(0.2, 500.0);
                    }
                    s.changed();
                }));
            }
            y -= 0.065;
            ut(b, "細かさ（ボクセル）", -0.17, y, 0.7, (-0.5, 0.0), color::WHITE);
            for (k, v) in VOXEL_SIZES.into_iter().enumerate() {
                let col = if (v - self.voxel_size).abs() < 1e-9 { rgb(0.3, 0.45, 0.65) } else { rgb(0.2, 0.22, 0.28) };
                ub(b, &format!("{} m", crate::script::pyfmt::fmt_g(v)), 0.085 + k as f64 * 0.085, y, 0.08, 0.042, col, 0.7, on(move |s, _| {
                    s.voxel_size = v;
                    s.changed();
                }));
            }
            y -= 0.06;
            ut(b, "素材", -0.17, y, 0.7, (-0.5, 0.0), color::WHITE);
            for (d, lab, x) in [(-1i64, "◀", 0.0), (1, "▶", 0.27)] {
                ub(b, lab, x, y, 0.05, 0.042, color::BUTTON, 0.7, on(move |s, p| {
                    let ids: Vec<String> = p.world.registry.palette().into_iter().filter(|(k, _)| *k == "material").map(|(_, id)| id).collect();
                    if ids.is_empty() {
                        return;
                    }
                    let k = ids.iter().position(|m| *m == s.material).unwrap_or(0) as i64;
                    s.material = ids[(k + d).rem_euclid(ids.len() as i64) as usize].clone();
                    s.changed();
                }));
            }
            let mapping = self.info.as_ref().is_some_and(|i| !i.mapping.is_empty());
            let mn = reg.material_val(&self.material).s("name", &self.material).to_string() + if mapping { "（対応表に無い面）" } else { "" };
            ut(b, &mn, 0.035, y, 0.7, (-0.5, 0.0), color::WHITE);
        }
        ut(b, &self.status, -0.75, -0.395, 0.7, (-0.5, 0.5), color::YELLOW);
        ub(b, "OK（目の前に置く）", 0.42, -0.4, 0.26, 0.042, if self.can_place { rgb(0.2, 0.5, 0.3) } else { rgb(0.25, 0.3, 0.27) }, 0.7,
           Act::on(|s: &mut ImportPanel, cx: &mut Cx<'_, PlayCtx>| s.ok(cx)));
        ub(b, "閉じる", 0.66, -0.4, 0.16, 0.042, rgb(0.3, 0.3, 0.33), 0.7, Act::on(|_: &mut ImportPanel, cx: &mut Cx<'_, PlayCtx>| cx.close()));
        ub(b, "imports を開く", -0.62, -0.335, 0.2, 0.042, rgb(0.25, 0.28, 0.35), 0.7, on(|s, p| {
            let d = p.world.dir.join("imports");
            let _ = std::fs::create_dir_all(&d);
            s.status = match super::script::open_external(&d) {
                Ok(()) => "imports フォルダを開きました。ファイルを置いたら「一覧を更新」を押してください".into(),
                Err(e) => format!("フォルダを開けません: {e}"),
            };
        }));
        ub(b, "一覧を更新", -0.4, -0.335, 0.17, 0.042, rgb(0.25, 0.28, 0.35), 0.7, on(|s, p| {
            s.rescan(p);
        }));
        let _ = rgba;
    }

    fn on_wheel(&mut self, cx: &mut Cx<'_, PlayCtx>, d: f64, _x: f64, _y: f64) -> bool {
        // 閉じるのはボタンだけ（A-43）
        self.set_page(self.page as i64 + if d > 0.0 { -1 } else { 1 });
        cx.rebuild();
        true
    }
}
