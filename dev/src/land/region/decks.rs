//! 高さの層を重ねたグラフ（2.5D。X-55）：地下街・崖の町・多層の街・水上の町・海上リグを、同じ 1 つの作り方で育てる。
//!
//! - 層（Deck）：L-1 地下・L0 地表か水面・L1 人工地盤か崖の中腹・L2 高架か上の階…。層ごとに区画のますを持つ
//! - 育てる（grow）：始まりの区画から、いちばん安い区画を 1 つずつ足す（ダイクストラ法）。となりの区画への辺と、
//!   上下の層への縦の辺（階段・エレベーター・地下鉄の入口・杭）を、同じ費用で比べる。
//!   L0 が狭く縦が安ければ上へ積み重なり（多層の街）、L-1 と L0 が駅でつながれば地下街になり、水の上の杭が安ければ水上の町になる
//! - 通り（Stack::lay）：層ごとに同じ道の作り方。どの区画も通りに面するまで、いちばん奥の区画へ道を延ばす

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// 育った点 1 つ（足した順）
#[derive(Clone, Copy, Debug)]
pub struct Grown {
    pub node: usize,
    /// どの点から来たか（始まりは自分）
    pub from: usize,
    pub cost: f64,
}

/// グラフを、始まりの点から安い順に max 個まで育てる。near(点, 出す)：となりの点と費用を出す。
/// 同じ費用なら番号の小さい点から（毎回同じ結果にする）
pub fn grow(n: usize, seeds: &[usize], max: usize, mut near: impl FnMut(usize, &mut Vec<(usize, f64)>)) -> Vec<Grown> {
    #[derive(PartialEq)]
    struct C(f64, usize);
    impl Eq for C {}
    impl PartialOrd for C {
        fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(o))
        }
    }
    impl Ord for C {
        fn cmp(&self, o: &Self) -> std::cmp::Ordering {
            self.0.total_cmp(&o.0).then(self.1.cmp(&o.1))
        }
    }
    let mut best = vec![f64::INFINITY; n];
    let mut from = vec![usize::MAX; n];
    let mut done = vec![false; n];
    let mut heap = BinaryHeap::new();
    for &s in seeds {
        best[s] = 0.0;
        from[s] = s;
        heap.push(Reverse(C(0.0, s)));
    }
    let (mut out, mut nb) = (vec![], vec![]);
    while out.len() < max {
        let Some(Reverse(C(c, i))) = heap.pop() else { break };
        if std::mem::replace(&mut done[i], true) {
            continue;
        }
        out.push(Grown { node: i, from: from[i], cost: c });
        nb.clear();
        near(i, &mut nb);
        for &(j, k) in &nb {
            let q = c + k;
            if !done[j] && q < best[j] {
                best[j] = q;
                from[j] = i;
                heap.push(Reverse(C(q, j)));
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Use {
    /// 空き
    Void,
    Street,
    /// 上か下の層への階段（通りの一部）
    Stair,
    House,
}

/// 1 つの層
#[derive(Clone, Debug)]
pub struct Deck {
    /// 層の番号（-1 地下・0 地表か水面・1 から上）
    pub level: i32,
    /// 区画ごとの建てる費用（無限大は建てられない所）
    pub cost: Vec<f64>,
    /// ここから 1 つ上の層への縦の辺の費用
    pub up: f64,
}

/// 重ねた層
#[derive(Clone, Debug)]
pub struct Stack {
    pub n: [usize; 2],
    pub decks: Vec<Deck>,
    /// 区画ごとの、地面（水面）のすぐ上の層の番号。それより上の層は、下の層の区画の上だけに建つ（柱で立つ建物）。
    /// 坂や崖では区画ごとに違い、段々に積み重なる。地下の層（level < 0）は、上の層の下にどこでも掘れる
    pub base: Vec<usize>,
    /// 同じ層の階段どうしの間（区画。これより離す）
    pub gap: usize,
}

/// 育った町
#[derive(Clone, Debug)]
pub struct Town {
    pub n: [usize; 2],
    pub level: Vec<i32>,
    /// 層ごとの区画の使い方
    pub role: Vec<Vec<Use>>,
    /// 階段：(下の層の番号, 区画)
    pub stairs: Vec<(usize, usize)>,
}

impl Town {
    pub fn at(&self, k: usize, i: i64, j: i64) -> Use {
        if i < 0 || j < 0 || i >= self.n[0] as i64 || j >= self.n[1] as i64 || k >= self.role.len() {
            return Use::Void;
        }
        self.role[k][i as usize * self.n[1] + j as usize]
    }

    pub fn count(&self, k: usize, u: Use) -> usize {
        self.role[k].iter().filter(|x| **x == u).count()
    }
}

const NB: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

impl Stack {
    fn step(&self, c: usize, d: (i64, i64)) -> Option<usize> {
        let (i, j) = ((c / self.n[1]) as i64 + d.0, (c % self.n[1]) as i64 + d.1);
        (i >= 0 && j >= 0 && i < self.n[0] as i64 && j < self.n[1] as i64).then(|| i as usize * self.n[1] + j as usize)
    }

    /// 始まりの区画 (層, 区画) から max 区画まで育て、層ごとに通りを引く
    pub fn build(&self, seeds: &[(usize, usize)], max: usize) -> Town {
        let m = self.n[0] * self.n[1];
        let s: Vec<usize> = seeds.iter().map(|x| x.0 * m + x.1).collect();
        let stands = |k: usize, q: usize, have: &[bool]| self.decks[k].cost[q].is_finite() && (self.decks[k].level < 0 || k == self.base[q] || (k > self.base[q] && have[(k - 1) * m + q]));
        let have = std::cell::RefCell::new(vec![false; m * self.decks.len()]);
        let g = grow(m * self.decks.len(), &s, max, |x, out| {
            have.borrow_mut()[x] = true;
            let (k, c) = (x / m, x % m);
            for d in NB {
                if let Some(q) = self.step(c, d) {
                    if stands(k, q, &have.borrow()) {
                        out.push((k * m + q, self.decks[k].cost[q]));
                    }
                }
            }
            for (o, w) in [(k + 1, self.decks[k].up), (k.wrapping_sub(1), if k > 0 { self.decks[k - 1].up } else { f64::INFINITY })] {
                if o < self.decks.len() && w.is_finite() && stands(o, c, &have.borrow()) {
                    out.push((o * m + c, w + self.decks[o].cost[c]));
                }
            }
        });
        let mut on = vec![vec![false; m]; self.decks.len()];
        for x in &g {
            on[x.node / m][x.node % m] = true;
        }
        // 縦の辺：育つときに実際に使った物。近くに階段がある所には作らない
        let mut stairs: Vec<(usize, usize)> = vec![];
        for x in g.iter().filter(|x| x.node / m != x.from / m) {
            let (k, c) = ((x.node / m).min(x.from / m), x.node % m);
            let far = |q: usize| ((q / self.n[1]).abs_diff(c / self.n[1])).max((q % self.n[1]).abs_diff(c % self.n[1])) > self.gap;
            if on[k][c] && on[k + 1][c] && stairs.iter().filter(|s| s.0 == k).all(|s| far(s.1)) {
                stairs.push((k, c));
            }
        }
        // 階段の足りない層：育った区画の重なる所に、少なくとも 1 つ
        for k in 0..self.decks.len().saturating_sub(1) {
            if on[k + 1].iter().any(|x| *x) && !stairs.iter().any(|s| s.0 == k) {
                if let Some(c) = (0..m).find(|&c| on[k][c] && on[k + 1][c]) {
                    stairs.push((k, c));
                }
            }
        }
        let role = (0..self.decks.len()).map(|k| {
            let mut gate: Vec<usize> = seeds.iter().filter(|s| s.0 == k).map(|s| s.1).collect();
            gate.extend(stairs.iter().filter(|s| s.0 == k || s.0 + 1 == k).map(|s| s.1));
            let mut r = self.lay(&on[k], &gate);
            for s in stairs.iter().filter(|s| s.0 == k || s.0 + 1 == k) {
                r[s.1] = Use::Stair;
            }
            r
        }).collect();
        Town { n: self.n, level: self.decks.iter().map(|d| d.level).collect(), role, stairs }
    }

    /// 1 つの層の通り：入口 gate どうしをつなぎ、どの区画も通りのとなりになるまで、いちばん遠い区画へ道を延ばす。
    /// 道は、まっすぐ進むほうを選ぶ
    pub fn lay(&self, on: &[bool], gate: &[usize]) -> Vec<Use> {
        let m = on.len();
        let mut r: Vec<Use> = on.iter().map(|x| if *x { Use::House } else { Use::Void }).collect();
        let Some(&g0) = gate.iter().find(|&&g| on[g]).or(on.iter().position(|x| *x).as_ref()) else { return r };
        r[g0] = Use::Street;
        let mut todo: Vec<usize> = gate.iter().copied().filter(|&g| on[g]).collect();
        loop {
            // 通りからの歩数と、来た区画
            let (mut d, mut from) = (vec![usize::MAX; m], vec![usize::MAX; m]);
            let mut q: std::collections::VecDeque<usize> = (0..m).filter(|&c| r[c] == Use::Street).collect();
            q.iter().for_each(|&c| d[c] = 0);
            while let Some(c) = q.pop_front() {
                for nb in NB {
                    let Some(e) = self.step(c, nb) else { continue };
                    if on[e] && d[e] == usize::MAX {
                        d[e] = d[c] + 1;
                        from[e] = c;
                        q.push_back(e);
                    }
                }
            }
            let next = match todo.pop() {
                Some(t) if d[t] != usize::MAX => t,
                Some(_) => continue,
                None => match (0..m).filter(|&c| on[c] && d[c] != usize::MAX && d[c] > 1).max_by_key(|&c| (d[c], Reverse(c))) {
                    Some(c) => from[c],
                    None => break,
                },
            };
            let mut c = next;
            while d[c] > 0 && d[c] != usize::MAX {
                r[c] = Use::Street;
                c = from[c];
            }
        }
        // 通りから届かない区画は使わない
        for c in 0..m {
            if r[c] == Use::House && !NB.iter().filter_map(|n| self.step(c, *n)).any(|e| r[e] == Use::Street) {
                r[c] = Use::Void;
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(n: usize, k: usize, up: f64) -> Stack {
        Stack { n: [n, n], decks: (0..k).map(|l| Deck { level: l as i32, cost: vec![1.0; n * n], up }).collect(), base: vec![0; n * n], gap: 3 }
    }

    /// どの家も通りに面し、どの層の通りもひとつながりで、上の層は下の層の上に立つ
    #[test]
    fn houses_face_streets_on_every_deck() {
        let s = flat(9, 5, 1.5);
        let t = s.build(&[(0, 4)], 260);
        for k in 0..5 {
            let c = |i: i64, j: i64| t.at(k, i, j);
            assert!(t.count(k, Use::House) > if k == 4 { 2 } else { 8 }, "層 {k} の家 {}", t.count(k, Use::House));
            for i in 0..9 {
                for j in 0..9 {
                    if c(i, j) == Use::House {
                        assert!(NB.iter().any(|d| matches!(c(i + d.0, j + d.1), Use::Street | Use::Stair)), "{k} {i} {j}");
                    }
                    if k > 0 && c(i, j) != Use::Void {
                        assert_ne!(t.at(k - 1, i, j), Use::Void, "下の層がある");
                    }
                }
            }
            let st: Vec<(i64, i64)> = (0..81).map(|x| (x / 9, x % 9)).filter(|p| matches!(c(p.0, p.1), Use::Street | Use::Stair)).collect();
            let mut seen = vec![st[0]];
            let mut i = 0;
            while i < seen.len() {
                for d in NB {
                    let q = (seen[i].0 + d.0, seen[i].1 + d.1);
                    if st.contains(&q) && !seen.contains(&q) {
                        seen.push(q);
                    }
                }
                i += 1;
            }
            assert_eq!(seen.len(), st.len(), "層 {k} の通りがつながる");
        }
        assert!((0..4).all(|k| t.stairs.iter().any(|s| s.0 == k)), "どの層にも上への階段がある");
    }

    /// 縦が安ければ積み重なり、高ければ横に広がる
    #[test]
    fn cheap_stairs_stack_up() {
        // 土地が狭い：真ん中から離れるほど高い
        let tight = |up: f64| {
            let mut s = flat(12, 6, up);
            for d in s.decks.iter_mut() {
                for (c, k) in d.cost.iter_mut().enumerate() {
                    *k = 1.0 + ((c / 12) as f64 - 5.5).hypot((c % 12) as f64 - 6.0);
                }
            }
            s
        };
        let tall = tight(0.3).build(&[(0, 66)], 120);
        let wide = tight(30.0).build(&[(0, 66)], 120);
        let top = |t: &Town| (0..6).filter(|&k| t.role[k].iter().any(|r| *r != Use::Void)).count();
        assert!(top(&tall) >= 5 && top(&wide) <= 2, "{} {}", top(&tall), top(&wide));
    }
}
