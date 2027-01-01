//! ゲームの時計。ふだんは PC の時計。録画（自動プレイ）のときは「1 コマ = 決まった秒」で進む仮の時計にできる
//! （描くのに時間が掛かっても、画面の動き・ムービー・セリフの間合いが、ちょうどの速さで録れる）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

static ON: AtomicBool = AtomicBool::new(false);
static AT: AtomicU64 = AtomicU64::new(0);

/// 仮の時計にして、時刻（秒）を決める
pub fn set_virtual(t: f64) {
    AT.store(t.to_bits(), Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
}

/// 仮の時計か（録画中か）
pub fn is_virtual() -> bool {
    ON.load(Ordering::Relaxed)
}

/// 仮の時計を進める
pub fn advance(dt: f64) {
    if is_virtual() {
        set_virtual(f64::from_bits(AT.load(Ordering::Relaxed)) + dt);
    }
}

/// 起動してからの秒（仮の時計ならその時刻）
pub fn mono() -> f64 {
    if is_virtual() {
        return f64::from_bits(AT.load(Ordering::Relaxed));
    }
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// 1970 年からの秒（仮の時計ならその時刻）
pub fn wall() -> f64 {
    if is_virtual() {
        return mono();
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// ある時刻（std::time::Instant と同じ使い方。仮の時計にも従う）
#[derive(Clone, Copy, Debug)]
pub struct Moment(f64);

impl Moment {
    pub fn now() -> Moment {
        Moment(mono())
    }
    pub fn elapsed(&self) -> Duration {
        Duration::from_secs_f64((mono() - self.0).max(0.0))
    }
    pub fn duration_since(&self, o: Moment) -> Duration {
        Duration::from_secs_f64((self.0 - o.0).max(0.0))
    }
}
