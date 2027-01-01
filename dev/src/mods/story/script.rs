//! シナリオ「ストーリー vol.1」の台本：章・目標・セリフ・ムービー。
//!
//! 台本の中身（文）は `script.json`に置き、ここで型に読み替える。
//! 目標の判定は addon.rs の `check`、場所（目印）は `StoryAddon::where_`。

use std::sync::LazyLock;

use indexmap::IndexMap;

use crate::util::Val;

/// セリフ 1 つ（話す人, 文）
pub type Line = (String, String);

/// 目標（ID, 表示, 目印のキー）
#[derive(Clone, Debug)]
pub struct Goal {
    pub id: String,
    pub text: String,
    pub mark: Option<String>,
}

/// 章
#[derive(Clone, Debug, Default)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub place: String,
    pub intro: Vec<Line>,
    pub goals: Vec<Goal>,
    /// 目標の ID → ヒントのセリフ（75 秒済まないとき）
    pub hints: IndexMap<String, Line>,
    pub outro: Vec<Line>,
    pub movie_in: Vec<String>,
    pub movie_out: Vec<String>,
    /// 一度だけのセリフ
    pub events: IndexMap<String, Line>,
    pub event_movies: IndexMap<String, Vec<String>>,
}

/// 話しかけたときのセリフ：初めて・まだ早いとき（あれば）・二度目から
#[derive(Clone, Debug, Default)]
pub struct Talk {
    pub first: Vec<Line>,
    pub wait: Option<Line>,
    pub again: Line,
}

/// 選ぶ欄
#[derive(Clone, Debug, Default)]
pub struct Choice {
    pub title: String,
    /// 問いかけ（題の下の小さい文字）
    pub ask: String,
    /// 正しい答えのキー（空ならどれでもよい）
    pub ok: String,
    /// (キー, 表示, セリフ)
    pub options: Vec<(String, String, Vec<Line>)>,
}

/// 台本の全部
pub struct Script {
    /// script.py の説明の文（あらすじ）
    pub doc: String,
    pub radio: Vec<String>,
    pub chapters: Vec<Chapter>,
    pub chapter_ids: Vec<String>,
    pub record_lines: Vec<Line>,
    pub choice: Choice,
    /// 選ぶ欄の一覧（名前 → 欄。vol.2）
    pub choices: IndexMap<String, Choice>,
    /// 章の id → 話す相手・触れる物 → セリフ（vol.2）
    pub talk: IndexMap<String, IndexMap<String, Talk>>,
    pub depart_lines: IndexMap<String, String>,
    pub credits_after: Vec<Line>,
    pub credits_staff: Vec<Line>,
    /// (ロゴの名前, 表示名, ひとこと)
    pub credits_thanks: Vec<(String, String, String)>,
    pub free_play: Vec<String>,
    /// 章の id → (曲の ID, 始める秒)
    pub bgm_chapters: IndexMap<String, (String, f64)>,
    pub bgm_credits: (String, f64),
    pub bgm_movies: IndexMap<String, (String, f64)>,
    /// ムービーの名前 → 題名
    pub movies: IndexMap<String, String>,
}

/// システム（ナレーション）の話し手
pub const SYS: &str = "システム";
pub const MIKAGA: &str = "ミカガ";
pub const SAKURA: &str = "サクラ";
pub const TOWA: &str = "トワ";
pub const KINGI: &str = "キンギ";
pub const KENSU: &str = "ケンス";
pub const DONACHI: &str = "ドナチ";

fn s(v: &Val) -> String {
    v.as_str().unwrap_or("").to_string()
}
fn line(v: &Val) -> Line {
    (s(&v[0]), s(&v[1]))
}
fn lines(v: &Val) -> Vec<Line> {
    v.as_array().map(|a| a.iter().map(line).collect()).unwrap_or_default()
}
fn strs(v: &Val) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default()
}
fn track(v: &Val) -> (String, f64) {
    (s(&v[0]), v[1].as_f64().unwrap_or(0.0))
}
fn tracks(v: &Val) -> IndexMap<String, (String, f64)> {
    v.as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), track(x))).collect()).unwrap_or_default()
}

fn choice(v: &Val) -> Choice {
    Choice {
        title: s(&v["title"]),
        ask: v["ask"].as_str().unwrap_or("どうする？").to_string(),
        ok: s(&v["ok"]),
        options: v["options"].as_array().map(|a| a.iter().map(|o| (s(&o[0]), s(&o[1]), lines(&o[2]))).collect()).unwrap_or_default(),
    }
}
fn map_of<T>(v: &Val, f: impl Fn(&Val) -> T) -> IndexMap<String, T> {
    v.as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), f(x))).collect()).unwrap_or_default()
}

/// 台本の JSON を型に読み替える（vol.2 の台本も同じ形）
pub fn parse(text: &str) -> Script {
    let v: Val = serde_json::from_str(text).expect("script.json の形が違います");
    let chapters: Vec<Chapter> = v["CHAPTERS"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| Chapter {
                    id: s(&c["id"]),
                    title: s(&c["title"]),
                    place: s(&c["place"]),
                    intro: lines(&c["intro"]),
                    goals: c["goals"]
                        .as_array()
                        .map(|g| g.iter().map(|g| Goal { id: s(&g[0]), text: s(&g[1]), mark: g[2].as_str().map(String::from) }).collect())
                        .unwrap_or_default(),
                    hints: c["hints"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), line(x))).collect()).unwrap_or_default(),
                    outro: lines(&c["outro"]),
                    movie_in: strs(&c["movie_in"]),
                    movie_out: strs(&c["movie_out"]),
                    events: c["events"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), line(x))).collect()).unwrap_or_default(),
                    event_movies: c["event_movies"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), strs(x))).collect()).unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    let chapter_ids = chapters.iter().map(|c| c.id.clone()).collect();
    Script {
        doc: s(&v["doc"]),
        radio: strs(&v["RADIO"]),
        chapters,
        chapter_ids,
        record_lines: lines(&v["RECORD_LINES"]),
        choice: choice(&v["CHOICE"]),
        choices: map_of(&v["CHOICES"], choice),
        talk: map_of(&v["TALK"], |c| {
            map_of(c, |t| Talk { first: lines(&t["first"]), wait: t["wait"].is_array().then(|| line(&t["wait"])), again: line(&t["again"]) })
        }),
        depart_lines: v["DEPART_LINES"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), s(x))).collect()).unwrap_or_default(),
        credits_after: lines(&v["CREDITS_AFTER"]),
        credits_staff: lines(&v["CREDITS_STAFF"]),
        credits_thanks: v["CREDITS_THANKS"].as_array().map(|a| a.iter().map(|t| (s(&t[0]), s(&t[1]), s(&t[2]))).collect()).unwrap_or_default(),
        free_play: strs(&v["FREE_PLAY"]),
        bgm_chapters: tracks(&v["BGM"]["chapters"]),
        bgm_credits: track(&v["BGM"]["credits"]),
        bgm_movies: tracks(&v["BGM"]["movies"]),
        movies: v["MOVIES"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), s(x))).collect()).unwrap_or_default(),
    }
}

/// 台本（初めて使うときに読む）
pub static SCRIPT: LazyLock<Script> = LazyLock::new(|| parse(include_str!("script.json")));

/// 台本
pub fn script() -> &'static Script {
    &SCRIPT
}

/// 章の番号（無ければ None）
pub fn idx(cid: &str) -> Option<usize> {
    SCRIPT.chapter_ids.iter().position(|c| c == cid)
}

/// 章の番号（必ずある章。無ければ大きな数）
pub fn ix(cid: &str) -> usize {
    idx(cid).unwrap_or(99)
}

/// i 番の章（範囲の外なら端の章）
pub fn chapter(i: i64) -> &'static Chapter {
    let n = SCRIPT.chapters.len() as i64;
    &SCRIPT.chapters[i.clamp(0, n - 1) as usize]
}
