//! 惑星（地形・水・洞窟・公転）。地形の計算は `crate::phys`（PlanetShape）。担当：惑星。

use crate::util::v3::V3;
use crate::util::Val;

/// 公転（円軌道）
#[derive(Clone, Debug)]
pub struct Orbit {
    /// 親の惑星の番号
    pub parent: usize,
    pub axis: V3,
    pub omega: f64,
    pub t0: f64,
    pub rel0: V3,
}

/// 惑星
pub struct Planet {
    /// 定義（registry の planets に override を重ねた物）
    pub defn: Val,
    /// world.json の override
    pub defn_override: Val,
    pub id: String,
    pub name: String,
    pub center: V3,
    pub center0: V3,
    pub radius: f64,
    /// 重力定数×質量（= 表面重力 × 半径²）
    pub gm: f64,
    pub amp: f64,
    pub freq: f64,
    pub seed: i64,
    /// 掘った跡（惑星ローカルの [x, y, z, 半径]）
    pub craters: Vec<[f64; 4]>,
    pub version: u64,
    /// 地形がここより内側（中心からの距離）
    pub bound: f64,
    pub lipschitz: f64,
    pub orbit: Option<Orbit>,
    /// 公転の速度・加速度
    pub ovel: V3,
    pub oacc: V3,
    /// 影響圏の半径（公転しない天体は 0）
    pub soi: f64,
    /// 地形の計算（中身は担当が決める）
    pub terrain: PlanetTerrain,
}

/// 地形の計算の覚え（担当：惑星）
#[derive(Default)]
pub struct PlanetTerrain {}
