//! 年表と地名（docs/都市と交通の生成アルゴリズム.md の 8 章）。町のできた理由から名前の終わりを決め、起きたことを年の順に残す。
//!
//! ゲームの中に暦は無いので、年は「今から何年前」で表す。線路・道路の年は、その線路・道路の id から決めるので、
//! 同じ路線の駅がある町どうしで食い違わない。

use super::history::{Hamlet, Role};
use crate::land::city::util::rng_of;

/// 町のもと：できた理由・点数・街道を通る量
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Origin {
    pub role: Role,
    pub score: f64,
    pub flow: f64,
}

impl Origin {
    pub fn of(h: &Hamlet) -> Origin {
        Origin { role: h.role, score: h.score, flow: h.flow }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Found,
    Road,
    Market,
    Fire,
    Rail,
    Port,
    Fill,
    Works,
    Grid,
    Tower,
    Bypass,
    Highway,
    Other,
}

#[derive(Clone, Debug)]
pub struct Event {
    /// 今から何年前
    pub ago: i32,
    pub kind: Kind,
    /// 相手（路線・道路の名前など）
    pub with: Option<String>,
    pub text: String,
}

impl Event {
    pub fn line(&self) -> String {
        format!("{} 年前：{}", self.ago, self.text)
    }
}

/// 町に来ている物：線路 (id, 名前)・フェリーの名前・バイパスの id・高速道路 (id, 名前)
#[derive(Clone, Debug, Default)]
pub struct Links {
    pub rails: Vec<(String, String)>,
    pub ferries: Vec<String>,
    pub bypass: Option<String>,
    pub highways: Vec<(String, String)>,
}

fn pick(key: &str, a: i32, b: i32) -> i32 {
    rng_of(&format!("chronicle|{key}")).integers(a as i64, b as i64) as i32
}

/// 路線 id が開いた年
pub fn rail_year(id: &str) -> i32 {
    pick(&format!("rail|{id}"), 62, 118)
}
fn road_year(id: &str) -> i32 {
    pick(&format!("trunk|{id}"), 12, 28)
}

/// 種類 stype の町 id の年表（古い順）。origin：地域の計画の集落でできた町だけ
pub fn of(id: &str, stype: &str, origin: Option<Origin>, links: &Links) -> Vec<Event> {
    let mut out: Vec<Event> = vec![];
    let mut add = |ago: i32, kind: Kind, with: Option<&str>, text: String| out.push(Event { ago, kind, with: with.map(String::from), text });
    let y = |k: &str, a: i32, b: i32| pick(&format!("{id}|{k}"), a, b);
    match origin {
        Some(o) => {
            // 場所の良い集落ほど古い
            let first = 380 + (320.0 * o.score.clamp(0.0, 1.5)) as i32 + y("found", 0, 90);
            let (a, b) = match o.role {
                Role::Ferry => ("川の渡し場ができる", "渡し場に橋がかかり、街道が通る"),
                Role::Fishing => ("浜に漁師の村ができる", "浜から山へ、魚を運ぶ道が通る"),
                Role::Foot => ("谷の口に村ができる", "谷の口の市へ、街道が通る"),
                Role::Farm => ("野を開いて村ができる", "村の真ん中を街道が通る"),
                Role::Mine => ("山で鉱脈が見つかる", "鉱石を運び出す道ができる"),
                Role::Hidden => ("戦に敗れた人々が、山奥に隠れ住む", "ふもとの町へ、細い山道が通る"),
                Role::Border => ("峠に、国境の関所が置かれる", "関所を通る街道が整う"),
            };
            add(first, Kind::Found, None, a.into());
            add(y("road", 230, 340), Kind::Road, None, b.into());
            if o.role == Role::Mine {
                add(y("grow", 122, 190), Kind::Works, None, "立て坑が掘られ、鉱山の町になる".into());
            } else if o.role == Role::Hidden {
                add(y("grow", 150, 220), Kind::Other, None, "社が建て直され、村の名が地図にのる".into());
            } else if o.role == Role::Border {
                add(y("grow", 180, 225), Kind::Market, None, "荷を改める間に泊まる人で、門の前に宿と店が並ぶ".into());
            } else if stype == "farm" {
                add(y("grow", 150, 220), Kind::Market, None, "水路が引かれ、畑が広がる".into());
            } else if o.flow > 0.12 {
                add(y("grow", 170, 225), Kind::Market, None, "市が立ち、宿場としてにぎわう".into());
            } else {
                add(y("grow", 150, 225), Kind::Market, None, if o.role == Role::Fishing { "船だまりができる" } else { "月に一度の市が立つ" }.into());
            }
            if o.flow > 0.12 && y("fire?", 0, 100) < 45 {
                add(y("fire", 122, 165), Kind::Fire, None, "大火で町の半分が焼け、道を広げて建て直す".into());
            }
        }
        None => {
            let (a, b, c) = match stype {
                "metro" | "works" => ("最初の工場が建つ", "まわりに働く人の町ができる", "工場が建て替わる"),
                "mine" => ("鉱脈の調べが始まる", "最初の坑道が開く", "櫓が今の形になる"),
                "farm" => ("野が開かれる", "水路が引かれる", "納屋とサイロが建つ"),
                "port" => ("船だまりができる", "桟橋がかかる", "クレーンが据えられる"),
                "industrial" => ("町のはずれに工場が建つ", "倉庫が並ぶ", "タンクが増える"),
                "residential" => ("町のはずれの畑が売られる", "団地が建つ", "空き地が無くなる"),
                "cliff" => ("崖の棚に、人が隠れ住む", "崖を下りる階段ができる", "家が崖いっぱいに広がる"),
                "under" => ("大空洞が見つかる", "地上の嵐を逃れて人が移り住む", "空洞の床に市が立つ"),
                "orbit" => ("最初の区画が打ち上がる", "人が住み始める", "桟橋が増える"),
                _ => ("最初の家が建つ", "人が集まり、市が立つ", "今の大きさになる"),
            };
            let first = match stype {
                "orbit" => y("found", 60, 90),
                "residential" => y("found", 55, 75),
                _ => y("found", 125, 190),
            };
            // 駅は町ができてから開く
            let first = links.rails.iter().map(|x| rail_year(&x.0) + 4).fold(first, i32::max);
            add(first, Kind::Found, None, a.into());
            add(y("second", 38, 54), Kind::Other, None, b.into());
            add(y("third", 6, 30), Kind::Other, None, c.into());
        }
    }
    // 線路：いちばん早い路線と、いちばん新しい路線
    let mut rails: Vec<(i32, &str)> = links.rails.iter().map(|(i, n)| (rail_year(i), n.as_str())).collect();
    rails.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    rails.dedup_by(|a, b| a.1 == b.1);
    if let Some((ago, n)) = rails.first() {
        add(*ago, Kind::Rail, Some(n), format!("{n}の駅が開く"));
    }
    if let Some((ago, n)) = rails.last().filter(|_| rails.len() > 1) {
        add(*ago, Kind::Rail, Some(n), format!("{n}が乗り入れる"));
    }
    if let Some(n) = links.ferries.first() {
        add(pick(&format!("ferry|{n}"), 40, 60), Kind::Port, Some(n), format!("{n}が通い始める"));
    }
    if let Some(b) = &links.bypass {
        add(pick(&format!("trunk|{b}"), 30, 40), Kind::Bypass, None, "街を避けるバイパスが通る。中の街道は旧道になる".into());
    }
    if let Some((i, n)) = links.highways.iter().max_by_key(|x| road_year(&x.0)) {
        add(road_year(i), Kind::Highway, Some(n), format!("{n}が開通する"));
    }
    out.sort_by(|a, b| b.ago.cmp(&a.ago));
    out
}

/// 大都市・工業地帯の年表に足す出来事
pub fn of_site(id: &str, kind: &str, origin: Option<Origin>, links: &Links, dock: bool, town: Option<&super::streets::Town>) -> Vec<Event> {
    let mut v = of(id, "metro", origin, links);
    let y = |k: &str, a: i32, b: i32| pick(&format!("{id}|{k}"), a, b);
    let mut add = |ago: i32, kind: Kind, text: &str| v.push(Event { ago, kind, with: None, text: text.into() });
    match kind {
        "tokyo" => {
            add(y("grid", 50, 58), Kind::Grid, "古い町の一部が、区画整理で格子の街になる");
            add(y("tower", 41, 49), Kind::Tower, "駅前に最初の高いビルが建つ");
        }
        "newyork" => {
            add(y("grid", 125, 145), Kind::Grid, "町の外を、番号の付いた格子の通りに分けて売り出す。昔の小道だけが斜めに残る");
            add(y("tower", 64, 90), Kind::Tower, "石造りの摩天楼が高さを競う");
        }
        _ => {
            add(y("works", 52, 60), Kind::Works, "大きな区画に分け、工場を呼ぶ");
        }
    }
    if let Some(t) = town {
        for s in &t.shocks {
            let ago = (super::life::STEPS - s.t) as i32 * super::life::STEP - y("shock", 0, 20);
            add(ago, Kind::Fire, if s.war { "戦災で町の一角が焼け野原になり、格子の街と広い防火帯に造り直す" } else { "大火で町の一角が焼け、格子の街と広い防火帯に造り直す" });
        }
        if t.wall.is_some() {
            add(y("wall", 320, 380), Kind::Other, "町を城壁で囲む。出入りは門だけになる");
        }
        if t.plans.iter().any(|p| matches!(p.kind, super::streets::PlanKind::Radial(_))) {
            add(y("plan", 60, 75), Kind::Grid, "町外れの野を買い上げ、放射と輪の道の学園都市を造る");
        }
        if t.lots.iter().filter(|l| l.life.state == super::life::State::Ruin).count() > 20 {
            add(y("fade", 20, 40), Kind::Other, "仕事が減り、町外れから空き家が増える");
        }
    }
    if dock {
        add(y("fill", 41, 51), Kind::Fill, "岸壁を築き、大きな船が着くようになる");
    }
    v.sort_by(|a, b| b.ago.cmp(&a.ago));
    v
}

/// 地図に出す行：始まりと、近ごろの 3 つ
pub fn lines(v: &[Event]) -> Vec<String> {
    let skip = v.len().saturating_sub(3).max(1);
    v.iter().take(1).chain(v.iter().skip(skip)).map(Event::line).collect()
}

/// 名前の終わり：できた理由から
pub fn suffix(o: Origin) -> &'static str {
    match o.role {
        Role::Ferry if o.flow > 0.05 => "橋",
        Role::Ferry => "渡",
        Role::Fishing => "浦",
        Role::Foot => "口",
        Role::Farm if o.flow > 0.05 => "宿",
        Role::Farm => "村",
        Role::Mine => "鉱山",
        Role::Hidden => "郷",
        Role::Border => "関",
    }
}

/// 街道の名前の元：町の名前から、できた理由の終わりを取る
pub fn stem(name: &str) -> String {
    let n = crate::land::city::cities::base_name(name);
    for s in ["工業地帯", "住宅地", "農場", "鉱山", "橋", "渡", "浦", "口", "宿", "村", "港", "郷", "関"] {
        if let Some(x) = n.strip_suffix(s).filter(|x| x.chars().count() > 1) {
            return x.into();
        }
    }
    n
}
