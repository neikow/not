mod common;

use common::Log;
use not_core::{Store, WorkoutPin};

fn pins(s: &Store) -> Vec<(String, String)> {
    s.workout_pins()
        .into_iter()
        .map(|WorkoutPin { title, icon }| (title, icon))
        .collect()
}

#[test]
fn pins_keep_their_order_icon_and_limit() {
    let s = Store::open_in_memory().unwrap();
    s.pin_workout("Pull day", "strength").unwrap();
    s.pin_workout("  Long   run ", "run").unwrap();
    s.pin_workout("Yoga", "yoga").unwrap();
    assert_eq!(
        pins(&s),
        [
            ("Pull day".into(), "strength".into()),
            ("Long run".into(), "run".into()),
            ("Yoga".into(), "yoga".into())
        ]
    );

    // Pinning again, in any case, only changes the icon; a fourth is refused.
    s.pin_workout("pull DAY", "flame").unwrap();
    assert_eq!(s.workout_pin("Pull Day").unwrap().icon, "flame");
    assert_eq!(s.workout_pins().len(), 3);
    assert!(s.pin_workout("Legs", "strength").is_err());
    assert!(s.pin_workout("   ", "strength").is_err());

    // Unpinning frees a place; the new one goes last; undo brings the old one back.
    s.unpin_workout("long run").unwrap();
    assert!(s.workout_pin("Long run").is_none());
    s.pin_workout("Legs", "strength").unwrap();
    assert_eq!(pins(&s).last().unwrap().0, "Legs");
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(
        pins(&s).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(),
        ["Pull day", "Long run", "Yoga"]
    );
    assert!(s.unpin_workout("Legs").is_err());

    // Pinned again after an unpin: back, last in line.
    s.unpin_workout("Pull day").unwrap();
    s.pin_workout("Pull day", "strength").unwrap();
    assert_eq!(pins(&s).last().unwrap(), &("Pull day".into(), "strength".into()));
}

#[test]
fn a_pin_starts_from_the_latest_session_with_its_title() {
    let s = Store::open_in_memory().unwrap();
    let old = s.create_workout("2026-11-02", "Pull day").unwrap();
    s.add_exercise(&old, "Pull-up", "").unwrap();
    let latest = s.create_workout("2026-11-09", "pull day").unwrap();
    let row = s.add_exercise(&latest, "Row", "60kg x 8 x 3").unwrap();
    s.add_exercise(&latest, "Curl", "").unwrap();
    s.set_exercise_done(&row, true).unwrap();
    s.create_workout("2026-11-10", "Legs").unwrap();
    s.pin_workout("Pull day", "strength").unwrap();

    let today = s.start_pinned("Pull day", "2026-11-16").unwrap();
    let started = s.workout(&today).unwrap();
    assert_eq!(started.date, "2026-11-16");
    assert_eq!(started.title, "pull day");
    // The latest session's exercises, fresh: nothing ticked, sets left for today.
    let names: Vec<_> = started.exercises.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Row", "Curl"]);
    assert!(started.exercises.iter().all(|e| !e.done && e.sets.is_empty()));

    // Tapping the pin again the same day opens that session instead of a second one.
    assert_eq!(s.start_pinned("Pull day", "2026-11-16").unwrap(), today);
    assert_eq!(s.workouts().unwrap().len(), 4);
    assert!(s.start_pinned("Swim", "2026-11-16").is_err());
    assert!(s.start_pinned("Pull day", "16/11").is_err());
}

#[test]
fn pins_sync_and_the_same_title_pinned_twice_is_one_pin() {
    let mut log = Log::default();
    let mac = Store::open_in_memory().unwrap();
    let phone = Store::open_in_memory().unwrap();
    mac.pin_workout("Pull day", "strength").unwrap();
    phone.pin_workout("pull day", "run").unwrap();
    phone.pin_workout("Yoga", "yoga").unwrap();
    log.sync(&mac);
    log.sync(&phone);
    log.sync(&mac);
    assert_eq!(pins(&mac), pins(&phone));
    assert_eq!(mac.workout_pins().len(), 2);

    // An unpin on one device reaches the other.
    phone.unpin_workout("Yoga").unwrap();
    log.sync(&phone);
    log.sync(&mac);
    assert!(mac.workout_pin("Yoga").is_none());
}

#[test]
fn an_unpin_after_reopening_is_undoable() {
    let dir = std::env::temp_dir().join(format!("not-pins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("not.db");
    {
        let s = Store::open(&path).unwrap();
        s.pin_workout("Pull day", "strength").unwrap();
    }
    let s = Store::open(&path).unwrap();
    s.unpin_workout("Pull day").unwrap();
    assert!(s.workout_pins().is_empty());
    assert!(s.undo().unwrap());
    assert_eq!(pins(&s), [("Pull day".into(), "strength".into())]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_pin_takes_the_place_of_another_in_one_undoable_change() {
    let s = Store::open_in_memory().unwrap();
    let titles = |s: &Store| pins(s).into_iter().map(|p| p.0).collect::<Vec<_>>();
    for title in ["Push", "Pull", "Legs"] {
        s.pin_workout(title, "strength").unwrap();
    }
    s.replace_pin("pull", " Back  day", "flame").unwrap();
    assert_eq!(titles(&s), ["Push", "Back day", "Legs"]);
    assert_eq!(s.workout_pin("Back day").unwrap().icon, "flame");
    s.undo().unwrap();
    assert_eq!(titles(&s), ["Push", "Pull", "Legs"]);

    // One that's pinned already only changes its icon, and nothing makes room for it.
    s.replace_pin("Pull", "legs", "run").unwrap();
    assert_eq!(titles(&s), ["Push", "Pull", "Legs"]);
    assert_eq!(s.workout_pin("Legs").unwrap().icon, "run");
    assert!(s.replace_pin("Swim", "Back day", "run").is_err());
    assert!(s.replace_pin("Pull", " ", "run").is_err());
}
