//! 車両基地と夜（X-98・X-100）：太陽光パネルは夜は発電しない。電車は昼だけ走り、夜は路線沿いの車両基地で日の出を待つ。

use alpedia::core::world::{self, World};
use alpedia::land::megalopolis::{np, plan as P, trains, MegaSystem};
use alpedia::util::v3::{self, V3};
use alpedia::util::Val;
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn load(tag: &str) -> World {
    let d = std::env::temp_dir().join(format!("alpedia_depot_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("full_rigid".into(), json!(true));
    s.insert("planets".into(), Val::Array(world::default_bodies("earth", false, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    World::load_dir("t", d, alpedia::util::config::defaults(), None).unwrap_or_else(|e| panic!("読み込めない: {:?}", e.errors))
}

/// 編成 k の真ん中（世界）
fn at(m: &MegaSystem, w: &World, k: usize, t: f64) -> V3 {
    m.car_poses(w, k, t).0[1].1
}

#[test]
fn trains_rest_in_depots_at_night() {
    let mut w = load("night");
    let pc = w.planets[0].center;
    // 時刻表と基地の場所
    {
        let m = w.mega().unwrap();
        let plan = m.plan().unwrap();
        let day = w.day_of(0, [0.0, 1.0, 0.0]).unwrap().2;
        let with: std::collections::HashSet<usize> = plan.yards.iter().map(|y| y.line).collect();
        println!("路線 {}・基地のある路線 {}・基地 {}（敷地の段 {:?}）", plan.lines.len(), with.len(), plan.yards.len(), [0u8, 1, 2].map(|t| plan.yards.iter().filter(|y| y.tier == t).count()));
        assert!(with.len() * 10 >= plan.lines.len() * 9, "ほとんどの路線に車両基地がある");
        for y in &plan.yards {
            let ln = &plan.lines[y.line];
            let q = y.path(ln);
            assert!(ln.stations.iter().all(|s| (s.s - y.mid).abs() > 120.0), "駅から離れている");
            let mid = q.s.iter().position(|s| *s >= y.mid).unwrap();
            assert!(v3::dist(q.p[mid], ln.p[np::ss_right(&np::cumlen(&ln.p), y.mid) - 1]) > 5.0, "本線の横");
            for b in &plan.buildings {
                assert!(P::angdist(b.dir, v3::unit(q.p[mid]), w.planets[0].radius) > 0.5 * b.w.hypot(b.d) + 8.0, "{} と {} が重なる", y.id, b.id);
            }
        }
        let (mut dark, mut dark_run, mut noon, mut noon_run) = (0usize, 0usize, 0usize, 0usize);
        let mut worst: Vec<(f64, String)> = vec![];
        for k in 0..m.trains.len() {
            let li = m.trains[k].0;
            let rt = &m.route_tracks[li];
            let (mut run, mut n) = (0usize, 0usize);
            let mut last: Option<trains::State> = None;
            let span = m.tls[k].period;
            assert!((span / day).fract().min(1.0 - (span / day).fract()) < 1e-6, "何日かで 1 周 {span}");
            for j in 0..(span / 5.0) as usize {
                let t = 5.0 * j as f64;
                let st = m.state(k, t);
                if let Some(p) = last.filter(|_| !rt.tl.same.contains(&0) && rt.tl.same.is_empty()) {
                    assert!((st.s - p.s).abs() < trains::VMAX * 5.0 + 1.0, "{li} {t} とばない {p:?} {st:?}");
                }
                last = Some(st);
                // その時刻の太陽の高さ
                let d = v3::unit(v3::sub(rt.tr0.frame(pc, st.s * rt.tr0.length / rt.len).1, pc));
                let (rise, len, day) = w.day_of(0, d).unwrap();
                let x = (t - rise).rem_euclid(day);
                if x > len + 300.0 && x < day - 60.0 {
                    n += 1;
                    run += (st.v != 0.0) as usize;
                } else if x > 0.25 * len && x < 0.5 * len {
                    noon += 1;
                    noon_run += (st.v != 0.0) as usize;
                }
            }
            dark += n;
            dark_run += run;
            worst.push((run as f64 / n.max(1) as f64, format!("{} {:.0} 日 基地 {}", plan.lines[li].name, span / day, rt.yards.len())));
        }
        worst.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("夜に走っている割合 {:.3}・昼 {:.3}・多い路線 {:?}", dark_run as f64 / dark as f64, noon_run as f64 / noon as f64, &worst[..5]);
        assert!((dark_run as f64) < 0.03 * dark as f64, "夜は休む");
        assert!(noon_run as f64 > 0.5 * noon as f64, "昼は走る");
    }
    // 本物の電車が、待避線へ入って止まり、朝に出ていく（広い敷地の基地・軽便鉄道・長距離列車）
    let picks: Vec<usize> = {
        let m = w.mega().unwrap();
        let plan = m.plan().unwrap();
        let of = |f: &dyn Fn(usize) -> bool| (0..m.trains.len()).find(|&k| !m.route_tracks[m.trains[k].0].yards.is_empty() && f(m.trains[k].0));
        [of(&|l| plan.yards[m.route_tracks[l].yards[0].no].tier == 2), of(&|l| plan.lines[l].tier == 3), of(&|l| m.is_long(l))].into_iter().flatten().collect()
    };
    w.player_mut().flying = true;
    for k in picks {
        let (li, enter, leave) = {
            let m = w.mega().unwrap();
            let (li, off) = m.trains[k];
            let tl = &m.tls[k];
            let (t, dur) = tl.ev.iter().find_map(|e| if let trains::Ev::Rest { t, dur, .. } = e { Some((*t, *dur)) } else { None }).expect("休む");
            // 前の順の時刻にならないように、いつも先の周へ
            let base = ((w.time + off - t) / tl.period).ceil().max(0.0) * tl.period + t - off + tl.period;
            (li, base, base + dur)
        };
        let cid = format!("mt-{li}-{k}");
        for (from, to, what) in [(enter - 38.0, enter + 5.0, "入る"), (leave - 4.0, leave + 38.0, "出る")] {
            w.time = from;
            let (mut side, mut lift, mut run, mut seen, mut last) = (0.0f64, 0.0f64, 0.0f64, 0usize, None);
            let mut err = 0.0f64;
            let mut n = 0;
            while w.time < to {
                let p = at(&w.mega().unwrap(), &w, k, w.time);
                let up = v3::unit(v3::sub(p, pc));
                let pl = w.player_mut();
                pl.pos = v3::madd(p, up, 30.0);
                pl.vel = [0.0; 3];
                w.step(DT, [0.0; 3], false, [0.0; 3]);
                n += 1;
                if n % 15 != 0 {
                    continue;
                }
                let Some(c) = w.constructs.get(&cid) else { continue };
                seen += 1;
                let m = w.mega().unwrap();
                let rt = &m.route_tracks[li];
                let here = c.center_of_mass();
                run += last.map_or(0.0, |q| v3::dist(q, here));
                last = Some(here);
                err = err.max(v3::dist(here, at(&m, &w, k, w.time)));
                for (i, _) in c.devs.iter().enumerate().filter(|d| d.1.as_ref().map_or(false, |d| d.def == "wheel")) {
                    let v = alpedia::core::devices::vox_center(c, i);
                    // 待避線は、その範囲の中だけ（外では端からの高さになってしまう）
                    let (_, up, sd) = [&rt.tr0, &rt.tr1].into_iter().map(|t| t.nearest(pc, v))
                        .chain(rt.yards.iter().map(|y| (y.tr.nearest(pc, v), y.tr.length)).filter(|x| x.0 .0 > 0.5 && x.0 .0 < x.1 - 0.5).map(|x| x.0))
                        .min_by(|a, b| (a.2 - 0.75).abs().total_cmp(&(b.2 - 0.75).abs())).unwrap();
                    lift = lift.max((up - 0.5).abs());
                    side = side.max((sd - 0.75).abs());
                }
            }
            let c = w.constructs.get(&cid).expect("電車がある");
            let (made, off) = (c.status.production, v3::dist(c.center_of_mass(), at(&w.mega().unwrap(), &w, k, w.time)));
            println!("{li} {what}：{run:.0} m・見えた {seen}・上下 {lift:.2} 横 {side:.2}・時刻表とのずれ 最大 {err:.1} 終わり {off:.1} m・発電 {made:.0} W");
            assert!(run > 60.0, "{li} {what} 走る {run}");
            assert!(lift < 1.0 && side < 0.45, "{li} {what} 外れない {lift:.2} {side:.2}");
            assert!(off < 6.0, "{li} {what} 時刻表の所にいる {off:.1}");
            if what == "出る" {
                continue;
            }
            // 夜中：待避線の上で止まっていて、発電しない。基地のブロックと案内がある
            w.time = 0.5 * (enter + leave);
            let p = at(&w.mega().unwrap(), &w, k, w.time);
            for _ in 0..300 {
                let up = v3::unit(v3::sub(p, pc));
                let pl = w.player_mut();
                pl.pos = v3::madd(p, up, 30.0);
                pl.vel = [0.0; 3];
                w.step(DT, [0.0; 3], false, [0.0; 3]);
            }
            let c = &w.constructs[&cid];
            println!("{li} 夜：日の当たり {:.2}・発電 {:.0} W・速さ {:.3}", w.sunshine(p), c.status.production, v3::norm(c.velocity()));
            assert!(w.sunshine(p) == 0.0 && c.status.production == 0.0, "夜は発電しない");
            assert!(v3::norm(c.velocity()) < 0.2, "止まっている");
            assert!(w.constructs.keys().filter(|x| x.starts_with("my-")).count() > 10, "車両基地のブロック");
            let (tier, lot) = {
                let m = w.mega().unwrap();
                let y = &m.plan().unwrap().yards[m.route_tracks[li].yards[m.state(k, w.time).yard.unwrap()].no];
                (y.tier, w.constructs.keys().filter(|x| x.starts_with(&format!("myb-{}", y.guide()))).count())
            };
            println!("{li} 敷地の段 {tier}・建物 {lot}");
            assert!((tier > 0) == (lot > 0), "敷地の建物");
        }
    }
}
