//! 物理コア（Python の値を使わない計算）。
pub mod art;
pub mod artstep;
pub mod body;
pub mod cluster;
pub mod contacts;
pub mod features;
pub mod geomq;
pub mod geomx;
pub mod kernels;
pub mod mc_tables;
pub mod mesh;
pub mod pairs;
pub mod pave;
pub mod planet;
pub mod polyu;
pub mod tick;
pub mod topo;
#[cfg(test)]
mod tests_core;
