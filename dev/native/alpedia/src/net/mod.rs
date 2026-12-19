//! LAN マルチプレイの通信（運ぶところだけ。ゲームの中身の同期はこの上に作る）。
//!
//! - 1つのメッセージ = `Msg`：JSON の形の値（`Val`。ふつうは `{"t": "種類", ...}`）＋ 生のデータ（MOD のファイル・数の並び）。
//!   TCP で `[長さ][フラグ][本体]` の形で送る（大きいものは zlib で縮める）。形は `msg.rs` の頭に書いてある。
//! - 送る・受けるはつながりごとのスレッドで行い、ゲーム側（メインスレッド）は毎フレーム `Inbox` から取り出すだけ。
//! - LAN の中のワールドは UDP のブロードキャストで知らせる（ホストが1秒ごと。`Announcer`・`Browser`）。
//! - 合言葉は問いと答え（HMAC-SHA256）で確かめる。合言葉そのものは流さない（`auth`）。
//!
//! 悪意のある相手を深くは想定しない（LAN の中の知り合いどうしで遊ぶ前提）が、嘘の長さ・圧縮爆弾・
//! 形のおかしいメッセージでは落ちない（そのつながりだけ切る）。
//!
//! ## ゲームの同期（ホスト・参加者）から使う形
//!
//! ```ignore
//! use alpedia::net::{self, Msg, NetEvent, Inbox, Listener, Announcer, Browser};
//! // ホスト
//! let inbox = Inbox::new();
//! let lis = Listener::new(net::PORT, &inbox)?;                 // 0 なら空いているポート（lis.port()）
//! let ann = Announcer::new(json!({"world": "w", "host": "player1", "port": lis.port(),
//!                                 "players": 1, "locked": false, "mods": []}), net::DISCOVERY_PORT)?;
//! // 毎フレーム
//! while let Some((conn, ev)) = inbox.try_get() {
//!     match ev {
//!         NetEvent::Open(ip) => { /* 新しい参加者。conn を覚える */ }
//!         NetEvent::Msg(m) => match m.t() {
//!             "hello" => {
//!                 let nonce = net::auth::new_nonce();
//!                 conn.send(Msg::typed("challenge").set("nonce", nonce.as_str()))?;
//!             }
//!             "auth" => { let ok = net::auth::auth_check(&pw, &nonce, m.get("mac")...); }
//!             _ => {}
//!         },
//!         NetEvent::Closed(why) => { /* conn の人がいなくなった */ }
//!     }
//! }
//! // ファイルを送る
//! let mut m = Msg::typed("file");
//! m.set("mod", "example_mod").set("rel", "mod.json").set_bytes("data", bytes);
//! conn.send(&m)?;
//! // 参加者
//! let conn = net::connect("192.168.0.5", net::PORT, Duration::from_secs(5), None)?;  // ConnectError::Refused / NoAnswer
//! conn.send(Msg::typed("hello").set("name", "bob").set("proto", net::PROTO))?;
//! let (_, ev) = conn.inbox().get(Some(Duration::from_secs(60))).ok_or("返事がありません")?;
//! // LAN のワールドの一覧
//! let br = Browser::new(net::DISCOVERY_PORT);
//! for w in br.worlds(3.5) { /* w.ip, w.port, w.info */ }
//! ```
//! `Conn` は複製しても同じつながりで、`HashMap` のキーにできる（つながりの番号で比べる）。
//!
//! ゲームの同期は `game`（ホスト：`HostSession`）・`client`（参加者：`Joiner`・`ClientSession`）・`sync`（状態の送り方）・
//! `menuhost`（メニューの口）。

pub mod auth;
pub mod client;
pub mod discovery;
pub mod game;
pub mod menuhost;
pub mod sync;
pub mod msg;
pub mod transport;

pub use auth::{auth_check, auth_mac, new_nonce, sha1_file, sha1_hex};
pub use discovery::{local_addresses, Announcer, Browser, FoundWorld};
pub use msg::{decode, encode, Msg, MAX_BLOBS, MAX_FRAME, MAX_INFLATE};
pub use transport::{connect, Conn, ConnectError, Inbox, Listener, NetEvent};

/// 通信の版（ホストと参加者で違えば参加できない）。Rust 化で形を変えたので 3
pub const PROTO: i64 = 3;
/// TCP（ゲーム）のポート
pub const PORT: u16 = 47620;
/// UDP（LAN のワールドの知らせ）のポート
pub const DISCOVERY_PORT: u16 = 47621;
/// LAN の知らせの目印
pub const MAGIC: &str = "alpedia-lan";
