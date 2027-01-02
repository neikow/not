//! The web companion and shared lists, driven through the router in-process.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use not_core::{Store, SyncClient, Task};

fn day() -> not_core::date::Date {
    not_core::date::Date::parse("2026-11-16").unwrap()
}

/// Top-level tasks tagged `tag`, newest first.
fn tagged(store: &Store, tag: &str) -> Vec<Task> {
    store
        .all_tasks()
        .unwrap()
        .into_iter()
        .filter(|t| t.parent_id.is_none() && t.tags.iter().any(|x| x == tag))
        .collect()
}
use not_server::AppState;
use tower::ServiceExt;

fn today() -> not_core::date::Date {
    not_core::date::Date::parse("2026-11-08").unwrap()
}

async fn start() -> (AppState, String) {
    let state = AppState::in_memory().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = not_server::router(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (state, format!("http://{addr}"))
}

async fn send(state: &AppState, request: Request<Body>) -> (StatusCode, Option<String>, String) {
    let response = not_server::router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let location = response
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_owned());
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().to_owned());
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (status, location.or(cookie), body)
}

fn get(path: &str, cookie: Option<&str>) -> Request<Body> {
    let mut r = Request::get(path);
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    r.body(Body::empty()).unwrap()
}

fn post(path: &str, form: &str, cookie: Option<&str>) -> Request<Body> {
    let mut r = Request::post(path).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    r.body(Body::from(form.to_owned())).unwrap()
}

#[tokio::test]
async fn browser_signs_in_with_a_code_and_edits_flow_back() {
    let (state, base) = start().await;
    let code = state.create_pairing_code().unwrap();
    let phone_client =
        SyncClient::from_credentials(&SyncClient::pair(&base, &code.code, "Phone").await.unwrap());
    let phone = Store::open_in_memory().unwrap();
    let groceries = phone.create_view("Groceries", "#groceries").unwrap();
    phone.add_task(&groceries, "milk", day()).unwrap();
    phone_client.sync(&phone).await.unwrap();

    // Signed out: to the login page.
    let (status, location, _) = send(&state, get("/", None)).await;
    assert_eq!(
        (status, location.as_deref()),
        (StatusCode::SEE_OTHER, Some("/login"))
    );

    let (_, location, _) = send(&state, post("/login", "code=nope", None)).await;
    assert_eq!(location.as_deref(), Some("/login?failed=1"));
    let code = state.create_pairing_code().unwrap().code;
    let response = not_server::router(state.clone())
        .oneshot(post("/login", &format!("code={code}&name=Firefox"), None))
        .await
        .unwrap();
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    assert!(
        state.devices().unwrap().iter().any(|d| d.name == "Firefox"),
        "a browser is a device"
    );

    let (status, _, html) = send(&state, get(&format!("/l/{groceries}"), Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("milk") && html.contains("Groceries"));

    // Adding and ticking from the browser reach the phone.
    send(
        &state,
        post(
            &format!("/l/{groceries}/add"),
            "text=bread+%3Cb%3E",
            Some(&cookie),
        ),
    )
    .await;
    phone_client.sync(&phone).await.unwrap();
    let tasks = tagged(&phone, "groceries");
    assert_eq!(tasks[0].title, "bread <b>");
    let (_, _, html) = send(&state, get(&format!("/l/{groceries}"), Some(&cookie))).await;
    assert!(html.contains("bread &lt;b&gt;"), "escaped");

    send(
        &state,
        post(&format!("/t/{}/toggle", tasks[1].id), "back=/", Some(&cookie)),
    )
    .await;
    phone_client.sync(&phone).await.unwrap();
    assert!(phone.task_by_id(&tasks[1].id).unwrap().completed_at.is_some());
}

#[tokio::test]
async fn shared_lists_are_read_only_or_editable_and_revocable() {
    let (state, base) = start().await;
    let code = state.create_pairing_code().unwrap();
    let client = SyncClient::from_credentials(&SyncClient::pair(&base, &code.code, "Phone").await.unwrap());
    let phone = Store::open_in_memory().unwrap();
    let groceries = phone.create_view("Groceries", "#groceries").unwrap();
    let secret = phone.create_view("Secret", "#secret").unwrap();
    phone.add_task(&groceries, "milk", day()).unwrap();
    let hidden = phone.add_task(&secret, "hidden", day()).unwrap();
    client.sync(&phone).await.unwrap();

    let view = client.create_share(&groceries, false).await.unwrap();
    let edit = client.create_share(&groceries, true).await.unwrap();
    assert_eq!(client.shares().await.unwrap().len(), 2);

    let (status, _, html) = send(&state, get(&format!("/s/{}", view.token), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("milk") && !html.contains(">hidden<"),
        "only the shared list"
    );
    assert!(!html.contains("<form"), "read only: no forms");
    let (status, _, _) = send(&state, post(&format!("/s/{}/add", view.token), "text=x", None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Edit link: add (a #tag can't move it to another list) and tick.
    send(
        &state,
        post(
            &format!("/s/{}/add", edit.token),
            "text=eggs+%23secret+tomorrow",
            None,
        ),
    )
    .await;
    client.sync(&phone).await.unwrap();
    let tasks = tagged(&phone, "groceries");
    assert_eq!(tasks[0].title, "eggs secret");
    assert_eq!(tasks[0].start.as_deref(), Some(today_plus_one_utc().as_str()));
    send(
        &state,
        post(&format!("/s/{}/t/{}/toggle", edit.token, tasks[1].id), "", None),
    )
    .await;
    // Not a task of the shared list.
    let (status, _, _) = send(
        &state,
        post(&format!("/s/{}/t/{hidden}/toggle", edit.token), "", None),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    client.sync(&phone).await.unwrap();
    assert!(phone.task_by_id(&tasks[1].id).unwrap().completed_at.is_some());
    assert!(phone.task_by_id(&hidden).unwrap().completed_at.is_none());

    client.revoke_share(edit.id).await.unwrap();
    let (status, _, _) = send(&state, get(&format!("/s/{}", edit.token), None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let _ = today();
}

fn today_plus_one_utc() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        / 86_400;
    not_core::date::Date::from_ymd(1970, 1, 1)
        .unwrap()
        .add_days(days + 1)
        .to_string()
}

#[tokio::test]
async fn shared_lists_update_live_and_close_when_revoked() {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message;

    let (state, base) = start().await;
    let code = state.create_pairing_code().unwrap();
    let client = SyncClient::from_credentials(&SyncClient::pair(&base, &code.code, "Phone").await.unwrap());
    let phone = Store::open_in_memory().unwrap();
    let groceries = phone.create_view("Groceries", "#groceries").unwrap();
    phone.add_task(&groceries, "milk", day()).unwrap();
    client.sync(&phone).await.unwrap();
    let share = client.create_share(&groceries, true).await.unwrap();

    let (status, _, html) = send(&state, get(&format!("/s/{}", share.token), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains(r#"<div id="tasks">"#) && html.contains("/live"));

    let url = format!("{}/s/{}/live", base.replace("http", "ws"), share.token);
    let (mut socket, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    let next = async |socket: &mut tokio_tungstenite::WebSocketStream<_>| -> Message {
        tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
            .await
            .expect("a message in time")
            .unwrap()
            .unwrap()
    };
    let view = |m: Message| -> serde_json::Value { serde_json::from_str(m.to_text().unwrap()).unwrap() };

    // The current state on connect.
    let first = view(next(&mut socket).await);
    assert_eq!(first["title"], "Groceries");
    assert!(first["html"].as_str().unwrap().contains("milk"));

    // A change from the phone arrives without asking.
    phone.add_task(&groceries, "eggs <b>", day()).unwrap();
    phone.update_view(&groceries, "Shopping", "#groceries").unwrap();
    client.sync(&phone).await.unwrap();
    let update = view(next(&mut socket).await);
    assert_eq!(update["title"], "Shopping");
    assert!(update["html"].as_str().unwrap().contains("eggs &lt;b&gt;"));

    // So does another guest's edit.
    send(
        &state,
        post(&format!("/s/{}/add", share.token), "text=bread", None),
    )
    .await;
    let update = view(next(&mut socket).await);
    assert!(update["html"].as_str().unwrap().contains("bread"));

    // Revoking cuts the open page off at the next change.
    client.revoke_share(share.id).await.unwrap();
    phone.add_task(&groceries, "after", day()).unwrap();
    client.sync(&phone).await.unwrap();
    match next(&mut socket).await {
        Message::Close(Some(frame)) => assert_eq!(u16::from(frame.code), 4404),
        other => panic!("expected a close, got {other:?}"),
    }
    assert!(
        tokio_tungstenite::connect_async(&url).await.is_err(),
        "a revoked link can't reconnect"
    );
}

#[tokio::test]
async fn note_pages_show_checklists() {
    let (state, base) = start().await;
    let code = state.create_pairing_code().unwrap();
    let client = SyncClient::from_credentials(&SyncClient::pair(&base, &code.code, "Phone").await.unwrap());
    let phone = Store::open_in_memory().unwrap();
    let note = phone
        .create_note(None, "Trip\n- [ ] passport\n  - [ ] renew <b>")
        .unwrap();
    let body = phone.note_body(&note).unwrap();
    phone
        .checklist_to_tasks(&note, &body, 5, body.len() as u32, Some(""))
        .unwrap();
    phone
        .set_note_body(&note, &body.replace("- [ ] passport", "- [x] passport"))
        .unwrap();
    client.sync(&phone).await.unwrap();

    let code = state.create_pairing_code().unwrap().code;
    let response = not_server::router(state.clone())
        .oneshot(post("/login", &format!("code={code}"), None))
        .await
        .unwrap();
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let (status, _, html) = send(&state, get(&format!("/n/{note}"), Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("☑ passport") && html.contains("☐ renew &lt;b&gt;"),
        "{html}"
    );
    assert!(!html.contains("not-tasks:"), "no markup shows");
}

/// A phone paired with the server, and a signed-in browser's session cookie.
async fn phone_and_browser(state: &AppState, base: &str) -> (SyncClient, Store, String) {
    let code = state.create_pairing_code().unwrap();
    let client = SyncClient::from_credentials(&SyncClient::pair(base, &code.code, "Phone").await.unwrap());
    let phone = Store::open_in_memory().unwrap();
    let code = state.create_pairing_code().unwrap().code;
    let response = not_server::router(state.clone())
        .oneshot(post("/login", &format!("code={code}&name=Browser"), None))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let cookie = response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    (client, phone, cookie)
}

/// The web pages date things by the browser's offset cookie; without one, UTC.
fn utc_today() -> not_core::date::Date {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        / 86_400;
    not_core::date::Date::from_ymd(1970, 1, 1).unwrap().add_days(days)
}

#[tokio::test]
async fn signed_out_browsers_only_see_the_login_page() {
    let state = AppState::in_memory().unwrap();
    for path in ["/", "/l/today", "/l/inbox", "/notes", "/n/1@2"] {
        let (status, location, _) = send(&state, get(path, None)).await;
        assert_eq!(
            (status, location.as_deref()),
            (StatusCode::SEE_OTHER, Some("/login")),
            "GET {path}"
        );
    }
    for path in ["/l/inbox/add", "/t/1@2/toggle"] {
        let (status, location, _) = send(&state, post(path, "text=x", None)).await;
        assert_eq!(
            (status, location.as_deref()),
            (StatusCode::SEE_OTHER, Some("/login")),
            "POST {path}"
        );
    }
    // A forged or stale cookie is no better than none.
    let (_, location, _) = send(&state, get("/notes", Some("not_session=forged"))).await;
    assert_eq!(location.as_deref(), Some("/login"));
    // Images don't even admit they exist.
    let id = format!("{}.png", "a".repeat(64));
    let (status, _, _) = send(&state, get(&format!("/img/{id}"), None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, html) = send(&state, get("/login", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains(r#"<form method="post" action="/login""#));
    assert!(!html.contains("didn't work"));
    let (_, _, html) = send(&state, get("/login?failed=1", None)).await;
    assert!(html.contains("didn't work"));

    let response = not_server::router(state.clone())
        .oneshot(get("/style.css", None))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/css")
    );
}

#[tokio::test]
async fn an_agents_token_doesnt_sign_a_browser_in() {
    let (state, base) = start().await;
    let (client, phone, browser) = phone_and_browser(&state, &base).await;
    let image = phone.add_image(b"GIF89a, pixels").unwrap();
    client.sync(&phone).await.unwrap();
    let agent = client.add_agent("Agent").await.unwrap();
    let cookie = format!("not_session={}", agent.token);

    for path in [
        "/",
        "/l/today",
        "/search?q=x",
        "/notes",
        "/habits",
        "/workouts",
        "/lists/new",
    ] {
        let (status, location, _) = send(&state, get(path, Some(&cookie))).await;
        assert_eq!(
            (status, location.as_deref()),
            (StatusCode::SEE_OTHER, Some("/login")),
            "GET {path}"
        );
    }
    for path in [
        "/l/inbox/add",
        "/t/1@2/toggle",
        "/t/1@2/delete",
        "/notes/new",
        "/habits/new",
        "/workouts/new",
    ] {
        let (status, location, _) = send(&state, post(path, "text=x&title=x&name=x", Some(&cookie))).await;
        assert_eq!(
            (status, location.as_deref()),
            (StatusCode::SEE_OTHER, Some("/login")),
            "POST {path}"
        );
    }
    let path = format!("/img/{image}");
    assert_eq!(send(&state, get(&path, Some(&browser))).await.0, StatusCode::OK);
    assert_eq!(
        send(&state, get(&path, Some(&cookie))).await.0,
        StatusCode::NOT_FOUND
    );

    send(&state, post("/logout", "", Some(&cookie))).await;
    assert!(
        state.devices().unwrap().iter().any(|d| d.id == agent.device.id),
        "it was never signed in, so there's nothing to sign out"
    );
}

#[tokio::test]
async fn logging_out_revokes_the_browser() {
    let (state, base) = start().await;
    let (_, _, cookie) = phone_and_browser(&state, &base).await;
    let (status, location, _) = send(&state, get("/", Some(&cookie))).await;
    assert_eq!(
        (status, location.as_deref()),
        (StatusCode::SEE_OTHER, Some("/l/today"))
    );

    let response = not_server::router(state.clone())
        .oneshot(post("/logout", "", Some(&cookie)))
        .await
        .unwrap();
    assert_eq!(response.headers()[header::LOCATION], "/login");
    assert!(
        response.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0"),
        "the cookie is cleared"
    );
    assert!(
        !state.devices().unwrap().iter().any(|d| d.name == "Browser"),
        "and the session can't be replayed"
    );
    let (_, location, _) = send(&state, get("/l/today", Some(&cookie))).await;
    assert_eq!(location.as_deref(), Some("/login"));
}

#[tokio::test]
async fn task_rows_show_dates_tags_progress_and_completed_ones() {
    use not_core::Schedule;

    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let today = utc_today();
    let tags = ["home".to_owned()];
    let soon = Schedule {
        start: Some(today),
        time: Some(7 * 60),
        ..Schedule::default()
    };
    phone
        .add_task_with("#home", "Bins", &soon, 1, &tags, today)
        .unwrap();
    let by = Schedule {
        deadline: Some(today.add_days(3)),
        ..Schedule::default()
    };
    phone.add_task_with("#home", "Tax", &by, 3, &tags, today).unwrap();
    let party = phone.add_task("#home", "Party", today).unwrap();
    phone.set_notes(&party, "\nBring cake\nand candles").unwrap();
    let cake = phone.add_task(&party, "Cake", today).unwrap();
    phone.add_task(&party, "Candles", today).unwrap();
    phone.set_completed(&cake, true, today).unwrap();
    let old = phone.add_task("#home", "Old", today).unwrap();
    phone.set_completed(&old, true, today).unwrap();
    let parked = Schedule {
        someday: true,
        ..Schedule::default()
    };
    phone
        .add_task_with(not_core::SOMEDAY_VIEW, "Paint", &parked, 0, &[], today)
        .unwrap();
    client.sync(&phone).await.unwrap();

    let (status, _, html) = send(&state, get("/l/all", Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("<h1>All tasks</h1>"), "{html}");
    assert!(html.contains(">Tax</a>") && html.contains(">Paint</a>"), "{html}");

    let (status, _, html) = send(&state, get("/l/%23home", Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK, "a tag is a page without saving a view");
    assert!(html.contains("<h1>#home</h1>"), "{html}");
    let row = |title: &str| -> String {
        let at = html.find(&format!(r#">{title}</a>"#)).expect(title);
        let start = html[..at].rfind("<li").unwrap();
        let end = at + html[at..].find("</li>").unwrap();
        // The colours of dates aside.
        html[start..end].replace(r#"<span class="now">Today 7:00</span>"#, "Today 7:00")
    };
    assert!(
        row("Bins").contains(r#"<span class="meta">Today 7:00</span>"#)
            && row("Bins").contains(r#"class=" p1""#)
    );
    let due = format!(
        r#"<span class="meta">Due {}</span>"#,
        not_core::due_label(today.add_days(3), None, today)
    );
    assert!(
        row("Tax").contains(&due) && row("Tax").contains(" p3"),
        "{}",
        row("Tax")
    );
    assert!(
        row("Party").contains(r#"<span class="meta">1/2</span>"#),
        "{}",
        row("Party")
    );
    assert!(
        row("Party").contains(r#"<span class="more">Bring cake</span>"#),
        "the first line of the notes"
    );
    assert!(row("Candles").contains("--depth:1"), "subtasks indented");
    let completed = &html[html.find("<details").expect("a completed section")..];
    assert!(completed.contains(">Old<") && completed.contains(r#"class="done"#));
    assert!(row("Old").contains("Reopen Old"));

    let (_, _, html) = send(&state, get("/l/someday", Some(&cookie))).await;
    assert!(
        html.contains(">Paint<") && html.contains("<h1>Someday</h1>"),
        "{html}"
    );

    // Only tasks for later: the usual empty state, then those.
    phone
        .quick_add("inbox", "Regatta in 9 days #sailing", today, &[])
        .unwrap();
    client.sync(&phone).await.unwrap();
    let (_, _, html) = send(&state, get("/l/%23sailing", Some(&cookie))).await;
    let empty = html.find(r#"<div class="empty">"#).expect("the empty state");
    let later = html
        .find(r#"<h2 class="day">Later</h2>"#)
        .expect("a Later heading");
    assert!(empty < later && later < html.find(">Regatta<").unwrap(), "{html}");

    let (_, _, html) = send(&state, get("/l/%23empty", Some(&cookie))).await;
    assert!(html.contains("Nothing here<"));
    let (status, _, _) = send(&state, get("/l/no-such-view", Some(&cookie))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn links_in_notes_and_tasks_can_be_clicked() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let note = phone
        .create_note(
            None,
            "Links\nsee https://a.example/x?a=1&b=\"2 and [the <plan>](www.b.example/p).\n- **https://c.example** javascript:alert(1)",
        )
        .unwrap();
    let task = phone.add_task(not_core::INBOX, "Read", today()).unwrap();
    phone
        .set_notes(&task, "A page\nhttps://www.d.example/post")
        .unwrap();
    client.sync(&phone).await.unwrap();

    let (_, _, html) = send(&state, get(&format!("/n/{note}"), Some(&cookie))).await;
    let to = |url: &str, shown: &str| {
        format!(r#"<a href="{url}" target="_blank" rel="noopener noreferrer">{shown}</a>"#)
    };
    for part in [
        format!(
            "see {}&quot;2 and ",
            to("https://a.example/x?a=1&amp;b=", "https://a.example/x?a=1&amp;b=")
        ),
        format!(" and {}.</p>", to("https://www.b.example/p", "the &lt;plan&gt;")),
        format!(
            "**{}** javascript:alert(1)",
            to("https://c.example", "https://c.example")
        ),
    ] {
        assert!(html.contains(&part), "{part}\nin\n{html}");
    }

    let (_, _, html) = send(&state, get(&format!("/t/{task}"), Some(&cookie))).await;
    assert!(
        html.contains(&to("https://www.d.example/post", "d.example")),
        "{html}"
    );
}

#[tokio::test]
async fn notes_list_by_folder_and_render_as_escaped_markdown() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let png = b"\x89PNG\r\n\x1a\npixels";
    let image = phone.add_image(png).unwrap();
    let trips = phone.create_folder(None, "Trips").unwrap();
    phone.create_folder(None, "Empty folder").unwrap();
    let lisbon = phone
        .create_note(
            Some(&trips),
            &format!(
                "# Lisbon <3\nSome <script>alert(1)</script> text\n\n## Do\n- tram 28\n* pastéis\n- [x] book\n### Eat\nafter list\n{}\nend",
                not_core::markdown::image_markup(&image)
            ),
        )
        .unwrap();
    let pinned = phone
        .create_note(None, "Shopping\nmilk\n- [ ] eggs <b>\n- [x] bread")
        .unwrap();
    phone.set_note_pinned(&pinned, true).unwrap();
    phone.create_note(None, "").unwrap();
    client.sync(&phone).await.unwrap();

    let (status, _, html) = send(&state, get("/notes", Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
    let trips_at = html.find("<h2>Trips</h2>").expect("a folder heading");
    assert!(
        html.find("Shopping").unwrap() < trips_at,
        "notes outside folders first"
    );
    assert!(html[trips_at..].contains("Lisbon &lt;3"));
    assert_eq!(
        html.matches("<strong><svg").count(),
        1,
        "the pinned one has its pin"
    );
    assert!(
        html.contains("<p>milk<br>☐ eggs &lt;b&gt;</p>"),
        "previews keep their lines, two of them, escaped: {html}"
    );
    assert!(html.contains("Untitled"), "an empty note");
    assert!(
        !html.contains("Empty folder"),
        "folders without notes are left out"
    );

    let (status, _, html) = send(&state, get(&format!("/n/{lisbon}"), Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("<title>Lisbon &lt;3 · not</title>"));
    let article = &html[html.find("<article").unwrap()..html.find("</article>").unwrap()];
    for part in [
        "<h1>Lisbon &lt;3</h1>",
        "<p>Some &lt;script&gt;alert(1)&lt;/script&gt; text</p>",
        "<br><h2>Do</h2><ul><li>tram 28</li><li>pastéis</li><li class=\"todo\">☑ book</li></ul><h3>Eat</h3>",
        &format!(r#"<p>after list</p><img src="/img/{image}" alt="" loading="lazy"><p>end</p>"#),
    ] {
        assert!(article.contains(part), "{part}\nin\n{article}");
    }
    assert!(!article.contains("not-image:"), "no markup shows");

    // The image the note points at, once the phone uploaded it.
    let response = not_server::router(state.clone())
        .oneshot(get(&format!("/img/{image}"), Some(&cookie)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&bytes[..], &png[..]);
    let missing = format!("{}.png", "b".repeat(64));
    let (status, _, _) = send(&state, get(&format!("/img/{missing}"), Some(&cookie))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send(&state, get("/img/..%2Fetc%2Fpasswd", Some(&cookie))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = send(&state, get("/n/999@1", Some(&cookie))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn pages_send_no_referrer_and_refuse_framing() {
    let state = AppState::in_memory().unwrap();
    for path in ["/login", "/s/not-a-token", "/healthz"] {
        let response = not_server::router(state.clone())
            .oneshot(get(path, None))
            .await
            .unwrap();
        let headers = response.headers();
        assert_eq!(headers["referrer-policy"], "no-referrer", "{path}");
        assert_eq!(headers["x-frame-options"], "DENY", "{path}");
        assert!(
            headers["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("frame-ancestors 'none'"),
            "{path}"
        );
    }
}

#[tokio::test]
async fn too_many_wrong_codes_pause_pairing_for_a_while() {
    let state = AppState::in_memory().unwrap();
    let good = state.create_pairing_code().unwrap();
    // The real clock, as web login uses it.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    for _ in 0..20 {
        assert!(matches!(
            state.pair_throttled("AAAAA-AAAAA", "Guess", now).unwrap(),
            not_server::PairOutcome::Refused
        ));
    }
    assert!(
        matches!(
            state.pair_throttled(&good.code, "Phone", now + 1).unwrap(),
            not_server::PairOutcome::Paused
        ),
        "even a good code waits"
    );
    let (status, location, _) = send(&state, post("/login", &format!("code={}", good.code), None)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/login?failed=busy"));

    // Ten minutes on, a new window: the good code still works (it hasn't been used).
    assert!(matches!(
        state
            .pair_throttled(&good.code, "Phone", now + 10 * 60_000)
            .unwrap(),
        not_server::PairOutcome::Paired(_)
    ));
}

#[tokio::test]
async fn the_web_has_habits_workouts_search_and_upcoming_by_day() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let today = utc_today();
    let stretch = phone
        .create_habit("Stretch <daily>", 1, not_core::EVERY_DAY)
        .unwrap();
    let gym = phone.create_workout(&today.to_string(), "Legs & back").unwrap();
    phone.add_exercise(&gym, "Squat", "3x5 100").unwrap();
    phone
        .quick_add(
            not_core::INBOX,
            "Water plants tomorrow every week #home",
            today,
            &[],
        )
        .unwrap();
    let trip = phone
        .quick_add(not_core::INBOX, "Trip in 3 days", today, &[])
        .unwrap();
    phone.add_task(&trip, "Pack", today).unwrap();
    client.sync(&phone).await.unwrap();

    // Every section is a step away, from every page.
    let (_, _, html) = send(&state, get("/l/inbox", Some(&cookie))).await;
    for link in [
        r#"href="/habits""#,
        r#"href="/notes""#,
        r#"href="/workouts""#,
        r#"action="/search""#,
    ] {
        assert!(html.contains(link), "{link}");
    }
    assert!(
        html.contains(r#"<a href="/l/%23home">"#) && html.contains("<span>home</span>"),
        "tags with open tasks are lists too"
    );
    let (_, _, html) = send(&state, get("/l/%23home", Some(&cookie))).await;
    assert!(html.contains("↻ Weekly"), "repeats show their rhythm: {html}");

    // Upcoming by day; the subtask stays under its task's day though it has no date itself.
    let (_, _, html) = send(&state, get("/l/upcoming", Some(&cookie))).await;
    let tomorrow = html
        .find(r#"<h2 class="day">Tomorrow</h2>"#)
        .expect("a day heading");
    let later_day = not_core::due_label(today.add_days(3), None, today);
    let trip_day = html
        .find(&format!(r#"<h2 class="day">{later_day}</h2>"#))
        .expect("Trip's day");
    let pack = html.find(">Pack<").unwrap();
    assert!(tomorrow < trip_day && trip_day < pack, "{html}");
    assert_eq!(html.matches(r#"<h2 class="day">"#).count(), 2, "{html}");

    // Habits: check in from the browser, and it flows back to the phone.
    let (_, _, html) = send(&state, get("/habits", Some(&cookie))).await;
    assert!(
        html.contains("Stretch &lt;daily&gt;") && html.contains("1 left today"),
        "{html}"
    );
    let (status, location, _) = send(&state, post(&format!("/h/{stretch}/toggle"), "", Some(&cookie))).await;
    assert_eq!(
        (status, location.as_deref()),
        (StatusCode::SEE_OTHER, Some("/habits"))
    );
    let (_, _, html) = send(&state, get("/habits", Some(&cookie))).await;
    assert!(
        html.contains("All done for today") && html.contains(r#"class="met""#),
        "{html}"
    );
    client.sync(&phone).await.unwrap();
    let summary = &phone.habits(&today.to_string()).unwrap()[0];
    assert!(summary.done);
    let (status, _, _) = send(&state, post("/h/1@2/toggle", "", Some(&cookie))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Workouts.
    let (_, _, html) = send(&state, get("/workouts", Some(&cookie))).await;
    assert!(
        html.contains("Legs &amp; back") && html.contains("Squat"),
        "{html}"
    );

    // Search finds by title, and ticks come back to the search.
    let (_, _, html) = send(&state, get("/search?q=pack", Some(&cookie))).await;
    assert!(html.contains(">Pack<") && !html.contains(">Trip<"), "{html}");
    assert!(html.contains(r#"value="/search?q=pack""#), "{html}");
    let (_, _, html) = send(&state, get("/search?q=%3Cnope%3E", Some(&cookie))).await;
    assert!(html.contains("Nothing matches “&lt;nope&gt;”"), "{html}");

    // It finds every kind, those of the section it was asked from first.
    phone.create_note(None, "Squat <form>").unwrap();
    phone
        .create_habit("Squat mobility", 1, not_core::EVERY_DAY)
        .unwrap();
    client.sync(&phone).await.unwrap();
    let (_, _, html) = send(&state, get("/notes", Some(&cookie))).await;
    assert!(html.contains(r#"name="in" value="notes""#) && html.contains(r#"placeholder="Search""#));
    let (_, _, html) = send(&state, get("/search?q=squat&in=notes", Some(&cookie))).await;
    let at = |s: &str| html.find(s).unwrap_or_else(|| panic!("{s}\n{html}"));
    let heading = |s: &str| at(&format!(r#"<h2 class="day">{s}</h2>"#));
    assert!(heading("Notes") < heading("Habits") && heading("Habits") < heading("Workouts"));
    assert!(html.contains("Squat &lt;form&gt;</a>"), "{html}");
    assert!(html.contains(&format!("/w/{gym}")), "{gym}: {html}");
    assert!(!html.contains(r#"<h2 class="day">Tasks</h2>"#), "{html}");

    // Signed out, none of it.
    for path in ["/habits", "/workouts", "/search?q=a"] {
        let (_, location, _) = send(&state, get(path, None)).await;
        assert_eq!(location.as_deref(), Some("/login"), "{path}");
    }
    let (_, location, _) = send(&state, post(&format!("/h/{stretch}/toggle"), "", None)).await;
    assert_eq!(location.as_deref(), Some("/login"));
}

/// `name=value` pairs as a browser would send them.
fn form(fields: &[(&str, &str)]) -> String {
    let encode = |s: &str| s.bytes().map(|b| format!("%{b:02X}")).collect::<String>();
    fields
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The value of a page's `name` input, unescaped.
fn value(html: &str, name: &str) -> String {
    let input = html
        .split("<input")
        .find(|i| i.contains(&format!("name=\"{name}\"")))
        .unwrap();
    let value = input.split("value=\"").nth(1).unwrap().split('"').next().unwrap();
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// What the page's form holds, as untouched fields, with `edits` made to it.
fn edited(html: &str, edits: &[(&str, &str)]) -> String {
    let was = value(html, "was");
    let shown: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&was).unwrap();
    let mut fields: Vec<(&str, &str)> = shown
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str().unwrap()))
        .collect();
    // An unticked box isn't sent.
    fields.retain(|(k, v)| !(*k == "someday" && v.is_empty()));
    for (k, v) in edits {
        fields.retain(|(name, _)| name != k);
        fields.push((k, v));
    }
    let back = value(html, "back");
    fields.push(("was", &was));
    fields.push(("back", &back));
    form(&fields)
}

#[tokio::test]
async fn a_tasks_page_edits_everything_about_it() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let id = phone.add_task("inbox", "Call <mum>", day()).unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());

    // The list links to it, and it goes back there.
    let (_, _, list) = send(&state, get("/l/inbox", c)).await;
    let href = format!("/t/{}?back=%2Fl%2Finbox", id);
    assert!(list.contains(&format!("href=\"{href}\"")), "{list}");
    let (status, _, html) = send(&state, get(&href, c)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("Call &lt;mum&gt;") && !html.contains("<mum>"),
        "escaped"
    );

    let edits = [
        ("title", "Call dad"),
        ("start", "2026-12-01"),
        ("time", "09:30"),
        ("deadline", "2026-12-05"),
        ("repeat", "every 2 weeks"),
        ("priority", "3"),
        ("tags", "#Family, phone"),
        ("notes", "First line\r\nsecond"),
    ];
    let page = format!("/t/{id}");
    let (status, location, _) = send(&state, post(&page, &edited(&html, &edits), c)).await;
    assert_eq!(
        (status, location.as_deref()),
        (StatusCode::SEE_OTHER, Some("/l/inbox"))
    );
    client.sync(&phone).await.unwrap();
    let t = phone.task_by_id(&id).unwrap();
    assert_eq!(t.title, "Call dad");
    assert_eq!(
        (t.start.as_deref(), t.time),
        (Some("2026-12-01"), Some(9 * 60 + 30))
    );
    assert_eq!(t.deadline.as_deref(), Some("2026-12-05"));
    assert_eq!(t.repeat.as_deref(), Some("FREQ=WEEKLY;INTERVAL=2"));
    assert_eq!(
        (t.priority, t.tags),
        (3, vec!["family".to_owned(), "phone".to_owned()])
    );
    assert_eq!(t.notes, "First line\nsecond");

    // Someday takes its day away; clearing the repeat ends it.
    let (_, _, html) = send(&state, get(&page, c)).await;
    send(
        &state,
        post(&page, &edited(&html, &[("someday", "on"), ("repeat", "")]), c),
    )
    .await;
    client.sync(&phone).await.unwrap();
    let t = phone.task_by_id(&id).unwrap();
    assert!(t.someday && t.start.is_none() && t.time.is_none() && t.repeat.is_none());
    assert_eq!(t.deadline.as_deref(), Some("2026-12-05"), "left alone");
}

#[tokio::test]
async fn a_month_end_repeat_keeps_its_day_when_edited_in_the_browser() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let date = |d: &str| not_core::date::Date::parse(d).unwrap();
    let id = phone
        .quick_add("inbox", "Rent 31/1/2027 every month", day(), &[])
        .unwrap();
    phone.set_completed(&id, true, date("2027-01-31")).unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());
    let page = format!("/t/{id}");

    // Its time changed, then its repeat typed again in other words: still the 31st.
    for edit in [("time", "09:00"), ("repeat", "every month")] {
        let (_, _, html) = send(&state, get(&page, c)).await;
        assert_eq!(value(&html, "repeat"), "Monthly");
        let (status, ..) = send(&state, post(&page, &edited(&html, &[edit]), c)).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.task_by_id(&id).unwrap().time, Some(9 * 60));
    phone.set_completed(&id, true, date("2027-02-28")).unwrap();
    assert_eq!(
        phone.task_by_id(&id).unwrap().start.as_deref(),
        Some("2027-03-31")
    );
}

#[tokio::test]
async fn saving_a_task_keeps_what_changed_elsewhere() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let id = phone.add_task("inbox", "Trip", day()).unwrap();
    phone.set_tags(&id, &["old".into(), "both".into()]).unwrap();
    phone.set_notes(&id, "pack").unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());
    let page = format!("/t/{id}");
    let (_, _, html) = send(&state, get(&page, c)).await;

    // The page is open while the phone edits.
    phone.rename(&id, "Trip to Lisbon").unwrap();
    phone.reschedule(std::slice::from_ref(&id), Some(day())).unwrap();
    phone
        .set_tags(&id, &["old".into(), "both".into(), "phone".into()])
        .unwrap();
    phone.set_notes(&id, "pack\npassport").unwrap();
    client.sync(&phone).await.unwrap();
    let edits = [
        ("priority", "2"),
        ("deadline", "2026-12-24"),
        ("tags", "#both #web"),
    ];
    send(&state, post(&page, &edited(&html, &edits), c)).await;
    client.sync(&phone).await.unwrap();
    let t = phone.task_by_id(&id).unwrap();
    assert_eq!((t.title.as_str(), t.priority), ("Trip to Lisbon", 2));
    assert_eq!(t.start.as_deref(), Some("2026-11-16"));
    assert_eq!(t.deadline.as_deref(), Some("2026-12-24"));
    assert_eq!(t.tags, ["both", "phone", "web"]);
    assert_eq!(t.notes, "pack\npassport");

    // Notes edited in both places: shown before anything is replaced, then the user's call.
    let (status, _, warned) = send(&state, post(&page, &edited(&html, &[("notes", "tickets")]), c)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(warned.contains("<pre>pack\npassport</pre>") && warned.contains("\ntickets</textarea>"));
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.task_by_id(&id).unwrap().notes, "pack\npassport");
    send(&state, post(&page, &edited(&warned, &[("notes", "tickets")]), c)).await;
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.task_by_id(&id).unwrap().notes, "tickets");
}

#[tokio::test]
async fn a_task_that_cant_be_saved_says_why_and_keeps_what_was_typed() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let id = phone.add_task("inbox", "Water plants", day()).unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());
    let page = format!("/t/{id}");
    let (_, _, html) = send(&state, get(&page, c)).await;
    for (field, bad, why) in [
        ("title", "  ", "needs a title"),
        ("repeat", "now & then", "“now &amp; then” isn"),
        ("start", "soon", "isn&#39;t a date"),
        ("time", "25:00", "isn&#39;t a time"),
        ("priority", "9", "isn&#39;t a priority"),
    ] {
        let sent = edited(&html, &[("notes", "typed"), (field, bad)]);
        let (status, _, answer) = send(&state, post(&page, &sent, c)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{field}");
        assert!(
            answer.contains(why) && answer.contains("\ntyped</textarea>"),
            "{field}: {answer}"
        );
    }
    client.sync(&phone).await.unwrap();
    let t = phone.task_by_id(&id).unwrap();
    assert_eq!(
        (t.title.as_str(), t.notes.as_str()),
        ("Water plants", ""),
        "nothing half saved"
    );

    // A repeat or a time alone gets the day it needs.
    let (_, _, html) = send(&state, get(&page, c)).await;
    send(
        &state,
        post(
            &page,
            &edited(&html, &[("time", "18:00"), ("repeat", "every day")]),
            c,
        ),
    )
    .await;
    client.sync(&phone).await.unwrap();
    let t = phone.task_by_id(&id).unwrap();
    assert_eq!(t.start, Some(utc_today().to_string()));
    assert_eq!((t.time, t.repeat.as_deref()), (Some(18 * 60), Some("FREQ=DAILY")));
}

#[tokio::test]
async fn subtasks_are_added_moved_out_deleted_and_brought_back() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let trip = phone.add_task("inbox", "Trip", day()).unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());

    let add = form(&[("text", "Book flights tomorrow"), ("back", "/l/inbox")]);
    let (_, location, _) = send(&state, post(&format!("/t/{trip}/add"), &add, c)).await;
    let trip_page = format!("/t/{trip}?back=%2Fl%2Finbox");
    assert_eq!(location.as_deref(), Some(trip_page.as_str()));
    client.sync(&phone).await.unwrap();
    let flights = phone.subtasks(&trip).unwrap().remove(0);
    assert_eq!(flights.title, "Book flights");
    assert!(flights.start.is_some());
    let (_, _, html) = send(&state, get(&trip_page, c)).await;
    assert!(html.contains("Book flights"));

    // Deleted from its own page: back on its parent's, with Undo.
    let (_, _, html) = send(&state, get(&format!("/t/{}?back=%2Fl%2Finbox", flights.id), c)).await;
    assert!(html.contains("Move out") && html.contains(">Trip</a>"));
    let after = html.split("/delete\"").nth(1).unwrap();
    let back = value(after, "back");
    let (_, location, _) = send(
        &state,
        post(&format!("/t/{}/delete", flights.id), &form(&[("back", &back)]), c),
    )
    .await;
    let location = location.unwrap();
    assert_eq!(location, format!("{trip_page}&deleted={}", flights.id));
    client.sync(&phone).await.unwrap();
    assert!(phone.subtasks(&trip).unwrap().is_empty());
    let (_, _, html) = send(&state, get(&location, c)).await;
    assert!(html.contains("“Book flights” deleted") && html.contains("Undo"));
    let (status, _, _) = send(&state, get(&format!("/t/{}", flights.id), c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a deleted task has no page");

    // Undone, twice: it's back, once.
    for _ in 0..2 {
        let (status, _, _) = send(
            &state,
            post(&format!("/t/{}/restore", flights.id), "back=/l/inbox", c),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.subtasks(&trip).unwrap().len(), 1);
    let (_, _, html) = send(&state, get(&location, c)).await;
    assert!(!html.contains("Undo"), "nothing left to undo");

    send(
        &state,
        post(&format!("/t/{}/out", flights.id), "back=/l/inbox", c),
    )
    .await;
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.task_by_id(&flights.id).unwrap().parent_id, None);

    // From a list, the list offers to undo.
    let (_, location, _) = send(&state, post(&format!("/t/{trip}/delete"), "back=/l/inbox", c)).await;
    let (_, _, html) = send(&state, get(&location.unwrap(), c)).await;
    assert!(html.contains("“Trip” deleted"));
}

#[tokio::test]
async fn task_pages_are_the_owners_and_lead_only_to_our_own() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let view = phone.create_view("Groceries", "#groceries").unwrap();
    let id = phone.add_task(&view, "milk", day()).unwrap();
    client.sync(&phone).await.unwrap();

    // Signed out, nothing opens or changes.
    for request in [
        get(&format!("/t/{id}"), None),
        post(&format!("/t/{id}"), "title=x", None),
        post(&format!("/t/{id}/add"), "text=x", None),
        post(&format!("/t/{id}/out"), "", None),
        post(&format!("/t/{id}/delete"), "", None),
        post(&format!("/t/{id}/restore"), "", None),
    ] {
        let (status, location, _) = send(&state, request).await;
        assert_eq!(
            (status, location.as_deref()),
            (StatusCode::SEE_OTHER, Some("/login"))
        );
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.task_by_id(&id).unwrap().title, "milk");

    // A guest who can tick still gets no way to the task's page.
    let share = client.create_share(&view, true).await.unwrap();
    let (_, _, html) = send(&state, get(&format!("/s/{}", share.token), None)).await;
    assert!(html.contains("milk") && !html.contains(&format!("href=\"/t/{id}")));

    for bad in [
        "https://evil.example",
        "//evil.example",
        "/\\evil.example",
        "/\t/evil.example",
    ] {
        let body = form(&[("back", bad)]);
        let (_, location, _) = send(&state, post(&format!("/t/{id}/out"), &body, Some(&cookie))).await;
        assert_eq!(location.as_deref(), Some("/"), "{bad:?}");
    }
}

#[tokio::test]
async fn the_choices_on_a_tasks_page_can_all_be_saved() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let id = phone.add_task("inbox", "Dentist", day()).unwrap();
    phone.set_tags(&id, &["health".into()]).unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());
    let page = format!("/t/{id}");
    let (_, _, html) = send(&state, get(&page, c)).await;
    assert!(
        html.contains(r##"data-tag="#health""##),
        "tags in use are offered"
    );

    let choices: Vec<String> = html
        .split("data-set=\"")
        .skip(1)
        .map(|b| b.split("\">").next().unwrap().replace("\" data-value=\"", "="))
        .collect();
    assert!(choices.iter().any(|c| c == "repeat=Weekly"), "{choices:?}");
    for choice in &choices {
        let (field, value) = choice.split_once('=').unwrap();
        let (_, _, html) = send(&state, get(&page, c)).await;
        let (status, _, answer) = send(&state, post(&page, &edited(&html, &[(field, value)]), c)).await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{choice}: {answer}");
        client.sync(&phone).await.unwrap();
        let t = phone.task_by_id(&id).unwrap();
        let stored = match field {
            "start" => t.start.unwrap_or_default(),
            "deadline" => t.deadline.unwrap_or_default(),
            _ => t.repeat.map_or_else(String::new, |r| {
                not_core::Repeat::parse_rrule(&r).unwrap().label()
            }),
        };
        assert_eq!(stored, value, "{field}");
    }

    // A title pasted over several lines stays one.
    let (_, _, html) = send(&state, get(&page, c)).await;
    send(
        &state,
        post(&page, &edited(&html, &[("title", "Dentist\r\nat 9")]), c),
    )
    .await;
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.task_by_id(&id).unwrap().title, "Dentist at 9");
}

#[tokio::test]
async fn pages_find_their_style_script_and_fonts() {
    let (state, base) = start().await;
    let (_, _, cookie) = phone_and_browser(&state, &base).await;
    let (_, _, html) = send(&state, get("/l/today", Some(&cookie))).await;
    assert!(
        html.contains("/app.js?") && html.contains("/style.css?"),
        "addressed by version"
    );
    let (_, _, login) = send(&state, get("/login", None)).await;
    assert!(login.contains("/style.css?") && !login.contains("/app.js"));
    for (path, kind) in [
        ("/style.css", "text/css; charset=utf-8"),
        ("/app.js", "text/javascript; charset=utf-8"),
        ("/icon.svg", "image/svg+xml"),
        ("/grain.png", "image/png"),
        ("/dm-sans.woff2", "font/woff2"),
        ("/dm-sans-ext.woff2", "font/woff2"),
    ] {
        let response = not_server::router(state.clone())
            .oneshot(get(path, None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], kind);
        assert!(
            response.headers()[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .contains("immutable")
        );
    }
}

/// A note form as sent by a browser: untouched but for `edits`, its lines ending in CRLF.
fn note_form(html: &str, edits: &[(&str, &str)]) -> String {
    let was = value(html, "was");
    let mut fields: std::collections::BTreeMap<String, String> = serde_json::from_str(&was).unwrap();
    for (k, v) in edits {
        fields.insert((*k).to_owned(), (*v).to_owned());
    }
    let body = fields["body"].replace('\n', "\r\n");
    form(&[("body", &body), ("folder", &fields["folder"]), ("was", &was)])
}

#[tokio::test]
async fn notes_are_written_moved_and_pinned_in_the_browser() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let trips = phone.create_folder(None, "Trips <3").unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());

    let (_, _, html) = send(&state, get("/notes", c)).await;
    assert!(html.contains("No notes yet") && html.contains(r#"href="/notes/new""#));
    let (status, _, html) = send(&state, get("/notes/new", c)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Trips &lt;3</option>"));

    // Nothing written, nothing made.
    let (_, location, _) = send(
        &state,
        post("/notes/new", &note_form(&html, &[("body", " \n")]), c),
    )
    .await;
    assert_eq!(location.as_deref(), Some("/notes"));
    let text = "\nLisbon\n- [ ] book </textarea><b>";
    let (_, location, _) = send(
        &state,
        post(
            "/notes/new",
            &note_form(&html, &[("body", text), ("folder", &trips)]),
            c,
        ),
    )
    .await;
    client.sync(&phone).await.unwrap();
    let notes = phone.notes(None).unwrap();
    assert_eq!(notes.len(), 1);
    let id = notes[0].id.clone();
    let page = format!("/n/{id}");
    assert_eq!(location.as_deref(), Some(page.as_str()));
    assert_eq!(phone.note_body(&id).unwrap(), text, "with plain line breaks");
    assert_eq!(notes[0].folder_id.as_deref(), Some(trips.as_str()));

    // Edited, and out of its folder.
    let (_, _, html) = send(&state, get(&page, c)).await;
    assert!(html.contains(&format!(r#"href="{page}/edit""#)));
    let (_, _, html) = send(&state, get(&format!("{page}/edit"), c)).await;
    assert!(html.contains(">\n\nLisbon\n- [ ] book &lt;/textarea&gt;&lt;b&gt;</textarea>"));
    assert!(html.contains(&format!(r#"value="{trips}" selected"#)));
    let sent = note_form(&html, &[("body", "Porto\n- [x] book"), ("folder", "")]);
    let (_, location, _) = send(&state, post(&page, &sent, c)).await;
    assert_eq!(location.as_deref(), Some(page.as_str()));
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.note_body(&id).unwrap(), "Porto\n- [x] book");
    assert_eq!(phone.notes(None).unwrap()[0].folder_id, None);

    // Pinning twice keeps it pinned.
    for (pinned, expected) in [("on", true), ("on", true), ("", false)] {
        send(
            &state,
            post(&format!("{page}/pin"), &form(&[("pinned", pinned)]), c),
        )
        .await;
        client.sync(&phone).await.unwrap();
        assert_eq!(phone.notes(None).unwrap()[0].pinned, expected);
    }
}

#[tokio::test]
async fn saving_a_note_keeps_what_changed_elsewhere() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let trips = phone.create_folder(None, "Trips").unwrap();
    let work = phone.create_folder(None, "Work").unwrap();
    let id = phone.create_note(None, "Trip\npack\nbook\nend").unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());
    let (page, edit) = (format!("/n/{id}"), format!("/n/{id}/edit"));
    let body = |phone: &Store| phone.note_body(&id).unwrap();

    // Different lines, and a move on the phone: all of it stays.
    let (_, _, html) = send(&state, get(&edit, c)).await;
    phone.set_note_body(&id, "Trip\npack\nbook\nend\nbus").unwrap();
    phone.move_note(&id, Some(&trips)).unwrap();
    client.sync(&phone).await.unwrap();
    let sent = note_form(&html, &[("body", "Lisbon\npack\nbook\nend")]);
    let (status, _, _) = send(&state, post(&page, &sent, c)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    client.sync(&phone).await.unwrap();
    assert_eq!(body(&phone), "Lisbon\npack\nbook\nend\nbus");
    assert_eq!(
        phone.notes(None).unwrap()[0].folder_id.as_deref(),
        Some(trips.as_str())
    );

    // The same line: shown first, replaced only when saved again.
    let (_, _, html) = send(&state, get(&edit, c)).await;
    phone
        .set_note_body(&id, "Porto <b>\npack\nbook\nend\nbus")
        .unwrap();
    client.sync(&phone).await.unwrap();
    let sent = note_form(&html, &[("body", "Faro\npack")]);
    let (status, _, warned) = send(&state, post(&page, &sent, c)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(warned.contains("Porto &lt;b&gt;") && warned.contains(">\nFaro\npack</textarea>"));
    client.sync(&phone).await.unwrap();
    assert!(body(&phone).starts_with("Porto"));
    let sent = note_form(&warned, &[("body", "Faro\npack")]);
    send(&state, post(&page, &sent, c)).await;
    client.sync(&phone).await.unwrap();
    assert_eq!(body(&phone), "Faro\npack");

    // Into a folder that's gone: refused, with the text kept.
    let (_, _, html) = send(&state, get(&edit, c)).await;
    phone.delete_note_or_folder(&work).unwrap();
    client.sync(&phone).await.unwrap();
    let sent = note_form(&html, &[("body", "typed"), ("folder", &work)]);
    let (status, _, html) = send(&state, post(&page, &sent, c)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(html.contains("folder was deleted") && html.contains(">\ntyped</textarea>"));

    // Deleted on the phone: what was typed can still become a note.
    phone.delete_note_or_folder(&id).unwrap();
    client.sync(&phone).await.unwrap();
    let sent = note_form(&html, &[("body", "typed"), ("folder", &trips)]);
    let (status, _, html) = send(&state, post(&page, &sent, c)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(html.contains(r#"action="/notes/new""#) && html.contains(">\ntyped</textarea>"));
}

#[tokio::test]
async fn deleted_notes_come_back_with_undo() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let trips = phone.create_folder(None, "Trips").unwrap();
    let id = phone.create_note(Some(&trips), "Lisbon\ntram").unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());

    // With the button, or by emptying it.
    let (_, _, html) = send(&state, get(&format!("/n/{id}/edit"), c)).await;
    for (path, sent) in [
        (format!("/n/{id}/delete"), String::new()),
        (format!("/n/{id}"), note_form(&html, &[("body", "")])),
    ] {
        let (_, location, _) = send(&state, post(&path, &sent, c)).await;
        assert_eq!(location.as_deref(), Some(format!("/notes?deleted={id}").as_str()));
        client.sync(&phone).await.unwrap();
        assert!(phone.notes(None).unwrap().is_empty());
        let (_, _, html) = send(&state, get(&location.unwrap(), c)).await;
        assert!(html.contains("“Lisbon” deleted") && html.contains(&format!("/n/{id}/restore")));
        let (status, _, _) = send(&state, get(&format!("/n/{id}"), c)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        for _ in 0..2 {
            let (status, _, _) = send(&state, post(&format!("/n/{id}/restore"), "back=/notes", c)).await;
            assert_eq!(status, StatusCode::SEE_OTHER);
        }
        client.sync(&phone).await.unwrap();
        assert_eq!(phone.note_body(&id).unwrap(), "Lisbon\ntram");
    }

    // A folder isn't a note: it can't be deleted this way.
    let (status, _, _) = send(&state, post(&format!("/n/{trips}/delete"), "", c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Signed out, nothing opens or changes.
    for request in [
        get("/notes/new", None),
        post("/notes/new", "body=x", None),
        get(&format!("/n/{id}/edit"), None),
        post(&format!("/n/{id}"), "body=x", None),
        post(&format!("/n/{id}/pin"), "pinned=on", None),
        post(&format!("/n/{id}/delete"), "", None),
        post(&format!("/n/{id}/restore"), "", None),
    ] {
        let (status, location, _) = send(&state, request).await;
        assert_eq!(
            (status, location.as_deref()),
            (StatusCode::SEE_OTHER, Some("/login"))
        );
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.note_body(&id).unwrap(), "Lisbon\ntram");
}

/// A habit form as sent by a browser: untouched but for `edits`; an empty value isn't sent, as an
/// unticked box.
fn habit_form(html: &str, edits: &[(&str, &str)]) -> String {
    let was = value(html, "was");
    let mut fields: std::collections::BTreeMap<String, String> = serde_json::from_str(&was).unwrap();
    for (k, v) in edits {
        fields.insert((*k).to_owned(), (*v).to_owned());
    }
    fields.retain(|_, v| !v.is_empty());
    let mut fields: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    fields.push(("was", &was));
    if html.contains(r#"name="kind""#) {
        fields.push(("kind", "timed"));
    }
    form(&fields)
}

#[tokio::test]
async fn habits_are_made_edited_and_deleted_in_the_browser() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let c = Some(cookie.as_str());
    let day = utc_today().to_string();
    let habits = |phone: &Store| -> Vec<not_core::Habit> {
        phone.habits(&day).unwrap().into_iter().map(|h| h.habit).collect()
    };

    let (_, _, html) = send(&state, get("/habits", c)).await;
    assert!(html.contains("No habits yet") && html.contains(r#"href="/habits/new""#));

    let (_, _, new) = send(&state, get("/habits/new", c)).await;
    // What can't be a habit says why, with what was typed.
    let no_days = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].map(|d| (d, ""));
    for (edits, why) in [
        (vec![("title", " "), ("goal", "3")], "needs a name"),
        (vec![("title", "Run"), ("goal", "0")], "at least once"),
        (
            vec![("title", "Run"), ("goal", "<b>")],
            "“&lt;b&gt;” isn&#39;t a number",
        ),
        (
            [vec![("title", "Run")], no_days.to_vec()].concat(),
            "at least one day",
        ),
    ] {
        let (status, _, html) = send(&state, post("/habits/new", &habit_form(&new, &edits), c)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(html.contains(why), "{why}\n{html}");
    }
    let sent = habit_form(
        &new,
        &[("title", "Run <fast>"), ("goal", "3"), ("period", "week")],
    );
    let (_, location, _) = send(&state, post("/habits/new", &sent, c)).await;
    assert_eq!(location.as_deref(), Some("/habits"));
    client.sync(&phone).await.unwrap();
    let run = habits(&phone).remove(0);
    assert_eq!(
        (run.title.as_str(), run.goal, run.period, run.timed),
        ("Run <fast>", 3, not_core::Period::Week, None)
    );

    // Edited here and on the phone at once: both stay.
    let page = format!("/h/{}", run.id);
    let (_, _, html) = send(&state, get("/habits", c)).await;
    assert!(html.contains(&format!(r#"href="{page}">Run &lt;fast&gt;</a>"#)));
    let (_, _, html) = send(&state, get(&page, c)).await;
    phone
        .update_habit(&run.id, "Jog", 3, not_core::EVERY_DAY, not_core::Period::Week)
        .unwrap();
    client.sync(&phone).await.unwrap();
    let sent = habit_form(&html, &[("goal", "2"), ("period", "day"), ("sun", "")]);
    let (status, _, _) = send(&state, post(&page, &sent, c)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    client.sync(&phone).await.unwrap();
    let jog = habits(&phone).remove(0);
    assert_eq!(
        (jog.title.as_str(), jog.goal, jog.period, jog.days),
        ("Jog", 2, not_core::Period::Day, 0b011_1111)
    );

    // A reminder time, and a while on hold.
    let (_, _, html) = send(&state, get(&page, c)).await;
    send(&state, post(&page, &habit_form(&html, &[("remind", "08:05")]), c)).await;
    let (_, _, html) = send(&state, get(&page, c)).await;
    assert!(html.contains(r#"name="remind" value="08:05""#) && html.contains("Put on hold"));
    send(&state, post(&format!("{page}/hold"), "on=on", c)).await;
    client.sync(&phone).await.unwrap();
    let held = phone.habits(&day).unwrap().remove(0);
    assert_eq!((held.on_hold, held.habit.remind_at), (true, Some(485)));
    let (_, _, html) = send(&state, get("/habits", c)).await;
    assert!(html.contains("On hold") && html.contains("All done for today"));
    send(&state, post(&format!("{page}/hold"), "on=", c)).await;
    client.sync(&phone).await.unwrap();
    assert!(!phone.habits(&day).unwrap()[0].on_hold);

    // Deleted, and back with Undo, twice.
    let (_, location, _) = send(&state, post(&format!("{page}/delete"), "", c)).await;
    client.sync(&phone).await.unwrap();
    assert!(habits(&phone).is_empty());
    let (_, _, html) = send(&state, get(&location.unwrap(), c)).await;
    assert!(html.contains("“Jog” deleted") && html.contains(&format!("{page}/restore")));
    let (status, _, _) = send(&state, get(&page, c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for _ in 0..2 {
        let (status, _, _) = send(&state, post(&format!("{page}/restore"), "", c)).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(habits(&phone).len(), 1);

    // Signed out, nothing opens or changes.
    for request in [
        get("/habits/new", None),
        post("/habits/new", "title=x", None),
        get(&page, None),
        post(&page, "title=x", None),
        post(&format!("{page}/switch"), "ago=0", None),
        post(&format!("{page}/hold"), "on=on", None),
        post(&format!("{page}/delete"), "", None),
        post(&format!("{page}/restore"), "", None),
    ] {
        let (_, location, _) = send(&state, request).await;
        assert_eq!(location.as_deref(), Some("/login"));
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(habits(&phone)[0].title, "Jog");
}

#[tokio::test]
async fn timed_habits_are_made_and_switched_now_or_a_while_ago() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let c = Some(cookie.as_str());
    let (_, _, new) = send(&state, get("/habits/new?kind=timed", c)).await;
    let sent = habit_form(
        &new,
        &[
            ("title", "Retainer"),
            ("aim", "off"),
            ("hours", "2"),
            ("minutes", "30"),
            ("usual", "on"),
            ("nudge", "45"),
        ],
    );
    send(&state, post("/habits/new", &sent, c)).await;
    client.sync(&phone).await.unwrap();
    let habit = phone.habits(&utc_today().to_string()).unwrap().remove(0).habit;
    assert_eq!(
        (habit.goal, habit.timed),
        (
            150,
            Some(not_core::TimedRule {
                at_most_off: true,
                usual_on: true,
                nudge_minutes: 45
            })
        )
    );
    let page = format!("/h/{}", habit.id);
    let switch = format!("{page}/switch");
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
    };
    // Its last switch: minutes ago, and which way.
    let last = |phone: &Store| {
        let switches = phone.habit_switches(&habit.id).unwrap();
        let (at, on) = *switches.last().unwrap();
        (switches.len(), (now() - at) / 60_000, on)
    };
    let (_, _, html) = send(&state, get("/habits", c)).await;
    assert!(html.contains("Not started") && html.contains("Start Retainer"));

    for (sent, expected) in [
        ("on=on&ago=60", (1, 60, true)),
        // Said twice, or from a page left open: nothing more happens.
        ("on=on&ago=0", (1, 60, true)),
        ("on=&ago=15", (2, 15, false)),
        // No: half an hour ago. No: five minutes.
        ("on=&ago=30", (2, 30, false)),
        ("on=&ago=5", (2, 5, false)),
        // Not times: nothing changes.
        ("on=on&ago=-5", (2, 5, false)),
        ("on=on&ago=99999", (2, 5, false)),
        ("on=on&at=", (2, 5, false)),
        ("on=on&at=25%3A00", (2, 5, false)),
        ("on=on&ago=0", (3, 0, true)),
    ] {
        let (_, location, _) = send(&state, post(&switch, &format!("{sent}&back={page}"), c)).await;
        assert_eq!(location.as_deref(), Some(page.as_str()));
        client.sync(&phone).await.unwrap();
        assert_eq!(last(&phone), expected, "{sent}");
    }

    // A clock time is the visitor's, two hours east of UTC here, and never in the future.
    let local = now() / 60_000 + 120;
    let abroad = format!("{cookie}; not_tzo=-120");
    for (minutes_ago, expected) in [(10, 10), (-10, 24 * 60 - 10)] {
        let at = (local - minutes_ago).rem_euclid(24 * 60);
        let sent = format!("on=&at={:02}%3A{:02}", at / 60, at % 60);
        send(&state, post(&switch, &sent, Some(&abroad))).await;
        client.sync(&phone).await.unwrap();
        let (_, ago, on) = last(&phone);
        assert!((ago - expected).abs() <= 1 && !on, "{sent}: {ago}");
    }

    let (_, _, html) = send(&state, get(&page, c)).await;
    assert!(html.contains("Paused since") && html.contains("Resume") && html.contains("over"));
    // Switches say which way; the check-in's toggle isn't for these, nor the other way round.
    let (status, _, _) = send(&state, post(&format!("{page}/toggle"), "", c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let count = phone.create_habit("Stretch", 1, not_core::EVERY_DAY).unwrap();
    client.sync(&phone).await.unwrap();
    let (status, _, _) = send(&state, post(&format!("/h/{count}/switch"), "on=on&ago=0", c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_tap_past_a_habits_goal_takes_one_check_in_back() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let water = phone.create_habit("Water", 4, not_core::EVERY_DAY).unwrap();
    client.sync(&phone).await.unwrap();
    for _ in 0..4 {
        send(&state, post(&format!("/h/{water}/toggle"), "", Some(&cookie))).await;
    }

    // The ring shows at once where the tap leads: three of four, not an empty day.
    let (_, _, html) = send(&state, get("/habits", Some(&cookie))).await;
    assert!(
        html.contains("4 of 4 today") && html.contains(r#"data-next="75""#) && html.contains("Undo Water"),
        "{html}"
    );
    send(&state, post(&format!("/h/{water}/toggle"), "", Some(&cookie))).await;
    let (_, _, html) = send(&state, get("/habits", Some(&cookie))).await;
    assert!(
        html.contains("3 of 4 today") && html.contains(r#"data-next="100""#),
        "{html}"
    );
}

#[tokio::test]
async fn smart_lists_are_made_edited_and_deleted_in_the_browser() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    phone
        .quick_add(not_core::INBOX, "Mow #home !1", today(), &[])
        .unwrap();
    phone
        .quick_add(not_core::INBOX, "Report #work", today(), &[])
        .unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());
    let saved = |phone: &Store| -> Vec<(String, String, String)> {
        let views = phone.views(utc_today()).unwrap();
        let mine = views.into_iter().filter(|v| !v.built_in);
        mine.map(|v| (v.id, v.title, v.query)).collect()
    };

    // From a tag's page, which starts the choices off.
    let (_, _, html) = send(&state, get("/l/%23home", c)).await;
    assert!(html.contains(r#"href="/lists/new?q=%23home""#) && html.contains(r#"href="/lists/new""#));
    let (_, _, html) = send(&state, get("/lists/new?q=%23home", c)).await;
    assert!(html.contains(r#"name="tag" value="home" checked"#) && html.contains("1 task now."));
    let was = value(&html, "was");

    // Nothing picked, or a filter that doesn't work: says why, keeps what was typed, makes nothing.
    for (sent, why) in [
        (vec![("title", "Mine"), ("when", "")], "Pick at least one thing"),
        (vec![("title", "Mine"), ("query", " ")], "Type a filter first"),
        (
            vec![("title", "Mine"), ("query", "#home or")],
            "nothing on one side of &quot;or&quot;",
        ),
        (
            vec![("title", "Mine"), ("query", "\"<b>")],
            "a quote isn&#39;t closed",
        ),
    ] {
        let (status, _, html) = send(&state, post("/lists/new", &form(&sent), c)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            html.contains(why) && html.contains("Mine</textarea>"),
            "{why}\n{html}"
        );
        assert!(!html.contains("\"<b>"), "escaped");
    }

    // Picked; two tags mean either, and it's named after its choices.
    let picked = [
        ("title", ""),
        ("tag", "home"),
        ("tag", "work"),
        ("when", ""),
        ("high", "on"),
        ("was", was.as_str()),
    ];
    let (_, _, said) = send(&state, post("/lists/preview", &form(&picked), c)).await;
    let said: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        (said["says"].as_str(), said["title"].as_str()),
        (Some("1 task now."), Some("Home or work, high priority"))
    );
    let (_, location, _) = send(&state, post("/lists/new", &form(&picked), c)).await;
    client.sync(&phone).await.unwrap();
    let (id, title, query) = saved(&phone).remove(0);
    assert_eq!(location, Some(format!("/l/{id}")));
    assert_eq!(
        (title.as_str(), query.as_str()),
        ("Home or work, high priority", "#home !1 or #work !1")
    );
    let edit = format!("/l/{id}/edit");
    let (_, _, html) = send(&state, get(&format!("/l/{id}"), c)).await;
    assert!(html.contains("Mow") && !html.contains(">Report<") && html.contains(&edit));

    // The same filter as text, and back, without saving anything.
    let (_, _, html) = send(&state, get(&edit, c)).await;
    let was = value(&html, "was");
    let mut sent = picked.to_vec();
    sent[0] = ("title", "Soon");
    sent[5] = ("was", &was);
    sent.push(("show", "text"));
    let (status, _, html) = send(&state, post(&edit, &form(&sent), c)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&html, "query"), "#home !1 or #work !1");
    assert!(html.contains("Soon</textarea>") && html.contains(r#"data-dirty="1""#));
    for (query, back) in [("#home week", true), ("#home -report", false)] {
        let sent = form(&[("query", query), ("was", &was), ("show", "picks")]);
        let (_, _, html) = send(&state, post(&edit, &sent, c)).await;
        assert_eq!(html.contains(r#"value="week" checked"#), back);
        assert_eq!(html.contains("can&#39;t say this filter"), !back);
    }

    // All of the tags: `#home week #work` opens as choices, and picking any of them again undoes it.
    let sent = form(&[("query", "#home week #work"), ("was", &was), ("show", "picks")]);
    let (_, _, html) = send(&state, post(&edit, &sent, c)).await;
    assert!(html.contains(r#"name="match" value="all" checked"#), "{html}");
    for (how, query) in [("all", "#home #work"), ("any", "#home or #work")] {
        let sent = form(&[
            ("tag", "home"),
            ("tag", "work"),
            ("match", how),
            ("was", &was),
            ("show", "text"),
        ]);
        let (_, _, html) = send(&state, post(&edit, &sent, c)).await;
        assert_eq!(value(&html, "query"), query);
    }

    // The filter typed here, the name changed on the phone at once: both stay.
    phone.update_view(&id, "Chores", &query).unwrap();
    client.sync(&phone).await.unwrap();
    let sent = form(&[
        ("title", "Home or work, high priority"),
        ("query", "#home -report"),
        ("was", &was),
    ]);
    let (status, _, _) = send(&state, post(&edit, &sent, c)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    client.sync(&phone).await.unwrap();
    let (_, title, query) = saved(&phone).remove(0);
    assert_eq!((title.as_str(), query.as_str()), ("Chores", "#home -report"));
    let (_, _, html) = send(&state, get(&edit, c)).await;
    assert_eq!(value(&html, "query"), "#home -report", "opens as text");

    // Only renamed: a filter written another way stays as it was written.
    phone.update_view(&id, "Chores", "#work  OR #home").unwrap();
    client.sync(&phone).await.unwrap();
    let (_, _, html) = send(&state, get(&edit, c)).await;
    let was = value(&html, "was");
    let sent = form(&[("title", "Jobs"), ("tag", "home"), ("tag", "work"), ("was", &was)]);
    send(&state, post(&edit, &sent, c)).await;
    client.sync(&phone).await.unwrap();
    let (_, title, query) = saved(&phone).remove(0);
    assert_eq!((title.as_str(), query.as_str()), ("Jobs", "#work  OR #home"));

    // Deleted, its tasks stay; back with Undo, twice.
    let (_, location, _) = send(&state, post(&format!("/l/{id}/delete"), "", c)).await;
    client.sync(&phone).await.unwrap();
    assert!(saved(&phone).is_empty() && phone.all_tasks().unwrap().len() == 2);
    let (_, _, html) = send(&state, get(&location.unwrap(), c)).await;
    assert!(html.contains("“Jobs” deleted"));
    for _ in 0..2 {
        let (_, location, _) = send(&state, post(&format!("/l/{id}/restore"), "", c)).await;
        assert_eq!(location, Some(format!("/l/{id}")));
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(saved(&phone).len(), 1);

    // The built-in lists can't be edited or deleted.
    for request in [
        get("/l/today/edit", c),
        post("/l/today/edit", "query=all", c),
        post("/l/today/delete", "", c),
        post("/l/today/restore", "", c),
    ] {
        assert_eq!(send(&state, request).await.0, StatusCode::NOT_FOUND);
    }
    // Signed out, nothing opens or changes.
    for request in [
        get("/lists/new", None),
        post("/lists/new", "query=all", None),
        post("/lists/preview", "query=all", None),
        get(&edit, None),
        post(&edit, "title=x&query=all", None),
        post(&format!("/l/{id}/delete"), "", None),
        post(&format!("/l/{id}/restore"), "", None),
    ] {
        let (_, location, _) = send(&state, request).await;
        assert_eq!(location.as_deref(), Some("/login"));
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(saved(&phone).remove(0).1, "Jobs");
}

#[tokio::test]
async fn workouts_are_started_logged_and_edited_in_the_browser() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let today = utc_today();
    let old = phone
        .create_workout(&today.add_days(-7).to_string(), "Push")
        .unwrap();
    phone
        .add_exercise(&old, "Bench <b>", "✓ E 18kg x 10\n✓ 24kg x 10 x 2")
        .unwrap();
    phone.add_exercise(&old, "Dips", "✓ 12 x 3").unwrap();
    phone.pin_workout("Push", "strength").unwrap();
    client.sync(&phone).await.unwrap();
    let c = Some(cookie.as_str());

    // From the pin: today's copy, without sets; the pin opens it again after that.
    let (_, _, html) = send(&state, get("/workouts", c)).await;
    assert!(html.contains(r#"name="pin" value="Push""#) && html.contains(&format!(r#"href="/w/{old}""#)));
    let (_, page, _) = send(&state, post("/workouts/new", "pin=Push", c)).await;
    let (_, again, _) = send(&state, post("/workouts/new", "pin=Push", c)).await;
    assert_eq!(page, again);
    let page = page.unwrap();
    let id = page.trim_start_matches("/w/").to_owned();
    client.sync(&phone).await.unwrap();
    let workout = |phone: &Store| phone.workout(&id).unwrap();
    let w = workout(&phone);
    assert_eq!((w.title.as_str(), w.date), ("Push", today.to_string()));
    let bench = format!("/e/{}", w.exercises[0].id);

    // Last time's sets as a plan, then ticked and added to.
    let (_, _, html) = send(&state, get(&page, c)).await;
    assert!(
        html.contains("Bench &lt;b&gt;") && html.contains("24 kg × 10 × 2") && html.contains("0 of 2 done")
    );
    send(&state, post(&format!("{bench}/last"), "", c)).await;
    for (index, raw) in [("0", "E 18kg x 10"), ("1", "24kg x 10"), ("2", "24kg x 10")] {
        let sent = form(&[("index", index), ("raw", raw), ("done", "on")]);
        // Twice, as from a double tap.
        for _ in 0..2 {
            let (_, location, _) = send(&state, post(&format!("{bench}/tick"), &sent, c)).await;
            assert_eq!(location.as_deref(), Some(page.as_str()));
        }
    }
    client.sync(&phone).await.unwrap();
    assert!(workout(&phone).exercises[0].done, "its last set ticks it off");
    send(
        &state,
        post(&format!("{bench}/add"), &form(&[("text", "26kg x 8 x 2")]), c),
    )
    .await;
    let done = "✓ E 18kg x 10\n✓ 24kg x 10\n✓ 24kg x 10\n✓ 26kg x 8\n✓ 26kg x 8";
    client.sync(&phone).await.unwrap();
    assert_eq!(workout(&phone).exercises[0].sets, done);

    // Everything ticked off: done, with something to go on with.
    let dips = format!("/e/{}", workout(&phone).exercises[1].id);
    phone.add_exercise(&old, "Plank", "").unwrap();
    client.sync(&phone).await.unwrap();
    send(&state, post(&format!("{dips}/done"), "done=on", c)).await;
    let (_, _, html) = send(&state, get(&page, c)).await;
    assert!(html.contains("Workout done: 2 exercises, 4 sets"), "{html}");
    assert!(html.contains("One more?") && html.contains(r#"name="text" value="Plank""#));
    send(
        &state,
        post(&format!("{page}/add"), &form(&[("text", " Plank\r\n<i> ")]), c),
    )
    .await;
    send(&state, post(&format!("{page}/add"), "text=+", c)).await;
    client.sync(&phone).await.unwrap();
    let names = |phone: &Store| -> Vec<String> {
        let exercises = phone.workout(&id).unwrap().exercises;
        exercises.into_iter().map(|e| e.name).collect()
    };
    assert_eq!(names(&phone), ["Bench <b>", "Dips", "Plank <i>"]);

    // Moved: up, and no further than the top.
    for _ in 0..3 {
        send(&state, post(&format!("{dips}/move"), "to=up", c)).await;
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(names(&phone), ["Dips", "Bench <b>", "Plank <i>"]);
    send(&state, post(&format!("{dips}/move"), "to=down", c)).await;

    // As text, while the phone logs another set: both stay. The same line: asks first.
    let (_, _, html) = send(&state, get(&bench, c)).await;
    assert!(html.contains("Other times") && html.contains(&format!(r#"href="/w/{old}""#)));
    let was = value(&html, "was");
    let bench_id = bench.trim_start_matches("/e/");
    phone.log_sets(bench_id, "28kg x 5").unwrap();
    client.sync(&phone).await.unwrap();
    let mine = done
        .replace("✓ E 18kg x 10", "✓ E 20kg x 10")
        .replace('\n', "\r\n");
    let sent = form(&[("title", "Bench"), ("sets", &mine), ("was", &was)]);
    let (status, _, _) = send(&state, post(&bench, &sent, c)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    client.sync(&phone).await.unwrap();
    let exercise = workout(&phone).exercises.remove(0);
    assert_eq!(
        (exercise.name.as_str(), exercise.sets),
        ("Bench", format!("{}\n✓ 28kg x 5", mine.replace("\r\n", "\n")))
    );
    let sent = form(&[("title", "Bench"), ("sets", "22kg x 1"), ("was", &was)]);
    let (status, _, html) = send(&state, post(&bench, &sent, c)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(html.contains("28kg x 5</pre>") && html.contains(">\n22kg x 1</textarea>"));
    let (status, _, html) = send(&state, post(&bench, "title=+&sets=1", c)).await;
    assert!(status == StatusCode::BAD_REQUEST && html.contains("needs a name"));

    // Renamed here, moved to another day on the phone.
    let (_, _, html) = send(&state, get(&format!("{page}/edit"), c)).await;
    let was = value(&html, "was");
    let yesterday = today.add_days(-1).to_string();
    phone.update_workout(&id, &yesterday, "Push").unwrap();
    client.sync(&phone).await.unwrap();
    let today_text = today.to_string();
    let sent = form(&[("title", "Push day"), ("date", &today_text), ("was", &was)]);
    send(&state, post(&format!("{page}/edit"), &sent, c)).await;
    client.sync(&phone).await.unwrap();
    let w = workout(&phone);
    assert_eq!((w.title.as_str(), w.date), ("Push day", yesterday));
    let sent = form(&[("title", "x"), ("date", "<soon>"), ("was", &was)]);
    let (status, _, html) = send(&state, post(&format!("{page}/edit"), &sent, c)).await;
    assert!(status == StatusCode::BAD_REQUEST && html.contains("“&lt;soon&gt;” isn"));

    // An exercise, then the workout, deleted and back with Undo, twice.
    let (_, location, _) = send(&state, post(&format!("{bench}/delete"), "", c)).await;
    let (_, _, html) = send(&state, get(&location.unwrap(), c)).await;
    assert!(html.contains("“Bench” deleted") && html.contains(&format!("{bench}/restore")));
    let (status, _, _) = send(&state, get(&bench, c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for _ in 0..2 {
        let (_, location, _) = send(&state, post(&format!("{bench}/restore"), "", c)).await;
        assert_eq!(location.as_deref(), Some(page.as_str()));
    }
    let (_, location, _) = send(&state, post(&format!("{page}/delete"), "", c)).await;
    client.sync(&phone).await.unwrap();
    assert!(phone.workout(&id).is_err());
    let (_, _, html) = send(&state, get(&location.unwrap(), c)).await;
    assert!(html.contains("“Push day · "));
    for request in [
        get(&page, c),
        get(&bench, c),
        post(&format!("{bench}/add"), "text=5", c),
    ] {
        assert_eq!(send(&state, request).await.0, StatusCode::NOT_FOUND);
    }
    for _ in 0..2 {
        let (status, _, _) = send(&state, post(&format!("{page}/restore"), "", c)).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(workout(&phone).exercises.len(), 3);

    // Sets one a line are said together: last time's, on the older workout's own exercise page.
    let older = phone.workout(&old).unwrap().exercises[0].id.clone();
    phone
        .update_exercise(&older, "Bench", "24kg x 10\n24kg x 10\n26kg x 8")
        .unwrap();
    client.sync(&phone).await.unwrap();
    let (_, _, html) = send(&state, get(&bench, c)).await;
    assert!(html.contains("<p>24 kg × 10 × 2, 26 kg × 8</p>"));

    // Repeated today, or empty; one that isn't there can't be.
    let (_, location, _) = send(&state, post("/workouts/new", &form(&[("again", &id)]), c)).await;
    client.sync(&phone).await.unwrap();
    let copy = phone
        .workout(location.unwrap().trim_start_matches("/w/"))
        .unwrap();
    assert_eq!((copy.date, copy.exercises.len()), (today.to_string(), 3));
    send(&state, post("/workouts/new", "", c)).await;
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.workouts().unwrap().len(), 4);
    let (status, _, _) = send(&state, post("/workouts/new", "again=9%409", c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Signed out, nothing opens or changes.
    for request in [
        post("/workouts/new", "", None),
        get(&page, None),
        get(&format!("{page}/edit"), None),
        post(&format!("{page}/edit"), "title=x&date=2026-01-01", None),
        post(&format!("{page}/add"), "text=x", None),
        post(&format!("{page}/delete"), "", None),
        post(&format!("{page}/restore"), "", None),
        get(&bench, None),
        post(&bench, "title=x", None),
        post(&format!("{bench}/add"), "text=5", None),
        post(&format!("{bench}/tick"), "index=0&raw=x", None),
        post(&format!("{bench}/done"), "", None),
        post(&format!("{bench}/last"), "", None),
        post(&format!("{bench}/move"), "to=up", None),
        post(&format!("{bench}/delete"), "", None),
        post(&format!("{bench}/restore"), "", None),
    ] {
        let (_, location, _) = send(&state, request).await;
        assert_eq!(location.as_deref(), Some("/login"));
    }
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.workouts().unwrap().len(), 4);
}

#[tokio::test]
async fn a_calendar_reads_dated_tasks_from_a_private_link() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    phone
        .quick_add("inbox", "Dentist tomorrow 9:00", day(), &[])
        .unwrap();
    client.sync(&phone).await.unwrap();
    let signed_in = cookie;
    let cookie = Some(signed_in.as_str());

    // Only the owner makes one.
    let (_, to, _) = send(&state, post("/calendar/link", "", None)).await;
    assert_eq!(to.as_deref(), Some("/login"));
    let (_, _, html) = send(&state, get("/calendar", cookie)).await;
    assert!(html.contains("Make a link") && !html.contains(".ics"));

    let link = async || {
        send(&state, post("/calendar/link", "", cookie)).await;
        let mut request = get("/calendar", cookie);
        let headers = request.headers_mut();
        headers.insert(header::HOST, "not.example.com".parse().unwrap());
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        let (_, _, html) = send(&state, request).await;
        let (_, rest) = html.split_once(r#"value="https://not.example.com"#).unwrap();
        let path = rest.split('"').next().unwrap().to_owned();
        assert!(html.contains(&format!("webcal://not.example.com{path}")));
        path
    };
    let first = link().await;
    let response = not_server::router(state.clone())
        .oneshot(get(&first, None))
        .await
        .unwrap();
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/calendar; charset=utf-8"
    );
    let (_, _, feed) = send(&state, get(&first, None)).await;
    assert!(feed.contains("SUMMARY:Dentist\r\n") && feed.contains("DTSTART:20261117T090000\r\n"));

    // The owner's zone is taken from their browser, for the link already there.
    let zoned = format!("{signed_in}; not_tz=Europe/Paris");
    let (_, _, html) = send(&state, get("/calendar", Some(&zoned))).await;
    assert!(html.contains("Times are in Europe/Paris"));
    let (_, _, feed) = send(&state, get(&first, None)).await;
    assert!(feed.contains("TZID:Europe/Paris\r\n"));
    assert!(feed.contains("DTSTART;TZID=Europe/Paris:20261117T090000\r\n"));
    // Not from anyone else, and one that doesn't exist leaves it.
    send(&state, get("/calendar", Some("not_tz=Asia/Tokyo"))).await;
    let unknown = format!("{signed_in}; not_tz=<b>");
    let (_, _, html) = send(&state, get("/calendar", Some(&unknown))).await;
    assert!(html.contains("Times are in Europe/Paris"));

    // A new link ends the one before, and turning it off ends both.
    let second = link().await;
    let status = async |path: &str| send(&state, get(path, None)).await.0;
    assert_eq!(status(&first).await, StatusCode::NOT_FOUND);
    assert_eq!(status(&second).await, StatusCode::OK);
    assert_eq!(
        status(second.trim_end_matches(".ics")).await,
        StatusCode::NOT_FOUND
    );
    send(&state, post("/calendar/off", "", cookie)).await;
    assert_eq!(status(&second).await, StatusCode::NOT_FOUND);
    assert_eq!(status("/calendar/.ics").await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn lists_are_moved_and_hidden_in_the_browser() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let c = Some(cookie.as_str());
    let work = phone.create_view("<b>Work", "#work").unwrap();
    client.sync(&phone).await.unwrap();
    let sidebar = |html: &str| {
        let lists = html.split(r#"aria-label="Lists""#).nth(1).unwrap();
        lists.split("</nav>").next().unwrap().to_owned()
    };
    let titles = |phone: &Store| -> Vec<String> {
        let views = phone.views(utc_today()).unwrap();
        views.into_iter().map(|v| v.title).collect()
    };

    let (_, _, html) = send(&state, get("/lists/edit", c)).await;
    assert!(
        html.contains("Move Inbox up\" disabled")
            && html.contains("&lt;b&gt;Work")
            && !html.contains("<b>Work")
    );

    let up = format!("/lists/{work}/move");
    let (_, location, _) = send(&state, post(&up, "to=up", c)).await;
    assert_eq!(location.as_deref(), Some("/lists/edit"));
    send(&state, post("/lists/inbox/move", "to=down", c)).await;
    // Past either end: stays there.
    send(&state, post("/lists/today/move", "to=up", c)).await;
    send(&state, post("/lists/all/move", "to=down", c)).await;
    client.sync(&phone).await.unwrap();
    let moved = ["Today", "Inbox", "Upcoming", "Someday", "<b>Work", "All tasks"];
    assert_eq!(titles(&phone), moved);

    send(&state, post("/lists/upcoming/show", "shown=false", c)).await;
    let (_, _, html) = send(&state, get("/lists/edit", c)).await;
    let side = sidebar(&html);
    assert!(!side.contains("/l/upcoming") && side.contains("/l/someday"));
    assert!(html.contains("Show Upcoming") && html.contains("Hide Someday"));
    let (status, _, _) = send(&state, get("/l/upcoming", c)).await;
    assert_eq!(status, StatusCode::OK, "it still opens");

    // With all of them hidden, the way back is still there.
    for id in ["inbox", "today", "someday", "all", &work] {
        send(&state, post(&format!("/lists/{id}/show"), "shown=false", c)).await;
    }
    let (_, _, html) = send(&state, get("/l/today", c)).await;
    assert!(!sidebar(&html).contains("/l/") && sidebar(&html).contains("/lists/edit"));
    send(&state, post("/lists/upcoming/show", "shown=true", c)).await;
    client.sync(&phone).await.unwrap();
    let views = phone.views(utc_today()).unwrap();
    let shown: Vec<_> = views.iter().filter(|v| !v.hidden).map(|v| &v.title).collect();
    assert_eq!(shown, ["Upcoming"]);

    for path in ["/lists/nope/move", "/lists/%23work/move"] {
        let (status, _, _) = send(&state, post(path, "to=up", c)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, _, _) = send(&state, post("/lists/nope/show", "shown=false", c)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, location, _) = send(&state, post("/lists/inbox/show", "shown=true", None)).await;
    assert_eq!(location.as_deref(), Some("/login"));
}

#[tokio::test]
async fn a_list_and_a_task_have_a_repository_in_the_browser() {
    let (state, base) = start().await;
    let (client, phone, cookie) = phone_and_browser(&state, &base).await;
    let c = Some(cookie.as_str());
    let (_, _, html) = send(&state, get("/lists/new", c)).await;
    assert!(!html.contains("Repository"), "nothing to choose from");

    let repo = |id, name: &str| not_core::Repo {
        id,
        name: name.into(),
        private: false,
        installed: true,
    };
    phone
        .follow_repos(&[repo(1, "acme/app"), repo(2, "acme/<b>site")])
        .unwrap();
    client.sync(&phone).await.unwrap();

    // Picked.
    let (_, _, html) = send(&state, get("/lists/new?q=%40Acme%2FApp", c)).await;
    assert!(html.contains(r#"name="repo" value="acme/app" checked"#), "{html}");
    assert!(html.contains("acme/&lt;b&gt;site") && !html.contains("<b>site"));
    let picked = form(&[("title", ""), ("when", ""), ("repo", "acme/app")]);
    let (_, location, _) = send(&state, post("/lists/new", &picked, c)).await;
    let list = location.unwrap();
    client.sync(&phone).await.unwrap();
    let views = phone.views(utc_today()).unwrap();
    assert!(views.iter().any(|v| v.query == "@acme/app"));

    // Typed: the ones that finish it are offered.
    let typed = form(&[("title", ""), ("query", "#bug -@AP")]);
    let (_, _, said) = send(&state, post("/lists/preview", &typed, c)).await;
    let said: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        said["repos"],
        serde_json::json!([{ "name": "acme/app", "query": "#bug -@acme/app" }])
    );

    // A task's own, shown and taken off again.
    let id = phone
        .add_task(list.trim_start_matches("/l/"), "Plan", today())
        .unwrap();
    client.sync(&phone).await.unwrap();
    let page = format!("/t/{id}");
    let (_, _, html) = send(&state, get(&page, c)).await;
    assert!(html.contains("<option selected>acme/app</option>"), "{html}");
    assert!(!html.contains("<b>site"));
    let was = value(&html, "was");
    let sent = form(&[("title", "Plan"), ("priority", "0"), ("repo", ""), ("was", &was)]);
    send(&state, post(&page, &sent, c)).await;
    client.sync(&phone).await.unwrap();
    assert_eq!(phone.task_by_id(&id).unwrap().repo, None);
}
