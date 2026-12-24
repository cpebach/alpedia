//! 大都市圏の計画を覚えておく：作るのに 1 分ほどかかるので、ワールドの `cache/plan.json.gz` に入れておき、次からはそれを読む。
//!
//! 条件（惑星の定義・種・中心・町の並び・ゲーム本体のファイル）が 1 つでも違えば、読まずに作り直す。
//! 消してもよいファイル（次に読み込むときに作り直す）。

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use flate2::{read::GzDecoder, write::GzEncoder, Compression};

use super::plan::{Plan, Town};
use crate::core::planet::Planet;
use crate::net::auth::sha256;

const FILE: &str = "plan.json.gz";

/// 計画の条件をまとめた印
fn key(pl: &Planet, towns: &[Town]) -> String {
    // 本体を作り直したら（作り方が変わったかもしれないので）計画も作り直す
    let exe = std::env::current_exe().ok().and_then(|p| fs::metadata(p).ok()).map(|m| (m.len(), m.modified().ok()));
    let s = format!("{exe:?}|{}|{}|{:?}|{towns:?}", pl.defn, pl.seed, pl.center);
    sha256(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn read(f: &Path, key: &str) -> Option<Plan> {
    let mut s = String::new();
    GzDecoder::new(fs::File::open(f).ok()?).read_to_string(&mut s).ok()?;
    let (k, body) = s.split_once('\n')?;
    if k != key {
        return None;
    }
    serde_json::from_str(body).map_err(|e| log::warn!(target: "megalopolis", "覚えた計画を読めないので作り直します：{e}")).ok()
}

fn write(f: &Path, key: &str, plan: &Plan) -> Result<(), String> {
    fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = f.with_extension("tmp");
    let mut z = GzEncoder::new(fs::File::create(&tmp).map_err(|e| e.to_string())?, Compression::fast());
    z.write_all(key.as_bytes()).and_then(|_| z.write_all(b"\n")).map_err(|e| e.to_string())?;
    z.write_all(&serde_json::to_vec(plan).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    z.finish().map_err(|e| e.to_string())?;
    fs::rename(&tmp, f).map_err(|e| e.to_string())
}

/// 覚えてある計画。無い・条件が違うなら make で作って覚える
pub fn plan(world_dir: &Path, pl: &Planet, towns: &[Town], make: impl FnOnce() -> Plan) -> Plan {
    let f = world_dir.join("cache").join(FILE);
    let k = key(pl, towns);
    if let Some(p) = read(&f, &k) {
        log::info!(target: "megalopolis", "大都市圏：覚えてある計画を読みました");
        return p;
    }
    let p = make();
    if let Err(e) = write(&f, &k, &p) {
        log::warn!(target: "megalopolis", "計画を覚えておけません：{e}");
    }
    p
}
