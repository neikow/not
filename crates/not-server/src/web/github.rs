//! Connecting GitHub, in the owner's pages (ADR 0038).

use super::*;
use crate::github::{Github, LastCheck, StartedIn};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/github", get(github_page))
        .route("/github/connect", get(connect))
        .route("/github/callback", get(callback))
        .route("/github/check", post(check))
        .route("/github/disconnect", post(disconnect))
        .route("/github/repos/{id}", post(pick))
}

const GUIDE: &str = "https://github.com/neikow/not/blob/main/docs/github-app.md";

#[derive(Deserialize)]
struct Said {
    said: Option<String>,
}

async fn github_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<Said>) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let said = match q.said.as_deref() {
        Some("installed") => r#"<p role="status">The app is installed. Connect to finish.</p>"#,
        Some("failed") => r#"<p class="error" role="alert">Signing in to GitHub didn't work. Try again.</p>"#,
        Some("gone") => r#"<p role="status">Disconnected. Its tasks are normal ones now.</p>"#,
        Some("kept") => {
            r#"<p role="status">Disconnected here, but GitHub didn't confirm. To be sure, revoke the app in GitHub's settings, under Applications.</p>"#
        }
        _ => "",
    };
    let content = match &state.github {
        None => format!(
            r#"<p class="muted">Bring in GitHub issues and review requests as tasks. This server isn't set up for it yet: <a href="{GUIDE}">how to register the app</a>.</p>"#
        ),
        Some(github) => match connection(&state, github) {
            Ok(html) => html,
            Err(e) => return server_error(e),
        },
    };
    let body = format!(r#"<main><div class="top"><h1>GitHub</h1></div>{said}{content}</main>"#);
    let today = today_at(utc_offset_min(&headers));
    owner_page(&store, today, &Place::default(), "GitHub", &body).into_response()
}

fn connection(state: &AppState, github: &Github) -> rusqlite::Result<String> {
    let Some(account) = state.github_account()? else {
        return Ok(format!(
            r#"<p class="muted">Sign in to GitHub, so this server knows whose issues and review requests to bring in.</p>
<p><a class="button" href="/github/connect">Connect GitHub</a></p>
<p class="muted">Then install the app on your repositories: <a href="{GUIDE}">how to</a>.</p>"#
        ));
    };
    let mut html = String::new();
    if account.signed_out {
        let _ = write!(
            html,
            r#"<p class="error" role="alert">GitHub no longer accepts the sign-in of {}, so nothing comes in.</p>
<p><a class="button" href="/github/connect">Sign in again</a></p>"#,
            esc(&account.login)
        );
    } else {
        let checked = match github.last_check() {
            None => "not checked yet".to_owned(),
            Some(LastCheck { at, error: None }) => format!("checked {}", ago(at)),
            Some(LastCheck { at, error: Some(e) }) => format!("last try {}: {e}", ago(at)),
        };
        let _ = write!(
            html,
            r#"<p class="muted">Connected as {} · {}</p><form method="post" action="/github/check"><button class="chip">Check now</button></form>"#,
            esc(&account.login),
            esc(&checked),
        );
    }
    html.push_str("<h2>Repositories</h2>");
    let repos = state.github_repos()?;
    if repos.is_empty() {
        let _ = write!(
            html,
            r#"<p class="muted">The app isn't installed on any yet: <a href="{GUIDE}">how to install it</a>.</p>"#
        );
    } else {
        html.push_str(r#"<p class="muted">Issues assigned to you and reviews asked of you come in from all of these. Choose where every open issue should. They are tagged #github. Yours in public repositories without the app come in too, but take up to 15 minutes.</p><ul class="cards">"#);
        for repo in repos {
            let _ = write!(
                html,
                r#"<li><div><span class="title">{name}</span><span class="meta">{kind}</span></div><form method="post" action="/github/repos/{id}"><input type="hidden" name="all" value="{next}"><button class="chip" aria-pressed="{on}" aria-label="All open issues of {name}">All open issues</button></form></li>"#,
                name = esc(&repo.name),
                kind = if repo.private { "Private" } else { "Public" },
                id = repo.id,
                next = !repo.all_issues,
                on = repo.all_issues,
            );
        }
        html.push_str("</ul>");
    }
    html.push_str(
        r#"<form method="post" action="/github/disconnect"><button class="quiet danger">Disconnect GitHub</button></form>"#,
    );
    Ok(html)
}

fn ago(at: i64) -> String {
    match (crate::now_millis() - at).max(0) / 60_000 {
        0 => "just now".into(),
        m if m < 60 => format!("{m} min ago"),
        m => format!("{} h ago", m / 60),
    }
}

/// For what only the signed-in owner may do, on a server set up for GitHub.
#[allow(clippy::result_large_err)]
fn owner<'a>(state: &'a AppState, headers: &HeaderMap) -> Result<(&'a Github, crate::DeviceId), Response> {
    let Some(device) = signed_in(state, headers) else {
        return Err(Redirect::to("/login").into_response());
    };
    match &state.github {
        Some(github) => Ok((github, device)),
        None => Err(not_found()),
    }
}

/// A link, not a form: `form-action 'self'` stops a form from ending up at GitHub.
async fn connect(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match owner(&state, &headers) {
        Ok((github, device)) => Redirect::to(&github.sign_in_url(device, StartedIn::Browser)).into_response(),
        Err(response) => response,
    }
}

#[derive(Deserialize)]
struct CameBack {
    code: Option<String>,
    state: Option<String>,
    setup_action: Option<String>,
}

/// GitHub sends the browser here after signing in, and after installing the app. The latter comes
/// with a code this browser didn't ask for, which isn't used: anyone could make such a link, and
/// connect the server to their account.
async fn callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(back): Query<CameBack>,
) -> Response {
    if let (Some(github), Some(started)) = (&state.github, &back.state)
        && let Some((device, verifier)) = github.take_app_sign_in(started)
    {
        return finish_for_app(&state, github, device, back.code.as_deref(), &verifier).await;
    }
    // Installing the app while connecting from a phone ends in a browser that isn't signed in here.
    if state.github.is_some()
        && back.state.is_none()
        && back.setup_action.is_some()
        && signed_in(&state, &headers).is_none()
    {
        return for_app(
            "The app is installed",
            "Go back to not. If you haven't connected GitHub yet, do that in Settings → GitHub.",
        );
    }
    let (github, device) = match owner(&state, &headers) {
        Ok(owner) => owner,
        Err(response) => return response,
    };
    let verifier = back.state.and_then(|s| github.take_sign_in(&s, device));
    let (Some(code), Some(verifier)) = (back.code, verifier) else {
        if back.setup_action.is_none() {
            return Redirect::to("/github?said=failed").into_response();
        }
        let connected = matches!(state.github_account(), Ok(Some(a)) if !a.signed_out);
        if connected {
            state.check_github().await;
        }
        return Redirect::to(if connected {
            "/github"
        } else {
            "/github?said=installed"
        })
        .into_response();
    };
    if let Err(e) = state.connect_github(github, &code, &verifier).await {
        tracing::warn!(error = %e, "couldn't sign in to GitHub");
        return Redirect::to("/github?said=failed").into_response();
    }
    state.check_github().await;
    Redirect::to("/github").into_response()
}

/// The end of a sign-in an app started (ADR 0046). This browser may be anyone's, so it's only told how it went.
async fn finish_for_app(
    state: &AppState,
    github: &Github,
    device: crate::DeviceId,
    code: Option<&str>,
    verifier: &str,
) -> Response {
    let failed = || for_app("GitHub isn't connected", "Go back to not and try again.");
    // Removed since it asked.
    match state.is_paired(device) {
        Ok(true) => {}
        Ok(false) => return failed(),
        Err(e) => return server_error(e),
    }
    let Some(code) = code else {
        return failed();
    };
    if let Err(e) = state.connect_github(github, code, verifier).await {
        tracing::warn!(error = %e, "couldn't sign in to GitHub");
        return failed();
    }
    state.check_github().await;
    for_app("GitHub is connected", "Go back to not to choose repositories.")
}

fn for_app(title: &str, then: &str) -> Response {
    let body = format!(
        r#"<main class="narrow"><div class="sheet"><h1>{title}</h1><p class="muted">{then}</p></div></main>"#
    );
    page(title, &body).into_response()
}

async fn check(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(response) = owner(&state, &headers) {
        return response;
    }
    state.check_github().await;
    Redirect::to("/github").into_response()
}

async fn disconnect(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let github = match owner(&state, &headers) {
        Ok((github, _)) => github,
        Err(response) => return response,
    };
    match state.disconnect_github(github).await {
        Ok(true) => Redirect::to("/github?said=gone").into_response(),
        Ok(false) => Redirect::to("/github?said=kept").into_response(),
        Err(e) => server_error(e),
    }
}

#[derive(Deserialize)]
struct Pick {
    all: bool,
}

async fn pick(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<i64>,
    Form(form): Form<Pick>,
) -> Response {
    if let Err(response) = owner(&state, &headers) {
        return response;
    }
    match state.pick_github_repo(id, form.all) {
        Ok(true) => {
            state.wake_github();
            Redirect::to("/github").into_response()
        }
        Ok(false) => not_found(),
        Err(e) => server_error(e),
    }
}
