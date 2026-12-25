//! はじめのロケット（X-77）：コンピューターなしの 2 段式。操縦席の数字キーだけで、軌道に投入できる。
//! 打ち上げてすぐ既存の推進機でスピンし、向きを保ったまま真上へ上がる（スピンしないと、機体のわずかなゆがみで倒れる）。
//! 操縦する人の代わりに、画面に出る計器（World::flight_info）だけを見て 1/4 秒ごとに数字キーを押す。

use alpedia::core::world::flight::FlightInfo;
use alpedia::core::world::{self, World};
use alpedia::util::Val;
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

fn launch_pad(tag: &str, full_rigid: bool) -> (World, String) {
    let d = std::env::temp_dir().join(format!("alpedia_rocket_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("scripts")).unwrap();
    let mut s = world::default_settings();
    s.insert("name".into(), json!("t"));
    s.insert("format".into(), json!(3));
    s.insert("full_rigid".into(), json!(full_rigid));
    s.insert("planets".into(), json!(world::default_bodies("earth", true, false)));
    alpedia::util::val::write_json(&d.join("world.json"), &Val::Object(s)).unwrap();
    let mut w = World::load_dir("t", d, alpedia::util::config::defaults(), Some(vec![])).unwrap_or_else(|e| panic!("{:?}", e.errors));
    // 新しいクリエイティブのワールドと同じ置き方
    w.place_starter_sample();
    let id = w.constructs.values().find(|c| c.name.contains("はじめのロケット")).expect("ロケットが置かれる").id.clone();
    (w, id)
}

struct Pilot {
    w: World,
    t: f64,
    log: bool,
}

impl Pilot {
    fn see(&self) -> FlightInfo {
        self.w.flight_info(None).expect("操縦席の計器")
    }
    fn key(&mut self, k: usize) {
        self.w.key_pressed(&k.to_string(), None);
        if self.log {
            println!("  [{:.1} 秒] {k} キー　{}", self.t, self.see().lines().join(" / "));
        }
    }
    fn run(&mut self, sec: f64) {
        for _ in 0..(sec / DT).round() as usize {
            self.w.step(DT, [0.0; 3], false, [0.0; 3]);
            self.t += DT;
        }
    }
    /// 1/4 秒ごとに計器を見て、f になるまで待つ
    fn wait(&mut self, max: f64, what: &str, f: impl Fn(&FlightInfo) -> bool) {
        let t0 = self.t;
        let mut n = 0;
        while !f(&self.see()) {
            assert!(self.t - t0 < max, "{what} にならない: {:?}", self.see());
            self.run(0.25);
            n += 1;
            if self.log && n % 20 == 0 {
                println!("  {:.0} 秒 {} 高度 {:.0} 傾く速さ {:.1}", self.t, self.see().lines().join(" / "), self.see().altitude, self.see().tilt_rate);
            }
        }
    }
    fn state(&self, k: usize) -> String {
        let b = self.w.constructs[&self.w.players[0].seated.as_ref().unwrap().0].devs.iter().flatten()
            .find_map(|d| d.state.get("hotbar").cloned()).unwrap();
        self.w.seat_bar_state(&b[k - 1], None).unwrap_or_default()
    }
}

fn sit(w: &mut World, id: &str) {
    let c = w.constructs.get_mut(id).unwrap();
    let i = c.dev_ids(Some("seat"))[0];
    let cell = c.cells[i];
    w.players[0].seated = Some((id.to_string(), cell));
}

impl Pilot {
    /// 傾き（見る値 f）を goal 度に合わせる。6（前へ）・7（後ろへ）キーの押し始めと押し終わりだけで
    fn tilt_to(&mut self, goal: f64, max: f64, f: impl Fn(&FlightInfo) -> f64) {
        let t0 = self.t;
        let mut on = 0usize;
        loop {
            let i = self.see();
            let (e, r) = (goal - f(&i), i.tilt_rate);
            if e.abs() < 4.0 && r.abs() < 1.5 && on == 0 {
                return;
            }
            // 残りの角度に合わせた回る速さ（最大 9 度/秒）を目指す
            let want = (e * 0.25).clamp(-9.0, 9.0);
            let k = if want - r > 1.5 { 6 } else if want - r < -1.5 { 7 } else { 0 };
            if k != on {
                for x in [on, k] {
                    if x != 0 {
                        self.key(x);
                    }
                }
                on = k;
            }
            assert!(self.t - t0 < max, "向きが合わない {e:.1} {r:.2}");
            self.run(0.1);
        }
    }
}

/// 打ち上げから軌道投入まで（F8 の設計図の説明の手順どおり）。spin：打ち上げ直後にスピンの推進機を噴く秒数、
/// lead：最高点の何秒前に第2段をもう一度点けるか
fn fly(tag: &str, full_rigid: bool, spin: f64, lead: f64) -> Pilot {
    let (mut w, id) = launch_pad(tag, full_rigid);
    {
        let c = w.constructs.get_mut(&id).unwrap();
        assert!(c.dev_ids(Some("computer")).is_empty(), "コンピューターは無い");
        assert!(c.dev_ids(Some("thruster")).iter().all(|&i| c.devs[i].as_ref().unwrap().def == "thruster"), "推進機は 1 種類だけ");
    }
    sit(&mut w, &id);
    let mut p = Pilot { w, t: 0.0, log: true };
    p.run(3.0);
    assert!(p.see().vertical.abs() < 0.5 && p.see().tilt.abs() < 5.0, "発射台で立っている {:?}", p.see());
    p.key(1);
    p.run(1.0);
    p.key(2);
    p.run(spin);
    p.key(2);
    assert!(p.see().spin.abs() > 100.0, "スピンする {:?}", p.see());
    let t0 = p.t;
    while p.state(1) == "ON" {
        p.run(0.25);
        assert!(p.see().tilt.abs() < 25.0, "倒れずに上がる {:?}", p.see());
        assert!(p.t - t0 < 60.0, "第1段が燃え切る");
    }
    assert_eq!(p.state(1), "燃料なし");
    p.key(3);
    p.run(1.0);
    let seat = p.w.players[0].seated.clone().expect("切り離しても席に座ったまま").0;
    assert!(p.w.constructs[&seat].name.contains("はじめのロケット"), "操縦席のある方が名前を継ぐ");
    assert!(seat != id && p.w.constructs.contains_key(&id), "第1段は別の構築物になる");
    p.key(4);
    p.wait(60.0, "最高点 11 km", |f| f.ap > 11000.0);
    p.key(4);
    // スピンを止める（0 に近づいたら放す）
    p.key(5);
    let t0 = p.t;
    while p.see().spin.abs() > 1.5 {
        p.run(0.1);
        assert!(p.t - t0 < 20.0, "スピンが止まる {:?}", p.see());
    }
    p.key(5);
    p.wait(60.0, "高度 6 km", |f| f.altitude > 6000.0);
    p.tilt_to(90.0, 40.0, |f| f.tilt_at_ap);
    // 点火の直前にもう一度合わせて、スピン（早くからスピンして待つと、首振りが大きくなっていく）
    p.wait(120.0, "点火の少し前", |f| f.t_ap < lead + 7.0);
    p.tilt_to(90.0, 40.0, |f| f.tilt_at_ap);
    p.key(8);
    p.run(2.0);
    p.key(8);
    p.wait(120.0, "最高点の手前", |f| f.t_ap < lead);
    // スピンのおかげで、合わせた向きのまま
    assert!((p.see().tilt_at_ap - 90.0).abs() < 25.0, "向きが保たれる {:?}", p.see());
    p.key(4);
    p.wait(40.0, "軌道", |f| f.in_orbit() && f.pe > 8500.0);
    p.key(4);
    println!("{tag}: 軌道に乗った {:.0} 秒 最低点 {:.0} m 最高点 {:.0} m", p.t, p.see().pe, p.see().ap);
    p
}

#[test]
fn keys_alone_reach_orbit_and_stay() {
    let mut p = fly("orbit", true, 2.0, 9.0);
    let (a, up0) = (p.see(), p.w.players[0].pos);
    // 惑星を 1 周しても落ちない（空気の抵抗で下がらない）
    let c = p.w.planets[0].center;
    let period = p.w.orbit_info(p.w.players[0].pos, p.w.players[0].vel).unwrap().period;
    let u0 = alpedia::util::v3::unit(alpedia::util::v3::sub(up0, c));
    let mut far = 1.0f64;
    let t0 = p.t;
    while p.t - t0 < period {
        p.run(10.0);
        let f = p.see();
        assert!(f.altitude > 8000.0, "落ちる {f:?}");
        far = far.min(alpedia::util::v3::dot(u0, alpedia::util::v3::unit(alpedia::util::v3::sub(p.w.players[0].pos, c))));
    }
    let b = p.see();
    println!("1 周（{period:.0} 秒）のあと 最低点 {:.0} m 最高点 {:.0} m", b.pe, b.ap);
    assert!(far < -0.95, "裏側を通って 1 周する");
    assert!(b.pe > a.pe - 500.0 && b.in_orbit(), "軌道が保たれる {a:?} {b:?}");
}

/// ブロックごとの計算（完全剛体モードでない）ワールドでも、倒れずに届く。タイミングが少しずれても届く
#[test]
fn reaches_orbit_in_the_block_mode_and_with_sloppy_timing() {
    use rayon::prelude::*;
    [(false, 2.0, 9.0), (false, 1.0, 6.0), (false, 4.0, 12.0), (true, 1.0, 5.0), (true, 3.0, 13.0)]
        .par_iter().for_each(|&(full, spin, lead)| { fly(&format!("s{full}{spin}"), full, spin, lead); });
}

/// つながったタンクは同時に減る（重心が片寄らない）
#[test]
fn tanks_drain_evenly() {
    let (mut w, id) = launch_pad("tanks", true);
    sit(&mut w, &id);
    let mut p = Pilot { w, t: 0.0, log: false };
    p.run(1.0);
    p.key(1);
    p.run(5.0);
    let f: Vec<f64> = p.w.constructs[&id].devs.iter().flatten().filter(|d| d.name.starts_with("第1段の燃料"))
        .map(|d| d.state["contents"]["fuel"].as_f64().unwrap()).collect();
    let (lo, hi) = f.iter().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    assert!(f.len() == 63 && hi < 700.0 && hi - lo < 1.0, "{lo} {hi}");
}
