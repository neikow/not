//! Habits: definitions in the `habits` tree (flat; the tree only gives them a mergeable order) and
//! check-ins in `habit_log`, a map of counters keyed `habitId:YYYY-MM-DD`. Counters add up, so two
//! devices checking in offline on the same day count twice, and unchecking on one device while the
//! other checks in can't lose an increment.
//!
//! Timed habits (on/off with a goal in minutes) keep their switches in the habit's meta instead;
//! see [`crate::timed`].

use std::collections::BTreeMap;

use loro::{Container, LoroMap, LoroTree, TreeID, TreeParentId, ValueOrContainer};
use rusqlite::{Connection, params};

use crate::date::Date;
use crate::projection::{DELETED_AT, TITLE, meta_i64, meta_str};
use crate::store::{Store, clean_title, now_millis};
use crate::timed::{self, Clock, MINUTE, SWITCHES, Switch, TimedRule, TimedState};
use crate::{Error, Result};

/// Check-ins per period it takes to complete a habit.
const GOAL: &str = "goal";
/// What the goal counts over: `"day"` (the default), `"week"` or `"month"`.
const PERIOD: &str = "period";
/// Scheduled weekdays as a bit mask, bit 0 = Monday … bit 6 = Sunday.
const DAYS: &str = "days";
/// Timed habits: `"on"` (the goal is time on, the default) or `"off"` (a cap on time off).
const AIM: &str = "aim";
/// Timed habits: the state it's normally in, `"on"` or `"off"` (the default).
const USUAL: &str = "usual";
/// Timed habits: minutes out of the usual state before a reminder; absent or 0 for none.
const NUDGE: &str = "nudge";
/// Longest goal for a timed habit: a whole day.
const MAX_MINUTES: u32 = 24 * 60;
pub const EVERY_DAY: u8 = 0b111_1111;

/// What a habit's goal counts over. Weeks run Monday to Sunday, months by the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Period {
    /// `goal` check-ins on each scheduled weekday.
    #[default]
    Day,
    /// `goal` check-ins over the week, on any days.
    Week,
    /// `goal` check-ins over the month, on any days.
    Month,
}

impl Period {
    fn as_str(self) -> &'static str {
        match self {
            Period::Day => "day",
            Period::Week => "week",
            Period::Month => "month",
        }
    }

    /// Unknown values (from a newer app) read as daily.
    fn parse(s: &str) -> Self {
        match s {
            "week" => Period::Week,
            "month" => Period::Month,
            _ => Period::Day,
        }
    }

    /// The first day of the period `date` falls in.
    fn start(self, date: Date) -> Date {
        match self {
            Period::Day => date,
            Period::Week => date.monday(),
            Period::Month => date.add_days(1 - date.day()),
        }
    }

    /// The first day of the period after the one starting on `start`.
    fn next(self, start: Date) -> Date {
        match self {
            Period::Day => start.add_days(1),
            Period::Week => start.add_days(7),
            Period::Month => start.add_months(1),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Habit {
    pub id: String,
    pub title: String,
    pub goal: u32,
    /// Bit 0 = Monday … bit 6 = Sunday; [`EVERY_DAY`] for daily habits. Only daily habits are
    /// scheduled; weekly and monthly ones take [`EVERY_DAY`].
    pub days: u8,
    pub period: Period,
    /// Set for timed habits, whose `goal` is minutes per day (always daily).
    pub timed: Option<TimedRule>,
}

/// A habit as of a given day, for the habits screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HabitSummary {
    pub habit: Habit,
    /// Check-ins on that day.
    pub count: u32,
    /// Check-ins in the period so far, that day included; the same as `count` for daily habits.
    pub progress: u32,
    /// `progress` reached the goal.
    pub done: bool,
    /// Daily habits: the day is one of the scheduled weekdays. Weekly and monthly ones: the goal
    /// can only still be met by checking in on every day left in the period, that one included.
    pub due: bool,
    /// Periods in a row that met the goal (scheduled days for daily habits, else weeks or
    /// months), up to that day. The current one doesn't break it while it's still open.
    pub streak: u32,
    pub best_streak: u32,
    /// Check-ins on the 7 days ending with that day, oldest first.
    pub week: Vec<u32>,
    /// Timed habits: the state that day. Their `count`, `progress` and `week` are the minutes
    /// that count toward the goal (time on, or time off for "at most" habits), and `done` says
    /// the day's goal is met (for "at most" habits: still within the allowance).
    pub timed: Option<TimedState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HabitDay {
    /// `YYYY-MM-DD`.
    pub date: String,
    pub count: u32,
}

impl Store {
    /// A daily habit; [`Store::update_habit`] makes it weekly or monthly.
    pub fn create_habit(&self, title: &str, goal: u32, days: u8) -> Result<String> {
        let title = clean_title(title)?;
        validate(goal, days)?;
        self.transact(|| {
            let id = self.habits.create(TreeParentId::Root)?;
            let meta = self.habits.get_meta(id)?;
            meta.insert(TITLE, title)?;
            meta.insert(GOAL, i64::from(goal))?;
            meta.insert(DAYS, i64::from(days))?;
            Ok(id.to_string())
        })
    }

    /// A timed habit: on or off, with a goal of `minutes` per scheduled day.
    pub fn create_timed_habit(&self, title: &str, minutes: u32, days: u8, rule: TimedRule) -> Result<String> {
        let title = clean_title(title)?;
        validate_timed(minutes, days)?;
        self.transact(|| {
            let id = self.habits.create(TreeParentId::Root)?;
            let meta = self.habits.get_meta(id)?;
            meta.insert(TITLE, title)?;
            meta.insert(GOAL, i64::from(minutes))?;
            meta.insert(DAYS, i64::from(days))?;
            write_rule(&meta, &rule)?;
            // Created once, here: two devices creating it concurrently would lose one's switches.
            meta.insert_container(SWITCHES, LoroMap::new())?;
            Ok(id.to_string())
        })
    }

    /// Edits a timed habit's title, goal (minutes), weekdays and rule. Its switches stay.
    pub fn update_timed_habit(
        &self,
        id: &str,
        title: &str,
        minutes: u32,
        days: u8,
        rule: TimedRule,
    ) -> Result<()> {
        let title = clean_title(title)?;
        validate_timed(minutes, days)?;
        let id = self.timed_node(id)?;
        self.transact(|| {
            let meta = self.habits.get_meta(id)?;
            if meta_str(&meta, TITLE).as_deref() != Some(title.as_str()) {
                meta.insert(TITLE, title)?;
            }
            if meta_i64(&meta, GOAL) != Some(i64::from(minutes)) {
                meta.insert(GOAL, i64::from(minutes))?;
            }
            if meta_i64(&meta, DAYS) != Some(i64::from(days)) {
                meta.insert(DAYS, i64::from(days))?;
            }
            if rule_of(&meta) != Some(rule) {
                write_rule(&meta, &rule)?;
            }
            Ok(())
        })
    }

    pub fn update_habit(&self, id: &str, title: &str, goal: u32, days: u8, period: Period) -> Result<()> {
        let title = clean_title(title)?;
        validate(goal, days)?;
        // A goal over the week or month can be met on any day.
        let days = if period == Period::Day { days } else { EVERY_DAY };
        let id = self.habit_node(id)?;
        if is_timed(&self.habits.get_meta(id)?) {
            return Err(Error::Invalid(
                "edit a timed habit with update_timed_habit".into(),
            ));
        }
        self.transact(|| {
            let meta = self.habits.get_meta(id)?;
            // Only what changed, so concurrent edits of different fields both survive.
            if meta_str(&meta, TITLE).as_deref() != Some(title.as_str()) {
                meta.insert(TITLE, title)?;
            }
            if meta_i64(&meta, GOAL) != Some(i64::from(goal)) {
                meta.insert(GOAL, i64::from(goal))?;
            }
            if meta_i64(&meta, DAYS) != Some(i64::from(days)) {
                meta.insert(DAYS, i64::from(days))?;
            }
            if period_of(&meta) != period {
                meta.insert(PERIOD, period.as_str())?;
            }
            Ok(())
        })
    }

    pub fn move_habit(&self, id: &str, index: usize) -> Result<()> {
        let id = self.habit_node(id)?;
        self.transact(|| {
            let siblings: Vec<TreeID> = self
                .habits
                .roots()
                .into_iter()
                .filter(|&s| s != id && is_alive(&self.habits, s))
                .collect();
            match (siblings.get(index), siblings.last()) {
                (Some(&next), _) => self.habits.mov_before(id, next)?,
                (None, Some(&last)) => self.habits.mov_after(id, last)?,
                (None, None) => {}
            }
            Ok(())
        })
    }

    /// Moves a habit within a list that shows only some of them (Today): `shown` is that list's order
    /// after the drop, `id` included. It goes right before the habit it's now above, or right after
    /// the one before it when it's last; the habits not shown keep their places.
    pub fn place_habit(&self, id: &str, shown: &[String]) -> Result<()> {
        let at = shown
            .iter()
            .position(|s| s == id)
            .ok_or_else(|| Error::Invalid("the habit isn't in the list it was moved in".into()))?;
        let node = self.habit_node(id)?;
        let next = shown.get(at + 1).map(|s| self.habit_node(s)).transpose()?;
        let previous = at
            .checked_sub(1)
            .map(|i| self.habit_node(&shown[i]))
            .transpose()?;
        self.transact(|| {
            match (next, previous) {
                (Some(next), _) => self.habits.mov_before(node, next)?,
                (None, Some(previous)) => self.habits.mov_after(node, previous)?,
                (None, None) => {}
            }
            Ok(())
        })
    }

    /// Hides the habit; its check-ins stay, so undo brings it back whole.
    pub fn delete_habit(&self, id: &str) -> Result<()> {
        let id = self.habit_node(id)?;
        self.transact(|| Ok(self.habits.get_meta(id)?.insert(DELETED_AT, now_millis())?))
    }

    /// Adds `delta` check-ins (negative to remove some) on `date`, never going below zero.
    /// Returns the new count.
    pub fn log_habit(&self, id: &str, date: &str, delta: i64) -> Result<u32> {
        let id = self.habit_node(id)?;
        if is_timed(&self.habits.get_meta(id)?) {
            return Err(Error::Invalid("a timed habit is switched, not checked in".into()));
        }
        let date = Date::parse(date)?;
        self.transact(|| {
            let counter = self.habit_log.ensure_mergeable_counter(&log_key(id, date))?;
            let current = counter.get_value().max(0.0);
            let delta = (delta as f64).max(-current);
            if delta != 0.0 {
                counter.increment(delta)?;
            }
            Ok((current + delta) as u32)
        })
    }

    /// One tap on a habit. Daily: a check-in until the day's goal is met, then taking the last one
    /// back, so a tap too many never costs the day's count (ADR 0025). Weekly and monthly: the day's
    /// check-in, or taking it back.
    /// A timed habit flips now instead (and returns 0).
    pub fn toggle_habit(&self, id: &str, date: &str) -> Result<u32> {
        let node = self.habit_node(id)?;
        let meta = self.habits.get_meta(node)?;
        if is_timed(&meta) {
            self.switch_habit_now(id)?;
            return Ok(0);
        }
        let goal = match period_of(&meta) {
            Period::Day => meta_i64(&meta, GOAL).unwrap_or(1),
            Period::Week | Period::Month => 1,
        };
        let count = i64::from(self.habit_count(node, Date::parse(date)?));
        self.log_habit(id, date, if count >= goal { -1 } else { 1 })
    }

    /// Habits in user order as of `date`, timed ones measured in UTC up to now. Apps use
    /// [`Store::habits_at`].
    pub fn habits(&self, date: &str) -> Result<Vec<HabitSummary>> {
        self.habits_at(date, Clock::utc_now())
    }

    /// Habits in user order as of `date` (the user's today); timed habits as of `clock`.
    pub fn habits_at(&self, date: &str, clock: Clock) -> Result<Vec<HabitSummary>> {
        let date = Date::parse(date)?;
        let inner = self.lock();
        let mut stmt = inner.db.prepare_cached(
            "SELECT id, title, goal, days, period, timed, at_most_off, usual_on, nudge
             FROM habit ORDER BY position, id",
        )?;
        let habits = stmt
            .query_map([], |r| {
                Ok(Habit {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    goal: r.get(2)?,
                    days: r.get(3)?,
                    period: Period::parse(&r.get::<_, String>(4)?),
                    timed: r
                        .get::<_, bool>(5)?
                        .then_some(())
                        .map(|_| -> rusqlite::Result<_> {
                            Ok(TimedRule {
                                at_most_off: r.get(6)?,
                                usual_on: r.get(7)?,
                                nudge_minutes: r.get(8)?,
                            })
                        })
                        .transpose()?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        habits
            .into_iter()
            .map(|habit| {
                if let Some(rule) = habit.timed {
                    let switches = load_switches(&inner.db, &habit.id)?;
                    return Ok(timed_summary(habit, rule, &switches, date, clock));
                }
                let log = load_log(&inner.db, &habit.id)?;
                let at = |d: Date| log.get(&d).copied().unwrap_or(0);
                let (streak, best_streak) = streaks(&habit, &log, date);
                let start = habit.period.start(date);
                let progress = log.range(start..=date).map(|(_, &c)| c).sum();
                let due = match habit.period {
                    Period::Day => scheduled(habit.days, date),
                    Period::Week | Period::Month => {
                        let days_left = habit.period.next(start).days_since(date);
                        progress < habit.goal && days_left <= i64::from(habit.goal - progress)
                    }
                };
                Ok(HabitSummary {
                    count: at(date),
                    progress,
                    done: progress >= habit.goal,
                    due,
                    week: (0..7).rev().map(|back| at(date.add_days(-back))).collect(),
                    streak,
                    best_streak,
                    habit,
                    timed: None,
                })
            })
            .collect()
    }

    /// Days in `from..=to` with at least one check-in; timed habits measured in UTC (apps use
    /// [`Store::habit_days_at`]).
    pub fn habit_days(&self, id: &str, from: &str, to: &str) -> Result<Vec<HabitDay>> {
        self.habit_days_at(id, from, to, Clock::utc_now())
    }

    /// Days in `from..=to` with at least one check-in, or for timed habits, with tracked time:
    /// `count` is then the minutes that count toward the goal.
    pub fn habit_days_at(&self, id: &str, from: &str, to: &str, clock: Clock) -> Result<Vec<HabitDay>> {
        let (from, to) = (Date::parse(from)?, Date::parse(to)?);
        let inner = self.lock();
        let rule: Option<TimedRule> = inner
            .db
            .query_row(
                "SELECT timed, at_most_off, usual_on, nudge FROM habit WHERE id = ?1",
                [id],
                |r| {
                    Ok(r.get::<_, bool>(0)?.then_some(TimedRule {
                        at_most_off: r.get(1)?,
                        usual_on: r.get(2)?,
                        nudge_minutes: r.get(3)?,
                    }))
                },
            )
            .unwrap_or(None);
        if let Some(rule) = rule {
            let switches = load_switches(&inner.db, id)?;
            let mut out = Vec::new();
            let mut day = from;
            while day <= to {
                let state = timed::day_state(&switches, clock.day_start(day), clock.now_ms);
                if state.on_ms + state.off_ms > 0 {
                    out.push(HabitDay {
                        date: day.to_string(),
                        count: timed::counted_minutes(&rule, &state),
                    });
                }
                day = day.add_days(1);
            }
            return Ok(out);
        }
        Ok(load_log(&inner.db, id)?
            .range(from..=to)
            .map(|(d, &count)| HabitDay {
                date: d.to_string(),
                count,
            })
            .collect())
    }

    pub(crate) fn habit_node(&self, id: &str) -> Result<TreeID> {
        let node = TreeID::try_from(id).map_err(|_| Error::Invalid(format!("bad id {id:?}")))?;
        if !self.habits.contains(node) || !is_alive(&self.habits, node) {
            return Err(Error::NotFound(id.to_owned()));
        }
        Ok(node)
    }

    fn habit_count(&self, id: TreeID, date: Date) -> u32 {
        counter_value(&self.habit_log, &log_key(id, date))
    }
}

fn validate(goal: u32, days: u8) -> Result<()> {
    if goal == 0 {
        return Err(Error::Invalid("goal must be at least 1".into()));
    }
    if days == 0 || days > EVERY_DAY {
        return Err(Error::Invalid("pick at least one weekday".into()));
    }
    Ok(())
}

fn validate_timed(minutes: u32, days: u8) -> Result<()> {
    if minutes == 0 || minutes > MAX_MINUTES {
        return Err(Error::Invalid(
            "a timed goal is between 1 minute and 24 hours".into(),
        ));
    }
    validate(1, days)
}

fn is_timed(meta: &LoroMap) -> bool {
    matches!(
        meta.get(SWITCHES),
        Some(ValueOrContainer::Container(Container::Map(_)))
    )
}

fn rule_of(meta: &LoroMap) -> Option<TimedRule> {
    is_timed(meta).then(|| TimedRule {
        at_most_off: meta_str(meta, AIM).as_deref() == Some("off"),
        usual_on: meta_str(meta, USUAL).as_deref() == Some("on"),
        nudge_minutes: meta_i64(meta, NUDGE)
            .unwrap_or(0)
            .clamp(0, i64::from(MAX_MINUTES)) as u32,
    })
}

/// Only what changed, so concurrent edits of different fields both survive.
fn write_rule(meta: &LoroMap, rule: &TimedRule) -> Result<()> {
    let aim = if rule.at_most_off { "off" } else { "on" };
    if meta_str(meta, AIM).as_deref() != Some(aim) {
        meta.insert(AIM, aim)?;
    }
    let usual = if rule.usual_on { "on" } else { "off" };
    if meta_str(meta, USUAL).as_deref() != Some(usual) {
        meta.insert(USUAL, usual)?;
    }
    if meta_i64(meta, NUDGE) != Some(i64::from(rule.nudge_minutes)) {
        meta.insert(NUDGE, i64::from(rule.nudge_minutes))?;
    }
    Ok(())
}

/// A timed habit as of `date`: that day's state, the minutes that count for the last 7 days,
/// and streaks of met scheduled days since tracking started.
fn timed_summary(
    habit: Habit,
    rule: TimedRule,
    switches: &[Switch],
    date: Date,
    clock: Clock,
) -> HabitSummary {
    let state_of = |d: Date| timed::day_state(switches, clock.day_start(d), clock.now_ms);
    let today = state_of(date);
    let counted = timed::counted_minutes(&rule, &today);
    let (mut run, mut best) = (0, 0);
    if let Some(first) = switches.first() {
        // The local day tracking started on.
        let epoch = Date::from_ymd(1970, 1, 1).expect("valid");
        let local = first.at + i64::from(clock.offset_minutes) * MINUTE;
        let mut day = epoch.add_days(local.div_euclid(timed::DAY));
        while day <= date {
            if scheduled(habit.days, day) {
                if timed::met(&rule, habit.goal, &state_of(day)) {
                    run += 1;
                    best = u32::max(best, run);
                } else if day != date {
                    // Today is still open.
                    run = 0;
                }
            }
            day = day.add_days(1);
        }
    }
    HabitSummary {
        count: counted,
        progress: counted,
        done: timed::met(&rule, habit.goal, &today),
        due: scheduled(habit.days, date),
        week: (0..7)
            .rev()
            .map(|back| timed::counted_minutes(&rule, &state_of(date.add_days(-back))))
            .collect(),
        streak: run,
        best_streak: best,
        timed: Some(today),
        habit,
    }
}

pub(crate) fn load_switches(db: &Connection, habit_id: &str) -> Result<Vec<Switch>> {
    let mut stmt =
        db.prepare_cached("SELECT key, at, on_ FROM habit_switch WHERE habit_id = ?1 ORDER BY at, key")?;
    let rows = stmt.query_map([habit_id], |r| {
        Ok(Switch {
            key: r.get(0)?,
            at: r.get(1)?,
            on: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn log_key(id: TreeID, date: Date) -> String {
    format!("{id}:{date}")
}

fn scheduled(days: u8, date: Date) -> bool {
    days & (1 << date.weekday()) != 0
}

/// (current, best) streaks of periods that met the goal, as of `today`: scheduled days for daily
/// habits, else weeks or months.
fn streaks(habit: &Habit, log: &BTreeMap<Date, u32>, today: Date) -> (u32, u32) {
    let Some(&first) = log.keys().next() else {
        return (0, 0);
    };
    let period = habit.period;
    let (mut run, mut best) = (0, 0);
    let mut start = period.start(first);
    let current = period.start(today);
    while start <= current {
        let end = if start == current {
            today
        } else {
            period.next(start).add_days(-1)
        };
        if period != Period::Day || scheduled(habit.days, start) {
            let total: u32 = log.range(start..=end).map(|(_, &c)| c).sum();
            if total >= habit.goal {
                run += 1;
                best = u32::max(best, run);
            } else if start != current {
                // The current day, week or month is still open.
                run = 0;
            }
        }
        start = period.next(start);
    }
    (run, best)
}

fn period_of(meta: &LoroMap) -> Period {
    meta_str(meta, PERIOD).map_or(Period::Day, |p| Period::parse(&p))
}

fn load_log(db: &Connection, habit_id: &str) -> Result<BTreeMap<Date, u32>> {
    let mut stmt = db.prepare_cached("SELECT date, count FROM habit_log WHERE habit_id = ?1")?;
    let rows = stmt.query_map([habit_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))?;
    let mut log = BTreeMap::new();
    for row in rows {
        let (date, count) = row?;
        log.insert(Date::parse(&date)?, count);
    }
    Ok(log)
}

fn counter_value(log: &LoroMap, key: &str) -> u32 {
    match log.get(key) {
        Some(ValueOrContainer::Container(Container::Counter(c))) => c.get_value().max(0.0) as u32,
        _ => 0,
    }
}

fn is_alive(tree: &LoroTree, id: TreeID) -> bool {
    !tree.is_node_deleted(&id).unwrap_or(true) && tree.get_meta(id).is_ok_and(|m| m.get(DELETED_AT).is_none())
}

// ---- projection ---------------------------------------------------------------------------------

/// Rewrites the `habit` table from the tree.
pub fn project_habits(tree: &LoroTree, db: &Connection) -> Result<()> {
    db.execute("DELETE FROM habit", [])?;
    db.execute("DELETE FROM habit_switch", [])?;
    let mut insert = db.prepare_cached(
        "INSERT INTO habit (id, title, goal, days, period, position, timed, at_most_off, usual_on, nudge)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    let mut insert_switch =
        db.prepare_cached("INSERT INTO habit_switch (habit_id, key, at, on_) VALUES (?1, ?2, ?3, ?4)")?;
    for id in tree.roots() {
        if !is_alive(tree, id) {
            continue;
        }
        let meta = tree.get_meta(id)?;
        let rule = rule_of(&meta);
        insert.execute(params![
            id.to_string(),
            meta_str(&meta, TITLE).unwrap_or_default(),
            meta_i64(&meta, GOAL).unwrap_or(1),
            meta_i64(&meta, DAYS).unwrap_or(i64::from(EVERY_DAY)),
            // Timed habits are always daily.
            if rule.is_some() {
                "day"
            } else {
                period_of(&meta).as_str()
            },
            tree.fractional_index(id).unwrap_or_default(),
            rule.is_some(),
            rule.is_some_and(|r| r.at_most_off),
            rule.is_some_and(|r| r.usual_on),
            rule.map_or(0, |r| r.nudge_minutes),
        ])?;
        for s in timed::switches_of(&meta) {
            insert_switch.execute(params![id.to_string(), s.key, s.at, s.on])?;
        }
    }
    Ok(())
}

/// Re-projects the given `habit_log` keys.
pub fn project_log<'a>(
    log: &LoroMap,
    db: &Connection,
    keys: impl IntoIterator<Item = &'a String>,
) -> Result<()> {
    for key in keys {
        let Some((habit, date)) = key.rsplit_once(':') else {
            continue;
        };
        match counter_value(log, key) {
            0 => db.execute(
                "DELETE FROM habit_log WHERE habit_id = ?1 AND date = ?2",
                params![habit, date],
            )?,
            count => db.execute(
                "INSERT INTO habit_log (habit_id, date, count) VALUES (?1, ?2, ?3)
                 ON CONFLICT (habit_id, date) DO UPDATE SET count = excluded.count",
                params![habit, date, count],
            )?,
        };
    }
    Ok(())
}

pub fn rebuild(tree: &LoroTree, log: &LoroMap, db: &Connection) -> Result<()> {
    db.execute("DELETE FROM habit_log", [])?;
    project_habits(tree, db)?;
    project_log(log, db, &log.keys().map(|k| k.to_string()).collect::<Vec<_>>())
}
