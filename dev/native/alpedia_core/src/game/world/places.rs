//! ワールド：マップの場所と路線（A-27）
//!
//! MOD が map_places / map_routes で場所（大都市・村・港・名所など）と路線を出し、
//! 本体は 1 秒ごとにプレイヤーが場所の半径に入ったかを見て、world.json の "visited"（id → 初めて訪れた時刻）に残す。
//! マップ（main/client_rs/map_screen.py）は訪れた場所と、両端を訪れた路線だけを描く。

use super::*;
use crate::game::planet::pla;

/// 何秒ごとに訪れたかを見るか
const VISIT_EVERY: f64 = 1.0;

impl World {
    fn planet_index(slf: &Bound<'_, Self>, pl: &Bound<'_, PyAny>) -> R<Option<usize>> {
        if pl.is_none() {
            return Ok(None);
        }
        if let Ok(i) = pl.extract::<usize>() {
            return Ok(Some(i));
        }
        for (i, x) in Self::g_planets(slf)?.iter()?.enumerate() {
            if x?.is(pl) {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// 1 秒ごと（step から）：プレイヤーが入った場所を訪れたことにする
    pub(crate) fn visit_tick(slf: &Bound<'_, Self>, dt: f64) -> R<()> {
        let py = slf.py();
        let t = slf.getattr("_visit_t").and_then(|x| x.extract::<f64>()).unwrap_or(0.0) + dt;
        if t < VISIT_EVERY {
            slf.setattr("_visit_t", t)?;
            return Ok(());
        }
        slf.setattr("_visit_t", 0.0)?;
        let places = Self::map_places(slf)?;
        if places.is_empty() {
            return Ok(());
        }
        let mut ps: Vec<V3> = vec![];
        for p in Self::all_players(slf)? {
            if !p.is_none() {
                ps.push(v3(&p.getattr("pos")?)?);
            }
        }
        let visited = Self::g_settings(slf)?.dsetdefault("visited", PyDict::new_bound(py))?;
        let time = slf.borrow().time;
        for pl in places.iter() {
            let id = pl.get_item("id")?;
            if visited.contains(&id)? {
                continue;
            }
            let c = v3(&pl.get_item("pos")?)?;
            let r: f64 = pl.get_item("radius")?.extract()?;
            if ps.iter().any(|p| { let q = sub(*p, c); dot(q, q) < r * r }) {
                visited.set_item(&id, time)?;
                let name = pl.get_item("name")?.str()?.to_string();
                if !name.is_empty() {
                    Self::message(slf, &format!("マップに「{name}」を載せました（K でマップ）"))?;
                }
            }
        }
        Ok(())
    }
}

#[pymethods]
impl World {
    /// MOD が出す場所（"planet" は惑星の番号にそろえる。"radius" が無ければ 150 m）
    pub(crate) fn map_places<'py>(slf: &Bound<'py, Self>) -> R<Bound<'py, PyList>> {
        let py = slf.py();
        let out = PyList::empty_bound(py);
        for a in Self::addons_v(slf)? {
            let Ok(f) = a.getattr("map_places") else { continue };
            let r = f.call1((slf,))?;
            if r.is_none() {
                continue;
            }
            for it in r.iter()? {
                let it = it?;
                let d = PyDict::new_bound(py);
                d.update(it.downcast::<pyo3::types::PyMapping>()?)?;
                let pi = Self::planet_index(slf, &d.dget2("planet", py.None())?)?;
                let pi = match pi {
                    Some(i) => i,
                    None => match Self::nearest_planet_index(slf, v3(&d.dget1("pos")?)?)? { Some(i) => i, None => continue },
                };
                d.set_item("planet", pi)?;
                if !d.contains("radius")? {
                    d.set_item("radius", 150.0)?;
                }
                d.set_item("mod", a.getattr("name")?)?;
                out.append(d)?;
            }
        }
        Ok(out)
    }

    /// MOD が出す路線（"planet" は番号）
    pub(crate) fn map_routes<'py>(slf: &Bound<'py, Self>) -> R<Bound<'py, PyList>> {
        let py = slf.py();
        let out = PyList::empty_bound(py);
        for a in Self::addons_v(slf)? {
            let Ok(f) = a.getattr("map_routes") else { continue };
            let r = f.call1((slf,))?;
            if r.is_none() {
                continue;
            }
            for it in r.iter()? {
                let it = it?;
                let d = PyDict::new_bound(py);
                d.update(it.downcast::<pyo3::types::PyMapping>()?)?;
                if let Some(i) = Self::planet_index(slf, &d.dget2("planet", py.None())?)? {
                    d.set_item("planet", i)?;
                }
                out.append(d)?;
            }
        }
        Ok(out)
    }

    /// 場所の説明の行（MOD の map_detail）
    pub(crate) fn map_detail<'py>(slf: &Bound<'py, Self>, place_id: &Bound<'py, PyAny>) -> R<Bound<'py, PyList>> {
        let py = slf.py();
        for a in Self::addons_v(slf)? {
            let Ok(f) = a.getattr("map_detail") else { continue };
            let r = f.call1((slf, place_id))?;
            if !r.is_none() {
                return Ok(PyList::new_bound(py, r.iter()?.map(|x| x.and_then(|v| v.str().map(|s| s.into_any()))).collect::<R<Vec<_>>>()?));
            }
        }
        Ok(PyList::empty_bound(py))
    }

    /// 訪れたか
    pub(crate) fn is_visited(slf: &Bound<'_, Self>, place_id: &Bound<'_, PyAny>) -> R<bool> {
        let v = Self::g_settings(slf)?.dget1("visited")?;
        Ok(!v.is_none() && v.contains(place_id)?)
    }

    /// 点に一番近い惑星の番号（表面からの距離で）
    pub(crate) fn nearest_planet_index(slf: &Bound<'_, Self>, p: V3) -> R<Option<usize>> {
        let mut best: Option<(f64, usize)> = None;
        for (i, x) in Self::g_planets(slf)?.iter()?.enumerate() {
            let x = x?;
            let b = pla(&x)?.borrow();
            let c = v3(b.center.bind(slf.py()))?;
            let d = norm(sub(p, c)) - b.radius;
            if best.map_or(true, |q| d < q.0) {
                best = Some((d, i));
            }
        }
        Ok(best.map(|b| b.1))
    }
}
