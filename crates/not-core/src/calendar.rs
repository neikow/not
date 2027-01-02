//! Open tasks with a date as an iCalendar feed (RFC 5545), for calendar apps to subscribe to (ADR 0043).

use std::fmt::Write;

use crate::date::Date;
use crate::schedule::Repeat;
use crate::store::{Store, Task};
use crate::{Result, schedule};

/// How long a task with a time takes in the calendar: tasks don't say, and an event without a length
/// can be too thin to read.
const MINUTES: u32 = 30;
/// Longer lines are folded: octets, without the line break.
const MAX_LINE: usize = 75;

/// The time zone the feed's times are in.
pub struct CalendarZone {
    pub name: String,
    /// The lines of its `VTIMEZONE`. The caller makes them, so the apps don't carry a time zone database.
    pub definition: Vec<String>,
}

impl Store {
    /// Every open task with a date, as events. `now` (Unix millis) is when the feed was made.
    /// Without a `zone`, times are the reader's local ones, which some calendar apps take for UTC.
    ///
    /// A task is on its start date, at its time if it has one, and repeats from there. Its deadline is an
    /// event too, only the current one: a repeating task's next deadline follows from its next start.
    pub fn calendar(&self, now: i64, zone: Option<&CalendarZone>) -> Result<String> {
        let mut out = Lines::default();
        for line in [
            "BEGIN:VCALENDAR",
            "VERSION:2.0",
            "PRODID:-//not//not//EN",
            "CALSCALE:GREGORIAN",
            "X-WR-CALNAME:not",
            "REFRESH-INTERVAL;VALUE=DURATION:PT1H",
            "X-PUBLISHED-TTL:PT1H",
        ] {
            out.push(line);
        }
        if let Some(zone) = zone {
            out.push(&format!("X-WR-TIMEZONE:{}", zone.name));
            for line in &zone.definition {
                out.push(line);
            }
        }
        let stamp = stamp(now);
        for task in self.dated_tasks()? {
            let day = |date: &Option<String>| date.as_deref().map(Date::parse).transpose();
            let (start, deadline) = (day(&task.start)?, day(&task.deadline)?);
            let repeat = task.repeat.as_deref().map(Repeat::parse_rrule).transpose()?;
            let mut event = |kind, date, time, rule: Option<Repeat>| {
                out.event(&task, kind, date, time, rule, &stamp, zone);
            };
            if let Some(date) = start.or(deadline) {
                let kind = if start.is_some() {
                    Kind::Start
                } else {
                    Kind::Deadline
                };
                let time = task.time.filter(|_| start.is_some());
                // One counted from completion has no next date before it's done.
                match repeat.filter(|r| !r.from_completion).map(|r| r.anchored_on(date)) {
                    // Moved off its rule by hand: a series has to begin on one of its own days.
                    Some(rule) if !rule.falls_on(date) => {
                        event(kind, date, time, None);
                        event(Kind::Next, rule.next_after(date), time, Some(rule));
                    }
                    rule => event(kind, date, time, rule),
                }
            }
            if let Some(date) = deadline.filter(|d| start.is_some_and(|s| s != *d)) {
                event(Kind::Deadline, date, None, None);
            }
        }
        out.push("END:VCALENDAR");
        Ok(out.0)
    }
}

/// Which of a task's events it is. In the event's id, so one stays the same event between two reads.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Start,
    /// The series after a date that isn't on its rule.
    Next,
    Deadline,
}

#[derive(Default)]
struct Lines(String);

impl Lines {
    #[allow(clippy::too_many_arguments)]
    fn event(
        &mut self,
        task: &Task,
        kind: Kind,
        date: Date,
        time: Option<u32>,
        rule: Option<Repeat>,
        stamp: &str,
        zone: Option<&CalendarZone>,
    ) {
        let (which, before) = match kind {
            Kind::Start => ("start", ""),
            Kind::Next => ("next", ""),
            Kind::Deadline => ("deadline", "Due: "),
        };
        self.push("BEGIN:VEVENT");
        self.push(&format!("UID:{}-{which}@not", task.id.replace('@', "-")));
        self.push(&format!("DTSTAMP:{stamp}"));
        match time {
            Some(t) => {
                let zone = zone.map_or_else(String::new, |z| format!(";TZID={}", z.name));
                self.push(&format!("DTSTART{zone}:{}", moment(date, t)));
                self.push(&format!("DTEND{zone}:{}", moment(date, t + MINUTES)));
            }
            None => self.push(&format!("DTSTART;VALUE=DATE:{}", day(date))),
        }
        if let Some(rule) = rule {
            self.push(&format!("RRULE:{}", rule.to_calendar_rule()));
        }
        self.push(&format!("SUMMARY:{before}{}", escaped(&task.title)));
        // A plan, not an appointment: it doesn't make the user busy.
        self.push("TRANSP:TRANSPARENT");
        self.push("END:VEVENT");
    }

    /// Adds a line, folded without cutting a character in two.
    fn push(&mut self, line: &str) {
        let mut used = 0;
        for c in line.chars() {
            if used + c.len_utf8() > MAX_LINE {
                self.0.push_str("\r\n ");
                used = 1;
            }
            self.0.push(c);
            used += c.len_utf8();
        }
        self.0.push_str("\r\n");
    }
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | ';' | ',' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn day(date: Date) -> String {
    date.to_string().replace('-', "")
}

/// `minutes` after midnight, which may be on the next day.
fn moment(date: Date, minutes: u32) -> String {
    let date = date.add_days(i64::from(minutes / schedule::DAY_MINUTES));
    let minutes = minutes % schedule::DAY_MINUTES;
    format!("{}T{:02}{:02}00", day(date), minutes / 60, minutes % 60)
}

fn stamp(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let epoch = Date::from_ymd(1970, 1, 1).expect("a valid date");
    let of_day = seconds.rem_euclid(86_400);
    let mut out = day(epoch.add_days(seconds.div_euclid(86_400)));
    let _ = write!(
        out,
        "T{:02}{:02}{:02}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    );
    out
}
