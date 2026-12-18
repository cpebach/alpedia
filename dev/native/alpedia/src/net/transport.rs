//! TCP のつながり（`Conn`）・受けたものの列（`Inbox`）・つなぐ（`connect`）・受け付け（`Listener`）。
//! 送る・受けるはつながりごとのスレッドで行い、ゲーム側（メインスレッド）は毎フレーム `Inbox` から取り出すだけ。

use std::collections::VecDeque;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::msg::{decode, encode, Msg, MAX_FRAME};
use crate::util::val::Val;

// ---------------------------------------------------------------------------
// 受けたもの
// ---------------------------------------------------------------------------

/// つながりから届いたこと
#[derive(Debug, Clone)]
pub enum NetEvent {
    /// 新しいつながり（`Listener` が受け付けた。相手の IP）。この後にそのつながりのメッセージが続く
    Open(String),
    /// メッセージ
    Msg(Msg),
    /// つながりが切れた（わけ。自分から閉じたときは届かない）
    Closed(Option<String>),
}

struct InboxInner {
    q: Mutex<VecDeque<(Conn, NetEvent)>>,
    cv: Condvar,
}

/// 受けたもの (つながり, できごと) の列。いくつものつながりで1つの列を使ってよい。複製は同じ列を指す
#[derive(Clone)]
pub struct Inbox {
    inner: Arc<InboxInner>,
}

impl Default for Inbox {
    fn default() -> Self {
        Inbox::new()
    }
}

impl Inbox {
    pub fn new() -> Inbox {
        Inbox { inner: Arc::new(InboxInner { q: Mutex::new(VecDeque::new()), cv: Condvar::new() }) }
    }

    fn push(&self, c: Conn, e: NetEvent) {
        self.inner.q.lock().unwrap().push_back((c, e));
        self.inner.cv.notify_all();
    }

    /// 1つ取り出す（空なら None。待たない）
    pub fn try_get(&self) -> Option<(Conn, NetEvent)> {
        self.inner.q.lock().unwrap().pop_front()
    }

    /// 1つ取り出す。空なら timeout まで待つ（None ならずっと待つ）
    pub fn get(&self, timeout: Option<Duration>) -> Option<(Conn, NetEvent)> {
        let end = timeout.map(|t| Instant::now() + t);
        let mut q = self.inner.q.lock().unwrap();
        loop {
            if let Some(x) = q.pop_front() {
                return Some(x);
            }
            match end {
                None => q = self.inner.cv.wait(q).unwrap(),
                Some(e) => {
                    let now = Instant::now();
                    if now >= e {
                        return None;
                    }
                    q = self.inner.cv.wait_timeout(q, e - now).unwrap().0;
                }
            }
        }
    }

    /// 今ある物を全部取り出す
    pub fn drain(&self) -> Vec<(Conn, NetEvent)> {
        self.inner.q.lock().unwrap().drain(..).collect()
    }

    pub fn len(&self) -> usize {
        self.inner.q.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.q.lock().unwrap().is_empty()
    }
}

// ---------------------------------------------------------------------------
// 1本のつながり
// ---------------------------------------------------------------------------
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct ConnInner {
    id: u64,
    tag: String,
    stream: TcpStream,
    alive: AtomicBool,
    error: Mutex<Option<String>>,
    sent: AtomicU64,
    recv: AtomicU64,
    pending: AtomicUsize,
    tx: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    rx: Mutex<Option<mpsc::Receiver<Vec<u8>>>>,
    inbox: Inbox,
    started: AtomicBool,
}

/// TCP のつながり1本。複製は同じつながりを指す（比べる・HashMap のキーにするのはつながりの番号で）。
/// `send` はどのスレッドからでも呼べる（送るスレッドが順に送る）。受けたものは `inbox()` へ入る
#[derive(Clone)]
pub struct Conn {
    inner: Arc<ConnInner>,
}

impl PartialEq for Conn {
    fn eq(&self, o: &Conn) -> bool {
        self.inner.id == o.inner.id
    }
}
impl Eq for Conn {}
impl Hash for Conn {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.inner.id.hash(h)
    }
}
impl fmt::Debug for Conn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<Conn {} {}>", self.inner.id, self.inner.tag)
    }
}

impl Conn {
    fn wrap(stream: TcpStream, tag: String, inbox: Inbox) -> Conn {
        let _ = stream.set_nodelay(true);
        let _ = socket2::SockRef::from(&stream).set_keepalive(true);
        let (tx, rx) = mpsc::channel();
        Conn {
            inner: Arc::new(ConnInner {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                tag,
                stream,
                alive: AtomicBool::new(true),
                error: Mutex::new(None),
                sent: AtomicU64::new(0),
                recv: AtomicU64::new(0),
                pending: AtomicUsize::new(0),
                tx: Mutex::new(Some(tx)),
                rx: Mutex::new(Some(rx)),
                inbox,
                started: AtomicBool::new(false),
            }),
        }
    }

    /// 送る・受けるスレッドを始める（`connect`・`Listener` が呼ぶ。2回目からは何もしない）
    fn start(&self) {
        if self.inner.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("net-recv".into()).spawn(move || me.reader());
        let rx = self.inner.rx.lock().unwrap().take();
        if let Some(rx) = rx {
            let me = self.clone();
            let _ = std::thread::Builder::new().name("net-send".into()).spawn(move || me.writer(rx));
        }
    }

    fn set_error(&self, why: Option<String>) {
        let mut e = self.inner.error.lock().unwrap();
        if e.is_none() {
            *e = why;
        }
    }

    fn reader(self) {
        let mut s = match self.inner.stream.try_clone() {
            Ok(s) => s,
            Err(e) => {
                self.set_error(Some(e.to_string()));
                self.close(None);
                return;
            }
        };
        let res: Result<(), String> = (|| {
            while self.alive() {
                let mut h = [0u8; 5];
                read_exact(&mut s, &mut h)?;
                let ln = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
                if ln == 0 {
                    return Err("長さ 0 のメッセージ".into());
                }
                if ln > MAX_FRAME {
                    return Err(format!("大きすぎるメッセージ（{} MB）", ln >> 20));
                }
                let mut body = vec![0u8; ln - 1];
                read_exact(&mut s, &mut body)?;
                self.inner.recv.fetch_add(ln as u64 + 4, Ordering::Relaxed);
                let m = decode(h[4], &body)?;
                self.inner.inbox.push(self.clone(), NetEvent::Msg(m));
            }
            Ok(())
        })();
        let was = self.alive();
        if let Err(e) = res {
            if was {
                self.set_error(Some(e));
            }
        }
        self.close(None);
        if was {
            let why = self.error();
            self.inner.inbox.push(self.clone(), NetEvent::Closed(why));
        }
    }

    fn writer(self, rx: mpsc::Receiver<Vec<u8>>) {
        let mut s = match self.inner.stream.try_clone() {
            Ok(s) => s,
            Err(_) => return,
        };
        while let Ok(data) = rx.recv() {
            let r = s.write_all(&data);
            self.inner.pending.fetch_sub(1, Ordering::SeqCst);
            match r {
                Ok(()) => {
                    self.inner.sent.fetch_add(data.len() as u64, Ordering::Relaxed);
                }
                Err(e) => {
                    if self.alive() {
                        self.set_error(Some(e.to_string()));
                    }
                    self.close(None);
                    break;
                }
            }
        }
    }

    /// メッセージを送る（呼んだスレッドでバイト列にして、送るスレッドへ渡す）。
    /// 閉じたつながりには何もしない（Ok）。送れないメッセージ（大きすぎる）ならつながりを閉じてエラー
    pub fn send(&self, m: &Msg) -> Result<(), String> {
        if !self.alive() {
            return Ok(());
        }
        match encode(m) {
            Ok(data) => {
                if let Some(tx) = self.inner.tx.lock().unwrap().as_ref() {
                    self.inner.pending.fetch_add(1, Ordering::SeqCst);
                    if tx.send(data).is_err() {
                        self.inner.pending.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                Ok(())
            }
            Err(e) => {
                let why = format!("送れないメッセージ: {e}");
                self.close(Some(why.clone()));
                Err(why)
            }
        }
    }

    /// 値だけのメッセージを送る
    pub fn send_val(&self, v: Val) -> Result<(), String> {
        self.send(&Msg::new(v))
    }

    /// 送る順番を待っているメッセージの数（多いときは送るのを控える目安）
    pub fn pending(&self) -> usize {
        self.inner.pending.load(Ordering::SeqCst)
    }

    /// 閉じる（why はわけ。`error()` に残る）。自分から閉じたときは `Closed` は届かない
    pub fn close(&self, why: Option<String>) {
        if !self.inner.alive.swap(false, Ordering::SeqCst) {
            return;
        }
        self.set_error(why);
        self.inner.tx.lock().unwrap().take();
        let _ = self.inner.stream.shutdown(Shutdown::Both);
    }

    pub fn alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }
    /// 切れたわけ（最初の1つ）
    pub fn error(&self) -> Option<String> {
        self.inner.error.lock().unwrap().clone()
    }
    /// 相手の「IP:ポート」（つないだ側では「ホスト名:ポート」）
    pub fn tag(&self) -> &str {
        &self.inner.tag
    }
    /// つながりの番号（この PC の中で重ならない）
    pub fn id(&self) -> u64 {
        self.inner.id
    }
    pub fn sent_bytes(&self) -> u64 {
        self.inner.sent.load(Ordering::Relaxed)
    }
    pub fn recv_bytes(&self) -> u64 {
        self.inner.recv.load(Ordering::Relaxed)
    }
    /// 受けたものが入る列
    pub fn inbox(&self) -> Inbox {
        self.inner.inbox.clone()
    }
}

fn read_exact(s: &mut TcpStream, buf: &mut [u8]) -> Result<(), String> {
    let mut got = 0;
    while got < buf.len() {
        match s.read(&mut buf[got..]) {
            Ok(0) => return Err("相手が切断しました".into()),
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// つなぐ
// ---------------------------------------------------------------------------

/// つなげなかったわけ
#[derive(Debug, Clone, PartialEq)]
pub enum ConnectError {
    /// 相手が受け付けていない（ポートが閉じている）
    Refused(String),
    /// 返事が無い・ほかの失敗（ファイアウォールで止められていることが多い）
    NoAnswer(String),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectError::Refused(m) | ConnectError::NoAnswer(m) => f.write_str(m),
        }
    }
}

/// host:port につなぐ。inbox を渡さなければ、そのつながりだけの列を作る（`conn.inbox()` で取れる）
pub fn connect(host: &str, port: u16, timeout: Duration, inbox: Option<&Inbox>) -> Result<Conn, ConnectError> {
    let ib = inbox.cloned().unwrap_or_default();
    let to = timeout.max(Duration::from_millis(10));
    let what = format!("{host}:{port}");
    let addrs = (host, port).to_socket_addrs().map_err(|e| ConnectError::NoAnswer(format!("{what}: {e}")))?;
    let mut last: Option<std::io::Error> = None;
    let mut stream = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, to) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last = Some(e),
        }
    }
    let stream = match stream {
        Some(s) => s,
        None => {
            let e = last.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "アドレスが見つかりません"));
            let msg = format!("{what}: {e}");
            return Err(if e.kind() == std::io::ErrorKind::ConnectionRefused { ConnectError::Refused(msg) } else { ConnectError::NoAnswer(msg) });
        }
    };
    let c = Conn::wrap(stream, what, ib);
    c.start();
    Ok(c)
}

// ---------------------------------------------------------------------------
// 受け付け
// ---------------------------------------------------------------------------

/// ホスト：つながりを受け付ける。新しいつながりは inbox に (conn, `NetEvent::Open(ip)`) で入る。
/// 落とす（drop）か `close()` で受け付けをやめる（受け付けたつながりはそのまま）
pub struct Listener {
    alive: Arc<AtomicBool>,
    port: u16,
}

impl Listener {
    /// port で受け付ける（0 なら空いているポート。`port()` で分かる）
    pub fn new(port: u16, inbox: &Inbox) -> Result<Listener, String> {
        let e = |e: std::io::Error, what: &str| format!("{what}: {e}");
        let sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).map_err(|x| e(x, "受け付け"))?;
        #[cfg(not(windows))]
        let _ = sock.set_reuse_address(true);
        let addr: SocketAddr = ([0, 0, 0, 0], port).into();
        sock.bind(&addr.into()).map_err(|x| e(x, &format!("ポート {port}")))?;
        sock.listen(8).map_err(|x| e(x, "受け付け"))?;
        let l: TcpListener = sock.into();
        let port = l.local_addr().map(|a| a.port()).unwrap_or(port);
        l.set_nonblocking(true).map_err(|x| e(x, "受け付け"))?;
        let alive = Arc::new(AtomicBool::new(true));
        let a2 = alive.clone();
        let ib = inbox.clone();
        std::thread::Builder::new()
            .name("net-accept".into())
            .spawn(move || {
                while a2.load(Ordering::SeqCst) {
                    match l.accept() {
                        Ok((s, addr)) => {
                            let _ = s.set_nonblocking(false);
                            let c = Conn::wrap(s, format!("{}:{}", addr.ip(), addr.port()), ib.clone());
                            // 受信は「つながった」の後から（先に届いた挨拶を取りこぼさないように）
                            ib.push(c.clone(), NetEvent::Open(addr.ip().to_string()));
                            c.start();
                        }
                        Err(x) if x.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(30)),
                        Err(_) => std::thread::sleep(Duration::from_millis(100)),
                    }
                }
            })
            .map_err(|x| e(x, "受け付けのスレッド"))?;
        Ok(Listener { alive, port })
    }

    /// 受け付けているポート
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    pub fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.close();
    }
}
