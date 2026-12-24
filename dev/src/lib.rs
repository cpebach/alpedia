//! Alpedia（物理演算つきのボクセルサンドボックス）。ゲームのすべてを Rust で書いたもの。
//! Python はゲーム内のプログラム（コンピューターのスクリプト・ブロックプログラム）を動かすときだけ使う（`script`）。

pub mod util;
pub mod phys;
pub mod view;
pub mod core;
pub mod land;
pub mod script;
pub mod net;
pub mod client;
pub mod media;
pub mod mods;
pub mod tools;
