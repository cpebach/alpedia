//! 鉄道らしい曲線：直線 → 緩和曲線（クロソイド）→ 円弧 → 緩和曲線 → 直線（docs/都市と交通の生成アルゴリズム.md の 5.2）。
//!
//! 格子の道をならしただけの線は、いつも少しずつ揺れている。折れ点の少ない折れ線にしてから、折れ点ごとに曲線を入れる。
//! 駅の所は、ホームの長さだけまっすぐにする。

use crate::util::v3::V3;

use super::build;
use super::np::{self, acos_c, add, cross, dot, norm, scl, sub, unit};
use super::trains;
use super::transit;

/// いちばん小さい半径（m）：大都市どうしの複線・街や村への単線
pub const RMIN: (f64, f64) = (600.0, 230.0);
/// どの線でも守る半径（m）。崖に沿って下る線（via）だけは、崖の形で決まるのでもっと小さい
pub const R_FLOOR: f64 = 160.0;
/// いちばん大きい半径（m）
const RMAX: f64 = 2500.0;
/// 駅の真ん中から、曲線の始まりまでの最短（m）
const STRAIGHT: f64 = build::STATION_LEN as f64 / 2.0 + 6.0;
/// 駅の真ん中から、最初の折れ点までの初めの距離（m）と、それを延ばせる上限
const GUIDE: f64 = 150.0;
const GUIDE_MAX: f64 = 350.0;
/// もとの線は、駅の点から横へ離れた所を通ることがある（ならしてあるため）。駅の前後この長さ（m）は、もとの線を使わずに駅へ寄せていく
const BLEND: f64 = 600.0;
/// 緩和曲線の最短（m）
const EASE_MIN: f64 = 30.0;
/// 曲線を作るときの点の間（m）
const FINE: f64 = 4.0;

/// 半径 r の曲線の緩和曲線の長さ（m）：横の加速度の変わり方が 0.5 m/s³ 以下
pub fn ease_len(r: f64) -> f64 {
    let v = trains::curve_speed(r);
    (v.powi(3) / (0.5 * r)).max(EASE_MIN)
}

/// 接線の長さ（折れ点から曲線の始まりまで）
fn tangent(r: f64, th: f64) -> f64 {
    let l = ease_len(r).min(r * th);
    (r + l * l / (24.0 * r)) * (th / 2.0).tan() + l / 2.0
}

struct Way {
    v: Vec<V3>,
    /// 区間 k（点 k → k + 1）が駅の区間なら、駅の真ん中の点（その前後はまっすぐに残す）
    sta: Vec<Option<V3>>,
    /// 終点の駅の真ん中から、曲線の始まりまでの最短（m）
    term: f64,
    r: f64,
}

impl Way {
    fn len(&self, k: usize) -> f64 {
        acos_c(dot(self.v[k], self.v[k + 1])) * self.r
    }

    /// 駅の区間 k で、反対の端 o から測った、まっすぐでなければならない長さ
    fn keep(&self, k: usize, o: usize, c: V3) -> f64 {
        let end = k == 0 || k == self.sta.len() - 1;
        acos_c(dot(self.v[o], c)) * self.r + if end { self.term } else { STRAIGHT }
    }

    /// 点 i での (入る向き, 出る向き, 折れの角 rad)
    fn turn(&self, i: usize) -> (V3, V3, f64) {
        let p = self.v[i];
        let to = |q: V3| unit(sub(q, scl(p, dot(q, p))));
        let (a, b) = (scl(to(self.v[i - 1]), -1.0), to(self.v[i + 1]));
        (a, b, acos_c(dot(a, b)))
    }

    /// 折れの向き（左 +・右 -）
    fn sign(&self, i: usize) -> f64 {
        let (a, b, _) = self.turn(i);
        dot(cross(a, b), self.v[i]).signum()
    }

    fn remove(&mut self, i: usize) {
        // 駅の区間でないほうの区間を消す
        self.v.remove(i);
        if self.sta[i].is_none() {
            self.sta.remove(i);
        } else {
            self.sta.remove(i - 1);
        }
    }

    /// 区間 k の両端の折れ点を 1 つにまとめる。できなければ false
    fn merge(&mut self, k: usize) -> bool {
        let n = self.v.len();
        if self.sta[k].is_some() || n <= 3 {
            return false;
        }
        let (before, after) = (k > 0 && self.sta[k - 1].is_some(), k + 1 < self.sta.len() && self.sta[k + 1].is_some());
        if k == 0 || k + 2 >= n {
            return false;
        }
        if self.sign(k) == self.sign(k + 1) {
            // 前後の区間の線はそのままに、交わる所を新しい折れ点にする
            let x = cross(cross(self.v[k - 1], self.v[k]), cross(self.v[k + 1], self.v[k + 2]));
            if norm(x) > 1e-12 {
                let mut x = unit(x);
                if dot(x, self.v[k]) < 0.0 {
                    x = scl(x, -1.0);
                }
                let far = (acos_c(dot(x, self.v[k])) * self.r).max(acos_c(dot(x, self.v[k + 1])) * self.r);
                if far < self.len(k) * 1.5 {
                    self.v[k] = x;
                    self.v.remove(k + 1);
                    self.sta.remove(k);
                    return true;
                }
            }
        }
        match (before, after) {
            (true, true) => return false,
            (true, false) => { self.v.remove(k + 1); }
            (false, true) => { self.v.remove(k); }
            (false, false) => {
                self.v[k] = unit(add(self.v[k], self.v[k + 1]));
                self.v.remove(k + 1);
            }
        }
        self.sta.remove(k);
        true
    }
}

/// 折れ線を、tol m 以上はずれない少ない点にする（両端は残す）
fn simplify(d: &[V3], r: f64, tol: f64) -> Vec<V3> {
    let mut keep = vec![false; d.len()];
    keep[0] = true;
    keep[d.len() - 1] = true;
    let mut todo = vec![(0usize, d.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        if b <= a + 1 {
            continue;
        }
        let n = cross(d[a], d[b]);
        let l = norm(n);
        let (mut far, mut at) = (0.0f64, a);
        for k in a + 1..b {
            let x = if l < 1e-9 { acos_c(dot(d[k], d[a])) * r } else { (dot(d[k], n) / l).abs() * r };
            if x > far {
                far = x;
                at = k;
            }
        }
        if far > tol {
            keep[at] = true;
            todo.push((a, at));
            todo.push((at, b));
        }
    }
    (0..d.len()).filter(|&k| keep[k]).map(|k| d[k]).collect()
}

/// 線 d を、直線と曲線の組にする。stops：途中の駅の点。tol：もとの線から離れてよい距離（m）。
/// double：複線（終点の分岐器の先までまっすぐにする）。rmin より急な曲線が要るなら None
pub fn fit(d: &[V3], stops: &[V3], r: f64, rmin: f64, tol: f64, step: f64, double: bool) -> Option<Vec<V3>> {
    let s = np::cumarc(d, r);
    let total = *s.last()?;
    if total < 2.0 * (transit::STOP_END + GUIDE) + 100.0 {
        return None;
    }
    // 折れ点：始まりの駅のまっすぐ・（途中の駅の前後）・終わりの駅のまっすぐ。その間は、もとの線を少ない点にした物
    let end = transit::STOP_END + GUIDE;
    let at = |x: f64| -> V3 {
        let i = np::ss_right(&s, x).clamp(1, s.len() - 1);
        unit(np::lerp(d[i - 1], d[i], ((x - s[i - 1]) / (s[i] - s[i - 1]).max(1e-9)).clamp(0.0, 1.0)))
    };
    let mut w = Way { v: vec![d[0]], sta: vec![], term: if double { transit::TERM_LEVEL } else { STRAIGHT }, r };
    let (mut from, mut from_s, mut sta) = (at(end), end, Some(at(transit::STOP_END)));
    let mut marks: Vec<(f64, V3, V3, V3)> = vec![];
    for &p in stops {
        let k = (0..d.len()).max_by(|a, b| dot(d[*a], p).total_cmp(&dot(d[*b], p)))?;
        // 駅の向きは、もとの線がそこを通る向き
        let t = sub(at(s[k] + BLEND), at(s[k] - BLEND));
        let t = unit(sub(t, scl(p, dot(t, p))));
        let go = |x: f64| unit(add(scl(p, r), scl(t, x)));
        marks.push((s[k], go(-GUIDE), go(GUIDE), unit(p)));
    }
    marks.push((total - transit::STOP_END, at(total - end), *d.last()?, at(total - transit::STOP_END)));
    for (k, &(sk, a, b, c)) in marks.iter().enumerate() {
        let to_s = sk - GUIDE;
        if to_s < from_s + 60.0 {
            return None;
        }
        let mut part = vec![from];
        let skip = |mid: bool| if mid { ((to_s - from_s) / 3.0).min(BLEND) } else { 40.0 };
        let (lo, hi) = (from_s + skip(k > 0), to_s - skip(k + 1 < marks.len()));
        part.extend((0..d.len()).filter(|&i| s[i] > lo && s[i] < hi).map(|i| d[i]));
        part.push(a);
        let q = simplify(&part, r, tol);
        w.v.push(q[0]);
        w.sta.push(sta);
        for x in &q[1..] {
            w.v.push(*x);
            w.sta.push(None);
        }
        sta = Some(c);
        (from, from_s) = (b, sk + GUIDE);
    }
    w.v.push(from);
    w.sta.push(sta);
    solve(&mut w, rmin, tol)?;
    let out = transit::resample(&draw(&w, rmin, tol)?, r, step);
    let ok = np::radii(&out, r, 36.0).iter().all(|x| x.1 >= 0.85 * rmin);
    ok.then(|| transit::densify(&out, r, step))
}

/// 折れ点の角と tol から決まる、入れたい半径
fn wish(th: f64, rmin: f64, tol: f64) -> f64 {
    let e = 1.0 / (th / 2.0).cos().max(0.05) - 1.0;
    (tol / e.max(1e-9)).clamp(rmin, RMAX)
}

/// 曲線どうし・駅のまっすぐと重ならない半径を決める。重なるなら折れ点をまとめる・駅の先のまっすぐを延ばす
fn radii(w: &Way, rmin: f64, tol: f64) -> Result<Vec<f64>, usize> {
    let n = w.v.len();
    let th: Vec<f64> = (0..n).map(|i| if i == 0 || i == n - 1 { 0.0 } else { w.turn(i).2 }).collect();
    let mut rr: Vec<f64> = th.iter().map(|t| wish(*t, rmin, tol)).collect();
    let tan = |i: usize, r: f64| if i == 0 || i == n - 1 || th[i] < 1e-4 { 0.0 } else { tangent(r, th[i]) * 1.02 };
    for _ in 0..3 {
        for k in 0..n - 1 {
            let l = w.len(k);
            match w.sta[k] {
                Some(c) => {
                    for (i, room) in [(k, l - w.keep(k, k + 1, c)), (k + 1, l - w.keep(k, k, c))] {
                        while tan(i, rr[i]) > room.max(0.0) {
                            if rr[i] <= rmin {
                                return Err(k);
                            }
                            rr[i] = (rr[i] * 0.9).max(rmin);
                        }
                    }
                }
                None => {
                    while tan(k, rr[k]) + tan(k + 1, rr[k + 1]) > l {
                        let i = if (rr[k] > rr[k + 1] && tan(k, rr[k]) > 0.0) || tan(k + 1, rr[k + 1]) == 0.0 { k } else { k + 1 };
                        let i = if rr[i] > rmin { i } else { 2 * k + 1 - i };
                        if rr[i] <= rmin || tan(i, rr[i]) == 0.0 {
                            return Err(k);
                        }
                        rr[i] = (rr[i] * 0.9).max(rmin);
                    }
                }
            }
        }
    }
    Ok(rr)
}

fn solve(w: &mut Way, rmin: f64, tol: f64) -> Option<()> {
    for _ in 0..400 {
        let k = match radii(w, rmin, tol) {
            Ok(_) => return Some(()),
            Err(k) => k,
        };
        if w.merge(k) {
            continue;
        }
        // 駅の区間：先の折れ点を、まっすぐの向きのまま遠くへ動かす。それで足りなければ、その先の折れ点を抜く
        let n = w.v.len();
        let near = if w.sta[k].is_some() { k } else if k > 0 && w.sta[k - 1].is_some() { k - 1 } else if k + 1 < w.sta.len() && w.sta[k + 1].is_some() { k + 1 } else { return None };
        let c = w.sta[near]?;
        let mut done = false;
        for (i, o) in [(near + 1, near), (near, near + 1)] {
            let keep = w.keep(near, o, c);
            if i == 0 || i == n - 1 {
                continue;
            }
            let th = w.turn(i).2;
            let need = keep + tangent(rmin, th) * 1.05;
            let l = w.len(near);
            if need > l && need < keep + GUIDE_MAX {
                let t = unit(sub(w.v[i], scl(w.v[o], dot(w.v[i], w.v[o]))));
                let a = (need + 5.0) / w.r;
                w.v[i] = unit(add(scl(w.v[o], a.cos()), scl(t, a.sin())));
                done = true;
                break;
            }
            // その先の折れ点（駅の区間の点でない物）を抜く
            let j = if i == near { i.checked_sub(1) } else { Some(i + 1) };
            if let Some(j) = j {
                if k != near && j > 0 && j < n - 1 && w.sta[j].is_none() && w.sta[j - 1].is_none() {
                    w.remove(j);
                    done = true;
                    break;
                }
            }
        }
        if !done {
            return None;
        }
    }
    None
}

/// 直線・緩和曲線・円弧の点の並び
fn draw(w: &Way, rmin: f64, tol: f64) -> Option<Vec<V3>> {
    let rr = radii(w, rmin, tol).ok()?;
    let n = w.v.len();
    let mut out = vec![w.v[0]];
    for i in 1..n - 1 {
        let (a, _, th) = w.turn(i);
        if th < 0.002 {
            out.push(w.v[i]);
            continue;
        }
        let rc = rr[i];
        let l = ease_len(rc).min(rc * th);
        let arc = rc * th - l;
        let all = 2.0 * l + arc;
        let m = (all / FINE).ceil().max(4.0) as usize;
        let h = all / m as f64;
        // 曲がり具合を足していって形を出す
        let bend = |s: f64| (s / l).min((all - s) / l).clamp(0.0, 1.0) / rc;
        let (mut x, mut y, mut f) = (0.0, 0.0, 0.0);
        let mut q = vec![(0.0, 0.0)];
        for k in 0..m {
            const SUB: usize = 8;
            for j in 0..SUB {
                let c = bend((k as f64 + (j as f64 + 0.5) / SUB as f64) * h);
                let dl = h / SUB as f64;
                let g: f64 = f + 0.5 * c * dl;
                x += g.cos() * dl;
                y += g.sin() * dl;
                f += c * dl;
            }
            q.push((x, y));
        }
        let t = 0.5 * x.hypot(y) / (th / 2.0).cos();
        let left = scl(cross(w.v[i], a), w.sign(i));
        for (x, y) in q {
            out.push(unit(add(scl(w.v[i], w.r), add(scl(a, x - t), scl(left, y)))));
        }
    }
    out.push(w.v[n - 1]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_keeps_radius_and_ends() {
        let r = 9000.0;
        let p = |x: f64, z: f64| unit([x, r, z]);
        let d = transit::densify(&[p(0.0, 0.0), p(1500.0, 0.0), p(2300.0, 900.0), p(2300.0, 2600.0)], r, 24.0);
        for rmin in [230.0, 600.0] {
            let c = fit(&d, &[], r, rmin, 30.0, 24.0, true).expect("曲線になる");
            assert!(acos_c(dot(c[0], d[0])) * r < 0.1 && acos_c(dot(c[c.len() - 1], d[d.len() - 1])) * r < 0.1, "両端は動かない");
            let q = np::radii(&c, r, 36.0);
            assert!(q.iter().all(|x| x.1 > 0.9 * rmin), "最小の半径を守る");
            assert!(q.iter().filter(|x| x.1 > 8000.0).count() * 3 > q.len(), "まっすぐな所がある");
            assert!(c.windows(2).all(|w| acos_c(dot(w[0], w[1])) * r < 25.0));
        }
        // 途中の駅の所はまっすぐで、駅を通る
        let st = p(2300.0, 1800.0);
        let c = fit(&d, &[st], r, 230.0, 30.0, 24.0, false).expect("駅を通る");
        let off = c.iter().map(|x| acos_c(dot(*x, st)) * r).fold(f64::MAX, f64::min);
        assert!(off < 13.0, "駅を通る（{off:.1}）");
    }
}
