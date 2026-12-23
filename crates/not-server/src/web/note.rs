//! Notes: the list by folder, a note to read, and the form that writes one (its text and folder).

use super::task::lf;
use super::*;
use not_core::{NoteSummary, Store, merge_bodies};
use serde::Serialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/notes", get(notes_page))
        .route("/notes/new", get(new_page).post(create_note))
        .route("/n/{note}", get(note_page).post(save_note))
        .route("/n/{note}/edit", get(edit_page))
        .route("/n/{note}/pin", post(pin_note))
        .route("/n/{note}/delete", post(delete_note))
        .route("/n/{note}/restore", post(restore_note))
}

const PLACE: Place = Place {
    section: "notes",
    list: None,
    search: None,
};

async fn notes_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(after): Query<AfterDelete>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let (folders, notes) = match (store.folders(), store.notes(None)) {
        (Ok(f), Ok(n)) => (f, n),
        (Err(e), _) | (_, Err(e)) => return core_error(e),
    };
    let undo = after
        .deleted
        .map_or_else(String::new, |id| deleted_banner(&store, &id, "/notes"));
    let mut body = format!(
        r#"<main data-live="main">{undo}<div class="top"><h1>Notes</h1><a class="button" href="/notes/new" aria-keyshortcuts="n">{}New note</a></div>"#,
        icon("plus")
    );
    if notes.is_empty() {
        body.push_str(&empty(
            "notes",
            "No notes yet",
            "Write one here or in the app. The first line becomes its title.",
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
                esc(title_of(n)),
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
    owner_page(&store, today(&headers), &PLACE, "Notes", &body).into_response()
}

fn title_of(note: &NoteSummary) -> &str {
    if note.title.is_empty() {
        "Untitled"
    } else {
        &note.title
    }
}

/// A note that isn't deleted.
fn find(store: &Store, id: &str) -> Option<NoteSummary> {
    store.notes(None).ok()?.into_iter().find(|n| n.id == id)
}

/// A note found by a search.
pub(super) fn hit(note: &NoteSummary) -> super::Hit {
    super::Hit {
        href: note_href(&note.id),
        title: title_of(note).to_owned(),
        when: String::new(),
        meta: note.preview.lines().next().unwrap_or_default().to_owned(),
    }
}

fn note_href(id: &str) -> String {
    format!("/n/{}", urlencode(id))
}

async fn note_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let (Some(note), Ok(text)) = (find(&store, &id), store.note_body(&id)) else {
        return not_found();
    };
    let here = esc(&note_href(&id));
    let body = format!(
        r#"<main data-live="main"><div class="top"><p class="up"><a href="/notes">{back}Notes</a></p>
<form method="post" action="{here}/pin" data-quick><input type="hidden" name="pinned" value="{to}"><button class="chip">{pin}{label}</button></form>
<a class="button" href="{here}/edit" aria-keyshortcuts="e">Edit</a></div>
<article class="note">{text}</article>
<form method="post" action="{here}/delete" class="delete"><button class="quiet danger">Delete note</button></form></main>"#,
        back = icon("back"),
        pin = icon("pin"),
        to = if note.pinned { "" } else { "on" },
        label = if note.pinned { "Unpin" } else { "Pin" },
        text = markdown_html(&text),
    );
    owner_page(&store, today(&headers), &PLACE, title_of(&note), &body).into_response()
}

// ---- writing -------------------------------------------------------------------------------------

/// What the form holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Fields {
    body: String,
    /// A folder's id, or empty for none.
    folder: String,
}

#[derive(Deserialize)]
struct SaveForm {
    #[serde(flatten)]
    fields: Fields,
    /// The fields as the page showed them (JSON), to tell what was edited here from what another
    /// device changed meanwhile.
    #[serde(default)]
    was: String,
}

/// The form, for the note `id` or a new one, with `typed` in it; `was` is what counts as unedited.
fn form_html(
    store: &Store,
    id: Option<&str>,
    typed: &Fields,
    was: &Fields,
    message: &str,
    today: Date,
) -> Html<String> {
    let message = if message.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="error" role="alert">{message}</div>"#)
    };
    let mut folders = String::from(r#"<option value="">No folder</option>"#);
    for f in store.folders().unwrap_or_default() {
        let _ = write!(
            folders,
            r#"<option value="{}"{}>{}{}</option>"#,
            esc(&f.id),
            if f.id == typed.folder { " selected" } else { "" },
            "\u{2003}".repeat(f.depth as usize),
            esc(&f.title)
        );
    }
    let title = if id.is_some() { "Edit note" } else { "New note" };
    let (action, back, up) = match id {
        Some(id) => (note_href(id), note_href(id), "Back"),
        None => ("/notes/new".to_owned(), "/notes".to_owned(), "Notes"),
    };
    // The line break after <textarea> is dropped by browsers, unlike one the note starts with.
    let body = format!(
        r#"<main>{message}<p class="up"><a href="{back}">{icon}{up}</a></p>
<form method="post" action="{action}" class="edit" data-live="edit"><input type="hidden" name="was" value="{was}">
<textarea name="body" class="note" rows="12" aria-label="Note" placeholder="Title, then the note. Start a line with “- [ ]” for a checklist, “- ” for a list or “# ” for a heading."{focus}>
{text}</textarea>
<div class="bar"><select name="folder" aria-label="Folder">{folders}</select><button>Save</button></div>
</form></main>"#,
        back = esc(&back),
        action = esc(&action),
        icon = icon("back"),
        was = esc(&serde_json::to_string(was).unwrap_or_default()),
        focus = if id.is_none() { " autofocus" } else { "" },
        text = esc(&typed.body),
    );
    owner_page(store, today, &PLACE, title, &body)
}

async fn new_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let blank = Fields::default();
    form_html(&store, None, &blank, &blank, "", today(&headers)).into_response()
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
    // A note of an earlier version is brought up to date first, as when an app opens it.
    let (Some(note), Ok(text)) = (find(&store, &id), store.open_note(&id)) else {
        return not_found();
    };
    state.publish_replica();
    let shown = Fields {
        body: lf(&text),
        folder: note.folder_id.unwrap_or_default(),
    };
    form_html(&store, Some(&id), &shown, &shown, "", today(&headers)).into_response()
}

const FOLDER_GONE: &str = "That folder was deleted meanwhile. Pick another one.";

fn is_folder(store: &Store, id: &str) -> bool {
    id.is_empty() || store.folders().is_ok_and(|all| all.iter().any(|f| f.id == id))
}

fn folder(id: &str) -> Option<&str> {
    (!id.is_empty()).then_some(id)
}

async fn create_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<SaveForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let mut typed = form.fields;
    typed.body = lf(&typed.body);
    // As in the apps, a note nobody wrote in isn't kept.
    if typed.body.trim().is_empty() {
        return Redirect::to("/notes").into_response();
    }
    if !is_folder(&store, &typed.folder) {
        let blank = Fields::default();
        let html = form_html(&store, None, &typed, &blank, FOLDER_GONE, today(&headers));
        return (StatusCode::BAD_REQUEST, html).into_response();
    }
    let created = store.create_note(folder(&typed.folder), &typed.body);
    state.publish_replica();
    match created {
        Ok(id) => Redirect::to(&note_href(&id)).into_response(),
        Err(e) => core_error(e),
    }
}

async fn save_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<SaveForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let today = today(&headers);
    let mut typed = form.fields;
    typed.body = lf(&typed.body);
    // Nothing is written unless all of it can be; what was typed stays in the form.
    let refuse = |id: Option<&str>, message: &str, was: &Fields| {
        let html = form_html(&store, id, &typed, was, message, today);
        (StatusCode::BAD_REQUEST, html).into_response()
    };
    let (Some(note), Ok(text)) = (find(&store, &id), store.open_note(&id)) else {
        return refuse(
            None,
            "This note was deleted meanwhile. Saving makes a new one of what's below.",
            &Fields::default(),
        );
    };
    let now = Fields {
        body: lf(&text),
        folder: note.folder_id.unwrap_or_default(),
    };
    let was: Fields = serde_json::from_str(&form.was).unwrap_or_else(|_| now.clone());
    if typed.folder != was.folder && !is_folder(&store, &typed.folder) {
        return refuse(Some(&id), FOLDER_GONE, &was);
    }
    let Some(merged) = merge_bodies(&was.body, &typed.body, &now.body) else {
        let message = format!(
            "This note changed elsewhere while you were editing. It now says:<pre>{}</pre>Saving again replaces that with yours below.",
            esc(&now.body)
        );
        let seen = Fields {
            body: now.body.clone(),
            ..was.clone()
        };
        return refuse(Some(&id), &message, &seen);
    };
    // Emptied: gone, as in the apps, but with its text still there to undo.
    if merged.trim().is_empty() {
        return delete(&state, &store, &id);
    }
    let saved = (|| -> not_core::Result<()> {
        if merged != now.body {
            store.set_note_body(&id, &merged)?;
        }
        if typed.folder != was.folder && typed.folder != now.folder {
            store.move_note(&id, folder(&typed.folder))?;
        }
        Ok(())
    })();
    state.publish_replica();
    match saved {
        Ok(()) => Redirect::to(&note_href(&id)).into_response(),
        Err(e) => core_error(e),
    }
}

#[derive(Deserialize)]
struct PinForm {
    /// "on", or empty to unpin: what to end up with, so sending it twice changes nothing.
    #[serde(default)]
    pinned: String,
}

async fn pin_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<PinForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if find(&store, &id).is_none() {
        return not_found();
    }
    if let Err(e) = store.set_note_pinned(&id, !form.pinned.is_empty()) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&note_href(&id)).into_response()
}

async fn delete_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Only notes: the same call in the core deletes a folder with everything in it.
    if find(&store, &id).is_none() {
        return not_found();
    }
    delete(&state, &store, &id)
}

/// Deletes the note; the list it goes back to offers to undo that.
fn delete(state: &AppState, store: &Store, id: &str) -> Response {
    if let Err(e) = store.delete_note_or_folder(id) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("/notes?deleted={}", urlencode(id))).into_response()
}

async fn restore_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Back already (undone twice, or from an app): nothing to do.
    if find(&store, &id).is_none()
        && let Err(e) = store.restore_from_trash(&id)
    {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to("/notes").into_response()
}

/// `text` escaped, with its web links to click: `[words](address)` shows only its words.
fn linked(text: &str) -> String {
    use not_core::markdown::{Style, links, spans};
    let units: Vec<u16> = text.encode_utf16().collect();
    let part = |from: usize, to: usize| esc(&String::from_utf16_lossy(&units[from..to]));
    let spans = spans(text);
    let mut out = String::new();
    let mut at = 0;
    for link in links(text) {
        let (start, end) = (link.start as usize, link.end as usize);
        // The `](address)` after the words of a worded link.
        let target = spans.iter().find(|s| {
            s.style == Style::Syntax
                && s.start == link.end
                && units[end..].starts_with(&[']' as u16, '(' as u16])
        });
        out.push_str(&part(at, start - usize::from(target.is_some())));
        out.push_str(&anchor(&link.url, &part(start, end)));
        at = target.map_or(end, |s| s.end as usize);
    }
    out.push_str(&part(at, units.len()));
    out
}

/// A link out of the app, in a new tab, that doesn't say where it was clicked. `shown` is HTML.
pub(super) fn anchor(url: &str, shown: &str) -> String {
    format!(
        r#"<a href="{}" target="_blank" rel="noopener noreferrer">{shown}</a>"#,
        esc(url)
    )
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
            let _ = write!(out, "<li{todo}>{mark}{}</li>", linked(rest));
        } else if let Some(h) = trimmed.strip_prefix("### ") {
            let _ = write!(out, "<h3>{}</h3>", linked(h));
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            let _ = write!(out, "<h2>{}</h2>", linked(h));
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            let _ = write!(out, "<h1>{}</h1>", linked(h));
        } else if trimmed.is_empty() {
            out.push_str("<br>");
        } else {
            let _ = write!(out, "<p>{}</p>", linked(line));
        }
    }
    if in_list {
        out.push_str("</ul>");
    }
    out
}
