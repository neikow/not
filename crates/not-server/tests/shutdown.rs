//! Stopping the real binary the way `docker stop` does, with devices still connected.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use not_core::{INBOX, Store, SyncClient};
use not_server::{AppState, PairOutcome};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// Pairs a device with a code, and returns its token.
fn pair(state: &AppState, name: &str) -> String {
    let code = state.create_pairing_code().unwrap().code;
    match state.pair_throttled(&code, name, 0).unwrap() {
        PairOutcome::Paired(paired) => paired.token,
        _ => panic!("{name} didn't pair"),
    }
}

/// A running `not-server` on its own database, killed and cleaned up when dropped.
struct Server {
    child: Child,
    dir: std::path::PathBuf,
    addr: String,
    token: String,
}

impl Server {
    async fn start(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("not-shutdown-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("not.db");
        let token = pair(&AppState::open(&db).unwrap(), "Mac");
        // A port that was free a moment ago.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = free.local_addr().unwrap().to_string();
        drop(free);
        let child = spawn(&db, &addr);
        let server = Self {
            child,
            dir,
            addr,
            token,
        };
        for _ in 0..200 {
            if tokio::net::TcpStream::connect(&server.addr).await.is_ok() {
                return server;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the server didn't start");
    }

    fn signal(&self, signal: &str) {
        let sent = Command::new("kill")
            .args([signal, &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
    }

    /// The exit status, and how long it took to come.
    async fn exit(&mut self) -> (ExitStatus, Duration) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            if let Some(status) = self.child.try_wait().unwrap() {
                return (status, start.elapsed());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("still running after 15 seconds");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn spawn(db: &Path, addr: &str) -> Child {
    Command::new(env!("CARGO_BIN_EXE_not-server"))
        .arg("serve")
        .env("NOT_DB", db)
        .env("NOT_ADDR", addr)
        .env_remove("NOT_DB_KEY")
        .env_remove("NOT_DB_KEY_FILE")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Opens a WebSocket, checks that it's live, sends `signal`, and expects a proper goodbye and a
/// quick, successful exit.
async fn stops_cleanly(name: &str, signal: &str) {
    let mut server = Server::start(name).await;
    // A shared list's page keeps its own kind of socket open.
    let client = SyncClient::new(&format!("http://{}", server.addr), &server.token);
    let mac = Store::open_in_memory().unwrap();
    let day = not_core::date::Date::parse("2026-11-16").unwrap();
    mac.add_task(INBOX, "milk", day).unwrap();
    client.sync(&mac).await.unwrap();
    let share = client.create_share(INBOX, false).await.unwrap();

    let mut request = format!("ws://{}/v1/ws", server.addr)
        .into_client_request()
        .unwrap();
    let bearer = format!("Bearer {}", server.token);
    request
        .headers_mut()
        .insert("authorization", bearer.parse().unwrap());
    let (mut device, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let live = format!("ws://{}/s/{}/live", server.addr, share.token);
    let (mut page, _) = tokio_tungstenite::connect_async(live).await.unwrap();
    for socket in [&mut device, &mut page] {
        assert!(matches!(socket.next().await, Some(Ok(Message::Text(_)))));
    }

    server.signal(signal);
    for socket in [&mut device, &mut page] {
        match tokio::time::timeout(Duration::from_secs(3), socket.next()).await {
            Ok(Some(Ok(Message::Close(Some(frame))))) => assert_eq!(u16::from(frame.code), 1001),
            other => panic!("expected a close message, got {other:?}"),
        }
    }
    let (status, took) = server.exit().await;
    assert_eq!(status.code(), Some(0), "{status}");
    assert!(took < Duration::from_secs(3), "took {took:?}");
}

#[tokio::test]
async fn sigterm_closes_the_sockets_and_exits() {
    stops_cleanly("term", "-TERM").await;
}

#[tokio::test]
async fn ctrl_c_closes_the_sockets_and_exits() {
    stops_cleanly("int", "-INT").await;
}

#[tokio::test]
async fn a_request_that_never_ends_is_cut_off_before_dockers_timeout() {
    let mut server = Server::start("stuck").await;
    let mut stuck = std::net::TcpStream::connect(&server.addr).unwrap();
    let head = format!(
        "POST /v1/push HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {}\r\n\
         content-type: application/json\r\nexpect: 100-continue\r\ncontent-length: 1000\r\n\r\n",
        server.token
    );
    stuck.write_all(head.as_bytes()).unwrap();
    // "100 Continue": the server is now waiting for a body that never comes.
    let mut answer = [0; 12];
    stuck.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"HTTP/1.1 100");

    server.signal("-TERM");
    let (status, took) = server.exit().await;
    assert_eq!(status.code(), Some(0), "{status}");
    assert!(took < Duration::from_secs(9), "took {took:?}");
}
