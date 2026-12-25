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
use not_core::date::Date;
use not_core::{Store, SyncClient, Task};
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
    /// Public ones without the app.
    public: Vec<(i64, String, bool)>,
    issues: Vec<Issue>,
    /// What a search finds, by repository name and number; by default what's true.
    search: Option<Vec<(&'static str, u64)>>,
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
    /// Issues, pull requests and repositories read without signing in, and whether that is allowed.
    anonymous: u32,
    limited: bool,
    /// What opening an issue answers, and whether it's opened then.
    opening: Option<(StatusCode, bool)>,
    /// Whether the owner can be assigned what they open.
    cant_assign: bool,
    revoked: Vec<String>,
    /// Private ones without the app, for a personal access token only.
    private: Vec<(i64, String, bool)>,
    /// The personal access token it accepts, whose it is, and the scopes of a classic one.
    pat: (&'static str, (i64, &'static str), Option<&'static str>),
    /// What everything but `/user` answers to that token.
    pat_answers: Option<StatusCode>,
}

#[derive(Clone)]
struct Issue {
    repo: i64,
    number: u64,
    title: String,
    open: bool,
    /// Assigned to user 7.
    mine: bool,
    pull_request: bool,
    draft: bool,
    /// Asked to review it.
    reviewers: Vec<i64>,
    /// Deleted at GitHub.
    gone: bool,
    /// Of one opened through the API.
    body: Option<String>,
    /// Stands in for `updated_at`.
    version: u32,
}

fn issue(repo: i64, number: u64, title: &str, mine: bool) -> Issue {
    Issue {
        repo,
        number,
        title: title.into(),
        open: true,
        mine,
        pull_request: false,
        draft: false,
        reviewers: Vec::new(),
        gone: false,
        body: None,
        version: 0,
    }
}

type Shared = Arc<Mutex<Hub>>;

impl Hub {
    fn all_repos(&self) -> impl Iterator<Item = &(i64, String, bool)> {
        self.repos
            .iter()
            .flatten()
            .chain(&self.public)
            .chain(&self.private)
    }

    fn mint(&mut self) -> Json<Value> {
        self.minted += 1;
        self.access = format!("access-{}", self.minted);
        self.refresh = format!("refresh-{}", self.minted);
        Json(json!({
            "access_token": self.access, "expires_in": self.expires_in,
            "refresh_token": self.refresh, "token_type": "bearer",
        }))
    }

    fn issue_json(&self, i: &Issue) -> Value {
        let (id, name, private) = self.all_repos().find(|r| r.0 == i.repo).unwrap();
        let mut out = json!({
            "id": i.repo * 1000 + i.number as i64, "number": i.number, "title": i.title,
            "state": if i.open { "open" } else { "closed" },
            "html_url": format!("https://github.com/{name}/{}/{}", if i.pull_request { "pull" } else { "issues" }, i.number),
            "created_at": format!("{}-01-{:02}T00:00:00Z", if i.body.is_some() { 2999 } else { 2026 }, i.number),
            "body": i.body,
            "assignees": if i.mine { json!([{ "id": 7, "login": "octocat" }]) } else { json!([]) },
            "repository": { "id": id, "full_name": name, "private": private },
        });
        if i.pull_request {
            out["pull_request"] = json!({ "url": "x" });
        }
        out
    }

    fn open_issues(&self, which: impl Fn(&Issue) -> bool) -> Vec<Value> {
        let open = self.issues.iter().filter(|i| i.open && !i.gone && which(i));
        open.map(|i| self.issue_json(i)).collect()
    }

    /// The repository `name`, if who asks can read it. Without signing in, that's any public one; the
    /// app's token is only for those with the app.
    fn readable(&mut self, headers: &HeaderMap, name: &str) -> Result<i64, StatusCode> {
        if self.by_pat(headers)? {
            let found = self.public.iter().chain(&self.private).find(|r| r.1 == name);
            return Ok(found.ok_or(StatusCode::NOT_FOUND)?.0);
        }
        let signed_in = headers.contains_key(header::AUTHORIZATION);
        if signed_in {
            self.accepts(headers)?;
        } else if self.limited {
            return Err(StatusCode::FORBIDDEN);
        } else {
            self.anonymous += 1;
        }
        let with_app = self.repos.iter().flatten().filter(|_| signed_in);
        let public = self.public.iter().filter(|_| !signed_in);
        let found = with_app.chain(public).find(|r| r.1 == name);
        Ok(found.ok_or(StatusCode::NOT_FOUND)?.0)
    }

    /// Whether the personal access token asks.
    fn by_pat(&self, headers: &HeaderMap) -> Result<bool, StatusCode> {
        let sent = headers.get(header::AUTHORIZATION).map(|v| v.to_str().unwrap());
        if sent != Some(&format!("Bearer {}", self.pat.0)) {
            return Ok(false);
        }
        self.pat_answers.map_or(Ok(true), Err)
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

async fn user(State(hub): State<Shared>, headers: HeaderMap) -> Result<Response, StatusCode> {
    let hub = hub.lock().unwrap();
    if headers[header::AUTHORIZATION] == format!("Bearer {}", hub.pat.0) {
        let (_, (id, login), scopes) = hub.pat;
        let mut answer = Json(json!({ "id": id, "login": login })).into_response();
        if let Some(scopes) = scopes {
            answer
                .headers_mut()
                .insert("x-oauth-scopes", scopes.parse().unwrap());
        }
        return Ok(answer);
    }
    hub.accepts(&headers)?;
    Ok(Json(json!({ "id": hub.user.0, "login": hub.user.1 })).into_response())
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

type Answer = Result<Json<Value>, StatusCode>;

async fn assigned(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    let hub = hub.lock().unwrap();
    assert_eq!((q["filter"].as_str(), q["state"].as_str()), ("assigned", "open"));
    if hub.by_pat(&headers)? {
        return Ok(Json(page_of(&hub.open_issues(|i| i.mine), &q).into()));
    }
    hub.accepts(&headers)?;
    let with_app = |i: &Issue| hub.repos.iter().flatten().any(|r| r.0 == i.repo);
    Ok(Json(
        page_of(&hub.open_issues(|i| i.mine && with_app(i)), &q).into(),
    ))
}

async fn of_repo(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    let hub = hub.lock().unwrap();
    hub.accepts(&headers)?;
    let name = format!("{owner}/{name}");
    let repo = hub.all_repos().find(|r| r.1 == name);
    let id = repo.ok_or(StatusCode::NOT_FOUND)?.0;
    if q.contains_key("creator") {
        assert_eq!((q["state"].as_str(), q["creator"].as_str()), ("all", "octocat"));
        assert!(q["since"].ends_with('Z'));
        let made = hub.issues.iter().filter(|i| i.repo == id && i.body.is_some());
        let made: Vec<Value> = made.map(|i| hub.issue_json(i)).collect();
        return Ok(Json(page_of(&made, &q).into()));
    }
    Ok(Json(page_of(&hub.open_issues(|i| i.repo == id), &q).into()))
}

async fn open_one(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    Json(sent): Json<Value>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    let mut hub = hub.lock().unwrap();
    let id = hub.readable(&headers, &format!("{owner}/{name}"))?;
    assert_eq!(sent["assignees"], json!(["octocat"]));
    let opening = hub.opening;
    if let Some((status, false)) = opening {
        return Err(status);
    }
    let made = Issue {
        body: Some(sent["body"].as_str().unwrap().to_owned()),
        ..issue(
            id,
            20 + hub.issues.len() as u64,
            sent["title"].as_str().unwrap(),
            !hub.cant_assign,
        )
    };
    let answer = hub.issue_json(&made);
    hub.issues.push(made);
    match opening {
        Some((status, _)) => Err(status),
        None => Ok((StatusCode::CREATED, Json(answer))),
    }
}

async fn one_issue(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((owner, name, number)): Path<(String, String, u64)>,
) -> Answer {
    let mut hub = hub.lock().unwrap();
    let id = hub.readable(&headers, &format!("{owner}/{name}"))?;
    let found = hub.issues.iter().find(|i| (i.repo, i.number) == (id, number));
    match found {
        Some(i) if !i.gone => Ok(Json(hub.issue_json(i))),
        _ => Err(StatusCode::GONE),
    }
}

async fn search(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    let hub = hub.lock().unwrap();
    let signed_in = headers.contains_key(header::AUTHORIZATION);
    let by_pat = hub.by_pat(&headers)?;
    if by_pat {
        assert_eq!(
            q["q"],
            "is:pull-request is:open draft:false user-review-requested:@me is:private"
        );
    } else if signed_in {
        hub.accepts(&headers)?;
    } else if hub.limited {
        return Err(StatusCode::FORBIDDEN);
    }
    let reviews = match (q["q"].as_str(), signed_in) {
        _ if by_pat => true,
        ("is:pull-request is:open draft:false user-review-requested:@me", true)
        | ("is:pull-request is:open draft:false user-review-requested:octocat", false) => true,
        ("is:issue is:open assignee:octocat", false) => false,
        other => panic!("{other:?}"),
    };
    let repos: Vec<_> = if by_pat {
        hub.all_repos().filter(|r| r.2).collect()
    } else if signed_in {
        hub.repos.iter().flatten().collect()
    } else {
        hub.public.iter().collect()
    };
    let true_now = || {
        let waiting = |i: &&Issue| {
            let asked = i.pull_request && !i.draft && i.reviewers.contains(&7);
            i.open && !i.gone && if reviews { asked } else { i.mine && !i.pull_request }
        };
        let found = hub.issues.iter().filter(waiting);
        found
            .filter_map(|i| Some((repos.iter().find(|r| r.0 == i.repo)?.1.clone(), i.number)))
            .collect()
    };
    let found: Vec<(String, u64)> = match &hub.search {
        Some(found) => found.iter().map(|(name, n)| ((*name).to_owned(), *n)).collect(),
        None => true_now(),
    };
    let updated = |name: &str, number| {
        let id = hub.all_repos().find(|r| r.1 == name).map(|r| r.0);
        let issue = hub
            .issues
            .iter()
            .find(|i| (Some(i.repo), i.number) == (id, number));
        issue.map_or(0, |i| i.version)
    };
    let items: Vec<Value> = found
        .iter()
        .map(|(name, n)| {
            json!({ "number": n, "repository_url": format!("https://api.github.com/repos/{name}"),
                "updated_at": updated(name, *n).to_string() })
        })
        .collect();
    Ok(Json(
        json!({ "total_count": items.len(), "items": page_of(&items, &q) }),
    ))
}

async fn one_repo(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
) -> Answer {
    let name = format!("{owner}/{name}");
    let mut hub = hub.lock().unwrap();
    let id = hub.readable(&headers, &name)?;
    let private = hub.all_repos().find(|r| r.0 == id).unwrap().2;
    Ok(Json(json!({ "id": id, "full_name": name, "private": private })))
}

async fn one_pull(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((owner, name, number)): Path<(String, String, u64)>,
) -> Answer {
    let mut hub = hub.lock().unwrap();
    let id = hub.readable(&headers, &format!("{owner}/{name}"))?;
    let found = hub.issues.iter().find(|i| (i.repo, i.number) == (id, number));
    let pull = found.filter(|i| i.pull_request && !i.gone);
    let pull = pull.ok_or(StatusCode::NOT_FOUND)?;
    let mut out = hub.issue_json(pull);
    let fields = out.as_object_mut().unwrap();
    fields.remove("pull_request");
    fields.remove("repository");
    fields.insert("draft".into(), pull.draft.into());
    let reviewers = pull.reviewers.iter().map(|id| json!({ "id": id, "login": "x" }));
    fields.insert("requested_reviewers".into(), reviewers.collect());
    Ok(Json(out))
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
        public: Vec::new(),
        issues: Vec::new(),
        search: None,
        access: String::new(),
        refresh: String::new(),
        minted: 0,
        expires_in: 28_800,
        challenge: String::new(),
        down: false,
        renewals: 0,
        refuses: None,
        checks: 0,
        anonymous: 0,
        limited: false,
        opening: None,
        cant_assign: false,
        revoked: Vec::new(),
        private: Vec::new(),
        pat: ("", (7, "octocat"), None),
        pat_answers: None,
    }));
    let router = Router::new()
        .route("/login/oauth/access_token", on_post(token))
        .route("/user", on_get(user))
        .route("/user/installations", on_get(installations))
        .route("/user/installations/{id}/repositories", on_get(repositories))
        .route("/issues", on_get(assigned))
        .route("/repos/{owner}/{name}", on_get(one_repo))
        .route("/repos/{owner}/{name}/issues", on_get(of_repo).post(open_one))
        .route("/repos/{owner}/{name}/issues/{number}", on_get(one_issue))
        .route("/repos/{owner}/{name}/pulls/{number}", on_get(one_pull))
        .route("/search/issues", on_get(search))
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

/// The `state` an app's sign-in link comes back with.
async fn go_from_app(phone: &Phone, hub: &Shared) -> String {
    let url = phone.client.connect_github().await.unwrap();
    let (_, query) = url.split_once('?').unwrap();
    let query: HashMap<&str, &str> = query.split('&').map(|p| p.split_once('=').unwrap()).collect();
    hub.lock().unwrap().challenge = query["code_challenge"].to_owned();
    query["state"].to_owned()
}

#[tokio::test]
async fn an_app_connects_through_a_browser_that_isnt_signed_in() {
    let (state, hub) = start().await;
    let phone = Phone::new(&state).await;
    let before = phone.client.github_settings().await.unwrap();
    assert!(before.available && before.login.is_none() && before.repos.is_empty());

    // Refused at GitHub: the link is used up.
    let back = go_from_app(&phone, &hub).await;
    let refused = format!("/github/callback?error=access_denied&state={back}");
    assert!(
        get(&state, &refused, "")
            .await
            .2
            .contains("GitHub isn't connected")
    );
    let late = format!("/github/callback?code=good&state={back}");
    assert_eq!(get(&state, &late, "").await.1, "/login");
    assert_eq!(state.github_account().unwrap(), None);

    let back = go_from_app(&phone, &hub).await;
    let path = format!("/github/callback?code=good&state={back}");
    let (status, _, html) = get(&state, &path, "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("GitHub is connected"));
    assert!(!html.contains("octocat"), "it may be anyone's browser");
    assert_eq!(get(&state, &path, "").await.1, "/login", "works once");

    let now = phone.client.github_settings().await.unwrap();
    assert_eq!(now.login.as_deref(), Some("octocat"));
    assert!(now.checked_at.is_some() && now.problem.is_none() && !now.signed_out);
    assert_eq!(now.repos.len(), 2);

    // Installing on more repositories ends in the same browser.
    let installed = "/github/callback?code=good&installation_id=1&setup_action=install";
    assert!(
        get(&state, installed, "")
            .await
            .2
            .contains("The app is installed")
    );
    assert_eq!(hub.lock().unwrap().minted, 1, "its code isn't used");
}

#[tokio::test]
async fn a_sign_in_ends_where_it_was_started() {
    let (state, hub) = start().await;
    let phone = Phone::new(&state).await;
    let cookie = sign_in(&state).await;
    // One started in the web pages needs its browser's session.
    let back = go_to_github(&state, &hub, &cookie).await;
    let path = format!("/github/callback?code=good&state={back}");
    assert_eq!(get(&state, &path, "").await.1, "/login");
    assert_eq!(state.github_account().unwrap(), None);

    // One started on a phone removed since connects nothing.
    let back = go_from_app(&phone, &hub).await;
    let device = state
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.name == "Phone")
        .unwrap();
    assert!(state.revoke(device.id).unwrap());
    let path = format!("/github/callback?code=good&state={back}");
    assert!(get(&state, &path, "").await.2.contains("GitHub isn't connected"));
    assert_eq!(hub.lock().unwrap().minted, 0, "no code was traded");
}

#[tokio::test]
async fn an_app_chooses_repositories_checks_and_disconnects() {
    let (state, hub) = start().await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &sign_in(&state).await).await;
    phone.client.choose_github_repo(2, true).await.unwrap();
    let repos = phone.client.github_settings().await.unwrap().repos;
    assert_eq!(
        repos.iter().map(|r| r.all_issues).collect::<Vec<_>>(),
        [false, true]
    );
    phone.client.choose_github_repo(2, false).await.unwrap();
    assert!(!phone.client.github_settings().await.unwrap().repos[1].all_issues);
    let gone = phone.client.choose_github_repo(9, true).await.unwrap_err();
    assert!(gone.to_string().contains("no longer installed"), "{gone}");

    hub.lock().unwrap().repos.push(vec![repo(3, "acme/three")]);
    assert_eq!(
        phone.client.check_github().await.unwrap().repos[0].name,
        "acme/three"
    );
    hub.lock().unwrap().down = true;
    assert!(phone.client.check_github().await.unwrap().problem.is_some());
    hub.lock().unwrap().down = false;

    assert!(phone.client.disconnect_github().await.unwrap());
    assert_eq!(phone.client.github_settings().await.unwrap().login, None);
    assert_eq!(state.github_account().unwrap(), None);
}

#[tokio::test]
async fn apps_are_told_when_the_server_has_no_github_app() {
    let phone = Phone::new(&AppState::in_memory().unwrap()).await;
    assert!(!phone.client.github_settings().await.unwrap().available);
    let refused = phone.client.connect_github().await.unwrap_err();
    assert!(
        refused.to_string().contains("isn't set up for GitHub"),
        "{refused}"
    );
    let (state, _hub) = start().await;
    for (method, path) in [
        ("GET", "settings"),
        ("POST", "check"),
        ("POST", "connect"),
        ("POST", "disconnect"),
        ("PUT", "repos/1"),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(format!("/v1/github/{path}"));
        let (status, ..) = send(&state, request.body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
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

// ---- issues ---------------------------------------------------------------------------------------

/// A phone paired with the server.
struct Phone {
    store: Store,
    client: SyncClient,
}

impl Phone {
    async fn new(state: &AppState) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = not_server::router(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let code = state.create_pairing_code().unwrap().code;
        Self {
            store: Store::open_in_memory().unwrap(),
            client: SyncClient::from_credentials(&SyncClient::pair(&base, &code, "Phone").await.unwrap()),
        }
    }

    async fn tasks(&self) -> Vec<Task> {
        self.client.sync(&self.store).await.unwrap();
        self.store.all_tasks().unwrap()
    }

    async fn titles(&self) -> Vec<String> {
        self.tasks().await.into_iter().map(|t| t.title).collect()
    }

    async fn task(&self, title: &str) -> Task {
        let tasks = self.tasks().await;
        tasks.into_iter().find(|t| t.title == title).unwrap()
    }
}

fn change(hub: &Shared, number: u64, change: impl FnOnce(&mut Issue)) {
    let mut hub = hub.lock().unwrap();
    let issue = hub.issues.iter_mut().find(|i| i.number == number).unwrap();
    let version = issue.version + 1;
    change(issue);
    issue.version = version;
}

#[tokio::test]
async fn issues_become_tasks_on_every_device() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![
        issue(1, 1, "mine", true),
        issue(1, 2, "someone's", false),
        issue(2, 3, "also mine", true),
        Issue {
            pull_request: true,
            ..issue(1, 4, "a pull request", true)
        },
        issue(2, 5, "theirs", false),
    ];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    assert_eq!(phone.titles().await, ["also mine", "mine"], "newest first");
    let task = phone.task("mine").await;
    assert_eq!(task.tags, ["github", "issue", "one"]);
    let link = task.link.unwrap();
    assert_eq!((link.repo.as_str(), link.number), ("octocat/one", 1));
    assert_eq!(link.url, "https://github.com/octocat/one/issues/1");

    // All of a repository's.
    post(&state, "/github/repos/2", "all=true", &cookie).await;
    state.check_github().await;
    assert_eq!(phone.titles().await.len(), 3);

    // Closed, renamed, unassigned (in a repository picked or not), deleted.
    change(&hub, 3, |i| i.mine = false);
    change(&hub, 1, |i| i.open = false);
    change(&hub, 5, |i| i.title = "renamed".into());
    state.check_github().await;
    assert!(phone.task("mine").await.completed_at.is_some());
    assert_eq!(phone.titles().await.len(), 3, "still wanted");
    assert!(phone.titles().await.contains(&"renamed".to_owned()));
    change(&hub, 1, |i| i.open = true);
    state.check_github().await;
    assert!(phone.task("mine").await.completed_at.is_none(), "reopened");
    change(&hub, 1, |i| i.mine = false);
    change(&hub, 3, |i| i.gone = true);
    state.check_github().await;
    assert_eq!(phone.titles().await, ["renamed", "also mine"], "one unassigned");
    assert_eq!(phone.store.trash().unwrap().len(), 1);

    // Where the app no longer is, nothing is known: the tasks stay.
    hub.lock().unwrap().repos = vec![vec![repo(1, "octocat/one")]];
    state.check_github().await;
    assert_eq!(phone.titles().await.len(), 2);

    // Half an answer changes nothing.
    hub.lock().unwrap().down = true;
    state.check_github().await;
    assert_eq!(phone.titles().await.len(), 2);
}

fn review(repo: i64, number: u64, title: &str) -> Issue {
    Issue {
        pull_request: true,
        reviewers: vec![7],
        ..issue(repo, number, title, false)
    }
}

#[tokio::test]
async fn reviews_asked_of_the_owner_become_tasks() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![
        issue(1, 1, "an issue", true),
        review(1, 2, "to review"),
        Issue {
            draft: true,
            ..review(1, 3, "a draft")
        },
        Issue {
            reviewers: vec![8],
            ..review(2, 4, "someone else's")
        },
        review(2, 5, "also to review"),
    ];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    assert_eq!(
        phone.titles().await,
        ["also to review", "to review", "an issue"],
        "newest first"
    );
    let task = phone.task("to review").await;
    assert_eq!(task.tags, ["github", "one", "pr"]);
    let link = task.link.unwrap();
    assert_eq!(link.url, "https://github.com/octocat/one/pull/2");
    assert!(link.is_review());
    let (_, _, html) = get(&state, "/l/%23github", &cookie).await;
    assert!(html.contains("Done when you review on GitHub: to review"));
    assert!(html.contains("Closes on GitHub: an issue"));
    // A pill says which it is, in place of the tag.
    for says in ["PR", "issue"] {
        assert!(
            html.contains(&format!(r#"<span class="pill">{says}</span> #one"#)),
            "{html}"
        );
    }
    let (_, _, html) = get(&state, "/l/%23pr", &cookie).await;
    assert!(
        html.contains("to review") && !html.contains(r#"class="pill""#),
        "the list says it"
    );

    // Whatever ends the wait completes it, and being asked again reopens the same task.
    let ends: [fn(&mut Issue); 4] = [
        |i| i.reviewers.clear(),
        |i| i.reviewers = vec![8],
        |i| i.open = false,
        |i| i.draft = true,
    ];
    for end in ends {
        change(&hub, 2, end);
        state.check_github().await;
        assert!(phone.task("to review").await.completed_at.is_some());
        change(&hub, 2, |i| *i = review(1, 2, "to review"));
        state.check_github().await;
        let again = phone.task("to review").await;
        assert_eq!((again.id, again.completed_at), (task.id.clone(), None));
    }
    assert_eq!(phone.titles().await.len(), 3);

    // Every open issue of a repository doesn't mean every pull request, nor ends a review.
    post(&state, "/github/repos/1", "all=true", &cookie).await;
    state.check_github().await;
    assert_eq!(phone.titles().await.len(), 3);
    assert_eq!(phone.task("to review").await.completed_at, None);
}

#[tokio::test]
async fn public_repositories_dont_need_the_app() {
    let (state, hub) = start().await;
    {
        let mut hub = hub.lock().unwrap();
        hub.public = vec![repo(9, "rust-lang/rust")];
        hub.issues = vec![
            issue(1, 1, "with the app", true),
            issue(9, 2, "assigned", true),
            issue(9, 3, "someone's", false),
            review(9, 4, "to review"),
            issue(9, 5, "to be closed", true),
        ];
    }
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    let mut titles = phone.titles().await;
    titles.sort();
    assert_eq!(titles, ["assigned", "to be closed", "to review", "with the app"]);
    assert_eq!(phone.task("assigned").await.tags, ["github", "issue", "rust"]);
    assert_eq!(
        names(&state),
        ["octocat/one", "octocat/two"],
        "not one to choose from"
    );

    // GitHub answers few requests without signing in: nothing is read again until it changes.
    let read = || hub.lock().unwrap().anonymous;
    let before = read();
    state.check_github().await;
    assert_eq!(read(), before);
    change(&hub, 2, |i| i.title = "renamed".into());
    state.check_github().await;
    assert_eq!(read(), before + 1);
    assert!(phone.titles().await.contains(&"renamed".to_owned()));

    // Over the limit, what has the app still follows, and the rest stays.
    hub.lock().unwrap().limited = true;
    change(&hub, 1, |i| i.title = "still follows".into());
    change(&hub, 5, |i| i.open = false);
    state.check_github().await;
    assert!(phone.titles().await.contains(&"still follows".to_owned()));
    assert_eq!(phone.task("to be closed").await.completed_at, None);
    hub.lock().unwrap().limited = false;

    // What's no longer found is looked at: closed, reviewed and unassigned differ.
    change(&hub, 4, |i| i.reviewers.clear());
    change(&hub, 2, |i| i.mine = false);
    state.check_github().await;
    assert!(phone.task("to be closed").await.completed_at.is_some());
    assert!(phone.task("to review").await.completed_at.is_some());
    assert!(!phone.titles().await.contains(&"renamed".to_owned()));

    // A search that is behind doesn't reopen one.
    hub.lock().unwrap().search = Some(vec![("rust-lang/rust", 5)]);
    state.check_github().await;
    assert!(phone.task("to be closed").await.completed_at.is_some());

    // Installing the app there keeps the same tasks.
    {
        let mut hub = hub.lock().unwrap();
        hub.search = None;
        let moved = hub.public.remove(0);
        hub.repos[0].push(moved);
    }
    change(&hub, 5, |i| i.open = true);
    state.check_github().await;
    let titles = phone.titles().await;
    assert_eq!(titles.iter().filter(|t| *t == "to be closed").count(), 1);
    assert_eq!(phone.task("to be closed").await.completed_at, None);
}

#[tokio::test]
async fn a_search_that_is_behind_changes_no_task() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![review(1, 1, "waiting"), review(1, 2, "reviewed")];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    change(&hub, 2, |i| i.reviewers.clear());
    // Misses the first, still has the second, and finds one where the app isn't installed.
    hub.lock().unwrap().search = Some(vec![("octocat/one", 2), ("elsewhere/three", 1)]);
    state.check_github().await;
    assert_eq!(phone.task("waiting").await.completed_at, None);
    assert!(phone.task("reviewed").await.completed_at.is_some());
    assert_eq!(phone.titles().await.len(), 2);
}

fn opened(hub: &Shared) -> usize {
    hub.lock().unwrap().issues.len()
}

#[tokio::test]
async fn an_issue_is_opened_from_a_task() {
    let (state, hub) = start().await;
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    assert_eq!(phone.client.github().await.unwrap().account, None);
    connect(&state, &hub, &cookie).await;
    let github = phone.client.github().await.unwrap();
    assert_eq!(github.account.as_deref(), Some("octocat"));
    assert_eq!(github.repos[0].name, "octocat/one");

    let day = Date::parse("2026-11-08").unwrap();
    let id = phone.store.add_task("inbox", "Crash", day).unwrap();
    phone.store.set_notes(&id, "Often").unwrap();
    let ask = |task: &str| not_core::CreateIssue {
        task_id: task.to_owned(),
        repo_id: 1,
        title: "Crash".into(),
        body: "Often".into(),
    };
    // Not synced by hand: the client does.
    let made = phone.client.create_issue(&phone.store, &ask(&id)).await.unwrap();
    assert_eq!(made.name, "octocat/one#20");
    let task = phone.store.task_by_id(&id).unwrap();
    assert_eq!(task.link.unwrap().url, made.url, "the link came back at once");
    assert_eq!(task.notes, "Often");

    // Asked again, as after a lost answer: the same one. And a check doesn't bring it in again.
    let again = phone.client.create_issue(&phone.store, &ask(&id)).await.unwrap();
    assert_eq!((again, opened(&hub)), (made, 1));
    state.check_github().await;
    assert_eq!(phone.titles().await, ["Crash"]);
    change(&hub, 20, |i| i.open = false);
    state.check_github().await;
    assert!(phone.task("Crash").await.completed_at.is_some());

    // GitHub leaves out the assignee: not a reason to throw the task away.
    hub.lock().unwrap().cant_assign = true;
    let id = phone.store.add_task("inbox", "Other", day).unwrap();
    let other = not_core::CreateIssue {
        title: "Other".into(),
        ..ask(&id)
    };
    phone.client.create_issue(&phone.store, &other).await.unwrap();
    state.check_github().await;
    assert!(phone.task("Other").await.link.is_some());
}

#[tokio::test]
async fn a_lost_answer_never_opens_a_second_issue() {
    let (state, hub) = start().await;
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    let day = Date::parse("2026-11-08").unwrap();
    let open = async |title: &str| {
        let id = match phone
            .store
            .all_tasks()
            .unwrap()
            .into_iter()
            .find(|t| t.title == title)
        {
            Some(task) => task.id,
            None => phone.store.add_task("inbox", title, day).unwrap(),
        };
        let issue = not_core::CreateIssue {
            task_id: id,
            repo_id: 1,
            title: title.into(),
            body: "a\nb ".into(),
        };
        let made = phone.client.create_issue(&phone.store, &issue).await;
        made.map(|i| i.name).map_err(|e| e.to_string())
    };
    let answers = |answer| hub.lock().unwrap().opening = answer;

    // Opened, but the answer was lost: the next try finds it.
    answers(Some((StatusCode::BAD_GATEWAY, true)));
    let error = open("tried again").await.unwrap_err();
    assert!(error.contains("won't open a second one"), "{error}");
    answers(None);
    assert_eq!(open("tried again").await.unwrap(), "octocat/one#20");
    assert_eq!(opened(&hub), 1);

    // Without another try, the next check does, instead of bringing in a second task.
    answers(Some((StatusCode::BAD_GATEWAY, true)));
    open("left").await.unwrap_err();
    state.check_github().await;
    assert!(phone.task("left").await.link.is_some());
    assert_eq!(phone.titles().await.len(), 2);

    // Not opened: the next try does. The same text as another task's issue isn't taken for it.
    answers(Some((StatusCode::BAD_GATEWAY, false)));
    open("not opened").await.unwrap_err();
    answers(None);
    open("not opened").await.unwrap();
    assert_eq!(opened(&hub), 3);

    // Refused for good.
    answers(Some((StatusCode::FORBIDDEN, false)));
    let error = open("refused").await.unwrap_err();
    assert!(
        error.contains("doesn't let the app write issues in octocat/one"),
        "{error}"
    );
    assert_eq!(phone.task("refused").await.link, None);
}

/// Adds `input` in quick add, as shown and confirmed.
fn quick_add(phone: &Phone, input: &str) -> String {
    let day = Date::parse("2026-11-08").unwrap();
    let shown = phone.store.quick_add_repo("inbox", input, day, &[]).unwrap();
    phone
        .store
        .quick_add_confirmed("inbox", input, day, None, &[], shown.as_ref())
        .unwrap()
}

/// A connected server and a phone that knows its repositories: public `octocat/one`, private `octocat/two`.
async fn ready_to_quick_add() -> (AppState, Shared, Phone, String) {
    let (state, hub) = start().await;
    hub.lock().unwrap().repos[0][1].2 = true;
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    phone.tasks().await;
    (state, hub, phone, cookie)
}

fn refusal(task: &Task) -> &str {
    match &task.issue {
        Some(not_core::IssueWait::Refused(why)) => why,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn quick_add_opens_an_issue_once_the_server_hears_of_it() {
    let (state, hub, phone, _) = ready_to_quick_add().await;
    let before = hub.lock().unwrap().checks;
    tokio::spawn(state.clone().follow_github());
    checks_reach(&hub, before + 1).await;

    quick_add(&phone, "Crash tomorrow @octocat/one");
    quick_add(&phone, "Leak @octocat/two");
    tokio::time::timeout(Duration::from_secs(20), async {
        while phone.tasks().await.iter().any(|t| t.link.is_none()) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("opened");
    assert_eq!(hub.lock().unwrap().checks, before + 1, "without a check");
    let issues: Vec<_> = {
        let hub = hub.lock().unwrap();
        hub.issues
            .iter()
            .map(|i| (i.repo, i.title.clone(), i.body.clone()))
            .collect()
    };
    let mut titles = issues.clone();
    titles.sort();
    assert_eq!(
        titles,
        [
            (1, "Crash".into(), Some(String::new())),
            (2, "Leak".into(), Some(String::new()))
        ]
    );
    assert_eq!(phone.task("Crash").await.issue, None);
    state.check_github().await;
    assert_eq!(
        (phone.tasks().await.len(), opened(&hub)),
        (2, 2),
        "not brought in again"
    );
}

#[tokio::test]
async fn quick_add_never_publishes_what_was_confirmed_as_private() {
    let (state, hub, phone, _) = ready_to_quick_add().await;
    quick_add(&phone, "Leak @octocat/two");
    phone.tasks().await;
    // The server last heard it was private.
    hub.lock().unwrap().repos[0][1].2 = false;
    let store = phone.task("Leak").await;
    assert_eq!(store.issue, Some(not_core::IssueWait::Waiting));
    state.check_github().await;
    let task = phone.task("Leak").await;
    assert!(
        refusal(&task).contains("octocat/two has become public"),
        "{task:?}"
    );
    assert_eq!((task.link, opened(&hub)), (None, 0));

    // Still wanted: asked for on its own, now that it's known to be public.
    let request = not_core::CreateIssue {
        task_id: task.id,
        repo_id: 2,
        title: "Leak".into(),
        body: String::new(),
    };
    phone.client.create_issue(&phone.store, &request).await.unwrap();
    let task = phone.task("Leak").await;
    assert!(task.link.is_some() && task.issue.is_none());
}

#[tokio::test]
async fn quick_add_waits_or_says_why_when_github_doesnt_open_it() {
    let (state, hub, phone, cookie) = ready_to_quick_add().await;
    let answers = |answer| hub.lock().unwrap().opening = answer;

    // Opened, but the answer was lost: found by the next check.
    answers(Some((StatusCode::BAD_GATEWAY, true)));
    quick_add(&phone, "Lost @octocat/one");
    phone.tasks().await;
    state.check_github().await;
    assert_eq!(phone.task("Lost").await.issue, Some(not_core::IssueWait::Waiting));
    answers(None);
    state.check_github().await;
    assert!(phone.task("Lost").await.link.is_some());
    assert_eq!((opened(&hub), phone.tasks().await.len()), (1, 1));

    // GitHub is down: later.
    answers(Some((StatusCode::SERVICE_UNAVAILABLE, false)));
    quick_add(&phone, "Later @octocat/one");
    phone.tasks().await;
    state.check_github().await;
    assert_eq!(
        phone.task("Later").await.issue,
        Some(not_core::IssueWait::Waiting)
    );
    answers(None);
    state.check_github().await;
    assert!(phone.task("Later").await.link.is_some());

    // Never.
    answers(Some((StatusCode::GONE, false)));
    let id = quick_add(&phone, "Never <b> @octocat/one");
    phone.tasks().await;
    state.check_github().await;
    let task = phone.task("Never <b>").await;
    assert!(refusal(&task).contains("Issues are turned off in octocat/one"));
    let (_, _, html) = get(&state, &format!("/t/{id}"), &cookie).await;
    assert!(html.contains("Issues are turned off in octocat/one"), "{html}");
    let (_, _, html) = get(&state, "/l/inbox", &cookie).await;
    assert!(html.contains("No issue opened"), "{html}");

    // Undone before the server heard of it.
    answers(None);
    quick_add(&phone, "Undone @octocat/one");
    phone.store.undo().unwrap();
    phone.tasks().await;
    let before = opened(&hub);
    state.check_github().await;
    assert_eq!(opened(&hub), before);
}

#[tokio::test]
async fn the_web_publishes_on_the_second_press() {
    let (state, hub, phone, cookie) = ready_to_quick_add().await;
    let add = async |form: &str| post(&state, "/l/inbox/add", form, &cookie).await.1;

    // Private: at once.
    assert_eq!(add("text=Leak+%40octocat%2Ftwo").await, "/l/inbox");
    assert_eq!(phone.task("Leak").await.issue, Some(not_core::IssueWait::Waiting));

    // Public: said first, with nothing added.
    let to = add("text=%3Cb%3ECrash+tomorrow+%40octocat%2Fone").await;
    assert_eq!(
        to,
        "/l/inbox?ask=%3Cb%3ECrash%20tomorrow%20%40octocat%2Fone".replace("%40", "@")
    );
    assert_eq!(phone.tasks().await.len(), 1);
    let (_, _, html) = get(&state, &to, &cookie).await;
    assert!(html.contains("Public: anyone can read this") && html.contains(">Publish</button>"));
    assert!(
        html.contains(r#"value="&lt;b&gt;Crash tomorrow @octocat/one""#),
        "{html}"
    );
    assert!(
        html.contains(r#"name="confirm" value="octocat/one &lt;b&gt;Crash""#),
        "{html}"
    );

    // Another title than the one shown is asked again.
    let confirm = "&confirm=octocat%2Fone+%3Cb%3ECrash";
    let to = add(&format!("text=Other+%40octocat%2Fone{confirm}")).await;
    assert!(to.starts_with("/l/inbox?ask=Other"), "{to}");
    let to = add(&format!("text=%3Cb%3ECrash+tomorrow+%40octocat%2Fone{confirm}")).await;
    assert_eq!(to, "/l/inbox");
    assert!(phone.task("<b>Crash").await.issue.is_some());

    // Repeating: added without one, which it says.
    let to = add("text=Backup+daily+%40octocat%2Fone").await;
    let (_, _, html) = get(&state, &to, &cookie).await;
    assert!(html.contains("No issue: the task repeats"), "{html}");
    assert_eq!(phone.task("Backup").await.issue, None);

    state.check_github().await;
    assert_eq!(opened(&hub), 2);
}

#[tokio::test]
async fn a_repository_list_on_the_web_opens_issues_unless_it_is_unticked() {
    let (state, _, phone, cookie) = ready_to_quick_add().await;
    let list = phone.store.create_view("One", "@octocat/one").unwrap();
    phone.tasks().await;
    let page = format!("/l/{}", list.replace(':', "%3A"));
    let (_, _, html) = get(&state, &page, &cookie).await;
    assert!(html.contains(r#"<span>@octocat/one</span>"#), "{html}");
    let add = async |form: &str| post(&state, &format!("{page}/add"), form, &cookie).await.1;

    let to = add("text=Crash&listed=octocat%2Fone&in_repo=on").await;
    assert!(to.ends_with("?ask=Crash"), "{to}");
    assert_eq!(add("text=Mine&listed=octocat%2Fone").await, page);
    let mine = phone.task("Mine").await;
    assert_eq!((mine.repo, mine.issue), (None, None));

    // A subtask the same way.
    let id = phone
        .store
        .add_task("inbox", "Parent", Date::parse("2026-11-08").unwrap())
        .unwrap();
    phone.tasks().await;
    let form = "text=Sub+%40octocat%2Fone&back=%2Fl%2Finbox";
    let (_, to, _) = post(&state, &format!("/t/{id}/add"), form, &cookie).await;
    let (_, _, html) = get(&state, &to, &cookie).await;
    assert!(html.contains(">Publish</button>"), "{to}");
    let form = format!("{form}&confirm=octocat%2Fone+Sub");
    post(&state, &format!("/t/{id}/add"), &form, &cookie).await;
    let sub = phone.task("Sub").await;
    assert_eq!(
        (sub.parent_id, sub.issue),
        (Some(id), Some(not_core::IssueWait::Waiting))
    );
}

#[tokio::test]
async fn the_web_shows_an_issue_before_it_is_opened() {
    let (state, hub) = start().await;
    hub.lock().unwrap().repos[0][1].2 = true;
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    let day = Date::parse("2026-11-08").unwrap();
    let id = phone.store.add_task("inbox", "<i>Crash", day).unwrap();
    phone.store.set_notes(&id, "Often\n<b>").unwrap();
    phone.tasks().await;
    let (_, _, html) = get(&state, &format!("/t/{id}"), &cookie).await;
    assert!(!html.contains("Create GitHub issue"), "GitHub isn't connected");
    connect(&state, &hub, &cookie).await;
    let (_, _, html) = get(&state, &format!("/t/{id}"), &cookie).await;
    assert!(html.contains("Create GitHub issue"));

    let page = format!("/t/{id}/issue");
    let (_, _, html) = get(&state, &page, &cookie).await;
    assert!(html.contains("octocat/one · Public") && html.contains("octocat/two · Private"));
    assert!(html.contains("&lt;i&gt;Crash") && html.contains("Often\n&lt;b&gt;"));
    let form = "repo=1&title=%3Ci%3ECrash&body=Often%0D%0A%3Cb%3E";
    assert_eq!(post(&state, &page, form, "").await.1, "/login");
    hub.lock().unwrap().opening = Some((StatusCode::GONE, false));
    let (status, _, html) = post(&state, &page, form, &cookie).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(html.contains("Issues are turned off in octocat/one") && html.contains("checked"));
    hub.lock().unwrap().opening = None;
    post(&state, &page, form, &cookie).await;
    assert_eq!(hub.lock().unwrap().issues[0].body.as_deref(), Some("Often\n<b>"));
    assert!(phone.task("<i>Crash").await.link.is_some());
}

#[tokio::test]
async fn no_longer_picking_a_repository_takes_its_issues_away() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![issue(1, 1, "mine", true), issue(1, 2, "theirs", false)];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    for (all, count) in [("true", 2), ("false", 1), ("true", 2)] {
        post(&state, "/github/repos/1", &format!("all={all}"), &cookie).await;
        state.check_github().await;
        assert_eq!(phone.titles().await.len(), count, "{all}");
    }
    assert!(phone.store.trash().unwrap().is_empty(), "the same task came back");
}

#[tokio::test]
async fn disconnecting_leaves_normal_tasks() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![issue(1, 1, "mine", true)];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    post(&state, "/github/disconnect", "", &cookie).await;
    assert_eq!(phone.task("mine").await.link, None);
    connect(&state, &hub, &cookie).await;
    assert!(phone.task("mine").await.link.is_some());
    assert_eq!(phone.titles().await.len(), 1);

    // As someone else.
    hub.lock().unwrap().user = (8, "hubot");
    hub.lock().unwrap().issues.clear();
    connect(&state, &hub, &cookie).await;
    assert_eq!(phone.task("mine").await.link, None);
}

/// Completes a task as an app from before links would.
fn complete_with_an_old_app(store: &Store, id: &str) {
    const MAGIC: &[u8] = b"not-backup-1\n";
    let doc = loro::LoroDoc::new();
    doc.import(&store.snapshot().unwrap().data).unwrap();
    let meta = doc.get_tree("tasks").get_meta(id.try_into().unwrap()).unwrap();
    meta.insert("completed_at", 1).unwrap();
    doc.commit();
    let snapshot = doc.export(loro::ExportMode::Snapshot).unwrap();
    store.restore_backup(&[MAGIC, &snapshot].concat()).unwrap();
}

#[tokio::test]
async fn a_linked_task_completed_by_an_older_app_is_reopened() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![issue(1, 1, "mine", true)];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    let before = hub.lock().unwrap().checks;
    tokio::spawn(state.clone().follow_github());
    checks_reach(&hub, before + 1).await;

    let id = phone.task("mine").await.id;
    complete_with_an_old_app(&phone.store, &id);
    assert!(phone.store.task_by_id(&id).unwrap().completed_at.is_some());
    tokio::time::timeout(Duration::from_secs(20), async {
        while phone.task("mine").await.completed_at.is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("reopened");
    assert_eq!(hub.lock().unwrap().checks, before + 1, "without asking GitHub");
}

#[tokio::test]
async fn the_web_pages_show_and_unlink_a_linked_task() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![issue(1, 1, "<i>mine", true)];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    let id = phone.task("<i>mine").await.id;
    let list = "/l/%23github";
    let (_, _, html) = get(&state, list, &cookie).await;
    assert!(html.contains("Closes on GitHub: &lt;i&gt;mine"));
    assert!(html.contains("https://github.com/octocat/one/issues/1"));
    assert!(!html.contains(&format!("/t/{id}/toggle")), "no check to tick");
    let (_, _, html) = get(&state, &format!("/t/{id}"), &cookie).await;
    assert!(html.contains("readonly") && !html.contains(r#"name="repeat""#));

    // An open page from before it was linked can still ask.
    let (status, ..) = post(&state, &format!("/t/{id}/toggle"), "", &cookie).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let form = "title=other&priority=0&notes=new";
    let (status, _, html) = post(&state, &format!("/t/{id}"), form, &cookie).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(html.contains("follows GitHub"));
    assert_eq!(phone.task("<i>mine").await.notes, "", "nothing was saved");

    // A guest sees neither the address nor a way to tick it.
    let view = phone.store.create_view("Work", "#github").unwrap();
    phone.tasks().await;
    let token = phone.client.create_share(&view, true).await.unwrap().token;
    let share = &format!("/s/{token}");
    let (_, _, html) = get(&state, share, "").await;
    assert!(html.contains("&lt;i&gt;mine") && html.contains("Closes on GitHub"));
    assert!(!html.contains("octocat") && !html.contains("/toggle"));
    let (status, ..) = post(&state, &format!("{share}/t/{id}/toggle"), "", "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let back = format!("back={}", list.replace('%', "%25"));
    let (_, to, _) = post(&state, &format!("/t/{id}/unlink"), &back, &cookie).await;
    assert_eq!(phone.task("<i>mine").await.link, None);
    let (_, _, html) = get(&state, &to, &cookie).await;
    assert!(html.contains("unlinked") && html.contains(&format!("/t/{id}/toggle")));
    post(&state, &format!("/t/{id}/link"), &back, &cookie).await;
    assert!(phone.task("<i>mine").await.link.is_some());
}

#[tokio::test]
async fn agents_are_told_that_github_decides() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![issue(1, 1, "mine", true)];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    let id = phone.task("mine").await.id;
    let day = Date::parse("2026-11-08").unwrap();
    let other = phone.store.add_task("inbox", "other", day).unwrap();
    phone.tasks().await;
    let bearer = format!("Bearer {}", state.add_agent("Agent").unwrap().token);
    let call = async |tool: &str, arguments: Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": tool, "arguments": arguments } });
        let request = Request::post("/mcp")
            .header(header::AUTHORIZATION, &bearer)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        let (_, _, body) = send(&state, request.body(Body::from(body.to_string())).unwrap()).await;
        let body: Value = serde_json::from_str(&body).unwrap();
        let result = &body["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (result["isError"].as_bool().unwrap(), text)
    };
    let (failed, text) = call("get_task", json!({ "id": id })).await;
    assert!(!failed && text.contains("https://github.com/octocat/one/issues/1"));
    for (tool, arguments) in [
        ("complete_tasks", json!({ "ids": [other, id] })),
        ("update_task", json!({ "id": id, "title": "x", "notes": "x" })),
        (
            "update_task",
            json!({ "id": id, "repeat": "every day", "notes": "x" }),
        ),
    ] {
        let (failed, text) = call(tool, arguments).await;
        assert!(failed && text.contains("follows GitHub"), "{text}");
    }
    assert_eq!(phone.task("other").await.completed_at, None);
    assert_eq!(phone.task("mine").await.notes, "");
    let (failed, text) = call("update_task", json!({ "id": id, "priority": "high" })).await;
    assert!(!failed, "{text}");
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

#[tokio::test]
async fn devices_get_the_repositories_for_their_lists() {
    let (state, hub) = start().await;
    hub.lock().unwrap().issues = vec![issue(1, 1, "mine", true)];
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    phone.tasks().await;
    let names = || -> Vec<String> { phone.store.repos().into_iter().map(|r| r.name).collect() };
    assert_eq!(names(), ["octocat/one", "octocat/two"]);
    let list = phone.store.create_view("One", "@octocat/one").unwrap();
    let today = not_core::date::Date::parse("2026-11-08").unwrap();
    phone.store.add_task(&list, "a plan", today).unwrap();
    assert_eq!(phone.store.count_query("@octocat/one", today).unwrap(), 2);
    phone.tasks().await;

    // Renamed on GitHub: the list still shows the same.
    hub.lock().unwrap().repos = vec![vec![repo(1, "octocat/first"), repo(2, "octocat/two")]];
    phone.client.check_github().await.unwrap();
    assert_eq!(phone.task("a plan").await.repo.as_deref(), Some("octocat/first"));
    let views = phone.store.views(today).unwrap();
    assert_eq!(
        views.into_iter().find(|v| v.id == list).unwrap().query,
        "@octocat/first"
    );

    post(&state, "/github/disconnect", "", &cookie).await;
    assert_eq!(phone.task("mine").await.link, None);
    assert_eq!(names(), ["octocat/first"], "only what tasks are in");
    assert_eq!(phone.store.count_query("@octocat/first", today).unwrap(), 2);
}

const PAT: &str = "github_pat_11AAA_secret";

/// A connected server with private `acme/secret`, where the app isn't, and a phone.
async fn beside_a_private_repository() -> (AppState, Shared, Phone, String) {
    let (state, hub) = start().await;
    {
        let mut hub = hub.lock().unwrap();
        hub.private = vec![(5, "acme/secret".into(), true)];
        hub.public = vec![repo(9, "rust-lang/rust")];
        hub.issues = vec![
            issue(1, 1, "with the app", true),
            issue(5, 2, "assigned", true),
            issue(5, 3, "someone's", false),
            review(5, 4, "to review"),
            issue(9, 6, "public", true),
        ];
        hub.pat.0 = PAT;
    }
    let cookie = sign_in(&state).await;
    let phone = Phone::new(&state).await;
    connect(&state, &hub, &cookie).await;
    (state, hub, phone, cookie)
}

async fn sorted_titles(phone: &Phone) -> Vec<String> {
    let mut titles = phone.titles().await;
    titles.sort();
    titles
}

#[tokio::test]
async fn a_token_brings_in_private_repositories_without_the_app() {
    let (state, hub, phone, _) = beside_a_private_repository().await;
    assert_eq!(sorted_titles(&phone).await, ["public", "with the app"]);
    let settings = phone.client.set_github_token(&format!(" {PAT}\n")).await.unwrap();
    let token = settings.token.unwrap();
    assert!(!token.classic && !token.refused && token.problem.is_none());
    let all = ["assigned", "public", "to review", "with the app"];
    assert_eq!(sorted_titles(&phone).await, all);
    assert_eq!(phone.task("assigned").await.tags, ["github", "issue", "secret"]);
    // Not one to choose, or to open issues in: the token is only for reading.
    assert_eq!(names(&state), ["octocat/one", "octocat/two"]);

    // What becomes of them is followed.
    change(&hub, 2, |i| i.open = false);
    change(&hub, 4, |i| i.reviewers.clear());
    state.check_github().await;
    assert!(phone.task("assigned").await.completed_at.is_some());
    assert!(phone.task("to review").await.completed_at.is_some());
    change(&hub, 2, |i| i.open = true);
    state.check_github().await;
    assert_eq!(phone.task("assigned").await.completed_at, None);

    // Installing the app there, or making it public, keeps the same tasks.
    let moved = hub.lock().unwrap().private.remove(0);
    hub.lock().unwrap().public.push((moved.0, moved.1.clone(), false));
    state.check_github().await;
    hub.lock().unwrap().public.pop();
    hub.lock().unwrap().repos[0].push(moved);
    state.check_github().await;
    assert_eq!(phone.titles().await.len(), all.len());
    assert_eq!(phone.task("assigned").await.completed_at, None);
}

#[tokio::test]
async fn only_a_token_of_the_owner_that_reads_private_repositories_is_taken() {
    let (state, hub, phone, cookie) = beside_a_private_repository().await;
    let classic = "ghp_secret";
    for (sent, pat, why) in [
        (
            "access-1",
            (PAT, (7, "octocat"), None),
            "isn't a personal access token",
        ),
        (
            "github_pat_a b",
            (PAT, (7, "octocat"), None),
            "isn't a personal access token",
        ),
        (
            "github_pat_old",
            (PAT, (7, "octocat"), None),
            "doesn't accept this token",
        ),
        (
            PAT,
            (PAT, (8, "hubot"), None),
            "This token is hubot's, not octocat's",
        ),
        (
            classic,
            (classic, (7, "octocat"), Some("read:user, public_repo")),
            "needs the repo scope",
        ),
    ] {
        hub.lock().unwrap().pat = pat;
        let refused = phone.client.set_github_token(sent).await.unwrap_err();
        assert!(refused.to_string().contains(why), "{refused}");
        assert_eq!(phone.client.github_settings().await.unwrap().token, None);
    }
    hub.lock().unwrap().pat = (classic, (7, "octocat"), Some("read:user, repo"));
    let token = phone.client.set_github_token(classic).await.unwrap().token;
    assert!(token.unwrap().classic);
    assert!(phone.titles().await.contains(&"assigned".to_owned()));

    // One that isn't taken leaves the one before.
    phone.client.set_github_token("github_pat_old").await.unwrap_err();
    assert!(
        phone
            .client
            .github_settings()
            .await
            .unwrap()
            .token
            .unwrap()
            .classic
    );

    // It goes with the account.
    post(&state, "/github/disconnect", "", &cookie).await;
    let refused = phone.client.set_github_token(classic).await.unwrap_err();
    assert!(refused.to_string().contains("Connect GitHub first"), "{refused}");
    connect(&state, &hub, &cookie).await;
    assert_eq!(phone.client.github_settings().await.unwrap().token, None);
    phone.client.set_github_token(classic).await.unwrap();
    hub.lock().unwrap().user = (8, "hubot");
    connect(&state, &hub, &cookie).await;
    assert_eq!(phone.client.github_settings().await.unwrap().token, None);
}

#[tokio::test]
async fn a_token_that_stops_working_says_so_and_changes_no_task() {
    let (state, hub, phone, _) = beside_a_private_repository().await;
    phone.client.set_github_token(PAT).await.unwrap();
    let all = sorted_titles(&phone).await;

    // Trouble that may pass: the rest still follows.
    hub.lock().unwrap().pat_answers = Some(StatusCode::FORBIDDEN);
    change(&hub, 1, |i| i.title = "with the app 2".into());
    let settings = phone.client.check_github().await.unwrap();
    assert_eq!(settings.problem, None);
    let token = settings.token.unwrap();
    assert_eq!(token.problem.as_deref(), Some("GitHub answered 403"));
    assert!(!token.refused);
    assert!(phone.titles().await.contains(&"with the app 2".to_owned()));
    hub.lock().unwrap().pat_answers = None;
    let token = phone.client.check_github().await.unwrap().token.unwrap();
    assert_eq!(token.problem, None);

    // Expired.
    hub.lock().unwrap().pat_answers = Some(StatusCode::UNAUTHORIZED);
    change(&hub, 2, |i| i.open = false);
    let settings = phone.client.check_github().await.unwrap();
    assert!(!settings.signed_out && settings.problem.is_none());
    assert!(settings.token.unwrap().refused);
    assert_eq!(phone.titles().await.len(), all.len());
    assert_eq!(phone.task("assigned").await.completed_at, None);

    // Replaced, then removed: its tasks stay, and nobody follows them.
    hub.lock().unwrap().pat_answers = None;
    let token = phone.client.set_github_token(PAT).await.unwrap().token;
    assert!(!token.unwrap().refused);
    assert!(phone.task("assigned").await.completed_at.is_some());
    assert_eq!(phone.client.remove_github_token().await.unwrap().token, None);
    change(&hub, 2, |i| i.open = true);
    state.check_github().await;
    assert!(phone.task("assigned").await.completed_at.is_some());
    assert_eq!(phone.titles().await.len(), all.len());
}

#[tokio::test]
async fn the_web_page_takes_and_removes_a_token_without_showing_it() {
    let (state, hub, _phone, cookie) = beside_a_private_repository().await;
    for path in ["/github/token", "/github/token/remove"] {
        assert_eq!(post(&state, path, "token=x", "").await.1, "/login");
    }
    let (status, _, html) = post(&state, "/github/token", "token=%3Cb%3E", &cookie).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("isn't a personal access token") || html.contains("isn&#39;t a personal access token")
    );
    assert!(!html.contains("<b>"));
    let (_, to, _) = post(&state, "/github/token", &format!("token={PAT}"), &cookie).await;
    assert_eq!(to, "/github#token");
    let page = || get(&state, "/github", &cookie);
    let (_, _, html) = page().await;
    assert!(html.contains("You gave a fine-grained token") && html.contains("Replace token"));
    assert!(!html.contains(PAT));
    hub.lock().unwrap().pat_answers = Some(StatusCode::UNAUTHORIZED);
    state.check_github().await;
    assert!(page().await.2.contains("no longer accepts it"));
    let (_, to, _) = post(&state, "/github/token/remove", "", &cookie).await;
    assert_eq!(to, "/github?said=token-gone");
    assert!(!page().await.2.contains("Remove token"));
}
