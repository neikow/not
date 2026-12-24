//! Connecting GitHub, against a stand-in for it on a random port.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get as on_get, post as on_post};
use axum::{Json, Router};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use http_body_util::BodyExt;
use not_server::{AppState, GithubConfig};
use ring::hmac;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const SECRET: &str = "It's a Secret to Everybody";

/// What the stand-in holds, and what it was asked.
struct Hub {
    user: (i64, &'static str),
    /// By installation.
    repos: Vec<Vec<(i64, String, bool)>>,
    /// The tokens it accepts now; each renewal replaces both.
    access: String,
    refresh: String,
    minted: u32,
    expires_in: i64,
    /// The `code_challenge` the next code answers.
    challenge: String,
    down: bool,
    renewals: u32,
    /// The error every request for tokens gets.
    refuses: Option<&'static str>,
    /// How often the repositories were read from the start.
    checks: u32,
    revoked: Vec<String>,
}

type Shared = Arc<Mutex<Hub>>;

impl Hub {
    fn mint(&mut self) -> Json<Value> {
        self.minted += 1;
        self.access = format!("access-{}", self.minted);
        self.refresh = format!("refresh-{}", self.minted);
        Json(json!({
            "access_token": self.access, "expires_in": self.expires_in,
            "refresh_token": self.refresh, "token_type": "bearer",
        }))
    }

    fn accepts(&self, headers: &HeaderMap) -> Result<(), StatusCode> {
        if self.down {
            return Err(StatusCode::BAD_GATEWAY);
        }
        let sent = headers.get(header::AUTHORIZATION).map(|v| v.to_str().unwrap());
        if sent == Some(&format!("Bearer {}", self.access)) {
            Ok(())
        } else {
            Err(StatusCode::UNAUTHORIZED)
        }
    }
}

async fn token(State(hub): State<Shared>, Form(form): Form<HashMap<String, String>>) -> Response {
    let mut hub = hub.lock().unwrap();
    assert_eq!(
        (form["client_id"].as_str(), form["client_secret"].as_str()),
        ("Iv1.test", "shh")
    );
    if let Some(error) = hub.refuses {
        return Json(json!({ "error": error })).into_response();
    }
    if form.get("grant_type").is_some_and(|g| g == "refresh_token") {
        if form["refresh_token"] != hub.refresh {
            return Json(json!({ "error": "bad_refresh_token" })).into_response();
        }
        hub.renewals += 1;
        return hub.mint().into_response();
    }
    let proof = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes()));
    if form["code"] != "good" || proof != hub.challenge {
        return Json(json!({ "error": "bad_verification_code" })).into_response();
    }
    assert_eq!(form["redirect_uri"], "https://not.example.com/github/callback");
    hub.mint().into_response()
}

fn page_of<T: Clone>(all: &[T], q: &HashMap<String, String>) -> Vec<T> {
    let (size, page): (usize, usize) = (q["per_page"].parse().unwrap(), q["page"].parse().unwrap());
    all.iter().skip(size * (page - 1)).take(size).cloned().collect()
}

async fn user(State(hub): State<Shared>, headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    let hub = hub.lock().unwrap();
    hub.accepts(&headers)?;
    Ok(Json(json!({ "id": hub.user.0, "login": hub.user.1 })))
}

async fn installations(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let mut hub = hub.lock().unwrap();
    hub.accepts(&headers)?;
    hub.checks += u32::from(q["page"] == "1");
    let all: Vec<Value> = (0..hub.repos.len()).map(|id| json!({ "id": id })).collect();
    Ok(Json(
        json!({ "total_count": all.len(), "installations": page_of(&all, &q) }),
    ))
}

async fn repositories(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<usize>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let hub = hub.lock().unwrap();
    hub.accepts(&headers)?;
    let all: Vec<Value> = hub.repos[id]
        .iter()
        .map(|(id, name, private)| json!({ "id": id, "full_name": name, "private": private }))
        .collect();
    Ok(Json(
        json!({ "total_count": all.len(), "repositories": page_of(&all, &q) }),
    ))
}

async fn revoke(State(hub): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> StatusCode {
    let mut hub = hub.lock().unwrap();
    if hub.down {
        return StatusCode::BAD_GATEWAY;
    }
    // Iv1.test:shh
    assert_eq!(headers[header::AUTHORIZATION], "Basic SXYxLnRlc3Q6c2ho");
    hub.revoked
        .push(body["access_token"].as_str().unwrap().to_owned());
    StatusCode::NO_CONTENT
}

fn repo(id: i64, name: &str) -> (i64, String, bool) {
    (id, name.to_owned(), false)
}

fn config(github: &str) -> GithubConfig {
    GithubConfig {
        client_id: "Iv1.test".into(),
        client_secret: "shh".into(),
        webhook_secret: SECRET.into(),
        public_url: "https://not.example.com".into(),
        web_url: github.to_owned(),
        api_url: github.to_owned(),
    }
}

async fn start() -> (AppState, Shared) {
    let hub = Arc::new(Mutex::new(Hub {
        user: (7, "octocat"),
        repos: vec![vec![repo(1, "octocat/one"), repo(2, "octocat/two")]],
        access: String::new(),
        refresh: String::new(),
        minted: 0,
        expires_in: 28_800,
        challenge: String::new(),
        down: false,
        renewals: 0,
        refuses: None,
        checks: 0,
        revoked: Vec::new(),
    }));
    let router = Router::new()
        .route("/login/oauth/access_token", on_post(token))
        .route("/user", on_get(user))
        .route("/user/installations", on_get(installations))
        .route("/user/installations/{id}/repositories", on_get(repositories))
        .route("/applications/Iv1.test/grant", delete(revoke))
        .with_state(hub.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let github = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (AppState::in_memory().unwrap().with_github(config(&github)), hub)
}

/// Status, where to, and the page.
async fn send(state: &AppState, request: Request<Body>) -> (StatusCode, String, String) {
    let response = not_server::router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let to = response
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_owned());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        to.unwrap_or_default(),
        String::from_utf8(body.to_vec()).unwrap(),
    )
}

async fn get(state: &AppState, path: &str, cookie: &str) -> (StatusCode, String, String) {
    let request = Request::get(path).header(header::COOKIE, cookie);
    send(state, request.body(Body::empty()).unwrap()).await
}

async fn post(state: &AppState, path: &str, form: &str, cookie: &str) -> (StatusCode, String, String) {
    let request = Request::post(path)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    send(state, request.body(Body::from(form.to_owned())).unwrap()).await
}

async fn sign_in(state: &AppState) -> String {
    let code = state.create_pairing_code().unwrap().code;
    let request = Request::post("/login").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    let response = not_server::router(state.clone())
        .oneshot(request.body(Body::from(format!("code={code}"))).unwrap())
        .await
        .unwrap();
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    cookie.split(';').next().unwrap().to_owned()
}

/// Follows Connect up to GitHub: the `state` to come back with.
async fn go_to_github(state: &AppState, hub: &Shared, cookie: &str) -> String {
    let (status, to, _) = get(state, "/github/connect", cookie).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (address, query) = to.split_once('?').unwrap();
    assert!(address.ends_with("/login/oauth/authorize"), "{to}");
    let query: HashMap<&str, &str> = query.split('&').map(|p| p.split_once('=').unwrap()).collect();
    assert_eq!(query["client_id"], "Iv1.test");
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(
        query["redirect_uri"],
        "https%3A%2F%2Fnot.example.com%2Fgithub%2Fcallback"
    );
    hub.lock().unwrap().challenge = query["code_challenge"].to_owned();
    query["state"].to_owned()
}

async fn connect(state: &AppState, hub: &Shared, cookie: &str) {
    let back = go_to_github(state, hub, cookie).await;
    let (_, to, _) = get(state, &format!("/github/callback?code=good&state={back}"), cookie).await;
    assert_eq!(to, "/github");
}

fn names(state: &AppState) -> Vec<String> {
    let repos = state.github_repos().unwrap();
    repos.into_iter().map(|r| r.name).collect()
}

fn delivery(event: &str, body: &str, signature: Option<&str>) -> Request<Body> {
    let mut request = Request::post("/github/webhook").header("x-github-event", event);
    if let Some(signature) = signature {
        request = request.header("x-hub-signature-256", signature);
    }
    request.body(Body::from(body.to_owned())).unwrap()
}

fn signed(event: &str, body: &str) -> Request<Body> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, SECRET.as_bytes());
    let hex: String = hmac::sign(&key, body.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    delivery(event, body, Some(&format!("sha256={hex}")))
}

async fn checks_reach(hub: &Shared, n: u32) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while hub.lock().unwrap().checks < n {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("GitHub was checked");
}

#[tokio::test]
async fn connecting_brings_in_the_account_and_its_repositories() {
    let (state, hub) = start().await;
    let cookie = sign_in(&state).await;
    let (_, _, html) = get(&state, "/github", &cookie).await;
    assert!(html.contains(r#"href="/github/connect""#));

    connect(&state, &hub, &cookie).await;
    let account = state.github_account().unwrap().unwrap();
    assert_eq!((account.login.as_str(), account.signed_out), ("octocat", false));
    assert_eq!(names(&state), ["octocat/one", "octocat/two"]);
    let (_, _, html) = get(&state, "/github", &cookie).await;
    assert!(html.contains("Connected as octocat") && html.contains("octocat/two"));
    assert!(!html.contains("access-1") && !html.contains("refresh-1"));
}

#[tokio::test]
async fn only_a_sign_in_this_browser_started_is_accepted() {
    let (state, hub) = start().await;
    let (cookie, other) = (sign_in(&state).await, sign_in(&state).await);
    let back = go_to_github(&state, &hub, &cookie).await;
    for (query, who) in [
        ("code=good".to_owned(), &cookie),
        ("code=good&state=made-up".to_owned(), &cookie),
        (format!("code=good&state={back}"), &other),
        ("error=access_denied".to_owned(), &cookie),
    ] {
        let (_, to, _) = get(&state, &format!("/github/callback?{query}"), who).await;
        assert_eq!(to, "/github?said=failed", "{query}");
    }
    // After installing the app, GitHub sends a code nobody here asked for.
    let installed = "/github/callback?code=good&installation_id=1&setup_action=install";
    let (_, to, _) = get(&state, installed, &cookie).await;
    assert_eq!(to, "/github?said=installed");
    assert_eq!(hub.lock().unwrap().minted, 0, "no code was traded");
    assert_eq!(state.github_account().unwrap(), None);

    // A state works once, even when GitHub refuses the code.
    let path = format!("/github/callback?code=bad&state={back}");
    assert_eq!(get(&state, &path, &cookie).await.1, "/github?said=failed");
    let path = format!("/github/callback?code=good&state={back}");
    assert_eq!(get(&state, &path, &cookie).await.1, "/github?said=failed");
    assert_eq!(state.github_account().unwrap(), None);

    // Once connected, installing on more repositories only checks again.
    connect(&state, &hub, &cookie).await;
    hub.lock().unwrap().repos.push(vec![repo(3, "acme/three")]);
    assert_eq!(get(&state, installed, &cookie).await.1, "/github");
    assert_eq!(names(&state), ["acme/three", "octocat/one", "octocat/two"]);
}

#[tokio::test]
async fn strangers_and_servers_without_an_app_get_nothing() {
    let (state, _hub) = start().await;
    let (_, to, _) = get(&state, "/github", "").await;
    assert_eq!(to, "/login");
    assert_eq!(get(&state, "/github/connect", "").await.1, "/login");
    assert_eq!(get(&state, "/github/callback?code=good", "").await.1, "/login");
    for path in ["/github/check", "/github/disconnect"] {
        assert_eq!(post(&state, path, "", "").await.1, "/login");
    }
    assert_eq!(post(&state, "/github/repos/1", "all=true", "").await.1, "/login");

    let plain = AppState::in_memory().unwrap();
    let cookie = sign_in(&plain).await;
    let (status, _, html) = get(&plain, "/github", &cookie).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("docs/github-app.md"));
    assert_eq!(
        get(&plain, "/github/connect", &cookie).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&plain, signed("issues", "{}")).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn every_page_of_repositories_is_read_and_choices_survive_a_check() {
    let (state, hub) = start().await;
    let many: Vec<_> = (0..205).map(|i| repo(i, &format!("octocat/r{i:03}"))).collect();
    // A full last page: one more request finds it empty.
    let more: Vec<_> = (300..400).map(|i| repo(i, &format!("acme/r{i}"))).collect();
    hub.lock().unwrap().repos = vec![many, more];
    let cookie = sign_in(&state).await;
    connect(&state, &hub, &cookie).await;
    assert_eq!(names(&state).len(), 305);

    assert_eq!(
        post(&state, "/github/repos/204", "all=true", &cookie).await.1,
        "/github"
    );
    let missing = post(&state, "/github/repos/999", "all=true", &cookie).await.0;
    assert_eq!(missing, StatusCode::NOT_FOUND);
    // Renamed, and others gone.
    hub.lock().unwrap().repos = vec![vec![repo(204, "octocat/<b>new"), repo(5, "octocat/r005")]];
    state.check_github().await;
    let repos = state.github_repos().unwrap();
    let found: Vec<_> = repos.iter().map(|r| (r.id, r.all_issues)).collect();
    assert_eq!(found, [(204, true), (5, false)]);
    let (_, _, html) = get(&state, "/github", &cookie).await;
    assert!(html.contains("octocat/&lt;b&gt;new") && !html.contains("<b>new"));

    // GitHub down: what was known stays, and the page says so.
    hub.lock().unwrap().down = true;
    assert_eq!(post(&state, "/github/check", "", &cookie).await.1, "/github");
    assert_eq!(state.github_repos().unwrap(), repos);
    let (_, _, html) = get(&state, "/github", &cookie).await;
    assert!(html.contains("GitHub answered 502"));
    assert!(!state.github_account().unwrap().unwrap().signed_out);
}

#[tokio::test]
async fn tokens_are_renewed_once_and_a_refused_one_asks_to_sign_in_again() {
    let (state, hub) = start().await;
    let cookie = sign_in(&state).await;
    hub.lock().unwrap().expires_in = 60;
    connect(&state, &hub, &cookie).await;
    // About to end, so already renewed by the check that follows connecting.
    assert_eq!(hub.lock().unwrap().renewals, 1);

    // A refresh token works once: checks at the same time must not both use it.
    hub.lock().unwrap().expires_in = 28_800;
    tokio::join!(state.check_github(), state.check_github(), state.check_github());
    assert_eq!(hub.lock().unwrap().renewals, 2);
    assert!(!state.github_account().unwrap().unwrap().signed_out);

    // Ended early by GitHub: the refresh token still works.
    hub.lock().unwrap().access = "ended".into();
    state.check_github().await;
    assert_eq!(hub.lock().unwrap().renewals, 3);
    assert!(!state.github_account().unwrap().unwrap().signed_out);

    // The app's own keys are wrong: signing in again wouldn't help, putting them right does.
    hub.lock().unwrap().access = "ended".into();
    for error in ["incorrect_client_credentials", "Not Found"] {
        hub.lock().unwrap().refuses = Some(error);
        state.check_github().await;
        assert!(!state.github_account().unwrap().unwrap().signed_out, "{error}");
        let (_, _, html) = get(&state, "/github", &cookie).await;
        assert!(html.contains(error));
    }
    hub.lock().unwrap().refuses = None;
    state.check_github().await;
    assert_eq!(hub.lock().unwrap().renewals, 4);

    // Taken back at GitHub: both are refused.
    post(&state, "/github/repos/2", "all=true", &cookie).await;
    {
        let mut hub = hub.lock().unwrap();
        hub.access = "revoked".into();
        hub.refresh = "revoked".into();
    }
    state.check_github().await;
    assert!(state.github_account().unwrap().unwrap().signed_out);
    let (_, _, html) = get(&state, "/github", &cookie).await;
    assert!(html.contains("Sign in again"));

    connect(&state, &hub, &cookie).await;
    let picked = |state: &AppState| state.github_repos().unwrap().iter().any(|r| r.all_issues);
    assert!(picked(&state), "signing in again keeps the choices");

    // As someone else: they start afresh.
    hub.lock().unwrap().user = (8, "hubot");
    connect(&state, &hub, &cookie).await;
    assert_eq!(state.github_account().unwrap().unwrap().login, "hubot");
    assert!(!picked(&state));
}

#[tokio::test]
async fn disconnecting_forgets_everything_and_takes_the_access_back() {
    let (state, hub) = start().await;
    let cookie = sign_in(&state).await;
    connect(&state, &hub, &cookie).await;
    let (_, to, _) = post(&state, "/github/disconnect", "", &cookie).await;
    assert_eq!(to, "/github?said=gone");
    assert_eq!(hub.lock().unwrap().revoked, ["access-1"]);
    assert_eq!(state.github_account().unwrap(), None);
    assert_eq!(names(&state), [""; 0]);

    connect(&state, &hub, &cookie).await;
    hub.lock().unwrap().down = true;
    let (_, to, _) = post(&state, "/github/disconnect", "", &cookie).await;
    assert_eq!(to, "/github?said=kept", "GitHub didn't confirm");
    assert_eq!(state.github_account().unwrap(), None);
}

#[tokio::test]
async fn a_webhook_needs_githubs_signature() {
    let (state, _hub) = start().await;
    // The example in GitHub's docs, "Validating webhook deliveries".
    let good = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
    let body = "Hello, World!";
    let status = send(&state, delivery("issues", body, Some(good))).await.0;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(send(&state, signed("issues", body)).await.0, StatusCode::ACCEPTED);

    let changed = good.replace("757", "857");
    for signature in [
        None,
        Some(""),
        Some("sha256="),
        Some("sha256=é"),
        Some(&good[7..]),
        Some(&good[..good.len() - 2]),
        Some(changed.as_str()),
    ] {
        let status = send(&state, delivery("issues", body, signature)).await.0;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{signature:?}");
    }
    let status = send(&state, delivery("issues", "Hello, World?", Some(good)))
        .await
        .0;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn webhooks_set_off_one_check_and_a_start_catches_up() {
    let (state, hub) = start().await;
    let cookie = sign_in(&state).await;
    connect(&state, &hub, &cookie).await;

    // Changed while the server was down: no delivery comes for it.
    hub.lock().unwrap().repos[0].push(repo(3, "octocat/missed"));
    let before = hub.lock().unwrap().checks;
    tokio::spawn(state.clone().follow_github());
    checks_reach(&hub, before + 1).await;

    hub.lock().unwrap().repos[0].push(repo(4, "octocat/new"));
    // One of them sent again.
    for _ in 0..5 {
        send(&state, signed("installation_repositories", "{}")).await;
    }
    checks_reach(&hub, before + 2).await;
    // A ping, or a delivery that isn't GitHub's, sets off nothing.
    send(&state, signed("ping", "{}")).await;
    send(&state, delivery("issues", "{}", Some("sha256=00"))).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(hub.lock().unwrap().checks, before + 2);
    assert_eq!(names(&state).len(), 4);
}

#[test]
fn the_app_is_set_up_from_the_environment() {
    let with = |vars: &[(&str, &str)]| {
        let vars: HashMap<String, String> = vars.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        GithubConfig::from_vars(|name| vars.get(name).cloned())
    };
    let url = ("NOT_PUBLIC_URL", "https://not.example.com/");
    let (id, secret) = (("NOT_GITHUB_CLIENT_ID", "id"), ("NOT_GITHUB_CLIENT_SECRET", "s"));
    let hook = ("NOT_GITHUB_WEBHOOK_SECRET", " w\n");
    assert!(with(&[url]).unwrap().is_none());
    assert!(with(&[url, ("NOT_GITHUB_CLIENT_ID", "")]).unwrap().is_none());
    let config = with(&[url, id, secret, hook]).unwrap().unwrap();
    assert_eq!(config.public_url, "https://not.example.com");
    assert_eq!(config.webhook_secret, "w");
    // Without a webhook secret, anyone could sign: it must not start.
    let error = |vars: &[(&str, &str)]| with(vars).err().unwrap();
    assert!(error(&[url, id, secret]).contains("NOT_GITHUB_WEBHOOK_SECRET"));
    assert!(error(&[id, secret, hook]).contains("NOT_PUBLIC_URL"));
}
