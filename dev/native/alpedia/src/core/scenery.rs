//! 景色の箱（ボクセルではない、軽い建物・崖・街）と、惑星の表面の地図。シナリオ・場所の MOD が使う。担当：惑星。
//!
//! - 地図 `Map`：惑星の表面の座標 (x, z) [m]。原点の向き up0 と、その点での前 fwd0。
//! - `Scenery`：箱の集まり（1 か所）。世界座標の箱（中心 c・軸 a（行が軸）・半分の大きさ e）。
//!   惑星の地形（掘った跡は含まない）から毎回同じ形に作る（セーブには入らない）。プレイヤー・構築物は当たって上に乗れる。
//! - MOD の Addon は `colliders`・`raycast`・`push_sphere` の口で、ここの関数（`colliders`・`raycast_hit`・`push_sphere`）を呼ぶ。

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;

use crate::core::hooks::{Collider, Hit, Owner, Push};
use crate::core::planet::Planet;
use crate::phys::shape_api::PlanetShape;
use crate::util::v3::{self, M3, V3};
use crate::util::val::json;
use crate::util::Val;

// ---- 色（景色の箱）
pub const ROCK: V3 = [0.46, 0.42, 0.38];
pub const ROCK2: V3 = [0.40, 0.37, 0.34];
pub const ROCK3: V3 = [0.52, 0.47, 0.41];
pub const CONC: V3 = [0.62, 0.62, 0.60];
pub const DARK: V3 = [0.22, 0.23, 0.26];
pub const METAL: V3 = [0.55, 0.58, 0.62];
pub const WHITE: V3 = [0.88, 0.89, 0.90];
pub const ORANGE: V3 = [0.95, 0.45, 0.12];
pub const RED: V3 = [0.80, 0.16, 0.14];
pub const NAVY: V3 = [0.12, 0.18, 0.35];
pub const MOON_G: V3 = [0.50, 0.50, 0.53];
pub const GLASS: V3 = [0.55, 0.78, 0.92];
/// 明かり（窓・街灯）
pub const WARM: V3 = [1.0, 0.82, 0.45];
pub const CYAN: V3 = [0.25, 0.95, 1.0];
pub const PINK: V3 = [1.0, 0.3, 0.78];
pub const GREEN: V3 = [0.35, 1.0, 0.5];
pub const LIME: V3 = [0.6, 1.0, 0.3];
pub const REDL: V3 = [1.0, 0.2, 0.15];
/// 消えている明かり
pub const OFF: V3 = [0.16, 0.16, 0.18];

/// v の向きの単位ベクトル
pub fn unit(a: V3) -> V3 {
    let n = v3::norm(a);
    [a[0] / n, a[1] / n, a[2] / n]
}

/// 惑星の表面の地図
#[derive(Clone)]
pub struct Map {
    /// 惑星の番号（world.planets）
    pub planet: usize,
    /// 惑星の地形（中心は公転で動く）
    pub shape: Arc<PlanetShape>,
    pub radius: f64,
    /// ストーリーの不時着の跡（惑星の中心から [x, y, z, 半径]）
    pub craters: Vec<[f64; 4]>,
    pub up0: V3,
    pub fwd0: V3,
    pub right0: V3,
}

impl Map {
    /// planet：惑星、index：その番号、up0：原点の向き、fwd0：前の向き（up0 に垂直にする）
    pub fn new(planet: &Planet, index: usize, up0: V3, fwd0: V3, craters: Vec<[f64; 4]>) -> Map {
        let u = unit(up0);
        let f = unit(v3::madd(fwd0, u, -v3::dot(fwd0, u)));
        let r = v3::cross(u, f);
        Map { planet: index, shape: planet.shape_arc(), radius: planet.radius, craters, up0: u, fwd0: f, right0: r }
    }
    /// 惑星の中心（今）
    pub fn center(&self) -> V3 {
        self.shape.center()
    }
    /// 地図の (x, z) の向き
    pub fn dir(&self, x: f64, z: f64) -> V3 {
        let (u, f, r) = (self.up0, self.fwd0, self.right0);
        let rad = self.radius;
        unit([u[0] * rad + r[0] * x + f[0] * z, u[1] * rad + r[1] * x + f[1] * z, u[2] * rad + r[2] * x + f[2] * z])
    }
    /// 方向の地表の半径（元の地形から、不時着の跡を削ったもの。プレイヤーが掘った所は含まない）
    pub fn radius_at(&self, dirs: &[V3]) -> Vec<f64> {
        let mut r: Vec<f64> = self.shape.sample(dirs).iter().map(|s| s[0]).collect();
        for k in &self.craters {
            let c = [k[0], k[1], k[2]];
            let cr2 = k[3] * k[3];
            for (i, dd) in dirs.iter().enumerate() {
                let dc = v3::dot(*dd, c);
                let disc = dc * dc - v3::dot(c, c) + cr2;
                let s = disc.max(0.0).sqrt();
                let (lo, hi) = (dc - s, dc + s);
                if disc > 0.0 && r[i] > lo && r[i] <= hi {
                    r[i] = lo;
                }
            }
        }
        r
    }
    /// 地表の点と、その点の上方向
    pub fn ground(&self, x: f64, z: f64, lift: f64) -> (V3, V3) {
        let d = self.dir(x, z);
        let r = self.radius_at(&[d])[0];
        (v3::madd(self.center(), d, r + lift), d)
    }
    /// (x, z) に立てた向き [右, 上, 前]（ワールド方向）。yaw は左回り（度）
    pub fn frame(&self, x: f64, z: f64, yaw: f64) -> [V3; 3] {
        let up = self.dir(x, z);
        let f0 = self.fwd0;
        let f = unit(v3::madd(f0, up, -v3::dot(f0, up)));
        let r = v3::cross(up, f);
        let a = yaw.to_radians();
        let f2 = v3::sub(v3::scl(f, a.cos()), v3::scl(r, a.sin()));
        let r2 = v3::cross(up, f2);
        [r2, up, f2]
    }
    /// frame を行列に（列が 右・上・前。構築物の向き R と同じ形）
    pub fn frame_matrix(&self, x: f64, z: f64, yaw: f64) -> M3 {
        cols(self.frame(x, z, yaw))
    }
    /// 点 p の地表の、base から up 方向の高さ
    pub fn height(&self, p: &[V3], up: V3, base: V3) -> Vec<f64> {
        let c = self.center();
        let dirs: Vec<V3> = p.iter().map(|q| unit(v3::sub(*q, c))).collect();
        let r = self.radius_at(&dirs);
        dirs.iter().zip(r.iter()).map(|(d, rr)| v3::dot(v3::sub(v3::madd(c, *d, *rr), base), up)).collect()
    }
}

/// 3 本の向きを列にした行列
pub fn cols(f: [V3; 3]) -> M3 {
    [[f[0][0], f[1][0], f[2][0]], [f[0][1], f[1][1], f[2][1]], [f[0][2], f[1][2], f[2][2]]]
}

/// 景色の箱 1 つ
#[derive(Clone, Debug)]
pub struct Part {
    pub c: V3,
    /// 軸（行が 右・上・前）
    pub a: M3,
    /// 半分の大きさ
    pub e: V3,
    pub color: V3,
    /// 光る色（無ければ None）
    pub glow: Option<V3>,
    /// まとめて点け消しする名前
    pub group: Option<String>,
    pub collide: bool,
    /// 点滅（MOD の決めた値。無ければ null）
    pub blink: Val,
    /// 触れる物の名前（E で on_scenery_talk）
    pub tag: Option<String>,
}

/// Scenery::box の細かい指定（既定は Default）
#[derive(Clone, Debug)]
pub struct BoxOpt {
    pub y0: f64,
    pub yaw: f64,
    pub color: Option<V3>,
    pub glow: Option<V3>,
    pub group: Option<String>,
    pub collide: bool,
    pub blink: Val,
    pub tag: Option<String>,
    /// 地面に合わせる（坂でも浮かないように、いちばん低い所まで下ろす）
    pub ground: bool,
    pub pitch: f64,
    pub roll: f64,
    pub sink: f64,
}

impl Default for BoxOpt {
    fn default() -> Self {
        BoxOpt { y0: 0.0, yaw: 0.0, color: None, glow: None, group: None, collide: true, blink: Val::Null, tag: None, ground: true,
                 pitch: 0.0, roll: 0.0, sink: 0.4 }
    }
}

/// 景色の箱の集まり（1 つの惑星の 1 か所）。finish() で中心・半径・tags を作る
#[derive(Clone)]
pub struct Scenery {
    pub id: String,
    pub map: Option<Map>,
    pub parts: Vec<Part>,
    /// 目印の点（名前 → 世界座標）
    pub points: IndexMap<String, V3>,
    /// 箱全部の真ん中と、それを囲む球の半径（finish で決まる）
    pub center: V3,
    pub radius: f64,
    /// tag → 箱の番号
    pub tags: HashMap<String, usize>,
    /// follow で前に見た惑星の中心
    pc: Option<V3>,
}

impl Scenery {
    pub fn new(id: &str, map: Option<Map>) -> Scenery {
        Scenery { id: id.into(), map, parts: vec![], points: IndexMap::new(), center: [f64::NAN; 3], radius: f64::NEG_INFINITY,
                  tags: HashMap::new(), pc: None }
    }

    fn push_part(&mut self, c: V3, a: M3, e: V3, o: &BoxOpt) -> usize {
        self.parts.push(Part { c, a, e, color: o.color.unwrap_or(CONC), glow: o.glow, group: o.group.clone(), collide: o.collide,
                               blink: o.blink.clone(), tag: o.tag.clone() });
        self.parts.len() - 1
    }

    /// 地図の (x, z) に、幅 w・高さ h・奥行き d の箱。地図が無ければ Err
    pub fn add_box(&mut self, x: f64, z: f64, w: f64, h: f64, d: f64, o: &BoxOpt) -> Result<usize, String> {
        let m = self.map.as_ref().ok_or("景色に地図がありません")?;
        let [rv, up, fv] = m.frame(x, z, o.yaw);
        let base = v3::madd(m.center(), up, m.radius);
        let (bottom, top);
        if o.ground {
            let (hw, hd) = (w / 2.0, d / 2.0);
            let pts = [[0.0, 0.0], [-hw, -hd], [hw, -hd], [-hw, hd], [hw, hd], [-hw, 0.0], [hw, 0.0], [0.0, -hd], [0.0, hd]];
            let p: Vec<V3> = pts.iter().map(|q| v3::madd(v3::madd(base, rv, q[0]), fv, q[1])).collect();
            let hs = m.height(&p, up, base);
            let hc = hs[0];
            let hmin = hs.iter().copied().fold(f64::INFINITY, f64::min);
            bottom = if o.y0 > 0.05 { hc + o.y0 } else { hmin.min(hc + o.y0) - o.sink };
            top = hc + o.y0 + h;
        } else {
            let g0 = m.height(&[base], up, base)[0];
            bottom = g0 + o.y0;
            top = g0 + o.y0 + h;
        }
        // R の列が 右・上・前
        let mut rm = cols([rv, up, fv]);
        if o.pitch != 0.0 || o.roll != 0.0 {
            let (p, r) = (o.pitch.to_radians(), o.roll.to_radians());
            let rx = [[1.0, 0.0, 0.0], [0.0, p.cos(), -p.sin()], [0.0, p.sin(), p.cos()]];
            let rz = [[r.cos(), -r.sin(), 0.0], [r.sin(), r.cos(), 0.0], [0.0, 0.0, 1.0]];
            rm = v3::mm(&v3::mm(&rm, &rx), &rz);
        }
        let c = v3::madd(base, up, (bottom + top) / 2.0);
        let a = v3::transpose(&rm);
        Ok(self.push_part(c, a, [w / 2.0, (top - bottom) / 2.0, d / 2.0], o))
    }

    /// 世界座標の中心 c・向き r（列が 右・上・前）・半分の大きさ e の箱（o の color・glow・group・collide・blink・tag を使う）
    pub fn raw(&mut self, c: V3, r: &M3, e: V3, o: &BoxOpt) -> usize {
        self.push_part(c, v3::transpose(r), e, o)
    }

    /// 目印の点（世界座標）
    pub fn point_raw(&mut self, name: &str, p: V3) -> V3 {
        self.points.insert(name.into(), p);
        p
    }
    /// 目印の点（地図の (x, z) の地面から y 上）
    pub fn point(&mut self, name: &str, x: f64, z: f64, y: f64) -> Result<V3, String> {
        let m = self.map.as_ref().ok_or("景色に地図がありません")?;
        let (p, up) = m.ground(x, z, 0.0);
        let v = v3::madd(p, up, y);
        self.points.insert(name.into(), v);
        Ok(v)
    }

    /// 箱を並べ終えた：中心・半径・tags を作る
    pub fn finish(&mut self) -> &mut Self {
        let n = self.parts.len();
        let mut cen = [0.0; 3];
        for p in &self.parts {
            for a in 0..3 {
                cen[a] += p.c[a] / n as f64;
            }
        }
        if n == 0 {
            cen = [f64::NAN; 3];
        }
        self.center = cen;
        let mut radius = f64::NEG_INFINITY;
        for p in &self.parts {
            radius = radius.max(v3::dist(p.c, cen) + v3::norm(p.e));
        }
        self.radius = radius + 1.0;
        self.tags.clear();
        for (k, p) in self.parts.iter().enumerate() {
            if let Some(t) = p.tag.as_ref().filter(|t| !t.is_empty()) {
                self.tags.insert(t.clone(), k);
            }
        }
        if let Some(m) = &self.map {
            self.pc = Some(m.center());
        }
        self
    }

    /// 地図の惑星が公転で動いた分だけ、箱・中心・目印を動かす（L-08。ワールドの公転の処理から毎ティック呼ぶ）
    pub fn follow(&mut self) {
        let Some(m) = &self.map else { return };
        let pc = m.center();
        let Some(prev) = self.pc else {
            self.pc = Some(pc);
            return;
        };
        let d = v3::sub(pc, prev);
        if d == [0.0; 3] {
            return;
        }
        self.pc = Some(pc);
        for p in &mut self.parts {
            p.c = v3::add(p.c, d);
        }
        self.center = v3::add(self.center, d);
        for (k, v) in self.points.iter_mut() {
            // 「…_up」は向き（発着場の上向きなど）：位置ではないので動かさない
            if !k.ends_with("_up") {
                *v = v3::add(*v, d);
            }
        }
    }

    /// 当たる箱があるか
    pub fn any_collide(&self) -> bool {
        self.parts.iter().any(|p| p.collide)
    }
}

/// 構築物の範囲 lo〜hi（+margin）にかかる箱（持ち主は addon の名前と景色の id、part は箱の番号）
pub fn colliders(scenes: &[Scenery], addon: &str, lo: V3, hi: V3, margin: f64) -> Vec<Collider> {
    let ctr = v3::scl(v3::add(lo, hi), 0.5);
    let half = v3::dist(hi, lo) / 2.0;
    let mut out = vec![];
    for s in scenes {
        if !(v3::dist(ctr, s.center) <= s.radius + half + margin) {
            continue;
        }
        for (k, p) in s.parts.iter().enumerate() {
            if !p.collide {
                continue;
            }
            let rb = v3::norm(p.e);
            if (0..3).all(|a| p.c[a] + rb + margin > lo[a] && p.c[a] - rb - margin < hi[a]) {
                out.push(Collider { owner: Owner::fixed(addon, &s.id), c: p.c, a: p.a, e: p.e, part: k as i64 });
            }
        }
    }
    out
}

/// 視線と景色の箱：いちばん手前の (景色の番号, t, 箱の番号, 法線) か None
pub fn raycast(scenes: &[Scenery], o: V3, d: V3, max_t: f64) -> Option<(usize, f64, usize, V3)> {
    let mut best: Option<(usize, f64, usize, V3)> = None;
    for (si, s) in scenes.iter().enumerate() {
        if s.parts.is_empty() || v3::dist(o, s.center) > s.radius + max_t {
            continue;
        }
        let c: Vec<V3> = s.parts.iter().map(|p| p.c).collect();
        let a: Vec<M3> = s.parts.iter().map(|p| p.a).collect();
        let e: Vec<V3> = s.parts.iter().map(|p| p.e).collect();
        if let Some((t, k, n)) = crate::phys::geomq::ray_boxes(o, d, &c, &a, &e, max_t) {
            if best.as_ref().map_or(true, |b| t < b.1) {
                best = Some((si, t, k as usize, n));
            }
        }
    }
    best
}

/// Addon::raycast の中身：当たった景色の箱の Hit（kind・t・point・normal。addon は景色の id、extra に part・placeable・tag）
pub fn raycast_hit(scenes: &[Scenery], kind: &str, o: V3, d: V3, max_t: f64) -> Option<Hit> {
    let (si, t, k, n) = raycast(scenes, o, d, max_t)?;
    let s = &scenes[si];
    let tag = s.parts[k].tag.clone().map(Val::String).unwrap_or(Val::Null);
    Some(Hit {
        kind: kind.into(),
        t,
        point: v3::madd(o, d, t),
        normal: n,
        addon: Some(s.id.clone()),
        extra: json!({"part": k, "placeable": true, "tag": tag}),
        ..Default::default()
    })
}

/// 球（中心 center・半径 r）を箱 cols から押し出す（cols は Addon::colliders で集めた物。MOD が上書きできる）
pub fn push_sphere(cols: &[Collider], center: V3, r: f64) -> Vec<Push> {
    let mut out = vec![];
    for col in cols {
        let a: Vec<f64> = col.a.iter().flatten().copied().collect();
        let (mut dd, mut nn, mut kk) = (vec![0.0; 1], vec![0.0; 3], vec![0i64; 1]);
        crate::phys::kernels::box_sdf(&center, &col.c, &a, &col.e, &mut dd, &mut nn, &mut kk);
        if dd[0] < r {
            let n = [nn[0], nn[1], nn[2]];
            out.push(Push { push: v3::scl(n, r - dd[0]), normal: n, owner: col.owner.clone() });
        }
    }
    out
}

/// 景色の箱に球を押し出す（colliders で集めてから push_sphere）
pub fn push_sphere_scenes(scenes: &[Scenery], addon: &str, center: V3, r: f64) -> Vec<Push> {
    let lo = v3::sub(center, [r; 3]);
    let hi = v3::add(center, [r; 3]);
    push_sphere(&colliders(scenes, addon, lo, hi, 1.0), center, r)
}

/// 点 p の、景色の箱（当たる物）までの符号付き距離（箱が無ければ +inf）
pub fn box_sdf_min(scenes: &[Scenery], p: &[V3]) -> Vec<f64> {
    let mut d = vec![f64::INFINITY; p.len()];
    if p.is_empty() {
        return d;
    }
    let pf: Vec<f64> = p.iter().flatten().copied().collect();
    for sc in scenes {
        if sc.map.is_none() || !sc.any_collide() || v3::dist(p[0], sc.center) >= sc.radius + 10.0 {
            continue;
        }
        let parts: Vec<&Part> = sc.parts.iter().filter(|x| x.collide).collect();
        let c: Vec<f64> = parts.iter().flat_map(|x| x.c).collect();
        let a: Vec<f64> = parts.iter().flat_map(|x| x.a.iter().flatten().copied().collect::<Vec<_>>()).collect();
        let e: Vec<f64> = parts.iter().flat_map(|x| x.e).collect();
        if let Ok((dd, _, _)) = crate::phys::kern_api::box_sdf(&pf, &c, &a, &e) {
            for (x, y) in d.iter_mut().zip(dd) {
                *x = x.min(y);
            }
        }
    }
    d
}
