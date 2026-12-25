//! The server as a GitHub App its owner registered (ADR 0038, `docs/github-app.md`): signing in to
//! GitHub as the owner, the repositories the app is installed on, and GitHub's webhook.
//!
//! Everything is asked as the owner, with their user access token. A webhook only says that something
//! changed: [`AppState::check_github`] then reads what's true now, as it also does on a timer. So a
//! delivery that is lost, repeated or late changes nothing.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use futures_util::FutureExt;
use not_core::{GithubIssue, GithubLink, IssueState};
use reqwest::Method;
use ring::hmac;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::{AppState, DeviceId, now_millis, random_token};

pub(crate) mod create;
pub(crate) mod settings;
pub(crate) mod token;

/// Webhooks bring changes within seconds; this catches those that never arrived, as GitHub doesn't
/// send a failed delivery again.
const CHECK_EVERY: Duration = Duration::from_secs(15 * 60);
/// One action on GitHub often sends several events.
const SETTLE: Duration = Duration::from_secs(2);
/// After a webhook's check, once more: the search that finds reviews may not know of a new one at once.
const CHECK_AGAIN: Duration = Duration::from_secs(60);
/// Reviews asked of the owner by name, not through a team, as `%40me` is whoever the token is for.
const REVIEWS: &str =
    "/search/issues?q=is%3Apull-request+is%3Aopen+draft%3Afalse+user-review-requested%3A%40me";
/// How long signing in to GitHub may take.
const SIGN_IN_TTL_MS: i64 = 10 * 60_000;
/// An access token this close to its end is renewed first.
const RENEW_BEFORE_MS: i64 = 5 * 60_000;
/// Errors for a wrong client secret, and (seen, not documented) for an unknown client ID.
const APP_REFUSED: [&str; 2] = ["incorrect_client_credentials", "Not Found"];
const PER_PAGE: usize = 100;
/// Stops a paging loop that never ends: 10,000 repositories.
const MAX_PAGES: usize = 100;

pub(crate) const SCHEMA: &str = "
    -- Whose GitHub this is: one row at most. Empty tokens: GitHub no longer accepts them, sign in again.
    CREATE TABLE IF NOT EXISTS github_account (
        only          INTEGER PRIMARY KEY CHECK (only = 1),
        user_id       INTEGER NOT NULL,
        login         TEXT NOT NULL,
        access_token  TEXT NOT NULL,
        expires_at    INTEGER,           -- NULL: doesn't expire
        refresh_token TEXT NOT NULL
    );
    -- Where the app is installed and the owner has access.
    CREATE TABLE IF NOT EXISTS github_repo (
        id         INTEGER PRIMARY KEY,  -- GitHub's: a renamed repository keeps it
        name       TEXT NOT NULL,        -- owner/name
        private    INTEGER NOT NULL,
        all_issues INTEGER NOT NULL DEFAULT 0  -- 1: every open issue comes in, not only the owner's
    );
";

/// What the server needs to act as the owner's GitHub App.
#[derive(Clone)]
pub struct GithubConfig {
    pub client_id: String,
    pub client_secret: String,
    pub webhook_secret: String,
    /// Where browsers reach this server; GitHub sends them back to `<public_url>/github/callback`.
    pub public_url: String,
    pub web_url: String,
    pub api_url: String,
}

impl GithubConfig {
    /// From `var` (the environment): `None` when no GitHub variable is set, an error when some are
    /// missing. Empty ones count as not set, as Compose passes them.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let get = |name: &str| var(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let names = [
            "NOT_GITHUB_CLIENT_ID",
            "NOT_GITHUB_CLIENT_SECRET",
            "NOT_GITHUB_WEBHOOK_SECRET",
        ];
        if names.iter().all(|n| get(n).is_none()) {
            return Ok(None);
        }
        let need = |name: &str| get(name).ok_or_else(|| format!("{name} must be set to connect GitHub"));
        Ok(Some(Self {
            client_id: need(names[0])?,
            client_secret: need(names[1])?,
            webhook_secret: need(names[2])?,
            public_url: need("NOT_PUBLIC_URL")?.trim_end_matches('/').to_owned(),
            web_url: "https://github.com".into(),
            api_url: "https://api.github.com".into(),
        }))
    }
}

pub(crate) struct Github {
    config: GithubConfig,
    http: reqwest::Client,
    wake: Notify,
    /// Held while talking to GitHub for the account: a refresh token works once, and a check must not
    /// write what it found after a disconnect.
    turn: tokio::sync::Mutex<()>,
    sign_ins: Mutex<HashMap<String, SignIn>>,
    last_check: Mutex<Option<LastCheck>>,
    /// Tasks whose issue couldn't be opened since the last check: not tried again at every sync.
    waiting: Mutex<HashSet<String>>,
    /// As of the last check, to put right what an app that doesn't know about links changes.
    issues: Mutex<Vec<GithubIssue>>,
    /// Only used by who holds the turn.
    public: tokio::sync::Mutex<Public>,
    /// Only changed by who holds the turn.
    by_token: Mutex<token::ByToken>,
}

/// A browser sent to GitHub to sign in, by the `state` it has to come back with.
struct SignIn {
    device: DeviceId,
    started_in: StartedIn,
    /// PKCE: proves that whoever trades the code is who asked for it.
    verifier: String,
    until: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartedIn {
    /// The web pages: the same browser has to come back.
    Browser,
    /// An app, which opens a browser that isn't signed in here.
    App,
}

#[derive(Clone)]
pub(crate) struct LastCheck {
    pub at: i64,
    /// What went wrong, for the owner.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRepo {
    pub id: i64,
    pub name: String,
    pub private: bool,
    pub all_issues: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubAccount {
    pub login: String,
    /// GitHub no longer accepts the tokens: the owner has to sign in again.
    pub signed_out: bool,
}

#[derive(Debug)]
pub(crate) enum GithubError {
    /// Nobody is signed in, or GitHub no longer accepts it.
    SignedOut,
    Answer(StatusCode),
    /// An error GitHub names, e.g. `bad_verification_code`.
    Named(String),
    Net(reqwest::Error),
    Storage(rusqlite::Error),
}

impl fmt::Display for GithubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignedOut => f.write_str("not signed in to GitHub"),
            Self::Answer(status) => write!(f, "GitHub answered {}", status.as_u16()),
            Self::Named(name) => write!(f, "GitHub answered {name}"),
            // Without the address: it can hold a code.
            Self::Net(e) if e.is_timeout() => f.write_str("GitHub took too long to answer"),
            Self::Net(e) if e.is_decode() => f.write_str("GitHub's answer couldn't be read"),
            Self::Net(_) => f.write_str("couldn't reach GitHub"),
            Self::Storage(e) => write!(f, "storage: {e}"),
        }
    }
}

impl From<reqwest::Error> for GithubError {
    fn from(e: reqwest::Error) -> Self {
        Self::Net(e)
    }
}

impl From<rusqlite::Error> for GithubError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Storage(e)
    }
}

type Result<T, E = GithubError> = std::result::Result<T, E>;

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    /// Seconds; absent if it doesn't expire.
    expires_in: Option<i64>,
    #[serde(default)]
    refresh_token: String,
}

/// A refused code or token is told by the `error`: the status isn't documented.
#[derive(Deserialize)]
#[serde(untagged)]
enum TokenAnswer {
    Tokens(Tokens),
    Refused { error: String },
}

#[derive(Deserialize)]
struct User {
    id: i64,
    login: String,
}

#[derive(Deserialize)]
struct Installations {
    installations: Vec<Installation>,
}

#[derive(Deserialize)]
struct Installation {
    id: i64,
}

#[derive(Deserialize)]
struct Repositories {
    repositories: Vec<Repository>,
}

#[derive(Clone, Deserialize)]
struct Repository {
    id: i64,
    full_name: String,
    private: bool,
}

#[derive(Deserialize)]
struct Issue {
    number: u64,
    title: String,
    body: Option<String>,
    state: String,
    html_url: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    assignees: Vec<User>,
    /// GitHub lists pull requests as issues too, with this.
    pull_request: Option<serde::de::IgnoredAny>,
    /// Only when listed across repositories.
    repository: Option<Repository>,
}

/// An issue or pull request a search found.
#[derive(Deserialize)]
struct Hit {
    number: u64,
    /// `…/repos/owner/name`: a search doesn't say more about the repository.
    repository_url: String,
    #[serde(default)]
    updated_at: String,
}

impl Hit {
    /// Its repository, as `owner/name`.
    fn repo(&self) -> &str {
        self.repository_url
            .split_once("/repos/")
            .map_or("", |(_, name)| name)
    }
}

#[derive(Deserialize)]
struct Hits {
    items: Vec<Hit>,
}

#[derive(Deserialize)]
struct Pull {
    #[serde(flatten)]
    issue: Issue,
    #[serde(default)]
    draft: bool,
    /// Those asked by name who haven't reviewed since.
    #[serde(default)]
    requested_reviewers: Vec<User>,
}

impl Pull {
    fn waits_for(&self, me: i64) -> bool {
        self.issue.state == "open" && !self.draft && self.requested_reviewers.iter().any(|r| r.id == me)
    }
}

impl Issue {
    fn into_core(self, repo: &Repository, state: IssueState) -> GithubIssue {
        GithubIssue {
            repo_id: repo.id,
            repo: repo.full_name.clone(),
            number: self.number,
            title: self.title,
            url: self.html_url,
            state,
        }
    }
}

/// What was read in public repositories without the app. That is done without signing in, as the app's
/// token isn't for them, and GitHub then answers 60 times an hour: nothing is read twice unless it changed.
#[derive(Default)]
struct Public {
    /// By the name asked for; `None`: private or gone.
    repos: HashMap<String, Option<Repository>>,
    /// By repository and number, with the `updated_at` the search had for it.
    read: HashMap<(String, u64), (String, Option<GithubIssue>)>,
    /// As of the last look.
    issues: Vec<GithubIssue>,
}

/// What a check reads.
struct Found {
    repos: Vec<Repository>,
    issues: Vec<GithubIssue>,
}

impl Github {
    fn new(config: GithubConfig) -> Self {
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(tls_config())
            .user_agent("not-server")
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("static HTTP client config is valid");
        Self {
            config,
            http,
            wake: Notify::new(),
            turn: tokio::sync::Mutex::default(),
            sign_ins: Mutex::default(),
            last_check: Mutex::default(),
            waiting: Mutex::default(),
            issues: Mutex::default(),
            public: tokio::sync::Mutex::default(),
            by_token: Mutex::default(),
        }
    }

    pub fn last_check(&self) -> Option<LastCheck> {
        self.last_check.lock().unwrap().clone()
    }

    fn callback(&self) -> String {
        format!("{}/github/callback", self.config.public_url)
    }

    /// Where to send `device`'s browser to sign in to GitHub.
    pub fn sign_in_url(&self, device: DeviceId, started_in: StartedIn) -> String {
        let (state, verifier) = (random_token(), random_token());
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let url = reqwest::Url::parse_with_params(
            &format!("{}/login/oauth/authorize", self.config.web_url),
            [
                ("client_id", self.config.client_id.as_str()),
                ("redirect_uri", &self.callback()),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ],
        )
        .expect("GitHub's address is valid");
        let now = now_millis();
        let mut sign_ins = self.sign_ins.lock().unwrap();
        sign_ins.retain(|_, s| s.until > now);
        sign_ins.insert(
            state,
            SignIn {
                device,
                started_in,
                verifier,
                until: now + SIGN_IN_TTL_MS,
            },
        );
        url.into()
    }

    /// The verifier of the sign-in the browser of `device` started with this `state`. Works once.
    pub fn take_sign_in(&self, state: &str, device: DeviceId) -> Option<String> {
        self.take(state, |s| {
            s.started_in == StartedIn::Browser && s.device == device
        })
        .map(|s| s.verifier)
    }

    /// The verifier of the sign-in an app started with this `state`, and on which device. Works once.
    /// Whoever comes back with it needs no session: only a paired device can have asked for it.
    pub fn take_app_sign_in(&self, state: &str) -> Option<(DeviceId, String)> {
        self.take(state, |s| s.started_in == StartedIn::App)
            .map(|s| (s.device, s.verifier))
    }

    fn take(&self, state: &str, is_theirs: impl Fn(&SignIn) -> bool) -> Option<SignIn> {
        let mut sign_ins = self.sign_ins.lock().unwrap();
        let found = sign_ins
            .get(state)
            .is_some_and(|s| is_theirs(s) && s.until > now_millis());
        found.then(|| sign_ins.remove(state)).flatten()
    }

    async fn tokens(&self, form: &[(&str, &str)]) -> Result<Tokens> {
        let mut fields = vec![
            ("client_id", self.config.client_id.as_str()),
            ("client_secret", self.config.client_secret.as_str()),
        ];
        fields.extend_from_slice(form);
        let answer = self
            .http
            .post(format!("{}/login/oauth/access_token", self.config.web_url))
            .header("accept", "application/json")
            .form(&fields)
            .send()
            .await?;
        let status = answer.status();
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(GithubError::Answer(status));
        }
        match answer.json().await {
            Ok(TokenAnswer::Tokens(tokens)) => Ok(tokens),
            Ok(TokenAnswer::Refused { error }) => Err(GithubError::Named(error)),
            Err(_) if !status.is_success() => Err(GithubError::Answer(status)),
            Err(e) => Err(e.into()),
        }
    }

    async fn get<T: DeserializeOwned>(&self, token: impl Into<Option<&str>>, path: &str) -> Result<T> {
        let mut request = self.request(Method::GET, path);
        if let Some(token) = token.into() {
            request = request.bearer_auth(token);
        }
        let answer = request.send().await?;
        match answer.status() {
            StatusCode::UNAUTHORIZED => Err(GithubError::SignedOut),
            s if s.is_success() => Ok(answer.json().await?),
            s => Err(GithubError::Answer(s)),
        }
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.config.api_url))
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2026-03-10")
    }

    /// Every page of a list.
    async fn list<T: DeserializeOwned, R>(
        &self,
        token: impl Into<Option<&str>>,
        path: &str,
        rows: impl Fn(T) -> Vec<R>,
    ) -> Result<Vec<R>> {
        let token = token.into();
        let join = if path.contains('?') { '&' } else { '?' };
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let path = format!("{path}{join}per_page={PER_PAGE}&page={page}");
            let found = rows(self.get(token, &path).await?);
            let last = found.len() < PER_PAGE;
            all.extend(found);
            if last {
                break;
            }
        }
        Ok(all)
    }

    /// Every repository the app is installed on that the owner can see.
    async fn repos(&self, token: &str) -> Result<Vec<Repository>> {
        let installations = self
            .list(token, "/user/installations", |i: Installations| i.installations)
            .await?;
        let mut repos = Vec::new();
        for Installation { id } in installations {
            let path = format!("/user/installations/{id}/repositories");
            let found = self.list(token, &path, |r: Repositories| r.repositories).await;
            // Uninstalled since the list was read.
            repos.extend(gone_is_none(found)?.unwrap_or_default());
        }
        Ok(repos)
    }

    /// An issue or pull request as it is now; `None` when it's gone. It's wanted when it's for `me`, an
    /// issue also when `picked`.
    async fn look(
        &self,
        token: Option<&str>,
        repo: &Repository,
        number: u64,
        me: i64,
        picked: bool,
    ) -> Result<Option<GithubIssue>> {
        let path = format!("/repos/{}/issues/{number}", repo.full_name);
        let issue: Option<Issue> = gone_is_none(self.get(token, &path).await)?;
        let Some(issue) = issue else {
            return Ok(None);
        };
        if issue.pull_request.is_some() {
            // Reviewed, withdrawn, merged, closed or a draft again: nothing is left to do.
            let state = |pull: &Pull| match pull.waits_for(me) {
                true => IssueState::Wanted,
                false => IssueState::Closed,
            };
            let pull = self.pull(token, repo, number).await?;
            return Ok(pull.map(|p| {
                let state = state(&p);
                p.issue.into_core(repo, state)
            }));
        }
        let mine = picked || issue.assignees.iter().any(|a| a.id == me);
        let state = match (issue.state.as_str(), mine) {
            ("closed", _) => IssueState::Closed,
            (_, true) => IssueState::Wanted,
            (_, false) => IssueState::Unwanted,
        };
        // A transferred issue answers with its new number: it's still the one the task follows.
        Ok(Some(GithubIssue {
            number,
            ..issue.into_core(repo, state)
        }))
    }

    /// `None` when it's gone.
    async fn pull(&self, token: Option<&str>, repo: &Repository, number: u64) -> Result<Option<Pull>> {
        let path = format!("/repos/{}/pulls/{number}", repo.full_name);
        gone_is_none(self.get(token, &path).await)
    }

    /// The repositories, and the issues that are or were tasks: open ones assigned to `me`, all open
    /// ones where `picked`, pull requests waiting for a review by `me`, and whatever became of `linked`
    /// ones that are none of these.
    async fn read(
        &self,
        token: &str,
        me: i64,
        picked: &HashSet<i64>,
        linked: &[GithubLink],
    ) -> Result<Found> {
        let repos = self.repos(token).await?;
        let by_id: HashMap<i64, &Repository> = repos.iter().map(|r| (r.id, r)).collect();
        let mut open: Vec<(&Repository, Issue)> = Vec::new();
        let assigned = self
            .list(token, "/issues?filter=assigned&state=open", |i: Vec<Issue>| i)
            .await?;
        for issue in assigned {
            // GitHub may list more than where the app is installed.
            if let Some(repo) = issue.repository.as_ref().and_then(|r| by_id.get(&r.id)) {
                open.push((repo, issue));
            }
        }
        for repo in repos.iter().filter(|r| picked.contains(&r.id)) {
            let path = format!("/repos/{}/issues?state=open", repo.full_name);
            let found = self.list(token, &path, |i: Vec<Issue>| i).await;
            // Gone, or its issues were turned off.
            let found = gone_is_none(found)?.unwrap_or_default();
            open.extend(found.into_iter().map(|issue| (repo, issue)));
        }
        open.retain(|(_, issue)| issue.pull_request.is_none());
        for hit in self.list(token, REVIEWS, |h: Hits| h.items).await? {
            let Some(repo) = repos.iter().find(|r| r.full_name == hit.repo()) else {
                continue;
            };
            // The search may be behind; the pull request itself isn't.
            if let Some(pull) = self.pull(Some(token), repo, hit.number).await?
                && pull.waits_for(me)
            {
                open.push((repo, pull.issue));
            }
        }
        open.sort_by(|(_, a), (_, b)| b.created_at.cmp(&a.created_at));
        let mut seen = HashSet::new();
        open.retain(|(repo, issue)| seen.insert((repo.id, issue.number)));
        let mut issues: Vec<GithubIssue> = open
            .into_iter()
            .map(|(repo, issue)| issue.into_core(repo, IssueState::Wanted))
            .collect();

        for GithubLink { repo_id, number, .. } in linked {
            if seen.contains(&(*repo_id, *number)) {
                continue;
            }
            // Where the app isn't, `read_public` looks.
            let Some(repo) = by_id.get(repo_id) else {
                continue;
            };
            issues.extend(
                self.look(Some(token), repo, *number, me, picked.contains(repo_id))
                    .await?,
            );
        }
        Ok(Found { repos, issues })
    }

    async fn public_repo(&self, public: &mut Public, name: &str) -> Result<Option<Repository>> {
        if let Some(known) = public.repos.get(name) {
            return Ok(known.clone());
        }
        let repo: Option<Repository> = gone_is_none(self.get(None, &format!("/repos/{name}")).await)?;
        public.repos.insert(name.to_owned(), repo.clone());
        Ok(repo)
    }

    /// The issues assigned to the owner and reviews asked of them in public repositories without the
    /// app, and whatever became of `linked` ones there. When GitHub stops answering, what was read
    /// is kept for the next time.
    async fn read_public(
        &self,
        public: &mut Public,
        (me, login): (i64, &str),
        installed: &[Repository],
        linked: &[GithubLink],
    ) -> Result<()> {
        let has_app = |id: i64| installed.iter().any(|r| r.id == id);
        let mut hits = Vec::new();
        for query in [
            format!("is%3Aissue+is%3Aopen+assignee%3A{login}"),
            format!("is%3Apull-request+is%3Aopen+draft%3Afalse+user-review-requested%3A{login}"),
        ] {
            let path = format!("/search/issues?q={query}&sort=created&order=desc");
            hits.extend(self.list(None, &path, |h: Hits| h.items).await?);
        }
        hits.retain(|hit| !installed.iter().any(|r| r.full_name == hit.repo()));

        let mut issues = Vec::new();
        for hit in hits {
            let key = (hit.repo().to_owned(), hit.number);
            let known = public.read.get(&key).filter(|(at, _)| *at == hit.updated_at);
            let issue = match known {
                Some((_, issue)) => issue.clone(),
                None => {
                    let Some(repo) = self.public_repo(public, hit.repo()).await? else {
                        continue;
                    };
                    // The search may be behind; the issue itself isn't.
                    let issue = self.look(None, &repo, hit.number, me, false).await?;
                    public.read.insert(key, (hit.updated_at, issue.clone()));
                    issue
                }
            };
            issues.extend(issue.filter(|i| !has_app(i.repo_id)));
        }
        for link in linked {
            let found = |i: &GithubIssue| (i.repo_id, i.number) == (link.repo_id, link.number);
            if has_app(link.repo_id) || link.repo.is_empty() || issues.iter().any(found) {
                continue;
            }
            // Nothing is known about an issue that can't be read: its task stays as it was.
            let repo = self.public_repo(public, &link.repo).await?;
            if let Some(repo) = repo.filter(|r| r.id == link.repo_id) {
                issues.extend(self.look(None, &repo, link.number, me, false).await?);
            }
        }
        public.issues = issues;
        Ok(())
    }
}

/// `None` for what's no longer at GitHub, or no longer the owner's to see.
fn gone_is_none<T>(found: Result<T>) -> Result<Option<T>> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(GithubError::Answer(StatusCode::NOT_FOUND | StatusCode::GONE)) => Ok(None),
        Err(e) => Err(e),
    }
}

impl AppState {
    /// Lets the server act as the owner's GitHub App.
    #[must_use]
    pub fn with_github(mut self, config: GithubConfig) -> Self {
        self.github = Some(Arc::new(Github::new(config)));
        self
    }

    /// Checks GitHub at start, on a timer and when a webhook says so, and looks after linked tasks when
    /// a device changed something. Never ends when GitHub is set up.
    pub async fn follow_github(self) {
        let Some(github) = self.github.clone() else {
            return;
        };
        let mut pokes = self.pokes.subscribe();
        let mut again = false;
        let mut public_at = Instant::now();
        loop {
            // Webhooks don't tell of public repositories without the app, and those allow few requests.
            let public = Instant::now() >= public_at;
            if public {
                public_at = Instant::now() + CHECK_EVERY;
            }
            self.check(public).await;
            self.open_wanted(true).await;
            let next = Instant::now() + if again { CHECK_AGAIN } else { CHECK_EVERY };
            again = false;
            loop {
                tokio::select! {
                    () = tokio::time::sleep_until(next) => break,
                    () = github.wake.notified() => {
                        tokio::time::sleep(SETTLE).await;
                        // The check about to run covers what came in meanwhile.
                        let _ = github.wake.notified().now_or_never();
                        again = true;
                        break;
                    }
                    // Missed ones don't matter: it looks at all of them.
                    _ = pokes.recv() => {
                        {
                            let _turn = github.turn.lock().await;
                            self.follow_issues(&github);
                        }
                        self.open_wanted(false).await;
                    }
                }
            }
        }
    }

    /// Asks for a check soon.
    pub(crate) fn wake_github(&self) {
        if let Some(github) = &self.github {
            github.wake.notify_one();
        }
    }

    /// Brings the tasks in line with the issues as of the last check.
    fn follow_issues(&self, github: &Github) {
        let issues = github.issues.lock().unwrap().clone();
        if issues.is_empty() {
            return;
        }
        let Some(store) = self.replica(true) else {
            return;
        };
        if let Err(e) = store.follow_github(&issues) {
            tracing::error!(error = %e, "couldn't update the tasks from GitHub");
        }
        self.publish_replica();
    }

    /// Makes linked tasks normal ones: nobody follows their issues anymore.
    fn release_issues(&self, github: &Github) {
        github.issues.lock().unwrap().clear();
        let Some(store) = self.replica(true) else {
            return;
        };
        if let Err(e) = store.release_github() {
            tracing::error!(error = %e, "couldn't unlink the tasks from GitHub");
        }
        self.follow_repos(&[]);
    }

    /// Reads from GitHub what may have changed. Does nothing while nobody is signed in to it.
    pub async fn check_github(&self) {
        self.check(true).await;
        self.open_wanted(true).await;
    }

    /// Also in public repositories without the app when `public`.
    async fn check(&self, public: bool) {
        let Some(github) = &self.github else { return };
        let _turn = github.turn.lock().await;
        let error = match self.read_github(github, public).await {
            Ok(()) => None,
            Err(GithubError::SignedOut) => return,
            Err(e) => {
                tracing::warn!(error = %e, "couldn't check GitHub");
                Some(e.to_string())
            }
        };
        *github.last_check.lock().unwrap() = Some(LastCheck {
            at: now_millis(),
            error,
        });
    }

    async fn read_github(&self, github: &Github, public: bool) -> Result<()> {
        let token = self.github_token(github, false).await?;
        let (me, login): (i64, String) = {
            let db = self.db.lock().unwrap();
            db.query_row("SELECT user_id, login FROM github_account", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
        };
        let picked = self.github_repos()?.into_iter().filter(|r| r.all_issues);
        let picked: HashSet<i64> = picked.map(|r| r.id).collect();
        // Done ones aren't asked about: reopened, they are among the open ones again.
        let linked: Vec<GithubLink> = self
            .replica(true)
            .map(|store| store.github_links())
            .unwrap_or_default()
            .into_iter()
            .filter(|link| !link.done)
            .collect();
        let found = match github.read(&token, me, &picked, &linked).await {
            // Refused before its time: GitHub may have ended it. The refresh token tells.
            Err(GithubError::SignedOut) => {
                let token = self.github_token(github, true).await?;
                match github.read(&token, me, &picked, &linked).await {
                    Err(GithubError::SignedOut) => {
                        self.end_github_session()?;
                        return Err(GithubError::SignedOut);
                    }
                    found => found?,
                }
            }
            found => found?,
        };
        self.save_github_repos(&found.repos)?;
        if !self.sent_issues()?.is_empty() {
            // Renewed meanwhile, maybe.
            let token = self.github_token(github, false).await?;
            self.settle_sent(github, &token, (me, &login), &found.repos)
                .await?;
        }
        let mut outside = github.public.lock().await;
        if public
            && let Err(e) = github
                .read_public(&mut outside, (me, &login), &found.repos, &linked)
                .await
        {
            // The rest is right without it.
            tracing::warn!(error = %e, "couldn't check public repositories without the GitHub app");
        }
        let with_app = |id| found.repos.iter().any(|r| r.id == id);
        let mut issues = found.issues;
        issues.extend(outside.issues.iter().filter(|i| !with_app(i.repo_id)).cloned());
        drop(outside);
        self.check_by_token(github, me, &found.repos, &linked).await?;
        for issue in &github.by_token.lock().unwrap().issues {
            // Made public or given the app since the token last found it.
            let known = |i: &GithubIssue| (i.repo_id, i.number) == (issue.repo_id, issue.number);
            if !with_app(issue.repo_id) && !issues.iter().any(known) {
                issues.push(issue.clone());
            }
        }
        *github.issues.lock().unwrap() = issues;
        self.follow_issues(github);
        self.follow_repos(&self.github_repos()?);
        Ok(())
    }

    /// Tells the devices which repositories there are.
    fn follow_repos(&self, installed: &[GithubRepo]) {
        let Some(store) = self.replica(true) else {
            return;
        };
        let installed: Vec<not_core::Repo> = installed
            .iter()
            .map(|r| not_core::Repo {
                id: r.id,
                name: r.name.clone(),
                private: r.private,
                installed: true,
            })
            .collect();
        if let Err(e) = store.follow_repos(&installed) {
            tracing::error!(error = %e, "couldn't update the repositories from GitHub");
        }
        self.publish_replica();
    }

    /// The owner's access token, renewed first when it's about to end, or when `renew`.
    async fn github_token(&self, github: &Github, renew: bool) -> Result<String> {
        let found: Option<(String, Option<i64>, String)> = {
            let db = self.db.lock().unwrap();
            db.query_row(
                "SELECT access_token, expires_at, refresh_token FROM github_account WHERE access_token != ''",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
        };
        let (access, expires_at, refresh) = found.ok_or(GithubError::SignedOut)?;
        if !renew && expires_at.is_none_or(|at| at - RENEW_BEFORE_MS > now_millis()) {
            return Ok(access);
        }
        let form = [("grant_type", "refresh_token"), ("refresh_token", &refresh)];
        let tokens = match github.tokens(&form).await {
            // Used, expired (after six months) or taken back. GitHub doesn't document what it calls that,
            // so it's any error but those about the app's own keys, which signing in wouldn't fix.
            Err(GithubError::Named(name)) if !APP_REFUSED.contains(&name.as_str()) => {
                self.end_github_session()?;
                return Err(GithubError::SignedOut);
            }
            tokens => tokens?,
        };
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE github_account SET access_token = ?1, expires_at = ?2, refresh_token = ?3",
            params![tokens.access_token, expires_at_of(&tokens), tokens.refresh_token],
        )?;
        Ok(tokens.access_token)
    }

    /// Forgets tokens GitHub refuses, but not whose they were nor what was chosen.
    fn end_github_session(&self) -> rusqlite::Result<()> {
        tracing::warn!("GitHub no longer accepts the sign-in: sign in again at /github");
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE github_account SET access_token = '', refresh_token = ''",
            [],
        )?;
        Ok(())
    }

    /// Signs in to GitHub with the `code` a browser came back with.
    pub(crate) async fn connect_github(&self, github: &Github, code: &str, verifier: &str) -> Result<()> {
        let _turn = github.turn.lock().await;
        let tokens = github
            .tokens(&[
                ("code", code),
                ("redirect_uri", &github.callback()),
                ("code_verifier", verifier),
            ])
            .await?;
        let user: User = github.get(tokens.access_token.as_str(), "/user").await?;
        let before: Option<i64> = {
            let db = self.db.lock().unwrap();
            db.query_row("SELECT user_id FROM github_account", [], |r| r.get(0))
                .optional()?
        };
        if before.is_some_and(|id| id != user.id) {
            *github.public.lock().await = Public::default();
            *github.by_token.lock().unwrap() = token::ByToken::default();
            self.release_issues(github);
        }
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        // Another account: what was chosen for the one before doesn't apply.
        tx.execute(
            "DELETE FROM github_repo WHERE NOT EXISTS (SELECT 1 FROM github_account WHERE user_id = ?1)",
            [user.id],
        )?;
        tx.execute(
            "DELETE FROM github_token WHERE NOT EXISTS (SELECT 1 FROM github_account WHERE user_id = ?1)",
            [user.id],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO github_account
                 (only, user_id, login, access_token, expires_at, refresh_token)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            params![
                user.id,
                user.login,
                tokens.access_token,
                expires_at_of(&tokens),
                tokens.refresh_token
            ],
        )?;
        tx.commit()?;
        tracing::info!(login = %user.login, "connected to GitHub");
        Ok(())
    }

    /// Forgets the GitHub account here, makes its tasks normal ones, and takes the app's access back at GitHub. Returns whether
    /// GitHub confirmed that.
    pub(crate) async fn disconnect_github(&self, github: &Github) -> rusqlite::Result<bool> {
        let _turn = github.turn.lock().await;
        let token: Option<String> = {
            let mut db = self.db.lock().unwrap();
            let tx = db.transaction()?;
            let token = tx
                .query_row("SELECT access_token FROM github_account", [], |r| r.get(0))
                .optional()?;
            tx.execute_batch(
                "DELETE FROM github_account; DELETE FROM github_repo; DELETE FROM github_sent;
                 DELETE FROM github_token;",
            )?;
            tx.commit()?;
            token
        };
        *github.last_check.lock().unwrap() = None;
        *github.public.lock().await = Public::default();
        *github.by_token.lock().unwrap() = token::ByToken::default();
        self.release_issues(github);
        let Some(token) = token.filter(|t| !t.is_empty()) else {
            return Ok(false);
        };
        let config = &github.config;
        let answer = github
            .request(
                Method::DELETE,
                &format!("/applications/{}/grant", config.client_id),
            )
            .basic_auth(&config.client_id, Some(&config.client_secret))
            .json(&serde_json::json!({ "access_token": token }))
            .send()
            .await;
        Ok(answer.is_ok_and(|a| a.status().is_success()))
    }

    pub fn github_account(&self) -> rusqlite::Result<Option<GithubAccount>> {
        let db = self.db.lock().unwrap();
        db.query_row("SELECT login, access_token = '' FROM github_account", [], |r| {
            Ok(GithubAccount {
                login: r.get(0)?,
                signed_out: r.get(1)?,
            })
        })
        .optional()
    }

    /// The repositories the app is installed on, as of the last check, by name.
    pub fn github_repos(&self) -> rusqlite::Result<Vec<GithubRepo>> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare_cached(
            "SELECT id, name, private, all_issues FROM github_repo ORDER BY name COLLATE NOCASE",
        )?;
        stmt.query_map([], |r| {
            Ok(GithubRepo {
                id: r.get(0)?,
                name: r.get(1)?,
                private: r.get(2)?,
                all_issues: r.get(3)?,
            })
        })?
        .collect()
    }

    /// Whether every open issue of a repository comes in. False if the app isn't installed there.
    pub(crate) fn pick_github_repo(&self, id: i64, all_issues: bool) -> rusqlite::Result<bool> {
        let db = self.db.lock().unwrap();
        let changed = db.execute(
            "UPDATE github_repo SET all_issues = ?2 WHERE id = ?1",
            params![id, all_issues],
        )?;
        Ok(changed == 1)
    }

    fn save_github_repos(&self, repos: &[Repository]) -> rusqlite::Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let known: Vec<i64> = tx
            .prepare("SELECT id FROM github_repo")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in known.iter().filter(|id| !repos.iter().any(|r| r.id == **id)) {
            tx.execute("DELETE FROM github_repo WHERE id = ?1", [id])?;
        }
        for repo in repos {
            tx.execute(
                "INSERT INTO github_repo (id, name, private) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET name = excluded.name, private = excluded.private",
                params![repo.id, repo.full_name, repo.private],
            )?;
        }
        tx.commit()
    }
}

fn expires_at_of(tokens: &Tokens) -> Option<i64> {
    tokens.expires_in.map(|s| now_millis() + s * 1000)
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/github/webhook", post(webhook))
}

/// Open to anyone, so nothing in it is read until GitHub's signature is checked, and nothing of it is
/// trusted after that either: it only sets off a check.
async fn webhook(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let Some(github) = &state.github else {
        return StatusCode::NOT_FOUND;
    };
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let signature = header("x-hub-signature-256")
        .and_then(|v| v.strip_prefix("sha256="))
        .and_then(unhex);
    let key = hmac::Key::new(hmac::HMAC_SHA256, github.config.webhook_secret.as_bytes());
    // Compares in constant time.
    if signature.is_none_or(|s| hmac::verify(&key, &body, &s).is_err()) {
        return StatusCode::UNAUTHORIZED;
    }
    // Sent once, when the webhook is set up.
    if header("x-github-event") != Some("ping") {
        github.wake.notify_one();
    }
    StatusCode::ACCEPTED
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// As the apps do (`not-core`'s sync client): rustls with ring and Mozilla's roots.
// Deprecated in rustls 0.23.48 only for having no post-quantum key exchange.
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
