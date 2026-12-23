//! Workouts: the list to start one from, a session to log sets in, and an exercise's own page to
//! edit its sets as text and look back at earlier ones.

use super::task::lf;
use super::*;
use not_core::{
    ExerciseLog, SetLine, Store, Workout, WorkoutExercise, expand_sets, merge_bodies, parse_sets,
};
use serde::Serialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/workouts", get(workouts_page))
        .route("/workouts/new", post(start))
        .route("/w/{workout}", get(workout_page))
        .route("/w/{workout}/edit", get(edit_page).post(save_workout))
        .route("/w/{workout}/add", post(add_exercise))
        .route("/w/{workout}/delete", post(delete_workout))
        .route("/w/{workout}/restore", post(restore_workout))
        .route("/e/{exercise}", get(exercise_page).post(save_exercise))
        .route("/e/{exercise}/add", post(add_sets))
        .route("/e/{exercise}/tick", post(tick_set))
        .route("/e/{exercise}/done", post(set_done))
        .route("/e/{exercise}/last", post(like_last_time))
        .route("/e/{exercise}/move", post(move_exercise))
        .route("/e/{exercise}/delete", post(delete_exercise))
        .route("/e/{exercise}/restore", post(restore_exercise))
}

const PLACE: Place = Place {
    section: "workouts",
    list: None,
    search: None,
};

fn day(date: &str, today: Date) -> String {
    Date::parse(date).map_or_else(|_| date.to_owned(), |d| not_core::due_label(d, None, today))
}

fn workout_href(id: &str) -> String {
    format!("/w/{}", urlencode(id))
}

/// A workout found by a search.
pub(super) fn hit(w: &not_core::WorkoutSummary, today: Date) -> super::Hit {
    super::Hit {
        href: workout_href(&w.id),
        title: if w.title.is_empty() {
            "Workout".to_owned()
        } else {
            w.title.clone()
        },
        when: day(&w.date, today),
        meta: w.exercise_names.join(", "),
    }
}

fn exercise_href(id: &str) -> String {
    format!("/e/{}", urlencode(id))
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

// ---- the list ------------------------------------------------------------------------------------

async fn workouts_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(after): Query<AfterDelete>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let today = today(&headers);
    let workouts = match store.workouts() {
        Ok(w) => w,
        Err(e) => return core_error(e),
    };
    let undo = after
        .deleted
        .map_or_else(String::new, |id| deleted_banner(&store, &id, "/workouts"));
    let mut body = format!(
        r#"<main data-live="main">{undo}<div class="top"><h1>Workouts</h1><form method="post" action="/workouts/new"><button class="button" aria-keyshortcuts="n">{}New workout</button></form></div>"#,
        icon("plus")
    );
    let pins = store.workout_pins();
    if !pins.is_empty() {
        body.push_str(r#"<form method="post" action="/workouts/new" class="fields pins"><span class="unit">Start</span>"#);
        for pin in &pins {
            let title = esc(&pin.title);
            let _ = write!(
                body,
                r#"<button class="chip" name="pin" value="{title}">{title}</button>"#
            );
        }
        body.push_str("</form>");
    }
    if workouts.is_empty() {
        body.push_str(&empty(
            "workouts",
            "No workouts yet",
            "Start one, add exercises, and log your sets as you go.",
        ));
    }
    body.push_str(r#"<ul class="cards">"#);
    for w in workouts.iter().take(100) {
        let title = if w.title.is_empty() { "Workout" } else { &w.title };
        let _ = write!(
            body,
            r#"<li><strong><a class="title" href="{}">{}</a><span class="when">{}</span></strong><p>{}</p></li>"#,
            esc(&workout_href(&w.id)),
            esc(title),
            esc(&day(&w.date, today)),
            esc(&if w.exercise_names.is_empty() {
                "No exercises yet".to_owned()
            } else if w.set_count == 0 {
                w.exercise_names.join(", ")
            } else {
                format!(
                    "{} · {}",
                    w.exercise_names.join(", "),
                    count(w.set_count as usize, "set")
                )
            }),
        );
    }
    body.push_str("</ul></main>");
    owner_page(&store, today, &PLACE, "Workouts", &body).into_response()
}

/// A new workout today: empty, like an earlier one, or from a pin (ADR 0022).
#[derive(Deserialize)]
struct StartForm {
    /// The workout to do again.
    #[serde(default)]
    again: String,
    /// The pin's title.
    #[serde(default)]
    pin: String,
}

async fn start(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<StartForm>) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let today = today(&headers).to_string();
    let started = if !form.pin.is_empty() {
        store.start_pinned(&form.pin, &today)
    } else if !form.again.is_empty() {
        store.repeat_workout(&form.again, &today)
    } else {
        store.create_workout(&today, "")
    };
    match started {
        Ok(id) => {
            state.publish_replica();
            Redirect::to(&workout_href(&id)).into_response()
        }
        Err(not_core::Error::NotFound(_)) => not_found(),
        Err(e) => core_error(e),
    }
}

// ---- a session -----------------------------------------------------------------------------------

async fn workout_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Query(after): Query<AfterDelete>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Ok(workout) = store.workout(&id) else {
        return not_found();
    };
    let today = today(&headers);
    let here = workout_href(&id);
    let undo = after
        .deleted
        .map_or_else(String::new, |id| deleted_banner(&store, &id, &here));
    let title = if workout.title.is_empty() {
        "Workout"
    } else {
        &workout.title
    };
    let all = workout.exercises.len();
    let done = workout.exercises.iter().filter(|e| e.done).count();
    let finished = all > 0 && done == all;
    let sets: usize = workout
        .exercises
        .iter()
        .flat_map(|e| &e.lines)
        .filter(|l| l.parsed && !l.warmup)
        .map(|l| l.reps.len().max(1))
        .sum();
    let progress = if all == 0 {
        "Add the first exercise below".to_owned()
    } else if finished {
        format!("Workout done: {}, {}", count(all, "exercise"), count(sets, "set"))
    } else {
        format!("{done} of {all} done")
    };
    let mut body = format!(
        r#"<main data-live="main">{undo}<div class="top"><p class="up"><a href="/workouts">{}Workouts</a></p>
<form method="post" action="/workouts/new"><input type="hidden" name="again" value="{}"><button class="chip">Repeat today</button></form>
<a class="chip" href="{}/edit" aria-keyshortcuts="e">Edit</a></div>
<h1>{}</h1><p class="muted">{} · {progress}</p>"#,
        icon("back"),
        esc(&id),
        esc(&here),
        esc(title),
        esc(&day(&workout.date, today)),
    );
    for exercise in &workout.exercises {
        body.push_str(&exercise_card(exercise, today));
    }
    // Known names to pick from while typing; those done with these ones as buttons.
    let names: String = store
        .exercise_names()
        .unwrap_or_default()
        .iter()
        .take(200)
        .map(|n| format!(r#"<option value="{}">"#, esc(n)))
        .collect();
    let _ = write!(
        body,
        r#"<form method="post" action="{here}/add" class="add" data-quick><input name="text" list="names" placeholder="Add an exercise" aria-label="Add an exercise" aria-keyshortcuts="n" autocomplete="off" required><button aria-label="Add">{}</button></form><datalist id="names">{names}</datalist>"#,
        icon("plus"),
        here = esc(&here),
    );
    if all == 0 || finished {
        let more: String = store
            .exercise_suggestions(&id, 6)
            .unwrap_or_default()
            .iter()
            .map(|n| {
                let n = esc(n);
                format!(r#"<button class="chip" name="text" value="{n}">{n}</button>"#)
            })
            .collect();
        if !more.is_empty() {
            let _ = write!(
                body,
                r#"<form method="post" action="{}/add" class="fields" data-quick><span class="unit">{}</span>{more}</form>"#,
                esc(&here),
                if finished { "One more?" } else { "Lately" }
            );
        }
    }
    body.push_str("</main>");
    owner_page(&store, today, &PLACE, title, &body).into_response()
}

/// An exercise in its session: a tick, its sets to tick, and a box to log one more.
fn exercise_card(exercise: &WorkoutExercise, today: Date) -> String {
    let href = esc(&exercise_href(&exercise.id));
    let name = esc(&exercise.name);
    // One row a set, also for those written as a group.
    let lines = parse_sets(&expand_sets(&exercise.sets));
    let mut rows = String::new();
    for (i, line) in lines.iter().enumerate() {
        let label = esc(&line.label);
        let note = line.note.as_ref().map_or_else(String::new, |n| {
            format!(r#"<span class="meta">{}</span>"#, esc(n))
        });
        let _ = if line.parsed {
            write!(
                rows,
                r#"<li class="{}"><form method="post" action="{href}/tick" data-quick><input type="hidden" name="index" value="{i}"><input type="hidden" name="raw" value="{}"><input type="hidden" name="done" value="{}"><button class="check{}" aria-label="{} {label}"></button></form><div><span class="title">{label}</span>{note}</div></li>"#,
                if line.done { "done" } else { "" },
                esc(&line.raw),
                if line.done { "" } else { "on" },
                if line.done { " on" } else { "" },
                if line.done { "Reopen" } else { "Done:" },
            )
        } else {
            write!(rows, r#"<li class="said"><div class="meta">{label}</div></li>"#)
        };
    }
    let mut last = String::new();
    if let Some(previous) = exercise
        .previous
        .as_ref()
        .filter(|_| lines.is_empty() && !exercise.done)
    {
        last = format!(
            r#"<form method="post" action="{href}/last" class="last" data-quick><span class="meta">{}: {}</span><button class="chip">Same again</button></form>"#,
            esc(&day(&previous.date, today)),
            esc(&labels(previous)),
        );
    }
    let example = lines
        .iter()
        .rev()
        .chain(exercise.previous.iter().flat_map(|p| p.lines.iter().rev()))
        .find(|l| l.parsed && !l.warmup)
        .map_or("24kg x 10 x 3", |l| bare(l));
    format!(
        r#"<section class="group exercise{}"><div class="name-row"><form method="post" action="{href}/done" data-quick><input type="hidden" name="done" value="{}"><button class="check{}" aria-label="{} {name}"></button></form><h2><a href="{href}">{name}</a></h2></div>{last}<ul class="tasks sets">{rows}</ul>
<form method="post" action="{href}/add" class="add" data-quick><input name="text" placeholder="Add a set, like {}" aria-label="Add a set of {name}" autocapitalize="none" autocomplete="off" required><button aria-label="Add">{}</button></form></section>"#,
        if exercise.done { " done" } else { "" },
        if exercise.done { "" } else { "on" },
        if exercise.done { " on" } else { "" },
        if exercise.done { "Reopen" } else { "Done with" },
        esc(example),
        icon("plus"),
    )
}

/// A set as typed, without its tick.
fn bare(line: &SetLine) -> &str {
    line.raw.trim_start_matches(['✓', '✔']).trim_start()
}

/// "24 kg × 10 × 3, 26 kg × 8": the working sets, or whatever is there. The same set several times
/// in a row is said once.
fn labels(log: &ExerciseLog) -> String {
    let working: Vec<&SetLine> = log.lines.iter().filter(|l| l.parsed && !l.warmup).collect();
    let shown = if working.is_empty() {
        log.lines.iter().collect()
    } else {
        working
    };
    let said: Vec<String> = shown
        .chunk_by(|a, b| a.reps.len() == 1 && a.label == b.label)
        .map(|same| match same.len() {
            1 => same[0].label.clone(),
            n => format!("{} × {n}", same[0].label),
        })
        .collect();
    said.join(", ")
}

async fn add_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<AddForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if store.workout(&id).is_err() {
        return not_found();
    }
    let name = one_line(&form.text);
    if !name.is_empty()
        && let Err(e) = store.add_exercise(&id, &name, "")
    {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&workout_href(&id)).into_response()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Runs an edit on an exercise that exists, sends it to the devices and goes to its workout.
#[allow(clippy::result_large_err)]
fn change(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
    edit: impl FnOnce(&Store) -> not_core::Result<()>,
) -> Response {
    let store = match owner_store(state, headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Ok(workout) = store.workout_of(id) else {
        return not_found();
    };
    if let Err(e) = edit(&store) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&workout_href(&workout)).into_response()
}

async fn add_sets(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<AddForm>,
) -> Response {
    change(&state, &headers, &id, |store| store.log_sets(&id, &form.text))
}

#[derive(Deserialize)]
struct TickForm {
    index: usize,
    /// The set's line as shown, in case the lines moved.
    raw: String,
    /// "on", or empty: what it is then, so sending it twice changes nothing.
    #[serde(default)]
    done: String,
}

async fn tick_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<TickForm>,
) -> Response {
    change(&state, &headers, &id, |store| {
        store.tick_set(&id, form.index, &form.raw, !form.done.is_empty())
    })
}

#[derive(Deserialize)]
struct DoneForm {
    #[serde(default)]
    done: String,
}

async fn set_done(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<DoneForm>,
) -> Response {
    change(&state, &headers, &id, |store| {
        store.set_exercise_done(&id, !form.done.is_empty())
    })
}

async fn like_last_time(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    change(&state, &headers, &id, |store| store.plan_like_last_time(&id))
}

#[derive(Deserialize)]
struct MoveForm {
    /// "up", or down.
    #[serde(default)]
    to: String,
}

async fn move_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<MoveForm>,
) -> Response {
    change(&state, &headers, &id, |store| {
        let workout = store.workout(&store.workout_of(&id)?)?;
        let at = workout
            .exercises
            .iter()
            .position(|e| e.id == id)
            .unwrap_or_default();
        match form.to.as_str() {
            "up" if at == 0 => Ok(()),
            "up" => store.move_exercise(&id, at - 1),
            _ => store.move_exercise(&id, at + 1),
        }
    })
}

/// Takes the exercise out; the workout it goes back to offers to undo that.
async fn delete_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Ok(workout) = store.workout_of(&id) else {
        return not_found();
    };
    if let Err(e) = store.delete_exercise(&id) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("{}?deleted={}", workout_href(&workout), urlencode(&id))).into_response()
}

async fn restore_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Back already (undone twice, or from an app): nothing to do.
    if store.workout_of(&id).is_err()
        && let Err(e) = store.restore_from_trash(&id)
    {
        return core_error(e);
    }
    state.publish_replica();
    let back = store
        .workout_of(&id)
        .map_or_else(|_| "/workouts".to_owned(), |w| workout_href(&w));
    Redirect::to(&back).into_response()
}

async fn delete_workout(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if store.workout(&id).is_err() {
        return not_found();
    }
    if let Err(e) = store.delete_workout(&id) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("/workouts?deleted={}", urlencode(&id))).into_response()
}

async fn restore_workout(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Back already (undone twice, or from an app): nothing to do.
    if store.workout(&id).is_err()
        && let Err(e) = store.restore_from_trash(&id)
    {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to("/workouts").into_response()
}

// ---- editing -------------------------------------------------------------------------------------

fn error(message: &str) -> String {
    if message.is_empty() {
        return String::new();
    }
    format!(r#"<div class="error" role="alert">{message}</div>"#)
}

/// A workout's name and day.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Session {
    title: String,
    /// `YYYY-MM-DD`.
    date: String,
}

#[derive(Deserialize)]
struct SessionForm {
    #[serde(flatten)]
    fields: Session,
    /// The fields as the page showed them (JSON): only what differs from them was edited here.
    #[serde(default)]
    was: String,
}

fn session_html(
    store: &Store,
    id: &str,
    typed: &Session,
    was: &Session,
    message: &str,
    today: Date,
) -> Html<String> {
    let body = format!(
        r#"<main>{}<p class="up"><a href="{here}">{}Back</a></p>
<form method="post" action="{here}/edit" class="edit" data-live="edit"><input type="hidden" name="was" value="{}">
<div class="head"><textarea name="title" rows="1" aria-label="Name" placeholder="Name this workout">
{}</textarea></div>
<div class="group"><div class="row"><span class="name">Day</span><div class="fields"><input type="date" name="date" value="{}" aria-label="Day" required></div></div></div>
<div class="bar"><button>Save</button></div>
</form>
<form method="post" action="{here}/delete" class="delete"><button class="quiet danger">Delete workout</button></form></main>"#,
        error(message),
        icon("back"),
        esc(&serde_json::to_string(was).unwrap_or_default()),
        esc(&typed.title),
        esc(&typed.date),
        here = esc(&workout_href(id)),
    );
    owner_page(store, today, &PLACE, "Edit workout", &body)
}

fn session_of(workout: &Workout) -> Session {
    Session {
        title: workout.title.clone(),
        date: workout.date.clone(),
    }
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
    let Ok(workout) = store.workout(&id) else {
        return not_found();
    };
    let shown = session_of(&workout);
    session_html(&store, &id, &shown, &shown, "", today(&headers)).into_response()
}

async fn save_workout(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<SessionForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Ok(workout) = store.workout(&id) else {
        return not_found();
    };
    let now = session_of(&workout);
    let was: Session = serde_json::from_str(&form.was).unwrap_or_else(|_| now.clone());
    let mut typed = form.fields;
    typed.title = one_line(&typed.title);
    if Date::parse(&typed.date).is_err() {
        let why = esc(&format!("“{}” isn't a date.", typed.date));
        let html = session_html(&store, &id, &typed, &was, &why, today(&headers));
        return (StatusCode::BAD_REQUEST, html).into_response();
    }
    let title = if typed.title == was.title {
        now.title
    } else {
        typed.title
    };
    let date = if typed.date == was.date {
        now.date
    } else {
        typed.date
    };
    if let Err(e) = store.update_workout(&id, &date, &title) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&workout_href(&id)).into_response()
}

/// An exercise as text: its name, and its sets one a line.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Sets {
    title: String,
    sets: String,
}

#[derive(Deserialize)]
struct SetsForm {
    #[serde(flatten)]
    fields: Sets,
    #[serde(default)]
    was: String,
}

/// The exercise, with the session it's in.
fn find(store: &Store, id: &str) -> Option<(Workout, WorkoutExercise)> {
    let workout = store.workout(&store.workout_of(id).ok()?).ok()?;
    let exercise = workout.exercises.iter().find(|e| e.id == id)?.clone();
    Some((workout, exercise))
}

fn sets_of(exercise: &WorkoutExercise) -> Sets {
    Sets {
        title: exercise.name.clone(),
        sets: lf(&exercise.sets),
    }
}

fn exercise_html(
    store: &Store,
    (workout, exercise): (&Workout, &WorkoutExercise),
    typed: &Sets,
    was: &Sets,
    message: &str,
    today: Date,
) -> Html<String> {
    let mut history = String::new();
    for log in store.exercise_history(&exercise.name, 31).unwrap_or_default() {
        if log.workout_id == workout.id {
            continue;
        }
        let _ = write!(
            history,
            r#"<li><strong><a class="title" href="{}">{}</a></strong><p>{}</p></li>"#,
            esc(&workout_href(&log.workout_id)),
            esc(&day(&log.date, today)),
            esc(&labels(&log)),
        );
    }
    if !history.is_empty() {
        history = format!(r#"<h2>Other times</h2><ul class="cards">{history}</ul>"#);
    }
    let body = format!(
        r#"<main>{}<div class="top"><p class="up"><a href="{}">{}Back</a></p>
<form method="post" action="{here}/move" class="fields"><button class="chip" name="to" value="up">Move up</button><button class="chip" name="to" value="down">Move down</button></form></div>
<form method="post" action="{here}" class="edit" data-live="edit"><input type="hidden" name="was" value="{}">
<div class="head"><textarea name="title" rows="1" aria-label="Exercise" required>
{}</textarea></div>
<div class="group"><div class="row"><span class="name">Sets</span><div class="fields"><textarea name="sets" class="notes" rows="5" aria-label="Sets, one a line" autocapitalize="none" spellcheck="false" placeholder="24kg x 10 x 3">
{}</textarea><p class="meta">One a line: <code>24kg x 10 x 3</code>, <code>10 x 3</code> without weight, <code>E 18kg x 10</code> to warm up, <code>5km 25:30</code>. A <code>✓</code> in front means done. Anything else is a note.</p></div></div></div>
<div class="bar"><button>Save</button></div>
</form>
<form method="post" action="{here}/delete" class="delete"><button class="quiet danger">Remove exercise</button></form>{history}</main>"#,
        error(message),
        esc(&workout_href(&workout.id)),
        icon("back"),
        esc(&serde_json::to_string(was).unwrap_or_default()),
        esc(&typed.title),
        esc(&typed.sets),
        here = esc(&exercise_href(&exercise.id)),
    );
    owner_page(store, today, &PLACE, &exercise.name, &body)
}

async fn exercise_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some((workout, exercise)) = find(&store, &id) else {
        return not_found();
    };
    let shown = sets_of(&exercise);
    exercise_html(&store, (&workout, &exercise), &shown, &shown, "", today(&headers)).into_response()
}

async fn save_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<SetsForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some((workout, exercise)) = find(&store, &id) else {
        return not_found();
    };
    let now = sets_of(&exercise);
    let was: Sets = serde_json::from_str(&form.was).unwrap_or_else(|_| now.clone());
    let typed = Sets {
        title: one_line(&form.fields.title),
        sets: lf(&form.fields.sets).trim_end().to_owned(),
    };
    let refuse = |message: &str, was: &Sets| {
        let html = exercise_html(
            &store,
            (&workout, &exercise),
            &typed,
            was,
            message,
            today(&headers),
        );
        (StatusCode::BAD_REQUEST, html).into_response()
    };
    if typed.title.is_empty() {
        return refuse("An exercise needs a name.", &was);
    }
    // Sets logged on the phone meanwhile stay, as in notes.
    let Some(sets) = merge_bodies(&was.sets, &typed.sets, &now.sets) else {
        let message = format!(
            "These sets changed elsewhere while you were editing. They now say:<pre>{}</pre>Saving again replaces that with yours below.",
            esc(&now.sets)
        );
        let seen = Sets {
            sets: now.sets.clone(),
            ..was.clone()
        };
        return refuse(&message, &seen);
    };
    let name = if typed.title == was.title {
        now.title
    } else {
        typed.title.clone()
    };
    if let Err(e) = store.update_exercise(&id, &name, &sets) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&workout_href(&workout.id)).into_response()
}
