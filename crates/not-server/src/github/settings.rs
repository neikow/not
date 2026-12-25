//! Connecting GitHub and choosing repositories from the apps (ADR 0046). The web page (`web/github.rs`) does
//! the same for a browser.

use axum::Json;
use axum::extract::Path;
use axum::routing::{get, put};
use axum::{Extension, Router};
use not_protocol::{
    ChooseGithubRepo, GithubDisconnected, GithubRepoChoice, GithubSettings, GithubSignIn, GithubTokenInfo,
    SetGithubToken,
};

use super::*;
use crate::AppError;

/// Signed in as a device.
pub fn api() -> Router<AppState> {
    Router::new()
        .route("/github/settings", get(settings))
        .route("/github/check", post(check))
        .route("/github/connect", post(connect))
        .route("/github/disconnect", post(disconnect))
        .route("/github/repos/{id}", put(choose))
        .route("/github/token", put(set_token).delete(remove_token))
}

/// A reason, for the user. Not 404, which tells an app that the server is too old for this.
type Refusal = (StatusCode, String);

fn refuse(why: &str) -> Refusal {
    (StatusCode::UNPROCESSABLE_ENTITY, why.to_owned())
}

fn failed(e: rusqlite::Error) -> Refusal {
    tracing::error!(error = %e, "storage error");
    (StatusCode::INTERNAL_SERVER_ERROR, String::new())
}

fn github(state: &AppState) -> Result<Arc<Github>, Refusal> {
    let github = state.github.clone();
    github.ok_or_else(|| refuse("This server isn't set up for GitHub."))
}

fn read(state: &AppState) -> rusqlite::Result<GithubSettings> {
    let account = state.github_account()?;
    let repos = if account.is_some() {
        state.github_repos()?
    } else {
        Vec::new()
    };
    let last = state.github.as_ref().and_then(|g| g.last_check());
    Ok(GithubSettings {
        available: state.github.is_some(),
        signed_out: account.as_ref().is_some_and(|a| a.signed_out),
        login: account.map(|a| a.login),
        checked_at: last.as_ref().map(|l| l.at),
        problem: last.and_then(|l| l.error),
        repos: repos
            .into_iter()
            .map(|r| GithubRepoChoice {
                id: r.id,
                name: r.name,
                private: r.private,
                all_issues: r.all_issues,
            })
            .collect(),
        token: state.github_token_state()?.map(|t| GithubTokenInfo {
            classic: t.classic,
            refused: t.refused,
            problem: t.problem,
        }),
    })
}

async fn settings(State(state): State<AppState>) -> Result<Json<GithubSettings>, AppError> {
    Ok(Json(read(&state)?))
}

async fn check(State(state): State<AppState>) -> Result<Json<GithubSettings>, Refusal> {
    github(&state)?;
    state.check_github().await;
    read(&state).map(Json).map_err(failed)
}

async fn connect(
    State(state): State<AppState>,
    Extension(device): Extension<DeviceId>,
) -> Result<Json<GithubSignIn>, Refusal> {
    let url = github(&state)?.sign_in_url(device, StartedIn::App);
    Ok(Json(GithubSignIn { url }))
}

async fn disconnect(State(state): State<AppState>) -> Result<Json<GithubDisconnected>, Refusal> {
    let github = github(&state)?;
    let confirmed = state.disconnect_github(&github).await.map_err(failed)?;
    Ok(Json(GithubDisconnected { confirmed }))
}

async fn choose(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(choice): Json<ChooseGithubRepo>,
) -> Result<StatusCode, Refusal> {
    github(&state)?;
    if !state.pick_github_repo(id, choice.all_issues).map_err(failed)? {
        return Err(refuse("The app is no longer installed on that repository."));
    }
    state.wake_github();
    Ok(StatusCode::NO_CONTENT)
}

async fn set_token(
    State(state): State<AppState>,
    Json(new): Json<SetGithubToken>,
) -> Result<Json<GithubSettings>, Refusal> {
    let github = github(&state)?;
    let set = state.set_github_token(&github, &new.token).await;
    set.map_err(|why| refuse(&why))?;
    state.check_github().await;
    read(&state).map(Json).map_err(failed)
}

async fn remove_token(State(state): State<AppState>) -> Result<Json<GithubSettings>, Refusal> {
    let github = github(&state)?;
    state.remove_github_token(&github).await.map_err(failed)?;
    read(&state).map(Json).map_err(failed)
}
