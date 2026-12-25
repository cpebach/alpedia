//! 塗装：ブロックの素材の文字列に色を付けた形 "素材#rrggbb"（例 "aluminum#edf0f2"）で持つ（X-80）。担当：ワールド。
//!
//! 保存・設計図・通信・建物の生成のどれも素材の文字列をそのまま運ぶので、色も一緒に運ばれる。
//! 強さ・重さ・費用は元の素材と同じ（[`Registry`](super::registry::Registry) が # の前だけを見る）。機器も塗れる（機器の素材の欄に色を付ける）。

use crate::util::v3::V3;

/// 塗る前の素材の ID
pub fn base(mat: &str) -> &str {
    mat.split_once('#').map_or(mat, |x| x.0)
}

/// 塗った色（塗っていなければ None）
pub fn color(mat: &str) -> Option<V3> {
    hex_color(mat.split_once('#')?.1)
}

/// "#rrggbb"・"rrggbb"・"#rgb" → 色（0〜1）
pub fn hex_color(s: &str) -> Option<V3> {
    let s = s.trim().trim_start_matches('#');
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let full: String = match s.len() {
        3 => s.chars().flat_map(|c| [c, c]).collect(),
        6 => s.to_string(),
        _ => return None,
    };
    let v = u32::from_str_radix(&full, 16).ok()?;
    Some([(v >> 16) as f64 / 255.0, (v >> 8 & 255) as f64 / 255.0, (v & 255) as f64 / 255.0])
}

/// 色（0〜1）→ "rrggbb"
pub fn hex(c: V3) -> String {
    let b = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// 素材を塗る（hex が None なら塗装をはがす。色として読めなければ元のまま）
pub fn painted(mat: &str, to: Option<&str>) -> String {
    match to {
        None => base(mat).to_string(),
        Some(h) => match hex_color(h) {
            Some(c) => format!("{}#{}", base(mat), hex(c)),
            None => mat.to_string(),
        },
    }
}

/// 色相（0〜1）・鮮やかさ・明るさ → 色
pub fn from_hsv(h: f64, s: f64, v: f64) -> V3 {
    let f = |n: f64| {
        let k = (n + h.rem_euclid(1.0) * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

/// 色 → (色相, 鮮やかさ, 明るさ)
pub fn to_hsv(c: V3) -> V3 {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    let h = if d < 1e-9 {
        0.0
    } else if mx == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0) / 6.0
    } else if mx == c[1] {
        ((c[2] - c[0]) / d + 2.0) / 6.0
    } else {
        ((c[0] - c[1]) / d + 4.0) / 6.0
    };
    [h, if mx > 0.0 { d / mx } else { 0.0 }, mx]
}

/// 建物・シナリオの作り物でよく使う、塗った素材（前の「外装」「じゅうたん」などの色つきブロックの代わり。X-82）
pub mod mats {
    pub const ALU_WHITE: &str = "aluminum#edf0f2";
    pub const ALU_RED: &str = "aluminum#d92e26";
    pub const ALU_ORANGE: &str = "aluminum#fa801f";
    pub const ALU_BLUE: &str = "aluminum#336bd9";
    pub const WOOD_RED: &str = "wood#d93326";
    pub const WOOD_WHITE: &str = "wood#ebebe6";
    pub const ALU_DARK: &str = "aluminum#383b42";
    pub const ALU_YELLOW: &str = "aluminum#f2cc26";
    pub const ALU_GREEN: &str = "aluminum#4cbf59";
    pub const ALU_PINK: &str = "aluminum#f280b2";
    pub const GLASS_NAVY: &str = "glass#243373";
    pub const ALU_CREAM: &str = "aluminum#f0e6c7";
    pub const ALU_NAVY: &str = "aluminum#243366";
    pub const ALU_BLACK: &str = "aluminum#1a1a1f";
    pub const ALU_GOLD: &str = "aluminum#dbad40";
    pub const ALU_TEAL: &str = "aluminum#339e9e";
    pub const CLOTH_RED: &str = "cloth#9e1f24";
    pub const CLOTH_BLUE: &str = "cloth#33478c";
    /// 坑道の太い柱など、黒ずんだ木
    pub const WOOD_DARK: &str = "wood#4a3a2c";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_strings() {
        assert_eq!(painted("steel", Some("#FF8000")), "steel#ff8000");
        assert_eq!(painted("steel#ff8000", Some("0f0")), "steel#00ff00", "塗り直し");
        assert_eq!(painted("steel#ff8000", None), "steel", "はがす");
        assert_eq!(painted("steel", Some("zz")), "steel", "読めない色");
        assert_eq!((base("wood#112233"), base("wood")), ("wood", "wood"));
        assert_eq!(color("wood"), None);
        assert_eq!(color("wood#ff0000"), Some([1.0, 0.0, 0.0]));
        assert_eq!(hex_color("#あいう"), None);
        for c in ["ff8000", "12a4c0", "808080", "000000", "ffffff", "c01080"] {
            let [h, s, v] = to_hsv(hex_color(c).unwrap());
            assert_eq!(hex(from_hsv(h, s, v)), c);
        }
    }
}
