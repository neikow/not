//! One search over tasks, habits, notes and workouts.

use not_core::date::Date;
use not_core::{EVERY_DAY, INBOX, Store};

#[test]
fn one_search_finds_every_kind() {
    let today = Date::parse("2026-11-08").unwrap();
    let s = Store::open_in_memory().unwrap();
    s.add_task(INBOX, "Buy squat shoes", today).unwrap();
    let old = s.add_task(INBOX, "Squat rack", today).unwrap();
    s.set_completed(&old, true, today).unwrap();
    s.create_habit("Squat mobility", 1, EVERY_DAY).unwrap();
    s.create_habit("Read", 1, EVERY_DAY).unwrap();
    s.create_note(None, "Form\nKnees out in the squat").unwrap();
    for day in ["2026-11-01", "2026-11-05"] {
        let w = s.create_workout(day, "Legs").unwrap();
        s.add_exercise(&w, "Squat", "3x5 100").unwrap();
    }

    let found = s.search("SQUAT", 10).unwrap();
    let tasks: Vec<_> = found.tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(tasks, ["Buy squat shoes", "Squat rack"], "open ones first");
    assert_eq!(found.habits[0].title, "Squat mobility");
    assert_eq!(found.habits.len(), 1);
    assert_eq!(found.notes[0].title, "Form");
    let days: Vec<_> = found.workouts.iter().map(|w| w.date.as_str()).collect();
    assert_eq!(days, ["2026-11-05", "2026-11-01"]);

    // Every word counts, in any order; at most `limit` of each.
    assert_eq!(s.search("squat legs", 10).unwrap().workouts.len(), 2);
    assert!(s.search("squat legs", 10).unwrap().tasks.is_empty());
    let one = s.search("squat", 1).unwrap();
    assert_eq!((one.tasks.len(), one.workouts.len()), (1, 1));
    for nothing in ["", "  ", "#"] {
        assert!(s.search(nothing, 10).unwrap().is_empty());
    }
}

#[test]
fn accented_capitals_match_in_every_kind() {
    let today = Date::parse("2026-11-08").unwrap();
    let s = Store::open_in_memory().unwrap();
    s.add_task(INBOX, "Été", today).unwrap();
    s.create_habit("Été", 1, EVERY_DAY).unwrap();
    s.create_note(None, "Été 100%").unwrap();
    s.create_workout("2026-11-08", "Été").unwrap();
    let found = s.search("été", 5).unwrap();
    let counts = [
        found.tasks.len(),
        found.habits.len(),
        found.notes.len(),
        found.workouts.len(),
    ];
    assert_eq!(counts, [1; 4]);
    assert_eq!(s.search("100%", 5).unwrap().notes.len(), 1, "taken as written");
}
