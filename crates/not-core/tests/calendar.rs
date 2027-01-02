//! The iCalendar feed (ADR 0043).

use not_core::date::Date;
use not_core::{CalendarZone, Repeat, Schedule, Store};

/// 2026-11-08 09:05:07 UTC.
const NOW: i64 = 1_794_128_707_000;

fn day(s: &str) -> Date {
    Date::parse(s).unwrap()
}

fn add(s: &Store, title: &str, start: Option<&str>, deadline: Option<&str>, rule: Option<&str>) -> String {
    let id = s.add_task("inbox", title, day("2026-11-08")).unwrap();
    let schedule = Schedule {
        start: start.map(day),
        deadline: deadline.map(day),
        repeat: rule.map(|r| Repeat::parse_rrule(r).unwrap()),
        ..Default::default()
    };
    s.set_schedule(&id, &schedule).unwrap();
    id
}

/// The lines of each event but the first and last, unfolded.
fn events(s: &Store) -> Vec<Vec<String>> {
    let feed = s.calendar(NOW, None).unwrap().replace("\r\n ", "");
    let events = feed.split("BEGIN:VEVENT\r\n").skip(1);
    events
        .map(|e| {
            let lines = e.split("END:VEVENT").next().unwrap().lines();
            lines.map(str::to_owned).collect()
        })
        .collect()
}

/// One property of every event; empty where it's missing.
fn all(s: &Store, name: &str) -> Vec<String> {
    let value = |lines: Vec<String>| {
        let line = lines.iter().find_map(|l| l.strip_prefix(name));
        line.unwrap_or_default().to_owned()
    };
    events(s).into_iter().map(value).collect()
}

#[test]
fn tasks_with_a_date_are_events() {
    let s = Store::open_in_memory().unwrap();
    s.add_task("inbox", "no date", day("2026-11-08")).unwrap();
    let id = add(&s, "Call", Some("2026-11-09"), None, None);
    let late = Schedule {
        start: Some(day("2026-12-31")),
        time: Some(23 * 60 + 45),
        ..Default::default()
    };
    s.set_schedule(&id, &late).unwrap();
    let uid = format!("UID:{}-start@not", id.replace('@', "-"));
    assert_eq!(
        events(&s),
        [[
            &uid,
            "DTSTAMP:20261108T090507Z",
            "DTSTART:20261231T234500",
            "DTEND:20270101T001500",
            "SUMMARY:Call",
            "TRANSP:TRANSPARENT",
        ]]
    );
    let feed = s.calendar(NOW, None).unwrap();
    assert!(feed.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n") && feed.ends_with("END:VCALENDAR\r\n"));

    s.set_schedule(&id, &Schedule::default()).unwrap();
    assert!(events(&s).is_empty());
}

#[test]
fn deadlines_are_events_too() {
    let s = Store::open_in_memory().unwrap();
    add(&s, "Taxes", None, Some("2026-11-30"), None);
    assert_eq!(all(&s, "SUMMARY:"), ["Due: Taxes"]);
    assert_eq!(all(&s, "DTSTART;VALUE=DATE:"), ["20261130"]);

    let s = Store::open_in_memory().unwrap();
    add(
        &s,
        "Report",
        Some("2026-11-09"),
        Some("2026-11-13"),
        Some("FREQ=WEEKLY"),
    );
    assert_eq!(all(&s, "SUMMARY:"), ["Report", "Due: Report"]);
    assert_eq!(all(&s, "DTSTART;VALUE=DATE:"), ["20261109", "20261113"]);
    assert_eq!(
        all(&s, "RRULE:"),
        ["FREQ=WEEKLY", ""],
        "the next one follows from the start"
    );
    let ids = all(&s, "UID:");
    assert_ne!(ids[0], ids[1]);

    let s = Store::open_in_memory().unwrap();
    add(&s, "Same day", Some("2026-11-09"), Some("2026-11-09"), None);
    assert_eq!(all(&s, "SUMMARY:"), ["Same day"]);
}

#[test]
fn done_tasks_and_what_is_under_them_stay_out() {
    let s = Store::open_in_memory().unwrap();
    let trip = add(&s, "Trip", Some("2026-11-09"), None, None);
    let pack = s.add_task(&trip, "Pack", day("2026-11-08")).unwrap();
    let on = Schedule {
        start: Some(day("2026-11-08")),
        ..Default::default()
    };
    s.set_schedule(&pack, &on).unwrap();
    assert_eq!(events(&s).len(), 2);
    s.set_completed(&trip, true, day("2026-11-08")).unwrap();
    assert!(events(&s).is_empty());
}

#[test]
fn repeats_are_as_calendars_read_them() {
    for (start, rule, sent) in [
        (
            "2027-01-31",
            "FREQ=MONTHLY",
            "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1",
        ),
        (
            "2028-02-29",
            "FREQ=YEARLY",
            "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1",
        ),
        ("2026-11-09", "FREQ=MONTHLY", "FREQ=MONTHLY"),
        ("2026-11-09", "FREQ=WEEKLY;BYDAY=MO,TH", "FREQ=WEEKLY;BYDAY=MO,TH"),
        ("2026-11-09", "FREQ=DAILY;INTERVAL=3;X-FROM=COMPLETION", ""),
    ] {
        let s = Store::open_in_memory().unwrap();
        add(&s, "x", Some(start), None, Some(rule));
        assert_eq!(all(&s, "RRULE:"), [sent], "{rule}");
    }
}

#[test]
fn a_date_off_its_rule_comes_before_the_series() {
    let s = Store::open_in_memory().unwrap();
    // A Wednesday.
    add(&s, "x", Some("2026-11-11"), None, Some("FREQ=WEEKLY;BYDAY=MO"));
    assert_eq!(all(&s, "DTSTART;VALUE=DATE:"), ["20261111", "20261116"]);
    assert_eq!(all(&s, "RRULE:"), ["", "FREQ=WEEKLY;BYDAY=MO"]);
}

#[test]
fn titles_are_escaped_and_long_lines_folded() {
    let s = Store::open_in_memory().unwrap();
    let title = format!("a,b;c\\d {}", "é😀".repeat(40));
    add(&s, &title, Some("2026-11-09"), None, None);
    assert_eq!(all(&s, "SUMMARY:"), [title.replace("a,b;c\\d", "a\\,b\\;c\\\\d")]);
    let feed = s.calendar(NOW, None).unwrap();
    assert!(feed.split("\r\n").all(|l| l.len() <= 75 && !l.contains('\n')));
}

#[test]
fn times_are_in_the_zone_given() {
    let s = Store::open_in_memory().unwrap();
    let id = add(&s, "Call", Some("2026-11-09"), None, None);
    let at_nine = Schedule {
        start: Some(day("2026-11-09")),
        time: Some(9 * 60),
        ..Default::default()
    };
    s.set_schedule(&id, &at_nine).unwrap();
    add(&s, "All day", Some("2026-11-10"), None, None);
    let zone = CalendarZone {
        name: "Europe/Paris".into(),
        definition: vec!["BEGIN:VTIMEZONE".into(), "END:VTIMEZONE".into()],
    };
    let feed = s.calendar(NOW, Some(&zone)).unwrap();
    assert!(
        feed.contains("X-WR-TIMEZONE:Europe/Paris\r\nBEGIN:VTIMEZONE\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\n")
    );
    assert!(feed.contains("DTSTART;TZID=Europe/Paris:20261109T090000\r\n"));
    assert!(feed.contains("DTEND;TZID=Europe/Paris:20261109T093000\r\n"));
    assert!(feed.contains("DTSTART;VALUE=DATE:20261110\r\n"));
}
