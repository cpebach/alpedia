//! 裏で進める仕事：ファイルの書き出しなど、画面を止めたくない物。担当：共通。
//!
//! 頼んだ順に 1 つずつ進む。読む前・終わる前には wait() で書き終わるのを待つ。

use std::sync::Mutex;
use std::thread::JoinHandle;

static JOB: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// f を裏で進める（前に頼んだ物が終わってから）。f の中で run・wait を呼ばないこと
pub fn run(f: impl FnOnce() + Send + 'static) {
    let mut j = JOB.lock().unwrap_or_else(|e| e.into_inner());
    let prev = j.take();
    *j = Some(std::thread::spawn(move || {
        if let Some(p) = prev {
            let _ = p.join();
        }
        f();
    }));
}

/// 頼んだ物がすべて終わるまで待つ
pub fn wait() {
    // 待っている間も鍵を持つ：別のスレッドが同時に待ったとき、「もう無い」と思って先へ進まないように
    let mut j = JOB.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(j) = j.take() {
        let _ = j.join();
    }
}

/// 並べた物を、いくつかのスレッドに分けて変換する（順番はそのまま）
pub fn par_map<T: Sync, R: Send>(v: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(v.len());
    if n < 2 {
        return v.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..n).map(|_| s.spawn(|| {
            let mut o = vec![];
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(x) = v.get(i) else { return o };
                o.push((i, f(x)));
            }
        })).collect();
        hs.into_iter().flat_map(|h| h.join().expect("並べて変換する仕事")).collect()
    });
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[test]
    fn runs_in_order_and_waits() {
        static N: AtomicUsize = AtomicUsize::new(0);
        run(|| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            N.store(1, Ordering::SeqCst);
        });
        run(|| {
            let _ = N.compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst);
        });
        wait();
        assert_eq!(N.load(Ordering::SeqCst), 2, "頼んだ順に、全部終わる");
        // 何人が同時に待っても、全員が終わるまで待つ
        static M: AtomicUsize = AtomicUsize::new(0);
        run(|| {
            std::thread::sleep(std::time::Duration::from_millis(80));
            M.store(1, Ordering::SeqCst);
        });
        let hs: Vec<_> = (0..4).map(|_| std::thread::spawn(|| {
            wait();
            M.load(Ordering::SeqCst)
        })).collect();
        assert!(hs.into_iter().all(|h| h.join().unwrap() == 1), "同時に待っても、終わる前に進まない");
        let v: Vec<usize> = (0..100).collect();
        assert_eq!(par_map(&v, |x| x * 2), v.iter().map(|x| x * 2).collect::<Vec<_>>(), "順番はそのまま");
    }
}
