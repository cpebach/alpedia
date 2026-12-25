//! docs/ストーリー台本.md を、物語の MOD の台本（`mods::story::script`）から作り直す。
//! `alpedia-tools make-story-doc [--out <フォルダ>]`（既定はリポジトリの docs/）

use crate::mods::story::script::{script, Line, SYS};

/// 目標 ID → 済む条件の説明
const COND: &[(&str, &str)] = &[
    ("look", "見ている向き（水平）の変化の合計が 150° 以上"), ("walk", "救難ビーコンから 3.6 m 以内"),
    ("beacon", "ビーコンのコンピューターが動いている"), ("sakura", "サクラに話しかけた（E）"),
    ("rocks", "谷に幅 1 m・高さ 1.9 m の通り道がある（または谷を抜けた）"), ("dig", "谷で地面を 3 回掘った"),
    ("ledge", "段差の 3 m 先まで行った"), ("valve", "電源のバルブが開いている"), ("engine", "発電用の推進機 2 つが燃えている"),
    ("lights", "電源の発電が 0 より大きい（基地の明かりが点く）"), ("terminal", "明かりの点いた後に本館の端末を E"),
    ("door", "「待つ」ブロックのある手順で動かしている間に、扉が 2 回開いて閉じた"),
    ("trips", "同じく、クレーンが 180° と 0° を 3 往復した（最後に風で荷物が落ちる）"),
    ("model", "お手本の装置から 4.5 m 以内"), ("rod", "課題のプログラムで棒が 5 秒続けて ±5° 以内"),
    ("console", "ドローンの操縦台に座っている"), ("ring", "ドローンの重心が光る輪の中"),
    ("ore", "採掘場（灰色）で 3 回掘った"), ("sulfur", "採掘場（黄色）で 3 回掘った"),
    ("load", "精錬機を E（持ち物の鉱石・硫黄鉱石を入れる）。すぐ後にキンギのドローンが配管を切りに来る"),
    ("pipe", "切られた所に配管がある"), ("fuel", "工場のタンクに燃料 80 以上"), ("parts", "加工機に機械部品 4 つ以上"),
    ("gate", "遮断機のモーターが 90° 前後"), ("ride", "ホバーバイクに座っている（黒いドローンが追ってくる）"),
    ("reach", "ルミナス号から 14 m 以内"), ("hull", "外壁の穴が全部ふさがっている"), ("thrusters", "下の四隅に推進機"),
    ("hose", "給油車の配管の口から給油口まで、光る枠 2 つに配管"), ("couple", "給油口（アクチュエーター）が結合している"),
    ("fuel_ship", "船の燃料タンク 9 つが全部 790 以上（給油車の燃料ポンプで送る。給油口を通る）"), ("launch", "航法コンピューターが moon.py で動いている"),
    ("seat", "ルミナス号の操縦席に座っている"), ("land", "月の発着場の上 2 m 以内・速さ 0.4 m/s 未満"),
    ("mikaga", "ミカガに話しかけた"), ("record", "ミカガに会った後、机の横の端末（ポッドの記録）を E"), ("kensu", "ケンスに話しかけた（ミサイルが来はじめる）"),
    ("intercept_prog", "迎撃の制御が「いちばん近いミサイルへの矢印」に向けて撃つプログラムで動いている"),
    ("intercept", "迎撃砲塔でミサイルを 12 発撃ち落とした"), ("takeoff", "ツバメ（第11章のあと迎撃艦の甲板で座っている）が 20 m 離れた"),
    ("arrive", "アマツの甲板の上・高さ 7 m 未満・4 m/s 未満・人型"),
    ("robot_walk", "甲板に降りた所から 25 m 動いた（キンギがミサイルを撃ちはじめる）"), ("dodge", "ミサイルを 8 発かわした（当たらずに爆発・時間切れ）"),
    ("clash", "キンギのロボットから 9 m 以内に合わせて 2 秒（済むと一騎打ちのムービー）"),
    ("choice", "ネムリの前で「撃つ／話す」を選んだ（どちらでもトワは撃たない。選んだ方は flags.choice に残る）"), ("modules", "作業台の四隅に推進モジュール"),
    ("thrust", "4 基が燃えていて、バルブがどれも 0.6 以上・差 0.05 以内"),
    ("navi", "再加速の航法が、看板の地点から 10 m 以内の「地点への矢印」で動いている"), ("rise", "上の 3 つが済んでから 12 秒（途中でキンギが倒れ、ドナチが代わる）"),
    ("talk3", "広場のみんなのうち 3 人に話しかけた"), ("photo", "カメラモードで「写真を保存」した（みんなはカメラの方を向いて手をふる）"),
    ("embark", "発射台の乗り口を E（話して写真を撮るまでは乗れない）。座ると 5 秒のカウントダウン"),
    ("orbit", "まっすぐ上へ 4 秒 → 24 秒で水平に倒しながら軌道の速さへ（13 秒でブースター分離）→ 高さ 150 m の円い軌道"),
];

fn cond(g: &str) -> &'static str {
    COND.iter().find(|(k, _)| *k == g).map_or("", |x| x.1)
}

fn lines<'a>(xs: impl IntoIterator<Item = &'a Line>) -> String {
    xs.into_iter()
        .map(|(w, t)| if w != SYS { format!("- {w}「{t}」") } else { format!("- （{t}）") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 台本の文書の中身
pub fn render() -> String {
    let s = script();
    let mt = |m: &String| s.movies.get(m).cloned().unwrap_or_default();
    let mut out: Vec<String> = [
        "# シナリオ台本：ストーリー vol.1", "",
        "シナリオモード（MOD「story」）の物語と、章ごとの目標・判定・セリフ・ムービーの一覧。",
        "ゲームの中身は `dev/mods/story`（ムービーと曲）と `dev/src/mods/story`（台本は `script.json`、判定は `addon.rs`）にあり、この文書は",
        "`alpedia-tools make-story-doc` で script.json から作っている。台本を直したら作り直し、`dev/tests/story_play.rs` で最後まで進めるか確かめる。",
        "", "## 始め方", "",
        "メニューの「ストーリー」で始める（「詳しく設定して作る…」→「MOD を選ぶ…」で「シナリオモード（ストーリー vol.1）」を入れて作ってもよい。必要な MOD は一緒に入る）。初めて起動したときは `scenario` ができる。",
        "", "## あらすじ", "",
    ]
    .iter()
    .map(|x| x.to_string())
    .collect();
    out.push(s.doc.split("\n\n").nth(1).unwrap_or("").trim().to_string());
    out.extend(["", "## ムービー", "", "| 名前（mods/story/movies/） | 章 |", "|---|---|"].map(String::from));
    for (k, v) in &s.movies {
        out.push(format!("| `{k}.mp4` | {v} |"));
    }
    out.extend(["", "## 章と目標", ""].map(String::from));
    for c in &s.chapters {
        out.extend([format!("### {}（`{}`）", c.title, c.id), String::new(), format!("場所：{}", c.place), String::new()]);
        if !c.movie_in.is_empty() {
            out.push(format!("始めのムービー：{}", c.movie_in.iter().map(mt).collect::<Vec<_>>().join("、")));
            out.push(String::new());
        }
        out.push("| 目標 ID | 表示 | 済む条件 | 目印 |".into());
        out.push("|---|---|---|---|".into());
        for g in &c.goals {
            out.push(format!("| `{}` | {} | {} | {} |", g.id, g.text, cond(&g.id), g.mark.as_deref().filter(|m| !m.is_empty()).unwrap_or("―")));
        }
        if !c.intro.is_empty() {
            out.extend([String::new(), "始め：".into(), lines(&c.intro)]);
        }
        if !c.hints.is_empty() {
            out.extend([String::new(), "ヒント（75 秒済まないとき）：".into(), lines(c.hints.values())]);
        }
        if !c.events.is_empty() {
            out.extend([String::new(), "出来事：".into(), lines(c.events.values())]);
        }
        if !c.event_movies.is_empty() {
            let parts: Vec<String> = c
                .event_movies
                .iter()
                .map(|(k, v)| format!("{k} → {}", v.iter().map(mt).collect::<Vec<_>>().join("、")))
                .collect();
            out.extend([String::new(), format!("出来事のムービー：{}", parts.join("、"))]);
        }
        if c.id == "port" {
            out.extend([String::new(), "ポッドの記録（端末を E）：".into(), lines(&s.record_lines)]);
        }
        if c.id == "robot" {
            out.extend([String::new(), format!("選ぶ（組みついてムービーのあと）：{}", s.choice.title)]);
            for (k, label, ls) in &s.choice.options {
                out.push(format!("- 「{label}」（`{k}`）"));
                out.push(format!("  {}", lines(ls).replace('\n', "\n  ")));
            }
        }
        out.extend([String::new(), "終わり：".into(), lines(&c.outro)]);
        if !c.movie_out.is_empty() {
            out.extend([String::new(), format!("終わりのムービー：{}", c.movie_out.iter().map(mt).collect::<Vec<_>>().join("、"))]);
        }
        out.push(String::new());
    }
    out.extend(["## エピローグで話しかけたとき", ""].map(String::from));
    out.extend(s.depart_lines.values().map(|v| format!("- {v}")));
    out.push(String::new());
    out.extend(["## エンドロール（低い軌道に乗ったら）", "", "それから："].map(String::from));
    out.extend(s.credits_after.iter().map(|(w, t)| format!("- {w}：{t}")));
    out.extend([String::new(), "制作：".into()]);
    out.extend(s.credits_staff.iter().map(|(r, n)| format!("- {r}：{n}")));
    out.extend([String::new(), "お世話になったもの（`mods/story/credits/<名前>.png` があればロゴの絵を出す）：".into()]);
    out.extend(s.credits_thanks.iter().map(|(k, n, t)| format!("- {n}（`{k}.png`）：{t}")));
    out.extend(["", "最後にタイトル（Alpedia・ストーリー vol.1）を出して、ワールドの選択（メニュー）へ戻る。", ""].map(String::from));
    out.extend(["## クリアのあと", "", "目標の欄：", ""].map(String::from));
    out.extend(s.free_play.iter().map(|x| format!("- {x}")));
    out.push(String::new());
    out.join("\n")
}

/// 道具の入り口
pub fn run(args: &[String]) -> Result<(), String> {
    let dir = match super::out_dir(args)? {
        Some(d) => d,
        None => crate::util::paths::root().parent().map(|p| p.join("docs")).ok_or("docs のフォルダがわかりません")?,
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join("ストーリー台本.md");
    std::fs::write(&p, render()).map_err(|e| format!("{}: {e}", p.display()))?;
    println!("書き出し: {}", p.display());
    Ok(())
}
