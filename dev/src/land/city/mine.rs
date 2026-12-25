//! X-64：坑道の入り口。入り口の建物の床から、そのまま地中へ下りて洞窟に入る。
//!
//! - 近くに天然の洞窟の口があれば、建物がその口を覆い、床から洞窟の 4 つ目のカプセルまで斜めのくり抜きでつなぐ
//! - 無ければ、建物の奥から坑道を掘る：斜めに下り、平らな坑道（途中に枝）の先が広間
//! - 建物の大きさは、くり抜きと洞窟が地表に開く範囲から決める（建物の外に穴が開かない）
//!
//! くり抜きは惑星の SDF の「くり抜き」（線路のトンネル・地下街と同じ。A-24）。座標はどれも惑星ローカル。

use crate::core::paint::mats;
use crate::core::buildkit::{anchored, Kit, LightOpt, Vox};
use crate::core::planet::Planet;
use crate::util::v3::{M3, V3};

use super::settlements::roof;
use super::types::*;
use super::util::*;

/// くり抜きのカプセル (a, b, 半径)
pub type Cap = (V3, V3, f64);

/// 坑道の半径・床から軸までの高さ・下り坂のきつさ
const R: f64 = 2.4;
const AXIS: f64 = 1.9;
const SLOPE: f64 = 0.48;
/// 掘る坑道の天井の上に残す岩（m）
const COVER: f64 = 2.5;
/// 建物の奥行きの上限（m）
const DEEP: usize = 20;
/// 天然の洞窟のどのカプセルへつなぐか（口から数えて）
const JOIN: [usize; 3] = [3, 4, 5];

/// 坑道の入り口 1 つ
pub struct Mouth {
    /// 敷居の真ん中（床の高さ）
    pub o: V3,
    /// 行が x・上・外向き
    pub f: M3,
    pub vox: Vec<Vox>,
    pub caps: Vec<Cap>,
    /// 半分の幅・奥行き
    pub half: i64,
    pub len: i64,
    /// 坑道の木の枠を置く所：(軸の点, 進む向き)
    pub frames: Vec<(V3, V3)>,
}

fn seg_dist(q: V3, c: &Cap) -> f64 {
    let (ab, aq) = (sub(c.1, c.0), sub(q, c.0));
    let t = (dot(aq, ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    norm(madd(aq, ab, -t)) - c.2
}

/// 点 q のいちばん近いくり抜き・天然の洞窟の面までの距離（中が負）
fn open(pl: &Planet, caps: &[Cap], q: &[V3]) -> Vec<f64> {
    let nat = if pl.earth().is_some() { pl.shape().cave_dist(q).0 } else { vec![1e9; q.len()] };
    q.iter().zip(nat).map(|(q, n)| caps.iter().map(|c| seg_dist(*q, c)).fold(n, f64::min)).collect()
}

fn flat(up: V3, v: V3) -> V3 {
    unit(madd(v, up, -dot(v, up)))
}

/// 敷居を置く：向き d の地面に、奥の向き inw で。前の地面がいちばん高い所より少し上（low より下にはしない）を床にする
fn sill(pl: &Planet, d: V3, inw: V3, low: f64) -> Option<(V3, M3)> {
    let g0 = ground(pl, &[d]).0[0];
    let z = scl(flat(d, inw), -1.0);
    let f: M3 = [cross(d, z), d, z];
    let mut dirs = vec![];
    for a in [-2.0, 0.0, 2.0] {
        for c in [-1.0, 0.0, 1.5] {
            dirs.push(unit(madd(madd(scl(d, g0), f[0], a), z, c)));
        }
    }
    let (g, w) = ground(pl, &dirs);
    if g.iter().zip(&w).any(|(g, w)| w > g) {
        return None;
    }
    let hi = g.iter().cloned().fold(f64::MIN, f64::max);
    let lo = g.iter().cloned().fold(f64::MAX, f64::min);
    (hi - lo < 3.0 && low < hi + 2.0).then(|| (scl(d, (hi + 0.1).max(low)), f))
}

/// 入り口の建物：くり抜きと洞窟が地表に開く所を全部覆う大きさにする。覆えなければ None
fn house(pl: &Planet, o: V3, f: M3, caps: &[Cap]) -> Option<(Vec<Vox>, i64, i64)> {
    let inw = scl(f[2], -1.0);
    let at = |x: f64, y: f64, z: f64| madd(madd(madd(o, f[0], x), f[1], y), inw, z);
    const W: i64 = 9;
    let nz = DEEP as i64 + 4;
    let mut dirs = vec![];
    for z in -3..nz {
        for x in -W..=W {
            dirs.push(unit(at(x as f64, 0.0, z as f64)));
        }
    }
    let (g, w) = ground(pl, &dirs);
    let q: Vec<V3> = dirs.iter().zip(&g).map(|(d, g)| scl(*d, *g)).collect();
    let d = open(pl, caps, &q);
    let ix = |x: i64, z: i64| ((z + 3) * (2 * W + 1) + x + W) as usize;
    let (mut half, mut len) = (3, 4);
    for z in -3..nz {
        for x in -W..=W {
            let k = ix(x, z);
            if d[k] < 0.4 {
                if z < 0 {
                    return None;
                }
                half = half.max(x.abs() + 1);
                len = len.max(z + 1);
            }
        }
    }
    if half > 6 || len > DEEP as i64 {
        return None;
    }
    // 地面の高さ（床から）
    let y = |x: i64, z: i64| dot(sub(q[ix(x, z)], o), f[1]);
    if (0..=len).any(|z| (-half..=half).any(|x| w[ix(x, z)] > g[ix(x, z)])) {
        return None;
    }
    let low = |x: i64, z: i64| (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))).map(|(a, b)| y((x + a).clamp(-W, W), z + b)).fold(f64::MAX, f64::min).floor() as i64 - 1;
    let mut k = Kit::new();
    // ボクセルの z は外向き（奥は負）。床の板はセル y = -1
    for z in 0..=len {
        for x in -half..=half {
            let wall = x.abs() == half || z == 0 || z == len;
            let slab = z <= 2;
            if !wall && !slab {
                continue;
            }
            let (x_, z_) = (x as f64, -z as f64);
            k.fill(x_, low(x, z).min(-1) as f64, z_, x_, -1.0, z_, "rock");
            if wall {
                k.fill(x_, 0.0, z_, x_, 0.0, z_, "rock");
                k.fill(x_, 1.0, z_, x_, 4.0, z_, "wood");
            }
        }
    }
    // くり抜き・洞窟の通る所は空ける（床の板は残す）
    let cells: Vec<[i64; 3]> = k.v.keys().copied().filter(|c| !(c[1] == -1 && c[2] >= -2)).collect();
    let cq: Vec<V3> = cells.iter().map(|c| at(c[0] as f64, c[1] as f64 + 0.5, -c[2] as f64)).collect();
    for (c, d) in cells.iter().zip(open(pl, caps, &cq)) {
        if d < 0.1 && c[2] < 0 {
            k.v.remove(c);
        }
    }
    // 間口 3 m・高さ 3 m と、太い木の枠
    k.clear(-1.0, 0.0, 0.0, 1.0, 2.0, 0.0);
    for x in [-2.0, 2.0] {
        k.fill(x, 0.0, 0.0, x, 3.0, 0.0, mats::ALU_DARK);
    }
    k.fill(-2.0, 3.0, 0.0, 2.0, 3.0, 0.0, mats::ALU_DARK);
    for x in [-1.0, 1.0] {
        k.fill(x, -1.0, -2.0, x, -1.0, 0.0, "steel"); // 線路
    }
    roof(&mut k, -half - 1, half + 1, 5, -len, 0, mats::ALU_DARK);
    let lamp = LightOpt { color: Some([1.0, 0.8, 0.5]), name: Some("坑道の明かり".into()), ..Default::default() };
    k.light(-2, 4, 1, &lamp);
    k.light(2, 4, 1, &lamp);
    for z in (2..len).step_by(5) {
        k.light(-half + 1, 4, -z, &lamp);
    }
    Some((k.voxels(), half, len))
}

/// a から b までの半径 r の坑道の上に、岩が残り、水の下を通らないか
pub fn covered(pl: &Planet, a: V3, b: V3, r: f64) -> bool {
    let n = (norm(sub(b, a)) / 3.0).ceil().max(1.0) as usize;
    let q: Vec<V3> = (0..=n).map(|k| madd(a, sub(b, a), k as f64 / n as f64)).collect();
    let (g, w) = ground(pl, &q.iter().map(|q| unit(*q)).collect::<Vec<_>>());
    (0..=n).all(|k| w[k] <= g[k] && g[k] - norm(q[k]) > r + 1.5)
}

/// 折れ線をカプセルに
fn pipe(p: &[V3], r: f64) -> Vec<Cap> {
    p.windows(2).map(|w| (w[0], w[1], r)).collect()
}

/// 折れ線の途中に step m ごとの木の枠の置き場（始まりの skip m は建物の中）
pub fn along(p: &[V3], skip: f64, step: f64) -> Vec<(V3, V3)> {
    let mut out = vec![];
    let (mut s, mut next) = (0.0, skip);
    for w in p.windows(2) {
        let (d, l) = (sub(w[1], w[0]), norm(sub(w[1], w[0])));
        while next < s + l {
            out.push((madd(w[0], d, (next - s) / l.max(1e-9)), flat(unit(w[0]), d)));
            next += step;
        }
        s += l;
    }
    out
}

/// 天然の洞窟（最初のカプセルの番号 j）の口を覆う入り口
pub fn natural(pl: &Planet, j: usize) -> Option<Mouth> {
    let e = pl.earth()?;
    let m = unit(e.cave_a[j]);
    let gm = ground(pl, &[m]).0[0];
    // カプセルは歩数ごとに全部の洞窟の分が並ぶので、同じ番号の物だけを拾う
    let chain: Vec<usize> = (j..e.cave_id.len()).filter(|&k| e.cave_id[k] == e.cave_id[j]).take(8).collect();
    for jq in JOIN {
        let Some(&jq) = chain.get(jq) else { break };
        let q = e.cave_a[jq];
        let h = flat(m, sub(q, e.cave_a[j]));
        for k in 3..=16 {
            let Some((o, f)) = sill(pl, unit(madd(scl(m, gm), h, -(k as f64))), h, 0.0) else { continue };
            let a = madd(madd(o, f[1], AXIS), f[2], -2.4);
            let b = madd(a, f[2], -1.2);
            let v = sub(q, b);
            let drop = -dot(v, f[1]);
            let run = norm(madd(v, f[1], drop));
            if drop > SLOPE * run || drop < 0.0 {
                continue;
            }
            let p = [a, b, q];
            let caps = pipe(&p, R);
            if let Some((vox, half, len)) = house(pl, o, f, &caps) {
                return Some(Mouth { o, f, vox, caps, half, len, frames: vec![] });
            }
        }
    }
    None
}

/// 掘った坑道の入り口。d：場所、out：外の向き（だいたい）。spread：外の向きから振ってよい角度。low：床の下限（中心から m）。
/// ok：建物の (敷居, 向き, 半分の幅, 奥行き) を置いてよいか
pub fn dug(pl: &Planet, d: V3, out: V3, spread: f64, low: f64, ok: &dyn Fn(V3, &M3, i64, i64) -> bool) -> Option<Mouth> {
    let f0 = frame(d, Some(out));
    let mut best: Option<Mouth> = None;
    // 真っすぐに近い向きから。小さい建物で済めば、そこで決める（向きごとに地面を何百点も測るので）
    for i in [0, -1, 1, -2, 2, -3, 3, -4, 4i64] {
        if best.as_ref().is_some_and(|b| b.len <= 8) {
            break;
        }
        let t = i as f64 / 4.0 * spread;
        let z = add(scl(f0[2], t.cos()), scl(f0[0], t.sin()));
        let Some((o, f)) = sill(pl, d, scl(z, -1.0), low) else { continue };
        if !ok(o, &f, 3, 4) {
            continue; // いちばん小さい建物も置けない
        }
        let Some((main, side)) = gallery(pl, o, &f) else { continue };
        let mut caps = pipe(&main, R);
        let end = main[main.len() - 1];
        caps.push((madd(end, f[1], 0.8), madd(madd(end, f[1], 0.8), f[2], -2.0), 4.2)); // 広間
        caps.extend(pipe(&side, 2.0));
        let Some((vox, half, len)) = house(pl, o, f, &caps) else { continue };
        if ok(o, &f, half, len) && best.as_ref().map_or(true, |b| len < b.len) {
            let mut frames = along(&main, len as f64 + 4.0, 7.0);
            frames.extend(along(&side, 5.0, 7.0));
            best = Some(Mouth { o, f, vox, caps, half, len, frames });
        }
    }
    best
}

/// 掘る坑道の (幹, 枝)：下り坂のあと、平らに 28 m（途中で少し曲がる）
fn gallery(pl: &Planet, o: V3, f: &M3) -> Option<(Vec<V3>, Vec<V3>)> {
    let inw = scl(f[2], -1.0);
    let a = madd(madd(o, f[1], AXIS), inw, 2.4);
    let b = madd(a, inw, 1.2);
    for depth in [8.0, 11.0, 14.0, 18.0] {
        let c = madd(madd(b, inw, depth / SLOPE), f[1], -depth);
        let turn = |t: f64| add(scl(inw, t.cos()), scl(f[0], t.sin()));
        let m = madd(c, inw, 12.0);
        let e = madd(m, turn(0.45), 16.0);
        let s = madd(m, turn(-0.95), 13.0);
        // 下り坂の後半と平らな坑道の上に、岩が残るか
        let (mut q, mut need) = (vec![], vec![]);
        for (p, w, r) in [(b, c, R), (c, m, R), (m, e, R), (m, s, 2.0), (e, madd(e, inw, 5.0), 5.0)] {
            for k in 0..=6 {
                let t = k as f64 / 6.0;
                if p == b && t < 0.8 {
                    continue;
                }
                let x = madd(p, sub(w, p), t);
                for side in [-1.0, 0.0, 1.0] {
                    q.push(madd(x, f[0], side * r));
                    need.push(r + COVER);
                }
            }
        }
        let dirs: Vec<V3> = q.iter().map(|q| unit(*q)).collect();
        let (g, w) = ground(pl, &dirs);
        if g.iter().zip(&w).any(|(g, w)| w > g) {
            return None; // 水の下は掘らない
        }
        if (0..q.len()).all(|k| g[k] - norm(q[k]) > need[k]) {
            return Some((vec![a, b, c, m, e], vec![m, s]));
        }
    }
    None
}

/// 坑道の木の枠（軸の点が原点。セル 1 m）
fn timber() -> Vec<Vox> {
    let mut k = Kit::new();
    for x in [-2.0, 2.0] {
        k.fill(x, -2.0, 0.0, x, 1.0, 0.0, "wood");
    }
    k.fill(-2.0, 2.0, 0.0, 2.0, 2.0, 0.0, "wood");
    k.light(0, 2, 0, &LightOpt { color: Some([1.0, 0.8, 0.5]), name: Some("坑道の明かり".into()), ..Default::default() });
    k.voxels()
}

/// 木の枠を街に置く
pub fn frames(city: &mut City, pl: &Planet, list: &[(V3, V3)]) {
    if list.is_empty() {
        return;
    }
    let vox = std::rc::Rc::new(anchored(&timber(), 3));
    for &(p, dir) in list {
        let up = unit(p);
        let f = frame(up, Some(dir));
        let org = sub(madd(madd(madd(add(pl.center, p), f[0], -0.5), f[2], -0.5), up, -0.5), city.x);
        city.blocks.push(BlockEntry {
            bld: -1,
            kind: BlockKind::Voxels { voxels: vox.clone(), rot: crate::util::v3::transpose(&f), size: 1.0, name: "坑道の枠".into() },
            origin: Some(org),
            radius: 5.0,
        });
    }
}

/// 坑道の入り口のある街か
pub fn has(c: &City) -> bool {
    c.blocks.iter().any(|b| matches!(&b.kind, BlockKind::Voxels { name, .. } if name == NAME))
}

/// 入り口の建物の名前
pub const NAME: &str = "坑道の入り口";

/// 入り口の建物と坑道を街に置く
pub fn place(city: &mut City, pl: &Planet, m: Mouth) {
    let base = sub(add(pl.center, m.o), city.x);
    // ボクセルの床の上の面は y = 0（shopfront::put はセル 0 の上の面が基準なので 1 段下げて渡す）
    let vox: Vec<Vox> = m.vox.into_iter().map(|(c, a, d)| ([c[0], c[1] + 1, c[2]], a, d)).collect();
    super::shopfront::put(city, vox, base, m.f, -1, m.half.max(m.len) as f64 * 1.5 + 8.0, NAME);
    super::shopfront::front_steps(city, pl, base, m.f, 0.5, 1.5, 0);
    frames(city, pl, &m.frames);
    city.bores.splice(0..0, m.caps);
}
