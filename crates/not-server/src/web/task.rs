//! A task's own page: everything about it in one form, its subtasks, and Delete (with Undo).

use super::add::{AddForm, Asked};
use super::*;
use not_core::{Freq, IssueWait, Repeat, Schedule, Store};
use serde::Serialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/t/{task}", get(task_page).post(save_task))
        .route("/t/{task}/add", post(add_subtask))
        .route("/t/{task}/out", post(move_out))
        .route("/t/{task}/delete", post(delete_task))
        .route("/t/{task}/restore", post(restore_task))
        .route("/t/{task}/unlink", post(unlink))
        .route("/t/{task}/link", post(link_again))
        .route("/t/{task}/issue", get(issue_page).post(open_issue))
}

/// What the form holds, as typed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Fields {
    /// One line; line breaks typed or pasted in become spaces.
    title: String,
    /// `YYYY-MM-DD`, or empty.
    pub(crate) start: String,
    /// `HH:MM`, or empty.
    pub(crate) time: String,
    pub(crate) deadline: String,
    /// "on" when ticked.
    pub(crate) someday: String,
    /// In quick add's words ("every 2 weeks"), or the rule's own label while untouched.
    pub(crate) repeat: String,
    priority: String,
    tags: String,
    /// `owner/name`, or empty.
    repo: String,
    notes: String,
}

impl Fields {
    pub(crate) fn of(task: &Task) -> Self {
        Fields {
            title: task.title.clone(),
            start: task.start.clone().unwrap_or_default(),
            time: task
                .time
                .map_or_else(String::new, |t| format!("{:02}:{:02}", t / 60, t % 60)),
            deadline: task.deadline.clone().unwrap_or_default(),
            someday: if task.someday { "on".into() } else { String::new() },
            repeat: rule(task).map_or_else(String::new, |r| r.label()),
            priority: task.priority.to_string(),
            tags: task
                .tags
                .iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" "),
            // A linked one's is GitHub's to say.
            repo: task
                .repo
                .clone()
                .filter(|_| task.link.is_none())
                .unwrap_or_default(),
            notes: lf(&task.notes),
        }
    }
}

/// Browsers send a text box's lines with CRLF.
pub fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn rule(task: &Task) -> Option<Repeat> {
    task.repeat.as_deref().and_then(|r| Repeat::parse_rrule(r).ok())
}

#[derive(Deserialize)]
struct SaveForm {
    #[serde(flatten)]
    fields: Fields,
    /// The fields as the page showed them (JSON): only what differs from them was edited here, so
    /// what another device changed meanwhile stays.
    #[serde(default)]
    was: String,
    #[serde(default)]
    back: String,
}

#[derive(Deserialize)]
struct PageQuery {
    #[serde(default)]
    back: String,
    deleted: Option<String>,
}

async fn task_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<PageQuery>,
    Query(asked): Query<Asked>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Ok(task) = store.task_by_id(&id) else {
        return not_found();
    };
    let shown = Fields::of(&task);
    let mut undo = asked.notice();
    if let Some(deleted) = &query.deleted {
        undo = deleted_banner(&store, deleted, &task_href(&id, &query.back));
    }
    let github = github_ready(&state);
    task_html(
        &store,
        &task,
        &shown,
        &shown,
        &undo,
        &query.back,
        today(&headers),
        github,
        &asked,
    )
    .into_response()
}

/// The repository a task without an issue is in, to choose; nothing without repositories.
fn repo_row(store: &Store, task: &Task, chosen: &str) -> String {
    let mut names: Vec<String> = store.repos().into_iter().map(|r| r.name).collect();
    if !chosen.is_empty() && !names.iter().any(|n| n == chosen) {
        names.push(chosen.to_owned());
    }
    if names.is_empty() || task.link.is_some() {
        return String::new();
    }
    let options: String = names
        .iter()
        .map(|n| {
            let on = if n == chosen { " selected" } else { "" };
            format!("<option{on}>{}</option>", esc(n))
        })
        .collect();
    format!(
        r#"<div class="row"><span class="name">Repository</span><div class="fields"><select name="repo" aria-label="GitHub repository"><option value="">None</option>{options}</select></div></div>
"#
    )
}

/// Whether issues can be opened.
fn github_ready(state: &AppState) -> bool {
    matches!(state.github_account(), Ok(Some(account)) if !account.signed_out)
}

/// The page, with `typed` in the form; `was` is what counts as unedited.
#[allow(clippy::too_many_arguments)]
fn task_html(
    store: &Store,
    task: &Task,
    typed: &Fields,
    was: &Fields,
    message: &str,
    back: &str,
    today: Date,
    github: bool,
    asked: &Asked,
) -> Html<String> {
    let id = esc(&task.id);
    let back = safe_back(back, "/");
    let here = task_href(&task.id, back);
    let mut body = format!(
        r#"<main><div data-live="notice">{message}</div><p class="up"><a href="{}">{}Back</a></p>"#,
        esc(back),
        icon("back")
    );
    let parent = task.parent_id.as_deref().and_then(|p| store.task_by_id(p).ok());
    if let Some(parent) = &parent {
        let _ = write!(
            body,
            r#"<p class="muted under">Under <a href="{}">{}</a> <button class="quiet" form="out">Move out</button></p>"#,
            esc(&task_href(&parent.id, back)),
            esc(&parent.title)
        );
    }
    let priorities: String = [("0", "None"), ("1", "Low"), ("2", "Medium"), ("3", "High")]
        .iter()
        .map(|(value, label)| {
            let on = if typed.priority == *value { " checked" } else { "" };
            let dot = match *value {
                "0" => String::new(),
                value => format!(r#"<i style="--c:var(--p{value})"></i>"#),
            };
            format!(r#"<label class="chip"><input type="radio" name="priority" value="{value}"{on}>{dot}{label}</label>"#)
        })
        .collect();
    // Choices that fill in a field (the script does it, so they only show with one).
    let set = |field: &str, value: &str, label: &str| {
        format!(
            r#"<button type="button" class="chip" data-set="{field}" data-value="{value}">{label}</button>"#
        )
    };
    let monday = today.add_days(7 - i64::from(today.weekday()));
    let days = set("start", "", "None")
        + &set("start", &today.to_string(), "Today")
        + &set("start", &today.add_days(1).to_string(), "Tomorrow")
        + &set("start", &monday.to_string(), "Next week")
        + &format!(
            r#"<label class="chip"><input type="checkbox" name="someday"{}>Someday</label>"#,
            if typed.someday.is_empty() { "" } else { " checked" }
        );
    let deadlines = set("deadline", "", "None")
        + &set("deadline", &today.to_string(), "Today")
        + &set("deadline", &monday.to_string(), "Next week");
    let repeats: String = std::iter::once(set("repeat", "", "Never"))
        .chain(
            [Freq::Daily, Freq::Weekly, Freq::Monthly, Freq::Yearly]
                .iter()
                .map(|freq| Repeat::new(*freq, 1).label())
                .map(|label| set("repeat", &label, &label)),
        )
        .collect();
    let mut known = store.tags().unwrap_or_default();
    known.sort_by_key(|t| std::cmp::Reverse(t.open_count));
    let known: String = known
        .iter()
        .take(8)
        .map(|t| {
            let tag = esc(&t.name);
            format!(r##"<button type="button" class="chip" data-tag="#{tag}">#{tag}</button>"##)
        })
        .collect();
    let done = task.completed_at.is_some();
    let on = if done { " on" } else { "" };
    // GitHub decides a linked task's title and when it's done, and those don't repeat.
    let (check, follows, repeat) = match &task.link {
        Some(link) => (
            if done {
                r#"<span class="check on"></span>"#.to_owned()
            } else {
                format!(r#"<span class="check gh">{}</span>"#, icon("github"))
            },
            format!(
                r#"<p class="muted linked">{}</p>"#,
                link_panel(task, link, &here, r#" form="unlink""#)
            ),
            String::new(),
        ),
        None => (
            format!(
                r#"<button form="tick" class="check p{}{on}" aria-label="{}"></button>"#,
                task.priority,
                if done {
                    "Reopen this task"
                } else {
                    "Complete this task"
                },
            ),
            String::new(),
            format!(
                r#"<div class="row"><span class="name">Repeat</span><div class="fields"><input name="repeat" value="{}" placeholder="like “every 2 weeks”" aria-label="Repeat" autocomplete="off">{repeats}</div></div>"#,
                esc(&typed.repeat)
            ),
        ),
    };
    let _ = write!(
        body,
        r##"<form method="post" action="/t/{id}" class="edit" data-live="edit">
<input type="hidden" name="back" value="{back}"><input type="hidden" name="was" value="{was}">
<div class="head">{check}<textarea name="title" rows="1" aria-label="Title" required{readonly}>
{title}</textarea></div>{follows}
<div class="group">
<div class="row"><span class="name">Start</span><div class="fields"><input type="date" name="start" value="{start}" aria-label="Start date"><input type="time" name="time" value="{time}" aria-label="Time">{days}</div></div>
<div class="row"><span class="name">Deadline</span><div class="fields"><input type="date" name="deadline" value="{deadline}" aria-label="Deadline">{deadlines}</div></div>
{repeat}
<fieldset class="row"><legend class="hide">Priority</legend><span class="name" aria-hidden="true">Priority</span><div class="fields">{priorities}</div></fieldset>
<div class="row"><span class="name">Tags</span><div class="fields"><input name="tags" value="{tags}" placeholder="#home #errands" aria-label="Tags" autocapitalize="none" autocomplete="off">{known}</div></div>
{repos}<div class="row"><span class="name">Notes</span><div class="fields"><textarea name="notes" class="notes" rows="4" aria-label="Notes">
{notes}</textarea></div></div>
</div>
<div class="bar"><button>Save</button></div>
</form>
<form method="post" action="/t/{id}/toggle" id="tick" data-quick><input type="hidden" name="back" value="{here}"></form>
<form method="post" action="/t/{id}/unlink" id="unlink"><input type="hidden" name="back" value="{here}"></form>"##,
        here = esc(&here),
        readonly = if task.link.is_some() { " readonly" } else { "" },
        back = esc(back),
        was = esc(&serde_json::to_string(was).unwrap_or_default()),
        title = esc(&typed.title),
        start = esc(&typed.start),
        time = esc(&typed.time),
        deadline = esc(&typed.deadline),
        tags = esc(&typed.tags),
        repos = repo_row(store, task, &typed.repo),
        notes = esc(&typed.notes),
    );

    // The notes are a field to type in, so their links go under it.
    let links = not_core::markdown::links(&typed.notes);
    if !links.is_empty() {
        let shown: Vec<String> = links
            .iter()
            .map(|l| super::note::anchor(&l.url, &esc(&l.host)))
            .collect();
        let _ = write!(body, r#"<p class="links">{}</p>"#, shown.join(" · "));
    }

    let mut rows = Vec::new();
    subtask_rows(store, &task.id, 0, task.completed_at.is_some(), &mut rows);
    body.push_str(r#"<h2>Subtasks</h2><div data-live="subtasks">"#);
    if !rows.is_empty() {
        body.push_str(&task_rows(
            today,
            &rows,
            |t| format!("/t/{}/toggle", esc(&t.id)),
            &here,
            Access::Owner,
            "",
        ));
    }
    let _ = write!(
        body,
        r#"{add}</div>
<form method="post" action="/t/{id}/out" id="out"><input type="hidden" name="back" value="{here}"></form>
{wait}{issue}<form method="post" action="/t/{id}/delete" class="delete"><input type="hidden" name="back" value="{after}"><button class="quiet danger">Delete task</button></form></main>"#,
        add = add::form(
            store,
            &task.id,
            &format!("/t/{id}/add"),
            &format!(r#"<input type="hidden" name="back" value="{}">"#, esc(back)),
            ("New subtask", "New subtask"),
            asked,
            today,
        ),
        issue = if github && store.can_link(&task.id).is_ok() {
            format!(
                r#"<p><a class="muted" href="/t/{id}/issue?back={}">Create GitHub issue</a></p>"#,
                urlencode(back)
            )
        } else {
            String::new()
        },
        wait = match &task.issue {
            Some(IssueWait::Waiting) => format!(
                r#"<p class="muted">Issue waiting: the server opens it in {}.</p>"#,
                esc(task.repo.as_deref().unwrap_or("GitHub"))
            ),
            Some(IssueWait::Refused(why)) => format!(r#"<p class="muted">{}</p>"#, esc(why)),
            None => String::new(),
        },
        here = esc(&here),
        // This page is gone after that: up to the task it was under, or back to the list.
        after = esc(&parent
            .as_ref()
            .map_or_else(|| back.to_owned(), |p| task_href(&p.id, back))),
    );
    let place = Place {
        section: "tasks",
        ..Place::default()
    };
    owner_page(store, today, &place, &task.title, &body)
}

/// All the subtasks under `id`, at any depth, in order.
pub(crate) fn subtask_rows(store: &Store, id: &str, depth: u32, done: bool, out: &mut Vec<OutlineRow>) {
    for task in store.subtasks(id).unwrap_or_default() {
        let below = store.subtasks(&task.id).unwrap_or_default();
        let done = done || task.completed_at.is_some();
        let child = task.id.clone();
        out.push(OutlineRow {
            task,
            depth,
            done,
            subtasks: below.len() as u32,
            subtasks_done: below.iter().filter(|t| t.completed_at.is_some()).count() as u32,
        });
        subtask_rows(store, &child, depth + 1, done, out);
    }
}

async fn save_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<SaveForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Ok(task) = store.task_by_id(&id) else {
        return not_found();
    };
    let today = today(&headers);
    let now = Fields::of(&task);
    let was: Fields = serde_json::from_str(&form.was).unwrap_or_else(|_| now.clone());
    let mut typed = form.fields;
    typed.notes = lf(&typed.notes);
    typed.title = typed.title.lines().map(str::trim).collect::<Vec<_>>().join(" ");

    // Nothing is written unless all of it can be; what was typed stays in the form.
    let refuse = |message: &str, was: &Fields| {
        let message = format!(r#"<div class="error" role="alert">{message}</div>"#);
        let html = task_html(
            &store,
            &task,
            &typed,
            was,
            &message,
            &form.back,
            today,
            github_ready(&state),
            &Asked::default(),
        );
        (StatusCode::BAD_REQUEST, html).into_response()
    };
    if typed.title.trim().is_empty() {
        return refuse("A task needs a title.", &was);
    }
    if task.link.is_some() && (typed.title != was.title || typed.repeat != was.repeat) {
        return refuse(&esc(&not_core::Error::Linked.to_string()), &was);
    }
    let schedule = match schedule(&store, &task, &typed, &was, today) {
        Ok(schedule) => schedule,
        Err(message) => return refuse(&esc(&message), &was),
    };
    let Some(priority) = typed.priority.parse::<u8>().ok().filter(|p| *p <= 3) else {
        return refuse(&esc(&format!("“{}” isn't a priority.", typed.priority)), &was);
    };
    if typed.notes != was.notes && now.notes != was.notes && now.notes != typed.notes {
        // The notes are saved as a whole: don't drop what was written elsewhere unseen.
        let message = format!(
            "These notes changed on another device while you were editing. They now say:<pre>{}</pre>Saving again replaces that with yours below.",
            esc(&now.notes)
        );
        let seen = Fields {
            notes: now.notes.clone(),
            ..was.clone()
        };
        return refuse(&message, &seen);
    }

    let saved = (|| -> not_core::Result<()> {
        if typed.title != was.title {
            store.rename(&id, &typed.title)?;
        }
        if let Some(schedule) = &schedule {
            store.set_schedule(&id, schedule)?;
        }
        if typed.priority != was.priority {
            store.set_priority(&id, priority)?;
        }
        if typed.tags != was.tags {
            store.set_tags(
                &id,
                &edited_tags(&task.tags, &tags(&was.tags), &tags(&typed.tags)),
            )?;
        }
        if typed.repo != was.repo {
            store.set_repo(&id, Some(typed.repo.as_str()).filter(|r| !r.is_empty()))?;
        }
        if typed.notes != was.notes {
            store.set_notes(&id, &typed.notes)?;
        }
        Ok(())
    })();
    state.publish_replica();
    match saved {
        Ok(()) => Redirect::to(safe_back(&form.back, "/")).into_response(),
        Err(e) => core_error(e),
    }
}

/// The task's schedule with what was edited here changed; `None` when nothing was.
pub(crate) fn schedule(
    store: &Store,
    task: &Task,
    typed: &Fields,
    was: &Fields,
    today: Date,
) -> Result<Option<Schedule>, String> {
    let date = |text: &str| match text.trim() {
        "" => Ok(None),
        text => Date::parse(text)
            .map(Some)
            .map_err(|_| format!("“{text}” isn't a date.")),
    };
    let stored = |text: &Option<String>| text.as_deref().and_then(|d| Date::parse(d).ok());
    let current = Schedule {
        start: stored(&task.start),
        time: task.time,
        deadline: stored(&task.deadline),
        someday: task.someday,
        repeat: rule(task),
    };
    let mut next = current;
    if typed.start != was.start {
        next.start = date(&typed.start)?;
    }
    if typed.deadline != was.deadline {
        next.deadline = date(&typed.deadline)?;
    }
    if typed.time != was.time {
        next.time = match typed.time.trim() {
            "" => None,
            text => Some(minutes(text).ok_or_else(|| format!("“{text}” isn't a time."))?),
        };
    }
    if typed.someday != was.someday {
        next.someday = !typed.someday.is_empty();
        // Parked: its day goes, unless one was just picked.
        if next.someday && typed.start == was.start {
            next.start = None;
            next.time = None;
        }
    }
    if typed.repeat != was.repeat {
        next.repeat = match typed.repeat.trim() {
            "" => None,
            text => {
                let parsed = store.parse_task(text, today, &[]).schedule;
                let repeat = parsed
                    .repeat
                    .ok_or_else(|| format!("“{text}” isn't a repeat. Try “every mon” or “every 2 weeks”."))?;
                // It counts from a date: without one, from its first day.
                if next.anchor().is_none() {
                    next.start = Some(parsed.start.unwrap_or(today));
                }
                Some(repeat)
            }
        };
    }
    // A time alone means today.
    if next.time.is_some() && next.start.is_none() && typed.time != was.time {
        next.start = Some(today);
    }
    if next.start.is_some() {
        next.someday = false;
    }
    Ok((next != current).then_some(next))
}

/// "09:30" (some browsers add seconds) → minutes after midnight.
pub fn minutes(text: &str) -> Option<u32> {
    let mut parts = text.split(':');
    let hours: u32 = parts.next()?.parse().ok()?;
    let minutes: u32 = parts.next()?.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

fn tags(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',')
        .map(not_core::normalize_tag)
        .filter(|t| !t.is_empty())
        .collect()
}

/// The tags the task has now, with those added and removed here.
fn edited_tags(now: &[String], was: &[String], typed: &[String]) -> Vec<String> {
    let mut out: Vec<String> = now
        .iter()
        .filter(|t| !was.contains(t) || typed.contains(t))
        .cloned()
        .collect();
    out.extend(typed.iter().filter(|t| !was.contains(t)).cloned());
    out.sort();
    out.dedup();
    out
}

async fn add_subtask(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<AddForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if store.task_by_id(&id).is_err() {
        return not_found();
    }
    let query = match add::quick_add(&store, &id, &form, today(&headers)) {
        Ok(query) => query,
        Err(e) => return core_error(e),
    };
    state.publish_replica();
    let back = task_href(&id, safe_back(&form.back, "/"));
    Redirect::to(&add::with_query(&back, query)).into_response()
}

/// Out from under its parent, to right after it.
async fn move_out(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<BackForm>,
) -> Response {
    change(&state, &headers, &id, &form.back, |store| {
        store.outdent_task(&id).map(|_| ())
    })
}

/// Deletes the task; the page it goes back to offers to undo that.
async fn delete_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<BackForm>,
) -> Response {
    let back = safe_back(&form.back, "/l/today");
    let join = if back.contains('?') { '&' } else { '?' };
    let back = format!("{back}{join}deleted={}", urlencode(&id));
    change(&state, &headers, &id, &back, |store| store.delete(&id))
}

/// Runs an edit on a task that exists, sends it to the devices and goes `back`.
fn change(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
    back: &str,
    edit: impl FnOnce(&Store) -> not_core::Result<()>,
) -> Response {
    let store = match owner_store(state, headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if store.task_by_id(id).is_err() {
        return not_found();
    }
    if let Err(e) = edit(&store) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(safe_back(back, "/")).into_response()
}

/// Makes a linked task a normal one; the page it goes back to offers to undo that.
async fn unlink(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<BackForm>,
) -> Response {
    let back = safe_back(&form.back, "/");
    let join = if back.contains('?') { '&' } else { '?' };
    let back = format!("{back}{join}deleted={}", urlencode(&id));
    change(&state, &headers, &id, &back, |store| store.unlink(&id))
}

async fn link_again(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<BackForm>,
) -> Response {
    change(&state, &headers, &id, &form.back, |store| store.relink(&id))
}

async fn issue_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<PageQuery>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Ok(draft) = store.issue_draft(&id) else {
        return not_found();
    };
    if !github_ready(&state) {
        return Redirect::to("/github").into_response();
    }
    if let Err(e) = store.can_link(&id) {
        return core_error(e);
    }
    match issue_html(
        &state,
        &store,
        &id,
        &draft,
        None,
        "",
        &query.back,
        today(&headers),
    ) {
        Ok(html) => html.into_response(),
        Err(e) => server_error(e),
    }
}

/// What will be published, and where.
#[allow(clippy::too_many_arguments)]
fn issue_html(
    state: &AppState,
    store: &Store,
    id: &str,
    draft: &not_core::IssueDraft,
    picked: Option<i64>,
    message: &str,
    back: &str,
    today: Date,
) -> rusqlite::Result<Html<String>> {
    let repos = state.github_repos()?;
    let choices: String = repos
        .iter()
        .map(|r| {
            format!(
                r#"<label class="chip"><input type="radio" name="repo" value="{}" required{}>{} · {}</label>"#,
                r.id,
                if picked == Some(r.id) { " checked" } else { "" },
                esc(&r.name),
                if r.private { "Private" } else { "Public" }
            )
        })
        .collect();
    let left_out = match draft.pictures {
        0 => "",
        1 => r#"<p class="muted">The picture in the notes is left out.</p>"#,
        _ => r#"<p class="muted">The pictures in the notes are left out.</p>"#,
    };
    let task = task_href(id, back);
    let body = format!(
        r#"<main><p class="up"><a href="{task}">{back_icon}Back</a></p><h1>Create GitHub issue</h1>{message}
<p class="muted">This is published under your name and assigned to you. In a public repository, everyone can read it. The task then follows the issue.</p>
<form method="post" action="/t/{id}/issue" class="stack"><input type="hidden" name="back" value="{back}"><input type="hidden" name="pictures" value="{pictures}">
<fieldset><legend>Repository</legend>{choices}</fieldset>
<label>Title<input name="title" value="{title}" readonly></label>
<label>Text<textarea name="body" rows="10" readonly>
{text}</textarea></label>{left_out}
<button>Create issue</button></form></main>"#,
        task = esc(&task),
        back_icon = icon("back"),
        id = esc(id),
        back = esc(back),
        pictures = draft.pictures,
        title = esc(&draft.title),
        text = esc(&draft.body),
    );
    let place = Place {
        section: "tasks",
        ..Place::default()
    };
    Ok(owner_page(store, today, &place, "Create GitHub issue", &body))
}

#[derive(Deserialize)]
struct IssueForm {
    repo: i64,
    title: String,
    body: String,
    #[serde(default)]
    pictures: u32,
    #[serde(default)]
    back: String,
}

async fn open_issue(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<IssueForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let draft = not_core::IssueDraft {
        title: form.title,
        body: lf(&form.body),
        pictures: form.pictures,
    };
    let request = not_core::CreateIssue {
        task_id: id.clone(),
        repo_id: form.repo,
        title: draft.title.clone(),
        body: draft.body.clone(),
    };
    let Err(why) = state.create_issue(request).await else {
        return Redirect::to(&task_href(&id, &form.back)).into_response();
    };
    let message = format!(r#"<div class="error" role="alert">{}</div>"#, esc(&why));
    let today = today(&headers);
    match issue_html(
        &state,
        &store,
        &id,
        &draft,
        Some(form.repo),
        &message,
        &form.back,
        today,
    ) {
        Ok(html) => (StatusCode::BAD_REQUEST, html).into_response(),
        Err(e) => server_error(e),
    }
}

async fn restore_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<BackForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Back already (undone twice, or from an app): nothing to do.
    if store.task_by_id(&id).is_err()
        && let Err(e) = store.restore_from_trash(&id)
    {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(safe_back(&form.back, "/")).into_response()
}

/// A task's page, which goes back to `back`.
pub fn task_href(id: &str, back: &str) -> String {
    format!("/t/{}?back={}", urlencode(id), urlencode(safe_back(back, "/")))
}

/// "“Call mum” deleted · Undo", or "unlinked", while it can be undone.
pub fn deleted_banner(store: &Store, id: &str, back: &str) -> String {
    // A smart list isn't in the trash. Undo goes back to it, on a new page.
    if let Some(title) = store.deleted_view_title(id) {
        return format!(
            r#"<form method="post" action="/l/{}/restore" class="toast" role="status"><span>“{}” deleted</span><button class="quiet">Undo</button></form>"#,
            esc(&urlencode(id)),
            esc(&title)
        );
    }
    // Nor is a task that was only unlinked.
    if store.is_unlinked(id)
        && let Ok(task) = store.task_by_id(id)
    {
        return format!(
            r#"<form method="post" action="/t/{}/link" class="toast" role="status"><input type="hidden" name="back" value="{}"><span>“{}” unlinked</span><button class="quiet">Undo</button></form>"#,
            esc(&urlencode(id)),
            esc(back),
            esc(&task.title)
        );
    }
    let Some(item) = store
        .trash()
        .unwrap_or_default()
        .into_iter()
        .find(|item| item.id == id)
    else {
        return String::new();
    };
    let (path, unnamed) = match item.kind {
        not_core::TrashKind::Note => ("n", "Untitled"),
        not_core::TrashKind::Habit => ("h", ""),
        not_core::TrashKind::Workout => ("w", ""),
        not_core::TrashKind::Exercise => ("e", ""),
        _ => ("t", ""),
    };
    format!(
        r#"<form method="post" action="/{path}/{}/restore" class="toast" role="status" data-quick><span>“{}” deleted</span><input type="hidden" name="back" value="{}"><button class="quiet">Undo</button></form>"#,
        esc(id),
        esc(if item.title.is_empty() {
            unnamed
        } else {
            &item.title
        }),
        esc(back)
    )
}
