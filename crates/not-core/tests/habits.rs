mod common;

use common::Log;
use not_core::{EVERY_DAY, HabitDay, Period, Store};

const MON: &str = "2026-11-02";
const WEEKDAYS: u8 = 0b001_1111;

fn summary(store: &Store, date: &str) -> not_core::HabitSummary {
    store.habits(date).unwrap().remove(0)
}

#[test]
fn toggle_counts_up_to_the_goal_then_takes_one_back() {
    let store = Store::open_in_memory().unwrap();
    let water = store.create_habit("Water", 3, EVERY_DAY).unwrap();
    let counts: Vec<u32> = (0..5).map(|_| store.toggle_habit(&water, MON).unwrap()).collect();
    assert_eq!(
        counts,
        [1, 2, 3, 2, 3],
        "a tap too many costs one check-in, not the day"
    );
    assert_eq!(store.log_habit(&water, MON, -5).unwrap(), 0, "never below zero");
    assert_eq!(store.log_habit(&water, MON, 2).unwrap(), 2);
    let s = summary(&store, MON);
    assert_eq!((s.count, s.due, s.streak), (2, true, 0));
    assert_eq!(s.week, [0, 0, 0, 0, 0, 0, 2]);
}

#[test]
fn streaks_skip_unscheduled_days_and_wait_for_today() {
    let store = Store::open_in_memory().unwrap();
    let run = store.create_habit("Run", 1, WEEKDAYS).unwrap();
    // Wed..Fri of the week before, then Mon. The weekend in between isn't scheduled.
    for day in ["2026-10-28", "2026-10-29", "2026-10-30", MON] {
        store.toggle_habit(&run, day).unwrap();
    }
    assert_eq!(summary(&store, MON).streak, 4);
    // Tuesday not done yet: the streak still stands.
    let tue = summary(&store, "2026-11-03");
    assert_eq!((tue.streak, tue.count), (4, 0));
    // Wednesday: Tuesday was missed.
    let wed = summary(&store, "2026-11-04");
    assert_eq!((wed.streak, wed.best_streak), (0, 4));
    let sat = summary(&store, "2026-10-31");
    assert!(!sat.due);
}

#[test]
fn offline_check_ins_add_up() {
    let mut log = Log::default();
    let (mac, phone) = (Store::open_in_memory().unwrap(), Store::open_in_memory().unwrap());
    let water = mac.create_habit("Water", 8, EVERY_DAY).unwrap();
    log.sync(&mac);
    log.sync(&phone);

    mac.log_habit(&water, MON, 2).unwrap();
    phone.log_habit(&water, MON, 3).unwrap();
    phone
        .update_habit(&water, "Drink water", 8, EVERY_DAY, Period::Day)
        .unwrap();
    log.sync(&mac);
    log.sync(&phone);
    log.sync(&mac);

    for store in [&mac, &phone] {
        let s = summary(store, MON);
        assert_eq!((s.habit.title.as_str(), s.count), ("Drink water", 5));
    }
    assert_eq!(
        mac.habit_days(&water, "2026-11-01", "2026-11-30").unwrap(),
        [HabitDay {
            date: MON.into(),
            count: 5
        }]
    );
}

#[test]
fn delete_and_undo_keep_history() {
    let store = Store::open_in_memory().unwrap();
    let read = store.create_habit("Read", 1, EVERY_DAY).unwrap();
    store.toggle_habit(&read, MON).unwrap();
    store.delete_habit(&read).unwrap();
    assert!(store.habits(MON).unwrap().is_empty());
    assert!(store.toggle_habit(&read, MON).is_err());
    store.undo().unwrap();
    assert_eq!(summary(&store, MON).count, 1);
}

#[test]
fn habits_survive_reopen_and_keep_order() {
    let dir = std::env::temp_dir().join(format!("not-habits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("store.db");
    {
        let store = Store::open(&path).unwrap();
        let a = store.create_habit("A", 1, EVERY_DAY).unwrap();
        store.create_habit("B", 1, EVERY_DAY).unwrap();
        store.move_habit(&a, 1).unwrap();
        store.toggle_habit(&a, MON).unwrap();
    }
    let store = Store::open(&path).unwrap();
    let habits = store.habits(MON).unwrap();
    let titles: Vec<_> = habits.iter().map(|h| h.habit.title.as_str()).collect();
    assert_eq!(titles, ["B", "A"]);
    assert_eq!(habits[1].count, 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_habit_moved_among_those_shown_leaves_the_others_in_place() {
    let store = Store::open_in_memory().unwrap();
    let ids: Vec<String> = ["A", "hidden", "B", "C"]
        .iter()
        .map(|t| store.create_habit(t, 1, EVERY_DAY).unwrap())
        .collect();
    let (a, b, c) = (ids[0].clone(), ids[2].clone(), ids[3].clone());
    let titles = || {
        store
            .habits(MON)
            .unwrap()
            .into_iter()
            .map(|h| h.habit.title)
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Down one, to the end, and back to the top.
    store.place_habit(&a, &[b.clone(), a.clone(), c.clone()]).unwrap();
    assert_eq!(titles(), "hidden B A C");
    store.place_habit(&a, &[b.clone(), c.clone(), a.clone()]).unwrap();
    assert_eq!(titles(), "hidden B C A");
    store.place_habit(&a, &[a.clone(), b.clone(), c.clone()]).unwrap();
    assert_eq!(titles(), "hidden A B C");
    store.undo().unwrap();
    assert_eq!(titles(), "hidden B C A");
    // Alone, there's nowhere to go; and it has to be one of those shown.
    store.place_habit(&a, std::slice::from_ref(&a)).unwrap();
    assert_eq!(titles(), "hidden B C A");
    assert!(store.place_habit(&a, &[b, c]).is_err());
}

#[test]
fn rejects_bad_input() {
    let store = Store::open_in_memory().unwrap();
    assert!(store.create_habit("x", 0, EVERY_DAY).is_err());
    assert!(store.create_habit("x", 1, 0).is_err());
    let id = store.create_habit("x", 1, EVERY_DAY).unwrap();
    assert!(store.toggle_habit(&id, "2026-02-30").is_err());
    assert!(store.toggle_habit("nope", MON).is_err());
}

#[test]
fn weekly_goals_count_any_days_of_the_week() {
    let store = Store::open_in_memory().unwrap();
    let gym = store.create_habit("Gym", 3, EVERY_DAY).unwrap();
    store
        .update_habit(&gym, "Gym", 3, WEEKDAYS, Period::Week)
        .unwrap();
    let s = summary(&store, MON);
    assert_eq!(
        (s.habit.period, s.habit.days),
        (Period::Week, EVERY_DAY),
        "any day counts"
    );

    // A tap is the day's check-in, and a second one takes it back.
    assert_eq!(store.toggle_habit(&gym, MON).unwrap(), 1);
    assert_eq!(store.toggle_habit(&gym, MON).unwrap(), 0);
    store.toggle_habit(&gym, MON).unwrap();
    store.toggle_habit(&gym, "2026-11-04").unwrap();
    let wed = summary(&store, "2026-11-04");
    assert_eq!((wed.count, wed.progress, wed.done), (1, 2, false));
    // Four days left for one more: not due yet. On Sunday, the last day, it is.
    assert!(!wed.due);
    let sun = summary(&store, "2026-11-08");
    assert_eq!((sun.progress, sun.due), (2, true));
    // The open week doesn't break the streak; Saturday makes it.
    assert_eq!(sun.streak, 0);
    store.toggle_habit(&gym, "2026-11-07").unwrap();
    let sun = summary(&store, "2026-11-08");
    assert_eq!((sun.done, sun.due, sun.streak), (true, false, 1));
    // Next week is open, then missed.
    assert_eq!(summary(&store, "2026-11-12").streak, 1);
    let after = summary(&store, "2026-11-16");
    assert_eq!((after.streak, after.best_streak, after.progress), (0, 1, 0));
}

#[test]
fn monthly_goals_follow_the_calendar() {
    let store = Store::open_in_memory().unwrap();
    let call = store.create_habit("Call mum", 1, EVERY_DAY).unwrap();
    store
        .update_habit(&call, "Call mum", 2, EVERY_DAY, Period::Month)
        .unwrap();
    for day in ["2026-10-03", "2026-10-30", "2026-11-15"] {
        store.toggle_habit(&call, day).unwrap();
    }
    let s = summary(&store, "2026-11-20");
    assert_eq!((s.progress, s.done, s.streak, s.best_streak), (1, false, 1, 1));
    // As of the 29th, one more is needed with two days left: not due. On the 30th it is.
    assert!(!summary(&store, "2026-11-29").due);
    assert!(summary(&store, "2026-11-30").due);
    assert_eq!(summary(&store, "2026-12-01").streak, 0, "November was missed");
}

#[test]
fn a_habit_on_hold_keeps_its_streak() {
    let day = |s: &str| not_core::date::Date::parse(s).unwrap();
    let s = Store::open_in_memory().unwrap();
    let id = s.create_habit("Run", 1, EVERY_DAY).unwrap();
    for d in ["2026-11-01", "2026-11-02", "2026-11-03"] {
        s.log_habit(&id, d, 1).unwrap();
    }
    s.hold_habit(&id, day("2026-11-05")).unwrap();
    s.hold_habit(&id, day("2026-11-06")).unwrap(); // Already is.
    // The 4th was missed before the hold.
    assert_eq!(summary(&s, "2026-11-10").streak, 0);
    s.log_habit(&id, "2026-11-04", 1).unwrap();
    let held = summary(&s, "2026-11-20");
    assert!(held.on_hold && !held.due && !held.wants_reminder);
    assert_eq!((held.streak, held.best_streak), (4, 4));
    assert!(
        !summary(&s, "2026-11-04").on_hold,
        "days before it stay as they were"
    );

    s.take_up_habit(&id, day("2026-12-01")).unwrap();
    let back = summary(&s, "2026-12-01");
    assert!(!back.on_hold && back.due && back.wants_reminder);
    assert_eq!(back.streak, 4);
    s.log_habit(&id, "2026-12-01", 1).unwrap();
    assert_eq!(summary(&s, "2026-12-01").streak, 5);
    assert_eq!(summary(&s, "2026-12-03").streak, 0, "missed days count again");
    assert!(summary(&s, "2026-11-20").on_hold);

    // Held and taken up on the same day: as if it never was. One undo step each.
    s.hold_habit(&id, day("2026-12-02")).unwrap();
    s.take_up_habit(&id, day("2026-12-02")).unwrap();
    assert!(summary(&s, "2026-12-02").due);
    s.undo().unwrap();
    assert!(summary(&s, "2026-12-02").on_hold);
}

#[test]
fn a_week_touched_by_a_hold_does_not_break_the_streak() {
    let day = |s: &str| not_core::date::Date::parse(s).unwrap();
    let s = Store::open_in_memory().unwrap();
    let id = s.create_habit("Swim", 2, EVERY_DAY).unwrap();
    s.update_habit(&id, "Swim", 2, EVERY_DAY, not_core::Period::Week)
        .unwrap();
    s.log_habit(&id, "2026-11-03", 2).unwrap();
    // Wednesday 11 to Wednesday 18: neither week is met, neither counts against it.
    s.hold_habit(&id, day("2026-11-11")).unwrap();
    s.take_up_habit(&id, day("2026-11-18")).unwrap();
    s.log_habit(&id, "2026-11-24", 1).unwrap();
    let now = summary(&s, "2026-11-25");
    assert_eq!(now.streak, 1);
    assert!(now.wants_reminder, "one more this week, none yet today");
    assert!(!summary(&s, "2026-11-24").wants_reminder, "done for that day");
}

#[test]
fn a_reminder_time_is_kept_and_merged() {
    let s = Store::open_in_memory().unwrap();
    let id = s.create_habit("Vitamins", 1, EVERY_DAY).unwrap();
    assert_eq!(summary(&s, "2026-11-08").habit.remind_at, None);
    s.set_habit_reminder(&id, Some(8 * 60)).unwrap();
    s.update_habit(&id, "Vitamin D", 1, EVERY_DAY, not_core::Period::Day)
        .unwrap();
    assert_eq!(summary(&s, "2026-11-08").habit.remind_at, Some(480));
    assert!(s.set_habit_reminder(&id, Some(24 * 60)).is_err());
    s.set_habit_reminder(&id, None).unwrap();
    assert_eq!(summary(&s, "2026-11-08").habit.remind_at, None);
}

#[test]
fn habits_on_hold_come_last_and_two_devices_agree() {
    let day = |s: &str| not_core::date::Date::parse(s).unwrap();
    let mut log = Log::default();
    let (a, b) = (Store::open_in_memory().unwrap(), Store::open_in_memory().unwrap());
    let run = a.create_habit("Run", 1, EVERY_DAY).unwrap();
    a.create_habit("Read", 1, EVERY_DAY).unwrap();
    log.sync(&a);
    log.sync(&b);
    // Both put it on hold, on different days; one sets a time meanwhile.
    a.hold_habit(&run, day("2026-11-03")).unwrap();
    b.hold_habit(&run, day("2026-11-05")).unwrap();
    b.set_habit_reminder(&run, Some(7 * 60)).unwrap();
    for s in [&a, &b, &a] {
        log.sync(s);
    }
    for s in [&a, &b] {
        let habits = s.habits("2026-11-08").unwrap();
        let titles: Vec<_> = habits
            .iter()
            .map(|h| (h.habit.title.as_str(), h.on_hold))
            .collect();
        assert_eq!(titles, [("Read", false), ("Run", true)]);
        assert_eq!(habits[1].habit.remind_at, Some(420));
    }
    // Taking it up ends both holds.
    b.take_up_habit(&run, day("2026-11-09")).unwrap();
    log.sync(&b);
    log.sync(&a);
    let habits = a.habits("2026-11-09").unwrap();
    assert_eq!(
        (habits[0].habit.title.as_str(), habits[0].on_hold),
        ("Run", false)
    );
}
