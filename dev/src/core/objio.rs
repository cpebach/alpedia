//! 構築物の OBJ 出力・読み込み・設計図（.alp.json）。担当：スクリプト。
//!
//! 出力すると次の3ファイルができる:
//!   <名前>.obj       形状（素材ごとに usemtl でグループ分け）
//!   <名前>.mtl       他ソフトで見るための色
//!   <名前>.alp.json  素材割り当て（usemtl名 → ゲーム内素材ID）と、ボクセル・機器の完全なデータ
//!
//! 読み込み時:
//!   - .alp.json に "voxels" があればそれをそのまま使う（ゲーム内で作ったものの共有）
//!   - 無ければ OBJ をボクセル化し、"materials" の対応表で素材を割り当てる
//!     （Blender 等で作った OBJ に .alp.json を自分で書けば取り込める）
//!
//! 形の計算（OBJ の読み取り・ボクセル化・見た目の頂点）は `crate::phys`（geomq・kernels）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use indexmap::IndexMap;
use serde_json::json;

use crate::core::construct::{Construct, LinkKey};
use crate::core::modmeta;
use crate::core::registry::Registry;
use crate::util::val::{as_f64, as_i64, num, read_json};
use crate::util::v3::{self, V3};
use crate::util::{paths, Dict, Val, ValExt};

/// 置く 1 ボクセル（セル・素材・機器）。機器は {"def", "dir", "name", "state"} の辞書
#[derive(Clone, Debug, PartialEq)]
pub struct Voxel {
    pub cell: [i64; 3],
    pub mat: String,
    pub dev: Option<Val>,
}

impl Voxel {
    pub fn new(cell: [i64; 3], mat: &str, dev: Option<Val>) -> Voxel {
        Voxel { cell, mat: mat.into(), dev }
    }
}

/// 読み込んだ構築物（World::place_import に渡す）
#[derive(Clone, Debug, Default)]
pub struct ImportData {
    pub name: String,
    /// ボクセルの大きさ（m）
    pub size: f64,
    pub voxels: Vec<Voxel>,
    /// 結合（None は隣どうし全部）
    pub links: Option<BTreeSet<LinkKey>>,
    pub storage: Dict,
    /// 一緒に入っていたプログラム（ファイル名 → 中身）
    pub scripts: IndexMap<String, String>,
}

/// 読み込みメニュー用の下調べ
#[derive(Clone, Debug, Default)]
pub struct ImportInfo {
    pub name: String,
    pub meta: Val,
    pub obj_path: Option<PathBuf>,
    pub meta_path: PathBuf,
    pub requires: Vec<String>,
    pub description: String,
    /// "voxels"（ゲーム内で作ったボクセルデータ）| "obj"（外部の OBJ をボクセル化）
    pub kind: String,
    pub voxel_size: Option<f64>,
    // ---- kind == "obj" のとき ----
    pub extent: V3,
    pub n_tris: usize,
    pub groups: Vec<String>,
    pub scale: f64,
    pub default_material: Option<String>,
    pub mapping: IndexMap<String, String>,
}

fn safe_name(f: &str) -> bool {
    !f.is_empty() && !f.contains('/') && !f.contains('\\') && !f.contains("..")
}

fn read_text(p: &Path) -> Result<String, String> {
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}
fn write_text(p: &Path, s: &str) -> Result<(), String> {
    std::fs::write(p, s).map_err(|e| format!("{}: {e}", p.display()))
}

/// 機器が使うプログラムのファイル名（コンピューターの .py とブロックの .blocks.json）。並べた物
pub fn script_files<'a>(states: impl Iterator<Item = &'a Dict>) -> Vec<String> {
    let mut out = BTreeSet::new();
    for st in states {
        for k in ["script", "blocks"] {
            if let Some(s) = st.get(k).and_then(|v| v.as_str()) {
                if safe_name(s) {
                    out.insert(s.to_string());
                }
            }
        }
    }
    out.into_iter().collect()
}

fn dev_states(c: &Construct) -> impl Iterator<Item = &Dict> {
    c.devs.iter().flatten().map(|d| &d.state)
}

/// OBJ の素材の名前（塗った素材の "#" は注釈の印なので使わない）
fn mtl_name(m: &str) -> String {
    m.replace('#', "_")
}

/// 構築物を出力する。戻り値：.obj のパス
pub fn export_construct(c: &Construct, out_dir: &Path, name: &str, scripts_dir: Option<&Path>) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    // rigid_fit の R は列がローカルの軸（pos ≒ R·格子 + t）。ここでは行がローカルの軸にして使う
    let (rf, t) = c.rigid_fit(None);
    let rot = v3::transpose(&rf);
    let mut lines = vec![format!("# Alpedia construct: {}", c.name), format!("mtllib {name}.mtl"), format!("o {name}")];
    let mut used: Vec<String> = Vec::new();
    let mut n_faces = 0;
    if let Some(mesh) = crate::core::shape::build_mesh(c, true) {
        // 見た目どおりの丸い形（球＋結合部を埋めた形）で出力
        let pos: Vec<f64> = c.pos.iter().flat_map(|p| p.iter().copied()).collect();
        let nv = mesh.vidx.len();
        let mut sk = vec![0.0; nv * 3];
        crate::phys::kernels::skin(&pos, mesh.vidx.as_flattened(), mesh.w.as_flattened(), &mut sk);
        let face_mat: Vec<&str> = mesh.faces.iter().map(|f| c.mats.get(mesh.owner[f[0] as usize]).map_or("", |s| s.as_str())).collect();
        let set: BTreeSet<&str> = face_mat.iter().copied().collect();
        used = set.into_iter().map(String::from).collect();
        for k in 0..nv {
            // ローカル座標（回転の行がローカル軸）
            let v = v3::mv(&rot, v3::sub([sk[3 * k], sk[3 * k + 1], sk[3 * k + 2]], t));
            lines.push(format!("v {:.5} {:.5} {:.5}", v[0], v[1], v[2]));
        }
        for m in &used {
            lines.push(format!("usemtl {}", mtl_name(m)));
            for (f, fm) in mesh.faces.iter().zip(&face_mat) {
                if fm == m {
                    lines.push(format!("f {} {} {}", f[0] + 1, f[1] + 1, f[2] + 1));
                    n_faces += 1;
                }
            }
        }
    }
    let obj_path = out_dir.join(format!("{name}.obj"));
    write_text(&obj_path, &(lines.join("\n") + "\n"))?;
    let mut mtl: Vec<String> = vec![];
    for m in &used {
        let col = c.reg.material_color(m);
        mtl.push(format!("newmtl {}", mtl_name(m)));
        mtl.push(format!("Kd {:.3} {:.3} {:.3}", col[0], col[1], col[2]));
        mtl.push(String::new());
    }
    write_text(&out_dir.join(format!("{name}.mtl")), &mtl.join("\n"))?;
    let mut meta = Dict::new();
    meta.insert("format".into(), Val::from("alpedia-construct"));
    meta.insert("version".into(), Val::from(1));
    meta.insert("name".into(), Val::from(c.name.clone()));
    meta.insert("obj".into(), Val::from(format!("{name}.obj")));
    meta.insert("voxel_size".into(), num(c.size));
    meta.insert("scale".into(), num(1.0));
    meta.insert("materials".into(), Val::Object(used.iter().map(|m| (mtl_name(m), Val::from(m.clone()))).collect()));
    meta.insert("default_material".into(), Val::from(used.first().cloned().unwrap_or_else(|| "steel".into())));
    let vox: Vec<Val> = (0..c.n())
        .map(|i| {
            let cl = c.cells[i];
            let dev = if c.devs.get(i).map_or(false, |d| d.is_some()) { crate::core::construct::save::saved_dev(&c.reg, c.devs[i].as_ref().unwrap()) } else { Val::Null };
            json!([cl[0], cl[1], cl[2], c.mats[i], dev])
        })
        .collect();
    meta.insert("voxels".into(), Val::Array(vox));
    // links は BTreeSet なので並んでいる
    meta.insert("links".into(), Val::Array(c.links.iter().map(|(a, b)| json!([a, b])).collect()));
    meta.insert("storage".into(), Val::Object(c.storage.clone()));
    // 使っているプログラムも一緒に入れておく（別のワールドや他の人に渡しても動くように）
    if let Some(sd) = scripts_dir {
        let mut scripts = Dict::new();
        for f in script_files(dev_states(c)) {
            let fp = sd.join(&f);
            if fp.exists() {
                scripts.insert(f.clone(), Val::from(read_text(&fp)?));
                if let Some(stem) = f.strip_suffix(".blocks.json") {
                    // ブロックから変換した .py も
                    let pyf = sd.join(format!("{stem}.py"));
                    if pyf.exists() {
                        scripts.insert(format!("{stem}.py"), Val::from(read_text(&pyf)?));
                    }
                }
            }
        }
        if !scripts.is_empty() {
            meta.insert("scripts".into(), Val::Object(scripts));
        }
    }
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
    serde::Serialize::serialize(&Val::Object(meta), &mut ser).map_err(|e| e.to_string())?;
    std::fs::write(out_dir.join(format!("{name}.alp.json")), buf).map_err(|e| e.to_string())?;
    log::info!(target: "obj", "OBJ 出力: {}（ボクセル {}、面 {}）", obj_path.display(), c.n(), n_faces);
    Ok(obj_path)
}

/// OBJ の中身（頂点・三角形・三角形ごとの素材名）
#[derive(Clone, Debug, Default)]
pub struct ObjMesh {
    pub verts: Vec<V3>,
    pub tris: Vec<[i64; 3]>,
    pub tri_mat: Vec<String>,
}

/// OBJ ファイルを読む
pub fn parse_obj(p: &Path) -> Result<ObjMesh, String> {
    let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let (verts, tris, mats, names) = crate::phys::geomq::parse_obj(&text)?;
    let tri_mat = mats.iter().map(|&k| names.get(k as usize).cloned().unwrap_or_default()).collect();
    Ok(ObjMesh { verts, tris, tri_mat })
}

/// 閉じたメッシュの内部を判定してボクセル化（x方向レイの交差回数）。mapping：素材名 → ゲームの素材
pub fn voxelize(mesh: &ObjMesh, size: f64, mapping: &IndexMap<String, String>, default_material: &str, max_cells: i64) -> Result<Vec<Voxel>, String> {
    if mesh.tris.is_empty() {
        return Ok(vec![]);
    }
    let (lo, hi) = bounds(&mesh.verts);
    let n: Vec<i64> = (0..3).map(|a| (((hi[a] - lo[a]) / size).ceil() as i64).max(1)).collect();
    if n[0].saturating_mul(n[1]).saturating_mul(n[2]) > max_cells {
        return Err(format!("大きすぎます（[{}, {}, {}] セル）。voxel_size か scale を調整してください", n[0], n[1], n[2]));
    }
    if mesh.tris.iter().flatten().any(|&i| i < 0 || i as usize >= mesh.verts.len()) {
        return Err("voxelize: 三角形の頂点の番号が範囲外です".into());
    }
    let r = crate::phys::geomq::voxelize(&mesh.verts, &mesh.tris, size, [n[0], n[1], n[2]]);
    Ok(r.into_iter()
        .map(|(cell, t)| {
            let m = mesh.tri_mat.get(t).and_then(|g| mapping.get(g)).cloned().unwrap_or_else(|| default_material.to_string());
            Voxel { cell, mat: m, dev: None }
        })
        .collect())
}

fn bounds(v: &[V3]) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for q in v {
        for a in 0..3 {
            lo[a] = lo[a].min(q[a]);
            hi[a] = hi[a].max(q[a]);
        }
    }
    (lo, hi)
}

fn stem_of(p: &Path) -> String {
    let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match n.strip_suffix(".alp.json") {
        Some(s) => s.to_string(),
        None => p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// (.obj / .alp.json のどちらか) → (meta, obj_path, meta_path)
pub fn resolve(p: &Path) -> Result<(Val, Option<PathBuf>, PathBuf), String> {
    let is_obj = p.extension().map_or(false, |e| e.to_string_lossy().to_lowercase() == "obj");
    let parent = p.parent().unwrap_or(Path::new("."));
    let (meta_path, mut obj_path) = if is_obj {
        (parent.join(format!("{}.alp.json", p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())), Some(p.to_path_buf()))
    } else {
        (p.to_path_buf(), None)
    };
    let meta = if meta_path.exists() {
        let m = read_json(&meta_path)?;
        if obj_path.is_none() {
            if let Some(o) = m.get("obj").and_then(|o| o.as_str()).filter(|o| !o.is_empty()) {
                obj_path = Some(meta_path.parent().unwrap_or(Path::new(".")).join(o));
            }
        }
        m
    } else {
        Val::Object(Dict::new())
    };
    Ok((meta, obj_path, meta_path))
}

/// 読み取った OBJ の覚え（最後の 1 つ）
fn parse_cached(obj_path: &Path) -> Result<ObjMesh, String> {
    static CACHE: Mutex<Option<((PathBuf, u128, u64), ObjMesh)>> = Mutex::new(None);
    let m = std::fs::metadata(obj_path).map_err(|e| format!("{}: {e}", obj_path.display()))?;
    let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let key = (obj_path.to_path_buf(), mt, m.len());
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, h)) = c.as_ref() {
        if *k == key {
            return Ok(h.clone());
        }
    }
    let h = parse_obj(obj_path)?;
    *c = Some((key, h.clone()));
    Ok(h)
}

fn mapping_of(reg: &Registry, meta: &Val) -> IndexMap<String, String> {
    let mut m = IndexMap::new();
    if let Some(o) = meta.get("materials").and_then(|x| x.as_object()) {
        for (k, v) in o {
            if let Some(v) = v.as_str() {
                if reg.get("materials", v).is_some() {
                    m.insert(k.clone(), v.to_string());
                }
            }
        }
    }
    m
}

fn display_name(meta: &Val, obj_path: &Option<PathBuf>, meta_path: &Path) -> String {
    match meta.get("name") {
        Some(n) => crate::script::pyfmt::py_str(n),
        None => stem_of(obj_path.as_deref().unwrap_or(meta_path)),
    }
}

/// 読み込みメニュー用の下調べ
pub fn inspect(reg: &Registry, p: &Path) -> Result<ImportInfo, String> {
    let (meta, obj_path, meta_path) = resolve(p)?;
    let mut info = ImportInfo {
        name: display_name(&meta, &obj_path, &meta_path),
        requires: meta.list("requires").iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        description: meta.get("description").map(crate::script::pyfmt::py_str).unwrap_or_default(),
        meta: meta.clone(),
        obj_path: obj_path.clone(),
        meta_path,
        scale: 1.0,
        ..Default::default()
    };
    if meta.get("voxels").map_or(false, crate::util::val::truthy) {
        info.kind = "voxels".into();
        info.voxel_size = Some(meta.f("voxel_size", 0.5));
        return Ok(info);
    }
    let op = match obj_path.filter(|p| p.exists()) {
        Some(p) => p,
        None => return Err(format!("OBJ が見つかりません: {}", info.obj_path.as_ref().map_or("None".into(), |p| p.display().to_string()))),
    };
    let h = parse_cached(&op)?;
    if h.tris.is_empty() {
        return Err("面（f）がありません。閉じた立体の OBJ が必要です".into());
    }
    let (lo, hi) = bounds(&h.verts);
    info.kind = "obj".into();
    info.extent = v3::sub(hi, lo);
    info.n_tris = h.tris.len();
    info.groups = h.tri_mat.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect();
    info.scale = meta.f("scale", 1.0);
    info.voxel_size = meta.get("voxel_size").and_then(as_f64);
    info.default_material = meta.get("default_material").and_then(|x| x.as_str()).map(String::from);
    info.mapping = mapping_of(reg, &meta);
    Ok(info)
}

/// 読み込む。外部 OBJ のときは voxel_size・scale・default_material を上書きできる
pub fn import_construct(reg: &Registry, obj_or_json: &Path, voxel_size: Option<f64>, scale: Option<f64>, default_material: Option<&str>,
                        max_cells: i64) -> Result<ImportData, String> {
    let (meta, obj_path, meta_path) = resolve(obj_or_json)?;
    let mut size = meta.f("voxel_size", 1.0);
    let name = display_name(&meta, &obj_path, &meta_path);
    if let Some(mv) = meta.get("voxels").and_then(|v| v.as_array()).filter(|a| !a.is_empty()) {
        let dflt = meta.s("default_material", "steel").to_string();
        let mut voxels = Vec::new();
        for v in mv {
            let a = v.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
            if a.len() < 4 {
                continue;
            }
            let cell = [as_i64(&a[0]).unwrap_or(0), as_i64(&a[1]).unwrap_or(0), as_i64(&a[2]).unwrap_or(0)];
            let m = a[3].as_str().filter(|m| reg.get("materials", m).is_some()).map(String::from).unwrap_or_else(|| dflt.clone());
            let mut dev = a.get(4).filter(|d| crate::util::val::truthy(d)).cloned();
            if let Some(d) = &dev {
                let def = d.s("def", "");
                if reg.get("devices", def).is_none() {
                    log::warn!(target: "obj", "未知の機器 {def} を素材ボクセルに置き換えます");
                    dev = None;
                }
            }
            voxels.push(Voxel { cell, mat: m, dev });
        }
        let links = meta.get("links").and_then(|l| l.as_array()).filter(|a| !a.is_empty()).map(|ls| {
            ls.iter()
                .filter_map(|l| {
                    let a = crate::util::val::as_i3(l.get(0)?)?;
                    let b = crate::util::val::as_i3(l.get(1)?)?;
                    Some(crate::core::construct::link_key(a, b))
                })
                .collect::<BTreeSet<_>>()
        });
        log::info!(target: "obj", "読み込み（ボクセルデータ）: {name} {} ボクセル", voxels.len());
        let mut scripts: IndexMap<String, String> = meta.get("scripts").and_then(|s| s.as_object())
            .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default();
        // 古い出力などでプログラムが入っていなければ、出力元のワールドの scripts から探す
        let srcd = meta_path.parent().and_then(|p| p.parent()).unwrap_or(Path::new(".")).join("scripts");
        let states: Vec<Dict> = voxels.iter().filter_map(|v| v.dev.as_ref()?.get("state")?.as_object().cloned()).collect();
        for f in script_files(states.iter()) {
            let fp = srcd.join(&f);
            if !scripts.contains_key(&f) && fp.exists() {
                scripts.insert(f.clone(), read_text(&fp)?);
                if let Some(stem) = f.strip_suffix(".blocks.json") {
                    let pf = srcd.join(format!("{stem}.py"));
                    if pf.exists() {
                        scripts.insert(format!("{stem}.py"), read_text(&pf)?);
                    }
                }
            }
        }
        let storage = meta.get("storage").and_then(|s| s.as_object()).cloned().unwrap_or_default();
        return Ok(ImportData { name, size, voxels, links, storage, scripts });
    }
    let op = match obj_path.filter(|p| p.exists()) {
        Some(p) => p,
        None => return Err(format!("OBJ が見つかりません: {}", meta_path.with_extension("obj").display())),
    };
    let mut h = parse_cached(&op)?;
    if let Some(v) = voxel_size {
        size = v;
    }
    let sc = scale.unwrap_or_else(|| meta.f("scale", 1.0));
    for v in h.verts.iter_mut() {
        *v = v3::scl(*v, sc);
    }
    let mapping = mapping_of(reg, &meta);
    let mut default = match default_material.filter(|d| !d.is_empty()) {
        Some(d) => d.to_string(),
        None => meta.s("default_material", "steel").to_string(),
    };
    if reg.get("materials", &default).is_none() {
        default = "steel".into();
    }
    let voxels = voxelize(&h, size, &mapping, &default, max_cells)?;
    log::info!(target: "obj", "読み込み（OBJボクセル化）: {} 三角形 {} → {} ボクセル",
               op.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), h.tris.len(), voxels.len());
    Ok(ImportData { name, size, voxels, links: None, storage: Dict::new(), scripts: IndexMap::new() })
}

/// 設計図（最初から入っている構築物）の置き場：[(グループ名, フォルダ)]。本体の sauce/blueprints と、入っている MOD の blueprints/
pub fn blueprint_dirs(mods: &[String]) -> Vec<(String, PathBuf)> {
    let mut out = vec![("設計図".to_string(), paths::sauce().join("blueprints"))];
    for m in mods {
        let d = paths::mods().join(m).join("blueprints");
        if d.is_dir() {
            out.push((format!("設計図（{}）", modmeta::name_of(m, None)), d));
        }
    }
    out
}

fn scan(d: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
    let files: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect();
    let mut v: Vec<PathBuf> = files.iter().filter(|p| p.extension().map_or(false, |e| e == "obj")).cloned().collect();
    for p in &files {
        let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(stem) = n.strip_suffix(".alp.json") {
            if !d.join(format!("{stem}.obj")).exists() {
                v.push(p.clone());
            }
        }
    }
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
    v
}

/// 読み込めるファイルの一覧: [(グループ名, パス)]
pub fn list_sources(world_dir: &Path, saves_dir: &Path, mods: &[String]) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for (g, d) in blueprint_dirs(mods) {
        for p in scan(&d) {
            out.push((g.clone(), p));
        }
    }
    for p in scan(&world_dir.join("imports")) {
        out.push(("imports".into(), p));
    }
    for p in scan(&world_dir.join("exports")) {
        out.push(("exports".into(), p));
    }
    // マルチプレイで参加中に F9 で出力したもの（自分の PC）
    for p in scan(&saves_dir.join(".net").join("exports")) {
        out.push(("マルチプレイで出力".into(), p));
    }
    let wr = std::fs::canonicalize(world_dir).unwrap_or_else(|_| world_dir.to_path_buf());
    if let Ok(rd) = std::fs::read_dir(saves_dir) {
        let mut ds: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        ds.sort();
        for wd in ds {
            let n = wd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if wd.is_dir() && !n.starts_with('.') && std::fs::canonicalize(&wd).unwrap_or_else(|_| wd.clone()) != wr {
                for p in scan(&wd.join("exports")) {
                    out.push((format!("{n} の exports"), p));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg() -> Registry {
        let mut r = Registry::default();
        let mut mats = IndexMap::new();
        for m in ["steel", "wood"] {
            mats.insert(m.to_string(), json!({"id": m, "color": [0.5, 0.5, 0.5]}));
        }
        r.defs.insert("materials".into(), mats);
        let mut devs = IndexMap::new();
        devs.insert("computer".to_string(), json!({"id": "computer", "type": "computer"}));
        r.defs.insert("devices".into(), devs);
        r
    }

    #[test]
    fn obj_voxelize_and_blueprint() {
        let d = std::env::temp_dir().join(format!("alpedia_objio_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("w").join("exports")).unwrap();
        std::fs::create_dir_all(d.join("w").join("scripts")).unwrap();
        // 1 m の立方体
        let cube = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\nusemtl wood_part\n\
                    f 1 3 2\nf 1 4 3\nf 5 6 7\nf 5 7 8\nf 1 2 6\nf 1 6 5\nf 2 3 7\nf 2 7 6\nf 3 4 8\nf 3 8 7\nf 4 1 5\nf 4 5 8\n";
        std::fs::write(d.join("cube.obj"), cube).unwrap();
        std::fs::write(d.join("cube.alp.json"), r#"{"materials": {"wood_part": "wood", "x": "nope"}, "voxel_size": 0.5}"#).unwrap();
        let r = reg();
        let info = inspect(&r, &d.join("cube.obj")).unwrap();
        assert_eq!(info.kind, "obj");
        assert_eq!(info.n_tris, 12);
        assert_eq!(info.groups, vec!["wood_part"]);
        assert_eq!(info.mapping.len(), 1);
        let data = import_construct(&r, &d.join("cube.obj"), None, None, None, 200000).unwrap();
        assert_eq!(data.voxels.len(), 8);
        assert!(data.voxels.iter().all(|v| v.mat == "wood"));
        let big = import_construct(&r, &d.join("cube.obj"), Some(0.001), None, None, 1000);
        assert!(big.unwrap_err().contains("大きすぎます"));
        // ボクセルデータの設計図（未知の素材・機器は置き換える。プログラムは出力元の scripts から）
        std::fs::write(d.join("w").join("scripts").join("a.py"), "def tick(api):\n    pass\n").unwrap();
        let bp = json!({"name": "船", "voxel_size": 0.5, "voxels": [[0, 0, 0, "unobtainium", null],
            [1, 0, 0, "steel", {"def": "computer", "dir": 2, "state": {"script": "a.py"}}],
            [2, 0, 0, "steel", {"def": "warp", "dir": 2}]], "links": [[[0, 0, 0], [1, 0, 0]]]});
        std::fs::write(d.join("w").join("exports").join("ship.alp.json"), bp.to_string()).unwrap();
        let data = import_construct(&r, &d.join("w").join("exports").join("ship.alp.json"), None, None, None, 200000).unwrap();
        assert_eq!(data.name, "船");
        assert_eq!(data.voxels[0].mat, "steel");
        assert!(data.voxels[1].dev.is_some());
        assert!(data.voxels[2].dev.is_none());
        assert_eq!(data.links.as_ref().unwrap().len(), 1);
        assert!(data.scripts.contains_key("a.py"));
        let src = list_sources(&d.join("other"), &d, &[]);
        assert!(src.iter().any(|(g, p)| g == "w の exports" && p.ends_with("ship.alp.json")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
