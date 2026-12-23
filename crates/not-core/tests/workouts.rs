mod common;

use common::Log;
use not_core::Store;

#[test]
fn sessions_list_latest_first_with_last_time_hints() {
    let s = Store::open_in_memory().unwrap();
    let pull = s.create_workout("2026-10-30", "Pull").unwrap();
    s.add_exercise(&pull, "Tirage vertical (large)", "66kg x 8 x 3")
        .unwrap();
    s.add_exercise(&pull, "Abdos", "").unwrap();
    let push = s.create_workout("2026-11-02", "").unwrap();
    s.add_exercise(&push, "Bench Haltères", "E 18kg x 10\n24kg x 10 x 3")
        .unwrap();

    let list = s.workouts().unwrap();
    assert_eq!(
        list.iter().map(|w| w.date.as_str()).collect::<Vec<_>>(),
        ["2026-11-02", "2026-10-30"]
    );
    assert_eq!(list[0].set_count, 3);
    assert_eq!(list[1].exercise_names, ["Tirage vertical (large)", "Abdos"]);

    // Repeating copies names, not sets; the hint shows last time's.
    let again = s.repeat_workout(&pull, "2026-11-06").unwrap();
    let w = s.workout(&again).unwrap();
    assert_eq!(w.title, "Pull");
    assert_eq!(w.exercises.len(), 2);
    assert_eq!(w.exercises[0].sets, "");
    let previous = w.exercises[0].previous.as_ref().unwrap();
    assert_eq!(
        (previous.date.as_str(), previous.top_weight, previous.set_count),
        ("2026-10-30", Some(66.0), 3)
    );
    assert_eq!(previous.lines[0].label, "66 kg × 8 × 3");
    // Nothing was logged for Abdos, so there's no hint.
    assert!(w.exercises[1].previous.is_none());

    // Matching ignores case and spacing.
    s.update_exercise(&w.exercises[0].id, "tirage  vertical (LARGE)", "68kg x 8 x 3")
        .unwrap();
    let history = s.exercise_history("Tirage vertical (large)", 10).unwrap();
    assert_eq!(
        history.iter().map(|h| h.top_weight).collect::<Vec<_>>(),
        [Some(68.0), Some(66.0)]
    );
    assert_eq!(s.exercise_names().unwrap()[0], "tirage  vertical (LARGE)");
}

#[test]
fn edits_are_undoable_and_sync() {
    let mut log = Log::default();
    let mac = Store::open_in_memory().unwrap();
    let phone = Store::open_in_memory().unwrap();
    let w = mac.create_workout("2026-11-09", "Legs").unwrap();
    let squat = mac.add_exercise(&w, "Squat", "80kg x 5 x 5").unwrap();
    let lunge = mac.add_exercise(&w, "Lunge", "").unwrap();
    mac.move_exercise(&lunge, 0).unwrap();
    log.sync(&mac);
    log.sync(&phone);
    let names = |s: &Store| {
        s.workout(&w)
            .unwrap()
            .exercises
            .into_iter()
            .map(|e| e.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&phone), ["Lunge", "Squat"]);

    phone.delete_exercise(&squat).unwrap();
    assert_eq!(names(&phone), ["Lunge"]);
    phone.undo().unwrap();
    assert_eq!(names(&phone), ["Lunge", "Squat"]);

    mac.delete_workout(&w).unwrap();
    assert!(mac.workouts().unwrap().is_empty());
    mac.undo().unwrap();
    assert_eq!(mac.workouts().unwrap().len(), 1);
    assert!(mac.create_workout("2026-13-01", "").is_err());
    assert!(mac.add_exercise(&squat, "nested", "").is_err());
}

#[test]
fn imports_a_text_log() {
    let s = Store::open_in_memory().unwrap();
    let added = s
        .import_workouts(
            "30/10\n\nTirage vertical (large)\n66kg x 8 x 3\n\nStraight Arm Pulldown (double)\n24.8kg x (10 x 2 + 8)\n\n\n02/11\n\nShrugs\n24kg x 20\n24kg x 15 x 2\n\nAbdos\n",
            "2026-11-09",
        )
        .unwrap();
    assert_eq!(added, 2);
    let list = s.workouts().unwrap();
    assert_eq!(list[0].date, "2026-11-02");
    assert_eq!(list[0].set_count, 3);
    let w = s.workout(&list[1].id).unwrap();
    assert_eq!(w.exercises[1].lines[0].reps, [10, 10, 8]);

    s.import_workouts(
        "05/11\nPiscine\n500m 14min\n\nCourse\n11.6km 1h30\n",
        "2026-11-09",
    )
    .unwrap();
    let cardio = s.workout(&s.workouts().unwrap()[0].id).unwrap();
    assert_eq!(
        cardio
            .exercises
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["Piscine", "Course"]
    );
    assert_eq!(cardio.exercises[1].lines[0].label, "11.6 km · 1 h 30 · 7:46 /km");
    let log = &s.exercise_history("Course", 1).unwrap()[0];
    assert_eq!((log.distance, log.duration, log.set_count), (11_600.0, 5400, 0));
}

#[test]
fn linked_names_share_history_and_count_per_muscle() {
    let s = Store::open_in_memory().unwrap();
    let bench = s.search_exercises("Développé couché avec haltères", 1).remove(0);
    assert!(bench.muscles.iter().any(|m| m == "Chest"), "{bench:?}");

    // Matching a catalogue name links by itself, ignoring case and accents.
    assert_eq!(
        s.exercise_info("developpe couche avec halteres").map(|e| e.id),
        Some(bench.id.clone())
    );
    assert!(s.exercise_info("Bench Haltères").is_none());

    let old = s.create_workout("2026-11-02", "").unwrap();
    s.add_exercise(&old, "Bench Haltères", "24kg x 10 x 3").unwrap();
    let new = s.create_workout("2026-11-09", "").unwrap();
    s.add_exercise(&new, "Développé couché avec haltères", "")
        .unwrap();
    assert!(s.workout(&new).unwrap().exercises[0].previous.is_none());

    s.link_exercise("Bench Haltères", Some(&bench.id)).unwrap();
    let previous = s.workout(&new).unwrap().exercises[0].previous.clone().unwrap();
    assert_eq!(previous.date, "2026-11-02");
    assert_eq!(
        s.exercise_history("Développé couché avec haltères", 10)
            .unwrap()
            .len(),
        1
    );

    let muscles = s.muscle_sets("2026-11-02", "2026-11-08").unwrap();
    assert_eq!(
        muscles.iter().find(|m| m.muscle == "Chest").map(|m| m.sets),
        Some(3)
    );

    // Unlinking by hand beats the name match.
    s.link_exercise("Bench Haltères", None).unwrap();
    assert!(s.exercise_info("Bench Haltères").is_none());
    assert!(s.link_exercise("x", Some("no-such-id")).is_err());
}

#[test]
fn exercises_tick_off_and_repeats_start_fresh() {
    let s = Store::open_in_memory().unwrap();
    let w = s.create_workout("2026-11-10", "Legs").unwrap();
    let squat = s.add_exercise(&w, "Squat", "80kg x 5 x 5").unwrap();
    s.add_exercise(&w, "Calves", "").unwrap();

    s.set_exercise_done(&squat, true).unwrap();
    let done: Vec<bool> = s.workout(&w).unwrap().exercises.iter().map(|e| e.done).collect();
    assert_eq!(done, [true, false]);
    assert!(s.undo().unwrap());
    assert!(!s.workout(&w).unwrap().exercises[0].done);

    s.set_exercise_done(&squat, true).unwrap();
    let again = s.repeat_workout(&w, "2026-11-12").unwrap();
    assert!(s.workout(&again).unwrap().exercises.iter().all(|e| !e.done));
    s.set_exercise_done(&squat, false).unwrap();
    assert!(!s.workout(&w).unwrap().exercises[0].done);
}

#[test]
fn a_finished_session_suggests_what_usually_comes_with_it() {
    let s = Store::open_in_memory().unwrap();
    let session = |date: &str, names: &[&str]| {
        let w = s.create_workout(date, "").unwrap();
        for name in names {
            s.add_exercise(&w, name, "").unwrap();
        }
        w
    };
    // Pull days come with curls, then face pulls; leg day never meets them.
    session("2026-11-01", &["Pull-up", "Row", "Curl", "Face pull"]);
    session("2026-11-04", &["Pull-up", "Curl"]);
    session("2026-11-05", &["Squat", "Calves"]);
    session("2026-11-06", &["Row", "curl ", "Shrug"]);
    let today = session("2026-11-08", &["Pull-up", "Row"]);

    let picks = s.exercise_suggestions(&today, 10).unwrap();
    // Curl came with 4 of this session's exercises (2 + 1 + 1), face pull 2, shrug 1; leg day
    // shares nothing, so its exercises come last, in the order they were done. The latest
    // spelling wins.
    assert_eq!(picks, ["curl", "Face pull", "Shrug", "Squat", "Calves"]);
    assert_eq!(s.exercise_suggestions(&today, 2).unwrap(), ["curl", "Face pull"]);

    // What's already in the session is never offered, whatever its spelling.
    s.add_exercise(&today, "CURL", "").unwrap();
    assert!(
        !s.exercise_suggestions(&today, 10)
            .unwrap()
            .iter()
            .any(|n| n.trim().eq_ignore_ascii_case("curl"))
    );
}

#[test]
fn suggestions_treat_linked_names_as_one_exercise() {
    let s = Store::open_in_memory().unwrap();
    let bench = s.search_exercises("Développé couché avec haltères", 1).remove(0);
    let old = s.create_workout("2026-11-02", "").unwrap();
    s.add_exercise(&old, "Bench Haltères", "").unwrap();
    s.add_exercise(&old, "Dips", "").unwrap();
    s.link_exercise("Bench Haltères", Some(&bench.id)).unwrap();

    let today = s.create_workout("2026-11-09", "").unwrap();
    s.add_exercise(&today, "Développé couché avec haltères", "")
        .unwrap();
    assert_eq!(s.exercise_suggestions(&today, 10).unwrap(), ["Dips"]);
    // A new, empty session still gets the recent ones.
    let empty = s.create_workout("2026-11-10", "").unwrap();
    assert_eq!(s.exercise_suggestions(&empty, 10).unwrap().len(), 2);
}

#[test]
fn sets_are_logged_ticked_and_planned_from_last_time() {
    let s = Store::open_in_memory().unwrap();
    let old = s.create_workout("2026-11-02", "").unwrap();
    s.add_exercise(&old, "Bench", "✓ E 18kg x 10\n✓ 24kg x 10 x 2\nfelt strong")
        .unwrap();
    let id = s.create_workout("2026-11-09", "").unwrap();
    let bench = s.add_exercise(&id, "bench", "").unwrap();
    assert_eq!(s.workout_of(&bench).unwrap(), id);
    let now = || {
        let e = s.workout(&id).unwrap().exercises.remove(0);
        (e.sets, e.done)
    };

    s.plan_like_last_time(&bench).unwrap();
    let plan = "E 18kg x 10\n24kg x 10\n24kg x 10\nfelt strong";
    assert_eq!(now(), (plan.to_owned(), false));
    s.plan_like_last_time(&bench).unwrap();
    assert_eq!(now().0, plan, "only fills an empty one");

    s.tick_set(&bench, 0, "E 18kg x 10", true).unwrap();
    s.tick_set(&bench, 2, "24kg x 10", true).unwrap();
    // Said twice, a line that's gone, a note: nothing.
    s.tick_set(&bench, 0, "E 18kg x 10", true).unwrap();
    s.tick_set(&bench, 1, "30kg x 10", true).unwrap();
    s.tick_set(&bench, 3, "felt strong", true).unwrap();
    assert_eq!(
        now(),
        ("✓ E 18kg x 10\n24kg x 10\n✓ 24kg x 10\nfelt strong".into(), false)
    );
    // Found by what it says when the lines moved. The last one ticks the exercise off.
    s.tick_set(&bench, 7, "24kg x 10", true).unwrap();
    assert!(now().1);
    s.tick_set(&bench, 0, "✓ E 18kg x 10", false).unwrap();
    assert!(!now().1);
    assert!(s.undo().unwrap());
    assert!(now().1, "the set and the exercise are one undo step");

    // Logged: one a line, done; a note stays a note.
    s.update_exercise(&bench, "bench", "20kg x 5 x 2").unwrap();
    s.log_sets(&bench, " 26kg x (8 + 6) \n✓ 5km 25:30\ntired ")
        .unwrap();
    s.log_sets(&bench, "  ").unwrap();
    assert_eq!(
        now().0,
        "20kg x 5 x 2\n✓ 26kg x 8\n✓ 26kg x 6\n✓ 5km 25:30\ntired"
    );
    // A group splits up when one of its sets is ticked.
    s.tick_set(&bench, 1, "20kg x 5", true).unwrap();
    assert!(now().0.starts_with("20kg x 5\n✓ 20kg x 5\n✓ 26kg x 8"));
}

#[test]
fn a_discarded_workout_skips_the_trash_and_undo_brings_it_back() {
    let s = Store::open_in_memory().unwrap();
    let old = s.create_workout("2026-11-08", "Pull day").unwrap();
    s.add_exercise(&old, "Row", "60kg x 8").unwrap();
    let copy = s.repeat_workout(&old, "2026-11-11").unwrap();
    s.discard_workout(&copy).unwrap();
    assert_eq!(s.workouts().unwrap().len(), 1);
    assert!(s.trash().unwrap().is_empty());
    assert!(s.workout(&copy).is_err());

    s.undo().unwrap();
    let back = s.workouts().unwrap()[0].clone();
    assert_eq!(
        (back.date.as_str(), back.title.as_str()),
        ("2026-11-11", "Pull day")
    );
    assert_eq!(s.workout(&back.id).unwrap().exercises[0].name, "Row");
}

#[test]
fn the_next_set_starts_from_the_one_before() {
    let s = Store::open_in_memory().unwrap();
    let next = |id: &str| s.next_set(id).unwrap().map(|n| (n.weight, n.unit, n.reps));
    let kg = |w: f64, reps| Some((Some(w), "kg".to_owned(), reps));

    let old = s.create_workout("2026-11-01", "").unwrap();
    s.add_exercise(&old, "Row", "E 40lb x 12\n60lb x 8 x 2\n55lb x 6")
        .unwrap();
    let new = s.create_workout("2026-11-08", "").unwrap();
    let row = s.add_exercise(&new, "row", "").unwrap();
    assert_eq!(
        next(&row),
        Some((Some(60.0), "lb".into(), 8)),
        "last time's first"
    );
    s.log_sets(&row, "E 20kg x 5").unwrap();
    assert_eq!(next(&row).unwrap().0, Some(60.0), "a warm-up says nothing");
    s.log_sets(&row, "26kg x (10 + 8)").unwrap();
    assert_eq!(next(&row), kg(26.0, 8), "then today's last");

    let curl = s.add_exercise(&new, "Curl", "").unwrap();
    assert_eq!(
        next(&curl),
        Some((None, "kg".into(), 10)),
        "never done: in the unit last used"
    );
    let run = s.add_exercise(&new, "Run", "5km 25:30").unwrap();
    assert_eq!(next(&run), None);
}

#[test]
fn a_set_is_written_by_its_numbers() {
    use not_core::{parse_sets, set_line, step_weight};
    assert_eq!(set_line("", Some(22.5), "kg", 8), "22.5kg x 8");
    assert_eq!(set_line("", None, "kg", 12), "bw x 12");
    let kept = set_line("✓ E 20kg x 5 \" easy", Some(24.0), "lb", 6);
    let line = &parse_sets(&kept)[0];
    assert!(line.done && line.warmup && line.parsed);
    assert_eq!(
        (line.weight, line.unit.as_str(), &line.reps[..]),
        (Some(24.0), "lb", &[6][..])
    );
    assert_eq!(line.note.as_deref(), Some("easy"));

    let up = |w| step_weight(w, "kg", true);
    let down = |w| step_weight(w, "kg", false);
    assert_eq!(
        (up(None), up(Some(24.0)), up(Some(22.5))),
        (Some(1.0), Some(25.0), Some(23.0))
    );
    assert_eq!((up(Some(30.0)), up(Some(61.0))), (Some(32.5), Some(62.5)));
    assert_eq!(
        (down(Some(32.5)), down(Some(30.0)), down(Some(1.0)), down(None)),
        (Some(30.0), Some(29.0), None, None)
    );
    assert_eq!(
        (
            step_weight(Some(45.0), "lb", true),
            step_weight(Some(47.0), "lb", false)
        ),
        (Some(50.0), Some(45.0))
    );
}
