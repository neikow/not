//! Transport-agnostic sync state on [`Store`], plus an HTTP client behind the `net` feature.

use std::fmt;

use loro::{ExportMode, LoroDoc, VersionVector};
use not_protocol::{DocUpdate, LogPosition, LoggedUpdate, PullQuery, PullResponse, PushRequest, Seq};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::store::{ChangeOrigin, Inner, SERVER_VV_KEY, WORKSPACE, new_doc};
use crate::{Error, Result, Store, storage};

const PULL_SEQ_KEY: &str = "pull_seq";
/// The last [`LogPosition`] a server answered with, as JSON.
const LOG_SEEN_KEY: &str = "log_seen";
const CREDENTIALS_KEY: &str = "sync_credentials";

/// What a paired device needs to reach its server. Stored in the local database next to the replica
/// it belongs to, so wiping the database also unpairs (see `docs/adr/0006-device-pairing.md`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub server_url: String,
    pub token: String,
    /// Server-assigned id, as listed by `GET /devices`.
    pub device_id: i64,
    pub device_name: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("server_url", &self.server_url)
            .field("token", &"<redacted>")
            .field("device_id", &self.device_id)
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// Which of the times the store started over with its server a request belongs to. Two sync rounds
/// can run at once (Android's worker and [`LiveSync`]), so an answer may arrive after the other
/// round made the store forget what the server has: it must not bring any of that back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncRound(u64);

/// What to ask the server for next. Pass `round` back to [`Store::apply_pull_in`].
#[derive(Debug)]
pub struct NextPull {
    pub query: PullQuery,
    pub round: SyncRound,
}

/// Updates ready to push. Pass back to [`Store::ack_push`] once the server accepted them.
#[derive(Debug)]
pub struct Outgoing {
    pub request: PushRequest,
    pub round: SyncRound,
    version: VersionVector,
}

impl Store {
    pub fn credentials(&self) -> Result<Option<Credentials>> {
        let inner = self.lock();
        storage::kv_get(&inner.db, CREDENTIALS_KEY)?
            .map(|json| serde_json::from_slice(&json).map_err(|e| Error::Invalid(e.to_string())))
            .transpose()
    }

    /// Saves credentials from a new pairing and forgets what the previous server had: it may be a
    /// different or reset server, so the next sync pushes all history and pulls from the start.
    /// Re-sending ops a server already has is harmless. Stop any [`LiveSync`] on this store first.
    pub fn set_credentials(&self, credentials: &Credentials) -> Result<()> {
        let json = serde_json::to_vec(credentials).map_err(|e| Error::Invalid(e.to_string()))?;
        let mut guard = self.lock();
        let inner = &mut *guard;
        let tx = inner.db.transaction()?;
        storage::kv_set(&tx, CREDENTIALS_KEY, &json)?;
        forget_server_state(&tx)?;
        tx.commit()?;
        inner.start_over();
        Ok(())
    }

    /// Starts over with a server that lost part of its log (ADR 0035): forgets the cursor and what
    /// the server had, images included, so the next sync pushes all history and pulls from the
    /// start. Does nothing, and returns false, if that happened since `round`.
    pub fn forget_server(&self, round: SyncRound) -> Result<bool> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        if inner.sync_round != round {
            return Ok(false);
        }
        let tx = inner.db.transaction()?;
        forget_server_state(&tx)?;
        tx.commit()?;
        inner.start_over();
        Ok(true)
    }

    pub fn clear_credentials(&self) -> Result<()> {
        storage::kv_delete(&self.lock().db, CREDENTIALS_KEY)
    }

    /// Everything the server doesn't have yet, or `None` when it is up to date.
    pub fn outgoing(&self) -> Result<Option<Outgoing>> {
        let inner = self.lock();
        let version = self.doc.oplog_vv();
        if covers(&inner.server_vv, &version) {
            return Ok(None);
        }
        let data = self.doc.export(ExportMode::updates(&inner.server_vv))?;
        Ok(Some(Outgoing {
            request: PushRequest {
                updates: vec![DocUpdate {
                    doc: WORKSPACE.into(),
                    data,
                }],
                log: last_seen(&inner)?,
            },
            round: inner.sync_round,
            version,
        }))
    }

    /// The server has `pushed`; `log` is where it said its log is.
    pub fn ack_push(&self, pushed: Outgoing, log: Option<&LogPosition>) -> Result<()> {
        let mut inner = self.lock();
        if !still_holds(&inner, pushed.round, log)? {
            return Ok(()); // Pushed again next time, which is harmless.
        }
        inner.server_vv.merge(&pushed.version);
        storage::kv_set(&inner.db, SERVER_VV_KEY, &inner.server_vv.encode())?;
        remember_position(&inner, log)
    }

    /// The next pull: everything after the cursor.
    pub fn next_pull(&self) -> Result<NextPull> {
        let inner = self.lock();
        let (run, seen) = last_seen(&inner)?.map_or((None, None), |p| (p.run, Some(p.seq)));
        Ok(NextPull {
            query: PullQuery {
                since: inner.pull_seq,
                limit: None,
                run,
                seen,
            },
            round: inner.sync_round,
        })
    }

    #[cfg_attr(not(feature = "net"), allow(dead_code))]
    pub(crate) fn sync_round(&self) -> SyncRound {
        self.lock().sync_round
    }

    /// How far into the server's log this store has pulled.
    pub fn pull_cursor(&self) -> Result<Seq> {
        Ok(self.lock().pull_seq)
    }

    /// [`Store::apply_pull_in`] for a caller nothing can have overtaken.
    pub fn apply_pull(&self, response: &PullResponse) -> Result<()> {
        let round = self.lock().sync_round;
        self.apply_pull_in(round, response)
    }

    /// Imports pulled updates, refreshes the read model and advances the cursor. An answer that was
    /// overtaken (see [`SyncRound`]) is still imported, but says nothing about what the server has.
    pub fn apply_pull_in(&self, round: SyncRound, response: &PullResponse) -> Result<()> {
        let mut inner = self.lock();
        let holds = still_holds(&inner, round, response.log.as_ref())?;
        let known = inner.server_vv.clone();
        let result = self.import_pulled(&mut inner, response);
        if !holds {
            inner.server_vv = known;
        }
        // Flush even after a failed import so whatever did apply is persisted and visible.
        let changed = self.flush(&mut inner)?;
        if result.is_ok() && holds {
            storage::kv_set(&inner.db, SERVER_VV_KEY, &inner.server_vv.encode())?;
            // A concurrent sync round (e.g. a background worker) may already have moved it further.
            if response.seq > inner.pull_seq {
                // Another process may have moved the stored one further, along with what it pulled.
                if response.seq > stored_cursor(&inner.db)? {
                    storage::kv_set(&inner.db, PULL_SEQ_KEY, &response.seq.to_le_bytes())?;
                }
                inner.pull_seq = response.seq;
            }
            remember_position(&inner, response.log.as_ref())?;
        }
        drop(inner);
        if changed {
            // A device on an older version may have made a list (ADR 0014).
            self.migrate_lists()?;
            self.notify(ChangeOrigin::Remote);
        }
        result
    }

    fn import_pulled(&self, inner: &mut Inner, response: &PullResponse) -> Result<()> {
        let mut waiting = Vec::new();
        for update in &response.updates {
            if update.doc != WORKSPACE {
                continue; // per-note docs are not implemented yet
            }
            let status = self.doc.import(&update.data)?;
            if let Some(pending) = status.pending {
                waiting.push((update.seq, pending));
            }
            // Ops that came from the server are by definition on the server: don't push them back.
            for (peer, &(start, end)) in status.success.iter() {
                let known = inner.server_vv.get(peer).copied().unwrap_or(0);
                if known >= start && end > known {
                    inner.server_vv.insert(*peer, end);
                }
            }
        }
        // A log put back from an older copy can have an update before the history it builds on,
        // which a device pushed again later (ADR 0035): by now Loro may have applied it.
        let have = self.doc.oplog_vv();
        for (seq, pending) in waiting {
            if pending
                .iter()
                .any(|(peer, &(_, end))| have.get(peer).copied().unwrap_or(0) < end)
            {
                // Never advance the cursor past ops Loro couldn't apply: they would be lost.
                return Err(Error::Invalid(format!(
                    "update {seq} depends on history this device doesn't have"
                )));
            }
        }
        Ok(())
    }
}

/// The workspace as one Loro snapshot, and which changes are in it.
#[derive(Debug)]
pub struct Snapshot {
    pub data: Vec<u8>,
    version: VersionVector,
}

impl Snapshot {
    pub(crate) fn of(doc: &LoroDoc) -> Result<Self> {
        Ok(Self {
            data: doc.export(ExportMode::Snapshot)?,
            version: doc.oplog_vv(),
        })
    }

    /// Folds workspace updates into a snapshot of them and nothing else (a [`Store`] could add
    /// changes of its own while migrating). Fails if one of them can't be applied.
    pub fn of_updates(updates: &[LoggedUpdate]) -> Result<Self> {
        let doc = new_doc();
        for update in updates {
            doc.import(&update.data)?;
        }
        let snapshot = Self::of(&doc)?;
        for update in updates {
            if !snapshot.holds(&update.data)? {
                return Err(Error::Invalid(format!(
                    "update {} depends on history that is missing",
                    update.seq
                )));
            }
        }
        Ok(snapshot)
    }

    /// Whether every change in `update` is in this snapshot too.
    pub fn holds(&self, update: &[u8]) -> Result<bool> {
        let meta = LoroDoc::decode_import_blob_meta(update, true)?;
        Ok(covers(&self.version, &meta.partial_end_vv))
    }
}

/// The cursor as last saved in the file.
pub(crate) fn stored_cursor(db: &Connection) -> Result<Seq> {
    Ok(storage::kv_get(db, PULL_SEQ_KEY)?
        .and_then(|b| b.try_into().ok().map(u64::from_le_bytes))
        .unwrap_or(0))
}

impl Inner {
    /// The in-memory half of [`forget_server_state`], once that is committed.
    fn start_over(&mut self) {
        self.server_vv = VersionVector::default();
        self.pull_seq = 0;
        self.sync_round.0 += 1;
    }
}

/// Drops everything the database says about the server's side. In a transaction, followed by
/// [`Inner::start_over`].
fn forget_server_state(db: &rusqlite::Connection) -> Result<()> {
    storage::kv_delete(db, SERVER_VV_KEY)?;
    storage::kv_delete(db, PULL_SEQ_KEY)?;
    storage::kv_delete(db, LOG_SEEN_KEY)?;
    db.execute("UPDATE blob SET uploaded = 0", [])?;
    Ok(())
}

fn stored_position(inner: &Inner) -> Result<Option<LogPosition>> {
    // Unreadable is like never having had one.
    Ok(storage::kv_get(&inner.db, LOG_SEEN_KEY)?.and_then(|json| serde_json::from_slice(&json).ok()))
}

/// The last place in the server's log this device knows of, `None` before its first sync.
fn last_seen(inner: &Inner) -> Result<Option<LogPosition>> {
    let cursor = inner.pull_seq;
    Ok(match stored_position(inner)? {
        // The cursor is only ahead if a server that doesn't tell its position ran for a while.
        Some(p) => Some(LogPosition {
            seq: p.seq.max(cursor),
            ..p
        }),
        None if cursor > 0 => Some(LogPosition {
            run: None,
            seq: cursor,
        }),
        None => None,
    })
}

/// Whether an answer still tells what the server has: not if the store started over since it was
/// asked for, nor if a later answer came in first.
fn still_holds(inner: &Inner, round: SyncRound, log: Option<&LogPosition>) -> Result<bool> {
    let overtaken = match (log, stored_position(inner)?) {
        (Some(log), Some(stored)) => log.seq < stored.seq,
        _ => false,
    };
    Ok(inner.sync_round == round && !overtaken)
}

fn remember_position(inner: &Inner, log: Option<&LogPosition>) -> Result<()> {
    let Some(log) = log else { return Ok(()) };
    if stored_position(inner)?.as_ref() == Some(log) {
        return Ok(());
    }
    let json = serde_json::to_vec(log).map_err(|e| Error::Invalid(e.to_string()))?;
    storage::kv_set(&inner.db, LOG_SEEN_KEY, &json)
}

/// True if `a` contains every op in `b`.
fn covers(a: &VersionVector, b: &VersionVector) -> bool {
    b.iter()
        .all(|(peer, &end)| a.get(peer).copied().unwrap_or(0) >= end)
}

#[cfg(feature = "net")]
pub use client::{LiveSync, SyncClient, SyncReport, SyncStatus};
#[cfg(feature = "net")]
pub use not_protocol::{DeviceInfo, PairingCode};

#[cfg(feature = "net")]
mod client {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use futures_util::{SinkExt, StreamExt};
    use not_protocol::{
        API_PREFIX, DeviceInfo, PairRequest, PairResponse, PairingCode, PullResponse, PushResponse,
    };
    use reqwest::StatusCode;
    use tokio::sync::Notify;
    use tokio::task::JoinHandle;
    use tokio_tungstenite::Connector;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::HeaderValue;

    use super::Credentials;
    use crate::{ChangeOrigin, Error, ListenerId, Result, Store};

    /// Coalesces bursts of local edits (typing, drag reorders) into one push.
    const PUSH_DEBOUNCE: Duration = Duration::from_millis(150);
    /// Safety net in case a poke is missed.
    const PERIODIC_SYNC: Duration = Duration::from_secs(60);
    const MAX_BACKOFF: Duration = Duration::from_secs(30);
    /// How long a picture that couldn't be sent waits before it goes again, doubling each time: sending
    /// every refused one each round would use up a phone's mobile data.
    const PICTURE_RETRY: Duration = Duration::from_secs(60);
    const MAX_PICTURE_RETRY: Duration = Duration::from_secs(60 * 60);
    /// A socket that stayed up this long resets the reconnect backoff.
    const STABLE_CONNECTION: Duration = Duration::from_secs(10);
    /// How long the server may take to answer on the socket. A phone that slept or changed networks can hold
    /// one that is gone without either side hearing of it, and would miss every poke.
    const SOCKET_ANSWER: Duration = Duration::from_secs(5);
    const SOCKET_CONNECT: Duration = Duration::from_secs(10);
    /// How often a quiet socket is asked.
    const SOCKET_CHECK: Duration = Duration::from_secs(30);

    #[derive(Debug, Default, Clone, PartialEq, Eq)]
    pub struct SyncReport {
        pub pushed: bool,
        pub pulled: usize,
        /// Images sent and fetched.
        pub images_up: usize,
        pub images_down: usize,
        /// Images the server doesn't have because sending them failed, now or in an earlier round.
        /// They're tried again later.
        pub images_unsent: usize,
        /// The first thing that went wrong with images this round; text sync is unaffected.
        pub image_error: Option<String>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum SyncStatus {
        Syncing,
        Synced {
            /// What to tell the user when pictures couldn't be sent. Everything else is in sync.
            picture_problem: Option<String>,
        },
        Offline(String),
        /// The server no longer accepts this device's token (revoked, or the server was reset).
        /// Sync pauses until the next local change or [`LiveSync::sync_now`]; pair again to fix.
        Unauthorized,
    }

    #[derive(Clone)]
    pub struct SyncClient {
        http: reqwest::Client,
        tls: Arc<rustls::ClientConfig>,
        base: String,
        token: String,
        unsent: Arc<Mutex<HashMap<String, Unsent>>>,
    }

    /// An image that couldn't be sent.
    struct Unsent {
        reason: String,
        wait: Duration,
        retry_at: Instant,
    }

    const NEEDS_SERVER: &str =
        "Opening an issue needs your server, which can't be reached. Nothing was sent.";

    impl SyncClient {
        pub fn new(base_url: &str, token: &str) -> Self {
            let tls = Arc::new(tls_config());
            let http = reqwest::Client::builder()
                .tls_backend_preconfigured((*tls).clone())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(60))
                .build()
                .expect("static HTTP client config is valid");
            Self {
                http,
                tls,
                base: format!("{}{API_PREFIX}", base_url.trim_end_matches('/')),
                token: token.to_owned(),
                unsent: Arc::default(),
            }
        }

        pub fn from_credentials(credentials: &Credentials) -> Self {
            Self::new(&credentials.server_url, &credentials.token)
        }

        /// Trades a pairing code (from `not-server pair` or another device) for credentials.
        /// Doesn't touch any store: save them with [`Store::set_credentials`].
        pub async fn pair(server_url: &str, code: &str, device_name: &str) -> Result<Credentials> {
            let server_url = server_url.trim().trim_end_matches('/');
            if !(server_url.starts_with("https://") || server_url.starts_with("http://")) {
                return Err(Error::Invalid(
                    "server URL must start with https:// or http://".into(),
                ));
            }
            let client = Self::new(server_url, "");
            let response = client
                .http
                .post(format!("{}/pair", client.base))
                .json(&PairRequest {
                    code: code.to_owned(),
                    name: device_name.to_owned(),
                })
                .send()
                .await?;
            if response.status() == StatusCode::UNAUTHORIZED {
                return Err(Error::Invalid("pairing code is wrong, used or expired".into()));
            }
            let paired: PairResponse = checked(response)?.json().await?;
            Ok(Credentials {
                server_url: server_url.to_owned(),
                token: paired.token,
                device_id: paired.device.id,
                device_name: paired.device.name,
            })
        }

        /// A one-time code for pairing another device with this server.
        pub async fn create_pairing_code(&self) -> Result<PairingCode> {
            let response = self
                .http
                .post(format!("{}/pairings", self.base))
                .bearer_auth(&self.token)
                .send()
                .await?;
            Ok(checked(response)?.json().await?)
        }

        /// Makes a token for an AI agent, which becomes a device called `name` (ADR 0034).
        pub async fn add_agent(&self, name: &str) -> Result<PairResponse> {
            let response = self
                .http
                .post(format!("{}/agents", self.base))
                .bearer_auth(&self.token)
                .json(&not_protocol::AddAgent {
                    name: name.to_owned(),
                })
                .send()
                .await?;
            // Apps update by themselves, servers by hand: an older one doesn't know agents.
            if response.status() == StatusCode::NOT_FOUND {
                return Err(Error::Invalid(
                    "Your sync server is too old for AI agents. Update it, then try again.".into(),
                ));
            }
            Ok(checked(response)?.json().await?)
        }

        pub async fn devices(&self) -> Result<Vec<DeviceInfo>> {
            let response = self
                .http
                .get(format!("{}/devices", self.base))
                .bearer_auth(&self.token)
                .send()
                .await?;
            Ok(checked(response)?.json().await?)
        }

        /// Unpairs a device (possibly this one); its token stops working immediately.
        pub async fn revoke(&self, device_id: i64) -> Result<()> {
            let response = self
                .http
                .delete(format!("{}/devices/{device_id}", self.base))
                .bearer_auth(&self.token)
                .send()
                .await?;
            if response.status() == StatusCode::NOT_FOUND {
                return Err(Error::NotFound(format!("device {device_id}")));
            }
            checked(response)?;
            Ok(())
        }

        /// Links that show a list in a browser; see [`not_protocol::ShareInfo`].
        pub async fn shares(&self) -> Result<Vec<not_protocol::ShareInfo>> {
            let response = self
                .http
                .get(format!("{}/shares", self.base))
                .bearer_auth(&self.token)
                .send()
                .await?;
            Ok(checked(response)?.json().await?)
        }

        pub async fn create_share(&self, list_id: &str, can_edit: bool) -> Result<not_protocol::ShareInfo> {
            let response = self
                .http
                .post(format!("{}/shares", self.base))
                .bearer_auth(&self.token)
                .json(&not_protocol::CreateShare {
                    list_id: list_id.to_owned(),
                    can_edit,
                })
                .send()
                .await?;
            Ok(checked(response)?.json().await?)
        }

        /// Who is signed in to GitHub on the server, and where issues can be opened.
        pub async fn github(&self) -> Result<not_protocol::GithubStatus> {
            let request = self.http.get(format!("{}/github", self.base));
            let response = request.bearer_auth(&self.token).send().await;
            let response = response.map_err(|_| Error::Invalid(NEEDS_SERVER.into()))?;
            if response.status() == StatusCode::NOT_FOUND {
                return Err(Error::Invalid(
                    "Your server is too old to open issues: update it.".into(),
                ));
            }
            Ok(checked(response)?.json().await?)
        }

        /// GitHub as the owner set it up on the server.
        pub async fn github_settings(&self) -> Result<not_protocol::GithubSettings> {
            let request = self.http.get(format!("{}/github/settings", self.base));
            Ok(self.ask_github(request).await?.json().await?)
        }

        /// Has the server look at GitHub now.
        pub async fn check_github(&self) -> Result<not_protocol::GithubSettings> {
            let request = self.http.post(format!("{}/github/check", self.base));
            Ok(self.ask_github(request).await?.json().await?)
        }

        /// Where to sign in to GitHub, in any browser. Works once, for ten minutes.
        pub async fn connect_github(&self) -> Result<String> {
            let request = self.http.post(format!("{}/github/connect", self.base));
            let sign_in: not_protocol::GithubSignIn = self.ask_github(request).await?.json().await?;
            Ok(sign_in.url)
        }

        /// Forgets the GitHub account on the server. Returns whether GitHub confirmed it.
        pub async fn disconnect_github(&self) -> Result<bool> {
            let request = self.http.post(format!("{}/github/disconnect", self.base));
            let done: not_protocol::GithubDisconnected = self.ask_github(request).await?.json().await?;
            Ok(done.confirmed)
        }

        /// Whether every open issue of a repository comes in, or only the owner's.
        pub async fn choose_github_repo(&self, id: i64, all_issues: bool) -> Result<()> {
            let request = self.http.put(format!("{}/github/repos/{id}", self.base));
            let choice = not_protocol::ChooseGithubRepo { all_issues };
            self.ask_github(request.json(&choice)).await?;
            Ok(())
        }

        /// Gives the server a personal access token, for private repositories without the app. It isn't kept here.
        pub async fn set_github_token(&self, token: &str) -> Result<not_protocol::GithubSettings> {
            let request = self.http.put(format!("{}/github/token", self.base));
            let new = not_protocol::SetGithubToken {
                token: token.to_owned(),
            };
            Ok(self.ask_github(request.json(&new)).await?.json().await?)
        }

        /// Has the server forget the token.
        pub async fn remove_github_token(&self) -> Result<not_protocol::GithubSettings> {
            let request = self.http.delete(format!("{}/github/token", self.base));
            Ok(self.ask_github(request).await?.json().await?)
        }

        async fn ask_github(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
            let response = request.bearer_auth(&self.token).send().await;
            let response = response.map_err(|_| Error::Invalid("Your server can't be reached.".into()))?;
            match response.status() {
                StatusCode::NOT_FOUND => Err(Error::Invalid(
                    "Your server is too old to set up GitHub from here: update it.".into(),
                )),
                StatusCode::UNPROCESSABLE_ENTITY => Err(Error::Invalid(response.text().await?)),
                _ => checked(response),
            }
        }

        /// Opens an issue from a task and links them. Syncs first, as the server needs the task, and after,
        /// for the link. Can be tried again: it never opens a second one.
        pub async fn create_issue(
            &self,
            store: &Store,
            issue: &not_protocol::CreateIssue,
        ) -> Result<not_protocol::CreatedIssue> {
            self.sync(store).await.map_err(|e| match e {
                Error::Net(_) => Error::Invalid(NEEDS_SERVER.into()),
                e => e,
            })?;
            let request = self.http.post(format!("{}/github/issues", self.base));
            let response = request.bearer_auth(&self.token).json(issue).send().await;
            let lost = |_| {
                Error::Invalid(
                    "The server didn't answer, so the issue may be there or not. Trying again won't open a second one."
                        .into(),
                )
            };
            let response = response.map_err(lost)?;
            if response.status() == StatusCode::UNPROCESSABLE_ENTITY {
                return Err(Error::Invalid(response.text().await.map_err(lost)?));
            }
            let created = checked(response)?.json().await.map_err(lost)?;
            // The issue is there; its link also comes with the next round.
            let _ = self.sync(store).await;
            Ok(created)
        }

        /// The link stops working at once.
        pub async fn revoke_share(&self, id: i64) -> Result<()> {
            let response = self
                .http
                .delete(format!("{}/shares/{id}", self.base))
                .bearer_auth(&self.token)
                .send()
                .await?;
            if response.status() == StatusCode::NOT_FOUND {
                return Err(Error::NotFound(format!("share {id}")));
            }
            checked(response)?;
            Ok(())
        }

        /// One round: push local changes, then pull until caught up. If the server lost part of its
        /// log (ADR 0035), starts over with it first.
        pub async fn sync(&self, store: &Store) -> Result<SyncReport> {
            let mut report = SyncReport::default();
            // A store that just started over has nothing the server could find missing, so twice
            // is enough; the cap keeps a misbehaving server from getting all history in a loop.
            if !self.sync_docs(store, &mut report).await? && !self.sync_docs(store, &mut report).await? {
                return Err(Error::Invalid(
                    "the server keeps asking this device to start over".into(),
                ));
            }
            // After the text: a note shows up straight away, its images as they arrive.
            match self.sync_images(store, &mut report).await {
                Err(Error::Unauthorized) => return Err(Error::Unauthorized),
                Err(e) => report.image_error = Some(e.to_string()),
                Ok(()) => {}
            }
            Ok(report)
        }

        /// The text part of a round. False if the server's log isn't the one this device knew: the
        /// store has forgotten it, and the round has to run again.
        async fn sync_docs(&self, store: &Store, report: &mut SyncReport) -> Result<bool> {
            if let Some(outgoing) = store.outgoing()? {
                let response = self
                    .http
                    .post(format!("{}/push", self.base))
                    .bearer_auth(&self.token)
                    .json(&outgoing.request)
                    .send()
                    .await?;
                let pushed: PushResponse = checked(response)?.json().await?;
                if pushed.reset {
                    store.forget_server(outgoing.round)?;
                    return Ok(false);
                }
                store.ack_push(outgoing, pushed.log.as_ref())?;
                report.pushed = true;
            }
            loop {
                let next = store.next_pull()?;
                let response = self
                    .http
                    .get(format!("{}/pull", self.base))
                    .bearer_auth(&self.token)
                    .query(&next.query)
                    .send()
                    .await?;
                let pulled: PullResponse = checked(response)?.json().await?;
                if pulled.reset {
                    store.forget_server(next.round)?;
                    return Ok(false);
                }
                report.pulled += pulled.updates.len();
                store.apply_pull_in(next.round, &pulled)?;
                if !pulled.more {
                    return Ok(true);
                }
            }
        }

        /// Uploads images added here, then downloads the ones notes point at that aren't here. One that
        /// fails doesn't hold up the others.
        async fn sync_images(&self, store: &Store, report: &mut SyncReport) -> Result<()> {
            let round = store.sync_round();
            let waiting = store.images_to_upload()?;
            self.unsent().retain(|id, _| waiting.contains(id));
            for id in waiting {
                if self
                    .unsent()
                    .get(&id)
                    .is_some_and(|u| Instant::now() < u.retry_at)
                {
                    continue;
                }
                let Some(bytes) = store.image(&id)? else { continue };
                match self.upload_image(&id, bytes).await {
                    Ok(()) => {
                        self.unsent().remove(&id);
                        store.image_uploaded(round, &id)?;
                        report.images_up += 1;
                    }
                    Err(e) => {
                        let next = after_image_error(&e);
                        if next == AfterError::Fail {
                            return Err(e);
                        }
                        report.image_error.get_or_insert(e.to_string());
                        if next != AfterError::Unreachable {
                            self.keep_for_later(id, e.to_string());
                        }
                        if next != AfterError::Others {
                            break;
                        }
                    }
                }
            }
            report.images_unsent = self.unsent().len();
            for id in store.missing_images()? {
                let downloaded = match self.download_image(&id).await {
                    Ok(Some(bytes)) => store.image_downloaded(round, &id, &bytes).map(|()| 1),
                    // Not uploaded yet by the device that added it: next round.
                    Ok(None) => Ok(0),
                    Err(e) => Err(e),
                };
                match downloaded {
                    Ok(n) => report.images_down += n,
                    Err(e) => {
                        let next = after_image_error(&e);
                        if next == AfterError::Fail {
                            return Err(e);
                        }
                        report.image_error.get_or_insert(e.to_string());
                        if next != AfterError::Others {
                            break;
                        }
                    }
                }
            }
            Ok(())
        }

        async fn upload_image(&self, id: &str, bytes: Vec<u8>) -> Result<()> {
            let response = self
                .http
                .put(format!("{}/blobs/{id}", self.base))
                .bearer_auth(&self.token)
                .header(reqwest::header::CONTENT_TYPE, not_protocol::image_mime(id))
                .body(bytes)
                .send()
                .await?;
            checked(response).map(drop)
        }

        /// `None` if the server doesn't have it.
        async fn download_image(&self, id: &str) -> Result<Option<Vec<u8>>> {
            let response = self
                .http
                .get(format!("{}/blobs/{id}", self.base))
                .bearer_auth(&self.token)
                .send()
                .await?;
            if response.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            Ok(Some(checked(response)?.bytes().await?.into()))
        }

        fn unsent(&self) -> std::sync::MutexGuard<'_, HashMap<String, Unsent>> {
            self.unsent.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn keep_for_later(&self, id: String, reason: String) {
            let mut unsent = self.unsent();
            let wait = unsent
                .get(&id)
                .map_or(PICTURE_RETRY, |u| (u.wait * 2).min(MAX_PICTURE_RETRY));
            let retry_at = Instant::now() + wait;
            unsent.insert(
                id,
                Unsent {
                    reason,
                    wait,
                    retry_at,
                },
            );
        }

        /// What the apps say about images that couldn't be sent.
        fn picture_problem(&self) -> Option<String> {
            let unsent = self.unsent();
            let reason = &unsent.values().min_by_key(|u| u.retry_at)?.reason;
            // The innermost cause; what's around it is the request.
            let reason = reason.rsplit(": ").next().unwrap_or(reason);
            Some(match unsent.len() {
                1 => {
                    format!("1 picture couldn't be sent ({reason}). It stays here and is tried again later.")
                }
                n => format!(
                    "{n} pictures couldn't be sent ({reason}). They stay here and are tried again later."
                ),
            })
        }

        /// Holds the poke socket open, calling `on_poke` per message, until it closes or fails.
        async fn watch_pokes(&self, check: &Notify, on_poke: impl Fn()) -> Result<()> {
            // http → ws, https → wss
            let url = format!("{}/ws", self.base).replacen("http", "ws", 1);
            let mut request = url.into_client_request().map_err(ws_error)?;
            let auth = HeaderValue::from_str(&format!("Bearer {}", self.token))
                .map_err(|e| Error::Invalid(e.to_string()))?;
            request.headers_mut().insert("authorization", auth);
            let connector = Connector::Rustls(self.tls.clone());
            let connect =
                tokio_tungstenite::connect_async_tls_with_config(request, None, true, Some(connector));
            let (mut socket, _) = tokio::time::timeout(SOCKET_CONNECT, connect)
                .await
                .map_err(ws_error)?
                .map_err(ws_error)?;
            let mut asked = false;
            loop {
                let quiet = if asked { SOCKET_ANSWER } else { SOCKET_CHECK };
                tokio::select! {
                    message = socket.next() => {
                        match message {
                            Some(message) => match message.map_err(ws_error)? {
                                Message::Text(_) => on_poke(),
                                Message::Close(_) => return Ok(()),
                                _ => {}
                            },
                            None => return Ok(()),
                        }
                        // Whatever came, the server is there.
                        asked = false;
                        continue;
                    }
                    () = check.notified(), if !asked => {}
                    () = tokio::time::sleep(quiet) => {
                        if asked {
                            return Err(ws_error("the server went silent"));
                        }
                    }
                }
                socket
                    .send(Message::Ping(Vec::new().into()))
                    .await
                    .map_err(ws_error)?;
                asked = true;
            }
        }
    }

    /// Background sync for one store: pushes local edits (debounced), pulls when the server pokes (and
    /// checks with each edit that it still can),
    /// re-syncs periodically and retries with backoff while offline. Stops when dropped.
    pub struct LiveSync {
        store: Arc<Store>,
        trigger: Arc<Notify>,
        /// Whether the socket still works is worth knowing now.
        check: Arc<Notify>,
        listener: ListenerId,
        tasks: [JoinHandle<()>; 2],
    }

    impl LiveSync {
        pub fn start(
            runtime: &tokio::runtime::Handle,
            store: Arc<Store>,
            client: SyncClient,
            on_status: impl Fn(SyncStatus) + Send + Sync + 'static,
        ) -> Self {
            let trigger = Arc::new(Notify::new());
            let check = Arc::new(Notify::new());
            let listener = store.add_listener({
                let (trigger, check) = (trigger.clone(), check.clone());
                move |origin| {
                    if origin == ChangeOrigin::Local {
                        trigger.notify_one();
                        check.notify_one();
                    }
                }
            });

            let pokes = runtime.spawn({
                let client = client.clone();
                let (trigger, check) = (trigger.clone(), check.clone());
                async move {
                    let mut backoff = Backoff::default();
                    loop {
                        let started = Instant::now();
                        // The server sends its head right after connecting, which triggers a catch-up sync.
                        let _ = client.watch_pokes(&check, || trigger.notify_one()).await;
                        if started.elapsed() > STABLE_CONNECTION {
                            backoff.reset();
                        }
                        tokio::select! {
                            () = tokio::time::sleep(backoff.next()) => {}
                            () = check.notified() => {}
                        }
                    }
                }
            });

            let syncer = runtime.spawn({
                let store = store.clone();
                let trigger = trigger.clone();
                async move {
                    let mut backoff = Backoff::default();
                    loop {
                        on_status(SyncStatus::Syncing);
                        let wait = match client.sync(&store).await {
                            Ok(_) => {
                                backoff.reset();
                                on_status(SyncStatus::Synced {
                                    picture_problem: client.picture_problem(),
                                });
                                Some(PERIODIC_SYNC)
                            }
                            // Retrying on a timer won't help; only re-pairing will.
                            Err(Error::Unauthorized) => {
                                on_status(SyncStatus::Unauthorized);
                                None
                            }
                            Err(e) => {
                                on_status(SyncStatus::Offline(e.to_string()));
                                Some(backoff.next())
                            }
                        };
                        let timer = async {
                            match wait {
                                Some(wait) => tokio::time::sleep(wait).await,
                                None => std::future::pending().await,
                            }
                        };
                        tokio::select! {
                            _ = trigger.notified() => tokio::time::sleep(PUSH_DEBOUNCE).await,
                            _ = timer => {}
                        }
                    }
                }
            });

            Self {
                store,
                trigger,
                check,
                listener,
                tasks: [pokes, syncer],
            }
        }

        /// Sync as soon as possible, e.g. when the app returns to the foreground.
        pub fn sync_now(&self) {
            self.trigger.notify_one();
            self.check.notify_one();
        }
    }

    impl Drop for LiveSync {
        fn drop(&mut self) {
            self.store.remove_listener(self.listener);
            for task in &self.tasks {
                task.abort();
            }
        }
    }

    #[derive(Default)]
    struct Backoff(Duration);

    impl Backoff {
        fn next(&mut self) -> Duration {
            self.0 = (self.0 * 2).clamp(Duration::from_secs(1), MAX_BACKOFF);
            self.0
        }

        fn reset(&mut self) {
            self.0 = Duration::ZERO;
        }
    }

    /// rustls with ring and Mozilla's root store: no platform verifier, so no JNI setup on Android
    /// and no aws-lc cross-compilation. Servers need a publicly trusted certificate.
    // rustls 0.23.48 deprecates ring's provider only for having no post-quantum key exchange.
    #[allow(deprecated)]
    fn tls_config() -> rustls::ClientConfig {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("ring supports the default protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth()
    }

    fn checked(response: reqwest::Response) -> Result<reqwest::Response> {
        match response.status() {
            s if s.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED => Err(Error::Unauthorized),
            s => Err(Error::Status(s.as_u16())),
        }
    }

    /// What to do after an image failed.
    #[derive(PartialEq, Eq)]
    enum AfterError {
        /// It's about this image: go on with the others.
        Others,
        /// It took too long: leave the rest for the next round, as text sync waits for this one.
        Later,
        /// No connection: nothing wrong with the image.
        Unreachable,
        /// It's not about images.
        Fail,
    }

    fn after_image_error(e: &Error) -> AfterError {
        match e {
            Error::Net(e) if e.is_connect() => AfterError::Unreachable,
            Error::Net(e) if e.is_timeout() => AfterError::Later,
            // A proxy may also cut off an upload it refuses, without an answer.
            Error::Net(_) | Error::Status(_) | Error::Invalid(_) => AfterError::Others,
            _ => AfterError::Fail,
        }
    }

    fn ws_error(e: impl std::fmt::Display) -> Error {
        Error::WebSocket(e.to_string())
    }
}
