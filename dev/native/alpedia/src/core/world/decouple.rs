//! ワールド：切り離し（多段式ロケットの段を切り離す。A-01）。担当：ワールド。
//!
//! 切り離し（decoupler）は向きのある機器。操縦席のホットバーの「次の段を切り離す」を使うたびに、まだ使っていない切り離しのうち
//! 操縦席からいちばん遠い 1 つ（同じ名前の切り離しはまとめて）が、出力面の結合を外す。外れた部分は別の構築物になり、
//! 互いに少し離れる向きに押される。1 回きり（使った切り離しはそのまま残る）。プログラムからは state["fire"] = True でも外せる。

use super::needs::{self, ConstructNeeds};
use super::World;
use crate::core::construct::Construct;
use crate::util::v3;
use crate::util::{Val, ValExt};

/// 分かれた部分を押し離す速さ（m/s）
pub const PUSH: f64 = 1.5;

/// 切り離しを使う（ワールドに足す前の分かれた部分を返す）。c だけで済む所
pub fn fire_decouplers_in(c: &mut Construct) -> Option<Vec<Construct>> {
    let ids = c.dev_ids(Some("decoupler"));
    if ids.is_empty() {
        return None;
    }
    let mut fire: Vec<usize> = vec![];
    for &i in &ids {
        let st = &mut c.devs[i].as_mut().unwrap().state;
        let f = st.remove("fire").map_or(false, |v| crate::util::val::truthy(&v));
        if f && !st.b("fired", false) {
            fire.push(i);
        }
    }
    let pressed = c.stage_req;
    c.stage_req = false;
    if pressed {
        // 操縦席からいちばん遠い、まだ使っていない切り離し（同じ名前の物も）
        let seat = c.dev_ids(Some("seat"));
        let centers = c.voxel_centers();
        let s0 = match seat.first() {
            Some(&s) => centers[s],
            None => c.center_of_mass(),
        };
        let fired = |c: &Construct, i: usize| c.devs[i].as_ref().map_or(true, |d| d.state.b("fired", false));
        let mut best: Option<(f64, usize)> = None;
        for &i in &ids {
            if fired(c, i) {
                continue;
            }
            let dist = v3::norm2(v3::sub(centers[i], s0));
            if best.map_or(true, |b| dist > b.0) {
                best = Some((dist, i));
            }
        }
        if let Some((_, b)) = best {
            let name = c.devs[b].as_ref().unwrap().name.clone();
            for &i in &ids {
                if i == b || (!name.is_empty() && c.devs[i].as_ref().unwrap().name == name && !fired(c, i)) {
                    fire.push(i);
                }
            }
        }
    }
    if fire.is_empty() {
        return None;
    }
    fire.sort_unstable();
    fire.dedup();
    let com0 = c.center_of_mass();
    let mut any = false;
    for i in fire {
        c.devs[i].as_mut().unwrap().state.insert("fired".into(), Val::Bool(true));
        any |= needs::actuator::act_cmd_detach(c, i);
    }
    if !any {
        return None;
    }
    let mut parts = c.split();
    for part in &mut parts {
        // 分かれた部分を互いに離れる向きに押す
        let d = v3::sub(part.center_of_mass(), com0);
        let n = v3::norm(d);
        if n > 1e-6 {
            let dv = v3::scl(d, PUSH / n);
            part.add_velocity(dv);
            c.add_velocity(v3::scl(dv, -0.3));
        }
        part.wake();
    }
    c.wake();
    Some(parts)
}

impl World {
    /// ホットバーの「次の段」（c.stage_req）・プログラム（state["fire"]）で切り離しを使う
    pub fn fire_decouplers(&mut self, cid: &str) {
        let Some(c) = self.constructs.get_mut(cid) else { return };
        let Some(parts) = fire_decouplers_in(c) else { return };
        for p in parts {
            self.add_construct(p);
        }
        self.message("切り離しました");
    }
}
