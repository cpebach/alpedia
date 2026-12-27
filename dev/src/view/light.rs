//! 昼夜の光：頂点の色に焼き込んだ陰影（決まった向きの光）を、描くときに今の太陽の光へ置き換えるための値。

/// 昼夜の光。位置はすべて描く座標（カメラのそばを原点にした世界の向き）
#[derive(Clone, Copy, Debug, Default)]
pub struct Light {
    /// 太陽の中心と半径
    pub sun: [f64; 3],
    pub sun_r: f64,
    /// 頂点の色に焼き込んだ光の向きと、環境光の明るさ
    pub baked: [f64; 3],
    pub ambient: f64,
    /// 夜の明るさ（色つき）
    pub night: [f64; 3],
    /// 空に太陽を描く濃さ（水の中は 0）
    pub disc: f64,
    /// 目の所の上の向きと、空気の濃さ（0〜1）
    pub up: [f64; 3],
    pub air: f64,
    /// 地平線が水平からどれだけ下に見えるか（sin）
    pub dip: f64,
    /// 光をさえぎる天体（中心, 半径）。半径 0 で終わり
    pub balls: [([f64; 3], f64); 4],
    /// 人物の陰影の光の向き
    pub figure: [f64; 3],
}

impl Light {
    /// シェーダーの Camera の sun〜balls に入れる値
    pub(super) fn pack(&self) -> [f32; 32] {
        let mut o = [0f32; 32];
        let mut put = |i: usize, v: [f64; 3], w: f64| {
            for k in 0..3 {
                o[i * 4 + k] = v[k] as f32;
            }
            o[i * 4 + 3] = w as f32;
        };
        put(0, self.sun, self.sun_r);
        put(1, self.baked, self.ambient);
        put(2, self.night, self.disc);
        put(3, self.up, self.air);
        for (k, (c, r)) in self.balls.iter().enumerate() {
            put(4 + k, *c, *r);
        }
        o
    }
}
