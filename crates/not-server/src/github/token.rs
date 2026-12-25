//! A personal access token of the owner's, for private repositories where the app can't be installed
//! (ADR 0049). It only reads: the issues assigned to them and the reviews asked of them there.

use super::*;

pub(crate) const SCHEMA: &str = "
    -- One row at most. An empty token: GitHub no longer accepts it.
    CREATE TABLE IF NOT EXISTS github_token (
        only    INTEGER PRIMARY KEY CHECK (only = 1),
        token   TEXT NOT NULL,
        classic INTEGER NOT NULL
    );
";

/// What personal access tokens start with.
const FINE_GRAINED: &str = "github_pat_";
const CLASSIC: &str = "ghp_";
/// The only scope that lets a classic token read private repositories.
const CLASSIC_SCOPE: &str = "repo";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TokenState {
    pub classic: bool,
    /// GitHub no longer accepts it: expired, or deleted there.
    pub refused: bool,
    /// What went wrong at the last check, when it's something else.
    pub problem: Option<String>,
}

/// What the token found. Kept when GitHub can't be asked, for the next time.
#[derive(Default)]
pub(super) struct ByToken {
    pub issues: Vec<GithubIssue>,
    problem: Option<String>,
}

impl Github {
    /// Whose token it is, and its scopes if it's a classic one.
    async fn whose(&self, token: &str) -> Result<(User, Option<String>)> {
        let answer = self
            .request(Method::GET, "/user")
            .bearer_auth(token)
            .send()
            .await?;
        match answer.status() {
            StatusCode::UNAUTHORIZED => Err(GithubError::SignedOut),
            s if s.is_success() => {
                let scopes = answer.headers().get("x-oauth-scopes");
                let scopes = scopes.and_then(|v| v.to_str().ok()).map(str::to_owned);
                Ok((answer.json().await?, scopes))
            }
            s => Err(GithubError::Answer(s)),
        }
    }

    /// The private repository `name`, as far as the token can see it.
    async fn private_repo(
        &self,
        token: &str,
        known: &mut HashMap<String, Option<Repository>>,
        name: &str,
    ) -> Result<Option<Repository>> {
        if let Some(repo) = known.get(name) {
            return Ok(repo.clone());
        }
        let repo: Option<Repository> = gone_is_none(self.get(token, &format!("/repos/{name}")).await)?
            .filter(|r: &Repository| r.private);
        known.insert(name.to_owned(), repo.clone());
        Ok(repo)
    }

    /// The issues assigned to `me` and reviews asked of them in private repositories without the app, and
    /// whatever became of `linked` ones there. Public ones are `read_public`'s.
    async fn read_private(
        &self,
        token: &str,
        me: i64,
        installed: &[Repository],
        linked: &[GithubLink],
    ) -> Result<Vec<GithubIssue>> {
        let has_app = |id: i64| installed.iter().any(|r| r.id == id);
        let mut known = HashMap::new();
        let mut open: Vec<(Repository, Issue)> = Vec::new();
        let assigned = self
            .list(token, "/issues?filter=assigned&state=open", |i: Vec<Issue>| i)
            .await?;
        for mut issue in assigned {
            if issue.pull_request.is_none()
                && let Some(repo) = issue.repository.take()
                && repo.private
                && !has_app(repo.id)
            {
                open.push((repo, issue));
            }
        }
        let reviews = format!("{REVIEWS}+is%3Aprivate");
        for hit in self.list(token, &reviews, |h: Hits| h.items).await? {
            if installed.iter().any(|r| r.full_name == hit.repo()) {
                continue;
            }
            // The search may be behind; the pull request itself isn't.
            if let Some(repo) = self.private_repo(token, &mut known, hit.repo()).await?
                && !has_app(repo.id)
                && let Some(pull) = self.pull(Some(token), &repo, hit.number).await?
                && pull.waits_for(me)
            {
                open.push((repo, pull.issue));
            }
        }
        open.sort_by(|(_, a), (_, b)| b.created_at.cmp(&a.created_at));
        let mut issues: Vec<GithubIssue> = open
            .into_iter()
            .map(|(repo, issue)| issue.into_core(&repo, IssueState::Wanted))
            .collect();
        for link in linked {
            let found = |i: &GithubIssue| (i.repo_id, i.number) == (link.repo_id, link.number);
            if has_app(link.repo_id) || link.repo.is_empty() || issues.iter().any(found) {
                continue;
            }
            let repo = self.private_repo(token, &mut known, &link.repo).await?;
            if let Some(repo) = repo.filter(|r| r.id == link.repo_id) {
                issues.extend(self.look(Some(token), &repo, link.number, me, false).await?);
            }
        }
        Ok(issues)
    }
}

impl AppState {
    pub(crate) fn github_token_state(&self) -> rusqlite::Result<Option<TokenState>> {
        let found: Option<(bool, bool)> = {
            let db = self.db.lock().unwrap();
            db.query_row("SELECT classic, token = '' FROM github_token", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
        };
        let problem = || self.github.as_ref()?.by_token.lock().unwrap().problem.clone();
        Ok(found.map(|(classic, refused)| TokenState {
            classic,
            refused,
            problem: problem().filter(|_| !refused),
        }))
    }

    /// Keeps `token`, in place of the one before, once GitHub says it's the connected account's. The
    /// error is for the user.
    pub(crate) async fn set_github_token(&self, github: &Github, token: &str) -> Result<(), String> {
        let storage = |e: rusqlite::Error| {
            tracing::error!(error = %e, "storage error");
            "Something went wrong on the server.".to_owned()
        };
        let token = token.trim();
        let classic = token.starts_with(CLASSIC);
        let whole = token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !whole || !(classic || token.starts_with(FINE_GRAINED)) {
            return Err(format!(
                "That isn't a personal access token: those start with {FINE_GRAINED} or {CLASSIC}."
            ));
        }
        let _turn = github.turn.lock().await;
        let account: Option<(i64, String)> = {
            let db = self.db.lock().unwrap();
            db.query_row("SELECT user_id, login FROM github_account", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .map_err(storage)?
        };
        let (me, login) = account.ok_or("Connect GitHub first.")?;
        let (user, scopes) = github.whose(token).await.map_err(|e| match e {
            GithubError::SignedOut => {
                "GitHub doesn't accept this token. It may have expired, or not be copied in full.".to_owned()
            }
            e => format!("Couldn't check the token: {e}."),
        })?;
        if user.id != me {
            return Err(format!("This token is {}'s, not {login}'s.", user.login));
        }
        let scopes = scopes.unwrap_or_default();
        if classic && !scopes.split(',').any(|s| s.trim() == CLASSIC_SCOPE) {
            return Err(format!(
                "This token can't read private repositories: a classic one needs the {CLASSIC_SCOPE} scope."
            ));
        }
        self.db
            .lock()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO github_token (only, token, classic) VALUES (1, ?1, ?2)",
                params![token, classic],
            )
            .map_err(storage)?;
        *github.by_token.lock().unwrap() = ByToken::default();
        Ok(())
    }

    /// Forgets the token here; GitHub still accepts it. The tasks it brought in stay as they are.
    pub(crate) async fn remove_github_token(&self, github: &Github) -> rusqlite::Result<()> {
        let _turn = github.turn.lock().await;
        self.db.lock().unwrap().execute("DELETE FROM github_token", [])?;
        let left = std::mem::take(&mut *github.by_token.lock().unwrap());
        let theirs = |i: &GithubIssue| {
            left.issues
                .iter()
                .any(|l| (l.repo_id, l.number) == (i.repo_id, i.number))
        };
        github.issues.lock().unwrap().retain(|i| !theirs(i));
        Ok(())
    }

    /// Reads again what the token is for. It can fail alone: the rest is right without it.
    pub(super) async fn check_by_token(
        &self,
        github: &Github,
        me: i64,
        installed: &[Repository],
        linked: &[GithubLink],
    ) -> Result<()> {
        let token: Option<String> = {
            let db = self.db.lock().unwrap();
            db.query_row("SELECT token FROM github_token WHERE token != ''", [], |r| {
                r.get(0)
            })
            .optional()?
        };
        let Some(token) = token else {
            return Ok(());
        };
        match github.read_private(&token, me, installed, linked).await {
            Ok(issues) => {
                *github.by_token.lock().unwrap() = ByToken {
                    issues,
                    problem: None,
                }
            }
            Err(GithubError::SignedOut) => {
                tracing::warn!("GitHub no longer accepts the personal access token: replace it at /github");
                self.db
                    .lock()
                    .unwrap()
                    .execute("UPDATE github_token SET token = ''", [])?;
                *github.by_token.lock().unwrap() = ByToken::default();
            }
            Err(e) => {
                tracing::warn!(error = %e, "couldn't check GitHub with the personal access token");
                github.by_token.lock().unwrap().problem = Some(e.to_string());
            }
        }
        Ok(())
    }
}
