//! コンピューターのプログラムの画面（P。前の script_panel.rs）。
//!
//! スクリプトの名前・状態・電力・エラー・出力（print）を出し、ファイルの切り替え・新規・実行・停止・
//! ブロックで編集・Python モード・名前の変更ができる。スクリプトはゲームの外のエディタでも、
//! 「ゲームの中で編集」（[`super::editor::TextEditor`]）でも書ける。閉じるのはボタンだけ。

use pyo3::types::PyAnyMethods;
use std::path::{Path, PathBuf};

use crate::client::addon::PlayCtx;
use crate::client::ui::{color, Act, Builder, Cx, Screen, TextId};
use crate::core::content::SCRIPT_README;
use crate::core::world::World;
use crate::script::runner::{self, ScriptRunner};
use crate::util::{Val, ValExt};

use super::editor::TextEditor;
use super::w::{rgb, rgba, ub, ub_on, ut};

/// 新しいスクリプトの中身
pub const NEW_TEMPLATE: &str = r#""""新しいスクリプト

tick(api) が一定間隔で呼ばれます。使える機能は scripts/README.txt を参照。
保存するとゲームが自動で読み込み直します（実行中でも）。
"""


def tick(api):
    # 例: 操縦席で W を押している間だけ、バルブを開けて推進機を燃やす
    # （推進機とタンクのあいだにバルブが必要。バルブを閉じると火が消え、開けたら点火し直す）
    on = "w" in api.input
    for v in api.devices("valve"):
        v.open = 1.0 if on else 0.0
    if on:
        for t in api.devices("thruster"):
            t.ignite()
"#;

/// n 文字ごとに折り返す（続きの行は 2 文字下げる）
fn wrap(s: &str, n: usize) -> String {
    let ch: Vec<char> = s.chars().collect();
    if ch.len() <= n {
        return s.to_string();
    }
    ch.chunks(n).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("\n  ")
}

/// OS の既定のアプリでファイル・フォルダを開く
pub fn open_external(p: &Path) -> Result<(), String> {
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg(p).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(p).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(p).spawn()
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// テキストエディタでファイルを開く（command：設定 game.editor。空なら VS Code → メモ帳）
pub fn open_in_editor(p: &Path, command: &str) -> Result<(), String> {
    use std::process::Command;
    let command = command.trim();
    if !command.is_empty() {
        let mut parts: Vec<String> = command.split_whitespace().map(|a| a.trim_matches('"').to_string()).collect();
        let exe = parts.remove(0);
        return Command::new(exe).args(parts).arg(p).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    if cfg!(windows) {
        let mut cands: Vec<PathBuf> = vec![];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            cands.push(Path::new(&local).join("Programs").join("Microsoft VS Code").join("Code.exe"));
        }
        let mut err = String::new();
        for c in cands.iter().filter(|c| c.exists()) {
            match Command::new(c).arg(p).spawn() {
                Ok(_) => return Ok(()),
                Err(e) => err = e.to_string(),
            }
        }
        if Command::new("cmd").args(["/C", "code"]).arg(p).spawn().is_ok_and(|mut ch| ch.wait().is_ok_and(|s| s.success())) {
            return Ok(());
        }
        return Command::new("notepad.exe").arg(p).spawn().map(|_| ()).map_err(|e| if err.is_empty() { e.to_string() } else { err });
    }
    if cfg!(target_os = "macos") {
        return Command::new("open").args(["-t"]).arg(p).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    Command::new("xdg-open").arg(p).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// スクリプトの文を調べる（構文・使えない名前）。エラーなら (知らせ, 行)
pub fn check_source(src: &str, name: &str) -> Result<(), (String, i64)> {
    pyo3::Python::with_gil(|py| {
        let r = py.import_bound("builtins").and_then(|b| b.getattr("compile")?.call1((src, name, "exec")).map(|_| ()))
            .and_then(|_| runner::check_script(py, src, name));
        match r {
            Ok(()) => Ok(()),
            Err(e) => {
                let v = e.value_bound(py);
                let msg = v.getattr("msg").and_then(|m| m.extract::<String>()).unwrap_or_else(|_| v.to_string());
                let ln = v.getattr("lineno").and_then(|l| l.extract::<i64>()).unwrap_or(0);
                Err((msg, ln))
            }
        }
    })
}

/// コンピューターの画面
pub struct ScriptPanel {
    cid: String,
    cell: [i64; 3],
    title: Option<TextId>,
    info: Option<TextId>,
    log: Option<TextId>,
    status: String,
    status_id: Option<TextId>,
    status_t: f64,
    blocks: bool,
}

impl ScriptPanel {
    pub fn new(play: &mut PlayCtx, cid: &str, idx: usize) -> Option<Self> {
        let c = play.world.constructs.get(cid)?;
        c.devs.get(idx)?.as_ref()?;
        Some(ScriptPanel { cid: cid.to_string(), cell: c.cells[idx], title: None, info: None, log: None, status: String::new(), status_id: None,
                           status_t: 0.0, blocks: false })
    }

    /// 開いたときに出す知らせ
    pub fn with_status(mut self, msg: &str) -> Self {
        self.status = msg.to_string();
        self
    }

    fn index(&self, w: &World) -> Option<usize> {
        let c = w.constructs.get(&self.cid)?;
        let i = *c.index.get(&self.cell)?;
        c.devs.get(i)?.as_ref().map(|_| i)
    }

    fn state<'a>(&self, w: &'a mut World) -> Option<&'a mut crate::util::Dict> {
        let i = self.index(w)?;
        Some(&mut w.constructs.get_mut(&self.cid)?.devs[i].as_mut()?.state)
    }

    fn scripts_dir(w: &World) -> PathBuf {
        let d = w.dir.join("scripts");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn readme(w: &World) -> PathBuf {
        let p = Self::scripts_dir(w).join("README.txt");
        if std::fs::read_to_string(&p).map_or(true, |t| t != SCRIPT_README) {
            let _ = std::fs::write(&p, SCRIPT_README);
        }
        p
    }

    fn set_status(&mut self, cx: &mut Cx<'_, PlayCtx>, msg: &str) {
        self.status = msg.to_string();
        self.status_t = 0.0;
        if let Some(id) = self.status_id {
            cx.set_text(id, msg);
        }
    }

    fn open(&mut self, cx: &mut Cx<'_, PlayCtx>, p: &Path, edit: bool) {
        let r = if edit {
            let cmd = cx.app.cfg.get("game").map(|g| g.s("editor", "").to_string()).unwrap_or_default();
            open_in_editor(p, &cmd)
        } else {
            open_external(p)
        };
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match r {
            Ok(()) => self.set_status(cx, &format!("{name} を開きました")),
            Err(e) => {
                log::warn!(target: "script_panel", "開けませんでした: {} ({e})", p.display());
                self.set_status(cx, &format!("開けませんでした: {}", p.display()));
            }
        }
    }

    fn set_script(&mut self, w: &mut World, name: &str) {
        if let Some(st) = self.state(w) {
            st.insert("script".into(), Val::String(name.to_string()));
            ScriptRunner::reset_state(st);
        }
        w.runner.invalidate(name);
    }

    fn cycle_file(&mut self, cx: &mut Cx<'_, PlayCtx>, step: i64) {
        let dir = Self::scripts_dir(&cx.app.world);
        let mut files: Vec<String> = std::fs::read_dir(&dir).map(|rd| {
            rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".py")).collect()
        }).unwrap_or_default();
        files.sort();
        if files.is_empty() {
            self.set_status(cx, "scripts フォルダに .py がありません（新規ファイルで作れます）");
            return;
        }
        let cur = self.state(&mut cx.app.world).map(|st| st.s("script", "").to_string()).unwrap_or_default();
        let i = files.iter().position(|f| *f == cur).map(|x| x as i64).unwrap_or(-1);
        let name = files[(i + step).rem_euclid(files.len() as i64) as usize].clone();
        self.set_script(&mut cx.app.world, &name);
        self.set_status(cx, &format!("{name} をこのコンピューターに設定しました"));
    }

    fn new_file(&mut self, cx: &mut Cx<'_, PlayCtx>) -> Option<String> {
        let d = Self::scripts_dir(&cx.app.world);
        let mut k = 1;
        while d.join(format!("script{k}.py")).exists() {
            k += 1;
        }
        let name = format!("script{k}.py");
        if let Err(e) = std::fs::write(d.join(&name), NEW_TEMPLATE) {
            self.set_status(cx, &format!("ファイルを作れません: {e}"));
            return None;
        }
        self.set_script(&mut cx.app.world, &name);
        self.set_status(cx, &format!("{name} を作って設定しました（エディタで開いて編集）"));
        Some(name)
    }

    /// 今のスクリプトのパス（無ければ作る）
    fn current_path(&mut self, cx: &mut Cx<'_, PlayCtx>) -> Option<(String, PathBuf)> {
        let mut name = self.state(&mut cx.app.world).map(|st| st.s("script", "").to_string()).unwrap_or_default();
        if name.is_empty() {
            name = self.new_file(cx)?;
        }
        let p = match runner::script_path(&cx.app.world.dir, &name) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(cx, &e);
                return None;
            }
        };
        if !p.exists() {
            let _ = std::fs::write(&p, NEW_TEMPLATE);
        }
        Some((name, p))
    }

    fn open_in_editor(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        if let Some((_, p)) = self.current_path(cx) {
            self.open(cx, &p, true);
        }
    }

    fn edit_in_game(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let Some((name, p)) = self.current_path(cx) else { return };
        let err_line = self.state(&mut cx.app.world).and_then(|st| st.get("error_line").and_then(|v| v.as_i64())).map(|v| v.max(1) as usize);
        let (cid, cell) = (self.cid.clone(), self.cell);
        let path = p.clone();
        let nm = name.clone();
        let save: super::editor::SaveFn = Box::new(move |play: &mut PlayCtx, text: &str| {
            if let Err(e) = std::fs::write(&path, text) {
                return format!("保存できません: {e}");
            }
            play.world.runner.invalidate(&nm);
            let st = play.world.constructs.get_mut(&cid).and_then(|c| {
                let i = *c.index.get(&cell)?;
                c.devs.get_mut(i)?.as_mut().map(|d| &mut d.state)
            });
            match check_source(text, &nm) {
                Ok(()) => {
                    if let Some(st) = st {
                        ScriptRunner::reset_state(st);
                    }
                    format!("{nm} を保存しました")
                }
                Err((msg, ln)) => {
                    if let Some(st) = st {
                        st.insert("error".into(), Val::String(format!("SyntaxError: {msg}（{ln} 行目）")));
                        st.insert("error_line".into(), serde_json::json!(ln));
                    }
                    format!("保存しました。構文エラー {ln} 行目: {msg}")
                }
            }
        });
        cx.open(Box::new(TextEditor::open_file(&format!("scripts/{name}"), &p, err_line, save)));
    }

    fn run(&mut self, cx: &mut Cx<'_, PlayCtx>) {
        let w = &mut cx.app.world;
        let Some(name) = self.state(w).map(|st| st.s("script", "").to_string()) else { return };
        let src = runner::script_path(&w.dir, &name).and_then(|p| std::fs::read_to_string(&p).map_err(|e| e.to_string()));
        let src = match src {
            Ok(s) => s,
            Err(e) => {
                self.set_status(cx, &format!("スクリプトを読めません: {e}"));
                return;
            }
        };
        if let Err((msg, ln)) = check_source(&src, &name) {
            if let Some(st) = self.state(&mut cx.app.world) {
                st.insert("error".into(), Val::String(format!("SyntaxError: {msg}（{ln} 行目）")));
                st.insert("error_line".into(), serde_json::json!(ln));
            }
            self.set_status(cx, &format!("構文エラー {ln} 行目: {msg}"));
            return;
        }
        if let Some(st) = self.state(&mut cx.app.world) {
            ScriptRunner::reset_state(st);
            st.insert("running".into(), Val::Bool(true));
        }
        self.set_status(cx, &format!("{name} を実行しました"));
    }

    fn info_text(&mut self, w: &mut World) -> (String, String, String, bool) {
        let Some(i) = self.index(w) else { return ("コンピューターが失われました".into(), String::new(), String::new(), false) };
        let c = &w.constructs[&self.cid];
        let d = c.devs[i].as_ref().expect("機器");
        let st = &d.state;
        let running = if st.b("running", false) { "実行中" } else { "停止中" };
        let blocks = st.get("blocks").map_or(false, crate::util::val::truthy);
        let mode = if blocks { "ブロック" } else { "Python" };
        let title = format!("{}  —  {}", d.name, c.name);
        let cs = &c.status;
        let sname = st.s("script", "").to_string();
        let mut info = vec![
            format!("スクリプト: {}（{}）", if sname.is_empty() { "未設定" } else { sname.as_str() }, mode),
            format!("状態: {running}"),
            format!("電力: {:.2} / {:.1} MJ  (供給 {:.0}%)", cs.stored / 1e6, cs.capacity / 1e6, cs.ratio * 100.0),
            format!("場所: scripts/{sname}"),
        ];
        if let Some(e) = st.get("error").filter(|e| crate::util::val::truthy(e)) {
            info.push("エラー:".into());
            info.push(format!("  {}", wrap(&crate::script::pyfmt::py_str(e), 56)));
        }
        let logs = st.list("_log");
        let n = logs.len();
        let lines: Vec<String> = logs.iter().skip(n.saturating_sub(12)).map(|t| wrap(&crate::script::pyfmt::py_str(t), 64)).collect();
        (title, info.join("\n"), lines.join("\n"), blocks)
    }
}

fn on(f: impl Fn(&mut ScriptPanel, &mut Cx<'_, PlayCtx>) + 'static) -> Act {
    Act::on(f)
}

impl Screen<PlayCtx> for ScriptPanel {
    fn build(&mut self, b: &mut Builder<'_>, play: &mut PlayCtx) {
        let hw = b.half_width() + 0.1;
        b.rect([-hw, -0.6, hw, 0.6], rgba(0.02, 0.03, 0.05, 0.92));
        let (title, info, log, blocks) = self.info_text(&mut play.world);
        self.blocks = blocks;
        self.title = Some(ut(b, &title, -0.86, 0.475, 1.1, (-0.5, 0.5), color::WHITE));
        ut(b, "スクリプトはゲームの外のエディタで編集します。保存するとゲームが自動で読み込み直します", -0.86, -0.455, 0.65, (-0.5, 0.5), color::LIGHT_GRAY);
        self.info = Some(ut(b, &info, -0.84, 0.40, 0.75, (-0.5, 0.5), color::WHITE));
        ut(b, "出力（print）", -0.84, 0.05, 0.7, (-0.5, 0.5), color::WHITE);
        self.log = Some(ut(b, &log, -0.84, 0.01, 0.62, (-0.5, 0.5), color::LIGHT_GRAY));
        let x = 0.55;
        let blue = rgb(0.22, 0.32, 0.45);
        ub(b, "このコンピューターの名前を変更", x, 0.40, 0.42, 0.045, blue, 0.75, on(|s, cx| {
            if let Some(i) = s.index(&cx.app.world) {
                if let Some(p) = super::name_panel(cx.app, &s.cid.clone(), i) {
                    cx.open(p);
                }
            }
        }));
        ub(b, "ブロックで編集（ノードプログラミング）", x, 0.33, 0.42, 0.045, rgb(0.75, 0.5, 0.15), 0.75, on(|s, cx| {
            let Some(i) = s.index(&cx.app.world) else { return };
            let cid = s.cid.clone();
            cx.close();
            if let Some(p) = super::block_editor(cx.app, &cid, i) {
                cx.open(p);
            }
        }));
        ub_on(b, "Python モードにする", x, 0.26, 0.42, 0.045, rgb(0.45, 0.35, 0.6), 0.75, blocks, on(|s, cx| {
            if s.state(&mut cx.app.world).and_then(|st| st.remove("blocks")).is_some() {
                s.set_status(cx, "Python モードにしました（ブロックから作ったコードを、そのまま Python として使います）");
                cx.rebuild();
            }
        }));
        ub(b, "◀ 前のファイル", x - 0.11, 0.17, 0.2, 0.045, blue, 0.75, on(|s, cx| s.cycle_file(cx, -1)));
        ub(b, "次のファイル ▶", x + 0.11, 0.17, 0.2, 0.045, blue, 0.75, on(|s, cx| s.cycle_file(cx, 1)));
        ub(b, "エディタで開く", x - 0.11, 0.11, 0.2, 0.045, rgb(0.2, 0.45, 0.3), 0.75, on(|s, cx| s.open_in_editor(cx)));
        ub(b, "新規ファイル", x + 0.11, 0.11, 0.2, 0.045, blue, 0.75, on(|s, cx| {
            s.new_file(cx);
        }));
        ub(b, "実行", x - 0.11, 0.05, 0.2, 0.045, rgb(0.2, 0.5, 0.3), 0.75, on(|s, cx| s.run(cx)));
        ub(b, "停止", x + 0.11, 0.05, 0.2, 0.045, rgb(0.5, 0.25, 0.2), 0.75, on(|s, cx| {
            if let Some(st) = s.state(&mut cx.app.world) {
                st.insert("running".into(), Val::Bool(false));
                s.set_status(cx, "停止しました");
            }
        }));
        ub(b, "scripts フォルダを開く", x - 0.11, -0.01, 0.2, 0.045, blue, 0.75, on(|s, cx| {
            let d = Self::scripts_dir(&cx.app.world);
            s.open(cx, &d, false);
        }));
        ub(b, "API 一覧（README）", x + 0.11, -0.01, 0.2, 0.045, blue, 0.75, on(|s, cx| {
            let p = Self::readme(&cx.app.world);
            s.open(cx, &p, false);
        }));
        ub(b, "閉じる", x, -0.08, 0.42, 0.045, rgb(0.3, 0.3, 0.33), 0.75, on(|_, cx| cx.close()));
        ub(b, "ゲームの中で編集（Ctrl+C / Ctrl+V も使えます）", x, -0.16, 0.42, 0.045, rgb(0.2, 0.4, 0.5), 0.7, on(|s, cx| s.edit_in_game(cx)));
        self.status_id = Some(ut(b, &self.status, -0.84, -0.40, 0.75, (-0.5, 0.5), color::ORANGE));
    }

    fn update(&mut self, cx: &mut Cx<'_, PlayCtx>, dt: f64) {
        let (title, info, log, blocks) = self.info_text(&mut cx.app.world);
        if blocks != self.blocks {
            cx.rebuild();
            return;
        }
        for (id, s) in [(self.title, title), (self.info, info), (self.log, log)] {
            if let Some(id) = id {
                cx.set_text(id, &s);
            }
        }
        if !self.status.is_empty() {
            self.status_t += dt;
            if self.status_t > 8.0 {
                self.set_status(cx, "");
            }
        }
    }

    fn on_key(&mut self, _cx: &mut Cx<'_, PlayCtx>, _key: &str) -> bool {
        true // 閉じるのはボタンだけ（A-43）
    }
}
