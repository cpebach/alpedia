//! 地形の名所：惑星の地形の一部を、現実の名所をもとにした形にする。
//!
//! どこに置くかは種から決まる（`crate::core::landmarks`。気候・標高・海岸・川を見て、その名所がありそうな所を選ぶ）。
//! ここは形だけを決める。どの形も **その土地の高さ h に足す・h を刻む** ので、まわりの地形から浮かない。
//! 縁は円ではなく、フラクタルなノイズで入り組んだ形（半径の 0.45〜1 倍。A-36）。
//!
//! 川との約束：川のそばでは名所の形を弱めて、もとの地形の高さのままにする。だから川は名所の中も切れずに流れる
//! （峡谷は台地を持ち上げ、川の高さはそのまま残した物）。名所が自分で持つ流れ（段々の湖・テプイの滝）は [`Stream`] で、
//! 水面は上流から下流へ必ず下がり、上の端と下の端は川・池につながる。
//!
//! 種類（現実の名所をもとにした形）：
//!   tepui          テーブル状の山（カナイマ国立公園）         pillars       砂岩の石柱の林（武陵源）
//!   travertine     白い石灰棚と水たまり（ヒエラポリス）       basalt        六角柱の玄武岩の海岸（ジャイアンツコーズウェイ）
//!   dune_lagoons   白い砂丘の間の湖（レンソイス）             cascade_lakes 段々に続く湖（プリトヴィツェ）
//!   star_dunes     赤い大砂丘（ナミブ砂海）                   karst_sea     海から立つ石灰岩の塔（ハロン湾）
//!   high_mountains 雪の高い山脈（ヒマラヤ）                   canyon        地層の縞の大峡谷（グランドキャニオン）
//!   monolith       赤い平原に 1 つだけ立つ一枚岩（ウルル）

use crate::phys::planet::{fbm_pub as fbm, ridged_pub as ridged};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Tepui,
    Pillars,
    Travertine,
    Basalt,
    DuneLagoons,
    CascadeLakes,
    StarDunes,
    KarstSea,
    HighMountains,
    Canyon,
    Monolith,
}

impl Kind {
    pub fn from_name(s: &str) -> Option<Kind> {
        Some(match s {
            "tepui" => Kind::Tepui,
            "pillars" => Kind::Pillars,
            "travertine" => Kind::Travertine,
            "basalt" => Kind::Basalt,
            "dune_lagoons" => Kind::DuneLagoons,
            "cascade_lakes" => Kind::CascadeLakes,
            "star_dunes" => Kind::StarDunes,
            "karst_sea" => Kind::KarstSea,
            "high_mountains" => Kind::HighMountains,
            "canyon" => Kind::Canyon,
            "monolith" => Kind::Monolith,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        use Kind::*;
        match self {
            Tepui => "tepui",
            Pillars => "pillars",
            Travertine => "travertine",
            Basalt => "basalt",
            DuneLagoons => "dune_lagoons",
            CascadeLakes => "cascade_lakes",
            StarDunes => "star_dunes",
            KarstSea => "karst_sea",
            HighMountains => "high_mountains",
            Canyon => "canyon",
            Monolith => "monolith",
        }
    }
    pub fn index(self) -> i64 {
        self as i64
    }
    pub fn from_index(i: i64) -> Option<Kind> {
        use Kind::*;
        [Tepui, Pillars, Travertine, Basalt, DuneLagoons, CascadeLakes, StarDunes, KarstSea, HighMountains, Canyon, Monolith]
            .get(i as usize)
            .copied()
    }
}

/// 流れ（段々の湖・滝のある沢）の 1 点。水面 level は次の点まで同じ（段は滝になる）
#[derive(Clone, Copy, Debug)]
pub struct StreamPt {
    /// 向き（惑星ローカルの単位ベクトル）
    pub d: [f64; 3],
    /// 水面の高さ（m。基準の半径から）
    pub level: f64,
    /// 水面の幅の半分（m）
    pub half: f64,
}

/// 名所が持つ流れ：上流から下流へ並んだ点。地面を刻んで水を入れる
#[derive(Clone, Debug, Default)]
pub struct Stream {
    pub pts: Vec<StreamPt>,
    /// 点ごとの岸の高さ（水面より低くならない）
    bank: Vec<f64>,
    /// 両端を川につなぐ（つなぎ目の 40 m で、もとの川の形になじませる）か：(上の端, 下の端)
    pub joins: (bool, bool),
    /// 中心の向きと、流れ全体を含む円の半径（m）
    pub c: [f64; 3],
    pub reach: f64,
}

/// 流れの岸の幅（m）：水際から上がりきるまでと、もとの地形にもどるまで
const BANK: f64 = 6.0;
const BLEND: f64 = 60.0;

impl Stream {
    pub fn new(pts: Vec<StreamPt>, joins: (bool, bool), r_planet: f64) -> Stream {
        let mut c = [0.0; 3];
        for p in &pts {
            for k in 0..3 {
                c[k] += p.d[k];
            }
        }
        let n = dot(c, c).sqrt().max(1e-12);
        let c = [c[0] / n, c[1] / n, c[2] / n];
        let reach = pts.iter().map(|p| dot(p.d, c).clamp(-1.0, 1.0).acos() * r_planet + p.half).fold(0.0, f64::max) + BANK + BLEND;
        // 岸の高さ：段の上の水面から 0.35 の傾きで下る（段の横に崖の筋を作らない）
        let mut bank: Vec<f64> = pts.iter().map(|p| p.level).collect();
        for k in 1..pts.len() {
            // 段々の湖だけ（急な沢では、土手が壁のように残ってしまう）
            if joins == (true, true) {
                let l = dot(pts[k - 1].d, pts[k].d).clamp(-1.0, 1.0).acos() * r_planet;
                bank[k] = pts[k].level.max(pts[k - 1].level).max(bank[k - 1] - 0.35 * l);
            }
        }
        Stream { pts, bank, joins, c, reach }
    }

    /// 水面 a の点から次の b の点へ、段になって落ちるか
    fn step(&self, a: f64, b: f64) -> bool {
        a - b > if self.joins == (true, true) { 0.0 } else { 8.0 }
    }

    /// 点 d にいちばん近い流れの所：(流れまでの距離 m, 水面, 幅の半分, 上の端からの距離 m, 下の端までの距離 m, 岸の高さ)
    fn near(&self, d: [f64; 3], r_planet: f64) -> Option<[f64; 6]> {
        if self.pts.len() < 2 || dot(d, self.c) < (self.reach / r_planet).min(3.0).cos() {
            return None;
        }
        let mut best = (f64::INFINITY, 0.0, 0.0, 0.0, 0.0);
        let mut s = 0.0;
        for (w, bk) in self.pts.windows(2).zip(self.bank.windows(2)) {
            let (a, b) = (w[0].d, w[1].d);
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l2 = dot(ab, ab).max(1e-18);
            let q = [d[0] - a[0], d[1] - a[1], d[2] - a[2]];
            let t = (dot(q, ab) / l2).clamp(0.0, 1.0);
            let v = [q[0] - ab[0] * t, q[1] - ab[1] * t, q[2] - ab[2] * t];
            let x = dot(v, v).sqrt() * r_planet;
            let l = l2.sqrt() * r_planet;
            if x < best.0 {
                // 段（湖の堰・滝）は段のまま、急な沢は川と同じく斜めの水面
                let lv = if self.step(w[0].level, w[1].level) { w[0].level } else { mix(w[0].level, w[1].level, t) };
                best = (x, lv, mix(w[0].half, w[1].half, t), s + l * t, mix(bk[0], bk[1], t).max(lv));
            }
            s += l;
        }
        let (x, level, half, at, bank) = best;
        if x > half + BANK + BLEND { None } else { Some([x, level, half, at, s - at, bank]) }
    }

    /// 流れの所の (地面の高さ, 水面)。h・w：もとの地面と水面。流れの外なら None
    pub fn apply(&self, d: [f64; 3], r_planet: f64, h: f64, w: f64) -> Option<(f64, f64)> {
        let [x, level, half, s0, s1, bank] = self.near(d, r_planet)?;
        let up = if self.joins.0 { ss(0.0, 40.0, s0) } else { 1.0 };
        let dn = if self.joins.1 { ss(0.0, 40.0, s1) } else { 1.0 };
        let we = up * dn;
        let deep = (half * 0.12).clamp(0.6, 3.5);
        // もとの川の川底は、流れの岸の外では埋める（乾いた川底が残らないように）
        let land = if w > h { w + 0.8 } else { h };
        let (g, wet) = if x < half {
            (level - 0.4 - deep * (1.0 - (x / half).powi(2)), true)
        } else if x < half + BANK {
            (level - 0.4 + 1.6 * (x - half) / BANK, true)
        } else {
            let y = x - half - BANK;
            (mix(mix(level, bank, ss(0.0, 10.0, y)) + 1.2, land, ss(0.0, BLEND, y)), false)
        };
        let g = mix(if wet || we < 0.5 { h } else { land }, g, we);
        let w = if we < 0.5 { w } else if wet { level } else { -1e9 };
        Some((g, w))
    }

    /// 滝 [上の点 xyz, 下の点 xyz, 幅]：水面が段になって 1.5 m より大きく下がる所
    pub fn falls(&self, r_planet: f64) -> Vec<[f64; 7]> {
        let pos = |d: [f64; 3], h: f64| [d[0] * (r_planet + h), d[1] * (r_planet + h), d[2] * (r_planet + h)];
        let mut out = vec![];
        for k in 1..self.pts.len() {
            let (a, b) = (&self.pts[k - 1], &self.pts[k]);
            if a.level - b.level > 1.5 && self.step(a.level, b.level) {
                let nx = self.pts.get(k + 1).map_or(b.d, |n| {
                    let m = [b.d[0] * 0.4 + n.d[0] * 0.6, b.d[1] * 0.4 + n.d[1] * 0.6, b.d[2] * 0.4 + n.d[2] * 0.6];
                    let l = dot(m, m).sqrt();
                    [m[0] / l, m[1] / l, m[2] / l]
                });
                let (p, q) = (pos(b.d, a.level), pos(nx, b.level));
                out.push([p[0], p[1], p[2], q[0], q[1], q[2], b.half * 1.7]);
            }
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct Feature {
    pub kind: Kind,
    pub name: String,
    /// 中心の向き（惑星ローカルの単位ベクトル）と、表面の向き e1（x）・e2（z）
    pub dir: [f64; 3],
    pub e1: [f64; 3],
    pub e2: [f64; 3],
    /// 半径（m。地表に沿って）と、高さの目安（m）
    pub radius: f64,
    pub height: f64,
    pub seed: i64,
    /// 置いた所の土地の高さ（m。平らな頂・湖の水面の基準）
    pub base: f64,
    /// 名所が持つ流れ（段々の湖・テプイの滝の沢）
    pub streams: Vec<Stream>,
}

/// 地表の色・草木（feature_paint の戻り値）
#[derive(Clone, Copy, Debug, Default)]
pub struct Paint {
    pub rgb: [f64; 3],
    /// 色をどれだけ使うか（0〜1）
    pub w: f64,
    /// 草木を生やさない度合い（0〜1）
    pub bare: f64,
    /// 生やす木の種類（vegetation.rs の絵の番号。-1 は気候のまま）
    pub tree: i64,
    /// 木の数を増やす割合（0 は気候のまま、1 で 2 倍、-0.5 で半分。A-36）
    pub lush: f64,
}

#[inline]
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
#[inline]
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
#[inline]
fn hash2(i: i64, j: i64, s: i64) -> f64 {
    let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (s as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}
/// 2 次元のノイズ（局所の座標 (x, z) を波長 w m で）
#[inline]
fn n2(x: f64, z: f64, w: f64, seed: i64, oct: i64) -> f64 {
    fbm([x / w, z / w, seed as f64 * 0.37], seed, oct)
}
#[inline]
fn r2(x: f64, z: f64, w: f64, seed: i64, oct: i64) -> f64 {
    ridged([x / w, z / w, seed as f64 * 0.41], seed, oct)
}
/// 段々（地層・棚）：x を step ごとの段に。段の間の崖は edge（0〜1）の幅
#[inline]
fn steps(x: f64, step: f64, edge: f64) -> f64 {
    let y = x / step;
    let f = y.floor();
    (f + ss(1.0 - edge, 1.0, y - f)) * step
}

/// 円柱・塔を並べる：セル cell m ごとに、確率 p で、半径 r0〜r1・高さ h0〜h1 の柱。(柱の高さの形, 一番近い柱の中心までの距離 ÷ 半径)
fn columns(x: f64, z: f64, cell: f64, p: f64, r: (f64, f64), h: (f64, f64), seed: i64, round: f64) -> (f64, f64) {
    let (ci, cj) = ((x / cell).floor() as i64, (z / cell).floor() as i64);
    let mut best = 0.0f64;
    let mut near = 9.0f64;
    for di in -1..=1 {
        for dj in -1..=1 {
            let (i, j) = (ci + di, cj + dj);
            if hash2(i, j, seed) > p {
                continue;
            }
            let cx = (i as f64 + 0.2 + 0.6 * hash2(i, j, seed + 1)) * cell;
            let cz = (j as f64 + 0.2 + 0.6 * hash2(i, j, seed + 2)) * cell;
            let rr = mix(r.0, r.1, hash2(i, j, seed + 3));
            let hh = mix(h.0, h.1, hash2(i, j, seed + 4).powf(0.7));
            // 少しでこぼこな輪郭
            let ang = (z - cz).atan2(x - cx);
            let wob = 1.0 + 0.15 * (ang * 3.0 + hash2(i, j, seed + 5) * 6.28).sin() + 0.08 * (ang * 7.0).sin();
            let d = ((x - cx).powi(2) + (z - cz).powi(2)).sqrt() / (rr * wob);
            near = near.min(d);
            if d < 1.0 {
                // 側面は急、上は丸み（round：上の丸みの割合）
                let top = hh * (1.0 - round * d * d);
                let side = ss(1.0, 0.86, d);
                best = best.max(top * side);
            }
        }
    }
    (best, near)
}

impl Feature {
    /// 点 d（単位ベクトル）の局所の座標 (x, z, 中心からの距離 ÷ 半径)。範囲の外なら None
    #[inline]
    pub fn local(&self, d: [f64; 3], r_planet: f64) -> Option<(f64, f64, f64)> {
        let c = dot(d, self.dir);
        if c < (self.radius * 1.02 / r_planet).min(3.0).cos() {
            return None;
        }
        let x = dot(d, self.e1) * r_planet;
        let z = dot(d, self.e2) * r_planet;
        let u = c.clamp(-1.0, 1.0).acos() * r_planet / self.radius;
        if u >= 1.0 {
            return None;
        }
        // 縁の形（A-36）：円のままだとまわりの地形から浮くので、半径をフラクタルなノイズで 0.45〜1 倍に縮めて
        // 入り組んだ形にする（海岸線のように、大きな出っ張り・入り江から細かいぎざぎざまで）
        let u = u / self.edge(x, z);
        if u >= 1.0 {
            return None;
        }
        Some((x, z, u))
    }

    /// 向き (x, z) の縁の半径（半径の何倍か。0.45〜1）：ずらした座標（domain warping）の 6 オクターブのノイズ
    #[inline]
    fn edge(&self, x: f64, z: f64) -> f64 {
        let r = self.radius;
        let s = self.seed + 77;
        let wx = x + (n2(x, z, r * 0.6, s + 1, 3) - 0.5) * r * 0.9;
        let wz = z + (n2(x, z, r * 0.6, s + 2, 3) - 0.5) * r * 0.9;
        let big = (n2(wx, wz, r * 0.55, s, 6) - 0.5) / 0.12;
        let fine = (n2(x, z, r * 0.07, s + 3, 4) - 0.5) / 0.12;
        (0.8 + big * 0.11 + fine * 0.03).clamp(0.45, 1.0)
    }

    /// 点 d がこの名所の地形になっている度合い（0〜1）
    pub fn weight(&self, d: [f64; 3], r_planet: f64) -> f64 {
        match self.local(d, r_planet) { Some((_, _, u)) => Self::blend(u), None => 0.0 }
    }

    /// まわりの地形となめらかにつなぐ重み（中心 1、縁の半径の 0.75〜1 で 0 へ）
    #[inline]
    fn blend(u: f64) -> f64 {
        1.0 - ss(0.75, 1.0, u)
    }

    /// 台地になっている度合い（テプイ。0〜1）
    fn mesa(&self, x: f64, z: f64, u: f64) -> f64 {
        let s = self.seed;
        // 真ん中には、どの種でも台地が 1 つはある
        ss(0.555, 0.568, n2(x, z, 1100.0, s, 4) + 0.09 * (1.0 - ss(0.12, 0.42, u)) + (n2(x, z, 140.0, s + 9, 2) - 0.5) * 0.03)
    }

    /// 峡谷の深さの割合（川の上 1、台地の上 0）。a：川の線のノイズの値の大きさ（川から離れるほど大きい）
    fn gorge(&self, x: f64, z: f64, a: f64) -> f64 {
        let wide = 0.062 * (0.75 + 0.5 * n2(x, z, 1200.0, self.seed + 2, 2));
        1.0 - ((a - 0.018) / wide).clamp(0.0, 1.0)
    }

    /// 地形の (高さ m, 名所の水面 m（無ければ -1e9）)。h：まわりの地形の高さ、a：川の線のノイズの値の大きさ（川の上で 0。川が無ければ 1）
    pub fn height(&self, d: [f64; 3], r_planet: f64, h: f64, a: f64) -> (f64, f64) {
        const DRY: f64 = -1e9;
        let (x, z, u) = match self.local(d, r_planet) { Some(v) => v, None => return (h, DRY) };
        let w = Self::blend(u);
        let s = self.seed;
        let hh = self.height;
        // 川のそばは、もとの地形のまま（川の谷が残る）
        let keep = ss(0.02, 0.055, a);
        let mut water = DRY;
        let (fh, w) = match self.kind {
            Kind::CascadeLakes => return (h, DRY),                 // 形は流れ（Stream）だけ
            Kind::Tepui => {
                // テーブル状の山：大きな塊のしきいを超えた所が切り立った台地。台地の上は平らで少しでこぼこ
                let top = self.base + hh + (n2(x, z, 220.0, s + 5, 3) - 0.5) * 14.0;
                (mix(h, top.max(h), self.mesa(x, z, u)), w * keep)
            }
            Kind::Pillars => {
                // 石柱の林（A-35。武陵源のように、細い柱だけでなく太い柱・低い岩・台地もある）。下はその土地の谷
                let dense = ss(0.35, 0.6, n2(x, z, 700.0, s + 2, 3));
                // 台地：塊がしきいを超えた所。上は平らで少しでこぼこ、縁は崖。細い谷（ノイズの等高線）で刻まれる
                let gully = 1.0 - ss(0.0, 0.03, (n2(x, z, 260.0, s + 12, 3) - 0.5).abs());
                let pn = n2(x, z, 800.0, s + 11, 4) - gully * 0.05;
                let plat = ss(0.585, 0.595, pn);
                let plat_h = hh * (0.62 + (n2(x, z, 600.0, s + 13, 2) - 0.5) * 0.3) + (n2(x, z, 80.0, s + 14, 2) - 0.5) * 6.0;
                // 台地のまわり（台地になりかけの所）は柱が多い：台地が割れて柱に分かれていく
                let edge = ss(0.5, 0.585, pn) * (1.0 - plat);
                let (thin, _) = columns(x, z, 30.0, 0.18 + 0.4 * dense + 0.35 * edge, (4.0, 10.0), (hh * 0.35, hh), s, 0.08);
                let (thick, _) = columns(x, z, 85.0, 0.22 + 0.25 * edge, (12.0, 26.0), (hh * 0.5, hh * 0.95), s + 20, 0.12);
                let (low, _) = columns(x, z, 22.0, 0.3, (2.5, 6.0), (4.0, hh * 0.2), s + 40, 0.3);
                (h + thin.max(thick).max(low).max(plat * plat_h), w * keep)
            }
            Kind::Travertine => {
                // 石灰棚：もとの斜面を、等高線に沿った 1.6 m ごとの棚に。棚の谷側の縁が盛り上がって水をためる
                let step = 1.6;
                let y = h + (n2(x, z, 40.0, s, 2) - 0.5) * 2.0;
                let k = (y / step).floor();
                let f = y / step - k;
                let rim = 1.3 * ss(0.0, 0.1, f) - 0.6 * ss(0.12, 0.22, f) + 0.9 * ss(0.88, 1.0, f);
                // ところどころ乾いている。縁へ近づくほど池を埋めて、水が途中で切れないようにする
                let fill = ss(0.46, 0.42, n2(x, z, 25.0, s + 7, 2)).max(ss(0.6, 0.74, u)).max(ss(0.1, 0.06, a));
                let g = k * step + mix(rim, rim.max(1.3), fill);
                if u < 0.75 && f > 0.11 && g < k * step + 1.1 {
                    water = k * step + 1.1;
                }
                (g, w * keep)
            }
            Kind::Basalt => {
                // 玄武岩の柱：海岸の岩場（海面の下 6 m から上 9 m）が、0.6 m の六角柱ごとに 0.35 m 刻みの高さになる
                let size = 0.6;
                let q = (2.0 / 3.0 * x) / size;
                let r = (-1.0 / 3.0 * x + 3f64.sqrt() / 3.0 * z) / size;
                // 六角形の格子の丸め（cube 座標）
                let (cx, cz) = (q, r);
                let cy = -cx - cz;
                let (mut rx, ry, mut rz) = (cx.round(), cy.round(), cz.round());
                let (dx, dy, dz) = ((rx - cx).abs(), (ry - cy).abs(), (rz - cz).abs());
                if dx > dy && dx > dz {
                    rx = -ry - rz;
                } else if dy <= dz {
                    rz = -rx - ry;
                }
                let jit = hash2(rx as i64, rz as i64, s) * 1.4 - 0.4;
                (((h + jit) / 0.35).round() * 0.35, w * keep * ss(-9.0, -5.0, h) * ss(12.0, 8.0, h))
            }
            Kind::DuneLagoons => {
                // 白い砂丘（三日月の尾根、波長 180 m）と、その間の低い所の湖。湖の外側は砂の土手で閉じる
                let ridge = r2(x * 0.8, z * 1.6, 180.0, s, 3);
                let rim = ss(0.5, 0.68, u).max(1.0 - ss(0.06, 0.1, a));
                let g = self.base - 2.5 + ridge * hh + (n2(x, z, 600.0, s + 1, 3) - 0.5) * 6.0;
                let g = mix(g, g.max(self.base + 1.0), rim);
                if u < 0.68 && keep > 0.98 && g < self.base {
                    water = self.base;
                }
                (g, w * keep)
            }
            Kind::StarDunes => {
                // 大砂丘：大きな尾根（波長 900 m）に小さな尾根と砂紋。土地の丘はならす
                (mix(h, self.base, 0.6) + r2(x, z, 900.0, s, 4) * hh + r2(x, z, 260.0, s + 1, 3) * hh * 0.22 + r2(x * 2.0, z, 35.0, s + 2, 1) * 1.2,
                 w * keep)
            }
            Kind::KarstSea => {
                // 浅い海から立つ石灰岩の塔（上は丸い）。陸の所はもとの海岸のまま
                let (col, _) = columns(x, z, 80.0, 0.5, (14.0, 36.0), (hh * 0.3, hh), s, 0.35);
                let sea = h.clamp(-20.0, -7.0) + (n2(x, z, 400.0, s + 1, 2) - 0.5) * 4.0;
                (sea + if col > 0.0 { col + 12.0 } else { 0.0 }, w * keep * ss(1.0, -3.0, h))
            }
            Kind::HighMountains => {
                // 高い山脈：もとの山の上に、中心ほど高い尾根。川の線に沿って深い谷が残る。高い所は寒くなって雪
                let m = 1.0 - u * u;
                let valley = ss(0.02, 0.17, a);
                (h + (r2(x, z, 5200.0, s, 5) * 0.75 + r2(x, z, 1700.0, s + 1, 4) * 0.25) * hh * m, w * valley)
            }
            Kind::Canyon => {
                // 大峡谷：土地を高さ hh だけ持ち上げた台地を、もとの高さのまま流れる川が刻んだ形。壁は地層の段々
                let f = self.gorge(x, z, a);
                let up = (hh - steps(f.powf(0.8) * hh * 1.001, 22.0, 0.35)).max(0.0) * ss(1.0, 0.97, f);
                (h + up + (n2(x, z, 700.0, s, 3) - 0.5) * 16.0 * (1.0 - f), w * ss(1.0, 0.97, f))
            }
            Kind::Monolith => {
                let q = self.rock(x, z);
                let plain = mix(h, self.base, 0.7) + r2(x * 0.7, z * 1.4, 160.0, s + 4, 2) * 2.0;
                // 側面は急な崖（すそは少し広がる）、上は丸い背。上から縦の溝が刻まれる
                let groove = (1.0 - r2(x, z, 60.0, s + 6, 2)) * 0.06;
                let top = hh * (1.0 - 0.3 * q * q) * (1.0 - groove * ss(0.6, 1.0, q)) + (n2(x, z, 45.0, s + 7, 2) - 0.5) * 5.0;
                let side = ss(1.0, 0.93, q);
                let skirt = ss(1.25, 1.0, q) * 6.0;
                (plain + (top * side).max(skirt), w * keep)
            }
        };
        (mix(h, fh, w), water)
    }

    /// 気候の上書き：(気温, 湿り気, 重み)
    pub fn climate(&self, d: [f64; 3], r_planet: f64) -> Option<(f64, f64, f64)> {
        let (_, _, u) = self.local(d, r_planet)?;
        let w = Self::blend(u);
        let (t, m) = match self.kind {
            Kind::Tepui => (0.85, 0.92),
            Kind::Pillars => (0.55, 0.9),
            Kind::Travertine => (0.62, 0.3),
            Kind::Basalt => (0.4, 0.6),
            Kind::DuneLagoons => (0.72, 0.2),
            Kind::StarDunes => (0.9, 0.02),
            Kind::KarstSea => (0.78, 0.88),
            // 土地の気候のまま（高い所は寒くなって雪。湖は山の森の中）
            Kind::HighMountains | Kind::CascadeLakes => return None,
            Kind::Canyon => (0.82, 0.12),
            Kind::Monolith => (0.85, 0.2),
        };
        Some((t, m, w))
    }

    /// 地表の色・草木。h：高さ、slope：傾き（0 平ら 〜 1 垂直）、a：川の線のノイズの値の大きさ
    pub fn paint(&self, d: [f64; 3], r_planet: f64, h: f64, slope: f64, a: f64) -> Paint {
        if self.kind == Kind::CascadeLakes {
            // 湖の縁の石灰華
            let near = self.streams.iter().filter_map(|t| t.near(d, r_planet)).find(|n| n[0] < n[2] + BANK * 1.5);
            return match near {
                Some([_, level, _, s0, s1, _]) => Paint { rgb: [0.85, 0.83, 0.74], tree: -1, bare: 0.8, lush: 0.0,
                                                       w: ss(2.5, 0.0, (h - level).abs()) * 0.7 * ss(0.0, 60.0, s0.min(s1)) },
                None => Paint { tree: -1, ..Default::default() },
            };
        }
        let (x, z, u) = match self.local(d, r_planet) { Some(v) => v, None => return Paint { tree: -1, ..Default::default() } };
        let w = Self::blend(u);
        let steep = ss(0.35, 0.6, slope);
        let s = self.seed;
        let mut p = Paint { tree: -1, ..Default::default() };
        match self.kind {
            Kind::Tepui => {
                // 崖は黒っぽい赤茶の砂岩、上は草と低木
                p.rgb = [0.42, 0.32, 0.27];
                p.w = steep * w;
                let top = self.mesa(x, z, u);
                p.tree = if top > 0.5 { 10 } else { -1 };
                p.lush = w * (1.0 - top * 1.6);
            }
            Kind::Pillars => {
                p.rgb = [0.63, 0.58, 0.5];
                p.w = steep * w;
                p.tree = if h > self.base + self.height * 0.3 { 12 } else { -1 };
            }
            Kind::Travertine => {
                p.rgb = [0.95, 0.95, 0.92];
                p.w = w;
                p.bare = w;
            }
            Kind::Basalt => {
                p.rgb = [0.2, 0.2, 0.22];
                p.w = w * ss(-5.0, -1.0, h) * ss(11.0, 6.0, h + (n2(x, z, 50.0, s, 2) - 0.5) * 4.0);
                p.bare = p.w;
            }
            Kind::DuneLagoons => {
                p.rgb = [0.97, 0.95, 0.88];
                p.w = w;
                p.bare = w;
            }
            Kind::CascadeLakes => {}
            Kind::StarDunes => {
                let k = n2(x, z, 300.0, s, 2);
                p.rgb = [0.78 + 0.08 * k, 0.42 + 0.08 * k, 0.22];
                p.w = w;
                p.bare = w;
            }
            Kind::KarstSea => {
                p.rgb = [0.58, 0.58, 0.54];
                p.w = steep * w * ss(-2.0, 2.0, h);
                p.lush = w * 0.6;
            }
            Kind::HighMountains => {
                p.rgb = [0.42, 0.4, 0.4];
                p.w = steep * w * 0.6;
            }
            Kind::Canyon => {
                // 地層の縞（14 m ごとに色が変わる）。台地の上は乾いた草地
                let band = ((h - self.base + (n2(x, z, 400.0, s, 2) - 0.5) * 8.0) / 14.0).floor() as i64;
                let cols = [[0.72, 0.38, 0.24], [0.82, 0.55, 0.33], [0.86, 0.73, 0.52], [0.66, 0.36, 0.26], [0.78, 0.48, 0.3]];
                let c = cols[band.rem_euclid(5) as usize];
                let top = ss(0.14, 0.04, self.gorge(x, z, a));
                p.rgb = [mix(c[0], 0.62, top), mix(c[1], 0.56, top), mix(c[2], 0.4, top)];
                p.w = w;
                p.bare = w * (1.0 - top * 0.6);
            }
            Kind::Monolith => {
                // 赤い砂の平原（草と低木がまばら）と、赤橙の一枚岩（草木なし）
                let q = self.rock(x, z);
                let rock = ss(1.05, 0.98, q).max(steep);
                let k = n2(x, z, 120.0, s + 8, 2);
                let sand = [0.72 + 0.06 * k, 0.4 + 0.05 * k, 0.24];
                let rk = [0.7, 0.33, 0.18];
                p.rgb = [mix(sand[0], rk[0], rock), mix(sand[1], rk[1], rock), mix(sand[2], rk[2], rock)];
                p.w = w * (0.75 + 0.25 * rock);
                p.bare = w * (0.35 + 0.65 * rock);
            }
        }
        p
    }

    /// 一枚岩の形：岩の中心からの楕円の距離（1 が崖のすそ）
    #[inline]
    fn rock(&self, x: f64, z: f64) -> f64 {
        let s = self.seed;
        let (a, b) = (self.radius * 0.3, self.radius * 0.14);
        // 縁を少しでこぼこに（大きな出っ張りと、崖の割れ目の細かいぎざぎざ）
        let q = ((x / a).powi(2) + (z / b).powi(2)).sqrt();
        q * (1.0 + (n2(x, z, 260.0, s + 1, 3) - 0.5) * 0.5 + (n2(x, z, 40.0, s + 2, 2) - 0.5) * 0.12)
    }
}
