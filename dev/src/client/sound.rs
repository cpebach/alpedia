//! 音：BGM（mods/bgm の曲）と効果音（sauce/sounds/*.wav）。
//!
//! 音量はゲーム設定の audio.bgm・audio.sfx（0〜100 %）。BGM の曲は mods/bgm/bgm.json の "tracks"：
//! {曲の ID: {"file": ファイル名, "gain_db": 音量の補正, "title": 題名}}。どの場面でどの曲を流すかは、
//! 画面側（シナリオの章ごとなど）が [`SoundSystem::set_bgm`]、ムービーが [`SoundSystem::set_override`] で決める。
//! 曲のファイルが無ければ鳴らさない（BGM の MOD は入れなくても遊べる）。
//!
//! ゲーム全体で 1 つの係を、このスレッド（画面のスレッド）に置く。使うときは [`with`]、または短い関数
//! （[`sfx`]・[`apply`]・[`update`] など）。音の出口が無い PC では何も鳴らさない。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use indexmap::IndexMap;

use crate::util::{paths, Dict, Val, ValExt};
use crate::view::Audio;

/// 曲を替えるときのフェード（秒）
pub const FADE: f64 = 1.6;

/// ジェットパックの音の大きさ（0〜1）
pub const JET_VOLUME: f64 = 0.25;

/// 繰り返す効果音のフェード（鳴り始め・鳴り終わりの秒）。書いていない音はすぐに鳴る・止まる
fn loop_fade(name: &str) -> (f64, f64) {
    match name {
        "jetpack_loop" => (0.35, 0.6),
        _ => (0.0, 0.0),
    }
}

/// 繰り返す効果音 1 つ
#[derive(Default)]
struct Loop {
    /// 音の番号（ファイルが無ければ None）
    id: Option<usize>,
    /// 鳴らしたいか
    on: bool,
    /// 鳴らすときの大きさ
    vol: f64,
    /// フェードの進み具合（0〜1）
    level: f64,
}

impl Loop {
    /// フェードを dt 秒進めて、今の大きさを返す
    fn step(&mut self, (fin, fout): (f64, f64), dt: f64) -> f64 {
        let (goal, sec) = if self.on { (1.0, fin) } else { (0.0, fout) };
        let d = if sec > 0.0 { dt / sec } else { 1.0 };
        self.level = if goal > self.level { (self.level + d).min(goal) } else { (self.level - d).max(goal) };
        // 2 乗：小さい所をゆっくり変えると、耳にはなめらかに聞こえる
        self.vol * self.level * self.level
    }
}

/// 曲 1 つ：ファイル・音量の倍率・題名
#[derive(Clone, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub gain: f64,
    pub title: String,
}

struct Playing {
    key: (String, f64),
    id: usize,
    gain: f64,
    vol: f64,
}

/// BGM・効果音の係（update(dt) を毎フレーム呼ぶ）
pub struct SoundSystem {
    au: Audio,
    bgm_vol: f64,
    sfx_vol: f64,
    lib: Option<IndexMap<String, Track>>,
    /// 効果音の名前 → 音（重ねて鳴らせるように 3 つ）
    cache: HashMap<String, Vec<usize>>,
    /// 繰り返す効果音の名前 → 音
    loops: HashMap<String, Loop>,
    music: Option<Playing>,
    fading: Vec<Playing>,
    want: Option<(String, f64)>,
    override_: Option<(String, f64)>,
    /// 音の番号 → (自分の音量, 曲か)
    vols: HashMap<usize, (f64, bool)>,
}

/// 設定の音量（0〜1）。audio.<key>（0〜100）。無い・読めなければ default（%）
pub fn volume_of(cfg: &Val, key: &str, default: f64) -> f64 {
    let v = cfg.get("audio").and_then(|a| a.get(key)).and_then(crate::util::val::as_f64).unwrap_or(default);
    v.clamp(0.0, 100.0) / 100.0
}

/// {曲の ID: 曲}。mods/bgm/bgm.json が無い・読めなければ空
pub fn library() -> IndexMap<String, Track> {
    let mut out = IndexMap::new();
    let d = paths::mods().join("bgm");
    let Ok(meta) = crate::util::val::read_json(&d.join("bgm.json")) else { return out };
    if let Some(tracks) = meta.get("tracks").and_then(|t| t.as_object()) {
        for (tid, t) in tracks {
            let f = d.join(t.s("file", ""));
            if t.s("file", "").is_empty() || !f.is_file() {
                continue;
            }
            let g = t.f("gain_db", 0.0);
            out.insert(tid.clone(), Track { path: f, gain: 10f64.powf(g / 20.0), title: t.s("title", tid).to_string() });
        }
    }
    out
}

impl Default for SoundSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundSystem {
    pub fn new() -> Self {
        let au = Audio::new();
        if !au.ok() {
            log::warn!(target: "sound", "音の出口が見つかりません（音は鳴りません）");
        }
        SoundSystem { au, bgm_vol: 0.6, sfx_vol: 0.8, lib: None, cache: HashMap::new(), loops: HashMap::new(), music: None, fading: vec![],
                      want: None, override_: None, vols: HashMap::new() }
    }

    /// 音の出口があるか
    pub fn ok(&self) -> bool {
        self.au.ok()
    }

    fn set_vol(&mut self, id: usize, v: f64, music: bool) {
        self.vols.insert(id, (v, music));
        let k = if music { self.bgm_vol } else { self.sfx_vol };
        self.au.set_volume(id, (v * k) as f32);
    }

    /// 録画：次の n 標本（48 kHz・2 チャンネル）の (曲, 効果音)
    pub fn mix(&mut self, n: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut bgm, mut sfx) = (vec![0.0; n * 2], vec![0.0; n * 2]);
        let vols = &self.vols;
        let music = |id: usize| vols.get(&id).map_or(false, |v| v.1);
        self.au.mix(&mut bgm, music);
        self.au.mix(&mut sfx, |id| !music(id));
        (bgm, sfx)
    }

    // --- 音量 ---
    /// 設定（audio.bgm・audio.sfx）を入れる
    pub fn apply(&mut self, cfg: &Val) {
        self.bgm_vol = volume_of(cfg, "bgm", 60.0);
        self.sfx_vol = volume_of(cfg, "sfx", 80.0);
        let all: Vec<(usize, f64, bool)> = self.vols.iter().map(|(&id, &(v, m))| (id, v, m)).collect();
        for (id, v, m) in all {
            self.set_vol(id, v, m);
        }
    }
    pub fn bgm_volume(&self) -> f64 {
        self.bgm_vol
    }
    pub fn sfx_volume(&self) -> f64 {
        self.sfx_vol
    }

    // --- 効果音 ---
    fn load(&mut self, name: &str) -> Option<usize> {
        let p = paths::sounds().join(format!("{name}.wav"));
        if !p.is_file() {
            return None;
        }
        let id = self.au.load(&p.to_string_lossy())?;
        self.vols.insert(id, (1.0, false));
        Some(id)
    }

    /// 効果音を 1 回鳴らす（同じ音は 3 つまで重ねて鳴る）
    pub fn sfx(&mut self, name: &str, volume: f64) {
        if self.sfx_vol <= 0.0 || volume <= 0.01 {
            return;
        }
        if !self.cache.contains_key(name) {
            let pool: Vec<usize> = (0..3).filter_map(|_| self.load(name)).collect();
            self.cache.insert(name.to_string(), pool);
        }
        let pool = &self.cache[name];
        let Some(&first) = pool.first() else { return };
        let pick = pool.iter().copied().find(|&i| !self.au.playing(i)).unwrap_or(first);
        self.set_vol(pick, volume.clamp(0.0, 1.0), false);
        self.au.play(pick, 0.0);
    }

    /// 繰り返す効果音の大きさ（0 で止める）。実際に鳴らす・止めるのは [`Self::update`]（フェードがあるため）
    pub fn loop_sound(&mut self, name: &str, volume: f64) {
        let on = volume > 0.01;
        if !self.loops.contains_key(name) {
            if !on {
                return;
            }
            let id = self.load(name);
            if let Some(id) = id {
                self.au.set_loop(id, true);
            }
            self.loops.insert(name.to_string(), Loop { id, ..Default::default() });
        }
        if let Some(l) = self.loops.get_mut(name) {
            l.on = on;
            if on {
                l.vol = volume.min(1.0);
            }
        }
    }

    /// 繰り返す効果音を全部、フェードして止める（画面を開いたときなど）
    pub fn fade_loops(&mut self) {
        for l in self.loops.values_mut() {
            l.on = false;
        }
    }

    /// 繰り返す効果音を全部すぐに止める
    pub fn stop_loops(&mut self) {
        for l in self.loops.values_mut() {
            (l.on, l.level) = (false, 0.0);
            if let Some(id) = l.id {
                self.au.stop(id);
            }
        }
    }

    fn update_loops(&mut self, dt: f64) {
        let now: Vec<(usize, f64)> = self.loops.iter_mut().filter_map(|(n, l)| Some((l.id?, l.step(loop_fade(n), dt)))).collect();
        for (id, v) in now {
            if v > 0.0 {
                self.set_vol(id, v, false);
                if !self.au.playing(id) {
                    self.au.play(id, 0.0);
                }
            } else if self.au.playing(id) {
                self.au.stop(id);
            }
        }
    }

    // --- 読み解いた音（ムービー・動画の音） ---
    /// 読み解いた音（f32、チャンネルを交互に）を効果音として読む。戻り値は音の番号
    pub fn load_pcm(&mut self, samples: Vec<f32>, channels: u16, rate: u32) -> Option<usize> {
        let id = self.au.load_pcm(samples, channels, rate)?;
        self.vols.insert(id, (1.0, false));
        Some(id)
    }
    /// 音のファイルを効果音として読む（ムービーの音など）
    pub fn load_file(&mut self, path: &str) -> Option<usize> {
        let id = self.au.load(path)?;
        self.vols.insert(id, (1.0, false));
        Some(id)
    }
    /// 読んだ音を鳴らす（start 秒から）
    pub fn play(&mut self, id: usize, start: f64) {
        let v = self.vols.get(&id).map(|x| x.0).unwrap_or(1.0);
        self.set_vol(id, v, false);
        self.au.play(id, start);
    }
    pub fn stop(&mut self, id: usize) {
        self.au.stop(id);
    }
    pub fn playing(&self, id: usize) -> bool {
        self.au.playing(id)
    }
    pub fn set_volume(&mut self, id: usize, v: f64) {
        self.set_vol(id, v, false);
    }
    pub fn length(&self, id: usize) -> f64 {
        self.au.length(id)
    }
    pub fn unload(&mut self, id: usize) {
        self.au.unload(id);
        self.vols.remove(&id);
    }

    // --- BGM ---
    /// 場面の曲：(曲の ID, 始める秒) か None（止める）。毎フレーム呼んでよい（変わったときだけ替える）
    pub fn set_bgm(&mut self, want: Option<(String, f64)>) {
        self.want = want;
    }
    /// ムービーの曲（None で場面の曲に戻す）
    pub fn set_override(&mut self, want: Option<(String, f64)>) {
        self.override_ = want;
    }
    /// 曲の一覧（読んでいなければ読む）
    pub fn tracks(&mut self) -> &IndexMap<String, Track> {
        self.lib.get_or_insert_with(library)
    }

    fn start(&mut self, key: &(String, f64)) -> Option<Playing> {
        let t = self.tracks().get(&key.0)?.clone();
        let Some(id) = self.au.load(&t.path.to_string_lossy()) else {
            log::warn!(target: "sound", "BGM を読めません: {}", t.path.display());
            return None;
        };
        self.au.set_loop(id, true);
        self.set_vol(id, 0.0, true);
        self.au.play(id, key.1.max(0.0));
        log::info!(target: "sound", "BGM: {}（{} 秒から）", t.title, key.1);
        Some(Playing { key: key.clone(), id, gain: t.gain.min(1.0), vol: 0.0 })
    }

    fn drop_track(&mut self, p: &Playing) {
        self.au.stop(p.id);
        self.au.unload(p.id); // 曲は止めたら捨てる（大きいので）
        self.vols.remove(&p.id);
    }

    /// 毎フレーム（曲の切り替え、曲と繰り返す効果音のフェード）
    pub fn update(&mut self, dt: f64) {
        self.update_loops(dt);
        let key = self.override_.clone().or_else(|| self.want.clone());
        let ck = self.music.as_ref().map(|m| m.key.clone());
        if ck != key {
            if let Some(m) = self.music.take() {
                self.fading.push(m);
            }
            self.music = key.as_ref().and_then(|k| self.start(k));
        }
        let step = dt / FADE;
        if let Some(mut m) = self.music.take() {
            m.vol = (m.vol + step).min(1.0);
            self.set_vol(m.id, m.vol * m.gain, true);
            self.music = Some(m);
        }
        let fading = std::mem::take(&mut self.fading);
        for mut f in fading {
            f.vol -= step;
            if f.vol <= 0.0 {
                self.drop_track(&f);
            } else {
                self.set_vol(f.id, f.vol * f.gain, true);
                self.fading.push(f);
            }
        }
    }
}

thread_local! {
    static SYS: RefCell<Option<SoundSystem>> = const { RefCell::new(None) };
}

/// ゲーム全体で 1 つの音の係を使う（初めて使うときに作る）
pub fn with<R>(f: impl FnOnce(&mut SoundSystem) -> R) -> R {
    SYS.with(|s| {
        let mut b = s.borrow_mut();
        f(b.get_or_insert_with(SoundSystem::new))
    })
}

/// 設定の音量を入れる
pub fn apply(cfg: &Val) {
    with(|s| s.apply(cfg));
}
/// 効果音を 1 回
pub fn sfx(name: &str, volume: f64) {
    with(|s| s.sfx(name, volume));
}
/// 毎フレーム
pub fn update(dt: f64) {
    with(|s| s.update(dt));
}
/// 場面の曲
pub fn set_bgm(want: Option<(String, f64)>) {
    with(|s| s.set_bgm(want));
}
/// ムービーの曲
pub fn set_override(want: Option<(String, f64)>) {
    with(|s| s.set_override(want));
}
/// 繰り返す効果音の大きさ
pub fn loop_sound(name: &str, volume: f64) {
    with(|s| s.loop_sound(name, volume));
}
/// 繰り返す効果音を全部、フェードして止める
pub fn fade_loops() {
    with(|s| s.fade_loops());
}
/// 繰り返す効果音を全部すぐに止める
pub fn stop_loops() {
    with(|s| s.stop_loops());
}

/// 音の出る機器 1 つ（[`sound_sources`] に渡す）
pub struct Emitter<'a> {
    /// (構築物の ID, ボクセルの番号)
    pub key: (String, usize),
    /// 機器の場所（ワールド）
    pub pos: [f64; 3],
    pub state: &'a Dict,
}

/// アクチュエーターが動いている途中か
pub fn actuator_busy(st: &Dict) -> bool {
    (st.f("ext_target", 0.0) - st.f("ext", 0.0)).abs() > 1e-4 || (st.f("angle_target", 0.0) - st.f("angle", 0.0)).abs() > 1e-3
}

/// 近くで燃えている推進機・動いているアクチュエーター・ジェットパックの音の大きさ（距離で小さく）。
/// 点火した推進機は sfx("ignite") で「ボッ」。devices：目から 150 m 以内の構築物の機器（呼ぶ側が集める）。
/// jet_thrust：ジェットパックで飛んでいるときの推力（飛んでいなければ None）。
/// 戻り値（{ループの名前: 大きさ}, 燃えている推進機の組）。ループの大きさは [`loop_sound`] に渡す
pub fn sound_sources<'a>(eye: [f64; 3], devices: impl IntoIterator<Item = Emitter<'a>>, jet_thrust: Option<[f64; 3]>,
                         prev_lit: &HashSet<(String, usize)>, sfx: &mut dyn FnMut(&str, f64))
                         -> (IndexMap<&'static str, f64>, HashSet<(String, usize)>) {
    let (mut thr, mut mot, mut jet) = (0.0f64, 0.0f64, 0.0f64);
    let mut lit = HashSet::new();
    let dist = |p: [f64; 3]| ((p[0] - eye[0]).powi(2) + (p[1] - eye[1]).powi(2) + (p[2] - eye[2]).powi(2)).sqrt();
    for d in devices {
        let st = d.state;
        if st.contains_key("firing") || st.contains_key("lit") {
            let f = st.f("firing", 0.0);
            if f > 0.01 || st.b("lit", false) {
                let att = 1.0 / (1.0 + (dist(d.pos) / 12.0).powi(2));
                thr += f.max(0.15) * att * 0.5;
                if !prev_lit.contains(&d.key) {
                    sfx("ignite", (att * 1.5).min(1.0));
                }
                lit.insert(d.key);
            }
        } else if st.contains_key("angle_target") && actuator_busy(st) {
            mot += 0.7 / (1.0 + (dist(d.pos) / 8.0).powi(2));
        }
    }
    if let Some(t) = jet_thrust {
        if (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt() > 0.05 {
            jet = JET_VOLUME;
        }
    }
    let mut out = IndexMap::new();
    out.insert("thruster_loop", thr.min(1.0));
    out.insert("motor_loop", mot.min(1.0));
    out.insert("jetpack_loop", jet.min(1.0));
    (out, lit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    /// ジェットパックの音は少しずつ大きく・小さくなる。ほかの繰り返す音はすぐに変わる
    #[test]
    fn jetpack_fades() {
        let fade = loop_fade("jetpack_loop");
        let mut l = Loop { on: true, vol: JET_VOLUME, ..Default::default() };
        let mut last = 0.0;
        for _ in 0..60 {
            let v = l.step(fade, 1.0 / 60.0);
            assert!(v >= last && v - last < JET_VOLUME * 0.12, "急に大きくなった：{last} → {v}");
            last = v;
        }
        assert!((last - JET_VOLUME).abs() < 1e-9);
        l.on = false;
        for _ in 0..60 {
            let v = l.step(fade, 1.0 / 60.0);
            assert!(v <= last && last - v < JET_VOLUME * 0.12, "急に小さくなった：{last} → {v}");
            last = v;
        }
        assert_eq!(last, 0.0);
        let mut t = Loop { on: true, vol: 0.5, ..Default::default() };
        assert_eq!(t.step(loop_fade("thruster_loop"), 1.0 / 60.0), 0.5);
    }
    #[test]
    fn volumes_and_sources() {
        assert!((volume_of(&json!({"audio": {"bgm": 50}}), "bgm", 60.0) - 0.5).abs() < 1e-9);
        assert!((volume_of(&json!({}), "sfx", 80.0) - 0.8).abs() < 1e-9);
        let st = json!({"firing": 1.0}).as_object().unwrap().clone();
        let mut fired = vec![];
        let (out, lit) = sound_sources([0.0; 3], vec![Emitter { key: ("c".into(), 3), pos: [0.0; 3], state: &st }], None, &HashSet::new(),
                                       &mut |n, v| fired.push((n.to_string(), v)));
        assert!(out["thruster_loop"] > 0.4);
        assert!(lit.contains(&("c".to_string(), 3)));
        assert_eq!(fired.len(), 1);
    }
}
