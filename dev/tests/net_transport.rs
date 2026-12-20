//! LAN の通信（運ぶところ）のテスト（前は dev/tests/test_net.py の test_messages_encode・test_oversized_message_is_refused、
//! 合言葉の確かめ）。同じ PC の中でつないで確かめる。

use std::io::Write;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use alpedia::net::{self, auth, Conn, ConnectError, Inbox, Listener, Msg, NetEvent};
use serde_json::json;

const WAIT: Duration = Duration::from_secs(5);

/// 次のメッセージ（Open・Closed は飛ばす）
fn next_msg(ib: &Inbox) -> (Conn, Msg) {
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if let Some((c, NetEvent::Msg(m))) = ib.get(Some(Duration::from_millis(100))) {
            return (c, m);
        }
    }
    panic!("メッセージが届きません");
}

/// ホストとつないで、ホスト側の Conn も返す
fn pair() -> (Listener, Inbox, Conn, Conn) {
    let hib = Inbox::new();
    let lis = Listener::new(0, &hib).expect("受け付け");
    let c = net::connect("127.0.0.1", lis.port(), WAIT, None).expect("つなぐ");
    let (hc, ev) = hib.get(Some(WAIT)).expect("つながりが来ない");
    assert!(matches!(ev, NetEvent::Open(ref ip) if ip == "127.0.0.1"), "{ev:?}");
    (lis, hib, hc, c)
}

#[test]
fn messages_encode() {
    let mut m = Msg::new(json!({"c": [1, "あ", null], "d": {"x": 1.5}}));
    let a: Vec<f32> = (0..6).map(|x| x as f32).collect();
    let b: Vec<u8> = b"xyz".repeat(1000);
    m.set_f32s("a", &a).set_bytes("b", b.clone()).set_f64s("e", &[1.0, -2.5, 1e300]);
    let data = net::encode(&m).unwrap();
    let ln = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
    assert_eq!(ln, data.len() - 4);
    assert_eq!(data[4] & 1, 1, "大きいものは縮める");
    let out = net::decode(data[4], &data[5..]).unwrap();
    assert_eq!(out, m);
    assert_eq!(out.f32s_of("a").unwrap(), a);
    assert_eq!(out.bytes_of("b").unwrap(), &b[..]);
    assert_eq!(out.f64s_of("e").unwrap(), vec![1.0, -2.5, 1e300]);
    assert_eq!(out.get("c").unwrap(), &json!([1, "あ", null]));
    // 種類の違う目印は読まない
    assert!(out.bytes_of("a").is_none());
    // 小さいものは縮めない
    let s = net::encode(Msg::typed("ping").set("n", 1)).unwrap();
    assert_eq!(s[4], 0);
    assert_eq!(net::decode(0, &s[5..]).unwrap().t(), "ping");
}

#[test]
fn broken_messages_are_errors() {
    assert!(net::decode(0, b"").is_err());
    assert!(net::decode(0, &[1, 0, 0, 0, 0, 0, 0, 0]).is_err());
    assert!(net::decode(1, b"not zlib").is_err());
    let good = net::encode(&Msg::new(json!({"t": "x"}))).unwrap();
    let body = &good[5..];
    assert!(net::decode(0, &body[..body.len() - 1]).is_err(), "途中で切れた");
    let mut extra = body.to_vec();
    extra.push(0);
    assert!(net::decode(0, &extra).is_err(), "後ろに余計なもの");
    // 生のデータの大きさが嘘
    let mut lie = Vec::new();
    lie.extend_from_slice(&2u32.to_le_bytes());
    lie.extend_from_slice(&1u32.to_le_bytes());
    lie.extend_from_slice(&1000u32.to_le_bytes());
    lie.extend_from_slice(b"{}");
    assert!(net::decode(0, &lie).is_err());
}

#[test]
fn compression_bomb_is_refused() {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    // 展開すると大きすぎる物は、展開しきる前に断る
    let mut z = ZlibEncoder::new(Vec::new(), Compression::new(9));
    let chunk = vec![0u8; 1 << 20];
    for _ in 0..600 {
        z.write_all(&chunk).unwrap();
    }
    let bomb = z.finish().unwrap();
    let e = net::decode(1, &bomb).unwrap_err();
    assert!(e.contains("大きすぎる"), "{e}");
}

#[test]
fn too_big_to_send_closes_conn() {
    let (_lis, _hib, _hc, c) = pair();
    let mut m = Msg::typed("big");
    m.set_bytes("data", vec![0u8; net::MAX_FRAME]);
    assert!(net::encode(&m).is_err());
    let e = c.send(&m).unwrap_err();
    assert!(e.contains("大きすぎる"), "{e}");
    assert!(!c.alive());
    assert!(c.error().unwrap().contains("送れないメッセージ"));
    assert!(c.send(&Msg::typed("x")).is_ok(), "閉じた後は何もしない");
}

#[test]
fn loopback_round_trip() {
    let (_lis, hib, hc, c) = pair();
    let mut m = Msg::typed("hello");
    m.set("name", "bob").set("proto", net::PROTO);
    c.send(&m).unwrap();
    let (from, got) = next_msg(&hib);
    assert_eq!(from, hc);
    assert_eq!(got, m);
    // ホストから返す（大きなファイル）
    let file: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let mut r = Msg::typed("file");
    r.set("mod", "example_mod").set("rel", "mod.json").set_bytes("data", file.clone());
    hc.send(&r).unwrap();
    let (from, got) = next_msg(&c.inbox());
    assert_eq!(from, c);
    assert_eq!(got.bytes_of("data").unwrap(), &file[..]);
    // 順番どおり届く
    for i in 0..200 {
        c.send_val(json!({"t": "n", "i": i})).unwrap();
    }
    for i in 0..200 {
        let (_, g) = next_msg(&hib);
        assert_eq!(g.get("i").unwrap(), &json!(i));
    }
    let end = Instant::now() + WAIT;
    while c.pending() > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(c.pending(), 0);
    assert!(c.sent_bytes() > 0 && hc.recv_bytes() > 0);
    // 参加者が閉じると、ホストに Closed が届く（閉じた側には届かない）
    c.close(Some("さようなら".into()));
    assert!(!c.alive());
    assert_eq!(c.error().as_deref(), Some("さようなら"));
    let end = Instant::now() + WAIT;
    let mut closed = false;
    while Instant::now() < end && !closed {
        if let Some((from, NetEvent::Closed(_))) = hib.get(Some(Duration::from_millis(100))) {
            assert_eq!(from, hc);
            closed = true;
        }
    }
    assert!(closed, "ホストに切れたことが届かない");
    assert!(!hc.alive());
}

#[test]
fn shared_inbox_for_many_conns() {
    let hib = Inbox::new();
    let lis = Listener::new(0, &hib).unwrap();
    let cib = Inbox::new();
    let a = net::connect("127.0.0.1", lis.port(), WAIT, Some(&cib)).unwrap();
    let b = net::connect("localhost", lis.port(), WAIT, Some(&cib)).unwrap();
    assert_ne!(a, b);
    let mut host_conns = Vec::new();
    let end = Instant::now() + WAIT;
    while host_conns.len() < 2 && Instant::now() < end {
        if let Some((c, NetEvent::Open(_))) = hib.get(Some(Duration::from_millis(100))) {
            host_conns.push(c);
        }
    }
    assert_eq!(host_conns.len(), 2);
    for (k, hc) in host_conns.iter().enumerate() {
        hc.send_val(json!({"t": "welcome", "k": k})).unwrap();
    }
    let mut seen = std::collections::HashSet::new();
    for _ in 0..2 {
        let (c, m) = next_msg(&cib);
        assert!(c == a || c == b);
        seen.insert(c);
        assert_eq!(m.t(), "welcome");
    }
    assert_eq!(seen.len(), 2);
}

#[test]
fn lying_length_cuts_only_that_conn() {
    let hib = Inbox::new();
    let lis = Listener::new(0, &hib).unwrap();
    // 嘘の長さ（4 GB 近く）のメッセージ：そのつながりだけ切れる
    let mut s = TcpStream::connect(("127.0.0.1", lis.port())).unwrap();
    let mut head = 0xFFFF_FFF0u32.to_le_bytes().to_vec();
    head.push(0);
    s.write_all(&head).unwrap();
    let end = Instant::now() + WAIT;
    let mut why = None;
    while Instant::now() < end && why.is_none() {
        if let Some((_, NetEvent::Closed(w))) = hib.get(Some(Duration::from_millis(100))) {
            why = Some(w);
        }
    }
    let why = why.expect("切れない").unwrap_or_default();
    assert!(why.contains("大きすぎる"), "{why}");
    // ほかの人はふつうにつなげる
    let c = net::connect("127.0.0.1", lis.port(), WAIT, None).unwrap();
    c.send(&Msg::typed("hello")).unwrap();
    assert_eq!(next_msg(&hib).1.t(), "hello");
}

#[test]
fn refused_when_nobody_listens() {
    // ポートを取っておくが受け付けない（ほかのテストに同じポートを取られないように、閉じずに持っておく）
    let sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
    let addr: std::net::SocketAddr = ([127, 0, 0, 1], 0).into();
    sock.bind(&addr.into()).unwrap();
    let port = sock.local_addr().unwrap().as_socket().unwrap().port();
    match net::connect("127.0.0.1", port, Duration::from_secs(2), None) {
        Err(ConnectError::Refused(m)) | Err(ConnectError::NoAnswer(m)) => assert!(m.contains(&port.to_string())),
        Ok(_) => panic!("つながってしまった"),
    }
    drop(sock);
}

#[test]
fn discovery_on_loopback() {
    // ふだんのポートと重ならないポートで（知らせは 127.0.0.1 にも送られる）
    let port = 47697;
    let br = net::Browser::new(port);
    assert!(br.alive(), "{:?}", br.error());
    let ann = net::Announcer::new(json!({"world": "テスト", "host": "player1", "port": 45555, "players": 1, "locked": false}), port).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    let mut found = Vec::new();
    while Instant::now() < end {
        found = br.worlds(3.5).into_iter().filter(|w| w.port == 45555).collect();
        if !found.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(found.len(), 1, "知らせが届かない");
    let w = &found[0];
    assert_eq!(w.info["world"], json!("テスト"));
    assert_eq!(w.info["magic"], json!(net::MAGIC));
    assert_eq!(w.info["proto"], json!(net::PROTO));
    // 中身を変えると次の知らせから変わる
    ann.set_info(json!({"world": "テスト", "port": 45555, "players": 2}));
    let end = Instant::now() + Duration::from_secs(5);
    let mut players = 0;
    while Instant::now() < end && players != 2 {
        players = br.worlds(3.5).iter().find(|w| w.port == 45555).map(|w| w.info["players"].as_i64().unwrap_or(0)).unwrap_or(0);
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(players, 2);
    drop(ann);
    // 古い知らせは並べない
    assert!(br.worlds(0.0).is_empty());
}

#[test]
fn local_addresses_not_empty() {
    let a = net::local_addresses();
    assert!(!a.is_empty());
    for ip in a {
        assert!(ip.parse::<std::net::IpAddr>().is_ok(), "{ip}");
    }
}

#[test]
fn hashes_match_known_values() {
    assert_eq!(auth::hex(&auth::sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(auth::hex(&auth::sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    assert_eq!(auth::hex(&auth::sha256(long)), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    // 少しずつ入れても同じ
    let data: Vec<u8> = (0..10_000u32).map(|i| (i % 253) as u8).collect();
    let mut h = auth::Sha256::new();
    for c in data.chunks(37) {
        h.update(c);
    }
    assert_eq!(h.finish(), auth::sha256(&data));
    assert_eq!(auth::sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(auth::sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(auth::sha1_hex(long), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    assert_eq!(auth::sha1_hex(&vec![b'a'; 1_000_000]), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
    // RFC 4231 の例
    assert_eq!(
        auth::hex(&auth::hmac_sha256(&[0x0b; 20], b"Hi There")),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    assert_eq!(
        auth::hex(&auth::hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    assert_eq!(
        auth::hex(&auth::hmac_sha256(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First")),
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
    );
}

#[test]
fn sha1_of_file() {
    let dir = std::env::temp_dir().join(format!("alpedia_net_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.txt");
    std::fs::write(&f, b"abc").unwrap();
    assert_eq!(net::sha1_file(&f).unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert!(net::sha1_file(&dir.join("無い.txt")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn password_challenge() {
    // 問いは毎回ちがう 32 文字の16進
    let n1 = auth::new_nonce();
    let n2 = auth::new_nonce();
    assert_eq!(n1.len(), 32);
    assert!(n1.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(n1, n2);
    let mac = auth::auth_mac("あいことば", &n1);
    assert_eq!(mac, auth::hex(&auth::hmac_sha256("あいことば".as_bytes(), n1.as_bytes())));
    assert!(auth::auth_check("あいことば", &n1, &mac));
    assert!(!auth::auth_check("ちがう", &n1, &mac), "合言葉が違う");
    assert!(!auth::auth_check("あいことば", &n2, &mac), "前の問いの答えは使えない");
    assert!(!auth::auth_check("あいことば", &n1, ""));
    // つないで問いと答えをやり取りする
    let (_lis, hib, hc, c) = pair();
    c.send(Msg::typed("hello").set("name", "bob")).unwrap();
    assert_eq!(next_msg(&hib).1.t(), "hello");
    let nonce = auth::new_nonce();
    hc.send(Msg::typed("challenge").set("nonce", nonce.as_str())).unwrap();
    let (_, ch) = next_msg(&c.inbox());
    assert_eq!(ch.t(), "challenge");
    let got_nonce = ch.get("nonce").and_then(|v| v.as_str()).unwrap().to_string();
    c.send(Msg::typed("auth").set("mac", auth::auth_mac("あいことば", &got_nonce))).unwrap();
    let (_, a) = next_msg(&hib);
    let answer = a.get("mac").and_then(|v| v.as_str()).unwrap();
    assert!(auth::auth_check("あいことば", &nonce, answer));
    assert!(!answer.contains("あいことば"), "合言葉そのものは流さない");
}
