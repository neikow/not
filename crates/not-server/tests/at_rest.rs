//! The server's databases encrypted at rest (SQLCipher), and moving a plain one over.

use not_core::{INBOX, Store, SyncClient};
use not_server::{AppState, PairOutcome};
use rusqlite::Connection;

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

/// A fresh directory with the server database path in it, removed when dropped.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("not-at-rest-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn db(&self) -> std::path::PathBuf {
        self.0.join("not.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A phone pushes a task titled `secret` through a server opened from `state`.
async fn push_secret(state: AppState) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = not_server::router(state.clone());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async { drop(stopped.await) })
            .await
            .unwrap()
    });
    let code = state.create_pairing_code().unwrap();
    let client = SyncClient::from_credentials(&SyncClient::pair(&base, &code.code, "Phone").await.unwrap());
    let phone = Store::open_in_memory().unwrap();
    phone.add_task(INBOX, "the-secret-title", day()).unwrap();
    client.sync(&phone).await.unwrap();
    phone.add_task(INBOX, "another", day()).unwrap();
    client.sync(&phone).await.unwrap();
    // Until its last connection closed: the database can't be encrypted while a server has it open.
    drop(client);
    stop.send(()).unwrap();
    server.await.unwrap();
}

fn file_contains(path: &std::path::Path, needle: &str) -> bool {
    let bytes = std::fs::read(path).unwrap_or_default();
    bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[tokio::test]
async fn with_a_key_nothing_readable_reaches_the_disk() {
    let dir = Dir::new("key");
    let state = AppState::open_with_key(dir.db(), Some("correct horse")).unwrap();
    push_secret(state.clone()).await;
    state.compact().unwrap();
    drop(state);

    let replica = dir.0.join("not.db-replica");
    for path in [dir.db(), replica.clone()] {
        assert!(
            !file_contains(&path, "SQLite format 3"),
            "{} is encrypted",
            path.display()
        );
    }
    // Compressed Loro data wouldn't show the title anyway; the device name sits in plain columns.
    assert!(!file_contains(&dir.db(), "Phone"));

    // Same key: everything's there. No key or another key: refused.
    let again = AppState::open_with_key(dir.db(), Some("correct horse")).unwrap();
    assert_eq!(again.devices().unwrap().len(), 1);
    drop(again);
    assert!(AppState::open_with_key(dir.db(), Some("wrong")).is_err());
    let plain = AppState::open(dir.db());
    assert!(
        plain.is_err() || plain.unwrap().devices().is_err(),
        "unreadable without the key"
    );
}

#[tokio::test]
async fn a_plain_database_is_encrypted_when_a_key_is_first_given() {
    let dir = Dir::new("migrate");
    let state = AppState::open(dir.db()).unwrap();
    push_secret(state.clone()).await;
    drop(state);
    assert!(file_contains(&dir.db(), "SQLite format 3"), "plain to begin with");

    let state = AppState::open_with_key(dir.db(), Some("k3y")).unwrap();
    assert_eq!(state.devices().unwrap().len(), 1, "the paired phone survived");
    // The replica was rebuilt from the log, encrypted: compacting needs it caught up with both pushes.
    assert_eq!(state.compact().unwrap().map(|c| c.rows), Some(2));
    drop(state);
    assert!(!file_contains(&dir.db(), "SQLite format 3"));
    assert!(!file_contains(&dir.0.join("not.db-replica"), "SQLite format 3"));
    assert!(!dir.0.join("not.encrypting").exists(), "no leftovers");
    assert!(AppState::open_with_key(dir.db(), Some("k3y")).is_ok());
}

// ---- encrypting cut short: each test starts from the files as a crash would leave them ----

const KEY: &str = "k3y";

impl Dir {
    fn file(&self, name: &str) -> std::path::PathBuf {
        self.0.join(name)
    }

    /// The database encrypted in full as `not.encrypting`, which is what a crash just before the
    /// rename leaves. With `rows_only`, cut short where 0.6.1 could be: before the last step.
    fn export(&self, rows_only: bool) {
        let db = Connection::open(self.db()).unwrap();
        let encrypting = self.file("not.encrypting");
        db.execute(
            "ATTACH DATABASE ?1 AS encrypted KEY ?2",
            [encrypting.to_str().unwrap(), KEY],
        )
        .unwrap();
        db.query_row("SELECT sqlcipher_export('encrypted')", [], |_| Ok(()))
            .unwrap();
        if rows_only {
            db.execute("DELETE FROM encrypted.sqlite_sequence", []).unwrap();
        }
    }

    fn remove(&self, names: &[&str]) {
        for name in names {
            let _ = std::fs::remove_file(self.file(name));
        }
    }

    fn start(&self) -> rusqlite::Result<AppState> {
        AppState::open_with_key(self.db(), Some(KEY))
    }
}

/// A plain database in `dir` with these devices: the first one in the file and the rest still in the
/// WAL, or an only one there too.
fn plain_with_wal(dir: &Dir, devices: &[&str]) {
    let live = Dir::new(&format!("{}-live", dir.0.file_name().unwrap().to_str().unwrap()));
    let state = AppState::open(live.db()).unwrap();
    for (i, device) in devices.iter().enumerate() {
        pair(&state, device);
        if i == 0 && devices.len() > 1 {
            let db = Connection::open(live.db()).unwrap();
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
        }
    }
    // Copied while open, as a power cut would leave it: closing would fold the WAL in.
    for suffix in ["", "-wal", "-shm"] {
        let name = format!("not.db{suffix}");
        std::fs::copy(live.file(&name), dir.file(&name)).unwrap();
    }
    assert!(std::fs::metadata(dir.file("not.db-wal")).unwrap().len() > 0);
}

fn names(state: &AppState) -> Vec<String> {
    state.devices().unwrap().into_iter().map(|d| d.name).collect()
}

/// The next start has these devices, encrypted, with nothing left over; so has the one after.
fn assert_starts_with(dir: &Dir, devices: &[&str]) {
    for _ in 0..2 {
        assert_eq!(names(&dir.start().unwrap()), devices);
        assert!(!file_contains(&dir.db(), "SQLite format 3"), "encrypted");
        for left in ["not.encrypting", "not.encrypting-journal", "not.db-journal"] {
            assert!(!dir.file(left).exists(), "{left}");
        }
    }
}

#[test]
fn encrypting_takes_what_is_still_in_the_wal() {
    let dir = Dir::new("wal");
    plain_with_wal(&dir, &["Phone", "Mac"]);
    assert_starts_with(&dir, &["Phone", "Mac"]);
}

#[test]
fn a_crash_while_copying_starts_the_copy_over() {
    let dir = Dir::new("copying");
    plain_with_wal(&dir, &["Phone", "Mac"]);
    // Half a file and its journal: neither may count, nor get in the way.
    dir.export(true);
    let half = std::fs::read(dir.file("not.encrypting")).unwrap();
    std::fs::write(dir.file("not.encrypting"), &half[..half.len() / 2]).unwrap();
    std::fs::write(dir.file("not.encrypting-journal"), b"half a journal").unwrap();
    assert_starts_with(&dir, &["Phone", "Mac"]);
}

#[test]
fn a_whole_copy_never_replaces_a_database_that_is_there() {
    let dir = Dir::new("before-rename");
    plain_with_wal(&dir, &["Phone", "Mac"]);
    dir.export(false);
    // The plain database went on after the copy: started without the key in between, say.
    pair(&AppState::open(dir.db()).unwrap(), "Laptop");
    assert_starts_with(&dir, &["Phone", "Mac", "Laptop"]);

    // Nor an encrypted one, which is what 0.6.1 had if it was started again after the crash.
    let plain = Dir::new("before-rename-other");
    plain_with_wal(&plain, &["Other"]);
    plain.export(false);
    std::fs::copy(plain.file("not.encrypting"), dir.file("not.encrypting")).unwrap();
    assert_eq!(names(&dir.start().unwrap()), ["Phone", "Mac", "Laptop"]);
    assert!(
        dir.file("not.encrypting").exists(),
        "kept for its owner to look at"
    );
}

/// Up to 0.6.1: the plain database is gone, the encrypted one doesn't have its name yet.
#[test]
fn a_whole_copy_is_recovered_when_the_database_is_missing() {
    let dir = Dir::new("missing");
    plain_with_wal(&dir, &["Phone", "Mac"]);
    let wal = std::fs::read(dir.file("not.db-wal")).unwrap();
    dir.export(false);
    dir.remove(&["not.db", "not.db-shm"]);
    // The worst case: the plain WAL is still there, and would be applied to the new file.
    std::fs::write(dir.file("not.db-wal"), wal).unwrap();

    // Neither a command nor a server without the key starts an empty database instead.
    for error in [
        AppState::open_for_command(dir.db(), Some(KEY)).err(),
        AppState::open(dir.db()).err(),
        AppState::open_with_key(dir.db(), Some("wrong")).err(),
    ] {
        assert!(error.unwrap().to_string().contains("not.encrypting"));
        assert!(!dir.db().exists());
    }
    assert_starts_with(&dir, &["Phone", "Mac"]);

    // An empty file in its place is a start that got no further.
    let dir = Dir::new("empty");
    plain_with_wal(&dir, &["Phone"]);
    dir.export(false);
    dir.remove(&["not.db", "not.db-wal", "not.db-shm"]);
    std::fs::write(dir.db(), b"").unwrap();
    assert_starts_with(&dir, &["Phone"]);
}

#[test]
fn an_incomplete_copy_is_never_taken_for_the_database() {
    let dir = Dir::new("incomplete");
    plain_with_wal(&dir, &["Phone", "Mac"]);
    dir.export(true);
    dir.remove(&["not.db", "not.db-wal", "not.db-shm"]);
    let rows_only = std::fs::read(dir.file("not.encrypting")).unwrap();
    let mut torn = rows_only.clone();
    let middle = torn.len() / 2;
    torn[middle..middle + 64].fill(0);
    for copy in [&rows_only[..], &rows_only[..8192], &torn, b"", b"garbage"] {
        std::fs::write(dir.file("not.encrypting"), copy).unwrap();
        let error = dir.start().err().expect("refused").to_string();
        assert!(error.contains("not.encrypting"), "{error}");
        assert!(!dir.db().exists(), "no empty database either");
        assert!(dir.file("not.encrypting").exists());
    }
    // Its owner gives up on it.
    dir.remove(&["not.encrypting"]);
    assert!(names(&dir.start().unwrap()).is_empty());
}

#[test]
fn a_torn_copy_is_refused_even_if_it_got_to_the_end() {
    let dir = Dir::new("torn");
    plain_with_wal(&dir, &["Phone", "Mac"]);
    dir.export(false);
    dir.remove(&["not.db", "not.db-wal", "not.db-shm"]);
    let whole = std::fs::read(dir.file("not.encrypting")).unwrap();
    // Every page in turn, zeroed: writes that never reached the disk.
    let mut refused = 0;
    for page in 1..whole.len() / 4096 {
        let mut torn = whole.clone();
        torn[page * 4096..(page + 1) * 4096].fill(0);
        std::fs::write(dir.file("not.encrypting"), &torn).unwrap();
        refused += usize::from(dir.start().is_err());
        assert!(!dir.db().exists());
    }
    assert_eq!(refused, whole.len() / 4096 - 1);
}

#[test]
fn a_database_in_use_is_not_encrypted_under_its_server() {
    let dir = Dir::new("in-use");
    let running = AppState::open(dir.db()).unwrap();
    pair(&running, "Phone");
    let error = AppState::open_for_command(dir.db(), Some(KEY)).err().unwrap();
    assert!(error.to_string().contains("start the server once"), "{error}");
    let error = dir.start().err().unwrap();
    assert!(error.to_string().contains("another process"), "{error}");
    pair(&running, "Mac");
    drop(running);
    assert_starts_with(&dir, &["Phone", "Mac"]);
    // Commands open it once it is encrypted.
    let command = AppState::open_for_command(dir.db(), Some(KEY)).unwrap();
    assert_eq!(names(&command), ["Phone", "Mac"]);
}
