//! The tools themselves: what each takes, what it does to the store, and what it says back.
//!
//! Writes change only what was passed. Where a text is replaced as a whole, the answer carries the
//! old one: the agent may have read it before another device changed it.

use not_core::date::Date;
use not_core::{
    ExerciseLog, INBOX, NewTask, NoteSummary, OutlineRow, SetLine, Store, TODAY, Task, Workout,
    WorkoutSummary,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};

use crate::web::task::{self as form, Fields};

/// What went wrong, for the model to read.
type Outcome = Result<Value, String>;

const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 500;
/// In one call, subtasks included.
const MAX_NEW_TASKS: usize = 100;
const PRIORITIES: [&str; 4] = ["none", "low", "medium", "high"];

#[derive(Clone, Copy, PartialEq)]
enum Effect {
    Read,
    Add,
    /// Changes what's there; `true` when doing it twice is the same as once.
    Change(bool),
}

struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    effect: Effect,
    /// Properties and which are required.
    input: fn() -> (Value, &'static [&'static str]),
    run: fn(&Store, Value, Date) -> Outcome,
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "search",
        title: "Search",
        description: "Finds tasks (done ones too), notes and workouts containing every word of the query, in any case.",
        effect: Effect::Read,
        input: || {
            (
                json!({
                    "query": { "type": "string" },
                    "limit": limit("of each kind", 20),
                }),
                &["query"],
            )
        },
        run: search,
    },
    Tool {
        name: "list_task_lists",
        title: "List task lists",
        description: "The lists tasks are seen through: the built-in ones (inbox, today, upcoming, someday, all), the user's smart lists, and their tags, with how many open tasks each has. Lists come in the user's order; hidden ones are those they keep out of sight in the apps, and work like any other.",
        effect: Effect::Read,
        input: || (json!({ "today": today_schema() }), &[]),
        run: list_task_lists,
    },
    Tool {
        name: "list_tasks",
        title: "List tasks",
        description: "The open tasks of one list, in the user's order; a subtask follows its parent, with a greater depth. Tasks that start later only show in upcoming. Notes are left out (has_notes): get_task has them.",
        effect: Effect::Read,
        input: || {
            (
                json!({
                    "list": {
                        "type": "string",
                        "description": "inbox, today, upcoming, someday, all (every open task), a smart list's id, or #tag. Default: today.",
                    },
                    "include_completed": {
                        "type": "boolean",
                        "description": "Also those completed in the last day (or ever, in a smart list of done tasks). Default: false.",
                    },
                    "today": today_schema(),
                    "limit": limit("", DEFAULT_LIMIT),
                }),
                &[],
            )
        },
        run: list_tasks,
    },
    Tool {
        name: "get_task",
        title: "Get a task",
        description: "Everything about one task, with its notes and subtasks.",
        effect: Effect::Read,
        input: || (json!({ "id": id("The task's id") }), &["id"]),
        run: get_task,
    },
    Tool {
        name: "add_task",
        title: "Add a task",
        description: "Adds a task. The title is kept as written: put dates, tags and priority in their own fields.",
        effect: Effect::Add,
        input: || {
            let mut fields = new_task_fields();
            fields.extend(object(json!({
                "subtasks": { "type": "array", "items": { "type": "string" }, "description": "Titles of subtasks to add under it." },
                "today": today_schema(),
            })));
            (Value::Object(fields), &["title"])
        },
        run: add_task,
    },
    Tool {
        name: "add_tasks",
        title: "Add several tasks",
        description: "Adds tasks in one go, in the order given, with subtasks to any depth: for a plan or a list. If one can't be added, none is. Answers with all of them, a subtask after its parent with a greater depth.",
        effect: Effect::Add,
        input: || {
            let mut fields = new_task_fields();
            // In words: not every client follows a schema that contains itself.
            fields.extend(object(json!({
                "subtasks": {
                    "type": "array",
                    "items": { "type": "object" },
                    "description": "Tasks to add under it, with these same fields (and subtasks of their own), but for list and parent_id.",
                },
            })));
            (
                json!({
                    "tasks": {
                        "type": "array",
                        "minItems": 1,
                        "description": format!("At most {MAX_NEW_TASKS}, subtasks included."),
                        "items": {
                            "type": "object",
                            "properties": fields,
                            "required": ["title"],
                            "additionalProperties": false,
                        },
                    },
                    "today": today_schema(),
                }),
                &["tasks"],
            )
        },
        run: add_tasks,
    },
    Tool {
        name: "update_task",
        title: "Update a task",
        description: "Changes the fields passed and leaves the others. null clears start, time, deadline, repeat or notes; parent_id null takes a subtask out to the top level.",
        effect: Effect::Change(true),
        input: || {
            let mut fields = task_fields();
            for clearable in ["start", "time", "deadline", "repeat", "notes"] {
                fields[clearable]["type"] = json!(["string", "null"]);
            }
            fields.extend(object(json!({
                "id": id("The task's id"),
                "add_tags": { "type": "array", "items": { "type": "string" } },
                "remove_tags": { "type": "array", "items": { "type": "string" } },
                "parent_id": { "type": ["string", "null"], "description": "Moves it under this task." },
                "today": today_schema(),
            })));
            (Value::Object(fields), &["id"])
        },
        run: update_task,
    },
    Tool {
        name: "complete_tasks",
        title: "Complete tasks",
        description: "Ticks tasks off, or reopens them. A repeating task moves on to its next date instead of staying done. One with a github link can't be: it follows its issue or review there.",
        effect: Effect::Change(false),
        input: || {
            (
                json!({
                    "ids": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                    "completed": { "type": "boolean", "description": "false reopens them. Default: true." },
                    "today": today_schema(),
                }),
                &["ids"],
            )
        },
        run: complete_tasks,
    },
    Tool {
        name: "list_notes",
        title: "List notes",
        description: "Notes with a short preview, pinned first, and all folders. get_note has the full text.",
        effect: Effect::Read,
        input: || {
            (
                json!({
                    "folder_id": id("Only notes directly in this folder"),
                    "limit": limit("", DEFAULT_LIMIT),
                }),
                &[],
            )
        },
        run: list_notes,
    },
    Tool {
        name: "get_note",
        title: "Get a note",
        description: "A note's full text, in markdown.",
        effect: Effect::Read,
        input: || (json!({ "id": id("The note's id") }), &["id"]),
        run: get_note,
    },
    Tool {
        name: "create_note",
        title: "Create a note",
        description: "Creates a note. Its first line is its title.",
        effect: Effect::Add,
        input: || {
            (
                json!({
                    "body": { "type": "string", "description": "Markdown. “- [ ] ” starts a checklist line." },
                    "folder_id": id("The folder to put it in"),
                }),
                &["body"],
            )
        },
        run: create_note,
    },
    Tool {
        name: "edit_note",
        title: "Edit a note",
        description: "Edits a note: replaces old_text by new_text, adds append at the end on a new line, pins it or moves it. The rest of the text stays, with what was written on other devices meanwhile.",
        effect: Effect::Change(false),
        input: || {
            (
                json!({
                    "id": id("The note's id"),
                    "old_text": {
                        "type": "string",
                        "description": "Text to replace, exactly as in get_note, long enough to be there only once.",
                    },
                    "new_text": { "type": "string", "description": "What takes its place; empty removes it." },
                    "append": { "type": "string" },
                    "pinned": { "type": "boolean" },
                    "folder_id": { "type": ["string", "null"], "description": "Moves it to this folder; null takes it out of its folder." },
                }),
                &["id"],
            )
        },
        run: edit_note,
    },
    Tool {
        name: "list_workouts",
        title: "List workouts",
        description: "Workouts with their exercises' names, latest first. get_workout has the sets.",
        effect: Effect::Read,
        input: || {
            (
                json!({
                    "from": { "type": "string", "description": "First day, YYYY-MM-DD." },
                    "to": { "type": "string", "description": "Last day, YYYY-MM-DD." },
                    "limit": limit("", 20),
                }),
                &[],
            )
        },
        run: list_workouts,
    },
    Tool {
        name: "get_workout",
        title: "Get a workout",
        description: "A workout's exercises and sets, each with the sets of the last time it was done.",
        effect: Effect::Read,
        input: || (json!({ "id": id("The workout's id") }), &["id"]),
        run: get_workout,
    },
    Tool {
        name: "exercise_history",
        title: "Exercise history",
        description: "Every time an exercise was done, latest first: its sets, heaviest weight and volume (weight × reps), without warm-ups. For progress over time.",
        effect: Effect::Read,
        input: || {
            (
                json!({
                    "name": { "type": "string", "description": "The exercise as named in workouts, in any case." },
                    "limit": limit("", 20),
                }),
                &["name"],
            )
        },
        run: exercise_history,
    },
    Tool {
        name: "create_workout",
        title: "Create a workout",
        description: "Creates a workout, to plan one or record one already done.",
        effect: Effect::Add,
        input: || {
            (
                json!({
                    "date": { "type": "string", "description": "YYYY-MM-DD. Default: today." },
                    "title": { "type": "string", "description": "Such as “Push day”. Default: none, or that of repeat_from." },
                    "repeat_from": id("An earlier workout, whose exercises (not sets) it starts with"),
                    "exercises": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": { "name": { "type": "string" }, "sets": sets_schema() },
                            "required": ["name"],
                            "additionalProperties": false,
                        },
                    },
                    "today": today_schema(),
                }),
                &[],
            )
        },
        run: create_workout,
    },
    Tool {
        name: "update_workout",
        title: "Update a workout",
        description: "Changes a workout's date or title.",
        effect: Effect::Change(true),
        input: || {
            (
                json!({
                    "id": id("The workout's id"),
                    "date": { "type": "string", "description": "YYYY-MM-DD." },
                    "title": { "type": "string", "description": "Empty for none." },
                }),
                &["id"],
            )
        },
        run: update_workout,
    },
    Tool {
        name: "add_exercise",
        title: "Add an exercise",
        description: "Adds an exercise at the end of a workout. Use the name it had in earlier workouts, so its history follows.",
        effect: Effect::Add,
        input: || {
            (
                json!({
                    "workout_id": id("The workout's id"),
                    "name": { "type": "string" },
                    "sets": sets_schema(),
                }),
                &["workout_id", "name"],
            )
        },
        run: add_exercise,
    },
    Tool {
        name: "log_sets",
        title: "Log sets",
        description: "Adds sets just done to an exercise, ticked off, after those it has.",
        effect: Effect::Add,
        input: || {
            (
                json!({ "exercise_id": id("The exercise's id, from get_workout"), "sets": sets_schema() }),
                &["exercise_id", "sets"],
            )
        },
        run: log_sets,
    },
    Tool {
        name: "update_exercise",
        title: "Update an exercise",
        description: "Renames an exercise of a workout, replaces all its sets, or ticks it off. To add sets, use log_sets.",
        effect: Effect::Change(true),
        input: || {
            (
                json!({
                    "id": id("The exercise's id, from get_workout"),
                    "name": { "type": "string" },
                    "sets": sets_schema(),
                    "done": { "type": "boolean" },
                }),
                &["id"],
            )
        },
        run: update_exercise,
    },
    Tool {
        name: "delete",
        title: "Delete",
        description: "Moves a task (with its subtasks), note, workout or exercise to the trash. restore brings it back for 30 days.",
        effect: Effect::Change(true),
        input: || {
            (
                json!({
                    "kind": { "type": "string", "enum": ["task", "note", "workout", "exercise"] },
                    "id": { "type": "string" },
                }),
                &["kind", "id"],
            )
        },
        run: delete,
    },
    Tool {
        name: "restore",
        title: "Restore",
        description: "Takes something deleted back out of the trash, by the id it had.",
        effect: Effect::Add,
        input: || (json!({ "id": { "type": "string" } }), &["id"]),
        run: restore,
    },
];

pub fn exists(name: &str) -> bool {
    TOOLS.iter().any(|t| t.name == name)
}

pub fn list() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|tool| {
            let (properties, required) = (tool.input)();
            json!({
                "name": tool.name,
                "title": tool.title,
                "description": tool.description,
                "inputSchema": {
                    "type": "object",
                    "properties": properties,
                    "required": required,
                    "additionalProperties": false,
                },
                "annotations": {
                    "readOnlyHint": tool.effect == Effect::Read,
                    "destructiveHint": matches!(tool.effect, Effect::Change(_)),
                    "idempotentHint": matches!(tool.effect, Effect::Read | Effect::Change(true)),
                    "openWorldHint": false,
                },
            })
        })
        .collect()
}

/// Runs a tool; `utc_today` stands in for the user's date when it isn't passed.
pub fn call(store: &Store, name: &str, arguments: Value, utc_today: Date) -> Outcome {
    let tool = TOOLS
        .iter()
        .find(|t| t.name == name)
        .ok_or_else(|| format!("Unknown tool: {name}"))?;
    (tool.run)(store, arguments, utc_today)
}

// ---- schemas -------------------------------------------------------------------------------------

fn id(what: &str) -> Value {
    json!({ "type": "string", "description": format!("{what}.") })
}

fn limit(what: &str, default: usize) -> Value {
    let what = if what.is_empty() {
        String::new()
    } else {
        format!(" {what}")
    };
    json!({
        "type": "integer", "minimum": 1, "maximum": MAX_LIMIT,
        "description": format!("At most this many{what}. Default: {default}."),
    })
}

fn today_schema() -> Value {
    json!({
        "type": "string",
        "description": "The user's current date, YYYY-MM-DD. Default: the date in UTC, which may be a day off.",
    })
}

fn sets_schema() -> Value {
    json!({
        "type": "string",
        "description": "One line per group of sets: “60kg x 10 x 3” (weight, reps, sets), “60kg x (10 + 8)”, “bw x 12” for bodyweight, “E 20kg x 10” for a warm-up, “5km 28min” for cardio. A note goes after a quote: 60kg x 8 \" felt heavy.",
    })
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// What tasks are made with and changed by.
fn task_fields() -> Map<String, Value> {
    object(json!({
        "title": { "type": "string" },
        "notes": { "type": "string", "description": "Markdown. Replaces the notes there are." },
        "start": { "type": "string", "description": "The day the user plans to do it, YYYY-MM-DD. Hidden from most lists before then." },
        "time": { "type": "string", "description": "HH:MM on the start day, when they're reminded." },
        "deadline": { "type": "string", "description": "The day it must be done by, YYYY-MM-DD." },
        "someday": { "type": "boolean", "description": "Put off without a date; clears start." },
        "repeat": { "type": "string", "description": "In words: “every day”, “every mon”, “every 2 weeks”, “every month”." },
        "priority": { "type": "string", "enum": PRIORITIES },
    }))
}

/// What a new task takes, but for its subtasks.
fn new_task_fields() -> Map<String, Value> {
    let mut fields = task_fields();
    fields.extend(object(json!({
        "tags": { "type": "array", "items": { "type": "string" }, "description": "Without #." },
        "list": {
            "type": "string",
            "description": "The list it should show in, as in list_tasks: it gets that list's tags or day. Default: inbox. Not with parent_id.",
        },
        "parent_id": id("The task to add it under, as a subtask"),
    })));
    fields
}

// ---- arguments -----------------------------------------------------------------------------------

fn read<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments).map_err(|e| format!("Invalid arguments: {e}"))
}

fn say(e: not_core::Error) -> String {
    match e {
        not_core::Error::NotFound(id) => {
            format!("Nothing here has the id {id}: it was deleted, or isn't an id. Look it up again.")
        }
        e => e.to_string(),
    }
}

/// `Some(None)` for a field passed as null, which clears it; `None` for one left out.
fn clearable<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

fn date(text: &str) -> Result<Date, String> {
    Date::parse(text.trim()).map_err(say)
}

fn day(today: Option<&str>, utc_today: Date) -> Result<Date, String> {
    today.map_or(Ok(utc_today), date)
}

fn at_most(limit: Option<usize>, default: usize) -> usize {
    limit.unwrap_or(default).clamp(1, MAX_LIMIT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ById {
    id: String,
}

// ---- answers -------------------------------------------------------------------------------------

/// Drops what's empty or off, which is most of a task: less to read.
fn compact(value: Value) -> Value {
    let mut map = object(value);
    map.retain(|_, v| match v {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        _ => true,
    });
    Value::Object(map)
}

/// Unix millis → `2026-11-08T09:30Z`.
fn timestamp(millis: i64) -> String {
    let minutes = millis.div_euclid(60_000);
    let day = Date::from_ymd(1970, 1, 1)
        .expect("epoch")
        .add_days(minutes.div_euclid(24 * 60));
    let minute = minutes.rem_euclid(24 * 60);
    format!("{day}T{:02}:{:02}Z", minute / 60, minute % 60)
}

fn task_json(task: &Task) -> Map<String, Value> {
    let shown = Fields::of(task);
    object(compact(json!({
        "id": task.id,
        "title": task.title,
        "completed_at": task.completed_at.map(timestamp),
        "start": task.start,
        "time": shown.time,
        "deadline": task.deadline,
        "someday": task.someday,
        "repeat": shown.repeat,
        "priority": PRIORITIES.get(usize::from(task.priority)).filter(|p| **p != "none"),
        "tags": task.tags,
        "parent_id": task.parent_id,
        "github": task.link.as_ref().map(|l| l.url.as_str()),
        "repository": task.repo,
    })))
}

/// For lists: without the notes.
fn task_row(task: &Task, depth: u32) -> Value {
    let mut row = task_json(task);
    if depth > 0 {
        row.insert("depth".into(), depth.into());
    }
    if !task.notes.trim().is_empty() {
        row.insert("has_notes".into(), true.into());
    }
    Value::Object(row)
}

fn whole_task(store: &Store, id: &str) -> Outcome {
    let task = store.task_by_id(id).map_err(say)?;
    let mut rows = Vec::new();
    form::subtask_rows(store, id, 0, task.completed_at.is_some(), &mut rows);
    let mut out = task_json(&task);
    if !task.notes.is_empty() {
        out.insert("notes".into(), task.notes.into());
    }
    if !rows.is_empty() {
        let rows: Vec<Value> = rows.iter().map(|r| task_row(&r.task, r.depth)).collect();
        out.insert("subtasks".into(), rows.into());
    }
    Ok(Value::Object(out))
}

fn note_json(note: &NoteSummary) -> Value {
    compact(json!({
        "id": note.id,
        "title": note.title,
        "preview": note.preview,
        "pinned": note.pinned,
        "folder_id": note.folder_id,
        "updated_at": timestamp(note.updated_at),
    }))
}

fn workout_row(workout: &WorkoutSummary) -> Value {
    compact(json!({
        "id": workout.id,
        "date": workout.date,
        "title": workout.title,
        "exercises": workout.exercise_names,
        "sets": workout.set_count,
    }))
}

fn workout_json(workout: &Workout) -> Value {
    let exercises: Vec<Value> = workout
        .exercises
        .iter()
        .map(|e| {
            compact(json!({
                "id": e.id,
                "name": e.name,
                "done": e.done,
                "sets": e.sets,
                "last_time": e.previous.as_ref().map(|p| json!({ "date": p.date, "sets": p.sets })),
            }))
        })
        .collect();
    let mut out = object(compact(json!({
        "id": workout.id,
        "date": workout.date,
        "title": workout.title,
    })));
    out.insert("exercises".into(), exercises.into());
    Value::Object(out)
}

/// `workout`, with a word about new lines the app doesn't read as sets: it keeps them, but they
/// don't count.
fn with_unread(store: &Store, workout: &str, typed: &[&str]) -> Outcome {
    let mut out = workout_json(&store.workout(workout).map_err(say)?);
    let unread: Vec<String> = typed
        .iter()
        .flat_map(|sets| not_core::parse_sets(sets))
        .filter(|l: &SetLine| !l.parsed)
        .map(|l| l.raw)
        .collect();
    if !unread.is_empty() {
        out["kept_as_plain_text"] = unread.into();
    }
    Ok(out)
}

// ---- everything ----------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    limit: Option<usize>,
}

fn search(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: Search = read(arguments)?;
    let found = store
        .search(&args.query, at_most(args.limit, 20) as u32)
        .map_err(say)?;
    Ok(json!({
        "tasks": found.tasks.iter().map(|t| task_row(t, 0)).collect::<Vec<_>>(),
        "notes": found.notes.iter().map(note_json).collect::<Vec<_>>(),
        "workouts": found.workouts.iter().map(workout_row).collect::<Vec<_>>(),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Task,
    Note,
    Workout,
    Exercise,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    kind: Kind,
    id: String,
}

fn delete(store: &Store, arguments: Value, _: Date) -> Outcome {
    let Delete { kind, id } = read(arguments)?;
    match kind {
        Kind::Task => store.delete(&id),
        // The core deletes folders the same way, with all that's in them: not from here.
        Kind::Note => store
            .note_body(&id)
            .and_then(|_| store.delete_note_or_folder(&id)),
        Kind::Workout => store.delete_workout(&id),
        Kind::Exercise => store.delete_exercise(&id),
    }
    .map_err(say)?;
    Ok(json!({ "deleted": id }))
}

fn restore(store: &Store, arguments: Value, _: Date) -> Outcome {
    let ById { id } = read(arguments)?;
    store.restore_from_trash(&id).map_err(say)?;
    Ok(json!({ "restored": id }))
}

// ---- tasks ---------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OnDay {
    today: Option<String>,
}

fn list_task_lists(store: &Store, arguments: Value, utc_today: Date) -> Outcome {
    let args: OnDay = read(arguments)?;
    let today = day(args.today.as_deref(), utc_today)?;
    let lists: Vec<Value> = store
        .views(today)
        .map_err(say)?
        .iter()
        .map(|v| compact(json!({ "id": v.id, "title": v.title, "filter": v.query, "open": v.open_count, "hidden": v.hidden.then_some(true) })))
        .collect();
    let tags: Vec<Value> = store
        .tags()
        .map_err(say)?
        .iter()
        .map(|t| json!({ "tag": format!("#{}", t.name), "open": t.open_count }))
        .collect();
    Ok(json!({ "today": today.to_string(), "lists": lists, "tags": tags }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListTasks {
    list: Option<String>,
    #[serde(default)]
    include_completed: bool,
    today: Option<String>,
    limit: Option<usize>,
}

fn list_tasks(store: &Store, arguments: Value, utc_today: Date) -> Outcome {
    let args: ListTasks = read(arguments)?;
    let today = day(args.today.as_deref(), utc_today)?;
    let list = args.list.as_deref().unwrap_or(TODAY);
    let outline = store.view_outline(list, today).map_err(say)?;
    let max = at_most(args.limit, DEFAULT_LIMIT);
    let rows = |rows: &[OutlineRow]| {
        rows.iter()
            .take(max)
            .map(|r| task_row(&r.task, r.depth))
            .collect::<Vec<_>>()
    };
    let mut out = json!({ "today": today.to_string(), "tasks": rows(&outline.open) });
    if outline.open.len() > max {
        out["left_out"] = (outline.open.len() - max).into();
    }
    if args.include_completed {
        out["completed"] = rows(&outline.completed).into();
        if outline.completed.len() > max {
            out["completed_left_out"] = (outline.completed.len() - max).into();
        }
    }
    Ok(out)
}

fn get_task(store: &Store, arguments: Value, _: Date) -> Outcome {
    let ById { id } = read(arguments)?;
    whole_task(store, &id)
}

/// The fields a task is made with and changed by, but for its title and notes.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Planned {
    #[serde(deserialize_with = "clearable")]
    start: Option<Option<String>>,
    #[serde(deserialize_with = "clearable")]
    time: Option<Option<String>>,
    #[serde(deserialize_with = "clearable")]
    deadline: Option<Option<String>>,
    #[serde(deserialize_with = "clearable")]
    repeat: Option<Option<String>>,
    someday: Option<bool>,
    priority: Option<String>,
}

impl Planned {
    /// `was` as the web's form would hold it once these are typed in, so both follow one set of rules
    /// (a time alone means today, a day ends Someday, …).
    fn typed_over(&self, was: &Fields) -> Fields {
        let mut typed = was.clone();
        for (field, passed) in [
            (&mut typed.start, &self.start),
            (&mut typed.time, &self.time),
            (&mut typed.deadline, &self.deadline),
            (&mut typed.repeat, &self.repeat),
        ] {
            if let Some(value) = passed {
                *field = value.as_deref().unwrap_or_default().trim().to_owned();
            }
        }
        if let Some(someday) = self.someday {
            typed.someday = if someday { "on".into() } else { String::new() };
        }
        typed
    }

    fn priority(&self) -> Result<Option<u8>, String> {
        let Some(name) = &self.priority else {
            return Ok(None);
        };
        PRIORITIES
            .iter()
            .position(|p| p == name)
            .map(|p| Some(p as u8))
            .ok_or_else(|| {
                format!(
                    "“{name}” isn't a priority. It's one of {}.",
                    PRIORITIES.join(", ")
                )
            })
    }
}

#[derive(Deserialize)]
struct AddTask {
    #[serde(flatten)]
    task: TaskToAdd,
    #[serde(default)]
    subtasks: Vec<String>,
    today: Option<String>,
}

/// A task to add, without its subtasks: each tool takes those its own way.
#[derive(Deserialize)]
struct TaskToAdd {
    title: String,
    #[serde(default)]
    notes: String,
    #[serde(flatten)]
    planned: Planned,
    #[serde(default)]
    tags: Vec<String>,
    list: Option<String>,
    parent_id: Option<String>,
}

impl TaskToAdd {
    /// What it goes into: a list's id or a task's.
    fn target(&self, store: &Store, today: Date) -> Result<String, String> {
        match (&self.parent_id, &self.list) {
            (Some(_), Some(_)) => {
                Err("Pass list or parent_id, not both: a subtask is in its parent's lists.".into())
            }
            (Some(parent), None) => Ok(store.task_by_id(parent).map_err(say)?.id),
            (None, list) => {
                let list = list.as_deref().unwrap_or(INBOX);
                store.view_defaults(list, today).map_err(say)?;
                Ok(list.to_owned())
            }
        }
    }

    fn into_new(self, store: &Store, today: Date) -> Result<NewTask, String> {
        let title = one_line(&self.title);
        if title.is_empty() {
            return Err("A task needs a title.".into());
        }
        let blank = Task {
            id: String::new(),
            parent_id: None,
            title: String::new(),
            notes: String::new(),
            completed_at: None,
            start: None,
            time: None,
            deadline: None,
            someday: false,
            priority: 0,
            repeat: None,
            tags: Vec::new(),
            link: None,
            repo: None,
            issue: None,
        };
        let was = Fields::of(&blank);
        let schedule = form::schedule(store, &blank, &self.planned.typed_over(&was), &was, today)?;
        Ok(NewTask {
            title,
            notes: self.notes,
            schedule: schedule.unwrap_or_default(),
            priority: self.planned.priority()?.unwrap_or(0),
            tags: self.tags,
            repo: None,
            subtasks: Vec::new(),
        })
    }
}

/// `deny_unknown_fields` doesn't work with `flatten`, and a misspelt field that does nothing would
/// pass for done.
fn known(arguments: &Value, tool: &str) -> Result<(), String> {
    let Some(tool) = TOOLS.iter().find(|t| t.name == tool) else {
        return Ok(());
    };
    only(arguments, |field| (tool.input)().0.get(field).is_some())
}

fn only(arguments: &Value, takes: impl Fn(&str) -> bool) -> Result<(), String> {
    let unknown = arguments.as_object().and_then(|a| a.keys().find(|k| !takes(k)));
    match unknown {
        Some(field) => Err(format!("Invalid arguments: unknown field `{field}`")),
        None => Ok(()),
    }
}

fn add_task(store: &Store, arguments: Value, utc_today: Date) -> Outcome {
    known(&arguments, "add_task")?;
    let args: AddTask = read(arguments)?;
    let today = day(args.today.as_deref(), utc_today)?;
    let target = args.task.target(store, today)?;
    let mut task = args.task.into_new(store, today)?;
    if args.subtasks.iter().any(|s| s.trim().is_empty()) {
        return Err("A subtask needs a title.".into());
    }
    task.subtasks = args
        .subtasks
        .iter()
        .map(|title| NewTask {
            title: one_line(title),
            ..NewTask::default()
        })
        .collect();
    let ids = store.add_tasks(&[(target, task)], today).map_err(say)?;
    whole_task(store, &ids[0])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddTasks {
    tasks: Vec<Value>,
    today: Option<String>,
}

fn add_tasks(store: &Store, arguments: Value, utc_today: Date) -> Outcome {
    let args: AddTasks = read(arguments)?;
    let today = day(args.today.as_deref(), utc_today)?;
    if args.tasks.is_empty() {
        return Err("There are no tasks to add.".into());
    }
    let count: usize = args.tasks.iter().map(count_tasks).sum();
    if count > MAX_NEW_TASKS {
        return Err(format!(
            "That's {count} tasks with their subtasks. Add at most {MAX_NEW_TASKS} in one call; none was added."
        ));
    }
    let mut tasks = Vec::new();
    for (i, value) in args.tasks.into_iter().enumerate() {
        let (target, task) = planned_task(store, value, &format!("tasks[{i}]"), true, today)?;
        tasks.push((target.unwrap_or_else(|| INBOX.to_owned()), task));
    }
    let mut rows = Vec::new();
    for id in store.add_tasks(&tasks, today).map_err(say)? {
        rows.push(task_row(&store.task_by_id(&id).map_err(say)?, 0));
        let mut below = Vec::new();
        form::subtask_rows(store, &id, 1, false, &mut below);
        rows.extend(below.iter().map(|r| task_row(&r.task, r.depth)));
    }
    Ok(json!({ "today": today.to_string(), "tasks": rows }))
}

fn count_tasks(task: &Value) -> usize {
    let below = task.get("subtasks").and_then(Value::as_array);
    1 + below.map_or(0, |b| b.iter().map(count_tasks).sum())
}

/// The task `value` describes, with all below it, and what it goes into if it's a `top` one. Says
/// which task is refused by its place in the arguments, `at`.
fn planned_task(
    store: &Store,
    mut value: Value,
    at: &str,
    top: bool,
    today: Date,
) -> Result<(Option<String>, NewTask), String> {
    let refused = |why: String| format!("{at}: {why} Nothing was added.");
    let below = match value.as_object_mut().and_then(|v| v.remove("subtasks")) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(below)) => below,
        Some(_) => return Err(refused("subtasks must be an array of tasks.".into())),
    };
    let fields = new_task_fields();
    let placed = |field: &str| field == "list" || field == "parent_id";
    only(&value, |f| fields.contains_key(f) && (top || !placed(f))).map_err(|e| refused(e + "."))?;
    let task: TaskToAdd = read(value).map_err(|e| refused(e + "."))?;
    let target = top
        .then(|| task.target(store, today))
        .transpose()
        .map_err(refused)?;
    let mut task = task.into_new(store, today).map_err(refused)?;
    for (i, value) in below.into_iter().enumerate() {
        let (_, subtask) = planned_task(store, value, &format!("{at}.subtasks[{i}]"), false, today)?;
        task.subtasks.push(subtask);
    }
    Ok((target, task))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Deserialize)]
struct UpdateTask {
    id: String,
    title: Option<String>,
    #[serde(default, deserialize_with = "clearable")]
    notes: Option<Option<String>>,
    #[serde(flatten)]
    planned: Planned,
    #[serde(default)]
    add_tags: Vec<String>,
    #[serde(default)]
    remove_tags: Vec<String>,
    #[serde(default, deserialize_with = "clearable")]
    parent_id: Option<Option<String>>,
    today: Option<String>,
}

fn update_task(store: &Store, arguments: Value, utc_today: Date) -> Outcome {
    known(&arguments, "update_task")?;
    let args: UpdateTask = read(arguments)?;
    let id = args.id.as_str();
    let today = day(args.today.as_deref(), utc_today)?;
    let task = store.task_by_id(id).map_err(say)?;
    let was = Fields::of(&task);
    let schedule = form::schedule(store, &task, &args.planned.typed_over(&was), &was, today)?;
    let priority = args.planned.priority()?;
    let title = args.title.as_deref().map(one_line);
    if title.as_deref() == Some("") {
        return Err("A task needs a title.".into());
    }
    let retitled = title.as_ref().is_some_and(|t| *t != task.title);
    if task.link.is_some() && (retitled || schedule.is_some_and(|s| s.repeat.is_some())) {
        return Err(say(not_core::Error::Linked));
    }
    let tags = |names: &[String]| {
        names
            .iter()
            .map(|t| not_core::normalize_tag(t))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
    };

    let mut replaced = None;
    (|| -> not_core::Result<()> {
        // First, as the only one that can still be refused (a task under itself).
        match &args.parent_id {
            Some(Some(parent)) if task.parent_id.as_ref() != Some(parent) => {
                store.move_task_before(id, Some(parent), None)?;
            }
            // Level by level, so it keeps the tags it had through each parent.
            Some(None) => while store.outdent_task(id)? {},
            _ => {}
        }
        if let Some(title) = title.filter(|t| *t != task.title) {
            store.rename(id, &title)?;
        }
        if let Some(schedule) = &schedule {
            store.set_schedule(id, schedule)?;
        }
        if let Some(priority) = priority.filter(|p| *p != task.priority) {
            store.set_priority(id, priority)?;
        }
        let ids = [id.to_owned()];
        for tag in tags(&args.add_tags) {
            store.set_tag_all(&ids, &tag, true)?;
        }
        for tag in tags(&args.remove_tags) {
            store.set_tag_all(&ids, &tag, false)?;
        }
        if let Some(notes) = args.notes.map(Option::unwrap_or_default)
            && notes != task.notes
        {
            store.set_notes(id, &notes)?;
            replaced = Some(task.notes).filter(|n| !n.trim().is_empty());
        }
        Ok(())
    })()
    .map_err(say)?;
    let mut out = whole_task(store, id)?;
    if let Some(notes) = replaced {
        out["replaced_notes"] = notes.into();
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompleteTasks {
    ids: Vec<String>,
    completed: Option<bool>,
    today: Option<String>,
}

fn complete_tasks(store: &Store, arguments: Value, utc_today: Date) -> Outcome {
    let args: CompleteTasks = read(arguments)?;
    let today = day(args.today.as_deref(), utc_today)?;
    for id in &args.ids {
        if store.task_by_id(id).map_err(say)?.link.is_some() {
            return Err(format!(
                "{id}: {} Nothing was changed.",
                say(not_core::Error::Linked) + "."
            ));
        }
    }
    store
        .set_completed_all(&args.ids, args.completed.unwrap_or(true), today)
        .map_err(say)?;
    let tasks = args
        .ids
        .iter()
        .map(|id| store.task_by_id(id).map(|t| task_row(&t, 0)).map_err(say))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "tasks": tasks }))
}

// ---- notes ---------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListNotes {
    folder_id: Option<String>,
    limit: Option<usize>,
}

fn list_notes(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: ListNotes = read(arguments)?;
    let folders = store.folders().map_err(say)?;
    if let Some(folder) = &args.folder_id
        && !folders.iter().any(|f| f.id == *folder)
    {
        return Err(say(not_core::Error::NotFound(folder.clone())));
    }
    let notes = store.notes(args.folder_id.as_deref()).map_err(say)?;
    let max = at_most(args.limit, DEFAULT_LIMIT);
    let mut out = json!({
        "folders": folders
            .iter()
            .map(|f| compact(json!({ "id": f.id, "title": f.title, "parent_id": f.parent_id, "notes": f.note_count })))
            .collect::<Vec<_>>(),
        "notes": notes.iter().take(max).map(note_json).collect::<Vec<_>>(),
    });
    if notes.len() > max {
        out["left_out"] = (notes.len() - max).into();
    }
    Ok(out)
}

fn whole_note(store: &Store, id: &str) -> Outcome {
    let body = store.note_body(id).map_err(say)?;
    let note = store
        .notes(None)
        .map_err(say)?
        .into_iter()
        .find(|n| n.id == id)
        .ok_or_else(|| say(not_core::Error::NotFound(id.to_owned())))?;
    let mut out = object(note_json(&note));
    out.remove("preview");
    out.insert("body".into(), body.into());
    Ok(Value::Object(out))
}

fn get_note(store: &Store, arguments: Value, _: Date) -> Outcome {
    let ById { id } = read(arguments)?;
    whole_note(store, &id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateNote {
    body: String,
    folder_id: Option<String>,
}

fn create_note(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: CreateNote = read(arguments)?;
    if args.body.trim().is_empty() {
        return Err("A note needs some text.".into());
    }
    let id = store
        .create_note(args.folder_id.as_deref(), &args.body)
        .map_err(say)?;
    whole_note(store, &id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditNote {
    id: String,
    old_text: Option<String>,
    new_text: Option<String>,
    append: Option<String>,
    pinned: Option<bool>,
    #[serde(default, deserialize_with = "clearable")]
    folder_id: Option<Option<String>>,
}

fn edit_note(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: EditNote = read(arguments)?;
    let id = args.id.as_str();
    // A note of an earlier version is brought up to date first, as when an app opens it.
    let was = store.open_note(id).map_err(say)?;
    let mut body = was.clone();
    match (&args.old_text, &args.new_text) {
        (None, None) => {}
        (Some(old), Some(new)) if !old.is_empty() => match body.matches(old.as_str()).count() {
            1 => body = body.replacen(old.as_str(), new, 1),
            0 => {
                return Err(
                    "old_text isn't in the note: it may have changed. Read it again with get_note.".into(),
                );
            }
            n => {
                return Err(format!(
                    "old_text is in the note {n} times. Pass more of the text around it."
                ));
            }
        },
        _ => return Err("Replacing takes both old_text and new_text. To add text, use append.".into()),
    }
    if let Some(more) = args.append.as_deref().filter(|m| !m.is_empty()) {
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        body.push_str(more);
    }
    if body.trim().is_empty() && !was.trim().is_empty() {
        return Err("That would leave the note empty. Use delete, which can be undone.".into());
    }
    if let Some(folder) = &args.folder_id {
        store.move_note(id, folder.as_deref()).map_err(say)?;
    }
    if body != was {
        store.set_note_body(id, &body).map_err(say)?;
    }
    if let Some(pinned) = args.pinned {
        store.set_note_pinned(id, pinned).map_err(say)?;
    }
    whole_note(store, id)
}

// ---- workouts ------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListWorkouts {
    from: Option<String>,
    to: Option<String>,
    limit: Option<usize>,
}

fn list_workouts(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: ListWorkouts = read(arguments)?;
    let bound = |text: &Option<String>| text.as_deref().map(date).transpose();
    let (from, to) = (bound(&args.from)?, bound(&args.to)?);
    let mut workouts = store.workouts().map_err(say)?;
    workouts.retain(|w| {
        Date::parse(&w.date).is_ok_and(|d| from.is_none_or(|f| d >= f) && to.is_none_or(|t| d <= t))
    });
    let max = at_most(args.limit, 20);
    let mut out = json!({ "workouts": workouts.iter().take(max).map(workout_row).collect::<Vec<_>>() });
    if workouts.len() > max {
        out["left_out"] = (workouts.len() - max).into();
    }
    Ok(out)
}

fn get_workout(store: &Store, arguments: Value, _: Date) -> Outcome {
    let ById { id } = read(arguments)?;
    Ok(workout_json(&store.workout(&id).map_err(say)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    name: String,
    limit: Option<usize>,
}

fn exercise_history(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: History = read(arguments)?;
    let logs = store
        .exercise_history(&args.name, at_most(args.limit, 20) as u32)
        .map_err(say)?;
    if logs.is_empty() {
        let names = store.exercise_names().map_err(say)?;
        return Err(format!(
            "No sets of “{}” yet. Exercises there are: {}.",
            args.name,
            names.join(", ")
        ));
    }
    let row = |log: &ExerciseLog| {
        let mut row = object(compact(json!({
            "date": log.date,
            "workout_id": log.workout_id,
            "sets": log.sets,
            "top_weight": log.top_weight,
        })));
        for (name, value) in [("volume", log.volume), ("distance_m", log.distance)] {
            if value > 0.0 {
                row.insert(name.into(), value.into());
            }
        }
        if log.duration > 0 {
            row.insert("duration_s".into(), log.duration.into());
        }
        Value::Object(row)
    };
    Ok(json!({ "sessions": logs.iter().map(row).collect::<Vec<_>>() }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewExercise {
    name: String,
    #[serde(default)]
    sets: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateWorkout {
    date: Option<String>,
    title: Option<String>,
    repeat_from: Option<String>,
    #[serde(default)]
    exercises: Vec<NewExercise>,
    today: Option<String>,
}

fn create_workout(store: &Store, arguments: Value, utc_today: Date) -> Outcome {
    let args: CreateWorkout = read(arguments)?;
    let today = day(args.today.as_deref(), utc_today)?;
    let date = args.date.as_deref().map_or(Ok(today), date)?.to_string();
    if args.exercises.iter().any(|e| e.name.trim().is_empty()) {
        return Err("An exercise needs a name.".into());
    }
    let id = match &args.repeat_from {
        Some(from) => {
            let id = store.repeat_workout(from, &date).map_err(say)?;
            if let Some(title) = &args.title {
                store.update_workout(&id, &date, title).map_err(say)?;
            }
            id
        }
        None => store
            .create_workout(&date, args.title.as_deref().unwrap_or_default())
            .map_err(say)?,
    };
    for e in &args.exercises {
        store
            .add_exercise(&id, &one_line(&e.name), &e.sets)
            .map_err(say)?;
    }
    let typed: Vec<&str> = args.exercises.iter().map(|e| e.sets.as_str()).collect();
    with_unread(store, &id, &typed)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateWorkout {
    id: String,
    date: Option<String>,
    title: Option<String>,
}

fn update_workout(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: UpdateWorkout = read(arguments)?;
    let now = store.workout(&args.id).map_err(say)?;
    store
        .update_workout(
            &args.id,
            args.date.as_deref().unwrap_or(&now.date),
            args.title.as_deref().unwrap_or(&now.title),
        )
        .map_err(say)?;
    get_workout(
        store,
        json!({ "id": args.id }),
        Date::from_ymd(1970, 1, 1).expect("epoch"),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddExercise {
    workout_id: String,
    name: String,
    #[serde(default)]
    sets: String,
}

fn add_exercise(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: AddExercise = read(arguments)?;
    store
        .add_exercise(&args.workout_id, &one_line(&args.name), &args.sets)
        .map_err(say)?;
    with_unread(store, &args.workout_id, &[&args.sets])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LogSets {
    exercise_id: String,
    sets: String,
}

fn log_sets(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: LogSets = read(arguments)?;
    let workout = store.workout_of(&args.exercise_id).map_err(say)?;
    if args.sets.trim().is_empty() {
        return Err("There are no sets to log.".into());
    }
    store.log_sets(&args.exercise_id, &args.sets).map_err(say)?;
    with_unread(store, &workout, &[&args.sets])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateExercise {
    id: String,
    name: Option<String>,
    sets: Option<String>,
    done: Option<bool>,
}

fn update_exercise(store: &Store, arguments: Value, _: Date) -> Outcome {
    let args: UpdateExercise = read(arguments)?;
    let workout = store.workout_of(&args.id).map_err(say)?;
    let now = store
        .workout(&workout)
        .map_err(say)?
        .exercises
        .into_iter()
        .find(|e| e.id == args.id)
        .ok_or_else(|| say(not_core::Error::NotFound(args.id.clone())))?;
    let name = args.name.as_deref().map_or(now.name, one_line);
    let sets = args.sets.as_deref().unwrap_or(&now.sets).trim_end();
    store.update_exercise(&args.id, &name, sets).map_err(say)?;
    if let Some(done) = args.done {
        store.set_exercise_done(&args.id, done).map_err(say)?;
    }
    let mut out = with_unread(store, &workout, &[args.sets.as_deref().unwrap_or_default()])?;
    if sets != now.sets.trim_end() && !now.sets.trim().is_empty() {
        out["replaced_sets"] = now.sets.into();
    }
    Ok(out)
}
