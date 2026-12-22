//! The light web companion and shared lists, served from a replica the server keeps of the
//! workspace (it applies the log to its own `not-core` store; see ADR 0009). Edits made here are
//! appended to the log like a device's, so the apps pick them up.
//!
//! - `/` and below: the owner's pages, signed in by pairing the browser with a one-time code (it
//!   then shows among the devices and can be revoked like one).
//! - `/s/<token>`: one view (smart list, ADR 0014), for anyone with the link; the owner chose
//!   read-only or edit.
//!
//! A task's own page is in `web/task.rs`.
//!
//! Plain HTML forms; scripts only report the browser's UTC offset, so dates typed in
//! ("tomorrow") mean the visitor's tomorrow, and keep shared lists live over a WebSocket
//! (`/s/<token>/live`), so a guest sees ticks and adds from the apps and other guests as they
//! happen.

use std::fmt::Write as _;

use axum::Router;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Form, Path as UrlPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use not_core::date::Date;
use not_core::{OutlineRow, TODAY, Task, UPCOMING};
use not_protocol::ShareInfo;
use serde::Deserialize;
use tokio::sync::broadcast;

use crate::AppState;

mod task;

use task::{deleted_banner, task_href};

const SESSION_COOKIE: &str = "not_session";
const OFFSET_COOKIE: &str = "not_tzo";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/login", get(login_page).post(login))
        .route("/logout", post(logout))
        .route("/l/{list}", get(list_page))
        .route("/l/{list}/add", post(add_task))
        .route("/t/{task}/toggle", post(toggle_task))
        .merge(task::routes())
        .route("/search", get(search_page))
        .route("/habits", get(habits_page))
        .route("/h/{habit}/toggle", post(toggle_habit))
        .route("/workouts", get(workouts_page))
        .route("/notes", get(notes_page))
        .route("/n/{note}", get(note_page))
        .route("/img/{id}", get(image))
        .route("/s/{token}", get(shared_page))
        .route("/s/{token}/live", get(shared_live))
        .route("/s/{token}/add", post(shared_add))
        .route("/s/{token}/t/{task}/toggle", post(shared_toggle))
        .route("/style.css", get(stylesheet))
}

// ---- owner pages ---------------------------------------------------------------------------------

async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    Redirect::to(&format!("/l/{TODAY}")).into_response()
}

async fn login_page(Query(q): Query<LoginQuery>) -> Html<String> {
    let error = match q.failed.as_deref() {
        Some("busy") => r#"<p class="error">Too many wrong codes lately. Try again in a few minutes.</p>"#,
        Some(_) => {
            r#"<p class="error">That code didn't work: it may have expired or been used. Make a new one.</p>"#
        }
        None => "",
    };
    page(
        "Sign in",
        None,
        &format!(
            r#"<main class="narrow">
<h1>not</h1>
<p class="muted">Sign this browser in with a pairing code: in the app, Settings → Sync → Add device, or <code>not-server pair</code> on the server.</p>
{error}
<form method="post" action="/login" class="stack">
  <input name="code" placeholder="7KQ2M-X9CHD" autocomplete="one-time-code" autofocus required>
  <input name="name" placeholder="Browser name (optional)">
  <button>Sign in</button>
</form>
</main>"#
        ),
    )
}

#[derive(Deserialize)]
struct LoginQuery {
    failed: Option<String>,
}

#[derive(Deserialize)]
struct LoginForm {
    code: String,
    #[serde(default)]
    name: String,
}

async fn login(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<LoginForm>) -> Response {
    let name = if form.name.trim().is_empty() {
        "Web browser"
    } else {
        form.name.trim()
    };
    match state.pair_throttled(&form.code, name, crate::now_millis()) {
        Ok(crate::PairOutcome::Paired(paired)) => {
            tracing::info!(id = paired.device.id, name = %paired.device.name, "browser paired");
            let cookie = format!(
                "{SESSION_COOKIE}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000{}",
                paired.token,
                if is_https(&headers) { "; Secure" } else { "" }
            );
            let mut response = Redirect::to("/").into_response();
            response
                .headers_mut()
                .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
            response
        }
        Ok(crate::PairOutcome::Refused) => Redirect::to("/login?failed=1").into_response(),
        Ok(crate::PairOutcome::Paused) => Redirect::to("/login?failed=busy").into_response(),
        Err(e) => server_error(e),
    }
}

/// Unpairs this browser; it disappears from the devices list.
async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(device) = signed_in(&state, &headers) {
        let _ = state.revoke(device.0);
    }
    let mut response = Redirect::to("/login").into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static("not_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"),
    );
    response
}

/// Set right after deleting a task, on the page that offers to undo it.
#[derive(Deserialize)]
struct AfterDelete {
    deleted: Option<String>,
}

async fn list_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(list): UrlPath<String>,
    Query(after): Query<AfterDelete>,
) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let today = today(&headers);
    let views = match store.views(today) {
        Ok(views) => views,
        Err(e) => return core_error(e),
    };
    let title = match views.iter().find(|v| v.id == list) {
        Some(v) => v.title.clone(),
        None if list.starts_with('#') => list.clone(),
        None => return not_found(),
    };
    let (rows, completed) = match store.view_outline(&list, today) {
        Ok(outline) => (outline.open, outline.completed),
        Err(e) => return core_error(e),
    };
    let tags = store.tags().unwrap_or_default();

    // The lists as pills: built-in and saved views, then tags with open tasks.
    let mut lists = String::from(r#"<nav class="lists" aria-label="Lists">"#);
    let pill = |out: &mut String, id: &str, title: &str| {
        let current = if id == list { r#" aria-current="page""# } else { "" };
        let _ = write!(
            out,
            r#"<a href="/l/{}"{current}>{}</a>"#,
            urlencode(id),
            esc(title)
        );
    };
    for v in &views {
        pill(&mut lists, &v.id, &v.title);
    }
    for tag in tags.iter().filter(|t| t.open_count > 0) {
        let id = format!("#{}", tag.name);
        if !views.iter().any(|v| v.id == id) {
            pill(&mut lists, &id, &id);
        }
    }
    lists.push_str("</nav>");

    let here = format!("/l/{}", urlencode(&list));
    let undo = after
        .deleted
        .map_or_else(String::new, |id| deleted_banner(&store, &id, &here));
    let mut body = format!(r#"{lists}<main>{undo}<h1>{}</h1>"#, esc(&title));
    let placeholder = match list.as_str() {
        TODAY => "New task for today",
        UPCOMING => "New task — say when, like “fri”",
        _ => "New task",
    };
    let _ = write!(
        body,
        r#"<form method="post" action="/l/{}/add" class="add"><input name="text" placeholder="{placeholder} — try “call mum fri 6pm #home !1”" required><button aria-label="Add">+</button></form>"#,
        urlencode(&list),
    );
    let toggle = |t: &Task| format!("/t/{}/toggle", esc(&t.id));
    if list == UPCOMING {
        // By day, as in the apps; subtasks stay with their task.
        for (label, group) in by_day(&rows, today) {
            let _ = write!(body, r#"<h2 class="day">{}</h2>"#, esc(&label));
            body.push_str(&task_rows(today, group, toggle, &here, Access::Owner));
        }
    } else {
        body.push_str(&task_rows(today, &rows, toggle, &here, Access::Owner));
    }
    if rows.is_empty() {
        // What the list will hold once their day comes.
        let later = store.view_later(&list, today).unwrap_or_default();
        if later.is_empty() {
            body.push_str(r#"<p class="empty">Nothing here.</p>"#);
        } else {
            body.push_str(r#"<p class="empty">Nothing here for now.</p><h2 class="day">Later</h2>"#);
            let later: Vec<OutlineRow> = later
                .into_iter()
                .map(|task| OutlineRow {
                    task,
                    depth: 0,
                    done: false,
                    subtasks: 0,
                    subtasks_done: 0,
                })
                .collect();
            body.push_str(&task_rows(today, &later, toggle, &here, Access::Owner));
        }
    }
    if !completed.is_empty() {
        let _ = write!(
            body,
            r#"<details><summary>Completed {}</summary>"#,
            completed.iter().filter(|r| r.depth == 0).count()
        );
        body.push_str(&task_rows(today, &completed, toggle, &here, Access::Owner));
        body.push_str("</details>");
    }
    body.push_str(r#"<form method="post" action="/logout" class="signout"><button class="quiet">Sign out this browser</button></form></main>"#);
    page(&title, Some(&sections("tasks")), &body).into_response()
}

/// The open rows of Upcoming under day headings ("Tomorrow", "Fri", "3 Dec"), soonest first;
/// a subtask goes under its top-level task's day.
fn by_day(rows: &[OutlineRow], today: Date) -> Vec<(String, &[OutlineRow])> {
    let label = |row: &OutlineRow| {
        let t = &row.task;
        t.start
            .as_deref()
            .or(t.deadline.as_deref())
            .and_then(|d| Date::parse(d).ok())
            .map_or_else(|| "Later".to_owned(), |d| not_core::due_label(d, None, today))
    };
    // Rows come soonest first, so a day's rows are next to each other.
    let mut groups: Vec<(String, usize, usize)> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        match groups.last_mut() {
            Some((_, _, end)) if row.depth > 0 => *end = i + 1,
            Some((name, _, end)) if *name == label(row) => *end = i + 1,
            _ => groups.push((label(row), i, i + 1)),
        }
    }
    groups
        .into_iter()
        .map(|(name, start, end)| (name, &rows[start..end]))
        .collect()
}

/// The app's sections, the current one marked.
fn sections(current: &str) -> String {
    let mut out = String::new();
    for (id, href, title) in [
        ("tasks", "/l/today", "Tasks"),
        ("habits", "/habits", "Habits"),
        ("notes", "/notes", "Notes"),
        ("workouts", "/workouts", "Workouts"),
    ] {
        let mark = if id == current {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(out, r#"<a href="{href}"{mark}>{title}</a>"#);
    }
    out.push_str(r#"<form action="/search" class="search" role="search"><input name="q" type="search" placeholder="Search tasks" aria-label="Search tasks"></form>"#);
    out
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
    deleted: Option<String>,
}

async fn search_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SearchQuery>,
) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let today = today(&headers);
    let q = query.q.trim();
    let back = format!("/search?q={}", urlencode(q));
    let undo = query
        .deleted
        .map_or_else(String::new, |id| deleted_banner(&store, &id, &back));
    let mut body = format!(
        r#"<main>{undo}<h1>Search</h1><form action="/search" class="add"><input name="q" type="search" value="{}" placeholder="Words from a title, notes or #tag" autofocus><button aria-label="Search">→</button></form>"#,
        esc(q)
    );
    if !q.is_empty() {
        let found = match store.search_tasks(q, 100) {
            Ok(found) => found,
            Err(e) => return core_error(e),
        };
        if found.is_empty() {
            let _ = write!(body, r#"<p class="empty">No task matches “{}”.</p>"#, esc(q));
        } else {
            let rows: Vec<OutlineRow> = found
                .into_iter()
                .map(|task| OutlineRow {
                    done: task.completed_at.is_some(),
                    task,
                    depth: 0,
                    subtasks: 0,
                    subtasks_done: 0,
                })
                .collect();
            body.push_str(&task_rows(
                today,
                &rows,
                |t| format!("/t/{}/toggle", esc(&t.id)),
                &back,
                Access::Owner,
            ));
        }
    }
    body.push_str("</main>");
    page("Search", Some(&sections("tasks")), &body).into_response()
}

async fn habits_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let today = today(&headers);
    let habits = match store.habits(&today.to_string()) {
        Ok(habits) => habits,
        Err(e) => return core_error(e),
    };
    let left = habits.iter().filter(|h| h.due && !h.done).count();
    let mut body = String::from("<main><h1>Habits</h1>");
    if habits.is_empty() {
        body.push_str(r#"<p class="empty">No habits yet. Add them in the app.</p>"#);
    } else {
        let _ = write!(
            body,
            r#"<p class="muted">{}</p><ul class="tasks habits">"#,
            match left {
                0 => "All done for today".to_owned(),
                1 => "1 left today".to_owned(),
                n => format!("{n} left today"),
            }
        );
        for h in &habits {
            body.push_str(&habit_row(h));
        }
        body.push_str("</ul>");
    }
    body.push_str("</main>");
    page("Habits", Some(&sections("habits")), &body).into_response()
}

/// A habit: a check-in button (timed habits only show where they are), how far along the period
/// is, the streak, and the last seven days as dots.
fn habit_row(h: &not_core::HabitSummary) -> String {
    use not_core::Period;
    let habit = &h.habit;
    let mut meta = Vec::new();
    let check = if let Some(timed) = &h.timed {
        meta.push(format!(
            "{} · {} of {} min",
            if timed.on { "On" } else { "Off" },
            h.progress,
            habit.goal
        ));
        format!(
            r#"<span class="check{}" aria-hidden="true"></span>"#,
            if h.done { " on" } else { "" }
        )
    } else {
        let period = match habit.period {
            Period::Day => "today",
            Period::Week => "this week",
            Period::Month => "this month",
        };
        if habit.goal > 1 || habit.period != Period::Day {
            meta.push(format!("{} of {} {period}", h.progress, habit.goal));
        }
        if !h.due && !h.done {
            meta.push("Not due".to_owned());
        }
        format!(
            r#"<form method="post" action="/h/{}/toggle"><button class="check{}" aria-label="{} {}"></button></form>"#,
            esc(&habit.id),
            if h.done { " on" } else { "" },
            if h.count > 0 && habit.goal <= 1 {
                "Undo"
            } else {
                "Check in"
            },
            esc(&habit.title)
        )
    };
    if h.streak > 1 {
        meta.push(format!("{} in a row", h.streak));
    }
    let week: String = h
        .week
        .iter()
        .map(|&n| if n > 0 { r#"<i class="on"></i>"# } else { "<i></i>" })
        .collect();
    format!(
        r#"<li class="{}">{check}<div><span class="title">{}</span>{}</div><span class="week" aria-hidden="true">{week}</span></li>"#,
        if h.done { "met" } else { "" },
        esc(&habit.title),
        if meta.is_empty() {
            String::new()
        } else {
            format!(r#"<span class="meta">{}</span>"#, esc(&meta.join(" · ")))
        },
    )
}

async fn toggle_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(habit): UrlPath<String>,
) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    // Only check-ins here: timed habits switch on the phone, where their alerts live.
    match store.habits(&today(&headers).to_string()) {
        Ok(habits) if habits.iter().any(|h| h.habit.id == habit && h.timed.is_none()) => {}
        Ok(_) => return not_found(),
        Err(e) => return core_error(e),
    }
    if let Err(e) = store.toggle_habit(&habit, &today(&headers).to_string()) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to("/habits").into_response()
}

async fn workouts_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let today = today(&headers);
    let workouts = match store.workouts() {
        Ok(w) => w,
        Err(e) => return core_error(e),
    };
    let mut body = String::from("<main><h1>Workouts</h1>");
    if workouts.is_empty() {
        body.push_str(r#"<p class="empty">No workouts yet. Log them in the app.</p>"#);
    }
    body.push_str(r#"<ul class="notes">"#);
    for w in workouts.iter().take(100) {
        let date =
            Date::parse(&w.date).map_or_else(|_| w.date.clone(), |d| not_core::due_label(d, None, today));
        let title = if w.title.is_empty() { "Workout" } else { &w.title };
        let _ = write!(
            body,
            r#"<li><div class="card"><strong>{} <span class="when">{}</span></strong><span>{}</span></div></li>"#,
            esc(title),
            esc(&date),
            esc(&format!(
                "{}{}",
                w.exercise_names.join(", "),
                match w.set_count {
                    0 => String::new(),
                    1 => " · 1 set".to_owned(),
                    n => format!(" · {n} sets"),
                }
            )),
        );
    }
    body.push_str("</ul></main>");
    page("Workouts", Some(&sections("workouts")), &body).into_response()
}

#[derive(Deserialize)]
struct AddForm {
    text: String,
}

async fn add_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(list): UrlPath<String>,
    Form(form): Form<AddForm>,
) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let today = today(&headers);
    // Several lines (pasted) make a task each.
    let added = if form.text.contains('\n') {
        store.quick_add_lines(&list, &form.text, today, None).map(|_| ())
    } else if form.text.trim().is_empty() {
        Ok(())
    } else {
        store.quick_add(&list, &form.text, today, &[]).map(|_| ())
    };
    if let Err(e) = added {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("/l/{}", urlencode(&list))).into_response()
}

#[derive(Deserialize)]
struct BackForm {
    #[serde(default)]
    back: String,
}

async fn toggle_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(task): UrlPath<String>,
    Form(form): Form<BackForm>,
) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    if let Err(e) = toggle(&store, &task, today(&headers)) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(safe_back(&form.back, "/")).into_response()
}

async fn notes_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let (folders, notes) = match (store.folders(), store.notes(None)) {
        (Ok(f), Ok(n)) => (f, n),
        (Err(e), _) | (_, Err(e)) => return core_error(e),
    };
    let mut body = String::from("<main><h1>Notes</h1>");
    let mut groups: Vec<(Option<String>, String)> = vec![(None, String::new())];
    groups.extend(folders.iter().map(|f| (Some(f.id.clone()), f.title.clone())));
    for (folder, title) in groups {
        let inside: Vec<_> = notes.iter().filter(|n| n.folder_id == folder).collect();
        if inside.is_empty() {
            continue;
        }
        if !title.is_empty() {
            let _ = write!(body, "<h2>{}</h2>", esc(&title));
        }
        body.push_str(r#"<ul class="notes">"#);
        for n in inside {
            let _ = write!(
                body,
                r#"<li><a href="/n/{}"><strong>{}{}</strong><span>{}</span></a></li>"#,
                esc(&n.id),
                if n.pinned { "📌 " } else { "" },
                esc(if n.title.is_empty() { "Untitled" } else { &n.title }),
                // Two lines as written; checklist marks (☐ ☑) come from the core.
                n.preview
                    .lines()
                    .take(2)
                    .map(esc)
                    .collect::<Vec<_>>()
                    .join("<br>")
            );
        }
        body.push_str("</ul>");
    }
    body.push_str("</main>");
    page("Notes", Some(&sections("notes")), &body).into_response()
}

async fn note_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(note): UrlPath<String>,
) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let Ok(text) = store.note_body(&note) else {
        return not_found();
    };
    let title = text
        .lines()
        .next()
        .unwrap_or("Note")
        .trim_start_matches('#')
        .trim()
        .to_owned();
    let body = format!(
        r#"<main><article class="note">{}</article></main>"#,
        markdown_html(&text)
    );
    page(&title, Some(&sections("notes")), &body).into_response()
}

/// A note's image, for the signed-in owner only.
async fn image(State(state): State<AppState>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> Response {
    if signed_in(&state, &headers).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    crate::image_response(&state, &id).unwrap_or_else(server_error)
}

// ---- shared views --------------------------------------------------------------------------------

async fn shared_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(token): UrlPath<String>,
) -> Response {
    let Some(share) = state.share_by_token(&token) else {
        return not_found();
    };
    let view = match shared_view(&state, &share, &token, today(&headers)) {
        Ok(view) => view,
        Err(SharedError::Gone) => return not_found(),
        Err(SharedError::Unavailable) => return unavailable(),
        Err(SharedError::Core(e)) => return core_error(e),
    };
    let here = format!("/s/{}", esc(&token));
    let mut body = format!(r#"<main><h1>{}</h1>"#, esc(&view.title));
    if share.can_edit {
        let _ = write!(
            body,
            r#"<form method="post" action="{here}/add" class="add"><input name="text" placeholder="Add to {}" required><button aria-label="Add">+</button></form>"#,
            esc(&view.title)
        );
    } else {
        body.push_str(r#"<p class="muted">Shared with you to read.</p>"#);
    }
    let _ = write!(
        body,
        r#"<div id="tasks">{}</div></main><script>{LIVE_SCRIPT}</script>"#,
        view.tasks
    );
    page(&view.title, None, &body).into_response()
}

/// A shared list's title and task rows: the part of its page that changes, and what `/live`
/// sends.
struct SharedView {
    title: String,
    tasks: String,
}

enum SharedError {
    /// The link was revoked or its view deleted.
    Gone,
    Unavailable,
    Core(not_core::Error),
}

fn shared_view(
    state: &AppState,
    share: &ShareInfo,
    token: &str,
    today: Date,
) -> Result<SharedView, SharedError> {
    let store = state.replica(true).ok_or(SharedError::Unavailable)?;
    let title = store
        .views(today)
        .map_err(SharedError::Core)?
        .into_iter()
        .find(|v| v.id == share.list_id)
        .ok_or(SharedError::Gone)?
        .title;
    let outline = store
        .view_outline(&share.list_id, today)
        .map_err(SharedError::Core)?;
    let here = format!("/s/{}", esc(token));
    let toggle = |t: &Task| format!("{here}/t/{}/toggle", esc(&t.id));
    let access = if share.can_edit {
        Access::Tick
    } else {
        Access::Read
    };
    let mut tasks = task_rows(today, &outline.open, toggle, &here, access);
    if outline.open.is_empty() {
        tasks.push_str(r#"<p class="empty">All done.</p>"#);
    }
    if !outline.completed.is_empty() {
        let _ = write!(
            tasks,
            r#"<details><summary>Done {}</summary>"#,
            outline.completed.iter().filter(|r| r.depth == 0).count()
        );
        tasks.push_str(&task_rows(today, &outline.completed, toggle, &here, access));
        tasks.push_str("</details>");
    }
    Ok(SharedView { title, tasks })
}

/// Live updates for a shared list's page: on connect and after every change to the log, the
/// list's title and rows as `{"title", "html"}` (only when they changed). Closes with
/// [`GONE_CLOSE_CODE`] once the link is revoked or the list deleted.
async fn shared_live(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(token): UrlPath<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if state.share_by_token(&token).is_none() {
        return not_found();
    }
    let offset = utc_offset_min(&headers);
    upgrade.on_upgrade(move |socket| live_updates(socket, state, token, offset))
}

/// A private-use close code (4000–4999) the page answers by reloading into "Not here".
const GONE_CLOSE_CODE: u16 = 4404;

async fn live_updates(mut socket: WebSocket, state: AppState, token: String, offset_min: i64) {
    let mut pokes = state.pokes.subscribe();
    let mut last_sent = String::new();
    loop {
        // Looked up each time: revoking a link cuts off pages already open.
        let view = state
            .share_by_token(&token)
            .ok_or(SharedError::Gone)
            .and_then(|share| shared_view(&state, &share, &token, today_at(offset_min)));
        match view {
            Ok(view) => {
                let message = serde_json::json!({ "title": view.title, "html": view.tasks }).to_string();
                if message != last_sent {
                    if socket.send(Message::Text(message.clone().into())).await.is_err() {
                        return;
                    }
                    last_sent = message;
                }
            }
            Err(SharedError::Gone) => {
                let frame = CloseFrame {
                    code: GONE_CLOSE_CODE,
                    reason: "gone".into(),
                };
                let _ = socket.send(Message::Close(Some(frame))).await;
                return;
            }
            // Passing trouble with the replica: keep the socket, try again at the next change.
            Err(SharedError::Unavailable) => {}
            Err(SharedError::Core(e)) => tracing::warn!(error = %e, "live shared list failed"),
        }
        // Until the log changes; other frames (pings, stray text) are ignored.
        loop {
            tokio::select! {
                poke = pokes.recv() => match poke {
                    // Missed pokes only mean several changes at once: render the latest.
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => break,
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                incoming = socket.recv() => match incoming {
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                    Some(Ok(_)) => {}
                },
            }
        }
    }
}

/// Swaps in the rows the server sends over `/live` (the add box is left alone, so typing isn't
/// lost), and posts ticks and adds in the background instead of reloading. Without it the forms
/// still work as plain posts.
const LIVE_SCRIPT: &str = r#"(()=>{const tasks=document.getElementById("tasks"),h1=document.querySelector("main h1");let ws,timer,delay=1e3;
function connect(){ws=new WebSocket(location.href.replace(/[?#].*$/,"").replace(/^http/,"ws")+"/live");
ws.onopen=()=>{delay=1e3};
ws.onmessage=e=>{const m=JSON.parse(e.data),open=tasks.querySelector("details")?.open;tasks.innerHTML=m.html;if(open)tasks.querySelector("details")?.setAttribute("open","");h1.textContent=m.title;document.title=m.title+" · not"};
ws.onclose=e=>{if(e.code===4404)return location.reload();timer=setTimeout(connect,delay);delay=Math.min(delay*2,3e4)}}
connect();
document.addEventListener("visibilitychange",()=>{if(!document.hidden&&ws.readyState>1){clearTimeout(timer);delay=1e3;connect()}});
document.addEventListener("submit",e=>{const f=e.target;e.preventDefault();const live=ws.readyState===1;
fetch(f.action,{method:"POST",body:new URLSearchParams(new FormData(f)),redirect:"manual"}).then(r=>{if(r.type!=="opaqueredirect"&&!r.ok||!live)location.reload()},()=>location.reload());
if(f.classList.contains("add"))f.reset();else f.querySelector(".check")?.classList.toggle("on")})})()"#;

async fn shared_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(token): UrlPath<String>,
    Form(form): Form<AddForm>,
) -> Response {
    let Some(share) = state.share_by_token(&token).filter(|s| s.can_edit) else {
        return not_found();
    };
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    // Guests' text is a title: no `#tag` taking it out of the shared view. Dates still parse.
    let text = form.text.replace('#', "");
    if !text.trim().is_empty()
        && let Err(e) = store.quick_add(&share.list_id, &text, today(&headers), &[])
    {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("/s/{}", urlencode(&token))).into_response()
}

async fn shared_toggle(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath((token, task)): UrlPath<(String, String)>,
) -> Response {
    let Some(share) = state.share_by_token(&token).filter(|s| s.can_edit) else {
        return not_found();
    };
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    // Only tasks the shared view shows.
    let in_list = store
        .view_outline(&share.list_id, today(&headers))
        .is_ok_and(|o| o.open.iter().chain(&o.completed).any(|r| r.task.id == task));
    if !in_list {
        return not_found();
    }
    if let Err(e) = toggle(&store, &task, today(&headers)) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("/s/{}", urlencode(&token))).into_response()
}

// ---- pieces --------------------------------------------------------------------------------------

fn toggle(store: &not_core::Store, id: &str, today: Date) -> not_core::Result<()> {
    let task = store.task_by_id(id)?;
    store.set_completed(id, task.completed_at.is_none(), today)
}

/// What whoever sees the rows may do with them.
#[derive(Clone, Copy, PartialEq)]
enum Access {
    Read,
    /// Tick off: a guest with an edit link.
    Tick,
    /// Open each task's page too.
    Owner,
}

/// Rows with a tick button each (a form, so no script), titles, dates, deadline, tags and
/// subtask progress.
fn task_rows(
    today: Date,
    rows: &[OutlineRow],
    action: impl Fn(&Task) -> String,
    back: &str,
    access: Access,
) -> String {
    let mut out = String::from(r#"<ul class="tasks">"#);
    for row in rows {
        let t = &row.task;
        let done = row.done || t.completed_at.is_some();
        let mut meta = Vec::new();
        if let Some(start) = t.start.as_deref().and_then(|d| Date::parse(d).ok()) {
            meta.push(not_core::due_label(start, t.time, today));
        }
        if t.someday {
            meta.push("Someday".to_owned());
        }
        if let Some(deadline) = t.deadline.as_deref().and_then(|d| Date::parse(d).ok()) {
            meta.push(format!("Due {}", not_core::due_label(deadline, None, today)));
        }
        if let Some(repeat) = t
            .repeat
            .as_deref()
            .and_then(|r| not_core::Repeat::parse_rrule(r).ok())
        {
            meta.push(format!("↻ {}", repeat.label()));
        }
        if row.subtasks > 0 {
            meta.push(format!("{}/{}", row.subtasks_done, row.subtasks));
        }
        meta.extend(t.tags.iter().map(|tag| format!("#{tag}")));
        let check = if access != Access::Read {
            format!(
                r#"<form method="post" action="{}"><input type="hidden" name="back" value="{}"><button class="check{}" aria-label="{} {}"></button></form>"#,
                action(t),
                esc(back),
                if done { " on" } else { "" },
                if done { "Reopen" } else { "Complete" },
                esc(&t.title)
            )
        } else {
            format!(
                r#"<span class="check{}" aria-hidden="true"></span>"#,
                if done { " on" } else { "" }
            )
        };
        let title = if access == Access::Owner {
            format!(
                r#"<a class="title" href="{}">{}</a>"#,
                esc(&task_href(&t.id, back)),
                esc(&t.title)
            )
        } else {
            format!(r#"<span class="title">{}</span>"#, esc(&t.title))
        };
        let _ = write!(
            out,
            r#"<li class="{}{}" style="--depth:{}">{check}<div>{title}{}{}</div></li>"#,
            if done { "done" } else { "" },
            match t.priority {
                3 => " p3",
                2 => " p2",
                1 => " p1",
                _ => "",
            },
            row.depth,
            if meta.is_empty() {
                String::new()
            } else {
                format!(r#"<span class="meta">{}</span>"#, esc(&meta.join(" · ")))
            },
            t.notes
                .lines()
                .find(|l| !l.trim().is_empty())
                .map_or(String::new(), |n| format!(
                    r#"<span class="meta">{}</span>"#,
                    esc(n)
                ))
        );
    }
    out.push_str("</ul>");
    out
}

/// Headings, bullets, checkboxes and paragraphs: enough to read a note; everything escaped.
fn markdown_html(text: &str) -> String {
    let mut out = String::new();
    let mut in_list = false;
    let images: std::collections::HashMap<usize, String> = {
        // Line index → image id, from the core's parser.
        let mut by_start = std::collections::HashMap::new();
        let mut line_of = std::collections::HashMap::new();
        let mut offset = 0u32;
        for (i, line) in text.split('\n').enumerate() {
            line_of.insert(offset, i);
            offset += line.encode_utf16().count() as u32 + 1;
        }
        for img in not_core::markdown::images(text) {
            if let Some(&i) = line_of.get(&img.start) {
                by_start.insert(i, img.id);
            }
        }
        by_start
    };
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        // A task block of an earlier version, until the note is opened in an app: markup only.
        if !not_core::markdown::task_blocks(line).is_empty() {
            continue;
        }
        if let Some(id) = images.get(&index) {
            if in_list {
                out.push_str("</ul>");
                in_list = false;
            }
            let _ = write!(out, r#"<img src="/img/{}" alt="" loading="lazy">"#, esc(id));
            continue;
        }
        let item = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* "));
        if item.is_none() && in_list {
            out.push_str("</ul>");
            in_list = false;
        }
        if let Some(item) = item {
            if !in_list {
                out.push_str("<ul>");
                in_list = true;
            }
            let (mark, rest) = if let Some(r) = item.strip_prefix("[ ] ") {
                ("☐ ", r)
            } else if let Some(r) = item.strip_prefix("[x] ").or_else(|| item.strip_prefix("[X] ")) {
                ("☑ ", r)
            } else {
                ("", item)
            };
            let _ = write!(out, "<li>{mark}{}</li>", esc(rest));
        } else if let Some(h) = trimmed.strip_prefix("### ") {
            let _ = write!(out, "<h3>{}</h3>", esc(h));
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            let _ = write!(out, "<h2>{}</h2>", esc(h));
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            let _ = write!(out, "<h1>{}</h1>", esc(h));
        } else if trimmed.is_empty() {
            out.push_str("<br>");
        } else {
            let _ = write!(out, "<p>{}</p>", esc(line));
        }
    }
    if in_list {
        out.push_str("</ul>");
    }
    out
}

fn page(title: &str, nav: Option<&str>, body: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>{} · not</title>
<link rel="stylesheet" href="/style.css?{}">
<script>document.cookie="{OFFSET_COOKIE}="+new Date().getTimezoneOffset()+"; path=/; SameSite=Lax; max-age=31536000"</script>
</head>
<body>
{}
{body}
</body>
</html>"#,
        esc(title),
        *STYLE_VERSION,
        nav.map_or(String::new(), |n| format!("<nav>{n}</nav>"))
    ))
}

async fn stylesheet() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "max-age=3600"),
        ],
        STYLE,
    )
}

/// In the stylesheet's address, so a new version isn't hidden by a cached one.
static STYLE_VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    STYLE.hash(&mut hasher);
    format!("{:x}", hasher.finish())
});

const STYLE: &str = r#":root{--bg:#f6f7f9;--surface:#fff;--ink:#1d2030;--muted:#5d6275;--faint:#9aa0b2;--line:#e4e6ec;--accent:#8be9a8;--accent-ink:#1d7a45;--danger:#d9534f;color-scheme:light dark}
@media (prefers-color-scheme:dark){:root{--bg:#1a1c28;--surface:#23263a;--ink:#eef0f6;--muted:#a3a8bb;--faint:#6d7288;--line:#33374d;--accent:#8be9a8;--accent-ink:#8be9a8}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.45 system-ui,-apple-system,"Segoe UI",sans-serif}
nav{display:flex;gap:4px;overflow-x:auto;padding:12px 16px;border-bottom:1px solid var(--line);background:var(--surface)}
nav a{white-space:nowrap;padding:6px 12px;border-radius:999px;color:var(--muted);text-decoration:none}nav a[aria-current]{background:var(--accent);color:#14301f}
main{max-width:640px;margin:0 auto;padding:16px}main.narrow{max-width:420px;padding-top:15vh}
h1{font-size:2rem;margin:.5rem 0 1rem;letter-spacing:-.02em}h2{font-size:1rem;color:var(--muted);margin:1.5rem 0 .5rem}
.muted,.empty{color:var(--muted)}.error{color:var(--danger)}
input{font:inherit;width:100%;padding:12px 16px;border-radius:999px;border:1px solid var(--line);background:var(--surface);color:var(--ink)}
input:focus{outline:2px solid var(--accent);border-color:transparent}
button{font:inherit;cursor:pointer;border:0;border-radius:999px;padding:10px 18px;background:var(--accent);color:#14301f;font-weight:600}
button.quiet{background:none;color:var(--muted);font-weight:400;padding:8px 0}
.stack{display:grid;gap:10px}.add{display:flex;gap:8px;margin-bottom:12px}.add input{flex:1;min-width:0;width:auto}.add button{width:46px;padding:0;font-size:1.4rem}
ul.tasks{list-style:none;margin:0;padding:0}
ul.tasks li{display:flex;gap:12px;align-items:flex-start;padding:10px 4px 10px calc(4px + var(--depth)*28px);border-bottom:1px solid var(--line)}
ul.tasks li div{display:flex;flex-direction:column;min-width:0}.title{overflow-wrap:anywhere}
.meta{font-size:.85rem;color:var(--faint)}li.done .title{color:var(--faint);text-decoration:line-through}
.check{display:block;width:24px;height:24px;flex:none;padding:0;border-radius:50%;border:2px solid var(--faint);background:none;margin-top:1px}
.p3 .check{border-color:#e5534b}.p2 .check{border-color:#e8a33d}.p1 .check{border-color:#5b8def}
.check.on{background:var(--accent);border-color:var(--accent)}.check.on::after{content:"";display:block;width:6px;height:11px;margin:3px auto 0;border:solid #14301f;border-width:0 2px 2px 0;transform:rotate(45deg)}
button.check:hover{border-color:var(--accent-ink)}
details{margin-top:16px}summary{cursor:pointer;color:var(--muted);padding:8px 0}
ul.notes{list-style:none;padding:0;margin:0;display:grid;gap:8px}ul.notes a{display:flex;flex-direction:column;padding:12px 16px;border-radius:16px;background:var(--surface);color:inherit;text-decoration:none}
ul.notes span{color:var(--muted);font-size:.9rem;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.note{background:var(--surface);border-radius:20px;padding:8px 20px}.note p{margin:.3rem 0}.note img{display:block;max-width:100%;max-height:70vh;border-radius:12px;margin:.6rem 0}
nav{align-items:center}nav .search{margin-left:auto;flex:0 1 220px;min-width:140px}nav .search input{padding:6px 14px}
nav.lists{background:none;border:0;padding:12px 16px 0;max-width:672px;margin:0 auto;flex-wrap:wrap}nav.lists a{font-size:.9rem;padding:4px 12px;border:1px solid var(--line)}nav.lists a[aria-current]{border-color:var(--accent)}
h2.day{margin:1.25rem 0 .25rem}
ul.habits li{align-items:center}ul.habits li div{flex:1}.week{display:flex;gap:4px}.week i{width:8px;height:8px;border-radius:50%;background:var(--line)}.week i.on{background:var(--accent-ink)}
ul.notes .card{display:flex;flex-direction:column;padding:12px 16px;border-radius:16px;background:var(--surface)}.when{font-weight:400;color:var(--faint);font-size:.9rem;margin-left:6px}
@media (max-width:520px){nav .search{flex-basis:100%;margin-left:0}nav{flex-wrap:wrap}}
a.title{color:inherit;text-decoration:none}a.title:hover{text-decoration:underline}main a{color:var(--accent-ink)}main ul a{color:inherit}
textarea,select{font:inherit;width:100%;padding:12px 16px;border-radius:18px;border:1px solid var(--line);background:var(--surface);color:var(--ink)}textarea{resize:vertical;display:block}
select{appearance:none;border-radius:999px;padding-right:40px;background-image:linear-gradient(45deg,transparent 50%,var(--muted) 50%),linear-gradient(-45deg,transparent 50%,var(--muted) 50%);background-size:6px 6px;background-position:right 24px center,right 18px center;background-repeat:no-repeat}textarea:focus,select:focus{outline:2px solid var(--accent);border-color:transparent}
.edit{display:grid;gap:14px}.edit label{display:grid;gap:4px;color:var(--muted);font-size:.9rem;min-width:0}.edit input,.edit select,.edit textarea{font-size:1rem;min-width:0}
.pair{display:grid;grid-template-columns:1fr 1fr;gap:12px}.edit .tick{display:flex;align-items:center;gap:10px;color:var(--ink);font-size:1rem}.tick input{width:20px;height:20px;accent-color:var(--accent);margin:0}
.up{margin:0 0 12px}.up a{text-decoration:none}.under button.quiet{padding:0 0 0 8px;color:var(--accent-ink)}
.error pre{white-space:pre-wrap;background:var(--surface);color:var(--ink);padding:10px 14px;border-radius:12px;font:inherit}div.error{margin-bottom:14px}
.undo{display:flex;align-items:center;justify-content:space-between;gap:12px;background:var(--surface);border:1px solid var(--line);border-radius:16px;padding:4px 16px;margin-bottom:12px}.undo span{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.undo button.quiet{color:var(--accent-ink);font-weight:600}
form.add{margin-top:12px}.delete{margin-top:24px}button.quiet.danger{color:var(--danger)}
.signout{margin-top:32px}code{background:var(--surface);padding:1px 6px;border-radius:6px}
"#;

fn signed_in(state: &AppState, headers: &HeaderMap) -> Option<crate::DeviceId> {
    let token = cookie(headers, SESSION_COOKIE)?;
    state.authenticate(&token).ok().flatten()
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_owned())
}

/// The replica, for the signed-in owner; otherwise what to answer instead.
#[allow(clippy::result_large_err)]
fn owner_store(state: &AppState, headers: &HeaderMap) -> Result<std::sync::Arc<not_core::Store>, Response> {
    if signed_in(state, headers).is_none() {
        return Err(Redirect::to("/login").into_response());
    }
    state.replica(true).ok_or_else(unavailable)
}

/// The visitor's today, from the UTC offset their browser reported (UTC until it has).
fn today(headers: &HeaderMap) -> Date {
    today_at(utc_offset_min(headers))
}

/// Minutes behind UTC, as `Date.getTimezoneOffset()` reports them.
fn utc_offset_min(headers: &HeaderMap) -> i64 {
    cookie(headers, OFFSET_COOKIE)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn today_at(offset_min: i64) -> Date {
    let now_ms = crate::now_millis() - offset_min * 60_000;
    Date::from_ymd(1970, 1, 1)
        .expect("epoch")
        .add_days(now_ms.div_euclid(86_400_000))
}

fn is_https(headers: &HeaderMap) -> bool {
    headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()) == Some("https")
}

/// Only our own paths: never an open redirect.
fn safe_back<'a>(back: &'a str, fallback: &'a str) -> &'a str {
    // Browsers read a backslash as a slash, and drop control characters.
    let plain = !back.contains(|c: char| c == '\\' || c.is_control());
    if back.starts_with('/') && !back.starts_with("//") && plain {
        back
    } else {
        fallback
    }
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => {
                (b as char).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, page("Not found", None, r#"<main class="narrow"><h1>Not here</h1><p class="muted">This link doesn't lead anywhere (any more).</p></main>"#)).into_response()
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "the server's copy of your data isn't available",
    )
        .into_response()
}

fn core_error(e: not_core::Error) -> Response {
    tracing::warn!(error = %e, "web request failed");
    (
        StatusCode::BAD_REQUEST,
        page(
            "Something went wrong",
            None,
            &format!(
                r#"<main class="narrow"><h1>Something went wrong</h1><p class="muted">{}</p></main>"#,
                esc(&e.to_string())
            ),
        ),
    )
        .into_response()
}

fn server_error(e: rusqlite::Error) -> Response {
    tracing::error!(error = %e, "storage error");
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}
