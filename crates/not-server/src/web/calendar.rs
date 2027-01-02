//! The link calendar apps subscribe to, and its page for the owner (ADR 0043).

use super::*;

mod zone;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/calendar", get(calendar_page))
        .route("/calendar/link", post(new_link))
        .route("/calendar/off", post(turn_off))
        .route("/calendar/{file}", get(feed))
}

async fn calendar_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if signed_in(&state, &headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    if let Err(e) = keep_zone(&state, &headers) {
        return server_error(e);
    }
    let zone = match state.calendar_zone() {
        Ok(zone) => zone.map_or_else(String::new, |zone| {
            format!(
                r#"<p class="muted">Times are in {}, this browser’s time zone. If you move to another one, open this page again.</p>"#,
                esc(&zone)
            )
        }),
        Err(e) => return server_error(e),
    };
    let content = match state.calendar_token() {
        Err(e) => return server_error(e),
        Ok(None) => r#"<p class="muted">See your tasks with a date in your calendar app. It reads them from a private link on this server, again and again, so changes follow.</p>
<form method="post" action="/calendar/link"><button>Make a link</button></form>"#
            .to_owned(),
        Ok(Some(token)) => {
            let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
            let address = format!("{}/calendar/{token}.ics", esc(host.unwrap_or_default()));
            let scheme = if is_https(&headers) { "https" } else { "http" };
            format!(
                r#"<p class="muted">Subscribe to this address in your calendar app. Your open tasks with a date show there; the app decides how often it looks for changes.</p>
<div class="stack"><label>Address<input value="{scheme}://{address}" readonly></label></div>
<p><a class="button" href="webcal://{address}">Open in a calendar app</a></p>
{zone}
<p class="muted">Whoever has the address can read the titles and dates of these tasks. A new one stops this one from working.</p>
<form method="post" action="/calendar/link"><button class="quiet">Make a new link</button></form>
<form method="post" action="/calendar/off"><button class="quiet danger">Turn off</button></form>"#
            )
        }
    };
    let body = format!(r#"<main><div class="top"><h1>Calendar</h1></div>{content}</main>"#);
    let today = today(&headers);
    owner_page(&store, today, &Place::default(), "Calendar", &body).into_response()
}

async fn new_link(State(state): State<AppState>, headers: HeaderMap) -> Response {
    change(&state, &headers, |state| {
        state.new_calendar_link()?;
        keep_zone(state, &headers)
    })
}

async fn turn_off(State(state): State<AppState>, headers: HeaderMap) -> Response {
    change(&state, &headers, AppState::end_calendar_link)
}

fn change(
    state: &AppState,
    headers: &HeaderMap,
    change: impl FnOnce(&AppState) -> rusqlite::Result<()>,
) -> Response {
    if signed_in(state, headers).is_none() {
        return Redirect::to("/login").into_response();
    }
    match change(state) {
        Ok(()) => Redirect::to("/calendar").into_response(),
        Err(e) => server_error(e),
    }
}

/// Calendar apps ask without cookies, so the owner's zone is kept for them.
fn keep_zone(state: &AppState, headers: &HeaderMap) -> rusqlite::Result<()> {
    match cookie(headers, ZONE_COOKIE).and_then(|name| zone::name(&name)) {
        Some(name) => state.set_calendar_zone(&name),
        None => Ok(()),
    }
}

/// For anyone with the link.
async fn feed(State(state): State<AppState>, UrlPath(file): UrlPath<String>) -> Response {
    let token = match state.calendar_token() {
        Ok(token) => token,
        Err(e) => return server_error(e),
    };
    // 256 random bits: how long comparing them takes tells nothing useful.
    if token.is_none() || file.strip_suffix(".ics") != token.as_deref() {
        return not_found();
    }
    let Some(store) = state.replica(true) else {
        return unavailable();
    };
    let zone = match state.calendar_zone() {
        Ok(name) => name.and_then(|name| zone::definition(&name, crate::now_millis())),
        Err(e) => return server_error(e),
    };
    match store.calendar(crate::now_millis(), zone.as_ref()) {
        Ok(feed) => {
            let headers = [
                (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
                (header::CACHE_CONTROL, "private, no-cache"),
            ];
            (headers, feed).into_response()
        }
        Err(e) => core_error(e),
    }
}
