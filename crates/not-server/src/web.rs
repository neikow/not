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
//! Plain HTML forms that work without scripts. `web/app.js` makes the owner's quicker, and scripts
//! report the browser's UTC offset, so dates typed in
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
mod ui;

use task::{deleted_banner, task_href};
use ui::{Place, empty, icon, owner_page, page};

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
        .merge(ui::routes())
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
        Some("busy") => {
            r#"<p class="error" role="alert">Too many wrong codes lately. Try again in a few minutes.</p>"#
        }
        Some(_) => {
            r#"<p class="error" role="alert">That code didn't work: it may have expired or been used. Make a new one.</p>"#
        }
        None => "",
    };
    page(
        "Sign in",
        &format!(
            r#"<main class="narrow"><div class="sheet"><img src="/icon.svg" alt="" width="56" height="56">
<h1>Sign in to not</h1>
<p class="muted">Enter a pairing code. To get one, open the app and go to Settings → Sync → Add device, or run <code>not-server pair</code> on the server.</p>
{error}
<form method="post" action="/login" class="stack">
  <label>Pairing code<input name="code" placeholder="7KQ2M-X9CHD" autocomplete="one-time-code" autocapitalize="characters" spellcheck="false" autofocus required></label>
  <label>Name for this browser (optional)<input name="name" placeholder="Web browser"></label>
  <button>Sign in</button>
</form></div>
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
    let here = format!("/l/{}", urlencode(&list));
    let undo = after
        .deleted
        .map_or_else(String::new, |id| deleted_banner(&store, &id, &here));
    let mut body = format!(r#"<main data-live="main">{undo}<h1>{}</h1>"#, esc(&title));
    let example = if list == UPCOMING {
        "call mum fri 6pm"
    } else {
        "call mum 6pm #home"
    };
    let placeholder = match list.as_str() {
        TODAY => "New task for today",
        UPCOMING => "New task with a day",
        _ => "New task",
    };
    let _ = write!(
        body,
        r#"<form method="post" action="/l/{}/add" class="add" data-quick><input name="text" placeholder="{placeholder}, like “{example}”" aria-label="{placeholder}" aria-keyshortcuts="n" autocomplete="off" required><button aria-label="Add">{}</button></form>"#,
        urlencode(&list),
        icon("plus"),
    );
    let said = views.iter().find(|v| v.id == list).map_or(&*list, said_by);
    let rows_of = |rows: &[OutlineRow]| {
        task_rows(
            today,
            rows,
            |t| format!("/t/{}/toggle", esc(&t.id)),
            &here,
            Access::Owner,
            said,
        )
    };
    if list == UPCOMING {
        // By day, as in the apps; subtasks stay with their task.
        for (label, group) in by_day(&rows, today) {
            let _ = write!(body, r#"<h2 class="day">{}</h2>"#, esc(&label));
            body.push_str(&rows_of(group));
        }
    } else {
        body.push_str(&rows_of(&rows));
    }
    if rows.is_empty() {
        // What the list will hold once their day comes.
        let later = store.view_later(&list, today).unwrap_or_default();
        if later.is_empty() {
            let (title, hint) = match list.as_str() {
                TODAY => ("Nothing left for today", "Add something above, or enjoy the day."),
                UPCOMING => ("Nothing planned", "Tasks with a date show up here."),
                not_core::INBOX => ("Inbox is empty", "New tasks without a date or tag land here."),
                not_core::SOMEDAY_VIEW => ("Nothing parked", "Tasks you put off without a date wait here."),
                _ => ("Nothing here", "Add a task above."),
            };
            let kind = if list.starts_with('#') {
                "tag"
            } else if views.iter().any(|v| v.id == list && v.built_in) {
                &list
            } else {
                "filter"
            };
            body.push_str(&empty(kind, title, hint));
        } else {
            body.push_str(r#"<p class="muted">Nothing here for now.</p><h2 class="day">Later</h2>"#);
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
            body.push_str(&rows_of(&later));
        }
    }
    if !completed.is_empty() {
        let _ = write!(
            body,
            r#"<details><summary>Completed {}</summary>"#,
            completed.iter().filter(|r| r.depth == 0).count()
        );
        body.push_str(&rows_of(&completed));
        body.push_str("</details>");
    }
    let _ = write!(body, "{}</main>", ui::SIGN_OUT);
    let place = Place {
        section: "tasks",
        list: Some(&list),
        ..Place::default()
    };
    owner_page(&store, today, &place, &title, &body).into_response()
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
    let mut body = format!(r#"<main data-live="main">{undo}<h1>Search</h1>"#);
    if q.is_empty() {
        body.push_str(&empty(
            "search",
            "Find a task",
            "Type words from its title or notes, or a #tag.",
        ));
    }
    if !q.is_empty() {
        let found = match store.search_tasks(q, 100) {
            Ok(found) => found,
            Err(e) => return core_error(e),
        };
        if found.is_empty() {
            body.push_str(&empty(
                "search",
                &format!("No task matches “{q}”"),
                "Try fewer words, or a #tag.",
            ));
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
                "",
            ));
        }
    }
    body.push_str("</main>");
    owner_page(
        &store,
        today,
        &Place {
            section: "tasks",
            search: Some(q),
            ..Place::default()
        },
        "Search",
        &body,
    )
    .into_response()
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
    let mut body = String::from(r#"<main data-live="main"><h1>Habits</h1>"#);
    if habits.is_empty() {
        body.push_str(&empty(
            "habits",
            "No habits yet",
            "Make one in the app, then check in from here.",
        ));
    } else {
        let _ = write!(
            body,
            r#"<p class="muted">{}</p><ul class="cards habits">"#,
            match left {
                0 => "All done for today".to_owned(),
                1 => "1 left today".to_owned(),
                n => format!("{n} left today"),
            }
        );
        for h in &habits {
            body.push_str(&habit_row(h, today));
        }
        body.push_str("</ul>");
    }
    body.push_str("</main>");
    owner_page(
        &store,
        today,
        &Place {
            section: "habits",
            ..Place::default()
        },
        "Habits",
        &body,
    )
    .into_response()
}

/// A habit: a check-in button (timed habits only show where they are), how far along the period
/// is, the streak, and the last seven days as dots.
fn habit_row(h: &not_core::HabitSummary, today: Date) -> String {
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
        // Switched in the apps, where their alerts live.
        format!(r#"<span class="timer">{}</span>"#, icon("timer"))
    } else {
        // Where a tap takes it, for the script to show at once (see `Store::toggle_habit`).
        let after = match habit.period {
            Period::Day if h.count >= habit.goal => 0,
            Period::Week | Period::Month if h.count > 0 => h.progress - h.count,
            _ => h.progress + 1,
        }
        .min(habit.goal);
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
            r#"<form method="post" action="/h/{}/toggle" data-quick><button class="check{}" data-next="{}" style="--p:{}%" aria-label="{} {}"></button></form>"#,
            esc(&habit.id),
            if h.done {
                " on"
            } else if h.progress > 0 {
                " part"
            } else {
                ""
            },
            after * 100 / habit.goal.max(1),
            h.progress.min(habit.goal) * 100 / habit.goal.max(1),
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
    // Always a line, so the row stays as it is when a streak starts.
    if meta.is_empty() {
        meta.push(cadence(habit.days));
    }
    let week: String = h
        .week
        .iter()
        .enumerate()
        .map(|(i, &n)| {
            let day = today.add_days(i as i64 + 1 - h.week.len() as i64);
            format!(
                r#"<span>{}<i{}></i></span>"#,
                ["M", "T", "W", "T", "F", "S", "S"][day.weekday() as usize],
                if n > 0 { r#" class="on""# } else { "" }
            )
        })
        .collect();
    format!(
        r#"<li class="{}">{check}<div><span class="title">{}</span>{}</div><div class="week" aria-hidden="true">{week}</div></li>"#,
        if h.done { "met" } else { "" },
        esc(&habit.title),
        format_args!(r#"<span class="meta">{}</span>"#, esc(&meta.join(" · "))),
    )
}

/// "Daily", or the days it's for: "Mon, Wed, Fri".
fn cadence(days: u8) -> String {
    match days {
        not_core::EVERY_DAY => "Daily".to_owned(),
        days => not_core::Repeat::weekly_on(days)
            .label()
            .trim_start_matches("Every ")
            .to_owned(),
    }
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
        body.push_str(&empty(
            "workouts",
            "No workouts yet",
            "Log them in the app and they show up here.",
        ));
    }
    body.push_str(r#"<ul class="cards">"#);
    for w in workouts.iter().take(100) {
        let date =
            Date::parse(&w.date).map_or_else(|_| w.date.clone(), |d| not_core::due_label(d, None, today));
        let title = if w.title.is_empty() { "Workout" } else { &w.title };
        let _ = write!(
            body,
            r#"<li><strong>{}<span class="when">{}</span></strong><p>{}</p></li>"#,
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
    owner_page(
        &store,
        today,
        &Place {
            section: "workouts",
            ..Place::default()
        },
        "Workouts",
        &body,
    )
    .into_response()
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
    if notes.is_empty() {
        body.push_str(&empty(
            "notes",
            "No notes yet",
            "Write them in the app and read them here.",
        ));
    }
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
        body.push_str(r#"<ul class="cards notes">"#);
        for n in inside {
            let _ = write!(
                body,
                r#"<li><strong>{}<a class="title" href="/n/{}">{}</a></strong><p>{}</p></li>"#,
                if n.pinned { icon("pin") } else { String::new() },
                esc(&n.id),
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
    owner_page(
        &store,
        today(&headers),
        &Place {
            section: "notes",
            ..Place::default()
        },
        "Notes",
        &body,
    )
    .into_response()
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
        r#"<main><p class="up"><a href="/notes">{}Notes</a></p><article class="note">{}</article></main>"#,
        icon("back"),
        markdown_html(&text)
    );
    owner_page(
        &store,
        today(&headers),
        &Place {
            section: "notes",
            ..Place::default()
        },
        &title,
        &body,
    )
    .into_response()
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
    let mut body = format!(r#"<main class="guest"><h1>{}</h1>"#, esc(&view.title));
    if share.can_edit {
        let _ = write!(
            body,
            r#"<form method="post" action="{here}/add" class="add"><input name="text" placeholder="Add to {0}" aria-label="Add to {0}" autocomplete="off" required><button aria-label="Add">{1}</button></form>"#,
            esc(&view.title),
            icon("plus")
        );
    } else {
        body.push_str(r#"<p class="muted">Shared with you to read.</p>"#);
    }
    let _ = write!(
        body,
        r#"<div id="tasks">{}</div></main><script>{LIVE_SCRIPT}</script>"#,
        view.tasks
    );
    page(&view.title, &body).into_response()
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
    let view = store
        .views(today)
        .map_err(SharedError::Core)?
        .into_iter()
        .find(|v| v.id == share.list_id)
        .ok_or(SharedError::Gone)?;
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
    let mut tasks = task_rows(today, &outline.open, toggle, &here, access, said_by(&view));
    if outline.open.is_empty() {
        tasks.push_str(&empty("tasks", "All done", "Nothing left on this list."));
    }
    if !outline.completed.is_empty() {
        let _ = write!(
            tasks,
            r#"<details><summary>Done {}</summary>"#,
            outline.completed.iter().filter(|r| r.depth == 0).count()
        );
        tasks.push_str(&task_rows(
            today,
            &outline.completed,
            toggle,
            &here,
            access,
            said_by(&view),
        ));
        tasks.push_str("</details>");
    }
    Ok(SharedView {
        title: view.title,
        tasks,
    })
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

/// What a view already says about its tasks, so rows needn't: its id, or the `#tag` it filters by.
fn said_by(view: &not_core::View) -> &str {
    let query = view.query.trim();
    if query.starts_with('#') && !query.contains(char::is_whitespace) {
        query
    } else {
        &view.id
    }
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
/// subtask progress, leaving out what `list` already says.
fn task_rows(
    today: Date,
    rows: &[OutlineRow],
    action: impl Fn(&Task) -> String,
    back: &str,
    access: Access,
    list: &str,
) -> String {
    let mut out = String::from(r#"<ul class="tasks">"#);
    for row in rows {
        let t = &row.task;
        let done = row.done || t.completed_at.is_some();
        let mut meta = Vec::new();
        if let Some(start) = t.start.as_deref().and_then(|d| Date::parse(d).ok()) {
            let label = not_core::due_label(start, t.time, today);
            // Today's own list needn't say so on every row, nor Upcoming under each day.
            let said = list == TODAY && start == today || list == UPCOMING && row.depth == 0;
            if !said {
                meta.push((
                    if done {
                        ""
                    } else if start < today {
                        "late"
                    } else if start == today {
                        "now"
                    } else {
                        ""
                    },
                    label,
                ));
            } else if let Some(at) = t.time {
                meta.push(("now", format!("{}:{:02}", at / 60, at % 60)));
            }
        }
        if t.someday && list != not_core::SOMEDAY_VIEW {
            meta.push(("", "Someday".to_owned()));
        }
        if let Some(deadline) = t.deadline.as_deref().and_then(|d| Date::parse(d).ok()) {
            meta.push((
                if !done && deadline <= today { "late" } else { "" },
                format!("Due {}", not_core::due_label(deadline, None, today)),
            ));
        }
        if let Some(repeat) = t
            .repeat
            .as_deref()
            .and_then(|r| not_core::Repeat::parse_rrule(r).ok())
        {
            meta.push(("", format!("↻ {}", repeat.label())));
        }
        if row.subtasks > 0 {
            meta.push(("", format!("{}/{}", row.subtasks_done, row.subtasks)));
        }
        meta.extend(
            t.tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .filter(|tag| tag != list)
                .map(|tag| ("", tag)),
        );
        let meta: Vec<String> = meta
            .iter()
            .map(|(class, text)| match *class {
                "" => esc(text),
                class => format!(r#"<span class="{class}">{}</span>"#, esc(text)),
            })
            .collect();
        let check = if access != Access::Read {
            format!(
                r#"<form method="post" action="{}" data-quick><input type="hidden" name="back" value="{}"><button class="check{}" aria-label="{} {}"></button></form>"#,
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
                format!(r#"<span class="meta">{}</span>"#, meta.join(" · "))
            },
            t.notes
                .lines()
                .find(|l| !l.trim().is_empty())
                .map_or(String::new(), |n| format!(
                    r#"<span class="more">{}</span>"#,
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
            let todo = if mark.is_empty() { "" } else { r#" class="todo""# };
            let _ = write!(out, "<li{todo}>{mark}{}</li>", esc(rest));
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
    (StatusCode::NOT_FOUND, page("Not found", r#"<main class="narrow"><div class="sheet"><h1>Nothing here</h1><p class="muted">This was moved or deleted, or the link is no longer shared.</p></div></main>"#)).into_response()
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
            &format!(
                r#"<main class="narrow"><div class="sheet"><h1>That didn't work</h1><p class="muted">{}</p></div></main>"#,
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
