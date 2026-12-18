//! ブロックプログラム：前の版（Python から呼んだ alpedia_core）と同じ Python・要約になるか。
//! tests/data/blocks_ref.json は前の版で作った見本（各文・各ハット・式パレットの各式・全部入り）。

use alpedia::script::blocks;
use serde_json::Value;

const HEADER_SRC: &str = include_str!("../src/script/blocks_header.py.txt");

#[test]
fn same_python_as_before() {
    let data: Value = serde_json::from_str(include_str!("data/blocks_ref.json")).unwrap();
    let header = HEADER_SRC.replace("{src}", "test.blocks.json").replace("{{", "{").replace("}}", "}");
    let mut bad = 0;
    for (k, ent) in data.as_array().unwrap().iter().enumerate() {
        let prog = &ent["program"];
        let got = blocks::to_python(prog, "test.blocks.json");
        match ent["python"].as_str() {
            Some(want) => {
                let want = want.replacen("<HEADER>", &header, 1);
                let got = got.unwrap_or_else(|e| panic!("{k}: エラー {e}"));
                if got != want {
                    bad += 1;
                    let gl: Vec<&str> = got.lines().collect();
                    let wl: Vec<&str> = want.lines().collect();
                    let i = (0..gl.len().max(wl.len())).find(|&i| gl.get(i) != wl.get(i)).unwrap();
                    eprintln!("{k}: {i} 行目が違う\n  前: {:?}\n  今: {:?}", wl.get(i), gl.get(i));
                }
            }
            None => assert!(got.is_err(), "{k}: エラーになるはず"),
        }
        let scripts = prog["scripts"].as_array().unwrap();
        let mut summ: Vec<String> = scripts.iter().map(blocks::summary).collect();
        for s in scripts {
            for b in s["body"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                summ.push(blocks::summary(b));
            }
        }
        let want: Vec<String> = ent["summary"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        if summ != want {
            bad += 1;
            eprintln!("{k}: 要約が違う\n  前: {want:?}\n  今: {summ:?}");
        }
    }
    assert_eq!(bad, 0);
}

#[test]
fn tables_and_fits() {
    let t = blocks::tables();
    assert!(!t.categories.is_empty());
    drop(t);
    let n = serde_json::json!({"type": "num", "v": 1});
    assert!(blocks::fits(&n, "num"));
    assert!(blocks::fits(&n, "text"));
    assert!(!blocks::fits(&n, "bool"));
    assert_eq!(blocks::value_kind(&n), Some("num"));
    assert!(blocks::new_stmt("nope").is_err());
    let d = std::env::temp_dir().join(format!("alpedia_blocks_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = blocks::new_program();
    blocks::save(&d.join("a.blocks.json"), &p).unwrap();
    assert_eq!(blocks::load(&d.join("a.blocks.json")).unwrap(), p);
    let _ = std::fs::remove_dir_all(&d);
}
