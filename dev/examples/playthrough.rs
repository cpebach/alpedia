//! ストーリー vol.1 を自動で遊んで録画する（プレイ動画の元）。
//! `cargo run --release --example playthrough -- <章の番号 | 続きのフォルダ> <終わりの章> <出力のフォルダ> [voice.json]`
//!
//! 本物のキーとマウスの入力だけで進める（目標の場所と、狙う物の場所は、ワールドから読む）。時計は 1 コマ = 1/30 秒の仮の時計で、
//! PC が遅くても同じ速さの映像になる。出力：章ごとの `NN.mp4`（音なし）・`NN.bgm.f32`・`NN.sfx.f32`（48 kHz・2 チャンネル）・
//! `NN.jsonl`（セリフとムービーの始まり・目標の済んだ時刻・重さ）。章の始めに `ckNN/` へワールドを写すので、途中から続けられる。
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use alpedia::client::app::App;
use alpedia::client::play::scene::PlayScene;
use alpedia::client::sound;
use alpedia::core::construct::{Cell, DIRS};
use alpedia::core::hooks::Item;
use alpedia::core::newworld;
use alpedia::core::world::World;
use alpedia::mods::soredemo_cast::CastAddon;
use alpedia::mods::story::addon::{self, cell_world, StoryAddon};
use alpedia::mods::story::client::StoryClient;
use alpedia::mods::story::script::script;
use alpedia::mods::story::{sites, space};
use alpedia::client::panels::blocks::BlockEditor;
use alpedia::util::v3::{self, V3};
use alpedia::util::{clock, paths, Val, ValExt};
use alpedia::view::Event;
use serde_json::json;

const FPS: usize = 30;
/// 画面の大きさ。環境変数 PLAY_DRAFT=1 なら下見（小さい画面・1 秒に 2 枚・音なし）
fn size() -> (u32, u32) {
    if draft() { (640, 360) } else { (1280, 720) }
}
fn draft() -> bool {
    static D: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *D.get_or_init(|| std::env::var("PLAY_DRAFT").is_ok())
}

fn copy_dir(a: &Path, b: &Path) {
    std::fs::create_dir_all(b).expect("フォルダを作れる");
    for e in std::fs::read_dir(a).expect("フォルダを読める").flatten() {
        let q = b.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &q);
        } else {
            std::fs::copy(e.path(), q).expect("写せる");
        }
    }
}

/// 章 1 つ分の書き出し
struct Rec {
    ff: Child,
    bgm: File,
    sfx: File,
    log: File,
    n: usize,
}

impl Rec {
    fn new(dir: &Path, k: usize) -> Rec {
        let f = |e: &str| dir.join(format!("{k:02}.{e}"));
        let ff = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{}x{}", size().0, size().1), "-r", if draft() { "2" } else { "30" }, "-i", "-"])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "19", "-pix_fmt", "yuv420p", "-g", "60"])
            .arg(f("mp4")).stdin(Stdio::piped()).spawn().expect("ffmpeg");
        let c = |e: &str| File::create(f(e)).expect("書ける");
        Rec { ff, bgm: c("bgm.f32"), sfx: c("sfx.f32"), log: c("jsonl"), n: 0 }
    }
    fn note(&mut self, v: Val) {
        let mut v = v;
        v["t"] = json!(self.n as f64 / FPS as f64);
        let _ = writeln!(self.log, "{v}");
    }
    fn close(mut self) {
        drop(self.ff.stdin.take());
        let _ = self.ff.wait();
    }
}

struct Bot {
    app: App,
    out: PathBuf,
    name: String,
    rec: Option<Rec>,
    ch: usize,
    /// いま動かしている章の番号（章が先へ進んだら、前の章の目標は待たない）
    on: usize,
    end: usize,
    frames: usize,
    line: i64,
    movie: Option<String>,
    credits: bool,
    goals: HashSet<String>,
    down: HashSet<String>,
    cur: (f64, f64),
    voice: HashMap<(String, String), f64>,
    /// 章の中で、手間取った所（自動でも詰まる所は、人も詰まる）
    slow: (f64, f64, usize),
    sway: f64,
    t0: std::time::Instant,
}

/// 終わり（終わりの章に着いた・エンドロールのあとメニューに戻った）
struct Done;
type R<T = ()> = Result<T, Done>;

fn story(w: &World) -> std::cell::Ref<'_, StoryAddon> {
    w.addon_ref::<StoryAddon>("story").expect("物語の MOD")
}

impl Bot {
    fn sc(&mut self) -> &mut PlayScene {
        self.app.scene::<PlayScene>().expect("遊ぶ画面")
    }
    fn w(&mut self) -> &mut World {
        &mut self.sc().ctx().world
    }
    fn cid(&mut self) -> String {
        let k = story(self.w()).st["ch"].as_u64().unwrap_or(0) as usize;
        script().chapter_ids.get(k).cloned().unwrap_or_else(|| "end".into())
    }
    fn goal(&mut self, g: &str) -> bool {
        story(self.w()).goal(g)
    }
    fn feed(&mut self, kind: &str, a: f64, b: f64, n: i64) {
        self.app.ctx.gfx.view.feed(vec![Event { kind: kind.into(), a, b, n }]);
    }
    fn say(&mut self, s: &str) {
        println!("[{:7.1}] {s}", self.frames as f64 / FPS as f64);
        if let Some(r) = self.rec.as_mut() {
            r.note(json!({"note": s}));
        }
    }

    // ------------------------------------------------------------ 1 コマ
    fn frame(&mut self) -> R {
        clock::advance(1.0 / FPS as f64);
        let t0 = std::time::Instant::now();
        let ok = self.app.frame();
        let cost = t0.elapsed().as_secs_f64();
        self.slow = (self.slow.0 + cost, self.slow.1.max(cost), self.slow.2 + 1);
        self.frames += 1;
        self.watch();
        self.write();
        if self.frames % 300 == 60 {
            let p = self.app.scene::<PlayScene>().map(|s| s.perf_text().to_string()).unwrap_or_default();
            println!("　　{} コマ {:.0} 秒目・今のコマ {:.0} ms（書き出し {:.0} ms）{p}", self.frames, self.t0.elapsed().as_secs_f64(), cost * 1e3,
                     (t0.elapsed().as_secs_f64() - cost) * 1e3);
        }
        static LIMIT: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        if self.t0.elapsed().as_secs_f64() > *LIMIT.get_or_init(|| std::env::var("PLAY_LIMIT").ok().and_then(|x| x.parse().ok()).unwrap_or(1e9)) {
            println!("時間切れ（PLAY_LIMIT）");
            return Err(Done);
        }
        if !ok || self.app.scene::<PlayScene>().is_none() {
            return Err(Done);
        }
        // 章が変わった：ここで区切る
        let k = story(self.w()).st["ch"].as_u64().unwrap_or(0) as usize;
        if k != self.ch && self.ui_empty() && self.movie.is_none() {
            self.ch = k;
            self.perf();
            if k >= self.end && self.end < script().chapter_ids.len() {
                return Err(Done);
            }
            self.checkpoint();
        }
        Ok(())
    }

    fn perf(&mut self) {
        let (a, m, n) = std::mem::take(&mut self.slow);
        let p = self.app.scene::<PlayScene>().map(|s| s.perf_text().to_string()).unwrap_or_default();
        let s = format!("重さ：平均 {:.1} ms・最大 {:.1} ms（{n} コマ）{p}", a / n.max(1) as f64 * 1e3, m * 1e3);
        self.say(&s);
    }

    fn checkpoint(&mut self) {
        let k = self.ch;
        if let Some(r) = self.rec.take() {
            r.close();
        }
        self.w().save();
        let (from, to) = (paths::world_dir(&self.name), self.out.join(format!("ck{k:02}")));
        if to.exists() {
            let _ = std::fs::remove_dir_all(&to); // 自分が前に作った写し
        }
        copy_dir(&from, &to);
        self.rec = Some(Rec::new(&self.out, k));
        let id = self.cid();
        self.say(&format!("章 {k} {id}"));
    }

    fn watch(&mut self) {
        let Some(s) = self.app.scene::<PlayScene>() else { return };
        let Some(c) = s.addon::<StoryClient>() else { return };
        let (line, movie) = c.now_playing();
        let line = line.cloned();
        let credits = c.overlays().0;
        let goals: Vec<String> = story(&s.ctx().world).st["goals"].as_object().map_or(vec![], |g| g.iter().filter(|x| x.1.as_bool() == Some(true)).map(|x| x.0.clone()).collect());
        if let Some((n, who, text)) = line.filter(|l| l.0 != self.line) {
            self.line = n;
            if let Some(r) = self.rec.as_mut() {
                r.note(json!({"line": n, "who": who, "text": text}));
            }
        }
        if movie != self.movie {
            if let (Some(r), Some(m)) = (self.rec.as_mut(), &movie) {
                r.note(json!({"movie": m}));
            }
            self.movie = movie;
        }
        if credits != self.credits {
            self.credits = credits;
            if let Some(r) = self.rec.as_mut() {
                r.note(json!({"credits": credits}));
            }
        }
        for g in goals {
            if self.goals.insert(format!("{}/{g}", self.ch)) {
                self.say(&format!("　済み：{g}"));
            }
        }
    }

    fn write(&mut self) {
        if draft() && self.frames % 15 != 0 {
            if let Some(r) = self.rec.as_mut() {
                r.n += 1;
            }
            return;
        }
        let Ok(mut px) = self.app.ctx.gfx.view.read_target() else { return };
        let panel = self.app.scene::<PlayScene>().map_or(false, |s| !s.ui().is_empty()) && self.movie.is_none() && !self.credits;
        if panel {
            self.draw_cursor(&mut px);
        }
        let (bgm, sfx) = if draft() { (vec![], vec![]) } else { sound::with(|s| s.mix(48000 / FPS)) };
        if let Some(r) = self.rec.as_mut() {
            let by = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
            r.ff.stdin.as_mut().expect("口").write_all(&px).expect("ffmpeg へ書ける");
            let _ = r.bgm.write_all(&by(&bgm));
            let _ = r.sfx.write_all(&by(&sfx));
            r.n += 1;
        }
    }

    /// パネルを開いている間のマウスの矢印
    #[allow(non_snake_case)]
    fn draw_cursor(&self, px: &mut [u8]) {
        let (x0, y0) = self.px(self.cur);
        let (W, H) = size();
        for j in 0..24i64 {
            for i in 0..17i64 {
                let (fi, fj) = (i as f64, j as f64);
                let body = (fi <= fj * 0.72 && fj <= 17.0 + fi * -0.15 && !(fj > 13.0 && fi < fj - 13.0 - 0.0 && fi < 3.0 && fj > 16.0))
                    || (fj > 12.0 && (fi - (fj - 12.0) * 0.45 - 5.0).abs() < 2.0 && fj < 23.0);
                if !body {
                    continue;
                }
                let edge = fi < 1.0 || fi > fj * 0.72 - 1.4 && fj < 13.0 || fj > 15.5 && fi < 4.0 || fj > 21.5;
                let (x, y) = (x0 as i64 + i, y0 as i64 + j);
                if x >= 0 && y >= 0 && x < W as i64 && y < H as i64 {
                    let k = ((y * W as i64 + x) * 3) as usize;
                    px[k..k + 3].fill(if edge { 10 } else { 250 });
                }
            }
        }
    }
    fn px(&self, p: (f64, f64)) -> (f64, f64) {
        {
            let (w, h) = (size().0 as f64, size().1 as f64);
            (p.0 * h + w / 2.0, h / 2.0 - p.1 * h)
        }
    }

    // ------------------------------------------------------------ キー・待つ
    fn wait(&mut self, sec: f64) -> R {
        for _ in 0..(sec * FPS as f64).ceil() as usize {
            self.frame()?;
        }
        Ok(())
    }
    fn hold(&mut self, k: &str, on: bool) {
        if on != self.down.contains(k) {
            if on { self.down.insert(k.into()) } else { self.down.remove(k) };
            self.feed(&format!("key:{k}"), on as i64 as f64, 0.0, 0);
        }
    }
    fn release(&mut self) {
        for k in self.down.clone() {
            self.hold(&k, false);
        }
    }
    fn tap(&mut self, k: &str) -> R {
        self.hold(k, true);
        self.wait(0.1)?;
        self.hold(k, false);
        self.wait(0.2)
    }
    fn click(&mut self, n: i64) -> R {
        self.feed("button", 1.0, 0.0, n);
        self.wait(0.07)?;
        self.feed("button", 0.0, 0.0, n);
        self.wait(0.23)
    }
    fn ui_empty(&mut self) -> bool {
        self.app.scene::<PlayScene>().map_or(true, |s| s.ui().is_empty())
    }
    /// ムービーが終わるまで
    fn movies(&mut self) -> R {
        self.wait(0.1)?;
        for _ in 0..FPS * 200 {
            let q = story(self.w()).st["movies"].as_array().map_or(false, |a| !a.is_empty());
            if self.movie.is_none() && !q {
                break;
            }
            self.release();
            self.frame()?;
        }
        Ok(())
    }
    /// 待っているセリフの残りの秒数
    fn talk_left(&mut self) -> f64 {
        let v = self.voice.clone();
        let w = self.w();
        let (t, a) = (w.time, story(w));
        let left = a.st["log"].as_array().and_then(|l| l.last()).map_or(0.0, |x| {
            let (who, text) = (x[1].as_str().unwrap_or("").to_string(), x[2].as_str().unwrap_or("").to_string());
            let n = text.chars().count() as f64;
            x[3].as_f64().unwrap_or(0.0) + v.get(&(who, text)).copied().unwrap_or(1.6 + n * 0.075) - t
        });
        left
    }
    /// ムービーとセリフが、残り left 秒になるまで聞く
    /// 目の前が壁や地面なら、いちばん近い開けた方へ向き直る（話を聞く間の画のため）
    fn open_view(&mut self) -> R {
        let (f, pitch) = self.sc().facing();
        let pl = self.w().player();
        if pl.seated.is_some() {
            return Ok(());
        }
        let (up, e) = (pl.up, pl.eye());
        let f = f.unwrap_or(pl.look_fwd);
        let side = v3::cross(up, f);
        let see = v3::add(v3::scl(f, pitch.cos()), v3::scl(up, pitch.sin()));
        if self.w().raycast(e, see, 4.0).is_none() {
            return Ok(());
        }
        for k in 0..13 {
            for s in [1.0, -1.0] {
                let ray = |a: f64| v3::add(v3::scl(f, a.cos()), v3::scl(side, a.sin()));
                let a = s * k as f64 * std::f64::consts::PI / 12.0;
                if [-0.35, 0.0, 0.35].iter().all(|b| self.w().raycast(e, ray(a + b), 14.0).is_none()) {
                    let rel = v3::sub(v3::madd(e, ray(a), 30.0), self.base());
                    for _ in 0..FPS * 2 {
                        let p = v3::add(rel, self.base());
                        if self.steer(p, 2.0) {
                            break;
                        }
                        self.frame()?;
                    }
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    fn listen(&mut self, left: f64) -> R {
        self.movies()?;
        if self.talk_left() > left + 2.0 {
            self.open_view()?;
        }
        for _ in 0..FPS * 150 {
            if self.talk_left() <= left {
                break;
            }
            self.sway += 1.0 / FPS as f64;
            let s = (self.sway * 0.7).sin() * 0.6;
            self.feed("mouse", s, (self.sway * 0.43).cos() * 0.25, 0);
            self.frame()?;
            if self.movie.is_some() {
                self.movies()?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ 見る・歩く
    fn eye(&mut self) -> V3 {
        self.w().player().eye()
    }
    /// 目標の向きとの差 (右へ回す角度, 上へ向ける角度)
    fn off(&mut self, p: V3) -> (f64, f64) {
        let (f, pitch) = self.sc().facing();
        let pl = self.w().player();
        let (up, e) = (pl.up, pl.eye());
        let f = f.unwrap_or(pl.look_fwd);
        let t = v3::sub(p, e);
        let h = v3::dot(t, up);
        let flat = v3::madd(t, up, -h);
        let yaw = v3::dot(flat, v3::cross(up, f)).atan2(v3::dot(flat, f));
        (yaw, h.atan2(v3::norm(flat)) - pitch)
    }
    fn turn(&mut self, yaw: f64, pitch: f64) {
        let sens = self.sc().ctx().cfg.get("controls").map_or(60.0, |c| c.f("mouse_sensitivity", 60.0)) / 60.0 * 0.0025;
        self.feed("mouse", yaw / sens, -pitch / sens, 0);
    }
    /// p の方へ少しずつ向く。向き終わったら true
    fn steer(&mut self, p: V3, rate: f64) -> bool {
        let (y, q) = self.off(p);
        let lim = rate / FPS as f64;
        let e = (y * y + q * q).sqrt();
        let k = if e < 1e-9 { 0.0 } else { (e * 0.22).max(0.004).min(lim).min(e) / e };
        self.turn(y * k, q * k);
        e < 0.012
    }
    /// いまいる天体の中心。月は公転で毎秒 260 m ほど動くので、歩く先・見る所は中心からの差で追う
    fn base(&mut self) -> V3 {
        let w = self.w();
        let p = w.player().pos;
        w.nearest_planet(p).map_or([0.0; 3], |i| w.planets[i].center)
    }
    fn look(&mut self, p: V3) -> R {
        let p = v3::sub(p, self.base());
        for _ in 0..FPS * 4 {
            let q = v3::add(p, self.base());
            let done = self.steer(q, 2.6);
            self.frame()?;
            if done {
                break;
            }
        }
        Ok(())
    }
    fn at(&mut self, x: f64, z: f64, h: f64) -> V3 {
        story(self.w()).map.as_ref().expect("地図").ground(x, z, h).0
    }
    fn xz(&mut self) -> (f64, f64) {
        let w = self.w();
        let p = w.player().pos;
        story(w).map_xz(w, p)
    }
    fn flat_dist(&mut self, p: V3) -> f64 {
        let pl = self.w().player();
        let d = v3::sub(p, pl.pos);
        v3::norm(v3::madd(d, pl.up, -v3::dot(d, pl.up)))
    }
    /// p の近く（水平に r）まで歩く
    /// a から b へ、体の幅でまっすぐ歩けるか（腰と目の高さで、左右に 0.35 m ずらして見る。a・b は目の高さ）
    fn open_way(&mut self, a: V3, b: V3) -> bool {
        let up = self.w().player().up;
        let v = v3::sub(b, a);
        let l = v3::norm(v);
        if l < 0.3 {
            return true;
        }
        let d = v3::unit(v);
        let side = v3::unit(v3::cross(up, d));
        [(-0.35, 0.0), (0.35, 0.0), (-0.35, -1.0), (0.35, -1.0)].iter().all(|(s, h)| {
            let o = v3::madd(v3::madd(a, side, *s), up, *h);
            self.w().raycast(o, d, l).is_none()
        })
    }
    /// 目の高さの点 a から b へ、足もと・腰・頭のどこもぶつからずに行けるか
    fn step_way(&mut self, a: V3, b: V3) -> bool {
        let pl = self.w().player();
        let (up, tall) = (pl.up, pl.height() - 0.15);
        let v = v3::sub(b, a);
        let l = v3::norm(v);
        if l < 1e-6 {
            return true;
        }
        let d = v3::unit(v);
        let side = v3::unit(v3::cross(up, d));
        [0.0, -0.36, 0.36].iter().all(|s| [0.0, 0.5, 1.0].iter().all(|k| {
            let o = v3::madd(v3::madd(a, side, *s), up, -k * (tall - 0.45));
            self.w().raycast(o, d, l + 0.2).is_none()
        }))
    }
    /// 目の高さの点 q の真下の地面に立ったときの、目の高さの点（段差が大きければ None）
    fn stand_at(&mut self, q: V3) -> Option<V3> {
        let pl = self.w().player();
        let (up, tall) = (pl.up, pl.height() - 0.15);
        let h = self.w().raycast(q, v3::scl(up, -1.0), tall + 1.6)?;
        (h.t > tall - 0.65).then(|| v3::madd(q, up, tall - h.t))
    }
    /// 0.6 m の升目で道を探す（A*）。g まで行けなければ、いちばん近くまで
    fn route(&mut self, e: V3, g: V3, r: f64) -> Vec<V3> {
        use std::collections::{BinaryHeap, HashMap};
        const H: f64 = 0.6;
        let up = self.w().player().up;
        let x = v3::unit(v3::cross(up, [0.31, 0.2, 0.93]));
        let y = v3::cross(up, x);
        let flat = |a: V3, b: V3| { let v = v3::sub(b, a); v3::norm(v3::madd(v, up, -v3::dot(v, up))) };
        let mut seen: HashMap<(i32, i32), (f64, V3, (i32, i32))> = HashMap::new();
        let mut done = std::collections::HashSet::new();
        let mut heap = BinaryHeap::new();
        seen.insert((0, 0), (0.0, e, (0, 0)));
        heap.push((std::cmp::Reverse((flat(e, g) * 1000.0) as i64), (0, 0)));
        let mut best = (flat(e, g), (0, 0));
        while let Some((_, k)) = heap.pop() {
            if !done.insert(k) {
                continue;
            }
            let (c, q, _) = seen[&k];
            let left = flat(q, g);
            if left < best.0 {
                best = (left, k);
            }
            if left < r || done.len() > 5000 {
                break;
            }
            for (i, j) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let n = (k.0 + i, k.1 + j);
                let cost = c + H * ((i * i + j * j) as f64).sqrt();
                if done.contains(&n) || seen.get(&n).map_or(false, |s| s.0 <= cost) {
                    continue;
                }
                let t = v3::madd(v3::madd(q, x, i as f64 * H), y, j as f64 * H);
                let Some(t) = self.stand_at(t) else { continue };
                if !self.step_way(q, t) {
                    continue;
                }
                seen.insert(n, (cost, t, k));
                heap.push((std::cmp::Reverse(((cost + flat(t, g) * 1.3) * 1000.0) as i64), n));
            }
        }
        let mut path = vec![];
        let mut k = best.1;
        while k != (0, 0) {
            path.push(seen[&k].1);
            k = seen[&k].2;
        }
        path.reverse();
        // まっすぐ見通せる所はつなぐ
        let (mut out, mut a, mut i) = (vec![], e, 0);
        while i < path.len() {
            let mut n = i;
            while n + 1 < path.len() && n - i < 40 && flat(a, path[n + 1]) < 15.0 && self.step_way(a, path[n + 1]) {
                n += 1;
            }
            a = path[n];
            out.push(a);
            i = n + 1;
        }
        out
    }
    /// p へ歩く。まっすぐ行けなければ、道を探して回り込む
    fn walk(&mut self, p: V3, r: f64) -> R<bool> {
        let rel = v3::sub(p, self.base());
        for _ in 0..3 {
            let p = v3::add(rel, self.base());
            let e = self.eye();
            let up = self.w().player().up;
            let g = v3::madd(p, up, v3::dot(v3::sub(e, p), up)); // 目の高さにそろえる
            let dist = v3::norm(v3::sub(g, e));
            if dist <= r || dist > 60.0 {
                break;
            }
            let v = v3::unit(v3::sub(g, e));
            if self.open_way(e, v3::madd(e, v, dist - r * 0.8)) {
                break;
            }
            let b0 = self.base();
            let way = self.route(e, g, r);
            let mut ok = !way.is_empty();
            for q in way {
                let q = v3::add(v3::sub(q, b0), self.base());
                ok = ok && self.walk_line(q, 0.45)?;
            }
            let p = v3::add(rel, self.base());
            if self.flat_dist(p) < r + 0.3 {
                return Ok(true);
            }
            if ok {
                break; // 行ける所までは来た
            }
        }
        let p = v3::add(rel, self.base());
        self.walk_line(p, r)
    }
    fn walk_line(&mut self, p: V3, r: f64) -> R<bool> {
        let (mut last, mut stuck, mut side) = (self.flat_dist(p), 0usize, false);
        let limit = (last / 2.0 + 14.0).min(60.0) * FPS as f64;
        let rel = v3::sub(p, self.base());
        for i in 0..limit as usize {
            let p = v3::add(rel, self.base());
            let d = self.flat_dist(p);
            if d < r {
                break;
            }
            let up = self.w().player().up;
            let e = self.eye();
            let aim = v3::madd(p, up, v3::dot(v3::sub(e, p), up) - 0.10 * d.min(8.0)); // 目の高さで、少し下を見る
            self.steer(aim, 3.2);
            let (y, _) = self.off(aim);
            self.hold("w", y.abs() < 0.7);
            if i % 15 == 14 {
                if last - d < 0.35 && y.abs() < 0.7 && self.w().player().on_ground {
                    stuck += 1;
                    self.hold("space", true);
                    if stuck % 7 == 6 {
                        self.hop(aim)?; // 穴・段差：ジェットパックで越える
                    } else if stuck > 2 {
                        side = !side;
                        self.hold(if side { "a" } else { "d" }, true);
                    }
                } else {
                    self.hold("space", false);
                    self.hold("a", false);
                    self.hold("d", false);
                }
                last = d;
            }
            self.frame()?;
            if self.movie.is_some() {
                self.movies()?;
            }
        }
        self.release();
        self.wait(0.15)?;
        let p = v3::add(rel, self.base());
        let ok = self.flat_dist(p) < r + 0.5;
        if stuck > 0 || !ok {
            let q = self.xz();
            self.say(&format!("歩き：引っかかり {stuck} 回・着いた {ok}（{:.1}, {:.1}）", q.0, q.1));
        }
        Ok(ok)
    }
    fn hop(&mut self, p: V3) -> R {
        self.release();
        self.say("ジェットパックで越える");
        self.tap("f")?;
        self.hold("space", true);
        // 月など重力の弱い所では、ちょっとだけ噴かして、あとは切って流れる（噴かしすぎると飛んでいく）
        let at = self.w().player().pos;
        let weak = v3::norm(self.w().gravity(at)) < 5.0;
        self.wait(if weak { 0.2 } else { 0.7 })?;
        if weak {
            self.release();
            self.tap("f")?;
        }
        self.hold("w", true);
        let rel = v3::sub(p, self.base());
        for _ in 0..FPS {
            let p = v3::add(rel, self.base());
            self.steer(p, 3.0);
            self.frame()?;
        }
        self.release();
        if self.w().player().jetpack {
            self.tap("f")?;
        }
        self.wait(0.6)
    }
    fn walk_xz(&mut self, x: f64, z: f64, r: f64) -> R<bool> {
        let p = self.at(x, z, 0.0);
        self.walk(p, r)
    }

    // ------------------------------------------------------------ 狙う・使う
    /// eye から p を見たとき、want に当たるか
    fn sees(&mut self, eye: V3, p: V3, want: &(String, usize, Option<usize>)) -> bool {
        let d = v3::sub(p, eye);
        if v3::norm(d) > 6.5 {
            return false;
        }
        let h = self.w().raycast_aim(eye, v3::unit(d), 8.0);
        h.map_or(false, |h| h.kind == "voxel" && h.construct.as_deref() == Some(&want.0) && h.index == want.1 && want.2.map_or(true, |f| f == h.face))
    }
    /// ブロック (構築物, 番号, 面) の、狙う点の候補
    fn points(&mut self, t: &(String, usize, Option<usize>)) -> Vec<(V3, usize)> {
        let Some(c) = self.w().constructs.get(&t.0) else { return vec![] };
        let (m, fr, s) = (c.voxel_center(t.1), c.voxel_frames()[t.1], c.size);
        let mut out = vec![];
        for f in 0..6 {
            if t.2.map_or(false, |x| x != f) {
                continue;
            }
            let sg = if f % 2 == 0 { 0.5 } else { -0.5 };
            let (u, v) = (fr[(f / 2 + 1) % 3], fr[(f / 2 + 2) % 3]);
            let q = v3::madd(m, fr[f / 2], sg * s * 0.98);
            for (a, b) in [(0.0, 0.0), (0.3, 0.3), (-0.3, 0.3), (0.3, -0.3), (-0.3, -0.3)] {
                out.push((v3::madd(v3::madd(q, u, a * s), v, b * s), f));
            }
        }
        out
    }
    /// 候補のどれかが見える所まで動いて、狙う
    fn aim(&mut self, ts: &[(String, usize, Option<usize>)]) -> R<bool> {
        for round in 0..4 {
            let eye = self.eye();
            let mut best: Option<(f64, V3, (String, usize, Option<usize>))> = None;
            for t in ts {
                for (p, f) in self.points(t) {
                    let k = (t.0.clone(), t.1, Some(f));
                    if self.sees(eye, p, &k) {
                        let (y, q) = self.off(p);
                        let e = y.abs() + q.abs();
                        if best.as_ref().map_or(true, |b| e < b.0) {
                            best = Some((e, p, t.clone()));
                        }
                    }
                }
            }
            if let Some((_, p, t)) = best {
                self.look(p)?;
                let ok = self.sc().aimed().map_or(false, |h| h.construct.as_deref() == Some(&t.0) && h.index == t.1 && t.2.map_or(true, |f| f == h.face));
                if ok {
                    return Ok(true);
                }
            }
            // 見える所を探す：いまの場所のまわり・狙う物のまわり
            let Some(t0) = ts.first() else { return Ok(false) };
            let Some(c) = self.w().constructs.get(&t0.0) else { return Ok(false) };
            let m = c.voxel_center(t0.1);
            let pl = self.w().player();
            let (up, me, eh) = (pl.up, pl.pos, v3::dot(v3::sub(eye, pl.pos), pl.up));
            let fw = v3::unit(v3::madd(pl.look_fwd, up, -v3::dot(pl.look_fwd, up)));
            let rt = v3::cross(up, fw);
            let mut cand: Vec<(f64, V3)> = vec![];
            for r in [1.4, 2.0, 2.8, 3.6, 4.6] {
                for k in 0..20 {
                    let a = k as f64 * std::f64::consts::TAU / 20.0 + round as f64 * 0.1;
                    let q = v3::madd(v3::madd(m, fw, a.cos() * r), rt, a.sin() * r);
                    let q = v3::madd(q, up, v3::dot(v3::sub(me, q), up)); // 足の高さは今と同じ
                    let e = v3::madd(q, up, eh);
                    let gap = v3::sub(e, eye);
                    let l = v3::norm(gap);
                    let clear = l < 0.3 || self.w().raycast(v3::madd(eye, up, -0.9), v3::unit(gap), l + 0.4).is_none() && self.w().raycast(eye, v3::unit(gap), l + 0.4).is_none();
                    let mut see = false;
                    'o: for t in ts {
                        for (p, f) in self.points(t) {
                            if self.sees(e, p, &(t.0.clone(), t.1, Some(f))) {
                                see = true;
                                break 'o;
                            }
                        }
                    }
                    if see {
                        cand.push((l + if clear { 0.0 } else { 8.0 }, q));
                    }
                }
            }
            cand.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            match cand.get(round / 2) {
                Some((_, q)) => {
                    let q = *q;
                    self.walk(q, 0.35)?;
                }
                None => {
                    if !self.walk(m, 2.4)? {
                        self.wait(0.3)?;
                    }
                }
            }
        }
        Ok(false)
    }
    fn dev(&mut self, role: &str, def: &str, name: Option<&str>) -> Option<(String, usize)> {
        let w = self.w();
        let r = story(w).dev(w, role, Some(def), name).map(|(c, i)| (c.id.clone(), i));
        r
    }
    fn con(&mut self, role: &str) -> Option<String> {
        let w = self.w();
        let r = story(w).con(w, role).map(|c| c.id.clone());
        r
    }
    fn com(&mut self, role: &str) -> Option<V3> {
        let id = self.con(role)?;
        Some(self.w().constructs[&id].center_of_mass())
    }
    /// 機器のそばへ行き、狙って key を押す
    fn use_ix(&mut self, cid: &str, i: usize, key: &str) -> R<bool> {
        let p = self.w().constructs[cid].voxel_center(i);
        if self.flat_dist(p) > 3.2 {
            self.walk(p, 2.6)?;
        }
        let ok = self.aim(&[(cid.to_string(), i, None)])?;
        if !ok {
            let near: Vec<String> = self.sc().nearby().iter().map(|n| n.label.clone()).collect();
            // 壁の向こうの機器：何も狙わずに E を押すと、近くの物の一覧の先頭を使う
            let first = self.sc().nearby().first().map_or(false, |n| n.hit.construct.as_deref() == Some(cid) && n.hit.index == i);
            if key == "e" && first {
                for (y, q) in [(0.0f64, 0.5), (0.6, 0.3), (-0.6, 0.3), (1.2, 0.2), (-1.2, 0.2), (2.0, 0.2), (3.1, 0.2)] {
                    let (e, pl) = (self.eye(), self.w().player());
                    let (up, f) = (pl.up, pl.look_fwd);
                    let f = v3::unit(v3::madd(f, up, -v3::dot(f, up)));
                    let d = v3::add(v3::scl(f, y.cos()), v3::scl(v3::cross(up, f), y.sin()));
                    self.look(v3::madd(v3::madd(e, d, 10.0), up, 10.0 * q))?;
                    if self.sc().aimed().is_none() {
                        break;
                    }
                }
                self.wait(0.25)?;
                self.tap("e")?;
                return Ok(true);
            }
            self.say(&format!("狙えない：{cid} {i}（近くの物 {near:?}）"));
            self.look(p)?;
        }
        self.wait(0.25)?;
        self.tap(key)?;
        Ok(ok)
    }
    fn use_(&mut self, role: &str, def: &str, name: Option<&str>) -> R<bool> {
        let Some((c, i)) = self.dev(role, def, name) else {
            self.say(&format!("無い：{role} {def}"));
            return Ok(false);
        };
        self.use_ix(&c, i, "e")
    }
    /// 話す
    fn talk(&mut self, key: &str) -> R {
        for _ in 0..3 {
            let Some((p, up)) = self.w().addon_ref::<CastAddon>("cast").and_then(|c| c.npcs.get(key).map(|n| (n.pos, n.up))) else { return Ok(()) };
            self.walk(p, 2.0)?;
            let p = self.w().addon_ref::<CastAddon>("cast").and_then(|c| c.npcs.get(key).map(|n| n.pos)).unwrap_or(p); // 月では歩く間に動く
            self.look(v3::madd(p, up, 1.35))?;
            let n0 = story(self.w()).st["n"].as_i64().unwrap_or(0);
            self.tap("e")?;
            self.wait(0.2)?;
            if self.movie.is_some() || story(self.w()).st["n"].as_i64().unwrap_or(0) != n0 {
                return Ok(());
            }
        }
        self.say(&format!("話せない：{key}"));
        Ok(())
    }
    /// 物語の目印（端末・記録・乗り口）を E
    fn tag(&mut self, key: &str) -> R {
        let Some(p) = story(self.w()).points.get(key).copied() else { return Ok(()) };
        self.walk(p, 1.5)?;
        let p = story(self.w()).points.get(key).copied().unwrap_or(p);
        self.look(p)?;
        self.wait(0.2)?;
        self.tap("e")
    }

    // ------------------------------------------------------------ 置く・掘る
    /// アイテムバーから選ぶ（無ければインベントリから入れる）
    fn pick(&mut self, it: &Item) -> R {
        let slot = |b: &mut Bot| b.w().player().hotbar.as_ref().and_then(|h| h.iter().position(|x| x.as_ref() == Some(it)));
        if slot(self).is_none() {
            self.tap("i")?;
            self.wait(0.4)?;
            self.press("機器")?;
            let reg = self.w().registry.clone();
            let name: String = alpedia::client::icons::item_name(&reg, it.kind(), it.id());
            for _ in 0..6 {
                let short: String = name.chars().take(7).collect();
                let q = [name.clone(), short.clone(), format!("{}…", name.chars().take(6).collect::<String>()), format!("{short}…")];
                let r = q.iter().find_map(|n| self.sc().ui().find(n));
                if let Some(r) = r {
                    self.point(((r[0] + r[2]) / 2.0, r[3] + 0.03))?;
                    self.wait(0.4)?;
                    self.tap("9")?;
                    break;
                }
                self.press("▶")?;
            }
            self.wait(0.4)?;
            self.press("閉じる")?;
        }
        match slot(self) {
            Some(k) if self.sc().modes().2 != k => self.tap(&(k + 1).to_string()),
            Some(_) => Ok(()),
            None => {
                self.say(&format!("持っていない：{it:?}"));
                Ok(())
            }
        }
    }
    fn place(&mut self, role: &str, cell: Cell, it: Item) -> R<bool> {
        self.pick(&it)?;
        for _ in 0..3 {
            let Some(cid) = self.con(role) else { return Ok(false) };
            let c = &self.w().constructs[&cid];
            if c.index.contains_key(&cell) {
                return Ok(true);
            }
            let ts: Vec<_> = DIRS.iter().enumerate().filter_map(|(f, d)| {
                c.index.get(&[cell[0] - d[0], cell[1] - d[1], cell[2] - d[2]]).map(|&k| (cid.clone(), k, Some(f)))
            }).collect();
            let p = cell_world(c, cell);
            if self.flat_dist(p) > 4.0 {
                self.walk(p, 3.4)?;
            }
            if self.aim(&ts)? {
                self.wait(0.15)?;
                self.click(1)?;
            }
        }
        let Some(cid) = self.con(role) else { return Ok(false) };
        let ok = self.w().constructs[&cid].index.contains_key(&cell);
        if !ok {
            self.say(&format!("置けない：{role} {cell:?}"));
        }
        Ok(ok)
    }
    /// 足もとの少し先の地面を掘る
    fn dig(&mut self, p: V3, goal: &str) -> R {
        self.walk(p, 2.2)?;
        for _ in 0..6 {
            if self.goal(goal) {
                break;
            }
            self.look(p)?;
            self.click(0)?;
            self.wait(0.5)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ 画面
    fn point(&mut self, p: (f64, f64)) -> R {
        let a = self.cur;
        let d = ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
        let n = (4.0 + d * 14.0).ceil() as usize;
        for i in 1..=n {
            let k = i as f64 / n as f64;
            let k = k * k * (3.0 - 2.0 * k);
            self.cur = (a.0 + (p.0 - a.0) * k, a.1 + (p.1 - a.1) * k);
            let q = self.px(self.cur);
            self.feed("cursor", q.0, q.1, 0);
            self.frame()?;
        }
        Ok(())
    }
    fn press(&mut self, name: &str) -> R<bool> {
        let Some(r) = self.sc().ui().find(name) else {
            let n = self.sc().ui().names();
            self.say(&format!("ボタンが無い：{name}　{}", n.join("|").chars().take(300).collect::<String>()));
            return Ok(false);
        };
        self.point(((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0))?;
        self.wait(0.12)?;
        self.click(0)?;
        Ok(true)
    }
    fn editor(&mut self) -> Option<&mut BlockEditor> {
        self.sc().ui().top_mut::<BlockEditor>()
    }
    /// ブロックのプログラムを、ヒントのとおりに完成させて動かす
    fn program(&mut self, role: &str, name: Option<&str>, edit: bool) -> R {
        let Some((c, i)) = self.dev(role, "computer", name) else { return Ok(()) };
        self.use_ix(&c, i, "p")?;
        self.wait(0.7)?;
        if self.ui_empty() {
            self.say("プログラムの画面が開かない");
            return Ok(());
        }
        if self.editor().is_none() {
            if !edit && self.sc().ui().find("保存して実行").is_none() {
                self.press("実行")?;
            } else if edit {
                self.press("ブロックで編集（ノードプログラミング）")?;
            }
            self.wait(0.8)?;
        }
        if edit {
            {
                let s = self.sc();
                let w: *const World = &s.ctx().world;
                if let Some(e) = s.ui().top_mut::<BlockEditor>() {
                    // ワールドは読むだけ（画面とは別の所にある）
                    e.hint_now(unsafe { &*w });
                }
            }
            self.wait(1.6)?;
            for step in 0..60 {
                let Some(e) = self.editor() else { break };
                let Some(h) = e.hint().cloned() else {
                    if !e.unfinished() { break }
                    self.wait(0.5)?;
                    continue;
                };
                if step % 4 == 0 {
                    self.say(&format!("ヒント {} {:?}", h.kind, h.key));
                }
                if h.kind == "value" {
                    self.set_value(&h.value.clone().unwrap_or(Val::Null))?;
                } else if self.press("hint:palette")? {
                    // カテゴリ → ブロックの順に光る
                } else {
                    self.wait(1.0)?;
                }
                self.wait(0.25)?;
            }
        }
        if self.sc().ui().find("保存して実行").is_some() {
            self.press("保存して実行")?;
        }
        self.wait(1.0)?;
        for _ in 0..3 {
            if self.ui_empty() {
                break;
            }
            self.press("閉じる")?;
            self.wait(0.4)?;
        }
        Ok(())
    }
    fn set_value(&mut self, v: &Val) -> R {
        if self.sc().ui().find("hint:slot").is_none() {
            for _ in 0..6 {
                self.feed("wheel", -1.0, 0.0, 0);
                self.wait(0.2)?;
                if self.sc().ui().find("hint:slot").is_some() {
                    break;
                }
            }
        }
        for _ in 0..3 {
            if self.editor().map_or(true, |e| e.in_dialog()) {
                break;
            }
            self.press("hint:slot")?;
        }
        let raw = if v.is_object() { v.get("v").cloned().unwrap_or(v.clone()) } else { v.clone() };
        let text = alpedia::script::blocks::summary(&raw);
        let label = raw.as_str().map(String::from).unwrap_or_else(|| text.clone());
        if self.sc().ui().find("決定").is_none() || self.sc().ui().find(&label).is_some() && raw.is_string() {
            self.press(&label)?;
        } else {
            for _ in 0..12 {
                self.feed("key:backspace", 1.0, 0.0, 0);
                self.feed("key:backspace", 0.0, 0.0, 0);
            }
            self.frame()?;
            for ch in label.chars() {
                self.feed(&format!("text:{ch}"), 1.0, 0.0, 0);
                self.wait(0.09)?;
            }
            self.wait(0.15)?;
            self.press("決定")?;
        }
        if self.editor().map_or(false, |e| e.in_dialog()) {
            self.say(&format!("値を入れられない：{label}"));
            self.press("閉じる")?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ 章
    /// 済むまで最大 sec 秒待つ
    fn until(&mut self, g: &str, sec: f64) -> R<bool> {
        let k = self.on;
        for _ in 0..(sec * FPS as f64) as usize {
            if self.ch != k || self.goal(g) {
                return Ok(true);
            }
            self.frame()?;
        }
        self.say(&format!("済まない：{g}"));
        Ok(false)
    }
    fn hold_for(&mut self, k: &str, sec: f64) -> R {
        self.hold(k, true);
        self.wait(sec)?;
        self.hold(k, false);
        Ok(())
    }

    fn wake(&mut self) -> R {
        self.movies()?;
        self.listen(4.0)?;
        for k in 1..=9 {
            let (x, z) = self.xz();
            let a = k as f64 * 0.7;
            let p = self.at(x + a.sin() * 12.0, z + a.cos() * 12.0, 1.0 + (a * 1.3).sin() * 2.0);
            for _ in 0..FPS {
                if self.steer(p, 1.3) { break }
                self.frame()?;
            }
        }
        self.listen(1.0)?;
        let p = self.com("beacon").unwrap();
        self.walk(p, 2.4)?;
        self.look(p)?;
        self.listen(0.0)?;
        self.use_("beacon", "computer", None)?;
        self.wait(1.0)
    }
    fn valley(&mut self) -> R {
        self.listen(0.0)?;
        self.talk("sakura")?;
        self.listen(0.5)?;
        for (x, z) in [(2.2, 14.0), (2.9, 15.3), (1.9, 16.4)] {
            // 少しずつ離して掘る（同じ所を掘ると、深い穴になる）
            let p = self.at(x, z, 0.0);
            self.walk(p, 2.4)?;
            self.look(p)?;
            self.click(0)?;
            self.wait(0.6)?;
        }
        let p = self.at(0.5, 18.0, 0.0);
        self.dig(p, "dig")?;
        self.walk_xz(-0.2, 23.8, 0.6)?;
        self.listen(1.0)?;
        let mut lmb = false;
        for _ in 0..150 {
            if self.goal("rocks") {
                break;
            }
            // 真ん中の列（人が通れる幅）を、近い順に壊す
            let e = self.eye();
            let w = self.w();
            let a = story(w);
            let mut v: Vec<(f64, String, usize)> = vec![];
            for (id, c) in &w.constructs {
                if v3::dist(c.center_of_mass(), e) > 14.0 || c.mats.iter().any(|m| m != "rock") {
                    continue;
                }
                for i in 0..c.n() {
                    let p = c.voxel_center(i);
                    let (x, z) = a.map_xz(w, p);
                    if (-1.0..1.0).contains(&x) && z > 24.0 && z < 32.0 {
                        v.push((v3::dist(p, e), id.clone(), i));
                    }
                }
            }
            drop(a);
            v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let Some((d, id, i)) = v.first().cloned() else { break };
            if d > 5.0 {
                let p = self.w().constructs[&id].voxel_center(i);
                self.walk(p, 3.0)?;
            }
            let p = self.w().constructs[&id].voxel_center(i);
            // 左を押し続けて、狙いを少しずつ動かす
            if !lmb {
                self.look(p)?;
                self.feed("button", 1.0, 0.0, 0);
                lmb = true;
            }
            for _ in 0..6 {
                self.steer(p, 4.0);
                self.frame()?;
            }
        }
        self.feed("button", 0.0, 0.0, 0);
        self.listen(1.0)?;
        self.walk_xz(0.0, 34.2, 0.6)?;
        self.fly_over(0.0, 41.5, "ledge")
    }
    /// ジェットパックで段差を越える
    fn fly_over(&mut self, x: f64, z: f64, g: &str) -> R {
        let k = self.ch;
        let p = self.at(x, z, 1.6);
        self.look(p)?;
        self.tap("f")?;
        self.hold("space", true);
        self.wait(1.1)?;
        self.hold("w", true);
        for i in 0..FPS * 8 {
            self.steer(p, 2.0);
            self.hold("space", i % 10 < 5);
            self.frame()?;
            if self.ch != k || self.goal(g) {
                break;
            }
        }
        self.release();
        if self.w().player().jetpack {
            self.tap("f")?;
        }
        self.wait(1.0)
    }
    fn power(&mut self) -> R {
        self.listen(2.0)?;
        self.walk_xz(-8.0, 49.5, 0.8)?;
        self.use_("power", "valve", None)?;
        self.listen(1.0)?;
        let id = self.con("power").unwrap();
        let eng: Vec<usize> = self.w().constructs[&id].devs.iter().enumerate().filter(|(_, d)| d.as_ref().map_or(false, |d| d.def == "jet")).map(|x| x.0).collect();
        for i in eng {
            self.use_ix(&id, i, "e")?;
            self.wait(0.6)?;
        }
        self.until("lights", 8.0)?;
        self.listen(0.5)?;
        self.walk_xz(0.0, 47.0, 1.0)?;
        self.walk_xz(9.0, 45.5, 1.0)?;
        self.tag("terminal")?;
        self.wait(1.0)
    }
    fn openloop(&mut self) -> R {
        self.wait(2.0)?;
        self.walk_xz(7.0, 45.5, 1.0)?;
        self.walk_xz(16.0, 50.5, 1.2)?;
        self.look_at_role("crane")?;
        self.listen(1.0)?;
        self.program("crane", None, false)?;
        self.step_back("crane")?;
        self.until("door", 25.0)?;
        self.listen(0.5)?;
        self.program("crane", None, true)?;
        self.step_back("crane")?;
        self.until("trips", 60.0)?;
        self.wait(0.5)
    }
    /// 少し下がって、全体が見える所から見る
    fn step_back(&mut self, role: &str) -> R {
        self.look_at_role(role)?;
        self.hold_for("s", 0.9)?;
        self.look_at_role(role)
    }
    fn look_at_role(&mut self, role: &str) -> R {
        match self.com(role) {
            Some(p) => self.look(p),
            None => Ok(()),
        }
    }
    fn control(&mut self) -> R {
        self.wait(2.0)?;
        self.walk_xz(1.0, 57.0, 1.2)?;
        self.walk_xz(-13.0, 61.0, 1.0)?;
        self.look_at_role("model")?;
        self.listen(1.0)?;
        self.until("model", 3.0)?;
        self.listen(0.5)?;
        self.program("task", Some("課題"), true)?;
        self.step_back("task")?;
        self.until("rod", 25.0)?;
        self.wait(0.5)
    }
    fn drone(&mut self) -> R {
        self.wait(1.0)?;
        self.walk_xz(-1.0, 62.0, 1.2)?;
        self.walk_xz(5.5, 63.0, 1.0)?;
        let p = story(self.w()).points["ring"];
        self.look(p)?;
        self.listen(1.0)?;
        self.use_("console", "seat", None)?;
        self.listen(1.0)?;
        let ring = story(self.w()).points["ring"];
        for _ in 0..FPS * 60 {
            let Some(p) = self.com("drone") else { break };
            if self.goal("ring") || self.ch != 5 {
                break;
            }
            let id = self.con("drone").unwrap();
            let v = self.w().constructs[&id].velocity();
            let up = self.w().player().up;
            let w = self.w();
            let a = story(w);
            let ((x, z), (x1, z1), (rx, rz)) = (a.map_xz(w, p), a.map_xz(w, v3::add(p, v)), a.map_xz(w, ring));
            drop(a);
            let h = v3::dot(v3::sub(ring, p), up);
            let vh = v3::dot(v, up);
            // 速さを見込んで、行き過ぎないように
            let (ex, ez, eh) = (rx - x - (x1 - x) * 1.1, rz - z - (z1 - z) * 1.1, h - vh * 0.9);
            self.hold("space", eh > 0.5);
            self.hold("shift", eh < -0.5);
            let high = h < 5.0;
            self.hold("d", high && ex > 0.5);
            self.hold("a", high && ex < -0.5);
            self.hold("w", high && ez > 0.5);
            self.hold("s", high && ez < -0.5);
            self.frame()?;
        }
        self.release();
        self.until("ring", 5.0)?;
        self.movies()
    }
    fn stand(&mut self) -> R {
        if self.w().player().seated.is_some() {
            self.tap("e")?;
            self.wait(0.6)?;
        }
        Ok(())
    }
    fn factory(&mut self) -> R {
        self.stand()?;
        self.wait(1.0)?;
        self.walk_xz(0.0, 69.0, 1.2)?;
        self.walk_xz(-22.0, 69.0, 1.2)?;
        self.listen(3.0)?;
        for (k, g, (x, z)) in [("quarry_ore", "ore", (-36.0, 60.5)), ("quarry_sulfur", "sulfur", (-37.0, 78.0))] {
            self.walk_xz(x, z, 1.5)?;
            let p = story(self.w()).points[k];
            let up = self.w().player().up;
            self.dig(v3::madd(p, up, -0.5), g)?;
            self.listen(1.5)?;
        }
        self.walk_xz(-35.0, 75.0, 1.2)?;
        self.use_("factory", "refiner", None)?;
        self.look_at_role("kdrone")?;
        self.wait(6.5)?;
        self.listen(1.0)?;
        self.place("factory", sites::FACTORY_CUT, Item::Device("pipe".into()))?;
        self.listen(1.0)?;
        self.use_("factory", "valve", None)?;
        self.look_at_role("factory")?;
        self.until("fuel", 60.0)?;
        self.wait(0.5)
    }
    fn bike(&mut self) -> R {
        self.listen(1.0)?;
        self.walk_xz(-22.0, 71.0, 1.5)?;
        self.walk_xz(-16.0, 80.0, 1.5)?;
        self.use_("gate", "actuator", None)?;
        self.until("gate", 6.0)?;
        self.listen(1.0)?;
        self.use_("bike", "seat", None)?;
        self.until("ride", 2.0)?;
        self.wait(1.5)?;
        for (x, z) in [(-13.0, 100.0), (-6.0, 118.0), (0.0, 134.0), (1.0, 146.0)] {
            for i in 0..FPS * 14 {
                if self.ch != 7 {
                    break;
                }
                let p = self.at(x, z, 2.0);
                let Some(c) = self.com("bike") else { break };
                let w = self.w();
                let (bx, bz) = story(w).map_xz(w, c);
                if i % 60 == 0 {
                    self.say(&format!("バイク（{bx:.1}, {bz:.1}）"));
                }
                if bz > z - 1.0 && (bx - x).abs() < 4.0 || self.goal("reach") {
                    break;
                }
                self.steer(p, 1.2);
                self.hold("w", bz < z);
                self.hold("a", bx > x + 0.8);
                self.hold("d", bx < x - 0.8);
                self.frame()?;
            }
        }
        self.release();
        self.until("reach", 3.0)?;
        self.wait(1.0)
    }
    fn repair(&mut self) -> R {
        self.stand()?;
        self.listen(1.0)?;
        for h in sites::SHIP_HOLES {
            self.place("ship", h, Item::Material("steel".into()))?;
        }
        self.listen(1.0)?;
        for t in sites::SHIP_THRUSTERS {
            self.place("ship", t, Item::Device("thruster".into()))?;
        }
        self.listen(1.0)?;
        for h in sites::HOSE.iter().rev() {
            self.place("cart", *h, Item::Device("pipe".into()))?;
        }
        self.until("hose", 3.0)?;
        self.use_("ship", "actuator", Some("給油口"))?;
        self.until("couple", 4.0)?;
        self.listen(1.0)?;
        self.use_("ship", "fuel_pump", None)?;
        // 少し離れて、船を見ながら待つ
        self.walk_xz(-4.0, 141.0, 2.0)?;
        self.look_at_role("ship")?;
        self.until("fuel_ship", 90.0)?;
        self.wait(0.5)
    }
    fn launch(&mut self) -> R {
        self.listen(0.5)?;
        self.use_("ship", "computer", None)?;
        self.until("launch", 3.0)?;
        self.use_("ship", "seat", None)?;
        self.until("seat", 3.0)?;
        let mut t = 0.0f64;
        for _ in 0..FPS * 200 {
            if self.goal("land") || self.ch != 9 {
                break;
            }
            // 乗ったまま、ゆっくりまわりを見る
            t += 1.0 / FPS as f64;
            self.turn(0.0022 * (t * 0.11).sin(), 0.0010 * (t * 0.17).cos());
            self.frame()?;
            self.movies_if()?;
        }
        self.movies()
    }
    fn movies_if(&mut self) -> R {
        if self.movie.is_some() { self.movies() } else { Ok(()) }
    }
    fn port(&mut self) -> R {
        self.movies()?;
        self.stand()?;
        self.listen(1.0)?;
        self.talk("mikaga")?;
        self.listen(0.3)?;
        self.tag("record")?;
        self.listen(0.0)
    }
    fn fleet(&mut self) -> R {
        self.movies()?;
        self.listen(1.0)?;
        let id = self.con("interceptor").unwrap();
        let p = cell_world(&self.w().constructs[&id], [7, 1, 16]); // 窓の前（手前のコンピューターをよける）
        self.walk(p, 0.4)?;
        self.talk("kensu")?;
        self.listen(2.0)?;
        self.program("interceptor", None, true)?;
        self.until("intercept_prog", 3.0)?;
        let id = self.con("interceptor").unwrap();
        let p = cell_world(&self.w().constructs[&id], [6, 1, 9]);
        self.walk(p, 0.8)?;
        for _ in 0..FPS * 100 {
            if self.goal("intercept") || self.ch != 11 {
                break;
            }
            let e = self.eye();
            let m = self.w().addon_ref::<alpedia::mods::scenario_blocks::WeaponsAddon>("weapons")
                .and_then(|w| w.missiles.iter().map(|m| m.p).min_by(|a, b| v3::dist(*a, e).partial_cmp(&v3::dist(*b, e)).unwrap()));
            if let Some(m) = m {
                self.steer(m, 0.8);
            }
            self.frame()?;
        }
        self.listen(0.5)
    }
    /// ツバメを、甲板の降りる所の上 h m へキーで動かす（W/S/A/D は機体から見た前後左右。離すと自動で止まる）。
    /// stop(水平の残り, 速さ, まっすぐさ, 降りたか) が真になったら終わる
    fn robot_fly(&mut self, h: f64, sec: usize, stop: fn(f64, f64, f64, bool) -> bool) -> R {
        for i in 0..FPS * sec {
            let goal = story(self.w()).deck.as_ref().map(|d| (d.point(space::ROBOT_START.0, space::ROBOT_START.1, h), d.col(1)));
            let (Some((g, up)), Some(id)) = (goal, self.con("robot")) else { break };
            let done = self.goal("arrive");
            let c = &self.w().constructs[&id];
            let (r, _) = c.rigid_fit(None);
            let (d, v) = (v3::sub(g, c.center_of_mass()), c.velocity());
            let (z, y) = ([r[0][2], r[1][2], r[2][2]], [r[0][1], r[1][1], r[2][1]]);
            let f = v3::unit(v3::madd(z, up, -v3::dot(z, up)));
            let ax = [v3::cross(up, f), up, f];
            let far = v3::dot(d, ax[0]).hypot(v3::dot(d, ax[2]));
            if i % 90 == 0 {
                self.say(&format!("ツバメ：水平 {far:.0} m・上 {:.0} m・速さ {:.1}・傾き {:.0} 度", v3::dot(d, up), v3::norm(v), v3::dot(y, up).clamp(-1.0, 1.0).acos().to_degrees()));
            }
            if stop(far, v3::norm(v), v3::dot(y, up), done) {
                break;
            }
            for (k, plus, minus) in [(0, "d", "a"), (1, "space", "shift"), (2, "w", "s")] {
                let (x, u) = (v3::dot(d, ax[k]), v3::dot(v, ax[k]));
                let on = !(k == 1 && far > 25.0 && x < 0.0); // 真上に着くまでは下りない
                let (x, dead) = if k == 1 { (x, 3.0) } else { (x - u * 5.0, 6.0) }; // 止まるまでに進む分を見こす
                self.hold(plus, on && x > dead);
                self.hold(minus, on && (x < -dead || k == 1 && h == 0.0));
            }
            // 真上に近いときは見る向きを変えない（目標が足もとをくるくる回るので）
            if far > 45.0 {
                let e = self.eye();
                self.steer(v3::madd(e, v3::unit(d), 100.0), 0.9);
            }
            self.frame()?;
        }
        self.release();
        Ok(())
    }
    fn robot(&mut self) -> R {
        self.movies()?;
        self.listen(1.0)?;
        self.tap("q")?;
        self.wait(3.2)?;
        self.hold("space", true);
        self.until("takeoff", 12.0)?;
        // アマツの甲板の上空へ飛び、真上でまっすぐ止まるまで合わせる
        self.robot_fly(14.0, 110, |far, v, tilt, _| far < 10.0 && v < 4.0 && tilt > 0.85)?;
        self.tap("q")?;
        self.wait(3.0)?;
        // 人型に戻して、位置を合わせながら下りる
        self.robot_fly(0.0, 40, |_, _, _, done| done)?;
        self.until("arrive", 1.0)?;
        self.release();
        self.listen(1.0)?;
        let mut dir = 1.0;
        for _ in 0..FPS * 120 {
            if self.goal("clash") || self.ch != 12 {
                break;
            }
            // 甲板の上を左右に大きく動いてかわす
            let at = story(self.w()).deck.as_ref().map(|d| (d.top, d.col(0)));
            if let (Some((o, x)), Some(c)) = (at, self.com("robot")) {
                let q = v3::dot(v3::sub(c, o), x);
                if q * dir > 13.0 {
                    dir = -dir;
                }
            }
            let id = self.con("robot").unwrap();
            let (rr, _) = self.w().constructs[&id].rigid_fit(None);
            let right = at.map_or(1.0, |(_, x)| v3::dot([rr[0][0], rr[1][0], rr[2][0]], x)) * dir > 0.0;
            let walk = self.goal("robot_walk");
            let dodge = self.goal("dodge");
            if let Some(k) = self.com("krobot") {
                self.steer(k, 1.2);
            }
            self.hold("w", !walk || dodge);
            self.hold("a", walk && !dodge && !right);
            self.hold("d", walk && !dodge && right);
            self.frame()?;
        }
        self.release();
        self.until("clash", 5.0)?;
        self.movies()?;
        for _ in 0..FPS * 10 {
            if self.sc().addon::<StoryClient>().map_or(false, |c| c.overlays().1) {
                break;
            }
            self.frame()?;
        }
        self.wait(3.0)?;
        let (_, label, _) = script().choice.options.iter().find(|o| o.0 == "talk").unwrap().clone();
        self.press(&label)?;
        self.listen(0.0)
    }
    fn reaccel(&mut self) -> R {
        self.movies()?;
        self.stand()?;
        self.listen(1.0)?;
        for c in space::UNIT_SLOTS {
            self.place("unit", c, Item::Device("rocket_module".into()))?;
        }
        self.listen(1.0)?;
        let id = self.con("unit").unwrap();
        for c in space::UNIT_SLOTS {
            let i = self.w().constructs[&id].index[&c];
            for _ in 0..3 {
                self.use_ix(&id, i, "e")?;
                self.wait(0.3)?;
                let lit = self.w().constructs[&id].devs[i].as_ref().map_or(false, |d| d.state.b("lit", false));
                if lit {
                    break;
                }
                let on = self.sc().aimed().map(|h| h.index);
                self.say(&format!("点火しなかった：{c:?} {i} 狙い {on:?}"));
            }
        }
        self.listen(1.0)?;
        for c in space::UNIT_SLOTS {
            let i = self.w().constructs[&id].index[&[c[0], 1, c[2]]];
            self.use_ix(&id, i, "p")?;
            self.wait(0.4)?;
            self.press("75%")?;
            self.press("OK")?;
        }
        self.until("thrust", 3.0)?;
        self.listen(1.0)?;
        self.program("unit", Some("再加速の航法"), true)?;
        self.until("navi", 3.0)?;
        self.look_at_role("unit")?;
        self.until("rise", 20.0)?;
        self.movies()
    }
    fn depart(&mut self) -> R {
        self.movies()?;
        self.listen(1.0)?;
        for k in ["sakura", "mikaga", "kingi", "kensu", "siyama"] {
            self.talk(k)?;
            self.listen(0.2)?;
        }
        self.walk_xz(sites::LPLAZA.0, sites::LPLAZA.1 - 7.0, 1.0)?;
        let p = self.at(sites::LPLAZA.0, sites::LPLAZA.1, 1.2);
        self.look(p)?;
        self.tap("c")?;
        self.wait(2.0)?;
        self.press("写真を保存")?;
        self.wait(1.5)?;
        self.tap("escape")?;
        self.wait(0.6)?;
        self.until("photo", 2.0)?;
        self.listen(1.0)?;
        self.walk_xz(sites::LAUNCH.0 + 3.4, sites::LAUNCH.1 - 6.5, 1.0)?;
        self.tag("rocket")?;
        self.until("embark", 3.0)?;
        // 打ち上げ → 軌道 → エンドロール → メニュー
        self.wait(400.0)
    }

    fn play(&mut self) -> R {
        loop {
            let (k, id) = (self.ch, self.cid());
            self.on = k;
            let r = match id.as_str() {
                "wake" => self.wake(),
                "valley" => self.valley(),
                "power" => self.power(),
                "openloop" => self.openloop(),
                "control" => self.control(),
                "drone" => self.drone(),
                "factory" => self.factory(),
                "bike" => self.bike(),
                "repair" => self.repair(),
                "launch" => self.launch(),
                "port" => self.port(),
                "fleet" => self.fleet(),
                "robot" => self.robot(),
                "reaccel" => self.reaccel(),
                "depart" => self.depart(),
                _ => self.wait(1.0),
            };
            self.release();
            r?;
            for _ in 0..FPS * 12 {
                if self.ch != k {
                    break;
                }
                self.frame()?;
            }
            if self.ch == k {
                let g = story(self.w()).st["goals"].clone();
                let q = self.xz();
                self.say(&format!("章 {k} {id} が終わらない：{g} 場所 {q:?}"));
                return Err(Done);
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let from = a.get(1).cloned().unwrap_or_else(|| "0".into());
    let end: usize = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(1);
    let out = PathBuf::from(a.get(3).cloned().unwrap_or_else(|| "playthrough".into()));
    std::fs::create_dir_all(&out).expect("出力のフォルダ");
    let out = std::fs::canonicalize(&out).expect("出力のフォルダ");
    alpedia::util::log::setup("warn", false);
    let mut voice = HashMap::new();
    if let Some(v) = a.get(4).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Val>(&s).ok()) {
        for x in v.list("lines") {
            voice.insert((x.s("who", "").to_string(), x.s("text", "").to_string()), x.f("dur", 0.0) + 0.25);
        }
    }
    println!("声の長さ {} 行", voice.len());
    addon::set_line_times(voice.clone());
    clock::set_virtual(1000.0);
    let mut cfg = alpedia::util::config::defaults();
    cfg["window"] = json!({"width": size().0, "height": size().1, "fullscreen": false, "vsync": false});
    let name = format!("t_movie_{}", std::process::id());
    let dir = paths::world_dir(&name);
    if let Ok(ch) = from.parse::<i64>() {
        newworld::create_world(&name, &["story".to_string()], None, "earth").expect("ワールドを作れる");
        if ch > 0 {
            let mut w = World::load(&name, cfg.clone()).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors));
            w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]); // 月の場所を今の時刻に
            w.call_addon("story", "jump", &[json!(ch)]);
            w.save();
        }
    } else {
        copy_dir(Path::new(&from), &dir);
    }
    alpedia::client::app::set_world_opener(alpedia::client::play::open_world);
    let mut app = App::open(cfg, false).expect("窓を開ける");
    app.ctx.gfx.view.set_target(size().0, size().1).expect("描く先");
    app.ctx.gfx.view.feed(vec![]);
    app.play(&name);
    let mut b = Bot { app, out, name, rec: None, ch: 0, on: 0, end, frames: 0, line: -1, movie: None, credits: false, goals: HashSet::new(),
                      down: HashSet::new(), cur: (0.1, -0.1), voice, slow: (0.0, 0.0, 0), sway: 0.0, t0: std::time::Instant::now() };
    for _ in 0..600 {
        if b.app.scene::<PlayScene>().is_some() {
            break;
        }
        clock::advance(1.0 / FPS as f64);
        b.app.frame();
    }
    let k = story(b.w()).st["ch"].as_u64().unwrap_or(0) as usize;
    b.ch = k;
    b.checkpoint();
    if !b.sc().modes().0 {
        let _ = b.click(0); // マウスで見回せるように
    }
    let _ = b.play();
    b.perf();
    // メニューに戻った所を少し写す
    if b.app.scene::<PlayScene>().is_none() {
        for _ in 0..FPS * 5 {
            clock::advance(1.0 / FPS as f64);
            b.app.frame();
            b.write();
        }
    }
    if let Some(r) = b.rec.take() {
        r.close();
    }
    println!("終わり：{} コマ", b.frames);
    drop(b);
    let _ = std::fs::remove_dir_all(&dir); // このプログラムが作ったワールド
}
