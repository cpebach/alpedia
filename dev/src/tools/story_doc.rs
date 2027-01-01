//! docs/ストーリー台本.md（vol.1）と docs/ストーリー台本 vol2.md・vol3.md を、物語の MOD の台本（script.json）から作り直す。
//! `alpedia-tools make-story-doc [--out <フォルダ>]`（既定はリポジトリの docs/）

use crate::mods::story::flow::{Book, BOOKS};
use crate::mods::story::script::{Line, SYS};

/// 目標 ID → 済む条件の説明（vol.1）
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

/// 同じく vol.2（書いていない物は「その人・物に話しかけた」）
const COND2: &[(&str, &str)] = &[
    ("radio", "通信機のコンピューターが動いている"), ("rivets", "廃船の赤い留め具 6 つが無い（ほかを外すと元に戻る）"),
    ("valve", "発電所のバルブが開いている"), ("engine", "発電用の推進機 2 つが燃えている（都の灯りが点く）"),
    ("ice", "氷の採掘場で 3 回掘った"), ("melt", "点火して氷を 3 回掘ったあとに、溶解炉を E"),
    ("ride", "キンギの運搬車に座っている"), ("reach", "墜落した艦から 16 m 以内"), ("hatch", "扉の赤いがれき 4 つが無い（ほかを外すと元に戻る）"),
    ("rain", "雨の都の端末で、納得する答えを選んだ"), ("storm", "嵐の都の端末で、納得する答えを選んだ"), ("sunny", "晴れの都の端末で、納得する答えを選んだ"),
    ("hull", "旗艦の穴 6 つがふさがっている"), ("modules", "旗艦の艦尾に推進モジュール 4 つ"), ("boot", "穴とモジュールが済んで、旗艦のコンピューターが動いている"),
    ("prog", "砲台の制御が「いちばん近いミサイル」へ向けて撃つプログラムで動いている"), ("shots", "砲台でミサイルを 10 発撃ち落とした"),
    ("clamps", "反乱旗艦の赤い留め具 8 つが無い（ほかを外すと元に戻る）"), ("captain", "留め具を外したあとに、艦外電話で艦長と話した"),
    ("records", "保管庫の記録を 3 つとも読んだ"), ("decide", "「撃つ／話す」を選んだ（どちらでもオミクとは別れる。選んだ方は flags.decide に残る）"),
    ("crew", "仲間の 3 人と話した"), ("podium", "3 人と話したあとに、演壇を E"), ("speech", "最初の一言を選んだ（どれでもよい）"),
    ("scope", "望遠鏡を E"), ("order", "望遠鏡をのぞき 3 人と話したあとに、命令書を E"),
];

/// 同じく vol.3（書いていない物は「その人・物に話しかけた」）
const COND3: &[(&str, &str)] = &[
    ("guests", "来賓の卓を 3 つとも E"), ("shelf", "来賓の話を聞いたあとに、本棚で正しい続きを選んだ"), ("ledger", "本棚が開いたあとに、帳面を E"),
    ("ride", "乗り物（第1章はホバーカー、第6章はロボット）の席に座っている"), ("gates", "光る輪 5 つを順にくぐった（ミサイルが追ってくる。当たっても止まらない）"),
    ("reach", "輪を全部くぐって、工房の入口から 17 m 以内"), ("parts", "ポッドの残骸を 3 か所とも E（済むと爆薬の 80 秒が始まる）"),
    ("bombs", "赤い爆薬 5 つが無い（時間切れなら不発で、5 つとも付き直す）"), ("order", "爆薬を外したあとに、発注書を E"), ("siyama", "シヤマと話した（第2章は発注書を読んだあと）"),
    ("q1", "証言台で、進む答えを選んだ"), ("q2", "証言台で、進む答えを選んだ"), ("q3", "証言台で、進む答えを選んだ"), ("box", "3 つの問いに答えたあとに、記録箱を E"),
    ("tani", "議員の席で、納得する答えを選んだ"), ("hama", "議員の席で、納得する答えを選んだ"), ("ishi", "議員の席で、納得する答えを選んだ"),
    ("vote", "議員 3 人・ケンスと話したあとに、投票台を E"), ("helm", "アルテミスの操舵席に座っている"),
    ("scan", "先頭の艦の 55 m 以内で、艦の方（20° 以内）を合わせて 4 秒見た（それまで主砲は撃てない）"), ("sink", "無人の艦を、第5章は 8 隻・第8章は 12 隻沈めた"),
    ("drones", "無人機を 10 機落とした（使節船の残りが 0 になっても、60 % から続く）"), ("copy", "黒い機体を止めた"),
    ("father1", "当主の椅子で、進む答えを選んだ"), ("father2", "当主の椅子で、進む答えを選んだ"), ("father3", "当主の椅子で、進む答えを選んだ"),
    ("clock", "3 回話したあとに、時計台を E"), ("relay", "時計台を開けたあとに、中継塔の赤い留め具 6 つを外した（ほかを外すと元に戻る）"),
    ("shield", "盾の発生器 4 つを壊した（艦首砲は、赤い線が出て 2.6 秒あとに撃ってくる）"), ("guns", "背の砲台 6 つを壊した"), ("cores", "冷却柱 4 本を壊した"),
    ("escape", "25 秒以内に光る輪に着いた（間に合わなければ、時間がもう一度始まる）"), ("friends", "ケンス・ダバイ・ドナチと話した"),
    ("ev1", "正しい証拠を出した"), ("ev2", "正しい証拠を出した"), ("ev3", "正しい証拠を出した"), ("name", "読み方を選んだ（どれでもよい）"), ("final", "名簿を読んだあとに、投票台を E"),
];

fn cond(book: &Book, g: &str) -> &'static str {
    if book.id != "story" {
        let c = if book.id == "story2" { COND2 } else { COND3 };
        return c.iter().find(|(k, _)| *k == g).map_or("話しかけた（E）", |x| x.1);
    }
    COND.iter().find(|(k, _)| *k == g).map_or("", |x| x.1)
}

fn lines<'a>(xs: impl IntoIterator<Item = &'a Line>) -> String {
    xs.into_iter()
        .map(|(w, t)| if w != SYS { format!("- {w}「{t}」") } else { format!("- （{t}）") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 台本の文書の中身
pub fn render(book: &Book) -> String {
    let s = (book.script)();
    let (id, title) = (book.id, book.title);
    let mt = |m: &String| s.movies.get(m).cloned().unwrap_or_default();
    let mut out: Vec<String> = [
        format!("# シナリオ台本：{title}"), String::new(),
        format!("シナリオモード（MOD「{id}」）の物語と、章ごとの目標・判定・セリフ・ムービーの一覧。"),
        format!("ゲームの中身は `dev/mods/{id}`（ムービーなど）と `dev/src/mods/{id}`（台本は `script.json`、判定は `addon.rs`）にあり、この文書は"),
        format!("`alpedia-tools make-story-doc` で script.json から作っている。台本を直したら作り直し、`dev/tests/{id}_play.rs` で最後まで進めるか確かめる。"),
        String::new(), "## 始め方".into(), String::new(),
        format!("メニューの「ストーリー」で始める（「詳しく設定して作る…」→「MOD を選ぶ…」で「シナリオモード（{title}）」を入れて作ってもよい。必要な MOD は一緒に入る）。{}",
                if id == "story" { "初めて起動したときは `scenario` ができる。" } else { "" }),
        String::new(), "## あらすじ".into(), String::new(),
    ]
    .into_iter()
    .collect();
    out.push(s.doc.split("\n\n").nth(1).unwrap_or("").trim().to_string());
    out.extend([String::new(), "## ムービー".into(), String::new(), format!("| 名前（mods/{id}/movies/） | 章 |"), "|---|---|".into()]);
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
            out.push(format!("| `{}` | {} | {} | {} |", g.id, g.text, cond(book, &g.id), g.mark.as_deref().filter(|m| !m.is_empty()).unwrap_or("―")));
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
        if let Some(t) = s.talk.get(&c.id).filter(|t| !t.is_empty()) {
            out.extend([String::new(), "話しかけた・触れたとき：".into()]);
            for (k, t) in t {
                out.push(format!("- `{k}`"));
                let mut put = |label: &str, ls: &[Line]| out.push(format!("  - {label}\n    {}", lines(ls).replace('\n', "\n    ")));
                if let Some(w) = &t.wait {
                    put("まだ早いとき", std::slice::from_ref(w));
                }
                put("初めて", &t.first);
                put("2 回目から", std::slice::from_ref(&t.again));
            }
        }
        // 選ぶ欄（目標と同じ名前。第8章だけは「決める」）
        for (k, ch) in s.choices.iter().filter(|(k, _)| k.as_str() == c.id || c.goals.iter().any(|g| &g.id == *k)) {
            out.extend([String::new(), format!("選ぶ（`{k}`）：{}　{}", ch.title, ch.ask)]);
            for (o, label, ls) in &ch.options {
                out.push(format!("- 「{label}」（`{o}`{}）", if ch.ok.is_empty() || &ch.ok == o { "。進む" } else { "。やり直し" }));
                out.push(format!("  {}", lines(ls).replace('\n', "\n  ")));
            }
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
    if !s.depart_lines.is_empty() {
        out.extend(["## エピローグで話しかけたとき", ""].map(String::from));
        out.extend(s.depart_lines.values().map(|v| format!("- {v}")));
        out.push(String::new());
    }
    out.extend([if id == "story" { "## エンドロール（低い軌道に乗ったら）" } else { "## エンドロール" }, "", "それから："].map(String::from));
    out.extend(s.credits_after.iter().map(|(w, t)| format!("- {w}：{t}")));
    out.extend([String::new(), "制作：".into()]);
    out.extend(s.credits_staff.iter().map(|(r, n)| format!("- {r}：{n}")));
    out.extend([String::new(), "お世話になったもの（`mods/story/credits/<名前>.png` があればロゴの絵を出す）：".into()]);
    out.extend(s.credits_thanks.iter().map(|(k, n, t)| format!("- {n}（`{k}.png`）：{t}")));
    out.extend([String::new(), format!("最後にタイトル（Alpedia・{title}）を出{}。", if id == "story" { "して、ワールドの選択（メニュー）へ戻る" } else { "す" }), String::new()]);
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
    for (book, file) in BOOKS.iter().zip(["ストーリー台本.md", "ストーリー台本 vol2.md", "ストーリー台本 vol3.md"]) {
        let p = dir.join(file);
        std::fs::write(&p, render(book)).map_err(|e| format!("{}: {e}", p.display()))?;
        println!("書き出し: {}", p.display());
    }
    Ok(())
}
