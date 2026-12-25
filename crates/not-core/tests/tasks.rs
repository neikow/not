//! Dates, views (smart lists), tags, order and migration from lists (ADR 0014).

use not_core::date::Date;
use not_core::{
    ALL_TASKS, INBOX, NewTask, Outline, Repeat, SOMEDAY_VIEW, Schedule, Snooze, Store, TODAY, Task, TaskSort,
    UPCOMING,
};
mod common;

use common::Log;

/// Sunday 8 November 2026.
fn today() -> Date {
    day("2026-11-08")
}

fn day(s: &str) -> Date {
    Date::parse(s).unwrap()
}

fn titles(tasks: &[Task]) -> Vec<&str> {
    tasks.iter().map(|t| t.title.as_str()).collect()
}

fn rows(outline: &Outline) -> Vec<String> {
    outline.open.iter().map(|r| r.task.title.clone()).collect()
}

fn open(s: &Store, view: &str) -> Vec<String> {
    rows(&s.view_outline(view, today()).unwrap())
}

fn add(s: &Store, view: &str, input: &str) -> String {
    s.quick_add(view, input, today(), &[]).unwrap()
}

fn find(s: &Store, title: &str) -> Task {
    s.all_tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.title == title)
        .unwrap()
}

// ---- dates -------------------------------------------------------------------------------------

#[test]
fn quick_add_applies_what_it_parses() {
    let s = Store::open_in_memory().unwrap();
    let id = add(&s, INBOX, "Buy milk tomorrow 9am #Groceries #home !1 by fri");
    let task = s.task_by_id(&id).unwrap();
    assert_eq!(task.title, "Buy milk");
    assert_eq!(task.start.as_deref(), Some("2026-11-09"));
    assert_eq!(task.time, Some(9 * 60));
    assert_eq!(task.deadline.as_deref(), Some("2026-11-13"));
    assert_eq!(task.priority, 3);
    assert_eq!(task.tags, ["groceries", "home"]);

    // Dismissed tokens stay in the title; a title of only tokens keeps its words.
    s.quick_add(INBOX, "Read tomorrow", today(), &["tomorrow".into()])
        .unwrap();
    add(&s, INBOX, "today");
    assert_eq!(open(&s, INBOX), ["today", "Read tomorrow"]);

    // One undo step takes the whole quick add back.
    assert!(s.undo().unwrap());
    assert_eq!(open(&s, INBOX), ["Read tomorrow"]);
}

#[test]
fn start_dates_hide_tasks_until_then() {
    let s = Store::open_in_memory().unwrap();
    add(&s, INBOX, "now");
    add(&s, INBOX, "later fri");
    add(&s, INBOX, "maybe someday");
    add(&s, INBOX, "late fri by today");
    assert_eq!(
        open(&s, INBOX),
        ["late", "now"],
        "a deadline that has come shows anyway"
    );
    assert_eq!(open(&s, UPCOMING), ["late", "later"]);
    assert_eq!(open(&s, SOMEDAY_VIEW), ["maybe"]);
    assert_eq!(open(&s, TODAY), ["late"]);
    // On Friday it shows again.
    let fri = rows(&s.view_outline(INBOX, day("2026-11-13")).unwrap());
    assert_eq!(fri, ["late", "later", "now"]);
}

#[test]
fn all_tasks_has_every_open_task() {
    let s = Store::open_in_memory().unwrap();
    let tagged = add(&s, INBOX, "tagged #home");
    let sub = add(&s, &tagged, "sub");
    add(&s, INBOX, "later fri");
    add(&s, INBOX, "maybe someday");
    let done = add(&s, INBOX, "done");
    s.set_completed(&done, true, today()).unwrap();
    for view in [INBOX, TODAY, UPCOMING, SOMEDAY_VIEW] {
        assert!(!open(&s, view).contains(&"tagged".to_owned()), "{view}");
    }
    let outline = s.view_outline(ALL_TASKS, today()).unwrap();
    let mut shown: Vec<_> = outline.open.iter().map(|r| r.task.title.as_str()).collect();
    shown.sort_unstable();
    assert_eq!(shown, ["later", "maybe", "sub", "tagged"]);
    let under = outline.open.iter().find(|r| r.task.id == sub).unwrap();
    assert_eq!(under.depth, 1, "under its task, not beside it");
    assert!(
        s.view_later(ALL_TASKS, today()).unwrap().is_empty(),
        "nothing is held back"
    );

    // It can be put in order, and a task added there gets no date or tag.
    let new = add(&s, ALL_TASKS, "new");
    let task = s.task_by_id(&new).unwrap();
    assert_eq!((task.start, task.someday, task.tags), (None, false, vec![]));
    s.move_in_view(ALL_TASKS, &tagged, Some(&new), today()).unwrap();
    assert_eq!(open(&s, ALL_TASKS)[..3], ["tagged", "sub", "new"]);
}

#[test]
fn schedules_and_priorities_can_be_changed_and_cleared() {
    let s = Store::open_in_memory().unwrap();
    let id = s.add_task(INBOX, "Pay rent", today()).unwrap();
    let parsed = s.parse_task("monthly on the 1st 10:00 by the 5th", today(), &[]);
    s.set_schedule(&id, &parsed.schedule).unwrap();
    s.set_priority(&id, 2).unwrap();
    let task = s.task_by_id(&id).unwrap();
    assert_eq!(
        (
            task.start.as_deref(),
            task.time,
            task.repeat.as_deref(),
            task.deadline.as_deref()
        ),
        (
            Some("2026-12-01"),
            Some(600),
            Some("FREQ=MONTHLY"),
            Some("2026-12-05")
        )
    );

    // Someday drops the start date and its time; the repeat stays on the deadline.
    s.set_schedule(
        &id,
        &Schedule {
            start: None,
            someday: true,
            ..parsed.schedule
        },
    )
    .unwrap();
    let task = s.task_by_id(&id).unwrap();
    assert!(task.someday && task.start.is_none() && task.time.is_none());
    assert_eq!(task.repeat.as_deref(), Some("FREQ=MONTHLY"));

    s.set_schedule(&id, &Schedule::default()).unwrap();
    s.set_priority(&id, 0).unwrap();
    let task = s.task_by_id(&id).unwrap();
    assert_eq!(
        (
            task.start,
            task.time,
            task.deadline,
            task.repeat,
            task.someday,
            task.priority
        ),
        (None, None, None, None, false, 0)
    );
    assert!(s.set_priority(&id, 4).is_err());
}

#[test]
fn completing_a_repeating_task_moves_it_on() {
    let s = Store::open_in_memory().unwrap();
    let id = s
        .quick_add(
            INBOX,
            "Water plants 1/11 every 2 days #home by 3/11",
            day("2026-11-01"),
            &[],
        )
        .unwrap();
    let sub = s.add_task(&id, "Balcony", today()).unwrap();
    s.set_notes(&id, "Use the green can").unwrap();
    s.set_completed(&sub, true, today()).unwrap();

    // Starts 1 Nov, done late on 8 Nov: next is after today on the 2-day rhythm; the deadline
    // keeps its two days' lead.
    s.set_completed(&id, true, today()).unwrap();
    let task = s.task_by_id(&id).unwrap();
    assert_eq!(task.start.as_deref(), Some("2026-11-09"));
    assert_eq!(task.deadline.as_deref(), Some("2026-11-11"));
    assert_eq!(task.completed_at, None);
    assert_eq!(
        s.task_by_id(&sub).unwrap().completed_at,
        None,
        "subtasks start over"
    );

    // This occurrence is kept as a completed copy, without the repeat.
    let outline = s.view_outline("#home", today()).unwrap();
    let done = &outline.completed[0].task;
    assert_eq!(
        (done.title.as_str(), done.start.as_deref(), done.repeat.as_deref()),
        ("Water plants", Some("2026-11-01"), None)
    );
    assert_eq!(done.notes, "Use the green can");
    assert_eq!(done.tags, ["home"]);

    assert!(s.undo().unwrap());
    assert_eq!(s.task_by_id(&id).unwrap().start.as_deref(), Some("2026-11-01"));
}

/// A task with this start, deadline and repeat rule.
fn repeating(s: &Store, start: Option<&str>, deadline: Option<&str>, rule: &str) -> String {
    let id = s.add_task(INBOX, "Pay rent", today()).unwrap();
    let schedule = Schedule {
        start: start.map(day),
        deadline: deadline.map(day),
        repeat: Some(Repeat::parse_rrule(rule).unwrap()),
        ..Default::default()
    };
    s.set_schedule(&id, &schedule).unwrap();
    id
}

/// Completes the task on its date `times` times; the dates it goes to.
fn dates_after(s: &Store, id: &str, times: usize) -> Vec<String> {
    let date = || {
        let t = s.task_by_id(id).unwrap();
        t.start.or(t.deadline).unwrap()
    };
    (0..times)
        .map(|_| {
            s.set_completed(id, true, day(&date())).unwrap();
            date()
        })
        .collect()
}

fn rule_of(s: &Store, id: &str) -> String {
    s.task_by_id(id).unwrap().repeat.unwrap()
}

#[test]
fn month_end_repeats_do_not_drift() {
    let s = Store::open_in_memory().unwrap();
    let id = repeating(&s, Some("2027-01-31"), None, "FREQ=MONTHLY");
    assert_eq!(
        dates_after(&s, &id, 4),
        ["2027-02-28", "2027-03-31", "2027-04-30", "2027-05-31"]
    );
    let id = repeating(&s, Some("2027-01-30"), None, "FREQ=MONTHLY");
    assert_eq!(dates_after(&s, &id, 2), ["2027-02-28", "2027-03-30"]);
    let id = repeating(&s, Some("2026-12-31"), None, "FREQ=MONTHLY;INTERVAL=2");
    assert_eq!(
        dates_after(&s, &id, 3),
        ["2027-02-28", "2027-04-30", "2027-06-30"]
    );
    assert_eq!(dates_after(&s, &id, 1), ["2027-08-31"]);
    let id = repeating(&s, Some("2028-02-29"), None, "FREQ=YEARLY");
    assert_eq!(
        dates_after(&s, &id, 4),
        ["2029-02-28", "2030-02-28", "2031-02-28", "2032-02-29"]
    );
    // Only a deadline: it counts from that.
    let id = repeating(&s, None, Some("2027-01-31"), "FREQ=MONTHLY");
    assert_eq!(dates_after(&s, &id, 2), ["2027-02-28", "2027-03-31"]);
    // Typed.
    let id = add(&s, INBOX, "rent 31/1/2027 every month");
    assert_eq!(dates_after(&s, &id, 2), ["2027-02-28", "2027-03-31"]);
    // Counted from the day it's done, no day of the month is meant.
    let id = repeating(&s, Some("2027-01-31"), None, "FREQ=MONTHLY;X-FROM=COMPLETION");
    assert_eq!(dates_after(&s, &id, 2), ["2027-02-28", "2027-03-28"]);
}

#[test]
fn a_month_end_repeat_keeps_the_days_to_its_deadline() {
    let s = Store::open_in_memory().unwrap();
    let id = repeating(&s, Some("2027-01-31"), Some("2027-02-02"), "FREQ=MONTHLY");
    for (start, deadline) in [("2027-02-28", "2027-03-02"), ("2027-03-31", "2027-04-02")] {
        dates_after(&s, &id, 1);
        let t = s.task_by_id(&id).unwrap();
        assert_eq!(
            (t.start.as_deref(), t.deadline.as_deref()),
            (Some(start), Some(deadline))
        );
    }
}

#[test]
fn a_repeat_means_the_day_the_user_moved_it_to() {
    let s = Store::open_in_memory().unwrap();
    let ids = |id: &str| [id.to_owned()];
    let id = repeating(&s, Some("2027-01-31"), None, "FREQ=MONTHLY");
    dates_after(&s, &id, 1);
    let kept = rule_of(&s, &id);

    // Saved again on the same day, as the apps (its rule) and the web (its words) do.
    for rule in [kept.as_str(), "FREQ=MONTHLY"] {
        let same = Schedule {
            start: Some(day("2027-02-28")),
            time: Some(540),
            repeat: Some(Repeat::parse_rrule(rule).unwrap()),
            ..Default::default()
        };
        s.set_schedule(&id, &same).unwrap();
        assert_eq!(rule_of(&s, &id), kept);
    }
    // Put off within its day.
    s.snooze(&ids(&id), Snooze::ThisEvening, day("2027-02-28"), 600)
        .unwrap();
    assert_eq!(rule_of(&s, &id), kept);

    // Moved, with the rule the app read before: even to a day that could be the 31st cut short.
    let moved = Schedule {
        start: Some(day("2027-04-30")),
        repeat: Some(Repeat::parse_rrule(&kept).unwrap()),
        ..Default::default()
    };
    s.set_schedule(&id, &moved).unwrap();
    assert_eq!(dates_after(&s, &id, 1), ["2027-05-30"]);

    s.reschedule(&ids(&id), Some(day("2027-06-15"))).unwrap();
    assert_eq!(rule_of(&s, &id), "FREQ=MONTHLY");
    assert_eq!(dates_after(&s, &id, 1), ["2027-07-15"]);
    s.reschedule(&ids(&id), Some(day("2027-08-31"))).unwrap();
    assert_eq!(dates_after(&s, &id, 2), ["2027-09-30", "2027-10-31"]);
}

#[test]
fn a_month_end_repeat_syncs_and_undoes_with_its_day() {
    let mut log = Log::default();
    let mac = Store::open_in_memory().unwrap();
    let phone = Store::open_in_memory().unwrap();
    let id = repeating(&mac, Some("2027-01-31"), None, "FREQ=MONTHLY");
    log.sync(&mac);
    log.sync(&phone);
    assert_eq!(dates_after(&phone, &id, 1), ["2027-02-28"]);
    phone.undo().unwrap();
    assert_eq!(
        phone.task_by_id(&id).unwrap().start.as_deref(),
        Some("2027-01-31")
    );
    assert_eq!(dates_after(&phone, &id, 1), ["2027-02-28"]);
    log.sync(&phone);
    log.sync(&mac);
    assert_eq!(dates_after(&mac, &id, 1), ["2027-03-31"]);
}

#[test]
fn a_repeating_task_logs_its_subtasks_with_each_occurrence() {
    let s = Store::open_in_memory().unwrap();
    let id = add(&s, INBOX, "Review the week every sun");
    let inbox = s.add_task(&id, "Clear inbox", today()).unwrap();
    let plan = s.add_task(&id, "Plan week", today()).unwrap();
    let deep = s.add_task(&plan, "Pick three goals", today()).unwrap();
    s.set_completed(&inbox, true, today()).unwrap();
    s.set_completed(&deep, true, today()).unwrap();

    s.set_completed(&id, true, today()).unwrap();

    // The task starts over with every subtask open, in the same order.
    let titles = |id: &str| -> Vec<(String, bool)> {
        s.subtasks(id)
            .unwrap()
            .into_iter()
            .map(|t| (t.title, t.completed_at.is_some()))
            .collect()
    };
    assert_eq!(
        titles(&id),
        [("Clear inbox".into(), false), ("Plan week".into(), false)]
    );
    assert_eq!(titles(&plan), [("Pick three goals".into(), false)]);

    // The occurrence kept in the log has them as they were when it was done.
    let outline = s.view_outline(INBOX, today()).unwrap();
    let logged: Vec<(String, u32, bool)> = outline
        .completed
        .iter()
        .map(|r| (r.task.title.clone(), r.depth, r.task.completed_at.is_some()))
        .collect();
    assert_eq!(
        logged,
        [
            ("Review the week".into(), 0, true),
            ("Clear inbox".into(), 1, true),
            ("Plan week".into(), 1, false),
            ("Pick three goals".into(), 2, true),
        ]
    );

    // One step to undo, and the occurrence's copies go with it.
    assert!(s.undo().unwrap());
    assert_eq!(s.all_tasks().unwrap().len(), 4);
    assert!(s.task_by_id(&inbox).unwrap().completed_at.is_some());
}

#[test]
fn repeating_subtasks_under_a_repeating_task_dont_pile_up() {
    let s = Store::open_in_memory().unwrap();
    let id = add(&s, INBOX, "Chores every week");
    let sub = add(&s, &id, "Water plants today every day");
    // Done twice this week: two logged occurrences under the parent.
    s.set_completed(&sub, true, today()).unwrap();
    s.set_completed(&sub, true, day("2026-11-09")).unwrap();
    assert_eq!(s.subtasks(&id).unwrap().len(), 3);

    s.set_completed(&id, true, today()).unwrap();

    // The week starts over with just the one repeating subtask; its log goes with the week's.
    let open: Vec<String> = s.subtasks(&id).unwrap().into_iter().map(|t| t.title).collect();
    assert_eq!(open, ["Water plants"]);
    assert!(s.task_by_id(&sub).unwrap().repeat.is_some());
    let outline = s.view_outline(INBOX, today()).unwrap();
    let done = &outline.completed[0];
    assert_eq!(
        (done.task.title.as_str(), done.subtasks, done.subtasks_done),
        ("Chores", 3, 2)
    );
}

#[test]
fn dated_subtasks_move_on_with_their_repeating_task() {
    let s = Store::open_in_memory().unwrap();
    let id = s
        .quick_add(INBOX, "Trip prep 1/11 every week", day("2026-11-01"), &[])
        .unwrap();
    let sub = s
        .quick_add(&id, "Pack 2/11 by 3/11", day("2026-11-01"), &[])
        .unwrap();
    s.set_completed(&id, true, day("2026-11-02")).unwrap();
    assert_eq!(s.task_by_id(&id).unwrap().start.as_deref(), Some("2026-11-08"));
    let sub = s.task_by_id(&sub).unwrap();
    assert_eq!(
        (sub.start.as_deref(), sub.deadline.as_deref()),
        (Some("2026-11-09"), Some("2026-11-10"))
    );
}

#[test]
fn repeats_from_completion_and_on_nth_weekdays() {
    let s = Store::open_in_memory().unwrap();
    let cut = s
        .quick_add(INBOX, "Haircut every 4 weeks after done", day("2026-10-01"), &[])
        .unwrap();
    s.set_completed(&cut, true, today()).unwrap();
    assert_eq!(s.task_by_id(&cut).unwrap().start.as_deref(), Some("2026-12-06"));

    let review = add(&s, INBOX, "Review every last friday");
    assert_eq!(
        s.task_by_id(&review).unwrap().start.as_deref(),
        Some("2026-11-27")
    );
    s.set_completed(&review, true, today()).unwrap();
    assert_eq!(
        s.task_by_id(&review).unwrap().start.as_deref(),
        Some("2026-12-25")
    );
}

#[test]
fn reschedule_moves_what_slipped_in_one_step() {
    let s = Store::open_in_memory().unwrap();
    let a = s.quick_add(INBOX, "a 3/11 9am", day("2026-11-01"), &[]).unwrap();
    let b = s
        .quick_add(INBOX, "b 5/11 by 20/11", day("2026-11-01"), &[])
        .unwrap();
    add(&s, INBOX, "c");
    let overdue: Vec<String> = s
        .view_outline(TODAY, today())
        .unwrap()
        .open
        .iter()
        .filter(|r| r.task.start.as_deref().is_some_and(|d| d < "2026-11-08"))
        .map(|r| r.task.id.clone())
        .collect();
    assert_eq!(overdue.len(), 2);
    s.reschedule(&overdue, Some(today())).unwrap();
    let (a, b) = (s.task_by_id(&a).unwrap(), s.task_by_id(&b).unwrap());
    assert_eq!(
        (a.start.as_deref(), a.time),
        (Some("2026-11-08"), Some(540)),
        "time kept"
    );
    assert_eq!(b.deadline.as_deref(), Some("2026-11-20"), "deadline kept");
    assert!(s.undo().unwrap());
    assert_eq!(s.task_by_id(&a.id).unwrap().start.as_deref(), Some("2026-11-03"));
    assert_eq!(s.task_by_id(&b.id).unwrap().start.as_deref(), Some("2026-11-05"));
}

#[test]
fn today_spans_tags_and_skips_done_parents() {
    let s = Store::open_in_memory().unwrap();
    add(&s, INBOX, "later next week");
    s.quick_add(INBOX, "overdue 3/11 #work", day("2026-11-01"), &[])
        .unwrap();
    add(&s, INBOX, "low today !3");
    add(&s, INBOX, "high today !1");
    add(&s, INBOX, "early today at 8 #work");
    add(&s, INBOX, "due by today");
    let done = add(&s, INBOX, "done today");
    s.set_completed(&done, true, today()).unwrap();
    let parent = add(&s, INBOX, "parent today");
    let child = s.add_task(&parent, "child", today()).unwrap();
    s.set_schedule(&child, &s.parse_task("today", today(), &[]).schedule)
        .unwrap();
    s.set_completed(&parent, true, today()).unwrap();

    assert_eq!(open(&s, TODAY), ["overdue", "early", "high", "low", "due"]);
    // A task added in Today starts today.
    let id = s.add_task(TODAY, "new", today()).unwrap();
    assert_eq!(s.task_by_id(&id).unwrap().start.as_deref(), Some("2026-11-08"));
}

#[test]
fn tasks_anywhere_under_a_completed_one_do_not_ring() {
    let s = Store::open_in_memory().unwrap();
    let timed =
        |s: &Store| -> Vec<String> { s.timed_tasks().unwrap().into_iter().map(|t| t.title).collect() };
    let under = |parent: &str, input: &str| s.quick_add(parent, input, today(), &[]).unwrap();
    add(&s, INBOX, "other tomorrow 8am");
    let top = add(&s, INBOX, "top");
    let child = under(&top, "child tomorrow 11am");
    let grandchild = under(&child, "grandchild tomorrow 9am");
    under(&grandchild, "deepest tomorrow 10am");
    let all = ["other", "grandchild", "deepest", "child"];
    assert_eq!(timed(&s), all, "soonest first");
    assert!(!s.is_done(&grandchild).unwrap());

    s.set_completed(&top, true, today()).unwrap();
    assert_eq!(timed(&s), ["other"]);
    assert!(s.is_done(&top).unwrap() && s.is_done(&grandchild).unwrap());
    s.set_completed(&top, false, today()).unwrap();
    assert_eq!(timed(&s), all);
    // Done in the middle: only what's below it is silent.
    s.set_completed(&grandchild, true, today()).unwrap();
    assert_eq!(timed(&s), ["other", "child"]);
    assert!(s.is_done(&grandchild).unwrap() && !s.is_done(&child).unwrap());
    assert!(matches!(s.is_done("999@1"), Err(not_core::Error::NotFound(_))));
}

#[test]
fn concurrent_schedule_edits_merge() {
    let mut log = Log::default();
    let mac = Store::open_in_memory().unwrap();
    let phone = Store::open_in_memory().unwrap();
    let id = add(&mac, INBOX, "Dentist");
    log.sync(&mac);
    log.sync(&phone);

    phone.set_priority(&id, 3).unwrap();
    mac.set_schedule(&id, &mac.parse_task("fri 10am", today(), &[]).schedule)
        .unwrap();
    log.sync(&mac);
    log.sync(&phone);
    log.sync(&mac);
    for s in [&mac, &phone] {
        let task = s.task_by_id(&id).unwrap();
        assert_eq!(
            (task.start.as_deref(), task.time, task.priority),
            (Some("2026-11-13"), Some(600), 3)
        );
    }
}

// ---- views ---------------------------------------------------------------------------------------

#[test]
fn saved_views_filter_and_give_new_tasks_what_they_show() {
    let s = Store::open_in_memory().unwrap();
    add(&s, INBOX, "report #work !1");
    add(&s, INBOX, "slides #work");
    add(&s, INBOX, "milk #groceries");
    add(&s, INBOX, "bills #home !1");
    let urgent = s.create_view("Urgent work", "#work !1 or #home !1").unwrap();
    let work = s.create_view("Work", "#work").unwrap();
    assert!(s.create_view("Bad", "#work or").is_err());
    assert!(s.check_query("!7").is_err());
    assert_eq!(s.count_query("#work", today()).unwrap(), 2);

    assert_eq!(open(&s, &urgent), ["bills", "report"]);
    assert_eq!(open(&s, &work), ["slides", "report"]);
    assert_eq!(
        open(&s, INBOX),
        Vec::<String>::new(),
        "tagged tasks aren't in the Inbox"
    );

    let id = add(&s, &urgent, "deploy");
    let task = s.task_by_id(&id).unwrap();
    assert_eq!((task.tags.clone(), task.priority), (vec!["work".to_owned()], 3));
    // What's typed adds to the view's tags.
    let id = add(&s, &work, "call #phone");
    assert_eq!(s.task_by_id(&id).unwrap().tags, ["phone", "work"]);

    let views = s.views(today()).unwrap();
    let names: Vec<_> = views.iter().map(|v| (v.title.as_str(), v.open_count)).collect();
    assert_eq!(
        names,
        [
            ("Inbox", 0),
            ("Today", 0),
            ("Upcoming", 0),
            ("Someday", 0),
            ("All tasks", 6),
            ("Urgent work", 3),
            ("Work", 4)
        ]
    );
    s.move_view(&work, Some(&urgent)).unwrap();
    s.update_view(&urgent, "Fires", "!1").unwrap();
    let titles: Vec<_> = s.views(today()).unwrap().into_iter().map(|v| v.title).collect();
    assert_eq!(&titles[5..], ["Work", "Fires"]);
    s.delete_view(&work).unwrap();
    assert_eq!(s.views(today()).unwrap().len(), 6);
    assert!(s.undo().unwrap());
    assert_eq!(s.views(today()).unwrap().len(), 7);

    // A tag can be browsed without saving a view.
    assert_eq!(open(&s, "#groceries"), ["milk"]);
}

#[test]
fn subtasks_inherit_tags_and_show_under_their_parent() {
    let s = Store::open_in_memory().unwrap();
    let trip = add(&s, INBOX, "Trip #travel");
    s.add_task(&trip, "passport", today()).unwrap();
    let visa = s.add_task(&trip, "visa", today()).unwrap();
    let today_sub = s.add_task(&trip, "book today", today()).unwrap();
    s.set_schedule(&today_sub, &s.parse_task("today", today(), &[]).schedule)
        .unwrap();

    assert_eq!(open(&s, "#travel"), ["Trip", "passport", "visa", "book today"]);
    assert_eq!(open(&s, INBOX), Vec::<String>::new());
    // On its own when its parent doesn't show.
    assert_eq!(open(&s, TODAY), ["book today"]);

    // Out from under its parent it keeps the tags it had through it.
    assert!(s.outdent_task(&visa).unwrap());
    assert_eq!(s.task_by_id(&visa).unwrap().tags, ["travel"]);
    assert!(open(&s, "#travel").contains(&"visa".to_owned()));
}

#[test]
fn each_view_keeps_its_own_order() {
    let s = Store::open_in_memory().unwrap();
    let work = s.create_view("Work", "#work").unwrap();
    let c = add(&s, INBOX, "c #work");
    let b = add(&s, INBOX, "b #work !1");
    let a = add(&s, INBOX, "a #work");
    assert_eq!(open(&s, &work), ["a", "b", "c"], "newest first");
    s.move_in_view(&work, &a, None, today()).unwrap();
    assert_eq!(open(&s, &work), ["b", "c", "a"]);
    assert_eq!(
        open(&s, "#work"),
        ["a", "b", "c"],
        "another view's order is untouched"
    );

    // A task new to the view comes first.
    let d = add(&s, INBOX, "d #work");
    assert_eq!(open(&s, &work), ["d", "b", "c", "a"]);
    s.move_in_view(&work, &d, Some(&a), today()).unwrap();
    assert_eq!(open(&s, &work), ["b", "c", "d", "a"]);
    assert!(s.move_in_view(&work, &c, Some("nope"), today()).is_err());

    // Indenting goes under the task shown above, wherever it is in the tree.
    assert!(s.indent_in_view(&work, &d, today()).unwrap());
    assert_eq!(open(&s, &work), ["b", "c", "d", "a"]);
    assert_eq!(s.task_by_id(&d).unwrap().parent_id.as_deref(), Some(c.as_str()));
    assert!(s.outdent_in_view(&work, &d).unwrap());
    assert_eq!(open(&s, &work), ["b", "c", "d", "a"], "right after its parent");
    assert!(s.undo().unwrap());
    assert_eq!(
        s.task_by_id(&d).unwrap().parent_id.as_deref(),
        Some(c.as_str()),
        "one undo step"
    );
    let _ = b;
}

#[test]
fn views_sort_and_dragging_takes_over() {
    let s = Store::open_in_memory().unwrap();
    for input in [
        "walk dog",
        "Call mum fri !1",
        "bins tomorrow",
        "Taxes tomorrow 9am !3",
    ] {
        add(&s, INBOX, input);
    }
    let walk = find(&s, "walk dog");
    s.add_task(&walk.id, "z leash", today()).unwrap();
    s.add_task(&walk.id, "a treats", today()).unwrap();
    // Inbox hides what starts later; browse everything with `all`.
    let v = s.create_view("All", "untagged all").unwrap();
    assert_eq!(s.view_sort(&v), TaskSort::Manual);
    assert_eq!(
        open(&s, &v),
        ["Taxes", "bins", "Call mum", "walk dog", "z leash", "a treats"]
    );

    s.set_view_sort(&v, TaskSort::Due).unwrap();
    assert_eq!(
        open(&s, &v),
        ["Taxes", "bins", "Call mum", "walk dog", "z leash", "a treats"]
    );
    s.set_view_sort(&v, TaskSort::Priority).unwrap();
    assert_eq!(
        open(&s, &v),
        ["Call mum", "Taxes", "bins", "walk dog", "z leash", "a treats"]
    );
    s.set_view_sort(&v, TaskSort::Title).unwrap();
    assert_eq!(
        open(&s, &v),
        ["bins", "Call mum", "Taxes", "walk dog", "a treats", "z leash"]
    );

    // Dragging takes over the order shown, as one undo step.
    let bins = find(&s, "bins");
    s.move_in_view(&v, &bins.id, None, today()).unwrap();
    assert_eq!(s.view_sort(&v), TaskSort::Manual);
    assert_eq!(
        open(&s, &v),
        ["Call mum", "Taxes", "walk dog", "a treats", "z leash", "bins"]
    );
    assert!(s.undo().unwrap());
    assert_eq!(s.view_sort(&v), TaskSort::Title);

    assert_eq!(s.view_sort(TODAY), TaskSort::Due);
    assert_eq!(s.view_sort(UPCOMING), TaskSort::Due);
    assert!(s.set_view_sort(UPCOMING, TaskSort::Title).is_err());
    s.set_view_sort(INBOX, TaskSort::Title).unwrap();
    assert_eq!(s.views(today()).unwrap()[0].sort, TaskSort::Title);
}

#[test]
fn upcoming_lists_future_tasks_soonest_first() {
    let s = Store::open_in_memory().unwrap();
    for input in [
        "later next month",
        "dentist fri 10am",
        "bins tomorrow",
        "overdue yesterday",
        "undated",
        "call fri 9am",
        "report by 20/11",
    ] {
        add(&s, INBOX, input);
    }
    assert_eq!(open(&s, UPCOMING), ["bins", "call", "dentist", "report", "later"]);
}

// ---- tags ----------------------------------------------------------------------------------------

#[test]
fn tags_can_be_listed_renamed_and_deleted() {
    let s = Store::open_in_memory().unwrap();
    add(&s, INBOX, "a #work #urgent");
    let b = add(&s, INBOX, "b #work");
    add(&s, INBOX, "c #job");
    s.set_completed(&b, true, today()).unwrap();
    let v = s.create_view("Work", "#work !1 or -#work").unwrap();
    let tags: Vec<_> = s
        .tags()
        .unwrap()
        .into_iter()
        .map(|t| (t.name, t.open_count))
        .collect();
    assert_eq!(
        tags,
        [("job".into(), 1), ("urgent".into(), 1), ("work".into(), 1)]
    );

    s.rename_tag("work", "job").unwrap();
    assert_eq!(find(&s, "a").tags, ["job", "urgent"]);
    assert_eq!(find(&s, "c").tags, ["job"]);
    let query = s
        .views(today())
        .unwrap()
        .into_iter()
        .find(|x| x.id == v)
        .unwrap()
        .query;
    assert_eq!(query, "#job !1 or -#job");
    assert!(s.undo().unwrap());
    assert_eq!(find(&s, "a").tags, ["urgent", "work"]);

    s.delete_tag("#urgent").unwrap();
    assert_eq!(find(&s, "a").tags, ["work"]);
    s.set_tags(&find(&s, "a").id, &["Side Project".into(), "".into()])
        .unwrap();
    assert_eq!(find(&s, "a").tags, ["side-project"]);
}

// ---- archive, search, export ---------------------------------------------------------------------

#[test]
fn completed_tasks_leave_their_list_after_a_day() {
    let s = Store::open_in_memory().unwrap();
    let old = add(&s, INBOX, "old #home");
    s.add_task(&old, "old.1", today()).unwrap();
    let recent = add(&s, INBOX, "recent");
    add(&s, INBOX, "open #home");
    s.set_completed(&old, true, today()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    s.set_completed(&recent, true, today()).unwrap();

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    assert_eq!(
        s.view_outline_at("#home", today(), now).unwrap().completed.len(),
        2
    );

    let later = now + not_core::ARCHIVE_AFTER_MS + 1000;
    assert!(
        s.view_outline_at("#home", today(), later)
            .unwrap()
            .completed
            .is_empty()
    );
    assert_eq!(titles(&s.logbook(10).unwrap()), ["recent", "old"]);

    s.set_completed(&old, false, today()).unwrap();
    assert_eq!(s.view_outline_at("#home", today(), later).unwrap().open.len(), 3);
}

#[test]
fn a_done_view_keeps_completed_tasks_of_any_age() {
    let s = Store::open_in_memory().unwrap();
    let old = add(&s, INBOX, "old #home");
    s.add_task(&old, "old.1", today()).unwrap();
    let work = add(&s, INBOX, "report #work");
    add(&s, INBOX, "open #home");
    s.set_completed(&old, true, today()).unwrap();
    s.set_completed(&work, true, today()).unwrap();
    let done_home = s.create_view("Home archive", "done #home").unwrap();
    let not_done = s.create_view("Open home", "#home -done").unwrap();

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let later = now + not_core::ARCHIVE_AFTER_MS + 1000;
    let outline = s.view_outline_at(&done_home, today(), later).unwrap();
    assert!(outline.open.is_empty(), "a done view lists no open tasks");
    assert_eq!(
        outline
            .completed
            .iter()
            .map(|r| r.task.title.as_str())
            .collect::<Vec<_>>(),
        ["old", "old.1"],
        "completed long ago, with its subtask, and only #home"
    );
    let views = s.views(today()).unwrap();
    assert_eq!(views.iter().find(|v| v.id == done_home).unwrap().open_count, 0);

    let outline = s.view_outline_at(&not_done, today(), later).unwrap();
    assert_eq!(outline.open.len(), 1);
    assert!(outline.completed.is_empty());

    s.set_completed(&old, false, today()).unwrap();
    assert!(
        s.view_outline_at(&done_home, today(), later)
            .unwrap()
            .completed
            .is_empty()
    );
    assert!(s.check_query("-done").is_ok());
}

#[test]
fn search_finds_tasks_by_title_notes_and_tags() {
    let s = Store::open_in_memory().unwrap();
    let milk = add(&s, INBOX, "Oat milk #groceries");
    let crepes = s.add_task(INBOX, "Crêpes for Sunday", today()).unwrap();
    s.set_notes(&crepes, "need MILK and eggs").unwrap();
    add(&s, INBOX, "Été plans");
    s.set_completed(&milk, true, today()).unwrap();

    assert_eq!(
        titles(&s.search_tasks("milk", 10).unwrap()),
        ["Crêpes for Sunday", "Oat milk"]
    );
    assert_eq!(
        titles(&s.search_tasks("milk eggs", 10).unwrap()),
        ["Crêpes for Sunday"]
    );
    assert_eq!(titles(&s.search_tasks("#groceries", 10).unwrap()), ["Oat milk"]);
    assert_eq!(titles(&s.search_tasks("été", 10).unwrap()), ["Été plans"]);
    assert!(s.search_tasks("  ", 10).unwrap().is_empty());
}

#[test]
fn export_and_backup_carry_everything() {
    let s = Store::open_in_memory().unwrap();
    s.create_view("Home", "#home").unwrap();
    add(&s, INBOX, "bins tomorrow 7am #home by fri");
    let json: serde_json::Value = serde_json::from_str(&s.export_json(today()).unwrap()).unwrap();
    assert_eq!(json["tasks"][0]["time"], "07:00");
    assert_eq!(json["tasks"][0]["tags"][0], "home");
    assert_eq!(json["tasks"][0]["deadline"], "2026-11-13");
    assert_eq!(json["views"][0]["query"], "#home");

    let fresh = Store::open_in_memory().unwrap();
    fresh.restore_backup(&s.backup().unwrap()).unwrap();
    assert_eq!(fresh.all_tasks().unwrap(), s.all_tasks().unwrap());
    assert!(fresh.restore_backup(b"hello").is_err());
}

#[test]
fn export_carries_habits_notes_and_workouts() {
    let s = Store::open_in_memory().unwrap();
    let run = s.create_habit("Run", 1, 0b0010101).unwrap();
    s.update_habit(&run, "Run", 2, 0b0010101, not_core::Period::Week)
        .unwrap();
    s.log_habit(&run, "2026-11-02", 1).unwrap();
    s.log_habit(&run, "2026-11-05", 2).unwrap();
    s.log_habit(&run, "2026-11-06", 1).unwrap();
    s.log_habit(&run, "2026-11-06", -1).unwrap();
    s.log_habit(&run, "2026-11-20", 1).unwrap(); // after `today`: not exported

    let trips = s.create_folder(None, "Trips").unwrap();
    let note = s.create_note(Some(&trips), "Lisbon\n- [ ] tram 28").unwrap();
    s.set_note_pinned(&note, true).unwrap();

    let w = s.create_workout("2026-11-07", "Push").unwrap();
    s.pin_workout("Push", "strength").unwrap();
    s.add_exercise(&w, "Bench press", "60kg x 8 x 3").unwrap();

    let json: serde_json::Value = serde_json::from_str(&s.export_json(today()).unwrap()).unwrap();
    assert_eq!(json["format"], "not-export");
    assert_eq!(json["exported_on"], "2026-11-08");

    let habit = &json["habits"][0];
    assert_eq!(habit["title"], "Run");
    assert_eq!(habit["goal"], 2);
    assert_eq!(habit["period"], "week");
    assert_eq!(habit["weekdays"], 0b1111111, "a weekly goal counts on any day");
    assert_eq!(
        habit["check_ins"],
        serde_json::json!([
            { "date": "2026-11-02", "count": 1 },
            { "date": "2026-11-05", "count": 2 },
        ]),
        "days with no check-ins left (an undone one too), future days left out"
    );

    assert_eq!(json["folders"][0]["title"], "Trips");
    let exported = &json["notes"][0];
    assert_eq!(exported["folder_id"], trips.as_str());
    assert_eq!(exported["title"], "Lisbon");
    assert_eq!(exported["pinned"], true);
    assert_eq!(exported["markdown"], "Lisbon\n- [ ] tram 28");

    let workout = &json["workouts"][0];
    assert_eq!(workout["date"], "2026-11-07");
    assert_eq!(workout["title"], "Push");
    assert_eq!(
        workout["exercises"],
        serde_json::json!([{ "name": "Bench press", "sets": "60kg x 8 x 3" }])
    );
    assert_eq!(
        json["workout_pins"],
        serde_json::json!([{ "title": "Push", "icon": "strength" }])
    );
}

// ---- migration -------------------------------------------------------------------------------------

/// A backup from before ADR 0014: Inbox "inbox task" (Inbox sorted by priority); list Groceries
/// (`3@5224642129793439165`) with open milk (subtask oat), eggs and completed bread; list "Work
/// Stuff" (`6@…`, sorted by title) with "report" (Fri, !1) and "agenda"; deleted list Old.
const LEGACY: &[u8] = include_bytes!("fixtures/lists-before-0014.backup");
const GROCERIES: &str = "3@5224642129793439165";
const WORK: &str = "6@5224642129793439165";

#[test]
fn lists_become_tags_and_saved_views() {
    let s = Store::open_in_memory().unwrap();
    s.restore_backup(LEGACY).unwrap();

    let views: Vec<_> = s
        .views(today())
        .unwrap()
        .into_iter()
        .filter(|v| !v.built_in)
        .map(|v| (v.id, v.title, v.query, v.sort))
        .collect();
    assert_eq!(
        views,
        [
            (
                GROCERIES.into(),
                "Groceries".into(),
                "#groceries".into(),
                TaskSort::Manual
            ),
            (
                WORK.into(),
                "Work Stuff".into(),
                "#work-stuff".into(),
                TaskSort::Title
            ),
        ],
        "same ids, so share links and widgets keep working"
    );
    assert_eq!(open(&s, GROCERIES), ["milk", "oat", "eggs"], "the list's order");
    // Completed, and tagged like the list it was in. (Whether it still shows under the view or has
    // moved to the archive depends on how long ago the fixture was made, so that's not asserted.)
    let bread = find(&s, "bread");
    assert!(bread.completed_at.is_some());
    assert_eq!(bread.tags, ["groceries"]);
    // Due dates became start dates, so a task due later waits in Upcoming until then.
    assert_eq!(open(&s, WORK), ["agenda"]);
    assert_eq!(find(&s, "report").start.as_deref(), Some("2026-11-13"));
    assert_eq!(open(&s, UPCOMING), ["report"]);
    assert_eq!(open(&s, INBOX), ["inbox task"]);
    assert_eq!(s.view_sort(INBOX), TaskSort::Priority);
    assert!(!s.all_tasks().unwrap().iter().any(|t| t.title == "gone"));
    assert_eq!(
        find(&s, "oat").tags,
        Vec::<String>::new(),
        "subtasks inherit instead"
    );
    assert!(!s.can_undo(), "migration isn't undoable");
}

#[test]
fn devices_migrating_at_once_converge() {
    let mut log = Log::default();
    let (mac, phone) = (Store::open_in_memory().unwrap(), Store::open_in_memory().unwrap());
    // Both get the old data (one of them through sync before migrating isn't possible: each
    // migrates on import), then sync.
    mac.restore_backup(LEGACY).unwrap();
    phone.restore_backup(LEGACY).unwrap();
    log.sync(&mac);
    log.sync(&phone);
    log.sync(&mac);
    assert_eq!(mac.all_tasks().unwrap(), phone.all_tasks().unwrap());
    let ids = |s: &Store| -> Vec<String> { s.views(today()).unwrap().into_iter().map(|v| v.id).collect() };
    assert_eq!(ids(&mac), ids(&phone));
    assert_eq!(ids(&mac).len(), 7, "one view per list, no duplicates");
    assert_eq!(open(&mac, GROCERIES), open(&phone, GROCERIES));
}

// ---- snooze, paste, progress, logbook -----------------------------------------------------------

#[test]
fn snoozing_puts_tasks_off() {
    use not_core::Snooze;
    let s = Store::open_in_memory().unwrap();
    let a = add(&s, INBOX, "a today 9am");
    let b = add(&s, INBOX, "b");
    let ids = [a.clone(), b.clone()];
    let at = |id: &str| {
        let t = s.task_by_id(id).unwrap();
        (t.start.unwrap_or_default(), t.time)
    };
    // Sunday 10:10.
    s.snooze(&ids, Snooze::LaterToday, today(), 610).unwrap();
    assert_eq!(at(&a), ("2026-11-08".into(), Some(13 * 60 + 30)));
    assert_eq!(at(&b), ("2026-11-08".into(), Some(13 * 60 + 30)));
    s.snooze(&ids, Snooze::LaterToday, today(), 20 * 60).unwrap();
    assert_eq!(at(&a), ("2026-11-09".into(), Some(9 * 60)));
    s.snooze(std::slice::from_ref(&a), Snooze::ThisEvening, today(), 600)
        .unwrap();
    assert_eq!(at(&a), ("2026-11-08".into(), Some(19 * 60)));
    s.snooze(std::slice::from_ref(&a), Snooze::Tomorrow, today(), 600)
        .unwrap();
    assert_eq!(at(&a), ("2026-11-09".into(), Some(19 * 60)), "keeps the time");
    s.snooze(std::slice::from_ref(&b), Snooze::Weekend, today(), 600)
        .unwrap();
    assert_eq!(at(&b).0, "2026-11-14");
    s.snooze(std::slice::from_ref(&b), Snooze::Weekend, day("2026-11-14"), 600)
        .unwrap();
    assert_eq!(at(&b).0, "2026-11-21");
    s.snooze(std::slice::from_ref(&b), Snooze::NextWeek, today(), 600)
        .unwrap();
    assert_eq!(at(&b).0, "2026-11-09");
    assert!(s.undo().unwrap());
    assert_eq!(at(&b).0, "2026-11-21");
}

#[test]
fn several_tasks_are_added_in_order_and_in_one_step() {
    let s = Store::open_in_memory().unwrap();
    let work = s.create_view("Work", "#work").unwrap();
    let old = s.add_task(&work, "old", today()).unwrap();
    s.add_task(&old, "first", today()).unwrap();
    let task = |title: &str| NewTask {
        title: title.into(),
        ..NewTask::default()
    };
    let plan = NewTask {
        notes: "why".into(),
        priority: 2,
        tags: vec!["#Big".into(), "work".into()],
        schedule: Schedule {
            deadline: Some(day("2026-12-01")),
            ..Schedule::default()
        },
        subtasks: vec![
            NewTask {
                subtasks: vec![task("deep")],
                ..task("a")
            },
            NewTask {
                notes: "how".into(),
                tags: vec!["home".into()],
                ..task("b")
            },
        ],
        ..task(" plan ")
    };
    let to = |target: &str, task: NewTask| (target.to_owned(), task);
    let ids = s
        .add_tasks(
            &[
                to(&work, plan),
                to(&old, task("second")),
                to(&work, task("ship")),
                to(&old, task("third")),
            ],
            today(),
        )
        .unwrap();
    let titles: Vec<_> = ids.iter().map(|id| s.task_by_id(id).unwrap().title).collect();
    assert_eq!(titles, ["plan", "second", "ship", "third"]);
    let rows = s.view_outline(&work, today()).unwrap().open;
    let shown: Vec<_> = rows.iter().map(|r| (r.depth, r.task.title.as_str())).collect();
    assert_eq!(
        shown,
        [
            (0, "plan"),
            (1, "a"),
            (2, "deep"),
            (1, "b"),
            (0, "ship"),
            (0, "old"),
            (1, "first"),
            (1, "second"),
            (1, "third")
        ]
    );
    let plan = &rows[0].task;
    assert_eq!((plan.notes.as_str(), plan.priority), ("why", 2));
    assert_eq!(plan.tags, ["big", "work"]);
    assert_eq!(plan.deadline.as_deref(), Some("2026-12-01"));
    assert_eq!(find(&s, "b").notes, "how");
    assert_eq!(find(&s, "b").tags, ["home"]);

    assert!(s.undo().unwrap());
    assert_eq!(s.all_tasks().unwrap().len(), 2, "one undo step");
}

#[test]
fn one_bad_task_adds_none() {
    let s = Store::open_in_memory().unwrap();
    let task = |title: &str| NewTask {
        title: title.into(),
        ..NewTask::default()
    };
    let late = Schedule {
        start: Some(today()),
        time: Some(24 * 60),
        ..Schedule::default()
    };
    for bad in [
        task(" "),
        NewTask {
            priority: 4,
            ..task("x")
        },
        NewTask {
            schedule: late,
            ..task("x")
        },
        NewTask {
            subtasks: vec![task("")],
            ..task("x")
        },
    ] {
        let tasks = [(INBOX.to_owned(), task("good")), (INBOX.to_owned(), bad)];
        assert!(s.add_tasks(&tasks, today()).is_err());
    }
    let tasks = [(INBOX.to_owned(), task("good")), ("nope".to_owned(), task("x"))];
    assert!(s.add_tasks(&tasks, today()).is_err());
    assert!(s.all_tasks().unwrap().is_empty());
    assert!(!s.can_undo());
}

#[test]
fn pasted_lines_become_tasks_in_one_step() {
    let s = Store::open_in_memory().unwrap();
    let work = s.create_view("Work", "#work").unwrap();
    let text = "Plan:\n- [ ] draft fri\n  - outline\n  - sources\n- [x] kickoff\n\n3. ship !1\n   ";
    let tops = s.quick_add_lines(&work, text, today(), None).unwrap();
    assert_eq!(tops.len(), 4);
    assert_eq!(open(&s, &work), ["Plan:", "ship"]);
    let all: Vec<_> = s
        .view_outline("#work all", today())
        .unwrap()
        .open
        .into_iter()
        .map(|r| (r.depth, r.task.title))
        .collect();
    assert_eq!(
        all,
        [
            (0, "Plan:".into()),
            (0, "draft".into()),
            (1, "outline".into()),
            (1, "sources".into()),
            (0, "ship".into())
        ]
    );
    assert_eq!(find(&s, "draft").start.as_deref(), Some("2026-11-13"));
    assert_eq!(find(&s, "ship").priority, 3);
    assert!(find(&s, "kickoff").completed_at.is_some());
    assert_eq!(find(&s, "outline").tags, Vec::<String>::new(), "subtasks inherit");
    assert!(s.quick_add_lines(&work, " \n- ", today(), None).is_err());
    assert!(s.undo().unwrap());
    assert!(s.all_tasks().unwrap().is_empty());
}

#[test]
fn rows_count_their_subtasks() {
    let s = Store::open_in_memory().unwrap();
    let trip = add(&s, INBOX, "trip");
    for t in ["a", "b", "c"] {
        s.add_task(&trip, t, today()).unwrap();
    }
    s.set_completed(&find(&s, "b").id, true, today()).unwrap();
    let row = &s.view_outline(INBOX, today()).unwrap().open[0];
    assert_eq!((row.subtasks, row.subtasks_done), (3, 1));
}

#[test]
fn the_logbook_is_latest_first() {
    let s = Store::open_in_memory().unwrap();
    let a = add(&s, INBOX, "a");
    let b = add(&s, INBOX, "b");
    add(&s, INBOX, "c");
    s.set_completed(&a, true, today()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    s.set_completed(&b, true, today()).unwrap();
    assert_eq!(titles(&s.logbook(10).unwrap()), ["b", "a"]);
    assert_eq!(titles(&s.logbook(1).unwrap()), ["b"]);
}

// ---- later in a view ----------------------------------------------------------------------------

#[test]
fn a_list_knows_what_it_will_show_later() {
    let s = Store::open_in_memory().unwrap();
    add(&s, INBOX, "Plan trip fri #work");
    add(&s, INBOX, "Book flights tue #work");
    add(&s, INBOX, "Write report #work");
    add(&s, INBOX, "Maybe learn Rust someday #work");
    add(&s, INBOX, "Groceries fri #home");
    let parent = add(&s, INBOX, "Move house next month #work");
    s.add_task(&parent, "Pack books", today()).unwrap();

    // Shown now: what has no later day. Later: soonest first, subtasks with their parent, not
    // Someday, nothing from other lists.
    assert_eq!(open(&s, "#work"), ["Write report"]);
    let later = s.view_later("#work", today()).unwrap();
    assert_eq!(titles(&later), ["Book flights", "Plan trip", "Move house"]);

    // Views that show dated tasks already have nothing "later".
    assert!(s.view_later(UPCOMING, today()).unwrap().is_empty());
    assert!(s.view_later(TODAY, today()).unwrap().is_empty());
    let saved = s.create_view("Work", "#work").unwrap();
    assert_eq!(s.view_later(&saved, today()).unwrap().len(), 3);
}

#[test]
fn a_list_says_what_new_tasks_get() {
    let s = Store::open_in_memory().unwrap();
    let urgent = s.create_view("Urgent", "#work !1 or #home").unwrap();
    let d = s.view_defaults(&urgent, today()).unwrap();
    assert_eq!(d.tags, ["work"]);
    assert_eq!(d.priority, 3);
    // One that needs all its tags gives them all: the task shows there.
    let both = s.create_view("Both", "#work #home").unwrap();
    let tags = s.view_defaults(&both, today()).unwrap().tags;
    assert_eq!(tags, ["work", "home"]);
    add(&s, &both, "Expenses");
    add(&s, INBOX, "Report #work");
    assert_eq!(open(&s, &both), ["Expenses"]);
    assert_eq!(s.view_defaults("#home", today()).unwrap().tags, ["home"]);
    assert_eq!(s.view_defaults(TODAY, today()).unwrap().start, Some(today()));
    assert!(s.view_defaults(INBOX, today()).unwrap().tags.is_empty());
}

// ---- nesting by dragging sideways ---------------------------------------------------------------

#[test]
fn a_task_goes_under_another_and_back_out_in_one_step_each() {
    let s = Store::open_in_memory().unwrap();
    let trip = add(&s, INBOX, "Trip");
    let flights = add(&s, INBOX, "Flights");
    let report = add(&s, INBOX, "Report");
    // New tasks go on top: Report, Flights, Trip.
    assert_eq!(open(&s, INBOX), ["Report", "Flights", "Trip"]);

    s.nest_in_view(INBOX, &flights, Some(&trip), None, today())
        .unwrap();
    assert_eq!(
        s.task_by_id(&flights).unwrap().parent_id.as_deref(),
        Some(trip.as_str())
    );
    assert_eq!(open(&s, INBOX), ["Report", "Trip", "Flights"]);
    // One undo step puts it back.
    s.undo().unwrap();
    assert_eq!(s.task_by_id(&flights).unwrap().parent_id, None);
    s.redo().unwrap();

    // Before a sibling, then out to the top level right before Report.
    let hotel = s.add_task(&trip, "Hotel", today()).unwrap();
    s.nest_in_view(INBOX, &hotel, Some(&trip), Some(&flights), today())
        .unwrap();
    assert_eq!(open(&s, INBOX), ["Report", "Trip", "Hotel", "Flights"]);
    s.nest_in_view(INBOX, &hotel, None, Some(&report), today())
        .unwrap();
    assert_eq!(open(&s, INBOX), ["Hotel", "Report", "Trip", "Flights"]);

    // Never under itself or its own subtask.
    assert!(
        s.nest_in_view(INBOX, &trip, Some(&flights), None, today())
            .is_err()
    );
    assert!(s.nest_in_view(INBOX, &trip, Some(&trip), None, today()).is_err());
}

#[test]
fn leaving_a_tagged_parent_keeps_its_tags() {
    let s = Store::open_in_memory().unwrap();
    let work = add(&s, INBOX, "Launch #work");
    let home = add(&s, INBOX, "Chores #home");
    let deck = s.add_task(&work, "Slides", today()).unwrap();
    assert_eq!(open(&s, "#work"), ["Launch", "Slides"]);
    // Under another tagged task: keeps #work, so it still shows in #work, and gains #home through it.
    s.nest_in_view("#work", &deck, Some(&home), None, today())
        .unwrap();
    assert_eq!(s.task_by_id(&deck).unwrap().tags, ["work"]);
    assert!(open(&s, "#work").contains(&"Slides".to_string()));
    assert!(open(&s, "#home").contains(&"Slides".to_string()));
    // Back under its old parent: it keeps #home now too, so it stays in that list.
    s.nest_in_view("#work", &deck, Some(&work), None, today())
        .unwrap();
    assert_eq!(s.task_by_id(&deck).unwrap().tags, ["home", "work"]);
}

// ---- starter tasks --------------------------------------------------------------------------------

#[test]
fn starter_tasks_show_the_basics_and_undo_in_one_step() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.add_starter_tasks(today()).unwrap(), 6);

    let inbox = s.view_outline(INBOX, today()).unwrap();
    let tops: Vec<&str> = inbox
        .open
        .iter()
        .filter(|r| r.depth == 0)
        .map(|r| r.task.title.as_str())
        .collect();
    assert_eq!(tops.len(), 5, "the tagged one isn't in the Inbox: {tops:?}");
    assert!(
        tops[0].starts_with("Welcome to not"),
        "in order, top first: {tops:?}"
    );
    let with_subtasks = inbox.open.iter().find(|r| r.subtasks == 2).unwrap();
    assert!(with_subtasks.task.title.starts_with("Open a task"));

    let tagged = s
        .view_outline(&format!("#{}", not_core::STARTER_TAG), today())
        .unwrap();
    assert_eq!(tagged.open.len(), 1);
    let today_view = s.view_outline(not_core::TODAY, today()).unwrap();
    assert!(
        today_view
            .open
            .iter()
            .any(|r| r.task.title.starts_with("Welcome"))
    );

    assert!(s.undo().unwrap());
    assert!(
        s.all_tasks().unwrap().is_empty(),
        "one undo step takes them all back"
    );
}

#[test]
fn deleted_views_come_back_and_concurrent_edits_of_one_both_stay() {
    let (a, b) = (Store::open_in_memory().unwrap(), Store::open_in_memory().unwrap());
    let mut log = Log::default();
    let today = Date::parse("2026-11-08").unwrap();
    let work = a.create_view("Work", "#work").unwrap();
    let home = a.create_view("Home", "#home").unwrap();
    log.sync(&a);
    log.sync(&b);

    // Renamed on one, its filter changed on the other.
    a.update_view(&work, "Office", "#work").unwrap();
    b.update_view(&work, "Work", "#work !1").unwrap();
    for store in [&a, &b, &a] {
        log.sync(store);
    }
    for store in [&a, &b] {
        let view = store
            .views(today)
            .unwrap()
            .into_iter()
            .find(|v| v.id == work)
            .unwrap();
        assert_eq!((view.title.as_str(), view.query.as_str()), ("Office", "#work !1"));
    }

    assert_eq!(a.deleted_view_title(&work), None);
    assert!(a.restore_view(&work).is_err(), "it isn't deleted");
    a.delete_view(&work).unwrap();
    log.sync(&a);
    log.sync(&b);
    assert_eq!(b.deleted_view_title(&work).as_deref(), Some("Office"));
    b.restore_view(&work).unwrap();
    log.sync(&b);
    log.sync(&a);
    let saved: Vec<String> = a
        .views(today)
        .unwrap()
        .into_iter()
        .filter(|v| !v.built_in)
        .map(|v| v.id)
        .collect();
    assert_eq!(saved, [work, home], "back in its place");
}

#[test]
fn several_tasks_change_in_one_undo_step() {
    let s = Store::open_in_memory().unwrap();
    let a = add(&s, INBOX, "a #home by fri");
    let b = add(&s, INBOX, "b every day !1");
    let c = add(&s, INBOX, "c");
    let under = s.add_task(&a, "under a", today()).unwrap();
    let ids = [a.clone(), under.clone(), b.clone()];
    let get = |id: &str| s.task_by_id(id).unwrap();

    s.set_tag_all(&ids, "#Work", true).unwrap();
    assert_eq!((get(&a).tags.len(), get(&b).tags), (2, vec!["work".to_owned()]));
    assert!(get(&c).tags.is_empty());
    s.set_tag_all(&ids, "home", false).unwrap();
    assert_eq!(get(&a).tags, ["work"]);
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(get(&a).tags, ["home"]);
    assert!(get(&b).tags.is_empty() && get(&under).tags.is_empty());
    assert!(s.set_tag_all(&ids, " # ", true).is_err());

    s.set_priority_all(&ids, 2).unwrap();
    assert_eq!((get(&a).priority, get(&b).priority, get(&c).priority), (2, 2, 0));
    s.undo().unwrap();
    assert_eq!((get(&a).priority, get(&b).priority), (0, 3));

    s.set_someday_all(&[a.clone(), c.clone()]).unwrap();
    assert!(get(&a).someday && get(&c).someday && get(&a).deadline.is_some());
    s.undo().unwrap();
    assert!(!get(&a).someday && !get(&c).someday);

    // Done covers what's under it; the repeating one moves on, and one done already stays as it was.
    s.set_completed(&c, true, today()).unwrap();
    let before = get(&c).completed_at;
    s.set_completed_all(&[a.clone(), under.clone(), b.clone(), c.clone()], true, today())
        .unwrap();
    assert!(get(&a).completed_at.is_some() && get(&under).completed_at.is_none());
    assert_eq!(get(&b).start.as_deref(), Some("2026-11-09"));
    assert_eq!(get(&c).completed_at, before);
    s.undo().unwrap();
    assert!(get(&a).completed_at.is_none() && get(&c).completed_at.is_some());
    assert_eq!(get(&b).start.as_deref(), Some("2026-11-08"));

    s.delete_all(&ids).unwrap();
    assert_eq!(s.trash().unwrap().len(), 2, "the subtask goes with its task");
    s.undo().unwrap();
    assert!(s.trash().unwrap().is_empty());
    assert_eq!(get(&under).title, "under a");
}

// ---- the order of lists, and hidden ones --------------------------------------------------------

fn list_titles(s: &Store) -> Vec<String> {
    s.views(today()).unwrap().into_iter().map(|v| v.title).collect()
}

fn hidden(s: &Store) -> Vec<String> {
    let views = s.views(today()).unwrap();
    views.into_iter().filter(|v| v.hidden).map(|v| v.title).collect()
}

#[test]
fn every_list_can_be_moved_among_all_of_them() {
    let s = Store::open_in_memory().unwrap();
    let work = s.create_view("Work", "#work").unwrap();
    let home = s.create_view("Home", "#home").unwrap();
    let start = [
        "Inbox",
        "Today",
        "Upcoming",
        "Someday",
        "All tasks",
        "Work",
        "Home",
    ];
    assert_eq!(list_titles(&s), start, "as before, until something is moved");

    s.move_view(&home, Some(INBOX)).unwrap();
    s.move_view(TODAY, None).unwrap();
    s.move_view(&work, Some(UPCOMING)).unwrap();
    let moved = [
        "Home",
        "Inbox",
        "Work",
        "Upcoming",
        "Someday",
        "All tasks",
        "Today",
    ];
    assert_eq!(list_titles(&s), moved);
    // Where it already is: nothing to undo.
    let edits = s.edits();
    s.move_view(&work, Some(UPCOMING)).unwrap();
    s.move_view(&work, Some(&work)).unwrap();
    s.move_view(TODAY, None).unwrap();
    assert_eq!(s.edits(), edits);

    // A new list goes last; a deleted one comes back to its place.
    let new = s.create_view("New", "#new").unwrap();
    assert_eq!(list_titles(&s).last().unwrap(), "New");
    s.delete_view(&new).unwrap();
    s.delete_view(&work).unwrap();
    s.move_view(SOMEDAY_VIEW, Some(&home)).unwrap();
    s.restore_view(&work).unwrap();
    let back = [
        "Someday",
        "Home",
        "Inbox",
        "Work",
        "Upcoming",
        "All tasks",
        "Today",
    ];
    assert_eq!(list_titles(&s), back);

    assert!(s.move_view("nope", None).is_err());
    assert!(s.move_view(&new, None).is_err(), "deleted");
    assert!(s.move_view(&home, Some("#tag")).is_err());
    for _ in 0..8 {
        assert!(s.undo().unwrap());
    }
    assert_eq!(list_titles(&s), start, "undone");
}

#[test]
fn moving_lists_back_and_forth_never_runs_out_of_room() {
    let s = Store::open_in_memory().unwrap();
    for i in 0..200 {
        // The last two of three swap in front of Someday, halving the room there each time.
        let mover = if i % 2 == 0 { INBOX } else { TODAY };
        s.move_view(mover, Some(SOMEDAY_VIEW)).unwrap();
        let titles = list_titles(&s);
        let at = titles.iter().position(|t| t == "Someday").unwrap();
        assert_eq!(titles[at - 1], if i % 2 == 0 { "Inbox" } else { "Today" });
    }
}

#[test]
fn any_list_can_be_hidden_and_keeps_its_tasks_and_place() {
    let s = Store::open_in_memory().unwrap();
    let work = s.create_view("Work", "#work").unwrap();
    add(&s, &work, "report");
    let order = list_titles(&s);
    let all: Vec<String> = s.views(today()).unwrap().into_iter().map(|v| v.id).collect();
    for id in &all {
        s.set_view_hidden(id, true).unwrap();
    }
    assert_eq!(hidden(&s), order, "all of them, in place");
    assert_eq!(open(&s, &work), ["report"], "it still opens");
    add(&s, INBOX, "still lands there");
    assert_eq!(open(&s, INBOX), ["still lands there"]);

    let edits = s.edits();
    s.set_view_hidden(INBOX, true).unwrap();
    assert_eq!(s.edits(), edits, "hidden already");
    s.set_view_hidden(INBOX, false).unwrap();
    assert!(!hidden(&s).contains(&"Inbox".to_owned()));
    s.undo().unwrap();
    assert!(hidden(&s).contains(&"Inbox".to_owned()));
    assert!(s.set_view_hidden("nope", true).is_err());
    assert!(s.set_view_hidden("#work", true).is_err(), "a tag isn't a list");
}

#[test]
fn lists_moved_and_hidden_on_two_devices_merge() {
    let (a, b) = (Store::open_in_memory().unwrap(), Store::open_in_memory().unwrap());
    let mut log = Log::default();
    // Placed once already, so each move below writes only its own.
    a.move_view(TODAY, Some(INBOX)).unwrap();
    log.sync(&a);
    log.sync(&b);

    a.move_view(ALL_TASKS, Some(TODAY)).unwrap();
    a.set_view_hidden(SOMEDAY_VIEW, true).unwrap();
    b.move_view(INBOX, None).unwrap();
    b.set_view_hidden(UPCOMING, true).unwrap();
    let work = b.create_view("Work", "#work").unwrap();
    for store in [&a, &b, &a] {
        log.sync(store);
    }
    for s in [&a, &b] {
        let titles = ["All tasks", "Today", "Upcoming", "Someday", "Inbox", "Work"];
        assert_eq!(list_titles(s), titles);
        assert_eq!(hidden(s), ["Upcoming", "Someday"]);
    }
    // Undo takes back this device's move, not the other's.
    a.undo().unwrap();
    a.undo().unwrap();
    log.sync(&a);
    log.sync(&b);
    let titles = ["Today", "Upcoming", "Someday", "All tasks", "Inbox", "Work"];
    assert_eq!(list_titles(&b), titles);
    assert_eq!(hidden(&b), ["Upcoming"]);
    a.delete_view(&work).unwrap();
}
