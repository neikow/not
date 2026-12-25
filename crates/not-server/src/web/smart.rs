//! Making, editing and deleting smart lists (saved views, ADR 0014): by picking what they show, or
//! by typing a filter. The choices are only another way to write the filter ([`FilterPicks`]), so
//! the form boils down to a name and a filter either way. Also the page that orders and hides
//! lists, built-in ones included (ADR 0041).

use super::*;
use axum::Json;
use not_core::{Error, FilterPicks, FilterWhen, Store, View};
use serde::Serialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/lists/new", get(new_page).post(create_list))
        .route("/lists/preview", post(preview))
        .route("/lists/edit", get(arrange_page))
        .route("/lists/{list}/move", post(move_list))
        .route("/lists/{list}/show", post(show_list))
        .route("/l/{list}/edit", get(edit_page).post(save_list))
        .route("/l/{list}/delete", post(delete_list))
        .route("/l/{list}/restore", post(restore_list))
}

const WHENS: [(&str, &str, FilterWhen); 6] = [
    ("today", "Today", FilterWhen::Today),
    ("week", "This week", FilterWhen::Week),
    ("overdue", "Overdue", FilterWhen::Overdue),
    ("upcoming", "Upcoming", FilterWhen::Upcoming),
    ("nodate", "No date", FilterWhen::NoDate),
    ("someday", "Someday", FilterWhen::Someday),
];

/// Tags, and repositories, shown before the others.
const FIRST_TAGS: usize = 12;
/// Repositories offered while typing one.
const SUGGESTED_REPOS: usize = 6;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Fields {
    /// Empty to go by what it shows.
    title: String,
    query: String,
}

/// The form as sent.
#[derive(Debug, Default)]
struct Sent {
    fields: Fields,
    /// The filter was typed, not picked.
    typing: bool,
    /// The fields as the page showed them: only what differs was edited here.
    was: Option<Fields>,
    /// Asked for the other way of saying it ("text" or "picks") instead of saving.
    show: String,
}

impl Sent {
    /// From pairs, as `tag` comes once for each one picked.
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut sent = Self::default();
        let mut picks = FilterPicks::default();
        let mut typed = String::new();
        for (name, value) in pairs {
            match name.as_str() {
                "title" => sent.fields.title = value.split_whitespace().collect::<Vec<_>>().join(" "),
                "query" => {
                    sent.typing = true;
                    typed = value.trim().to_owned();
                }
                "was" => sent.was = serde_json::from_str(&value).ok(),
                "show" => sent.show = value,
                "tag" => {
                    let tag = not_core::normalize_tag(&value);
                    if !tag.is_empty() && !picks.tags.contains(&tag) {
                        picks.tags.push(tag);
                    }
                }
                "repo" => picks.repo = Some(value).filter(|r| !r.is_empty()),
                "when" => picks.when = WHENS.iter().find(|(id, ..)| *id == value).map(|w| w.2),
                "match" => picks.all_tags = value == "all",
                "untagged" => picks.untagged = true,
                "high" => picks.high_priority = true,
                "deadline" => picks.deadline = true,
                "repeating" => picks.repeating = true,
                "done" => picks.done = true,
                _ => {}
            }
        }
        sent.fields.query = if sent.typing {
            typed
        } else {
            match &sent.was {
                // The same choices: keep the filter as it was written.
                Some(was) if same_picks(&was.query, &picks) => was.query.clone(),
                _ => picks.query(),
            }
        };
        sent
    }

    /// What's wrong with the filter, if anything.
    fn problem(&self, store: &Store) -> Option<String> {
        if self.fields.query.is_empty() {
            return Some(
                if self.typing {
                    "Type a filter first."
                } else {
                    "Pick at least one thing it shows."
                }
                .to_owned(),
            );
        }
        match store.check_query(&self.fields.query) {
            Ok(()) => None,
            Err(Error::Invalid(why)) => Some(format!("That filter doesn't work: {why}.")),
            Err(e) => Some(e.to_string()),
        }
    }
}

/// `query` says what `picks` do, in whatever order.
fn same_picks(query: &str, picks: &FilterPicks) -> bool {
    let sorted = |picks: &FilterPicks| {
        let mut picks = picks.clone();
        picks.tags.sort();
        picks.untagged &= picks.tags.is_empty();
        picks.all_tags &= picks.tags.len() > 1;
        picks.repo = picks.repo.map(|r| r.to_lowercase());
        picks
    };
    FilterPicks::from_query(query).is_some_and(|was| sorted(&was) == sorted(picks))
}

/// A name for a list nobody named.
fn suggested(query: &str) -> String {
    FilterPicks::from_query(query).map_or_else(|| query.trim().to_owned(), |p| p.title())
}

/// "3 tasks now", or what to do.
fn says(store: &Store, query: &str, typing: bool, today: Date) -> String {
    if query.trim().is_empty() {
        return if typing {
            "Tasks matching every word show. “or” joins alternatives, “-” leaves out."
        } else {
            "Pick what it shows."
        }
        .to_owned();
    }
    match store.count_query(query, today) {
        Err(Error::Invalid(why)) => format!("That filter doesn't work: {why}."),
        Err(e) => e.to_string(),
        // The count is of open tasks.
        Ok(_) if query.split_whitespace().any(|w| w.eq_ignore_ascii_case("done")) => {
            "Shows completed tasks.".to_owned()
        }
        Ok(1) => "1 task now.".to_owned(),
        Ok(n) => format!("{n} tasks now."),
    }
}

/// The form for the list `id` or a new one, as text or as choices.
#[allow(clippy::too_many_arguments)]
fn form_html(
    store: &Store,
    id: Option<&str>,
    typed: &Fields,
    was: &Fields,
    typing: bool,
    message: &str,
    today: Date,
) -> Html<String> {
    let picks = FilterPicks::from_query(&typed.query);
    let typing = typing || picks.is_none();
    let filter = if typing {
        format!(
            r##"<div class="row"><span class="name">Filter</span><div class="fields"><input name="query" value="{}" placeholder="#work !1 or #home today" aria-label="Filter" autocapitalize="none" autocomplete="off" spellcheck="false">{repos}</div></div>
<div class="row"><span class="name">Words</span><p class="words"><code>#tag</code> <code>untagged</code> <code>@owner/repo</code> <code>today</code> <code>tomorrow</code> <code>week</code> <code>overdue</code> <code>upcoming</code> <code>nodate</code> <code>someday</code> <code>!1</code> <code>!2</code> <code>!3</code> <code>deadline</code> <code>repeating</code> <code>done</code> <code>all</code> or any word in the task</p></div>"##,
            esc(&typed.query),
            // Those that finish what's being typed; the script fills it in.
            repos = if store.repos().is_empty() {
                ""
            } else {
                r#"<div class="repos" data-repos></div>"#
            },
        )
    } else {
        choices(store, &picks.unwrap_or_default())
    };
    let message = if message.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="error" role="alert">{}</div>"#, esc(message))
    };
    let action = id.map_or_else(
        || "/lists/new".to_owned(),
        |id| format!("/l/{}/edit", urlencode(id)),
    );
    let back = id.map_or_else(|| format!("/l/{TODAY}"), |id| format!("/l/{}", urlencode(id)));
    let delete = id.map_or_else(String::new, |id| {
        format!(
            r#"<form method="post" action="/l/{}/delete" class="delete"><button class="quiet danger">Delete smart list</button> <span class="muted">Its tasks stay.</span></form>"#,
            esc(&urlencode(id))
        )
    });
    // Save comes before the other button: Enter presses the first.
    let body = format!(
        r#"<main>{message}<p class="up"><a href="{back}">{icon}Back</a></p>
<form method="post" action="{action}" class="edit" data-live="edit"{dirty}><input type="hidden" name="was" value="{was}">
<div class="head"><textarea name="title" rows="1" aria-label="Name" placeholder="{suggested}">
{title}</textarea></div>
<p class="muted says" data-says role="status">{says}</p>
<div class="group">{filter}</div>
<div class="bar"><button>Save</button></div>
<button class="quiet other" name="show" value="{other}">{other_label}</button>
</form>{delete}</main>"#,
        back = esc(&back),
        icon = icon("back"),
        action = esc(&action),
        // Not what's stored: a refresh in the background must leave it alone.
        dirty = if typed == was { "" } else { r#" data-dirty="1""# },
        was = esc(&serde_json::to_string(was).unwrap_or_default()),
        suggested = esc(&Some(suggested(&typed.query))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Name".to_owned())),
        title = esc(&typed.title),
        says = esc(&says(store, &typed.query, typing, today)),
        other = if typing { "picks" } else { "text" },
        other_label = if typing {
            "Pick from choices"
        } else {
            "Type a filter instead"
        },
    );
    let place = Place {
        section: "tasks",
        list: id,
        ..Place::default()
    };
    let title = if id.is_some() {
        "Edit smart list"
    } else {
        "New smart list"
    };
    owner_page(store, today, &place, title, &body)
}

fn choices(store: &Store, picks: &FilterPicks) -> String {
    let checkbox = |name: &str, value: &str, label: &str, on: bool| {
        format!(
            r#"<label class="chip"><input type="checkbox" name="{name}" value="{}"{}>{}</label>"#,
            esc(value),
            if on { " checked" } else { "" },
            esc(label)
        )
    };
    let mut known = store.tags().unwrap_or_default();
    known.sort_by_key(|t| std::cmp::Reverse(t.open_count));
    let mut names: Vec<String> = known.into_iter().map(|t| t.name).collect();
    // Those picked are in sight, even when no task has them any more.
    let mut first: Vec<String> = names.iter().take(FIRST_TAGS).cloned().collect();
    first.extend(
        picks
            .tags
            .iter()
            .filter(|t| !first.contains(t))
            .cloned()
            .collect::<Vec<_>>(),
    );
    names.retain(|t| !first.contains(t));
    let tag = |t: &String| checkbox("tag", t, &format!("#{t}"), picks.tags.contains(t));
    let first: String = first.iter().map(tag).collect();
    let rest = if names.is_empty() {
        String::new()
    } else {
        format!(
            r#"<details><summary>{} more tags</summary><div class="fields">{}</div></details>"#,
            names.len(),
            names.iter().map(tag).collect::<String>()
        )
    };
    let whens: String = std::iter::once(("", "Any time", None))
        .chain(WHENS.iter().map(|(id, label, when)| (*id, *label, Some(*when))))
        .map(|(id, label, when)| {
            format!(
                r#"<label class="chip"><input type="radio" name="when" value="{id}"{}>{label}</label>"#,
                if picks.when == when { " checked" } else { "" }
            )
        })
        .collect();
    let only = checkbox("high", "on", "High priority", picks.high_priority)
        + &checkbox("deadline", "on", "Has a deadline", picks.deadline)
        + &checkbox("repeating", "on", "Repeating", picks.repeating)
        + &checkbox("done", "on", "Completed", picks.done);
    let row = |name: &str, inside: &str| {
        format!(
            r#"<fieldset class="row"><legend class="hide">{name}</legend><span class="name" aria-hidden="true">{name}</span><div class="fields">{inside}</div></fieldset>"#
        )
    };
    let untagged = checkbox("untagged", "on", "No tag", picks.untagged);
    let matching: String = [
        ("any", "Any of these tags", false),
        ("all", "All of these tags", true),
    ]
    .map(|(value, label, all)| {
        format!(
            r#"<label class="chip"><input type="radio" name="match" value="{value}"{}>{label}</label>"#,
            if picks.all_tags == all { " checked" } else { "" }
        )
    })
    .concat();
    let mut repos: Vec<String> = store.repos().into_iter().map(|r| r.name).collect();
    let picked = |name: &str| picks.repo.as_ref().is_some_and(|r| r.eq_ignore_ascii_case(name));
    // Still in sight when it's no longer known.
    if let Some(repo) = &picks.repo
        && !repos.iter().any(|r| picked(r))
    {
        repos.push(repo.clone());
    }
    let repo = |value: &str, label: &str, on: bool| {
        format!(
            r#"<label class="chip"><input type="radio" name="repo" value="{}"{}>{}</label>"#,
            esc(value),
            if on { " checked" } else { "" },
            esc(label)
        )
    };
    let repos = if repos.is_empty() {
        String::new()
    } else {
        // The one picked is in sight.
        let (first, rest): (Vec<_>, Vec<_>) = repos
            .iter()
            .enumerate()
            .partition(|(i, r)| *i < FIRST_TAGS || picked(r));
        let chips = |some: &[(usize, &String)]| -> String {
            some.iter().map(|(_, r)| repo(r, r, picked(r))).collect()
        };
        let mut all = repo("", "Any or none", picks.repo.is_none()) + &chips(&first);
        if !rest.is_empty() {
            all += &format!(
                r#"<details><summary>{} more repositories</summary><div class="fields">{}</div></details>"#,
                rest.len(),
                chips(&rest)
            );
        }
        row("Repository", &all)
    };
    row("Tags", &format!("{first}{untagged}{rest}"))
        + &row("Needs", &matching)
        + &repos
        + &row("When", &whens)
        + &row("Only", &only)
}

#[derive(Deserialize)]
struct NewQuery {
    /// A filter to start from.
    #[serde(default)]
    q: String,
}

async fn new_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<NewQuery>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let start = Fields {
        title: String::new(),
        query: query.q.trim().to_owned(),
    };
    form_html(&store, None, &start, &start, false, "", today(&headers)).into_response()
}

/// A saved view; the built-in ones can't be edited.
fn find(store: &Store, id: &str, today: Date) -> Option<View> {
    let views = store.views(today).ok()?;
    views.into_iter().find(|v| v.id == id && !v.built_in)
}

async fn edit_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let today = today(&headers);
    let Some(view) = find(&store, &id, today) else {
        return not_found();
    };
    let shown = Fields {
        title: view.title,
        query: view.query,
    };
    form_html(&store, Some(&id), &shown, &shown, false, "", today).into_response()
}

/// What to answer instead of saving: the other way of saying the filter, or what's wrong.
fn instead(store: &Store, id: Option<&str>, sent: &Sent, today: Date) -> Option<Response> {
    let was = sent.was.clone().unwrap_or_default();
    let page = |typing: bool, message: &str| form_html(store, id, &sent.fields, &was, typing, message, today);
    match sent.show.as_str() {
        "text" => return Some(page(true, "").into_response()),
        "picks" => {
            let message = if FilterPicks::from_query(&sent.fields.query).is_some() {
                ""
            } else {
                "The choices can't say this filter, so it stays as text."
            };
            return Some(page(false, message).into_response());
        }
        _ => {}
    }
    let problem = sent.problem(store)?;
    Some((StatusCode::BAD_REQUEST, page(sent.typing, &problem)).into_response())
}

async fn create_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let sent = Sent::read(pairs);
    if let Some(response) = instead(&store, None, &sent, today(&headers)) {
        return response;
    }
    let Fields { title, query } = sent.fields;
    let title = if title.is_empty() {
        suggested(&query)
    } else {
        title
    };
    let created = store.create_view(&title, &query);
    state.publish_replica();
    match created {
        Ok(id) => Redirect::to(&format!("/l/{}", urlencode(&id))).into_response(),
        Err(e) => core_error(e),
    }
}

async fn save_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let today = today(&headers);
    let sent = Sent::read(pairs);
    let Some(view) = find(&store, &id, today) else {
        return not_found();
    };
    if let Some(response) = instead(&store, Some(&id), &sent, today) {
        return response;
    }
    // Only what was edited here; the rest stays as it is now, whoever changed it.
    let was = sent.was.unwrap_or_default();
    let query = if sent.fields.query == was.query {
        view.query
    } else {
        sent.fields.query
    };
    let title = if sent.fields.title.is_empty() {
        suggested(&query)
    } else if sent.fields.title == was.title {
        view.title
    } else {
        sent.fields.title
    };
    let saved = store.update_view(&id, &title, &query);
    state.publish_replica();
    match saved {
        Ok(()) => Redirect::to(&format!("/l/{}", urlencode(&id))).into_response(),
        Err(e) => core_error(e),
    }
}

/// What the form's line says and the name it suggests, for the script to show while picking.
async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let sent = Sent::read(pairs);
    let query = &sent.fields.query;
    let mut repos = Vec::new();
    if sent.typing {
        let found = store.complete_repo(query).into_iter().take(SUGGESTED_REPOS);
        repos.extend(found.map(|c| serde_json::json!({ "name": c.name, "query": c.query })));
    }
    Json(serde_json::json!({
        "repos": repos,
        "says": says(&store, query, sent.typing, today(&headers)),
        "title": suggested(query),
    }))
    .into_response()
}

/// Deletes the list, not its tasks; Today offers to undo that.
async fn delete_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if find(&store, &id, today(&headers)).is_none() {
        return not_found();
    }
    if let Err(e) = store.delete_view(&id) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("/l/{TODAY}?deleted={}", urlencode(&id))).into_response()
}

async fn restore_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Back already (undone twice, or from an app): nothing to do.
    if find(&store, &id, today(&headers)).is_none()
        && let Err(e) = store.restore_view(&id)
    {
        return match e {
            Error::NotFound(_) => not_found(),
            e => core_error(e),
        };
    }
    state.publish_replica();
    Redirect::to(&format!("/l/{}", urlencode(&id))).into_response()
}

/// Every list in order, to move and to hide.
async fn arrange_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let today = today(&headers);
    let views = match store.views(today) {
        Ok(views) => views,
        Err(e) => return core_error(e),
    };
    let mut body = String::from(
        r#"<main data-live="main"><h1>Edit lists</h1><p class="muted">A hidden list keeps its tasks. It's only left out where you browse lists.</p><ul class="cards arrange">"#,
    );
    for (i, v) in views.iter().enumerate() {
        let title = esc(&v.title);
        let to = |to: &str, label: &str, off: bool| {
            format!(
                r#"<button class="chip" name="to" value="{to}" aria-label="Move {title} {to}"{}>{label}</button>"#,
                if off { " disabled" } else { "" }
            )
        };
        let _ = write!(
            body,
            r#"<li{off}><strong>{icon}<a href="/l/{id}">{title}</a></strong><form method="post" action="/lists/{id}/move" class="fields">{up}{down}</form><form method="post" action="/lists/{id}/show"><button class="chip" name="shown" value="{shown}" aria-label="{label} {title}">{label}</button></form></li>"#,
            off = if v.hidden { r#" class="off""# } else { "" },
            icon = icon(if v.built_in { &v.id } else { "filter" }),
            id = esc(&urlencode(&v.id)),
            up = to("up", "↑", i == 0),
            down = to("down", "↓", i + 1 == views.len()),
            shown = v.hidden,
            label = if v.hidden { "Show" } else { "Hide" },
        );
    }
    body.push_str("</ul></main>");
    let place = Place {
        section: "tasks",
        ..Place::default()
    };
    owner_page(&store, today, &place, "Edit lists", &body).into_response()
}

/// Changes the lists, then shows them again.
fn arrange(
    state: &AppState,
    headers: &HeaderMap,
    change: impl FnOnce(&Store) -> not_core::Result<()>,
) -> Response {
    let store = match owner_store(state, headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let changed = change(&store);
    state.publish_replica();
    match changed {
        Ok(()) => Redirect::to("/lists/edit").into_response(),
        Err(Error::NotFound(_)) => not_found(),
        Err(e) => core_error(e),
    }
}

#[derive(Deserialize)]
struct MoveTo {
    to: String,
}

async fn move_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<MoveTo>,
) -> Response {
    let today = today(&headers);
    arrange(&state, &headers, |store| {
        let ids: Vec<String> = store.views(today)?.into_iter().map(|v| v.id).collect();
        let at = ids
            .iter()
            .position(|v| *v == id)
            .ok_or_else(|| Error::NotFound(id.clone()))?;
        let before = match form.to.as_str() {
            "up" => at.saturating_sub(1),
            _ => at + 2,
        };
        store.move_view(&id, ids.get(before).map(String::as_str))
    })
}

#[derive(Deserialize)]
struct Shown {
    shown: bool,
}

async fn show_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<Shown>,
) -> Response {
    arrange(&state, &headers, |store| store.set_view_hidden(&id, !form.shown))
}
