//! ゲーム内のプログラム（コンピューターのスクリプト・ブロックプログラム）。ここだけ Python を使う（埋め込み）。
//! 担当：スクリプト。
//! - `control`：構築物を外から読み書きする窓口（Port）。Python を使わない
//! - `runner`：スクリプトを動かす仕組み（ScriptRunner）と、Python に渡す api
//! - `blocks`：ブロックプログラムの読み書きと Python への変換

pub mod control;
pub mod runner;
pub mod blocks;

pub use runner::ScriptRunner;
