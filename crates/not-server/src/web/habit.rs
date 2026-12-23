//! Habits: the list to check in and switch from, and the form that makes or edits one. Timed habits
//! (ADR 0015) can also be said to have switched a while ago.

use super::*;
use not_core::{Clock, EVERY_DAY, HabitSummary, Period, Repeat, Store, TimedRule, TimedState};
use serde::Serialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/habits", get(habits_page))
        .route("/habits/new", get(new_page).post(create_habit))
        .route("/h/{habit}", get(habit_page).post(save_habit))
        .route("/h/{habit}/toggle", post(toggle_habit))
        .route("/h/{habit}/switch", post(switch_habit))
        .route("/h/{habit}/hold", post(hold_habit))
        .route("/h/{habit}/delete", post(delete_habit))
        .route("/h/{habit}/restore", post(restore_habit))
}

const PLACE: Place = Place {
    section: "habits",
    list: None,
    search: None,
};
const MINUTE: i64 = 60_000;

/// Now, where the visitor is.
fn clock(headers: &HeaderMap) -> Clock {
    Clock {
        now_ms: crate::now_millis(),
        offset_minutes: -utc_offset_min(headers) as i32,
    }
}

fn find(store: &Store, id: &str, headers: &HeaderMap) -> Option<HabitSummary> {
    store
        .habits_at(&today(headers).to_string(), clock(headers))
        .ok()?
        .into_iter()
        .find(|h| h.habit.id == id)
}

/// A habit found by a search.
pub(super) fn hit(h: &not_core::HabitHit) -> super::Hit {
    super::Hit {
        href: habit_href(&h.id),
        title: h.title.clone(),
        when: String::new(),
        meta: String::new(),
    }
}

fn habit_href(id: &str) -> String {
    format!("/h/{}", urlencode(id))
}

// ---- the list ------------------------------------------------------------------------------------

async fn habits_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(after): Query<AfterDelete>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let (today, clock) = (today(&headers), clock(&headers));
    let habits = match store.habits_at(&today.to_string(), clock) {
        Ok(habits) => habits,
        Err(e) => return core_error(e),
    };
    let undo = after
        .deleted
        .map_or_else(String::new, |id| deleted_banner(&store, &id, "/habits"));
    let left = habits.iter().filter(|h| h.due && !h.done).count();
    let mut body = format!(
        r#"<main data-live="main">{undo}<div class="top"><h1>Habits</h1><a class="button" href="/habits/new" aria-keyshortcuts="n">{}New habit</a></div>"#,
        icon("plus")
    );
    if habits.is_empty() {
        body.push_str(&empty(
            "habits",
            "No habits yet",
            "Make one, then check it off each day to build a streak.",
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
            body.push_str(&habit_row(&store, h, today, clock));
        }
        body.push_str("</ul>");
    }
    body.push_str("</main>");
    owner_page(&store, today, &PLACE, "Habits", &body).into_response()
}

/// A habit: a button to check in (or switch, for a timed one), how far along the period is, the
/// streak, and the last seven days as dots.
fn habit_row(store: &Store, h: &HabitSummary, today: Date, clock: Clock) -> String {
    let habit = &h.habit;
    let mut meta = Vec::new();
    let check = if let (Some(rule), Some(timed)) = (&habit.timed, &h.timed) {
        meta.push(if h.on_hold {
            "On hold".to_owned()
        } else {
            status(rule, timed, habit.goal, clock)
        });
        let label = switch_label(rule, timed);
        format!(
            r#"<form method="post" action="{}/switch" data-quick><input type="hidden" name="back" value="/habits"><input type="hidden" name="on" value="{}"><input type="hidden" name="ago" value="0"><button class="switch{}" aria-label="{label} {}">{}</button></form>"#,
            esc(&habit_href(&habit.id)),
            if timed.on { "" } else { "on" },
            if timed.on { " on" } else { "" },
            esc(&habit.title),
            icon(switch_icon(label)),
        )
    } else {
        // Where a tap takes it, for the script to show at once (see `Store::toggle_habit`).
        let after = match habit.period {
            Period::Day if h.count >= habit.goal => h.count - 1,
            Period::Week | Period::Month if h.count > 0 => h.progress - 1,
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
        if h.on_hold {
            meta.push("On hold".to_owned());
        } else if !h.due && !h.done {
            meta.push("Not due".to_owned());
        }
        format!(
            r#"<form method="post" action="{}/toggle" data-quick><button class="check{}" data-next="{}" style="--p:{}%" aria-label="{} {}"></button></form>"#,
            esc(&habit_href(&habit.id)),
            if h.done {
                " on"
            } else if h.progress > 0 {
                " part"
            } else {
                ""
            },
            after * 100 / habit.goal.max(1),
            h.progress.min(habit.goal) * 100 / habit.goal.max(1),
            if h.count > 0 && after < h.progress {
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
    // With an allowance, a good day is one tracked and kept within it, not one with time off.
    let kept: Option<Vec<String>> = habit.timed.filter(|r| r.at_most_off).map(|_| {
        store
            .habit_days_at(
                &habit.id,
                &today.add_days(-6).to_string(),
                &today.to_string(),
                clock,
            )
            .unwrap_or_default()
            .into_iter()
            .filter(|d| d.count <= habit.goal)
            .map(|d| d.date)
            .collect()
    });
    let week: String = h
        .week
        .iter()
        .enumerate()
        .map(|(i, &n)| {
            let day = today.add_days(i as i64 + 1 - h.week.len() as i64);
            let on = kept
                .as_ref()
                .map_or(n > 0, |kept| kept.contains(&day.to_string()));
            format!(
                r#"<span>{}<i{}></i></span>"#,
                ["M", "T", "W", "T", "F", "S", "S"][day.weekday() as usize],
                if on { r#" class="on""# } else { "" }
            )
        })
        .collect();
    format!(
        r#"<li class="{}">{check}<div><a class="title" href="{}">{}</a><span class="meta">{}</span></div><div class="week" aria-hidden="true">{week}</div></li>"#,
        if h.done { "met" } else { "" },
        esc(&habit_href(&habit.id)),
        esc(&habit.title),
        esc(&meta.join(" · ")),
    )
}

/// "Daily", or the days it's for: "Mon, Wed, Fri".
fn cadence(days: u8) -> String {
    match days {
        EVERY_DAY => "Daily".to_owned(),
        days => Repeat::weekly_on(days)
            .label()
            .trim_start_matches("Every ")
            .to_owned(),
    }
}

async fn toggle_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Timed ones say which way they switch, so a page left open can't flip them back.
    if find(&store, &id, &headers).is_none_or(|h| h.timed.is_some()) {
        return not_found();
    }
    if let Err(e) = store.toggle_habit(&id, &today(&headers).to_string()) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to("/habits").into_response()
}

// ---- timed habits, in the apps' words ------------------------------------------------------------

/// "45m", "1h 05m", "22h": whole minutes, rounded down.
fn duration(ms: i64) -> String {
    let minutes = ms.max(0) / MINUTE;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m:02}m"),
    }
}

/// What it's called when on (or off): Paused when it's normally on, Stopped otherwise.
fn state_name(rule: &TimedRule, on: bool) -> &'static str {
    match (rule.usual_on, on) {
        (true, true) => "On",
        (true, false) => "Paused",
        (false, true) => "Running",
        (false, false) => "Stopped",
    }
}

/// The button that switches it.
fn switch_label(rule: &TimedRule, timed: &TimedState) -> &'static str {
    match (rule.usual_on, timed.on) {
        (true, true) => "Pause",
        (false, true) => "Stop",
        (true, false) if timed.since.is_some() => "Resume",
        _ => "Start",
    }
}

fn switch_icon(label: &str) -> &'static str {
    match label {
        "Pause" => "pause",
        "Stop" => "stop",
        _ => "start",
    }
}

/// "Paused 25m · 1h 35m left", "Running 12m · 18m to go", "Not started".
fn status(rule: &TimedRule, timed: &TimedState, goal: u32, clock: Clock) -> String {
    let Some(since) = timed.since else {
        return "Not started".to_owned();
    };
    let mut head = state_name(rule, timed.on).to_owned();
    if timed.on != rule.usual_on {
        let stretch = clock.now_ms - since;
        head = match stretch {
            ms if ms < MINUTE => format!("{head} just now"),
            ms => format!("{head} {}", duration(ms)),
        };
    }
    let goal = i64::from(goal) * MINUTE;
    let tail = if rule.at_most_off {
        match goal - timed.off_ms {
            left if left >= 0 => format!("{} left", duration(left)),
            left => format!("{} over", duration(-left)),
        }
    } else if timed.on_ms >= goal {
        format!("{} today ✓", duration(timed.on_ms))
    } else {
        format!("{} to go", duration(goal - timed.on_ms))
    };
    format!("{head} · {tail}")
}

#[derive(Deserialize)]
struct SwitchForm {
    /// "on", or empty for off: what it is from then, so sending it twice changes nothing.
    #[serde(default)]
    on: String,
    /// Minutes ago, 0 for now; empty to go by `at`.
    #[serde(default)]
    ago: String,
    /// `HH:MM`: the last time the visitor's clock said so.
    #[serde(default)]
    at: String,
    #[serde(default)]
    back: String,
}

async fn switch_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<SwitchForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some(timed) = find(&store, &id, &headers).and_then(|h| h.timed) else {
        return not_found();
    };
    let clock = clock(&headers);
    let now = clock.now_ms;
    let from = if form.ago.is_empty() {
        super::task::minutes(&form.at).map(|minutes| {
            let at = clock.day_start(today(&headers)) + i64::from(minutes) * MINUTE;
            // Not yet today: it was yesterday.
            if at > now { at - 24 * 60 * MINUTE } else { at }
        })
    } else {
        form.ago
            .parse::<i64>()
            .ok()
            .filter(|ago| (0..=24 * 60).contains(ago))
            .map(|ago| now - ago * MINUTE)
    };
    let back = safe_back(&form.back, "/habits");
    let Some(from) = from else {
        // No time picked: nothing to say.
        return Redirect::to(back).into_response();
    };
    let on = !form.on.is_empty();
    let changed = match timed.since {
        // It's been so for longer than that: what came before was the other state.
        Some(since) if timed.on == on && since < from => {
            if form.ago == "0" {
                Ok(())
            } else {
                store.set_habit_state(&id, !on, since, Some(from), now)
            }
        }
        _ => store.set_habit_state(&id, on, from, None, now),
    };
    if let Err(e) = changed {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(back).into_response()
}

/// Where a timed habit stands, a button to switch it now, and ways to say it was a while ago.
fn now_section(h: &HabitSummary, rule: &TimedRule, timed: &TimedState, clock: Clock) -> String {
    let action = format!("{}/switch", esc(&habit_href(&h.habit.id)));
    let back = format!(
        r#"<input type="hidden" name="back" value="{}">"#,
        esc(&habit_href(&h.habit.id))
    );
    let label = switch_label(rule, timed);
    let states: String = [true, false]
        .map(|on| {
            format!(
                r#"<label class="chip"><input type="radio" name="on" value="{}"{}>{}</label>"#,
                if on { "on" } else { "" },
                // Most often: it was just switched, and nobody said so.
                if on != timed.on { " checked" } else { "" },
                state_name(rule, on)
            )
        })
        .concat();
    let ago: String = [5, 15, 30, 60]
        .map(|m| {
            let label = if m == 60 {
                "1 hour".to_owned()
            } else {
                format!("{m} min")
            };
            format!(r#"<button class="chip" name="ago" value="{m}">{label}</button>"#)
        })
        .concat();
    let since = timed.since.map_or_else(String::new, |since| {
        let local = since + i64::from(clock.offset_minutes) * MINUTE;
        let day = Date::from_ymd(1970, 1, 1)
            .expect("epoch")
            .add_days(local.div_euclid(24 * 60 * MINUTE));
        let minute = local.rem_euclid(24 * 60 * MINUTE) / MINUTE;
        let now = clock.now_ms + i64::from(clock.offset_minutes) * MINUTE;
        let today = Date::from_ymd(1970, 1, 1)
            .expect("epoch")
            .add_days(now.div_euclid(24 * 60 * MINUTE));
        format!(
            r#"<span class="meta">{} since {}</span>"#,
            state_name(rule, timed.on),
            esc(&if day == today {
                format!("{}:{:02}", minute / 60, minute % 60)
            } else {
                not_core::due_label(day, Some(minute as u32), today)
            })
        )
    });
    // The time comes first: Enter in it presses the form's first button.
    format!(
        r#"<section class="group now" data-live="now"><div class="row"><div class="where"><strong>{status}</strong>{since}</div>
<form method="post" action="{action}" data-quick>{back}<input type="hidden" name="on" value="{to}"><input type="hidden" name="ago" value="0"><button>{icon}{label}</button></form></div>
<form method="post" action="{action}" data-quick class="row since">{back}<span class="name">Switched earlier?</span><div class="fields">{states}</div>
<span class="name">Since</span><div class="fields"><input type="time" name="at" aria-label="Since what time"><button class="chip">Set</button></div>
<span class="name">Or</span><div class="fields">{ago}<span class="unit">ago</span></div></form></section>"#,
        status = esc(&status(rule, timed, h.habit.goal, clock)),
        to = if timed.on { "" } else { "on" },
        icon = icon(switch_icon(label)),
    )
}

// ---- making and editing --------------------------------------------------------------------------

/// What the form holds, as typed; a count habit's page leaves the timed fields empty, and the
/// other way round.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Fields {
    title: String,
    /// Check-ins per `period` ("day", "week" or "month").
    goal: String,
    period: String,
    /// A timed goal: `hours` and `minutes`, on or ("off") at most off.
    aim: String,
    hours: String,
    minutes: String,
    /// "on" or "off".
    usual: String,
    nudge: String,
    /// `HH:MM` to remind about it at; empty for never.
    remind: String,
    /// "on" when ticked.
    mon: String,
    tue: String,
    wed: String,
    thu: String,
    fri: String,
    sat: String,
    sun: String,
}

/// What the fields say, once they make sense.
enum Definition {
    Count { goal: u32, days: u8, period: Period },
    Timed { minutes: u32, days: u8, rule: TimedRule },
}

const DAY_NAMES: [(&str, &str); 7] = [
    ("mon", "Mon"),
    ("tue", "Tue"),
    ("wed", "Wed"),
    ("thu", "Thu"),
    ("fri", "Fri"),
    ("sat", "Sat"),
    ("sun", "Sun"),
];

impl Fields {
    fn new(timed: bool) -> Self {
        let rule = timed.then_some(TimedRule {
            at_most_off: false,
            usual_on: false,
            nudge_minutes: 0,
        });
        Self::from_parts("", if timed { 60 } else { 1 }, EVERY_DAY, Period::Day, rule)
    }

    fn of(habit: &not_core::Habit) -> Self {
        Fields {
            remind: habit
                .remind_at
                .map_or_else(String::new, |m| format!("{:02}:{:02}", m / 60, m % 60)),
            ..Self::from_parts(&habit.title, habit.goal, habit.days, habit.period, habit.timed)
        }
    }

    fn from_parts(title: &str, goal: u32, days: u8, period: Period, timed: Option<TimedRule>) -> Self {
        let mut fields = Fields {
            title: title.to_owned(),
            ..Fields::default()
        };
        for (i, day) in fields.days_mut().into_iter().enumerate() {
            if days & (1 << i) != 0 {
                *day = "on".to_owned();
            }
        }
        if let Some(rule) = timed {
            fields.aim = if rule.at_most_off { "off" } else { "on" }.to_owned();
            fields.hours = (goal / 60).to_string();
            fields.minutes = (goal % 60).to_string();
            fields.usual = if rule.usual_on { "on" } else { "off" }.to_owned();
            fields.nudge = match rule.nudge_minutes {
                0 => String::new(),
                n => n.to_string(),
            };
        } else {
            fields.goal = goal.to_string();
            fields.period = match period {
                Period::Day => "day",
                Period::Week => "week",
                Period::Month => "month",
            }
            .to_owned();
        }
        fields
    }

    fn days_mut(&mut self) -> [&mut String; 7] {
        [
            &mut self.mon,
            &mut self.tue,
            &mut self.wed,
            &mut self.thu,
            &mut self.fri,
            &mut self.sat,
            &mut self.sun,
        ]
    }

    fn days(&self) -> [&String; 7] {
        [
            &self.mon, &self.tue, &self.wed, &self.thu, &self.fri, &self.sat, &self.sun,
        ]
    }

    /// `now`, with what was changed here (these fields, from `was`) changed in it.
    fn edits(&self, was: &Self, now: &Self) -> Self {
        let map = |fields: &Self| serde_json::to_value(fields).unwrap_or_default();
        let (typed, was, mut next) = (map(self), map(was), map(now));
        if let (Some(typed), Some(next)) = (typed.as_object(), next.as_object_mut()) {
            for (name, value) in typed {
                if was.get(name) != Some(value) {
                    next.insert(name.clone(), value.clone());
                }
            }
        }
        serde_json::from_value(next).unwrap_or_else(|_| self.clone())
    }

    fn remind_at(&self) -> Option<u32> {
        super::task::minutes(&self.remind)
    }

    fn read(&self, timed: bool) -> Result<Definition, String> {
        if self.title.trim().is_empty() {
            return Err("A habit needs a name.".to_owned());
        }
        // Left empty means none.
        let number = |text: &str, max: u32| match text.trim() {
            "" => Ok(0),
            text => text
                .parse::<u32>()
                .ok()
                .filter(|n| *n <= max)
                .ok_or_else(|| format!("“{text}” isn't a number up to {max}.")),
        };
        let days = self
            .days()
            .iter()
            .enumerate()
            .fold(0, |mask, (i, day)| mask | u8::from(!day.is_empty()) << i);
        let period = match self.period.as_str() {
            "week" => Period::Week,
            "month" => Period::Month,
            _ => Period::Day,
        };
        if days == 0 && period == Period::Day {
            return Err("Pick at least one day.".to_owned());
        }
        if !timed {
            return match number(&self.goal, 1000)? {
                0 => Err("The goal is at least once.".to_owned()),
                goal => Ok(Definition::Count {
                    goal,
                    days: if days == 0 { EVERY_DAY } else { days },
                    period,
                }),
            };
        }
        let minutes = number(&self.hours, 24)? * 60 + number(&self.minutes, 24 * 60)?;
        if !(1..=24 * 60).contains(&minutes) {
            return Err("The goal is between 1 minute and 24 hours a day.".to_owned());
        }
        Ok(Definition::Timed {
            minutes,
            days,
            rule: TimedRule {
                at_most_off: self.aim == "off",
                usual_on: self.usual == "on",
                nudge_minutes: number(&self.nudge, 24 * 60)?,
            },
        })
    }
}

#[derive(Deserialize)]
struct SaveForm {
    #[serde(flatten)]
    fields: Fields,
    /// The fields as the page showed them (JSON): only what differs from them was edited here, so
    /// what another device changed meanwhile stays.
    #[serde(default)]
    was: String,
    /// "timed", for a new habit of that kind.
    #[serde(default)]
    kind: String,
}

impl SaveForm {
    fn typed(&self) -> Fields {
        Fields {
            title: self
                .fields
                .title
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" "),
            ..self.fields.clone()
        }
    }
}

/// The form, posting to `action`; a new habit's also says its kind.
fn form(action: &str, timed: bool, new: bool, typed: &Fields, was: &Fields) -> String {
    let radio = |name: &str, now: &str, choices: &[(&str, &str)]| -> String {
        choices
            .iter()
            .map(|(value, label)| {
                let on = if now == *value { " checked" } else { "" };
                format!(r#"<label class="chip"><input type="radio" name="{name}" value="{value}"{on}>{label}</label>"#)
            })
            .collect()
    };
    let number = |name: &str, value: &str, min: u32, max: u32, label: &str| {
        format!(
            r#"<input type="number" name="{name}" value="{}" min="{min}" max="{max}" inputmode="numeric" aria-label="{label}">"#,
            esc(value)
        )
    };
    let goal = if timed {
        format!(
            r#"<fieldset class="row"><legend class="hide">Goal</legend><span class="name" aria-hidden="true">Goal</span><div class="fields">{}<span class="together">{}<span class="unit">h</span>{}<span class="unit">min a day</span></span></div></fieldset>
<fieldset class="row"><legend class="hide">Usually</legend><span class="name" aria-hidden="true">Usually</span><div class="fields">{}</div></fieldset>
<div class="row"><span class="name">Remind</span><div class="fields"><span class="unit">after</span>{}<span class="unit">min away (on Android)</span></div></div>"#,
            radio(
                "aim",
                &typed.aim,
                &[("on", "At least, on"), ("off", "At most, off")]
            ),
            number("hours", &typed.hours, 0, 24, "Hours"),
            number("minutes", &typed.minutes, 0, 1440, "Minutes"),
            radio(
                "usual",
                &typed.usual,
                &[("off", "Off, like reading"), ("on", "On, like something worn")]
            ),
            number(
                "nudge",
                &typed.nudge,
                0,
                1440,
                "Remind after, in minutes; empty for never"
            ),
        )
    } else {
        format!(
            r#"<fieldset class="row"><legend class="hide">Goal</legend><span class="name" aria-hidden="true">Goal</span><div class="fields">{}<span class="unit">times a</span>{}</div></fieldset>"#,
            number("goal", &typed.goal, 1, 1000, "Times"),
            radio(
                "period",
                &typed.period,
                &[("day", "Day"), ("week", "Week"), ("month", "Month")]
            ),
        )
    };
    let days: String = DAY_NAMES
        .iter()
        .zip(typed.days())
        .map(|((name, label), on)| {
            let on = if on.is_empty() { "" } else { " checked" };
            format!(r#"<label class="chip"><input type="checkbox" name="{name}"{on}>{label}</label>"#)
        })
        .collect();
    format!(
        r#"<form method="post" action="{action}" class="edit" data-live="edit"><input type="hidden" name="was" value="{was}">{kind}
<div class="head"><textarea name="title" rows="1" aria-label="Name" placeholder="{placeholder}" required{focus}>
{title}</textarea></div>
<div class="group">{goal}
<fieldset class="row days"><legend class="hide">Days</legend><span class="name" aria-hidden="true">Days</span><div class="fields">{days}</div></fieldset>
<div class="row"><span class="name">Remind</span><div class="fields"><span class="unit">at</span><input type="time" name="remind" value="{remind}" aria-label="Remind at, on days it's still to do"><span class="unit">if still to do (in the apps)</span></div></div></div>
<div class="bar"><button>Save</button></div>
</form>"#,
        action = esc(action),
        was = esc(&serde_json::to_string(was).unwrap_or_default()),
        kind = if new && timed {
            r#"<input type="hidden" name="kind" value="timed">"#
        } else {
            ""
        },
        placeholder = if timed { "Wear retainer" } else { "Stretch" },
        remind = esc(&typed.remind),
        focus = if new { " autofocus" } else { "" },
        title = esc(&typed.title),
    )
}

fn error(message: &str) -> String {
    if message.is_empty() {
        return String::new();
    }
    format!(r#"<div class="error" role="alert">{}</div>"#, esc(message))
}

fn new_html(store: &Store, timed: bool, typed: &Fields, message: &str, today: Date) -> Html<String> {
    let current = |on: bool| if on { r#" aria-current="page""# } else { "" };
    let body = format!(
        r#"<main>{}<div class="top"><p class="up"><a href="/habits">{}Habits</a></p><nav class="kinds" aria-label="Kind"><a class="chip" href="/habits/new"{}>Check-ins</a><a class="chip" href="/habits/new?kind=timed"{}>Timed</a></nav></div>{}</main>"#,
        error(message),
        icon("back"),
        current(!timed),
        current(timed),
        form("/habits/new", timed, true, typed, &Fields::new(timed)),
    );
    owner_page(store, today, &PLACE, "New habit", &body)
}

#[derive(Deserialize)]
struct NewQuery {
    #[serde(default)]
    kind: String,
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
    let timed = query.kind == "timed";
    new_html(&store, timed, &Fields::new(timed), "", today(&headers)).into_response()
}

async fn create_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<SaveForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let timed = form.kind == "timed";
    let typed = form.typed();
    let created = match typed.read(timed) {
        Err(message) => {
            let html = new_html(&store, timed, &typed, &message, today(&headers));
            return (StatusCode::BAD_REQUEST, html).into_response();
        }
        Ok(Definition::Timed { minutes, days, rule }) => {
            store.create_timed_habit(&typed.title, minutes, days, rule)
        }
        Ok(Definition::Count { goal, days, period }) => {
            store.create_habit(&typed.title, goal, days).and_then(|id| {
                store.update_habit(&id, &typed.title, goal, days, period)?;
                Ok(id)
            })
        }
    }
    .and_then(|id| match typed.remind_at() {
        Some(at) => store.set_habit_reminder(&id, Some(at)),
        None => Ok(()),
    });
    state.publish_replica();
    match created {
        Ok(()) => Redirect::to("/habits").into_response(),
        Err(e) => core_error(e),
    }
}

/// A habit's page, with `typed` in the form; `was` is what counts as unedited.
fn habit_html(
    store: &Store,
    h: &HabitSummary,
    typed: &Fields,
    was: &Fields,
    message: &str,
    headers: &HeaderMap,
) -> Html<String> {
    let href = habit_href(&h.habit.id);
    let now = match (&h.habit.timed, &h.timed) {
        (Some(rule), Some(timed)) => now_section(h, rule, timed, clock(headers)),
        _ => String::new(),
    };
    let unit = match h.habit.period {
        Period::Day => "day",
        Period::Week => "week",
        Period::Month => "month",
    };
    let streak = |n: u32| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    let body = format!(
        r#"<main>{}<div class="top"><p class="up"><a href="/habits">{}Habits</a></p><span class="muted">Streak {} · best {}</span></div>{now}{}
<form method="post" action="{}/hold" class="delete"><input type="hidden" name="on" value="{}"><button class="quiet">{}</button></form>
<form method="post" action="{}/delete" class="delete"><button class="quiet danger">Delete habit</button></form></main>"#,
        error(message),
        icon("back"),
        streak(h.streak),
        streak(h.best_streak),
        form(&href, h.habit.timed.is_some(), false, typed, was),
        esc(&href),
        if h.on_hold { "" } else { "on" },
        if h.on_hold { "Take up again" } else { "Put on hold" },
        esc(&href),
    );
    owner_page(store, today(headers), &PLACE, &h.habit.title, &body)
}

async fn habit_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some(h) = find(&store, &id, &headers) else {
        return not_found();
    };
    let shown = Fields::of(&h.habit);
    habit_html(&store, &h, &shown, &shown, "", &headers).into_response()
}

async fn save_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<SaveForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some(h) = find(&store, &id, &headers) else {
        return not_found();
    };
    let typed = form.typed();
    let now = Fields::of(&h.habit);
    let was: Fields = serde_json::from_str(&form.was).unwrap_or_else(|_| now.clone());
    let next = typed.edits(&was, &now);
    let saved = match next.read(h.habit.timed.is_some()) {
        Err(message) => {
            let html = habit_html(&store, &h, &typed, &was, &message, &headers);
            return (StatusCode::BAD_REQUEST, html).into_response();
        }
        Ok(Definition::Timed { minutes, days, rule }) => {
            store.update_timed_habit(&id, &next.title, minutes, days, rule)
        }
        Ok(Definition::Count { goal, days, period }) => {
            store.update_habit(&id, &next.title, goal, days, period)
        }
    }
    .and_then(|()| {
        if next.remind_at() == h.habit.remind_at {
            return Ok(());
        }
        store.set_habit_reminder(&id, next.remind_at())
    });
    state.publish_replica();
    match saved {
        Ok(()) => Redirect::to("/habits").into_response(),
        Err(e) => core_error(e),
    }
}

/// Puts the habit on hold, or takes it up again, as the button said (`on` is empty then).
async fn hold_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Form(form): Form<HoldForm>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if find(&store, &id, &headers).is_none() {
        return not_found();
    }
    let today = today(&headers);
    let done = if form.on.is_empty() {
        store.take_up_habit(&id, today)
    } else {
        store.hold_habit(&id, today)
    };
    if let Err(e) = done {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to("/habits").into_response()
}

#[derive(Deserialize)]
struct HoldForm {
    #[serde(default)]
    on: String,
}

/// Deletes the habit; the list it goes back to offers to undo that.
async fn delete_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    if find(&store, &id, &headers).is_none() {
        return not_found();
    }
    if let Err(e) = store.delete_habit(&id) {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to(&format!("/habits?deleted={}", urlencode(&id))).into_response()
}

async fn restore_habit(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let store = match owner_store(&state, &headers) {
        Ok(store) => store,
        Err(response) => return response,
    };
    // Back already (undone twice, or from an app): nothing to do.
    if find(&store, &id, &headers).is_none()
        && let Err(e) = store.restore_from_trash(&id)
    {
        return core_error(e);
    }
    state.publish_replica();
    Redirect::to("/habits").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_habits_say_where_they_stand() {
        let clock = Clock {
            now_ms: 1_000 * MINUTE,
            offset_minutes: 0,
        };
        let state = |on: bool, since: i64, on_min: i64, off_min: i64| TimedState {
            on,
            since: Some((1_000 - since) * MINUTE),
            on_ms: on_min * MINUTE,
            off_ms: off_min * MINUTE,
        };
        let worn = TimedRule {
            at_most_off: true,
            usual_on: true,
            nudge_minutes: 0,
        };
        assert_eq!(
            status(&worn, &state(false, 25, 500, 25), 120, clock),
            "Paused 25m · 1h 35m left"
        );
        assert_eq!(
            status(&worn, &state(true, 5, 500, 130), 120, clock),
            "On · 10m over"
        );
        let reading = TimedRule {
            at_most_off: false,
            usual_on: false,
            nudge_minutes: 0,
        };
        assert_eq!(
            status(&reading, &state(true, 0, 0, 0), 30, clock),
            "Running just now · 30m to go"
        );
        assert_eq!(
            status(&reading, &state(false, 9, 65, 0), 30, clock),
            "Stopped · 1h 05m today ✓"
        );
        let untouched = TimedState {
            since: None,
            ..state(false, 0, 0, 0)
        };
        assert_eq!(status(&reading, &untouched, 30, clock), "Not started");
        assert_eq!(switch_label(&worn, &untouched), "Start");
    }
}
