//! What every page shares: the frame around it (sidebar, or tab bar on a phone), icons, and the
//! stylesheet, script and fonts, which are built into the binary. The look follows the Android
//! app's (ADR 0023).

use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::LazyLock;

const STYLE: &str = include_str!("style.css");
const SCRIPT: &str = include_str!("app.js");
const ICON: &str = include_str!("assets/icon.svg");
const FONT: &[u8] = include_bytes!("assets/dm-sans-latin.woff2");
const FONT_EXT: &[u8] = include_bytes!("assets/dm-sans-latin-ext.woff2");

/// Specks of every strength, tiled over the page as in the app (`Modifier.page`).
const GRAIN: &[u8] = include_bytes!("assets/grain.png");

/// In the assets' addresses, so they can be cached for good and still change with an update.
static VERSION: LazyLock<String> = LazyLock::new(|| {
    let mut hasher = DefaultHasher::new();
    (STYLE, SCRIPT, ICON, FONT, FONT_EXT, GRAIN).hash(&mut hasher);
    format!("{:x}", hasher.finish())
});

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/style.css",
            get(|| asset("text/css; charset=utf-8", STYLE.as_bytes())),
        )
        .route(
            "/app.js",
            get(|| asset("text/javascript; charset=utf-8", SCRIPT.as_bytes())),
        )
        .route("/icon.svg", get(|| asset("image/svg+xml", ICON.as_bytes())))
        .route("/grain.png", get(|| asset("image/png", GRAIN)))
        .route("/dm-sans.woff2", get(|| asset("font/woff2", FONT)))
        .route("/dm-sans-ext.woff2", get(|| asset("font/woff2", FONT_EXT)))
}

async fn asset(kind: &'static str, bytes: &'static [u8]) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
}

/// A page of its own: signing in, a shared list, an error.
pub fn page(title: &str, body: &str) -> Html<String> {
    document(title, "bare", "", body)
}

/// Where an owner's page sits in the app.
#[derive(Default)]
pub struct Place<'a> {
    /// "tasks", "habits", "notes" or "workouts".
    pub section: &'a str,
    /// The view or `#tag` shown.
    pub list: Option<&'a str>,
    /// What was searched for.
    pub search: Option<&'a str>,
}

/// One of the owner's pages, with the way to everything else around it.
pub fn owner_page(
    store: &not_core::Store,
    today: Date,
    place: &Place,
    title: &str,
    body: &str,
) -> Html<String> {
    let mark = |on: bool| if on { r#" aria-current="page""# } else { "" };
    let mut side = String::from(
        r#"<aside class="side"><a class="brand" href="/"><img src="/icon.svg" alt="" width="28" height="28">not</a>"#,
    );
    // Results of the section searched from come first.
    let from = match place.section {
        "" | "tasks" => String::new(),
        section => format!(r#"<input type="hidden" name="in" value="{}">"#, esc(section)),
    };
    let _ = write!(
        side,
        r#"<form action="/search" class="search" role="search">{}<input name="q" type="search" value="{}" placeholder="Search" aria-label="Search everything" aria-keyshortcuts="/"{}>{from}</form>"#,
        icon("search"),
        esc(place.search.unwrap_or_default()),
        if place.search == Some("") {
            " autofocus"
        } else {
            ""
        },
    );
    side.push_str(r#"<nav class="sections" aria-label="Sections">"#);
    for (id, href, title) in [
        ("tasks", "/l/today", "Tasks"),
        ("habits", "/habits", "Habits"),
        ("notes", "/notes", "Notes"),
        ("workouts", "/workouts", "Workouts"),
    ] {
        let _ = write!(
            side,
            r#"<a href="{href}"{}>{}<span>{title}</span></a>"#,
            mark(id == place.section),
            icon(id)
        );
    }
    side.push_str(r#"</nav><nav class="lists" aria-label="Lists" data-live="lists">"#);
    let views = store.views(today).unwrap_or_default();
    for v in views.iter().filter(|v| !v.hidden) {
        // Someday is out of the way on purpose, and All tasks has it too: no number asking for attention.
        let count = if [not_core::SOMEDAY_VIEW, not_core::ALL_TASKS].contains(&v.id.as_str()) {
            0
        } else {
            v.open_count
        };
        let kind = if v.built_in { &v.id } else { "filter" };
        side.push_str(&list_link(place, &v.id, kind, &v.title, count));
    }
    let _ = write!(
        side,
        r#"<a href="/lists/new" class="new">{}<span>New smart list</span></a><a href="/lists/edit" class="new">{}<span>Edit lists</span></a>"#,
        icon("plus"),
        icon("edit")
    );
    for tag in store.tags().unwrap_or_default() {
        let id = format!("#{}", tag.name);
        let shown = tag.open_count > 0 || place.list == Some(&id);
        if shown && !views.iter().any(|v| v.id == id) {
            side.push_str(&list_link(place, &id, "tag", &tag.name, tag.open_count));
        }
    }
    let _ = write!(side, "</nav>{SIGN_OUT}</aside>");
    document(title, place.section, &side, body)
}

/// A list in the sidebar, with how many open tasks it has.
fn list_link(place: &Place, id: &str, kind: &str, title: &str, count: u32) -> String {
    format!(
        r#"<a href="/l/{}"{}>{}<span>{}</span>{}</a>"#,
        urlencode(id),
        if place.list == Some(id) {
            r#" aria-current="page""#
        } else {
            ""
        },
        icon(kind),
        esc(title),
        if count == 0 {
            String::new()
        } else {
            format!(r#"<b aria-label="{count} open">{count}</b>"#)
        }
    )
}

/// The way to the calendar's and GitHub's pages, and to unpairing the browser. In the sidebar, and at the end of the task lists on a phone.
pub const SIGN_OUT: &str = r#"<form method="post" action="/logout" class="signout"><p><a class="muted" href="/calendar">Calendar</a> · <a class="muted" href="/github">GitHub</a></p><button class="quiet">Sign out</button></form>"#;

fn document(title: &str, class: &str, side: &str, body: &str) -> Html<String> {
    let version = &*VERSION;
    let script = if side.is_empty() {
        String::new()
    } else {
        format!(r#"<script src="/app.js?{version}" defer></script>"#)
    };
    Html(format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="robots" content="noindex">
<meta name="theme-color" content="#f7f8fa" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#181a26" media="(prefers-color-scheme: dark)">
<title>{} · not</title>
<link rel="icon" href="/icon.svg?{version}" type="image/svg+xml">
<link rel="preload" href="/dm-sans.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/style.css?{version}">
<script>document.documentElement.className="js";document.cookie="{OFFSET_COOKIE}="+new Date().getTimezoneOffset()+"; path=/; SameSite=Lax; max-age=31536000";document.cookie="{ZONE_COOKIE}="+Intl.DateTimeFormat().resolvedOptions().timeZone+"; path=/; SameSite=Lax; max-age=31536000"</script>
{script}
</head>
<body class="{class}">
{side}
{body}
</body>
</html>"##,
        esc(title),
    ))
}

/// "Nothing here", with what to do about it.
pub fn empty(kind: &str, title: &str, hint: &str) -> String {
    format!(
        r#"<div class="empty">{}<strong>{}</strong><span>{}</span></div>"#,
        icon(kind),
        esc(title),
        esc(hint)
    )
}

/// A 24 × 24 line icon in the text's colour. What each stands for is in docs/words-and-icons.md.
pub fn icon(name: &str) -> String {
    let paths = match name {
        "tasks" | "all" => r#"<circle cx="12" cy="12" r="9"/><path d="m8 12.5 2.7 2.7L16 9.5"/>"#,
        "habits" => {
            r#"<path d="M4 11a7 7 0 0 1 7-6h5"/><path d="m13 2 3 3-3 3"/><path d="M20 13a7 7 0 0 1-7 6H8"/><path d="m11 22-3-3 3-3"/>"#
        }
        "notes" => {
            r#"<path d="M6 3h8l5 5v11a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z"/><path d="M8 12h7M8 16h5"/>"#
        }
        "workouts" => r#"<path d="M3 10v4M6 7v10M18 7v10M21 10v4M6 12h12"/>"#,
        "inbox" => {
            r#"<path d="M4 13 6.5 5h11L20 13v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2Z"/><path d="M4 13h4.5a3.5 3.5 0 0 0 7 0H20"/>"#
        }
        "today" => {
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/>"#
        }
        "upcoming" => {
            r#"<rect x="4" y="5" width="16" height="16" rx="3"/><path d="M4 10h16M8.5 3v4M15.5 3v4"/>"#
        }
        "someday" => r#"<path d="M7 18.5h10.5a4 4 0 0 0 .6-7.95A6 6 0 0 0 6.6 9.6 4.5 4.5 0 0 0 7 18.5Z"/>"#,
        "filter" => r#"<path d="M4 6h16M7 12h10M10 18h4"/>"#,
        "tag" => r#"<path d="M9.5 4 7.5 20M16.5 4l-2 16M4.5 9h16M3.5 15h16"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>"#,
        "back" => r#"<path d="m14.5 5-7 7 7 7"/>"#,
        "pin" => r#"<path d="M9 3h6l-1 7 3 3v2H7v-2l3-3Z"/><path d="M12 15v6"/>"#,
        // GitHub's mark (Octicons, MIT), drawn for 16 px.
        "github" => {
            r#"<path transform="scale(1.5)" fill="currentColor" stroke="none" d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"/>"#
        }
        "edit" => r#"<path d="M4 20v-4L15.5 4.5a2.1 2.1 0 0 1 3 0l1 1a2.1 2.1 0 0 1 0 3L8 20Z"/>"#,
        "plus" => r#"<path d="M12 5v14M5 12h14"/>"#,
        "start" => r#"<path d="M8 5.5v13l10.5-6.5Z"/>"#,
        "pause" => r#"<path d="M9 6v12M15 6v12"/>"#,
        "stop" => r#"<rect x="7" y="7" width="10" height="10" rx="1.5"/>"#,
        _ => r#"<circle cx="12" cy="12" r="9"/>"#,
    };
    format!(
        r#"<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{paths}</svg>"#
    )
}
