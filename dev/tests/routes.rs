//! 鉄道の経路と曲線・街道との交差（X-47）

use alpedia::core::world::{self, World};
use alpedia::land::megalopolis::{build, np, plan as P, tier, trains, transit};
use alpedia::util::{v3, Val};
use serde_json::json;

type V3 = [f64; 3];

fn load(tag: &str, planet: &str, seed: Option<i64>) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_routes_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    if let Some(v) = seed {
        s.insert("seed".into(), json!(v));
    }
    s.insert("planets".into(), Val::Array(world::default_bodies(planet, false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    let w = World::load_dir("t", d.clone(), alpedia::util::config::defaults(), None).unwrap_or_else(|e| panic!("{:?}", e.errors));
    let _ = std::fs::remove_dir_all(&d);
    w
}

/// 街道 x と線路 l の交わる所：(街道の点の番号, 線路の点の番号)
fn meets(x: &[V3], l: &[V3], r: f64) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < x.len() {
        let m = l.iter().step_by(8).map(|q| v3::dot(*q, x[i])).fold(-1.0, f64::max).clamp(-1.0, 1.0).acos() * r;
        if m > 240.0 {
            i += ((m - 220.0) / 12.0).max(1.0) as usize;
            continue;
        }
        let n = v3::cross(x[i], x[i + 1]);
        for j in 0..l.len() - 1 {
            if v3::dot(l[j], x[i]) < 0.9999 {
                continue;
            }
            let k = v3::cross(l[j], l[j + 1]);
            if v3::dot(n, l[j]) * v3::dot(n, l[j + 1]) < 0.0 && v3::dot(k, x[i]) * v3::dot(k, x[i + 1]) < 0.0 {
                out.push((i, j));
            }
        }
        i += 1;
    }
    out
}

/// 線路 p の、前後 36 m の 3 点を通る円の半径：[(線路に沿った長さ, 半径)] を 10 m おきに
fn bends(p: &[v3::V3], r: f64) -> Vec<(f64, f64)> {
    let s = np::cumlen(p);
    let end = *s.last().unwrap();
    let at = |x: f64| {
        let i = s.partition_point(|q| *q <= x).clamp(1, s.len() - 1);
        v3::scl(v3::unit(np::lerp(p[i - 1], p[i], (x - s[i - 1]) / (s[i] - s[i - 1]))), r)
    };
    (4..((end - 36.0) / 10.0) as usize).map(|k| {
        let x = k as f64 * 10.0;
        let (a, b, c) = (at(x - 36.0), at(x), at(x + 36.0));
        let n = v3::norm(v3::cross(v3::sub(b, a), v3::sub(c, a)));
        (x, v3::dist(a, b) * v3::dist(b, c) * v3::dist(c, a) / (2.0 * n).max(1e-9))
    }).collect()
}

fn check(tag: &str, planet: &str, seed: Option<i64>) {
    let t0 = std::time::Instant::now();
    let w = load(tag, planet, seed);
    println!("[{tag}] 読み込み {:.1} 秒", t0.elapsed().as_secs_f64());
    malls_ok(tag, &w);
    let pl = &w.planets[0];
    let r = pl.radius;
    let m = w.mega().unwrap();
    let plan = m.plan().unwrap();
    // どの町にも駅がある
    let served: std::collections::HashSet<&str> = plan.lines.iter().flat_map(|l| l.stations.iter().map(|s| s.node.as_str())).collect();
    let ca = w.city().unwrap();
    let towns: Vec<_> = ca.cities.cities.iter().filter(|c| c.host == 0 && c.kind == "surface" && !c.id.contains("-metro-")).collect();
    let miss: Vec<&str> = towns.iter().filter(|c| !served.contains(format!("t:{}", c.id).as_str())).map(|c| c.name.as_str()).collect();
    println!("[{tag}] 町 {} 駅の無い町 {miss:?}", towns.len());
    assert!(miss.is_empty(), "どの町にも駅がある（無い町 {miss:?}）");
    let (mut amax, mut platform, mut nfit) = (0.0f64, 0usize, (0usize, 0usize));
    let mut tot: std::collections::BTreeMap<&str, f64> = Default::default();
    for (li, l) in plan.lines.iter().enumerate() {
        let rd = bends(&l.p, r);
        let mut v: Vec<f64> = rd.iter().map(|x| x.1).collect();
        v.sort_by(f64::total_cmp);
        let q = |f: f64| v.get((v.len() as f64 * f) as usize).copied().unwrap_or(0.0);
        let s = np::cumlen(&l.p);
        let gmax = l.p.windows(2).map(|w| (v3::norm(w[1]) - v3::norm(w[0])).abs() / v3::dist(w[0], w[1])).fold(0.0, f64::max);
        let mut runs = 0;
        for i in 0..l.kinds.len() {
            *tot.entry(l.kinds[i]).or_default() += s[i + 1] - s[i];
            runs += (l.kinds[i] == transit::BRIDGE && (i == 0 || l.kinds[i - 1] != transit::BRIDGE)) as usize;
        }
        // 最小の半径を守る（崖に沿って下る線は、崖の形で決まるので別）
        assert!(l.via || q(0.0) >= tier::of(l.tier).floor, "{} の半径 {:.0} m", l.name, q(0.0));
        assert!(q(0.0) > 40.0, "{} の半径 {:.0} m", l.name, q(0.0));
        // 横の加速度は 1.0 m/s² まで
        let tl = &m.route_tracks[li].tl;
        for e in &tl.ev {
            let trains::Ev::Run { i, d, f: trains::Run::Move(run), .. } = e else { continue };
            let mut k = 0;
            for &(_, x, v) in run {
                let s = if *d > 0 { tl.stops[*i] + x } else { tl.stops[*i] - x };
                if *d > 0 {
                    while k + 1 < rd.len() && rd[k + 1].0 <= s { k += 1 }
                } else {
                    k = rd.partition_point(|q| q.0 <= s).saturating_sub(1);
                }
                if let Some(q) = rd.get(k).filter(|q| (q.0 - s).abs() < 10.0) {
                    amax = amax.max(v * v / q.1);
                }
            }
        }
        nfit.0 += l.fit as usize;
        // 終点の分岐器の所は、平らでまっすぐ
        for i in l.sw.iter().flatten() {
            let h: Vec<f64> = l.p[*i..=i + 2].iter().map(|x| v3::norm(*x)).collect();
            let bend = np::bends_deg(&l.p[i.saturating_sub(1)..=(i + 3).min(l.p.len() - 1)]).into_iter().fold(0.0, f64::max);
            println!("[{tag}] 分岐器 {} 高さの差 {:.3} 折れ {bend:.2} 度", l.name, h[0].max(h[1]).max(h[2]) - h[0].min(h[1]).min(h[2]));
            assert!((h[0] - h[2]).abs() < 0.02 && (h[0] - h[1]).abs() < 0.02 && bend < 0.2, "{} の分岐器が平らでまっすぐ（{h:?}、{bend:.2} 度）", l.name);
        }
        // 駅のホームの所はまっすぐ
        for st in l.stations.iter().filter(|_| !l.via) {
            let m = rd.iter().filter(|q| (q.0 - st.s).abs() < 20.0).map(|q| q.1).fold(f64::MAX, f64::min);
            if l.fit && m < 1000.0 { println!("[{tag}] 駅の曲がり {} {} {:.0}/{:.0} 端 {} 半径 {m:.0} 細 {}", l.name, st.name, st.s, s.last().unwrap(), st.terminal, l.fine); }
            if l.fit { nfit.1 += (m < 1000.0) as usize } else { platform += (m < 1000.0) as usize }
        }
        println!("[{tag}] {li:3} {} 格{} {} {} {} 駅{} {:.1}km 半径 最小{:.0} 1%{:.0} 5%{:.0} 20%{:.0} 勾配{:.3} 橋{runs} 周期{:.0}", l.name, l.tier, if l.single { "単" } else { "複" }, if l.via { "崖" } else { "　" },
                 if l.fine { "細" } else { "　" }, l.stations.len(), s.last().unwrap() / 1000.0, q(0.0), q(0.01), q(0.05), q(0.2), gmax, m.route_tracks[li].tl.period);
    }
    println!("[{tag}] 横の加速度 {amax:.2} ホームの曲がった駅 {platform} 曲線に直した線 {nfit:?}");
    assert_eq!(nfit.1, 0, "曲線に直した線の駅はまっすぐ");
    let free = plan.lines.iter().filter(|l| !l.via && !l.fine).count();
    let good = plan.lines.iter().filter(|l| l.fit && !l.fine).count();
    assert!(good * 10 >= free * 6, "なだらかな土地の線は、直線と曲線の組にする（{good} / {free}）");
    assert!(amax <= 1.0, "カーブで減速する（{amax:.2}）");
    println!("[{tag}] 種類ごとの長さ {:?}", tot.iter().map(|(k, v)| format!("{k} {:.1}km", v / 1000.0)).collect::<Vec<_>>());
    let mut by: std::collections::BTreeMap<String, usize> = Default::default();
    let (mut skew, mut sta) = (0, 0);
    // 高速道路は線路を高架でまたぐ（tests/history.rs）
    for x in plan.roads.iter().filter(|x| !x.id.starts_with('H')) {
        for l in &plan.lines {
            let s = np::cumlen(&l.p);
            for (i, j) in meets(&x.d, &l.u, r) {
                let up = v3::norm(l.p[j]) - l.ground[j];
                let k = format!("{} {}", if l.single { "単" } else { "複" }, l.kinds[j]);
                *by.entry(k).or_default() += 1;
                let (a, b) = (np::unit(v3::sub(x.d[i + 1], x.d[i])), np::unit(v3::sub(l.u[j + 1], l.u[j])));
                let c = v3::dot(a, b).abs();
                skew += (c > 0.8) as usize;
                let st = l.stations.iter().map(|t| (t.s - s[j]).abs()).fold(1e9, f64::min);
                // 高架の駅の下・トンネルの駅の上は通ってよい
                sta += (st < 50.0 && ![transit::VIADUCT, transit::TUNNEL, transit::BRIDGE].contains(&l.kinds[j])) as usize;
                if std::env::var("ALPEDIA_V").is_ok() { println!("  {} {} {} 高さ{up:.1} 角{:.0} 駅まで{st:.0} 橋{}", x.id, l.id, l.kinds[j], c.acos().to_degrees(), !x.dry[i]); }
            }
        }
        let mut run = 0;
        let mut on = vec![false; x.d.len()];
        for b in &x.bridges { for q in b.from..=b.to { on[q] = true } }
        for q in 0..=x.d.len() {
            if q < x.d.len() && !x.dry[q] && !on[q] { run += 1 } else { if run > 0 { println!("[{tag}] 道 {} の切れ目 {} m（{q} / {}）", x.id, run * 10, x.d.len()); } run = 0; }
        }
    }
    println!("[{tag}] 交差 {by:?} 斜め {skew} 駅の中 {sta}");
    let nx: usize = plan.roads.iter().map(|x| x.cross.len()).sum();
    let nv: usize = plan.roads.iter().flat_map(|x| x.bridges.iter().map(move |b| (x, b))).filter(|(x, b)| {
        let d: Vec<V3> = x.d[b.from..=b.to].to_vec();
        let (g, w) = P::ground(pl, &d);
        (0..d.len()).all(|i| w[i] <= g[i] + 0.05)
    }).count();
    let left: f64 = plan.roads.iter().flat_map(|x| x.cross.iter()).flat_map(|c| c.ramps.iter()).map(|b| b.drop.iter().cloned().fold(0.0, f64::max)).fold(0.0, f64::max);
    println!("[{tag}] 交差の踏切 {nx} またぐ橋 {nv} 坂のいちばん高い所 {left:.1} 橋の数 {}", plan.roads.iter().map(|x| x.bridges.len()).sum::<usize>());
    // 街道は線路に近く直角に渡り、ホームを横切らない。地面の高さで交わる所には踏切がある
    let all: usize = by.values().sum();
    let ground: usize = by.iter().filter(|x| x.0.ends_with("ground")).map(|x| x.1).sum();
    assert!(skew * 4 <= all, "線路に斜めに重なる街道が少ない（{skew} / {all}）");
    assert!(sta * 20 <= all, "地面の高さの駅の中を通る街道はほとんど無い（{sta} / {all}）");
    assert!(nx as f64 > 0.8 * ground as f64, "踏切 {nx} / 地面の高さの交差 {ground}");
    // 踏切：板はレールの上面と同じ高さ・坂は板の縁から地面まで・電車が通る間は閉まっている
    let mut near = 0;
    for x in &plan.roads {
        for c in &x.cross {
            let l = &plan.lines[c.line];
            let s = np::cumlen(&l.p);
            let i = np::ss_right(&s, c.s).clamp(1, s.len() - 1) - 1;
            let q = np::lerp(l.p[i], l.p[i + 1], (c.s - s[i]) / (s[i + 1] - s[i]));
            assert!(v3::dist(q, c.p) < 0.1);
            assert!(!c.ramps.is_empty() || c.gates.is_empty());
            let tl = &m.route_tracks[c.line].tl;
            let off = m.trains.iter().find(|t| t.0 == c.line).unwrap().1;
            if near < 40 {
                // いちばん近くを通る時刻
                let t = (0..tl.period as usize * 2).map(|k| k as f64 * 0.5).min_by(|a, b| (tl.state(a + off).s - c.s).abs().total_cmp(&(tl.state(b + off).s - c.s).abs())).unwrap();
                let gap = (tl.state(t + off).s - c.s).abs();
                if gap > 0.5 * alpedia::land::megalopolis::system::CARS as f64 * (build::CAR_LEN + build::CAR_GAP) + c.fill {
                    assert!(!m.gate_closed(c, t));
                    continue; // 線路の端の先など、電車が届かない踏切は閉まらない
                }
                assert!(m.gate_closed(c, t), "電車が通る間は閉まる（{}）", l.name);
                let n = (0..200).filter(|k| m.gate_closed(c, tl.period * *k as f64 / 200.0)).count();
                assert!(n < 100, "ふだんは開いている（{n} / 200、{}）", l.name);
                near += 1;
            }
        }
    }
}

#[test]
fn earth_seed3_routes() {
    check("earth3", "earth", None);
}

#[test]
fn earth_seed7_routes() {
    check("earth7", "earth", Some(7));
}

#[test]
fn earth_seed99_routes() {
    check("earth99", "earth", Some(99));
}

#[test]
fn earth_seed12345_routes() {
    check("earth12345", "earth", Some(12345));
}

/// 踏切：近くへ行くと板・坂・遮断機ができ、電車が来ると棒が下り、行くと上がる
#[test]
fn crossing_gate_moves() {
    let mut w = load("gate", "earth", None);
    let pc = w.planets[0].center;
    let (li, ri, xi, p, t) = {
        let m = w.mega().unwrap();
        let plan = m.plan().unwrap();
        // 駅から離れた踏切
        let (ri, xi) = plan.roads.iter().enumerate().flat_map(|(r, x)| (0..x.cross.len()).map(move |k| (r, k)))
            .find(|&(r, k)| { let c = &plan.roads[r].cross[k]; c.gates.len() == 2 && plan.lines[c.line].stations.iter().all(|s| (s.s - c.s).abs() > 900.0) }).expect("駅から離れた踏切");
        let c = &plan.roads[ri].cross[xi];
        let tl = &m.route_tracks[c.line].tl;
        let off = m.trains.iter().find(|t| t.0 == c.line).unwrap().1;
        // 電車が踏切にかかる時刻
        let t = (0..).map(|k| w.time + 60.0 + k as f64).find(|t| (tl.state(t + off).s - c.s).abs() < 20.0).unwrap();
        (c.line, ri, xi, c.p, t)
    };
    let up = np::unit(p);
    let eye = v3::add(v3::add(pc, p), v3::scl(up, 30.0));
    w.player_mut().flying = true;
    let id = format!("mrg-{}-{xi}-0", w.mega().unwrap().plan().unwrap().roads[ri].id);
    let mut hold = |w: &mut World, sec: f64| {
        for _ in 0..(sec * 60.0) as usize {
            let pl = w.player_mut();
            pl.pos = eye;
            pl.vel = [0.0; 3];
            w.step(1.0 / 60.0, [0.0; 3], false, [0.0; 3]);
        }
    };
    // 棒のいちばん高い所（足もとから m）
    let tip = |w: &World| {
        let c = &w.constructs[&id];
        let base = c.pos.iter().map(|x| v3::dot(v3::sub(*x, pc), up)).fold(f64::MAX, f64::min);
        c.pos.iter().map(|x| v3::dot(v3::sub(*x, pc), up) - base).fold(f64::MIN, f64::max)
    };
    w.time = t - 34.0;
    hold(&mut w, 10.0);
    assert!(w.constructs.contains_key(&id), "遮断機ができる");
    assert!(w.constructs.keys().any(|k| k.starts_with("mrx-")), "坂ができる");
    let open = tip(&w);
    hold(&mut w, 22.0);
    let shut = tip(&w);
    let seen = w.constructs.keys().any(|k| k.starts_with(&format!("mt-{li}-")));
    hold(&mut w, 20.0);
    let again = tip(&w);
    println!("棒の高さ 開 {open:.2} 閉 {shut:.2} 開 {again:.2}");
    assert!(seen, "電車が来る");
    assert!(open > shut + 1.0 && again > shut + 1.0, "電車が来ると下り、行くと上がる（{open:.2} / {shut:.2} / {again:.2}）");
}

/// 駅の地下街（X-55）：店はどれも通りに面し、通りはひとつながりで、どの出口も地面の高さの歩道へ出る。くり抜きの上に土が残る
fn malls_ok(tag: &str, w: &World) {
    use alpedia::land::region::decks::Use;
    let (pl, m) = (&w.planets[0], w.mega().unwrap());
    let plan = m.plan().unwrap();
    assert!(!plan.malls.is_empty(), "地下街がある");
    let r = pl.radius;
    let n = (plan.malls[0].role.len() as f64).sqrt() as usize;
    for x in &plan.malls {
        let at = |c: i64, d: (i64, i64)| { let (i, j) = (c / n as i64 + d.0, c % n as i64 + d.1); (i >= 0 && j >= 0 && i < n as i64 && j < n as i64).then(|| (i * n as i64 + j) as usize) };
        let nb = [(1, 0), (0, 1), (-1, 0), (0, -1)];
        let ways: Vec<usize> = (0..n * n).filter(|&c| x.role[c] == Use::Street).collect();
        let mut seen = std::collections::HashSet::from([ways[0]]);
        let mut todo = vec![ways[0]];
        while let Some(c) = todo.pop() {
            for q in nb.iter().filter_map(|d| at(c as i64, *d)).filter(|&q| x.role[q] == Use::Street) {
                if seen.insert(q) { todo.push(q) }
            }
        }
        let shops = (0..n * n).filter(|&c| x.role[c] == Use::House).count();
        println!("[{tag}] {}：店 {shops} 通り {} 出口 {:?} 段", x.name, ways.len(), x.shafts.iter().map(|s| s.steps).collect::<Vec<_>>());
        assert_eq!(seen.len(), ways.len(), "{} の通りがつながる", x.name);
        assert!((0..n * n).filter(|&c| x.role[c] == Use::House).all(|c| x.front(c).is_some()), "{} の店が通りに面する", x.name);
        for s in &x.shafts {
            assert!(at(s.cell as i64, nb[s.a]).is_some_and(|c| x.role[c] == Use::Street), "階段の下は通り");
            let (p, f) = x.spot(s.cell, r);
            let out: V3 = v3::unit(v3::add(p, v3::add(v3::scl(f[0], nb[s.b].0 as f64 * 3.0), v3::scl(f[2], nb[s.b].1 as f64 * 3.0))));
            let g = alpedia::land::megalopolis::plan::ground1(pl, out).0;
            let step = x.floor + 0.5 * s.steps as f64 - g;
            assert!((-0.5..1.8).contains(&step), "{} の出口が地面の高さ（{step:.2} m）", x.name);
        }
        for (a, b, k) in x.bores(r).into_iter().filter(|b| b.2 > 4.0) {
            for q in [a, b] {
                let g = alpedia::land::megalopolis::plan::ground1(pl, v3::unit(q)).0;
                assert!(g - v3::norm(q) > k + 1.0, "{} の天井の上に土がある", x.name);
            }
        }
    }
}
