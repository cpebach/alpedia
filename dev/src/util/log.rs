//! logs/ にログを書く（latest.log と日時つきのファイル。古い物は 10 個まで残す）。画面（標準エラー）にも出す。
//! 書き方は `log::info!(target: "world", "...")`（`log` クレートのマクロ）。

use std::io::Write;
use std::sync::Mutex;

struct Logger {
    files: Mutex<Vec<std::fs::File>>,
    level: log::LevelFilter,
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= self.level
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let t = now_hms();
        let target = r.target();
        let name = if target.is_empty() || target == "alpedia" { "alpedia".to_string() } else if target.starts_with("alpedia") {
            target.replace("::", ".")
        } else {
            format!("alpedia.{target}")
        };
        let line = format!("{t} [{}] {name}: {}\n", level_name(r.level()), r.args());
        let _ = std::io::stderr().write_all(line.as_bytes());
        if let Ok(mut fs) = self.files.lock() {
            for f in fs.iter_mut() {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }
    fn flush(&self) {
        if let Ok(mut fs) = self.files.lock() {
            for f in fs.iter_mut() {
                let _ = f.flush();
            }
        }
    }
}

fn level_name(l: log::Level) -> &'static str {
    match l {
        log::Level::Error => "ERROR",
        log::Level::Warn => "WARNING",
        log::Level::Info => "INFO",
        log::Level::Debug => "DEBUG",
        log::Level::Trace => "TRACE",
    }
}

/// 今の時刻（その土地の時刻。時:分:秒）
pub fn now_hms() -> String {
    let (_, _, _, h, m, s) = local_now();
    format!("{h:02}:{m:02}:{s:02}")
}

/// 今の日時（年, 月, 日, 時, 分, 秒）。その土地の時刻
pub fn local_now() -> (i64, u32, u32, u32, u32, u32) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    civil(secs + local_offset_secs())
}

/// 時差（秒）。Windows・Linux とも C の localtime を使わずに、環境変数 TZ が無ければ OS に聞く
pub fn local_offset_secs() -> i64 {
    static OFF: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| {
        #[cfg(windows)]
        {
            #[repr(C)]
            struct SystemTime { y: u16, mo: u16, dow: u16, d: u16, h: u16, mi: u16, s: u16, ms: u16 }
            #[repr(C)]
            struct Tzi { bias: i32, sname: [u16; 32], sdate: SystemTime, sbias: i32, dname: [u16; 32], ddate: SystemTime, dbias: i32 }
            extern "system" {
                fn GetTimeZoneInformation(tz: *mut Tzi) -> u32;
            }
            unsafe {
                let mut tz: Tzi = std::mem::zeroed();
                let r = GetTimeZoneInformation(&mut tz);
                let mut bias = tz.bias;
                if r == 2 {
                    bias += tz.dbias;
                } else if r == 1 {
                    bias += tz.sbias;
                }
                -(bias as i64) * 60
            }
        }
        #[cfg(not(windows))]
        {
            unsafe {
                let t = libc::time(std::ptr::null_mut());
                let mut tm: libc::tm = std::mem::zeroed();
                libc::localtime_r(&t, &mut tm);
                tm.tm_gmtoff as i64
            }
        }
    })
}

/// UNIX 時刻（秒）→ (年, 月, 日, 時, 分, 秒)
pub fn civil(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (h, m, s) = ((rem / 3600) as u32, ((rem % 3600) / 60) as u32, (rem % 60) as u32);
    // Howard Hinnant の日付の計算
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if mo <= 2 { y + 1 } else { y }, mo, d, h, m, s)
}

/// 日時の印（20261217-093000）
pub fn stamp() -> String {
    let (y, mo, d, h, m, s) = local_now();
    format!("{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}")
}

/// 落ちた（panic した）理由と場所をログにも残す（X-92）
fn log_panics() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!(target: "panic", "{info}\n{}", std::backtrace::Backtrace::force_capture());
        log::logger().flush();
        prev(info);
    }));
}

/// ログを始める（2 回目からは何もしない）。file = false ならファイルに書かない（テスト用）
pub fn setup(level: &str, file: bool) {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        let lv = match level.to_ascii_uppercase().as_str() {
            "DEBUG" => log::LevelFilter::Debug,
            "WARNING" | "WARN" => log::LevelFilter::Warn,
            "ERROR" => log::LevelFilter::Error,
            "TRACE" => log::LevelFilter::Trace,
            _ => log::LevelFilter::Info,
        };
        let mut files = vec![];
        if file {
            let dir = super::paths::logs();
            let _ = std::fs::create_dir_all(&dir);
            // 古いログを整理（10 個まで）
            let mut old: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).map_or(false, |n| n.starts_with("alpedia-") && n.ends_with(".log")))
                .collect();
            old.sort();
            if old.len() >= 10 {
                for f in &old[..old.len() - 9] {
                    let _ = std::fs::remove_file(f);
                }
            }
            for name in ["latest.log".to_string(), format!("alpedia-{}.log", stamp())] {
                if let Ok(f) = std::fs::File::create(dir.join(name)) {
                    files.push(f);
                }
            }
        }
        let lg = Logger { files: Mutex::new(files), level: lv };
        if log::set_boxed_logger(Box::new(lg)).is_ok() {
            log::set_max_level(lv);
        }
        if file {
            log_panics();
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn civil_dates() {
        assert_eq!(super::civil(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(super::civil(1_797_465_600), (2026, 12, 17, 0, 0, 0));
    }
}
