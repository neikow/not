//! Compacting the log, by the server and by `not-server compact` in a process beside it. Each
//! [`AppState`] opened on the same file stands in for a process: they share nothing else.

use std::path::PathBuf;

use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use not_core::{INBOX, Store, SyncClient};
use not_server::{AppState, PairOutcome};
use rusqlite::{Connection, params};
use tower::ServiceExt;

fn day() -> not_core::date::Date {
    not_core::date::Date::parse("2026-11-16").unwrap()
}

/// Pairs a device with a code, and returns its token.
fn pair(state: &AppState, name: &str) -> String {
    let code = state.create_pairing_code().unwrap().code;
    match state.pair_throttled(&code, name, 0).unwrap() {
        PairOutcome::Paired(paired) => paired.token,
        _ => panic!("{name} didn't pair"),
    }
}

/// A server on disk, listening, with its files removed when dropped.
struct Server {
    dir: PathBuf,
    state: AppState,
    base: String,
    /// The token its web page is opened with.
    browser: String,
}

impl Server {
    async fn start(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("not-compact-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState::open(dir.join("not.db")).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = not_server::router(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let browser = pair(&state, "Browser");
        Self {
            dir,
            state,
            base,
            browser,
        }
    }

    fn db(&self) -> PathBuf {
        self.dir.join("not.db")
    }

    /// The log as a `not-server` command opens it.
    fn command(&self) -> AppState {
        AppState::open_for_command(self.db(), None).unwrap()
    }

    fn client(&self, name: &str) -> SyncClient {
        SyncClient::new(&self.base, &pair(&self.state, name))
    }

    /// The Inbox on the web, which catches the replica up.
    async fn web_inbox(&self) -> String {
        let request = Request::get("/l/inbox")
            .header(header::COOKIE, format!("not_session={}", self.browser))
            .body(Body::empty())
            .unwrap();
        let response = not_server::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
    }

    async fn web_add(&self, title: &str) {
        let request = Request::post("/l/inbox/add")
            .header(header::COOKIE, format!("not_session={}", self.browser))
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("text={title}")))
            .unwrap();
        let response = not_server::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        assert!(response.status().as_u16() < 400, "{}", response.status());
    }

    /// What a device that pairs now gets.
    async fn new_device(&self) -> Vec<String> {
        let store = Store::open_in_memory().unwrap();
        self.client("New").sync(&store).await.unwrap();
        titles(&store)
    }

    fn rows(&self) -> i64 {
        Connection::open(self.db())
            .unwrap()
            .query_row("SELECT count(*) FROM update_log", [], |r| r.get(0))
            .unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn titles(store: &Store) -> Vec<String> {
    let mut titles: Vec<_> = store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
    titles.sort();
    titles
}

/// A phone that syncs "first", which the web page then shows, and "second", which it doesn't yet.
async fn server_one_behind(name: &str) -> (Server, Store, SyncClient) {
    let server = Server::start(name).await;
    let phone = Store::open_in_memory().unwrap();
    let client = server.client("Phone");
    phone.add_task(INBOX, "first", day()).unwrap();
    client.sync(&phone).await.unwrap();
    assert!(server.web_inbox().await.contains("first"));
    phone.add_task(INBOX, "second", day()).unwrap();
    client.sync(&phone).await.unwrap();
    (server, phone, client)
}

#[tokio::test]
async fn the_command_beside_a_running_server_loses_nothing() {
    let (server, phone, client) = server_one_behind("command").await;
    let done = server.command().compact().unwrap().expect("two rows to fold");
    assert_eq!((done.rows, done.seq), (2, 2));
    assert!(server.command().compact().unwrap().is_none(), "already one row");

    assert!(server.web_inbox().await.contains("second"));
    server.web_add("third").await;
    // The server compacts by itself later.
    assert_eq!(server.state.compact().unwrap().map(|c| c.rows), Some(2));
    assert_eq!(server.new_device().await, ["first", "second", "third"]);
    client.sync(&phone).await.unwrap();
    assert_eq!(titles(&phone), ["first", "second", "third"]);
}

/// As `not-server compact` did up to 0.6.1: a whole second server, replica included.
#[tokio::test]
async fn a_replica_moved_on_by_another_process_loses_nothing() {
    let (server, _phone, _client) = server_one_behind("replica").await;
    AppState::open(server.db()).unwrap().compact().unwrap().unwrap();

    assert!(server.web_inbox().await.contains("second"));
    server.web_add("third").await;
    server.state.compact().unwrap().unwrap();
    assert_eq!(server.new_device().await, ["first", "second", "third"]);
}

#[tokio::test]
async fn commands_leave_the_replica_alone() {
    let (server, _phone, _client) = server_one_behind("alone").await;
    let files = || {
        ["", "-wal"].map(|suffix| std::fs::read(server.dir.join(format!("not.db-replica{suffix}"))).unwrap())
    };
    let before = files();
    let command = server.command();
    command.create_pairing_code().unwrap();
    let agent = command.add_agent("Agent").unwrap();
    assert_eq!(command.devices().unwrap().len(), 3);
    assert!(command.revoke(agent.device.id).unwrap());
    command.compact().unwrap().unwrap();
    drop(command);
    assert!(before == files(), "no command wrote to the replica");
}

#[tokio::test]
async fn a_row_that_cant_be_applied_stops_the_compaction() {
    let (server, phone, client) = server_one_behind("refuse").await;
    phone.add_task(INBOX, "third", day()).unwrap();
    client.sync(&phone).await.unwrap();
    let db = Connection::open(server.db()).unwrap();

    // The second row gone: the third depends on it, so Loro holds it back as pending.
    let second: Vec<u8> = db
        .query_row("SELECT data FROM update_log WHERE seq = 2", [], |r| r.get(0))
        .unwrap();
    db.execute("DELETE FROM update_log WHERE seq = 2", []).unwrap();
    let error = server.command().compact().unwrap_err().to_string();
    assert!(error.contains("update 3"), "{error}");
    assert_eq!(server.rows(), 2, "left as it was");
    assert!(
        server.state.compact().unwrap().is_none(),
        "the server keeps the row too"
    );
    assert_eq!(server.rows(), 2);

    // A row that isn't a Loro update at all.
    let restore =
        "INSERT INTO update_log (seq, doc, device, data, created_at) VALUES (2, 'workspace', '1', ?1, 0)";
    db.execute(restore, params![b"garbage"]).unwrap();
    assert!(server.command().compact().is_err());
    assert_eq!(server.rows(), 3);

    db.execute("DELETE FROM update_log WHERE seq = 2", []).unwrap();
    db.execute(restore, params![second]).unwrap();
    assert!(server.command().compact().unwrap().is_some());
    assert_eq!(server.new_device().await, ["first", "second", "third"]);
}

/// Phone, web page, the server's own compaction and the command, all at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn compacting_from_two_processes_while_devices_push() {
    const EACH: usize = 40;
    let server = Server::start("race").await;
    let done = std::sync::atomic::AtomicBool::new(false);
    let running = || !done.load(std::sync::atomic::Ordering::Relaxed);
    let mut compacted = (0, 0);
    std::thread::scope(|scope| {
        let command = scope.spawn(|| {
            let mut n = 0;
            while running() {
                n += usize::from(server.command().compact().unwrap().is_some());
            }
            n
        });
        let own = scope.spawn(|| {
            let mut n = 0;
            while running() {
                n += usize::from(server.state.compact().unwrap().is_some());
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            n
        });
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                let phone = Store::open_in_memory().unwrap();
                let client = server.client("Phone");
                for i in 0..EACH {
                    phone.add_task(INBOX, &format!("phone {i}"), day()).unwrap();
                    client.sync(&phone).await.unwrap();
                    server.web_add(&format!("web{i}")).await;
                }
            })
        });
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        compacted = (command.join().unwrap(), own.join().unwrap());
    });
    assert!(
        compacted.0 > 0 && compacted.1 > 0,
        "both compacted: {compacted:?}"
    );
    assert_eq!(server.new_device().await.len(), 2 * EACH);
}
