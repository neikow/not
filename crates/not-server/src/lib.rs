//! Sync relay: an append-only log of opaque Loro updates with a global sequence number.
//! See `docs/adr/0003-server-as-relay.md`; device pairing: `docs/adr/0006-device-pairing.md`.
//! It also keeps a replica of the workspace for the web companion and shared lists: `web`,
//! `docs/adr/0009-server-replica-for-web-and-sharing.md`. AI agents reach it too: `mcp`,
//! `docs/adr/0034-mcp-server.md`.

use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use not_protocol::{
    API_PREFIX, AddAgent, CreateShare, DeviceInfo, LogPosition, LoggedUpdate, PairRequest, PairResponse,
    PairingCode, Poke, PullQuery, PullResponse, PushRequest, PushResponse, Seq, ShareInfo,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use tokio::sync::{broadcast, watch};

pub use github::{GithubAccount, GithubConfig, GithubRepo};

mod github;
mod mcp;
mod web;

/// What the server's own replica pushes as: never a paired device's id, so every device pulls it.
const REPLICA_PUSHER: &str = "web";
/// Pusher of a compacted log row: no device, so every device pulls it.
const COMPACTED_PUSHER: &str = "compacted";
/// Workspace log rows past which a push sets off a compaction.
pub const COMPACT_AFTER_ROWS: i64 = 2_000;
/// How often a compaction starts over when another process changed the log under it.
const COMPACT_TRIES: usize = 3;

const DEFAULT_PULL_LIMIT: u32 = 500;
const MAX_PULL_LIMIT: u32 = 5_000;
/// Snapshots of large docs can be several MB.
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

pub const PAIRING_CODE_TTL: Duration = Duration::from_secs(10 * 60);
/// Crockford base32: no I, L, O, U, so codes survive being read aloud or retyped.
const CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 10 symbols = 50 bits: out of reach of online guessing within the code's lifetime.
const CODE_LEN: usize = 10;
const MAX_DEVICE_NAME: usize = 64;
const LAST_SEEN_GRANULARITY_MS: i64 = 60_000;

/// Wrong pairing codes the whole server takes in [`PAIR_WINDOW_MS`] before pairing pauses until
/// the window ends. Codes are out of reach of guessing anyway (50 bits, minutes to live); this
/// keeps a flood of guesses from filling the logs and the database lock.
const PAIR_FAILURES_PER_WINDOW: u32 = 20;
const PAIR_WINDOW_MS: i64 = 10 * 60_000;

/// Counts wrong pairing codes in the current window (see [`PAIR_FAILURES_PER_WINDOW`]).
#[derive(Debug, Default)]
struct PairThrottle {
    window_start: i64,
    failures: u32,
}

/// What a pairing attempt came to.
pub enum PairOutcome {
    Paired(PairResponse),
    /// Wrong, used or expired code.
    Refused,
    /// Too many wrong codes lately: try again once the window ends.
    Paused,
}

/// The paired device a request is authenticated as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DeviceId(i64);

/// Whose token a request carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Caller {
    Device(DeviceId),
    /// An AI agent: `/mcp` and nothing else (ADR 0034).
    Agent,
}

/// What a compaction did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compacted {
    /// Log rows folded into one.
    pub rows: u64,
    pub bytes_before: u64,
    pub bytes_after: u64,
    /// The seq the snapshot row kept.
    pub seq: Seq,
}

/// What [`AppState::replace_log`] did.
enum Replaced {
    Done(Compacted),
    /// At most one row to replace.
    Nothing,
    /// The row with this seq has changes the snapshot lacks, so the log was left alone.
    Lacks(Seq),
}

#[derive(Clone)]
pub struct AppState {
    db: Arc<Mutex<Connection>>,
    pokes: broadcast::Sender<Seq>,
    /// The server's own copy of the workspace, for the web pages and shared lists (ADR 0009).
    /// `None` if it couldn't be opened (syncing still works without it) and in commands.
    replica: Option<Arc<not_core::Store>>,
    throttle: Arc<Mutex<PairThrottle>>,
    /// Turns true when the server is stopping. Every open WebSocket holds a receiver.
    stopping: watch::Sender<bool>,
    /// The owner's GitHub App, when one is set up (ADR 0038).
    github: Option<Arc<github::Github>>,
}

impl AppState {
    /// The replica lives next to the log, in `<db>-replica`.
    pub fn open(db_path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::open_with_key(db_path, None)
    }

    /// [`AppState::open`], with both files encrypted at rest under `key` (SQLCipher) when one is
    /// given. A log that is still plain is encrypted in place the first time; the replica, being
    /// a copy of the log, is rebuilt instead.
    pub fn open_with_key(db_path: impl AsRef<Path>, key: Option<&str>) -> rusqlite::Result<Self> {
        let path = db_path.as_ref();
        let replica_path = path.with_file_name(format!(
            "{}-replica",
            path.file_name().map_or("not.db".into(), |n| n.to_string_lossy())
        ));
        let db = open_log(path, key, true)?;
        let replica = match key {
            Some(key) => not_core::Store::open_with_key(&replica_path, key).or_else(|_| {
                // Plain (from before the key) or unreadable: it's only a copy, start it over.
                tracing::info!(path = %replica_path.display(), "rebuilding the web replica, encrypted");
                let _ = remove_db_files(&replica_path);
                not_core::Store::open_with_key(&replica_path, key)
            }),
            None => not_core::Store::open(&replica_path),
        }
        .map_err(
            |e| tracing::error!(error = %e, path = %replica_path.display(), "can't open the web replica"),
        )
        .ok();
        Self::new(db, replica)
    }

    /// The log alone, for the commands that run beside a server (`pair`, `devices`, `compact`…).
    /// The replica belongs to the server, which has it in memory: another process that pulls into
    /// its file, or starts it over, would make the server lose changes. A plain log isn't encrypted
    /// here either, but refused when there's a key: a server may be writing to it.
    pub fn open_for_command(db_path: impl AsRef<Path>, key: Option<&str>) -> rusqlite::Result<Self> {
        Self::new(open_log(db_path.as_ref(), key, false)?, None)
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::new(
            Connection::open_in_memory()?,
            not_core::Store::open_in_memory().ok(),
        )
    }

    fn new(db: Connection, replica: Option<not_core::Store>) -> rusqlite::Result<Self> {
        db.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS update_log (
                seq        INTEGER PRIMARY KEY AUTOINCREMENT,
                doc        TEXT NOT NULL,
                device     TEXT NOT NULL,  -- device.id of the pusher
                data       BLOB NOT NULL,
                created_at INTEGER NOT NULL
            );
            -- One row per start of the server, so devices can tell when these files were put back
            -- from an older copy (ADR 0035). A run's updates end where the next run starts.
            CREATE TABLE IF NOT EXISTS log_run (
                n     INTEGER PRIMARY KEY AUTOINCREMENT,
                id    TEXT NOT NULL UNIQUE,
                start INTEGER NOT NULL  -- the log's head at that moment
            );
            CREATE TABLE IF NOT EXISTS device (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                name         TEXT NOT NULL,
                token_hash   BLOB NOT NULL UNIQUE,
                created_at   INTEGER NOT NULL,
                last_seen_at INTEGER,
                agent        INTEGER NOT NULL DEFAULT 0  -- 1: an AI agent, let in at /mcp only
            );
            CREATE TABLE IF NOT EXISTS pairing_code (
                code_hash  BLOB PRIMARY KEY,
                expires_at INTEGER NOT NULL
            );
            -- Kept in the clear: the owner's apps show the link again. It is a capability URL to
            -- data this server already holds in the clear.
            -- Images in notes, by content id (sha256.ext); checked against their bytes on upload.
            CREATE TABLE IF NOT EXISTS blob (
                id         TEXT PRIMARY KEY,
                data       BLOB NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS share (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                token      TEXT NOT NULL UNIQUE,
                list_id    TEXT NOT NULL,
                can_edit   INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );
            -- The link calendar apps read the tasks from (ADR 0043): one row at most. In the clear, as shares.
            CREATE TABLE IF NOT EXISTS calendar_feed (
                only  INTEGER PRIMARY KEY CHECK (only = 1),
                token TEXT NOT NULL,
                -- The owner's time zone, as their browser names it.
                zone  TEXT
            );
            ",
        )?;
        db.execute_batch(github::SCHEMA)?;
        db.execute_batch(github::create::SCHEMA)?;
        db.execute_batch(github::token::SCHEMA)?;
        mark_agents(&db)?;
        add_column(&db, "calendar_feed", "zone", "TEXT")?;
        // Before anything can be appended: what this run adds must never pass for an earlier run's.
        db.execute(
            "INSERT INTO log_run (id, start) SELECT ?1, coalesce(max(seq), 0) FROM update_log",
            [&random_token()[..32]],
        )?;
        Ok(Self {
            db: Arc::new(Mutex::new(db)),
            pokes: broadcast::channel(64).0,
            replica: replica.map(Arc::new),
            throttle: Arc::default(),
            stopping: watch::channel(false).0,
            github: None,
        })
    }

    /// Closes the open WebSockets, and any opened from now on, and waits until they are closed.
    /// The HTTP server's graceful shutdown doesn't cover them: once upgraded, a connection is no
    /// longer its own. A client that doesn't read can hold this up, so bound the wait.
    pub async fn close_sockets(&self) {
        self.stopping.send_replace(true);
        self.stopping.closed().await;
    }

    // ---- replica ----

    /// The replica, brought up to date with the log first when `catch_up`.
    fn replica(&self, catch_up: bool) -> Option<Arc<not_core::Store>> {
        let store = self.replica.clone()?;
        if catch_up && let Err(e) = self.catch_up(&store) {
            tracing::error!(error = %e, "web replica fell behind");
        }
        Some(store)
    }

    fn catch_up(&self, store: &not_core::Store) -> Result<(), Box<dyn std::error::Error>> {
        loop {
            let next = store.next_pull()?;
            let since = next.query.since;
            let (updates, seq, more, log) = {
                let db = self.db.lock().unwrap();
                if lost(&db, next.query.position().as_ref())? {
                    drop(db);
                    // Only the log was put back. What the replica has goes in it again, so web
                    // edits it lost aren't lost.
                    if store.forget_server(next.round)? {
                        tracing::warn!("the log is older than the web replica: adding what it lost");
                        self.publish_replica();
                    }
                    continue;
                }
                let mut stmt = db.prepare_cached(
                    "SELECT seq, doc, data FROM update_log WHERE seq > ?1 ORDER BY seq LIMIT ?2",
                )?;
                let rows = stmt
                    .query_map(params![since, MAX_PULL_LIMIT + 1], |r| {
                        Ok(LoggedUpdate {
                            seq: r.get(0)?,
                            doc: r.get(1)?,
                            data: r.get(2)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let more = rows.len() > MAX_PULL_LIMIT as usize;
                let rows: Vec<_> = rows.into_iter().take(MAX_PULL_LIMIT as usize).collect();
                let seq = rows.last().map_or(since, |u| u.seq);
                (rows, seq, more, log_position(&db)?)
            };
            // With nothing new, still note this run once, so a later loss shows.
            if updates.is_empty() && log.run == next.query.run {
                return Ok(());
            }
            let response = PullResponse {
                updates,
                seq,
                more,
                log: Some(log),
                reset: false,
            };
            store.apply_pull_in(next.round, &response)?;
            if !more {
                return Ok(());
            }
        }
    }

    /// Replaces the workspace's log with one snapshot row taking the last replaced row's place (and
    /// seq). Devices behind it import the snapshot, which merges like any update; devices past it
    /// never see it. The snapshot comes from the replica, up to what it has merged, or from the
    /// log itself without one (the `compact` command, which may run beside the server). Returns
    /// `None` when there's nothing to compact.
    pub fn compact(&self) -> Result<Option<Compacted>, Box<dyn std::error::Error>> {
        for _ in 0..COMPACT_TRIES {
            let (snapshot, upto) = match self.replica(true) {
                Some(store) => {
                    // The cursor first: what is merged after it is only extra in the snapshot.
                    let cursor = store.pull_cursor()?;
                    (store.snapshot()?, cursor)
                }
                None => match self.fold_log()? {
                    Some(folded) => folded,
                    None => return Ok(None),
                },
            };
            match self.replace_log(&snapshot, upto)? {
                Replaced::Done(report) => {
                    tracing::info!(?report, "compacted the log");
                    return Ok(Some(report));
                }
                Replaced::Nothing => return Ok(None),
                // Another process compacted in between: start again from what the log is now.
                Replaced::Lacks(seq) => tracing::warn!(seq, "the log has changes the snapshot lacks"),
            }
        }
        Err("the log has changes the snapshot lacks; nothing was compacted".into())
    }

    /// A snapshot of the workspace rows in the log, and the last one's seq. `None` when there's
    /// at most one row; fails if one of them can't be applied.
    fn fold_log(&self) -> Result<Option<(not_core::Snapshot, Seq)>, Box<dyn std::error::Error>> {
        let rows = {
            let db = self.db.lock().unwrap();
            let mut stmt = db.prepare("SELECT seq, doc, data FROM update_log WHERE doc = ?1 ORDER BY seq")?;
            stmt.query_map([not_core::WORKSPACE], |r| {
                Ok(LoggedUpdate {
                    seq: r.get(0)?,
                    doc: r.get(1)?,
                    data: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
        };
        let Some(last) = rows.last().filter(|_| rows.len() > 1).map(|u| u.seq) else {
            return Ok(None);
        };
        Ok(Some((not_core::Snapshot::of_updates(&rows)?, last)))
    }

    /// Puts `snapshot` in the place of the workspace rows up to `upto`, unless one of them has a
    /// change it lacks: whatever another process did to the log or the replica, nothing is lost.
    fn replace_log(
        &self,
        snapshot: &not_core::Snapshot,
        upto: Seq,
    ) -> Result<Replaced, Box<dyn std::error::Error>> {
        let mut db = self.db.lock().unwrap();
        // Locks other processes out from the check to the commit.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (rows, bytes_before, last): (u64, u64, Option<Seq>) = tx.query_row(
            "SELECT count(*), coalesce(sum(length(data)), 0), max(seq) FROM update_log WHERE doc = ?1 AND seq <= ?2",
            params![not_core::WORKSPACE, upto],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let Some(last) = last.filter(|_| rows > 1) else {
            return Ok(Replaced::Nothing);
        };
        {
            let mut stmt = tx.prepare("SELECT seq, data FROM update_log WHERE doc = ?1 AND seq <= ?2")?;
            let mut rows = stmt.query(params![not_core::WORKSPACE, last])?;
            while let Some(row) = rows.next()? {
                if !snapshot.holds(&row.get::<_, Vec<u8>>(1)?)? {
                    return Ok(Replaced::Lacks(row.get(0)?));
                }
            }
        }
        tx.execute(
            "DELETE FROM update_log WHERE doc = ?1 AND seq < ?2",
            params![not_core::WORKSPACE, last],
        )?;
        tx.execute(
            "UPDATE update_log SET data = ?1, device = ?2 WHERE seq = ?3",
            params![snapshot.data, COMPACTED_PUSHER, last],
        )?;
        tx.commit()?;
        Ok(Replaced::Done(Compacted {
            rows,
            bytes_before,
            bytes_after: snapshot.data.len() as u64,
            seq: last,
        }))
    }

    /// Compacts in the background once the workspace log has grown past [COMPACT_AFTER_ROWS].
    fn compact_if_long(&self) {
        let rows: i64 = {
            let db = self.db.lock().unwrap();
            db.query_row(
                "SELECT count(*) FROM update_log WHERE doc = ?1",
                [not_core::WORKSPACE],
                |r| r.get(0),
            )
            .unwrap_or(0)
        };
        if rows <= COMPACT_AFTER_ROWS {
            return;
        }
        let state = self.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = state.compact() {
                tracing::error!(error = %e, "compaction failed");
            }
        });
    }

    /// Appends what the replica changed (a web edit) to the log, and pokes the devices.
    fn publish_replica(&self) {
        let Some(store) = self.replica.as_ref() else {
            return;
        };
        let outgoing = match store.outgoing() {
            Ok(Some(outgoing)) => outgoing,
            Ok(None) => return,
            Err(e) => return tracing::error!(error = %e, "web replica: nothing to push"),
        };
        let log = {
            let mut db = self.db.lock().unwrap();
            let result = (|| -> rusqlite::Result<LogPosition> {
                let tx = db.transaction()?;
                let now = now_millis();
                for update in &outgoing.request.updates {
                    tx.execute(
                        "INSERT INTO update_log (doc, device, data, created_at) VALUES (?1, ?2, ?3, ?4)",
                        params![update.doc, REPLICA_PUSHER, update.data, now],
                    )?;
                }
                let log = log_position(&tx)?;
                tx.commit()?;
                Ok(log)
            })();
            match result {
                Ok(log) => log,
                Err(e) => return tracing::error!(error = %e, "web replica: push failed"),
            }
        };
        if let Err(e) = store.ack_push(outgoing, Some(&log)) {
            tracing::error!(error = %e, "web replica: ack failed");
        }
        let _ = self.pokes.send(log.seq);
    }

    // ---- images ----

    /// Keeps an image unless it is there already; false if `bytes` aren't what `id` names.
    fn put_blob(&self, id: &str, bytes: &[u8]) -> rusqlite::Result<bool> {
        if not_protocol::image_id(bytes).as_deref() != Some(id) {
            return Ok(false);
        }
        self.db.lock().unwrap().execute(
            "INSERT OR IGNORE INTO blob (id, data, created_at) VALUES (?1, ?2, ?3)",
            params![id, bytes, now_millis()],
        )?;
        Ok(true)
    }

    fn blob(&self, id: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        self.db
            .lock()
            .unwrap()
            .query_row("SELECT data FROM blob WHERE id = ?1", [id], |r| r.get(0))
            .optional()
    }

    // ---- shares ----

    pub fn shares(&self) -> rusqlite::Result<Vec<ShareInfo>> {
        let db = self.db.lock().unwrap();
        let mut stmt =
            db.prepare_cached("SELECT id, list_id, can_edit, token, created_at FROM share ORDER BY id")?;
        stmt.query_map([], share_row)?.collect()
    }

    fn create_share(&self, list_id: &str, can_edit: bool) -> rusqlite::Result<ShareInfo> {
        let token = random_token()[..32].to_owned();
        let now = now_millis();
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO share (token, list_id, can_edit, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![token, list_id, can_edit, now],
        )?;
        Ok(ShareInfo {
            id: db.last_insert_rowid(),
            list_id: list_id.to_owned(),
            can_edit,
            token,
            created_at: now,
        })
    }

    fn revoke_share(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .db
            .lock()
            .unwrap()
            .execute("DELETE FROM share WHERE id = ?1", [id])?
            > 0)
    }

    fn share_by_token(&self, token: &str) -> Option<ShareInfo> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT id, list_id, can_edit, token, created_at FROM share WHERE token = ?1",
            [token],
            share_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    // ---- calendar ----

    /// The token of the calendar's link; `None` while there is none.
    fn calendar_token(&self) -> rusqlite::Result<Option<String>> {
        let db = self.db.lock().unwrap();
        db.query_row("SELECT token FROM calendar_feed", [], |r| r.get(0))
            .optional()
    }

    fn calendar_zone(&self) -> rusqlite::Result<Option<String>> {
        let db = self.db.lock().unwrap();
        db.query_row("SELECT zone FROM calendar_feed", [], |r| r.get(0))
            .optional()
            .map(Option::flatten)
    }

    fn set_calendar_zone(&self, zone: &str) -> rusqlite::Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("UPDATE calendar_feed SET zone = ?1", [zone])?;
        Ok(())
    }

    /// Makes the calendar's link; one from before stops working.
    fn new_calendar_link(&self) -> rusqlite::Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT OR REPLACE INTO calendar_feed (only, token) VALUES (1, ?1)",
            [random_token()],
        )?;
        Ok(())
    }

    fn end_calendar_link(&self) -> rusqlite::Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM calendar_feed", [])?;
        Ok(())
    }

    /// A single-use code a new device trades for a token via `POST /pair`.
    pub fn create_pairing_code(&self) -> rusqlite::Result<PairingCode> {
        let code = random_code();
        let now = now_millis();
        let expires_at = now + PAIRING_CODE_TTL.as_millis() as i64;
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM pairing_code WHERE expires_at <= ?1", [now])?;
        db.execute(
            "INSERT INTO pairing_code (code_hash, expires_at) VALUES (?1, ?2)",
            params![hash(&code), expires_at],
        )?;
        Ok(PairingCode {
            code: format!("{}-{}", &code[..CODE_LEN / 2], &code[CODE_LEN / 2..]),
            expires_at,
        })
    }

    pub fn devices(&self) -> rusqlite::Result<Vec<DeviceInfo>> {
        let db = self.db.lock().unwrap();
        let mut stmt =
            db.prepare_cached("SELECT id, name, created_at, last_seen_at, agent FROM device ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok(DeviceInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                last_seen_at: r.get(3)?,
                agent: r.get(4)?,
            })
        })?;
        rows.collect()
    }

    /// Removes a device; its token stops working immediately. Returns false if there was none.
    pub fn revoke(&self, id: i64) -> rusqlite::Result<bool> {
        let db = self.db.lock().unwrap();
        Ok(db.execute("DELETE FROM device WHERE id = ?1", [id])? > 0)
    }

    /// Consumes `code` and registers a device. `None` if the code is unknown, used or expired.
    /// [`AppState::pair`] behind the throttle, as of `now`: the way in for the API and web login.
    pub fn pair_throttled(&self, code: &str, name: &str, now: i64) -> rusqlite::Result<PairOutcome> {
        {
            let mut t = self.throttle.lock().unwrap();
            if now - t.window_start >= PAIR_WINDOW_MS {
                *t = PairThrottle {
                    window_start: now,
                    failures: 0,
                };
            }
            if t.failures >= PAIR_FAILURES_PER_WINDOW {
                return Ok(PairOutcome::Paused);
            }
        }
        Ok(match self.pair(code, name)? {
            Some(paired) => PairOutcome::Paired(paired),
            None => {
                let mut t = self.throttle.lock().unwrap();
                t.failures += 1;
                if t.failures == PAIR_FAILURES_PER_WINDOW {
                    tracing::warn!(
                        "{PAIR_FAILURES_PER_WINDOW} wrong pairing codes: pairing paused for a while"
                    );
                }
                PairOutcome::Refused
            }
        })
    }

    fn pair(&self, code: &str, name: &str) -> rusqlite::Result<Option<PairResponse>> {
        let Some(code) = normalize_code(code) else {
            return Ok(None);
        };
        let name = device_name(name);
        let now = now_millis();
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let consumed = tx.execute(
            "DELETE FROM pairing_code WHERE code_hash = ?1 AND expires_at > ?2",
            params![hash(&code), now],
        )?;
        if consumed == 0 {
            return Ok(None);
        }
        let paired = insert_device(&tx, &name, false, now)?;
        tx.commit()?;
        Ok(Some(paired))
    }

    /// Lets an AI agent in, for whoever could pair a device as well: a paired device or the CLI on
    /// the host. It's listed and revoked as a device, but its token only opens `/mcp`.
    pub fn add_agent(&self, name: &str) -> rusqlite::Result<PairResponse> {
        insert_device(&self.db.lock().unwrap(), &device_name(name), true, now_millis())
    }

    fn authenticate(&self, token: &str) -> rusqlite::Result<Option<Caller>> {
        let db = self.db.lock().unwrap();
        let found: Option<(i64, bool)> = db
            .query_row(
                "SELECT id, agent FROM device WHERE token_hash = ?1",
                [hash(token)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, _)) = found {
            let now = now_millis();
            db.execute(
                "UPDATE device SET last_seen_at = ?2
                 WHERE id = ?1 AND coalesce(last_seen_at, 0) < ?2 - ?3",
                params![id, now, LAST_SEEN_GRANULARITY_MS],
            )?;
        }
        Ok(found.map(|(id, agent)| {
            if agent {
                Caller::Agent
            } else {
                Caller::Device(DeviceId(id))
            }
        }))
    }

    pub(crate) fn is_paired(&self, device: DeviceId) -> rusqlite::Result<bool> {
        let db = self.db.lock().unwrap();
        db.query_row("SELECT 1 FROM device WHERE id = ?1", [device.0], |_| Ok(()))
            .optional()
            .map(|found| found.is_some())
    }

    fn head(&self) -> rusqlite::Result<Seq> {
        let db = self.db.lock().unwrap();
        db.query_row("SELECT coalesce(max(seq), 0) FROM update_log", [], |r| r.get(0))
    }
}

pub fn router(state: AppState) -> Router {
    let authenticated = Router::new()
        .route("/push", post(push))
        .route("/pull", get(pull))
        .route("/ws", get(ws))
        .route("/pairings", post(create_pairing))
        .route("/agents", post(add_agent))
        .route("/devices", get(list_devices))
        .route("/devices/{id}", delete(revoke_device))
        .route("/shares", get(list_shares).post(new_share))
        .route("/shares/{id}", delete(delete_share))
        .merge(github::create::api())
        .merge(github::settings::api())
        .route("/blobs/{id}", get(get_blob).put(put_blob))
        .layer(middleware::from_fn_with_state(state.clone(), require_device));
    let api = Router::new()
        .route("/pair", post(pair))
        .merge(authenticated)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES));
    Router::new()
        .nest(API_PREFIX, api)
        .merge(web::routes())
        .merge(github::routes())
        .merge(mcp::routes(state.clone()))
        .route("/healthz", get(|| async { "ok" }))
        .layer(middleware::map_response(security_headers))
        .with_state(state)
}

/// On every response. No referrer, so a link out of a shared page (`/s/<token>`) doesn't hand
/// its token to the other site; no framing; no sniffing. The CSP leaves scripts and styles alone
/// (the pages inline both) and only closes what they never use.
async fn security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    for (name, value) in [
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        (
            "content-security-policy",
            "frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'",
        ),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

/// For the sync API. An agent gets 403: 401 tells an app that its device was revoked.
async fn require_device(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    match bearer(&state, &request) {
        Ok(Caller::Device(device)) => {
            request.extensions_mut().insert(device);
            next.run(request).await
        }
        Ok(Caller::Agent) => StatusCode::FORBIDDEN.into_response(),
        Err(refusal) => refusal,
    }
}

/// For `/mcp`: agents, and devices, since agents added with 0.6.1 are stored as devices.
async fn require_agent_or_device(State(state): State<AppState>, request: Request, next: Next) -> Response {
    match bearer(&state, &request) {
        Ok(Caller::Agent | Caller::Device(_)) => next.run(request).await,
        Err(refusal) => refusal,
    }
}

/// Whose token the request carries; otherwise what to answer instead.
#[allow(clippy::result_large_err)]
fn bearer(state: &AppState, request: &Request) -> Result<Caller, Response> {
    let presented = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    // Tokens are 256-bit random values looked up by hash, so the lookup's timing reveals nothing useful.
    match presented.map(|token| state.authenticate(token)) {
        Some(Ok(Some(caller))) => Ok(caller),
        Some(Err(e)) => Err(AppError(e).into_response()),
        _ => Err(StatusCode::UNAUTHORIZED.into_response()),
    }
}

async fn pair(State(state): State<AppState>, Json(request): Json<PairRequest>) -> Result<Response, AppError> {
    Ok(
        match state.pair_throttled(&request.code, &request.name, now_millis())? {
            PairOutcome::Paired(paired) => {
                tracing::info!(id = paired.device.id, name = %paired.device.name, "device paired");
                Json(paired).into_response()
            }
            PairOutcome::Refused => {
                tracing::warn!("pairing attempt with an invalid or expired code");
                StatusCode::UNAUTHORIZED.into_response()
            }
            PairOutcome::Paused => StatusCode::TOO_MANY_REQUESTS.into_response(),
        },
    )
}

async fn create_pairing(State(state): State<AppState>) -> Result<Json<PairingCode>, AppError> {
    Ok(Json(state.create_pairing_code()?))
}

/// A token for an AI agent, made in an app.
async fn add_agent(
    State(state): State<AppState>,
    Extension(caller): Extension<DeviceId>,
    Json(request): Json<AddAgent>,
) -> Result<Json<PairResponse>, AppError> {
    let added = state.add_agent(&request.name)?;
    tracing::info!(id = added.device.id, name = %added.device.name, by = caller.0, "agent added");
    Ok(Json(added))
}

async fn list_devices(State(state): State<AppState>) -> Result<Json<Vec<DeviceInfo>>, AppError> {
    Ok(Json(state.devices()?))
}

async fn revoke_device(
    State(state): State<AppState>,
    Extension(caller): Extension<DeviceId>,
    UrlPath(id): UrlPath<i64>,
) -> Result<StatusCode, AppError> {
    if !state.revoke(id)? {
        return Ok(StatusCode::NOT_FOUND);
    }
    tracing::info!(id, by = caller.0, "device revoked");
    Ok(StatusCode::NO_CONTENT)
}

async fn list_shares(State(state): State<AppState>) -> Result<Json<Vec<ShareInfo>>, AppError> {
    Ok(Json(state.shares()?))
}

async fn new_share(
    State(state): State<AppState>,
    Json(request): Json<CreateShare>,
) -> Result<Json<ShareInfo>, AppError> {
    let share = state.create_share(&request.list_id, request.can_edit)?;
    tracing::info!(id = share.id, can_edit = share.can_edit, "list shared");
    Ok(Json(share))
}

async fn delete_share(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> Result<StatusCode, AppError> {
    Ok(if state.revoke_share(id)? {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    })
}

async fn put_blob(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
    body: axum::body::Bytes,
) -> Result<StatusCode, AppError> {
    if !not_protocol::is_image_id(&id) || !state.put_blob(&id, &body)? {
        return Ok(StatusCode::UNPROCESSABLE_ENTITY);
    }
    tracing::debug!(%id, bytes = body.len(), "image stored");
    Ok(StatusCode::NO_CONTENT)
}

async fn get_blob(State(state): State<AppState>, UrlPath(id): UrlPath<String>) -> Result<Response, AppError> {
    Ok(image_response(&state, &id)?)
}

/// An image's bytes with a long cache lifetime (ids are content hashes, so they never change).
fn image_response(state: &AppState, id: &str) -> rusqlite::Result<Response> {
    if !not_protocol::is_image_id(id) {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    Ok(match state.blob(id)? {
        Some(bytes) => (
            [
                (header::CONTENT_TYPE, not_protocol::image_mime(id)),
                (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}

fn share_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ShareInfo> {
    Ok(ShareInfo {
        id: r.get(0)?,
        list_id: r.get(1)?,
        can_edit: r.get(2)?,
        token: r.get(3)?,
        created_at: r.get(4)?,
    })
}

async fn push(
    State(state): State<AppState>,
    Extension(device): Extension<DeviceId>,
    Json(request): Json<PushRequest>,
) -> Result<Json<PushResponse>, AppError> {
    let log = {
        let mut db = state.db.lock().unwrap();
        // Immediate, as it reads before it writes: a CLI command may write in between.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if lost(&tx, request.log.as_ref())? {
            tracing::warn!(
                device = device.0,
                "the log lost what this device saw: it starts over"
            );
            let log = log_position(&tx)?;
            return Ok(Json(PushResponse {
                seq: log.seq,
                log: Some(log),
                reset: true,
            }));
        }
        let now = now_millis();
        for update in &request.updates {
            tx.execute(
                "INSERT INTO update_log (doc, device, data, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![update.doc, device.0.to_string(), update.data, now],
            )?;
        }
        let log = log_position(&tx)?;
        tx.commit()?;
        log
    };
    let seq = log.seq;
    if !request.updates.is_empty() {
        tracing::debug!(device = device.0, count = request.updates.len(), seq, "push");
        // No listeners is fine.
        let _ = state.pokes.send(seq);
        state.compact_if_long();
    }
    Ok(Json(PushResponse {
        seq,
        log: Some(log),
        reset: false,
    }))
}

async fn pull(
    State(state): State<AppState>,
    Extension(device): Extension<DeviceId>,
    Query(query): Query<PullQuery>,
) -> Result<Json<PullResponse>, AppError> {
    let limit = query.limit.unwrap_or(DEFAULT_PULL_LIMIT).clamp(1, MAX_PULL_LIMIT);
    let db = state.db.lock().unwrap();
    if lost(&db, query.position().as_ref())? {
        tracing::warn!(
            device = device.0,
            "the log lost what this device saw: it starts over"
        );
        return Ok(Json(PullResponse {
            seq: query.since,
            log: Some(log_position(&db)?),
            reset: true,
            ..Default::default()
        }));
    }
    let mut stmt = db.prepare_cached(
        "SELECT seq, doc, device, data FROM update_log WHERE seq > ?1 ORDER BY seq LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![query.since, limit + 1], |r| {
        Ok((
            LoggedUpdate {
                seq: r.get(0)?,
                doc: r.get(1)?,
                data: r.get(3)?,
            },
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut rows = rows.collect::<Result<Vec<_>, _>>()?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    // The cursor advances past the caller's own updates even though they aren't returned.
    let seq = rows.last().map_or(query.since, |(u, _)| u.seq);
    let own = device.0.to_string();
    let updates = rows
        .into_iter()
        .filter(|(_, pusher)| *pusher != own)
        .map(|(u, _)| u)
        .collect();
    Ok(Json(PullResponse {
        updates,
        seq,
        more,
        log: Some(log_position(&db)?),
        reset: false,
    }))
}

/// Where the log is now, for devices to remember. The run is read back rather than kept in memory:
/// a CLI command beside the server starts one too, and the latest is the one that goes on.
fn log_position(db: &Connection) -> rusqlite::Result<LogPosition> {
    db.query_row(
        "SELECT (SELECT id FROM log_run ORDER BY n DESC LIMIT 1),
                (SELECT coalesce(max(seq), 0) FROM update_log)",
        [],
        |r| {
            Ok(LogPosition {
                run: r.get(0)?,
                seq: r.get(1)?,
            })
        },
    )
}

/// Whether the log no longer holds what a device saw at `position`, because the files were put back
/// from an older copy (ADR 0035): the run it saw isn't in them, or ended before what it saw. Goes
/// by seqs alone, so rows a compaction folded aren't missed.
fn lost(db: &Connection, position: Option<&LogPosition>) -> rusqlite::Result<bool> {
    let Some(LogPosition { run, seq }) = position else {
        return Ok(false); // an app from before positions, or a device that starts from nothing
    };
    let head = "(SELECT coalesce(max(seq), 0) FROM update_log)";
    let end: Option<Seq> = match run {
        Some(run) => db
            .prepare_cached(&format!(
                "SELECT coalesce((SELECT start FROM log_run WHERE n > r.n ORDER BY n LIMIT 1), {head})
                 FROM log_run r WHERE id = ?1"
            ))?
            .query_row([run], |r| r.get(0))
            .optional()?,
        None => Some(db.query_row(&format!("SELECT {head}"), [], |r| r.get(0))?),
    };
    Ok(end.is_none_or(|end| *seq > end))
}

async fn ws(
    State(state): State<AppState>,
    Extension(device): Extension<DeviceId>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade.on_upgrade(move |socket| pokes(socket, state, device))
}

async fn pokes(mut socket: WebSocket, state: AppState, device: DeviceId) {
    let mut rx = state.pokes.subscribe();
    let mut stopping = state.stopping.subscribe();
    let Ok(head) = state.head() else { return };
    if send_poke(&mut socket, head).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            poke = rx.recv() => {
                let seq = match poke {
                    Ok(seq) => seq,
                    // Missed some pokes: the latest head is all a client needs.
                    Err(broadcast::error::RecvError::Lagged(_)) => match state.head() {
                        Ok(seq) => seq,
                        Err(_) => return,
                    },
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                // A revoked device loses its open socket at the next poke.
                if !matches!(state.is_paired(device), Ok(true)) {
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                }
                if send_poke(&mut socket, seq).await.is_err() {
                    return;
                }
            }
            () = told_to_stop(&mut stopping) => {
                let _ = socket.send(going_away()).await;
                return;
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

/// Waits for [`AppState::close_sockets`].
async fn told_to_stop(stopping: &mut watch::Receiver<bool>) {
    let _ = stopping.wait_for(|stopping| *stopping).await;
}

/// The close message for a server that is stopping; clients reconnect once it's back.
fn going_away() -> Message {
    Message::Close(Some(CloseFrame {
        code: close_code::AWAY,
        reason: "server stopping".into(),
    }))
}

async fn send_poke(socket: &mut WebSocket, seq: Seq) -> Result<(), axum::Error> {
    let text = serde_json::to_string(&Poke { seq }).expect("poke serializes");
    socket.send(Message::Text(text.into())).await
}

/// Adds the `agent` column to a database from before it. Everyone in it stays a device: agents
/// added with 0.6.1 can't be told apart.
fn mark_agents(db: &Connection) -> rusqlite::Result<()> {
    add_column(db, "device", "agent", "INTEGER NOT NULL DEFAULT 0")
}

/// Adds a column to a table made before it had it.
fn add_column(db: &Connection, table: &str, name: &str, definition: &str) -> rusqlite::Result<()> {
    let there = || {
        db.query_row(
            "SELECT count(*) > 0 FROM pragma_table_info(?1) WHERE name = ?2",
            [table, name],
            |r| r.get::<_, bool>(0),
        )
    };
    if !there()?
        && let Err(e) = db.execute(&format!("ALTER TABLE {table} ADD COLUMN {name} {definition}"), [])
        // Unless the server and a command opened the database at once, and the other one added it.
        && !there()?
    {
        return Err(e);
    }
    Ok(())
}

fn insert_device(db: &Connection, name: &str, agent: bool, now: i64) -> rusqlite::Result<PairResponse> {
    let token = random_token();
    db.execute(
        "INSERT INTO device (name, token_hash, created_at, agent) VALUES (?1, ?2, ?3, ?4)",
        params![name, hash(&token), now, agent],
    )?;
    Ok(PairResponse {
        device: DeviceInfo {
            id: db.last_insert_rowid(),
            name: name.to_owned(),
            created_at: now,
            last_seen_at: None,
            agent,
        },
        token,
    })
}

/// Uppercases and strips separators; accepts O for 0 and I/L for 1. `None` if it can't be a code.
fn normalize_code(input: &str) -> Option<String> {
    let code: String = input
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    (code.len() == CODE_LEN && code.bytes().all(|b| CODE_ALPHABET.contains(&b))).then_some(code)
}

fn device_name(name: &str) -> String {
    let name: String = name.trim().chars().take(MAX_DEVICE_NAME).collect();
    if name.is_empty() {
        "Unnamed device".into()
    } else {
        name
    }
}

fn random_code() -> String {
    let mut bytes = [0u8; CODE_LEN];
    getrandom::fill(&mut bytes).expect("system random number generator");
    // 256 is a multiple of 32, so taking the low 5 bits keeps every symbol equally likely.
    bytes
        .iter()
        .map(|b| CODE_ALPHABET[usize::from(b & 31)] as char)
        .collect()
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("system random number generator");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

struct AppError(rusqlite::Error);

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        tracing::error!(error = %self.0, "storage error");
        StatusCode::INTERNAL_SERVER_ERROR.into_response()
    }
}

/// Opens the log, encrypted with `key` when one is given. With `prepare` (the server, not a command
/// that may run beside it) a log that is still plain SQLite is encrypted first, and an encryption
/// that was cut short is finished.
fn open_log(path: &Path, key: Option<&str>, prepare: bool) -> rusqlite::Result<Connection> {
    let encrypting = path.with_extension("encrypting");
    let missing = std::fs::metadata(path).map_or(true, |m| m.len() == 0);
    if missing && encrypting.exists() {
        // Versions up to 0.6.1 removed the plain log before the encrypted one took its name.
        // Whatever this file is, don't start an empty log beside it.
        match key {
            Some(key) if prepare => recover_encrypted(path, &encrypting, key)?,
            _ => {
                return Err(log_error(format!(
                    "{} is missing, but {} may hold its data: start the server with NOT_DB_KEY set",
                    path.display(),
                    encrypting.display()
                )));
            }
        }
    }
    let Some(key) = key else {
        return Connection::open(path);
    };
    if is_plain(path)? {
        if !prepare {
            return Err(log_error(format!(
                "{} isn't encrypted yet: start the server once with this key",
                path.display()
            )));
        }
        encrypt(path, &encrypting, key)?;
    } else if prepare && encrypting.exists() {
        tracing::warn!(path = %encrypting.display(), "left over from encrypting the database, not used");
    }
    open_keyed(path, key)
}

fn open_keyed(path: &Path, key: &str) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.pragma_update(None, "key", key)?;
    // A wrong key only shows on the first read.
    db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|_| log_error(format!("{} doesn't open with this key", path.display())))?;
    Ok(db)
}

/// Whether the file is an unencrypted SQLite database.
fn is_plain(path: &Path) -> rusqlite::Result<bool> {
    const MAGIC: &[u8] = b"SQLite format 3\0";
    let mut start = Vec::new();
    match std::fs::File::open(path) {
        Ok(file) => file.take(MAGIC.len() as u64).read_to_end(&mut start),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => Err(e),
    }
    .map_err(|e| file_error(path, &e))?;
    Ok(start == MAGIC)
}

/// Encrypts the plain log at `path`, by way of a copy at `encrypting` that then takes its name.
/// Until that rename the plain log is the one that counts, whole and in one file; from then on the
/// encrypted one is.
fn encrypt(path: &Path, encrypting: &Path, key: &str) -> rusqlite::Result<()> {
    tracing::info!(path = %path.display(), "encrypting the database");
    let plain = Connection::open(path)?;
    // Folds the WAL in and does away with it: beside the new file, an old one would be applied to
    // it. Fails while another process has the log open.
    let journal_mode = |db: &Connection, sql| db.query_row(sql, [], |r| r.get::<_, String>(0));
    journal_mode(&plain, "PRAGMA main.journal_mode = DELETE").map_err(|e| {
        log_error(format!(
            "can't encrypt {} ({e}): is another process using it?",
            path.display()
        ))
    })?;
    // What an earlier attempt left. The plain log is still here, so it never got to count.
    remove_db_files(encrypting)?;
    plain.execute(
        "ATTACH DATABASE ?1 AS encrypted KEY ?2",
        params![encrypting.to_string_lossy(), key],
    )?;
    // The lock outlives the transaction: nobody writes to the plain log before it's replaced.
    plain.pragma_update(Some("main"), "locking_mode", "EXCLUSIVE")?;
    // In one transaction, so the copy is there as a whole or not at all.
    plain.execute_batch("BEGIN EXCLUSIVE")?;
    if journal_mode(&plain, "PRAGMA main.journal_mode")? != "delete" {
        return Err(log_error(format!(
            "can't encrypt {}: another process opened it",
            path.display()
        )));
    }
    plain.query_row("SELECT sqlcipher_export('encrypted')", [], |_| Ok(()))?;
    plain.execute_batch("COMMIT; DETACH DATABASE encrypted")?;
    take_place(encrypting, path)?;
    drop(plain);
    Ok(())
}

/// Finishes an encryption that stopped after the plain log was gone and before the encrypted one
/// took its name; fails, touching nothing, if the encrypted one isn't whole.
fn recover_encrypted(path: &Path, encrypting: &Path, key: &str) -> rusqlite::Result<()> {
    let db = open_keyed(encrypting, key)?;
    if !is_whole(&db).unwrap_or(false) {
        return Err(log_error(format!(
            "{} is missing, and {} isn't a whole copy of it: restore a backup, or delete that file to start \
             empty and pair the devices again",
            path.display(),
            encrypting.display()
        )));
    }
    db.close().map_err(|(_, e)| e)?;
    tracing::warn!(path = %path.display(), "finishing an encryption of the database that was cut short");
    take_place(encrypting, path)
}

/// Whether an encrypted copy was written to its end. `sqlcipher_export` copies `sqlite_sequence`
/// (last ids: a row for each table that ever had one) after every other table's rows.
fn is_whole(db: &Connection) -> rusqlite::Result<bool> {
    let sequences: i64 = db.query_row("SELECT count(*) FROM sqlite_sequence", [], |r| r.get(0))?;
    let check: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    Ok(sequences > 0 && check == "ok")
}

/// Renames the closed database `new` over `path`, on disk by the time it returns.
fn take_place(new: &Path, path: &Path) -> rusqlite::Result<()> {
    let sync = |file: &Path| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(file)
            .and_then(|f| f.sync_all())
            .map_err(|e| file_error(file, &e))
    };
    sync(new)?;
    // None of these belong to the new file, and SQLite would apply them to it.
    for suffix in COMPANIONS {
        remove_file(&with_suffix(path, suffix))?;
    }
    sync_dir(path)?;
    std::fs::rename(new, path).map_err(|e| file_error(path, &e))?;
    sync_dir(path)
}

/// Makes the names in `path`'s directory (removals, renames) last through a power cut.
fn sync_dir(path: &Path) -> rusqlite::Result<()> {
    // Elsewhere a directory can't be opened as a file.
    if cfg!(unix) {
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|e| file_error(dir, &e))?;
    }
    Ok(())
}

/// What SQLite may keep beside a database file.
const COMPANIONS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// A database file and its companions; those that aren't there are fine.
fn remove_db_files(path: &Path) -> rusqlite::Result<()> {
    remove_file(path)?;
    COMPANIONS
        .iter()
        .try_for_each(|suffix| remove_file(&with_suffix(path, suffix)))
}

fn remove_file(path: &Path) -> rusqlite::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(file_error(path, &e)),
        _ => Ok(()),
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn file_error(path: &Path, e: &std::io::Error) -> rusqlite::Error {
    log_error(format!("{}: {e}", path.display()))
}

/// The log can't be opened, and why.
fn log_error(message: String) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
        Some(message),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_tolerate_typos_and_formatting() {
        assert_eq!(normalize_code("7kq2m-x9chd").as_deref(), Some("7KQ2MX9CHD"));
        assert_eq!(normalize_code(" 7KQ2M X9CHD ").as_deref(), Some("7KQ2MX9CHD"));
        assert_eq!(normalize_code("OIL00-11111").as_deref(), Some("0110011111"));
        assert_eq!(normalize_code("7KQ2M-X9CH"), None, "too short");
        assert_eq!(normalize_code("7KQ2M-X9CHU"), None, "U is not in the alphabet");
    }

    #[test]
    fn generated_codes_round_trip() {
        let code = random_code();
        assert_eq!(code.len(), CODE_LEN);
        assert_eq!(normalize_code(&code), Some(code));
    }

    /// A file-backed server whose log has one row per title, and the same log as a command sees it.
    struct Beside {
        dir: std::path::PathBuf,
        phone: not_core::Store,
        server: AppState,
        command: AppState,
    }

    impl Beside {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("not-beside-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self {
                server: AppState::open(dir.join("not.db")).unwrap(),
                command: AppState::open_for_command(dir.join("not.db"), None).unwrap(),
                phone: not_core::Store::open_in_memory().unwrap(),
                dir,
            }
        }

        fn push(&self, title: &str) {
            add(&self.phone, title);
            let out = self.phone.outgoing().unwrap().unwrap();
            self.server
                .db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO update_log (doc, device, data, created_at) VALUES ('workspace', '1', ?1, 0)",
                    [&out.request.updates[0].data],
                )
                .unwrap();
            self.phone.ack_push(out, None).unwrap();
        }

        /// How many tasks someone new to the log ends up with.
        fn tasks(&self) -> usize {
            let fresh = not_core::Store::open_in_memory().unwrap();
            self.server.catch_up(&fresh).unwrap();
            fresh.all_tasks().unwrap().len()
        }
    }

    impl Drop for Beside {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn add(store: &not_core::Store, title: &str) {
        let day = not_core::date::Date::parse("2026-11-16").unwrap();
        store.add_task(not_core::INBOX, title, day).unwrap();
    }

    #[test]
    fn a_push_during_the_command_stays_in_the_log() {
        let b = Beside::new("push");
        b.push("one");
        b.push("two");
        let (snapshot, upto) = b.command.fold_log().unwrap().unwrap();
        b.push("three");
        assert!(matches!(
            b.command.replace_log(&snapshot, upto).unwrap(),
            Replaced::Done(Compacted { rows: 2, seq: 2, .. })
        ));
        assert_eq!(b.server.head().unwrap(), 3);
        assert_eq!(b.tasks(), 3);
    }

    #[test]
    fn a_compaction_by_the_server_during_the_command_wins() {
        let b = Beside::new("compaction");
        b.push("one");
        b.push("two");
        let (snapshot, upto) = b.command.fold_log().unwrap().unwrap();
        b.push("three");
        b.server.compact().unwrap().unwrap();
        // Everything the command read is in a row it hasn't: nothing left for it to replace.
        assert!(matches!(
            b.command.replace_log(&snapshot, upto).unwrap(),
            Replaced::Nothing
        ));
        assert_eq!(b.tasks(), 3);
    }

    #[test]
    fn a_snapshot_never_replaces_a_row_with_changes_it_lacks() {
        let b = Beside::new("lacks");
        b.push("one");
        b.push("two");
        // The server is about to compact, with a web edit it hasn't logged yet in its snapshot…
        let replica = b.server.replica(true).unwrap();
        add(&replica, "from the web");
        let cursor = replica.pull_cursor().unwrap();
        // …as the command reads the log, with one more push.
        b.push("three");
        let (snapshot, upto) = b.command.fold_log().unwrap().unwrap();
        assert!(matches!(
            b.server
                .replace_log(&replica.snapshot().unwrap(), cursor)
                .unwrap(),
            Replaced::Done(_)
        ));
        assert!(matches!(
            b.command.replace_log(&snapshot, upto).unwrap(),
            Replaced::Lacks(2)
        ));
        assert_eq!(b.tasks(), 4, "left as it was");
        // Starting over from the log as it is now works.
        assert_eq!(b.command.compact().unwrap().map(|c| c.rows), Some(2));
        assert_eq!(b.tasks(), 4);
    }
}
