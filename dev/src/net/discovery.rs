//! LAN の中のワールドを見つける：ホストは1秒ごとに UDP のブロードキャストで「ここでワールドを公開中」と知らせ
//! （`Announcer`）、参加する側はそれを聞いて一覧を作る（`Browser`）。この PC の IP アドレス（`local_addresses`）も。

use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{MAGIC, PROTO};
use crate::util::val::{Dict, Val, ValExt};

fn hostname() -> Option<String> {
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME").ok()
    }
    #[cfg(not(windows))]
    {
        let mut buf = [0u8; 256];
        let r = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
        if r != 0 {
            return None;
        }
        let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        Some(String::from_utf8_lossy(&buf[..n]).into_owned())
    }
}

/// この PC の LAN 側の IP アドレス（表示用。見つからなければ 127.0.0.1）
pub fn local_addresses() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // 外へ向かう道の自分の側のアドレス（実際には何も送らない）
    if let Ok(s) = UdpSocket::bind("0.0.0.0:0") {
        if s.connect("10.255.255.255:1").is_ok() {
            if let Ok(a) = s.local_addr() {
                let ip = a.ip().to_string();
                if ip != "0.0.0.0" {
                    out.push(ip);
                }
            }
        }
    }
    if let Some(h) = hostname() {
        if let Ok(addrs) = (h.as_str(), 0).to_socket_addrs() {
            for a in addrs {
                if let SocketAddr::V4(v4) = a {
                    let ip = v4.ip().to_string();
                    if !out.contains(&ip) && !ip.starts_with("127.") {
                        out.push(ip);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        out.push("127.0.0.1".into());
    }
    out
}

/// 知らせのバイト列：info の辞書の頭に magic・proto を足した JSON
fn announce_bytes(info: &Val) -> Vec<u8> {
    let mut d = Dict::new();
    d.insert("magic".into(), Val::from(MAGIC));
    d.insert("proto".into(), Val::from(PROTO));
    if let Some(o) = info.as_object() {
        for (k, v) in o {
            d.insert(k.clone(), v.clone());
        }
    }
    serde_json::to_vec(&Val::Object(d)).unwrap_or_default()
}

/// ホスト：1秒ごとに LAN（255.255.255.255）とこの PC（127.0.0.1）の port へ知らせる。
/// 中身は `set_info` で変える（ワールド名・ホスト名・TCP のポート・人数・合言葉の有無・MOD など）。
/// 落とす（drop）か `close()` でやめる
pub struct Announcer {
    alive: Arc<AtomicBool>,
    info: Arc<Mutex<Val>>,
}

impl Announcer {
    /// info：知らせる辞書（`port` に TCP のポートを入れておく）。port：UDP の知らせのポート（ふつうは `DISCOVERY_PORT`）
    pub fn new(info: Val, port: u16) -> Result<Announcer, String> {
        let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("LAN への知らせ: {e}"))?;
        let _ = s.set_broadcast(true);
        let alive = Arc::new(AtomicBool::new(true));
        let info = Arc::new(Mutex::new(info));
        let (a2, i2) = (alive.clone(), info.clone());
        std::thread::Builder::new()
            .name("net-announce".into())
            .spawn(move || {
                while a2.load(Ordering::SeqCst) {
                    let b = announce_bytes(&i2.lock().unwrap());
                    for t in ["255.255.255.255", "127.0.0.1"] {
                        let _ = s.send_to(&b, (t, port));
                    }
                    for _ in 0..10 {
                        if !a2.load(Ordering::SeqCst) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .map_err(|e| format!("LAN への知らせのスレッド: {e}"))?;
        Ok(Announcer { alive, info })
    }

    /// 知らせる中身を変える（次の知らせから）
    pub fn set_info(&self, info: Val) {
        *self.info.lock().unwrap() = info;
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl Drop for Announcer {
    fn drop(&mut self) {
        self.close();
    }
}

/// 見つかったワールド
#[derive(Debug, Clone, PartialEq)]
pub struct FoundWorld {
    /// ホストの IP
    pub ip: String,
    /// ホストの TCP のポート（知らせの `port`）
    pub port: u16,
    /// 知らせの中身（magic・proto・world・host・players・locked・mods など）
    pub info: Val,
}

struct Found {
    t: Instant,
    info: Val,
}

/// 参加する側：LAN の知らせを聞いて、公開中のワールドの一覧を作る。落とす（drop）か `close()` でやめる
pub struct Browser {
    found: Arc<Mutex<HashMap<(String, u16), Found>>>,
    alive: Arc<AtomicBool>,
    error: Option<String>,
}

impl Browser {
    /// port：UDP の知らせのポート（ふつうは `DISCOVERY_PORT`）。開けなかったときは `error()` にわけが入り、`alive()` は偽
    pub fn new(port: u16) -> Browser {
        let found: Arc<Mutex<HashMap<(String, u16), Found>>> = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let sock = (|| -> std::io::Result<UdpSocket> {
            let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
            s.set_reuse_address(true)?;
            #[cfg(all(unix, not(any(target_os = "solaris", target_os = "illumos"))))]
            let _ = s.set_reuse_port(true);
            let addr: SocketAddr = ([0, 0, 0, 0], port).into();
            s.bind(&addr.into())?;
            let u: UdpSocket = s.into();
            u.set_read_timeout(Some(Duration::from_millis(300)))?;
            Ok(u)
        })();
        let sock = match sock {
            Ok(s) => s,
            Err(e) => {
                alive.store(false, Ordering::SeqCst);
                return Browser { found, alive, error: Some(format!("LAN の知らせを聞けません（UDP {port}）: {e}")) };
            }
        };
        let (f2, a2) = (found.clone(), alive.clone());
        let _ = std::thread::Builder::new().name("net-browse".into()).spawn(move || {
            let mut buf = vec![0u8; 65536];
            while a2.load(Ordering::SeqCst) {
                let (n, addr) = match sock.recv_from(&mut buf) {
                    Ok(x) => x,
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                    // Windows では、届かなかった送り先の知らせ（ICMP）でエラーになることがある。聞き続ける
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue,
                    Err(_) => break,
                };
                let v: Val = match serde_json::from_slice(&buf[..n]) {
                    Ok(v @ Val::Object(_)) => v,
                    _ => continue,
                };
                if v.s("magic", "") != MAGIC {
                    continue;
                }
                let p = v.i("port", super::PORT as i64);
                if !(1..=65535).contains(&p) {
                    continue;
                }
                let p = p as u16;
                let ip = addr.ip().to_string();
                let mut f = f2.lock().unwrap();
                // 同じホストが LAN 側と 127.0.0.1 の両方から届いたら、LAN 側だけを並べる
                if ip.starts_with("127.") && f.keys().any(|k| k.0 != ip && k.1 == p) {
                    continue;
                }
                if !ip.starts_with("127.") {
                    f.retain(|k, _| !(k.0.starts_with("127.") && k.1 == p));
                }
                f.insert((ip, p), Found { t: Instant::now(), info: v });
            }
            a2.store(false, Ordering::SeqCst);
        });
        Browser { found, alive, error: None }
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// 開けなかったわけ
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// max_age 秒以内に知らせが届いたワールド（ip・port の順。ふつうは 3.5 秒）
    pub fn worlds(&self, max_age: f64) -> Vec<FoundWorld> {
        let f = self.found.lock().unwrap();
        let mut out: Vec<FoundWorld> = f
            .iter()
            .filter(|(_, x)| x.t.elapsed().as_secs_f64() < max_age)
            .map(|(k, x)| FoundWorld { ip: k.0.clone(), port: k.1, info: x.info.clone() })
            .collect();
        out.sort_by(|a, b| (&a.ip, a.port).cmp(&(&b.ip, b.port)));
        out
    }

    pub fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.close();
    }
}
