//! Opening an issue from a task (ADR 0045). What is about to be sent is written down first: when GitHub's
//! answer is lost, that tells whether the issue is there, so that trying again doesn't open a second one.

use axum::Json;
use not_core::WantedIssue;
use not_protocol::{CreateIssue, CreatedIssue, GithubRepoInfo, GithubStatus};

use super::*;

/// How far GitHub's clock may be behind this one.
const SKEW_MS: i64 = 5 * 60_000;
/// An issue that hasn't turned up by then wasn't opened.
const GIVE_UP_MS: i64 = 60 * 60_000;

pub(crate) const SCHEMA: &str = "
    -- Issues sent to GitHub whose answer hasn't come, by the task they are from.
    CREATE TABLE IF NOT EXISTS github_sent (
        task    TEXT PRIMARY KEY,
        repo_id INTEGER NOT NULL,
        title   TEXT NOT NULL,
        body    TEXT NOT NULL,
        at      INTEGER NOT NULL
    );
";

/// Why no issue was opened, for the user.
enum NotOpened {
    /// It may work another time.
    Later(String),
    Refused(String),
}

/// Most are for what was asked, not for the moment.
impl From<&str> for NotOpened {
    fn from(why: &str) -> Self {
        Self::Refused(why.to_owned())
    }
}

pub(super) struct Sent {
    task: String,
    repo_id: i64,
    title: String,
    body: String,
    at: i64,
}

impl Sent {
    fn is(&self, issue: &Issue) -> bool {
        // GitHub may change line ends and the space around them.
        let same = |a: &str, b: &str| {
            a.trim()
                .lines()
                .map(str::trim_end)
                .eq(b.trim().lines().map(str::trim_end))
        };
        same(&issue.title, &self.title) && same(issue.body.as_deref().unwrap_or_default(), &self.body)
    }
}

impl Github {
    /// The issue `sent` became, if it's there and no task follows it.
    async fn find_sent(
        &self,
        token: &str,
        login: &str,
        repo: &Repository,
        sent: &Sent,
        store: &not_core::Store,
    ) -> Result<Option<Issue>> {
        let path = format!(
            "/repos/{}/issues?state=all&creator={login}&since={}",
            repo.full_name,
            iso(sent.at - SKEW_MS)
        );
        let found = self.list(token, &path, |i: Vec<Issue>| i).await?;
        let after = iso(sent.at - SKEW_MS);
        Ok(found.into_iter().find(|issue| {
            issue.pull_request.is_none()
                && issue.created_at >= after
                && sent.is(issue)
                && !store.knows_issue(repo.id, issue.number)
        }))
    }

    async fn open_issue(&self, token: &str, login: &str, repo: &Repository, sent: &Sent) -> Result<Issue> {
        let answer = self
            .request(Method::POST, &format!("/repos/{}/issues", repo.full_name))
            .bearer_auth(token)
            .json(&serde_json::json!({ "title": sent.title, "body": sent.body, "assignees": [login] }))
            .send()
            .await?;
        match answer.status() {
            StatusCode::UNAUTHORIZED => Err(GithubError::SignedOut),
            s if s.is_success() => Ok(answer.json().await?),
            s => Err(GithubError::Answer(s)),
        }
    }
}

/// `2026-11-08T09:05:07Z`, as GitHub writes and compares times.
fn iso(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let of_day = seconds.rem_euclid(86_400);
    let day = not_core::date::Date::parse("1970-01-01")
        .expect("a valid date")
        .add_days(seconds.div_euclid(86_400));
    format!(
        "{day}T{:02}:{:02}:{:02}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    )
}

impl AppState {
    pub(super) fn sent_issues(&self) -> rusqlite::Result<Vec<Sent>> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare_cached("SELECT task, repo_id, title, body, at FROM github_sent")?;
        stmt.query_map([], |r| {
            Ok(Sent {
                task: r.get(0)?,
                repo_id: r.get(1)?,
                title: r.get(2)?,
                body: r.get(3)?,
                at: r.get(4)?,
            })
        })?
        .collect()
    }

    fn save_sent(&self, sent: &Sent) -> rusqlite::Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT OR REPLACE INTO github_sent (task, repo_id, title, body, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sent.task, sent.repo_id, sent.title, sent.body, sent.at],
        )?;
        Ok(())
    }

    fn forget_sent(&self, task: &str) -> rusqlite::Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM github_sent WHERE task = ?1", [task])?;
        Ok(())
    }

    /// Makes the task follow the issue opened from it.
    fn link_opened(&self, store: &not_core::Store, sent: &Sent, me: i64, repo: &Repository, issue: Issue) {
        // GitHub leaves out an assignee who can't push to the repository.
        let mine = issue.assignees.iter().any(|a| a.id == me);
        let issue = issue.into_core(repo, IssueState::Wanted);
        if let Err(e) = store.link_issue(&sent.task, &issue, mine) {
            tracing::warn!(error = %e, "couldn't link a task to the issue opened from it");
        }
        self.publish_replica();
        if let Err(e) = self.forget_sent(&sent.task) {
            tracing::error!(error = %e, "storage error");
        }
    }

    /// Links the tasks whose issue was opened without this server hearing of it. Before a check follows
    /// GitHub: it would bring those issues in as new tasks.
    pub(super) async fn settle_sent(
        &self,
        github: &Github,
        token: &str,
        (me, login): (i64, &str),
        repos: &[Repository],
    ) -> Result<()> {
        for sent in self.sent_issues()? {
            let repo = repos.iter().find(|r| r.id == sent.repo_id);
            if let Some(store) = self.replica(true)
                && let Some(repo) = repo
                && let Some(issue) = github.find_sent(token, login, repo, &sent, &store).await?
            {
                self.link_opened(&store, &sent, me, repo, issue);
            } else if now_millis() - sent.at > GIVE_UP_MS {
                self.forget_sent(&sent.task)?;
            }
        }
        Ok(())
    }

    /// Opens an issue from a task and links them. The error is for the user.
    pub(crate) async fn create_issue(&self, request: CreateIssue) -> Result<CreatedIssue, String> {
        let state = self.clone();
        // On its own, so that a device that hangs up doesn't stop it halfway.
        tokio::spawn(async move { state.create_issue_now(request, None).await })
            .await
            .unwrap_or_else(|_| Err("Something went wrong on the server.".into()))
            .map_err(|e| match e {
                NotOpened::Later(why) | NotOpened::Refused(why) => why,
            })
    }

    /// Opens the issues asked for in quick add (ADR 0048). Those GitHub can't be asked for now wait for the
    /// next check, which sets `again`.
    pub(super) async fn open_wanted(&self, again: bool) {
        let (Some(github), Some(store)) = (&self.github, self.replica(true)) else {
            return;
        };
        if again {
            github.waiting.lock().unwrap().clear();
        }
        for wanted in store.wanted_issues() {
            if github.waiting.lock().unwrap().contains(&wanted.task) {
                continue;
            }
            let request = CreateIssue {
                task_id: wanted.task.clone(),
                repo_id: wanted.repo,
                title: wanted.title.clone(),
                body: String::new(),
            };
            let why = match self.create_issue_now(request, Some(&wanted)).await {
                Ok(_) => continue,
                Err(NotOpened::Later(why)) => {
                    tracing::warn!(%why, "an issue asked for in quick add waits");
                    github.waiting.lock().unwrap().insert(wanted.task);
                    continue;
                }
                Err(NotOpened::Refused(why)) => why,
            };
            // Unless it was changed meanwhile.
            if store.wanted_issues().contains(&wanted)
                && let Err(e) = store.refuse_issue(&wanted.task, &why)
            {
                tracing::error!(error = %e, "couldn't say why no issue was opened");
            }
            self.publish_replica();
        }
    }

    /// `wanted` when it was asked for in quick add: then it's only opened if that still stands.
    async fn create_issue_now(
        &self,
        request: CreateIssue,
        wanted: Option<&WantedIssue>,
    ) -> Result<CreatedIssue, NotOpened> {
        let storage = |e: rusqlite::Error| {
            tracing::error!(error = %e, "storage error");
            NotOpened::Later("Something went wrong on the server.".to_owned())
        };
        let Some(github) = &self.github else {
            return Err(NotOpened::Later("GitHub isn't connected on the server.".into()));
        };
        let _turn = github.turn.lock().await;
        let store = self
            .replica(true)
            .ok_or_else(|| NotOpened::Later("The server isn't ready. Try again.".into()))?;
        let task = store
            .task_by_id(&request.task_id)
            .map_err(|_| "The server doesn't have this task yet. Sync, then try again.")?;
        // An earlier try got through, but its answer didn't.
        if let Some(link) = task.link {
            return Ok(CreatedIssue {
                name: format!("{}#{}", link.repo, link.number),
                url: link.url,
            });
        }
        // Undone, or changed, while this waited for its turn.
        if wanted.is_some_and(|w| !store.wanted_issues().contains(w)) {
            return Err("The task changed before the issue was opened.".into());
        }
        store
            .can_link(&request.task_id)
            .map_err(|e| NotOpened::Refused(e.to_string()))?;
        if request.title.trim().is_empty() {
            return Err("An issue needs a title.".into());
        }
        let repos = self.github_repos().map_err(storage)?;
        let repo = |id: i64| {
            let repo = repos.iter().find(|r| r.id == id)?;
            Some(Repository {
                id,
                full_name: repo.name.clone(),
                private: repo.private,
            })
        };
        let target = repo(request.repo_id).ok_or("The app isn't installed on that repository anymore.")?;
        let account = |db: &rusqlite::Connection| {
            db.query_row("SELECT user_id, login FROM github_account", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
        };
        let (me, login): (i64, String) = account(&self.db.lock().unwrap())
            .map_err(storage)?
            .ok_or_else(|| NotOpened::Later("GitHub isn't connected on the server.".into()))?;
        let refused = |e: GithubError| match e {
            GithubError::SignedOut => NotOpened::Later(
                "GitHub no longer accepts the sign-in. Sign in again on the server's GitHub page.".to_owned(),
            ),
            GithubError::Answer(s) if s.is_client_error() && s != StatusCode::TOO_MANY_REQUESTS => {
                NotOpened::Refused(format!("No issue was opened: GitHub answered {}.", s.as_u16()))
            }
            e => NotOpened::Later(format!("No issue was opened: {e}.")),
        };
        let mut token = self.github_token(github, false).await.map_err(refused)?;

        let earlier = self.sent_issues().map_err(storage)?;
        if let Some(sent) = earlier.into_iter().find(|s| s.task == request.task_id)
            && let Some(repo) = repo(sent.repo_id)
        {
            let found = github.find_sent(&token, &login, &repo, &sent, &store).await;
            let found = found.map_err(|e| {
                NotOpened::Later(format!(
                    "Couldn't tell whether the last try opened an issue: {e}."
                ))
            })?;
            if let Some(issue) = found {
                let created = named(&repo, &issue);
                self.link_opened(&store, &sent, me, &repo, issue);
                return Ok(created);
            }
        }

        if wanted.is_some_and(|w| w.private) {
            // As of the last check it may have been private still.
            let path = format!("/repos/{}", target.full_name);
            let now: Repository = github.get(Some(token.as_str()), &path).await.map_err(refused)?;
            if !now.private {
                return Err(NotOpened::Refused(format!(
                    "{} has become public, so nothing was published.",
                    now.full_name
                )));
            }
        }

        let sent = Sent {
            task: request.task_id,
            repo_id: target.id,
            title: request.title.trim().to_owned(),
            body: request.body,
            at: now_millis(),
        };
        self.save_sent(&sent).map_err(storage)?;
        let mut opened = github.open_issue(&token, &login, &target, &sent).await;
        // Refused before its time, so nothing was opened: once more with a new token.
        if matches!(opened, Err(GithubError::SignedOut)) {
            match self.github_token(github, true).await {
                Ok(renewed) => {
                    token = renewed;
                    opened = github.open_issue(&token, &login, &target, &sent).await;
                }
                Err(e) => opened = Err(e),
            }
        }
        match opened {
            Ok(issue) => {
                let created = named(&target, &issue);
                self.link_opened(&store, &sent, me, &target, issue);
                tracing::info!(issue = %created.name, "opened an issue from a task");
                Ok(created)
            }
            // GitHub may have opened it all the same: what was sent stays, for the next try or check.
            Err(e @ (GithubError::Net(_) | GithubError::Answer(_))) if unclear(&e) => Err(NotOpened::Later(
                format!("{e}, so the issue may be there or not. Trying again won't open a second one."),
            )),
            Err(e) => {
                self.forget_sent(&sent.task).map_err(storage)?;
                Err(match e {
                    GithubError::Answer(StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) => {
                        NotOpened::Refused(format!(
                            "GitHub doesn't let the app write issues in {}. No issue was opened.",
                            target.full_name
                        ))
                    }
                    GithubError::Answer(StatusCode::GONE) => NotOpened::Refused(format!(
                        "Issues are turned off in {}. No issue was opened.",
                        target.full_name
                    )),
                    e => refused(e),
                })
            }
        }
    }
}

fn named(repo: &Repository, issue: &Issue) -> CreatedIssue {
    CreatedIssue {
        name: format!("{}#{}", repo.full_name, issue.number),
        url: issue.html_url.clone(),
    }
}

/// Whether GitHub may have done what it was asked although it didn't say so.
fn unclear(e: &GithubError) -> bool {
    match e {
        GithubError::Net(e) => !e.is_connect(),
        GithubError::Answer(status) => status.is_server_error(),
        _ => false,
    }
}

/// For the apps, signed in as a device.
pub fn api() -> Router<AppState> {
    Router::new()
        .route("/github", axum::routing::get(status))
        .route("/github/issues", post(create))
}

async fn status(State(state): State<AppState>) -> Result<Json<GithubStatus>, crate::AppError> {
    let account = state.github_account()?.filter(|a| !a.signed_out);
    let repos = if account.is_some() {
        state.github_repos()?
    } else {
        Vec::new()
    };
    Ok(Json(GithubStatus {
        account: account.map(|a| a.login),
        repos: repos
            .into_iter()
            .map(|r| GithubRepoInfo {
                id: r.id,
                name: r.name,
                private: r.private,
            })
            .collect(),
    }))
}

/// Refusals are 422 with the reason, for the user.
async fn create(
    State(state): State<AppState>,
    Json(request): Json<CreateIssue>,
) -> Result<Json<CreatedIssue>, (StatusCode, String)> {
    let created = state.create_issue(request).await;
    created
        .map(Json)
        .map_err(|why| (StatusCode::UNPROCESSABLE_ENTITY, why))
}
