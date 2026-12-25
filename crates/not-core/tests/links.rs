//! Tasks linked to GitHub issues (ADR 0039). The "server" is a store that follows GitHub.

use not_core::date::Date;
use not_core::{Error, GithubIssue, IssueState, Repeat, Schedule, Store, Task};
mod common;

use common::Log;

fn today() -> Date {
    Date::parse("2026-11-08").unwrap()
}

fn issue(number: u64, title: &str, state: IssueState) -> GithubIssue {
    GithubIssue {
        repo_id: 42,
        repo: "octocat/hello.world".into(),
        number,
        title: title.into(),
        url: format!("https://github.com/octocat/hello.world/issues/{number}"),
        state,
    }
}

fn wanted(number: u64, title: &str) -> GithubIssue {
    issue(number, title, IssueState::Wanted)
}

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn titles(s: &Store) -> Vec<String> {
    s.all_tasks().unwrap().into_iter().map(|t| t.title).collect()
}

fn find(s: &Store, title: &str) -> Task {
    let all = s.all_tasks().unwrap();
    all.into_iter().find(|t| t.title == title).unwrap()
}

/// Completes and renames a task as an app from before links would: not knowing that it may not.
fn change_with_an_old_app(s: &Store, id: &str) {
    const MAGIC: &[u8] = b"not-backup-1\n";
    let doc = loro::LoroDoc::new();
    doc.import(&s.snapshot().unwrap().data).unwrap();
    let meta = doc.get_tree("tasks").get_meta(id.try_into().unwrap()).unwrap();
    meta.insert("completed_at", 1).unwrap();
    meta.insert("title", "typed").unwrap();
    doc.commit();
    let snapshot = doc.export(loro::ExportMode::Snapshot).unwrap();
    s.restore_backup(&[MAGIC, &snapshot].concat()).unwrap();
}

#[test]
fn a_link_says_who_completes_its_task() {
    let s = store();
    let review = GithubIssue {
        url: "https://github.com/octocat/hello.world/pull/2".into(),
        ..wanted(2, "Review")
    };
    s.follow_github(&[wanted(1, "Issue"), review]).unwrap();
    let link = |title| find(&s, title).link.unwrap();
    assert!(!link("Issue").is_review() && link("Review").is_review());
    assert_eq!(link("Issue").says(false), "Closes on GitHub");
    assert_eq!(link("Issue").says(true), "Closed on GitHub");
    assert_eq!(link("Review").says(false), "Done when you review on GitHub");
    assert_eq!(link("Review").says(true), "Done on GitHub");
}

/// The same data as made before linked tasks were tagged `#issue` or `#pr`.
fn before_kind_tags(s: &Store) {
    const MAGIC: &[u8] = b"not-backup-1\n";
    let doc = loro::LoroDoc::new();
    doc.import(&s.snapshot().unwrap().data).unwrap();
    let tree = doc.get_tree("tasks");
    for task in s.all_tasks().unwrap() {
        let meta = tree.get_meta(task.id.as_str().try_into().unwrap()).unwrap();
        meta.delete("link_tag").unwrap();
        let tags = meta.ensure_mergeable_map("tags").unwrap();
        tags.delete("issue").unwrap();
        tags.delete("pr").unwrap();
    }
    doc.commit();
    let snapshot = doc.export(loro::ExportMode::Snapshot).unwrap();
    s.restore_backup(&[MAGIC, &snapshot].concat()).unwrap();
}

fn review(number: u64, title: &str) -> GithubIssue {
    GithubIssue {
        url: format!("https://github.com/octocat/hello.world/pull/{number}"),
        ..wanted(number, title)
    }
}

#[test]
fn issues_and_reviews_are_tagged_apart() {
    let s = store();
    let list = [review(2, "Review"), wanted(1, "Issue")];
    s.follow_github(&list).unwrap();
    let own = s.add_task("inbox", "Own", today()).unwrap();
    s.link_issue(&own, &wanted(3, "Own"), true).unwrap();
    let (issue, pull) = (find(&s, "Issue"), find(&s, "Review"));
    assert_eq!(issue.tags, ["github", "helloworld", "issue"]);
    assert_eq!(pull.tags, ["github", "helloworld", "pr"]);
    assert_eq!(find(&s, "Own").tags, ["issue"], "a task made an issue");
    let pill = |t: &Task| t.link.as_ref().unwrap().pill(&t.tags);
    assert_eq!((pill(&issue), pill(&pull)), (Some("issue"), Some("PR")));

    // Taken off, it stays off, also after unlinking and linking again. The other kind's tag says nothing.
    s.set_tags(&issue.id, &["pr".into()]).unwrap();
    s.follow_github(&list).unwrap();
    let issue = find(&s, "Issue");
    assert_eq!((issue.tags.as_slice(), pill(&issue)), (&["pr".into()][..], None));
    s.unlink(&issue.id).unwrap();
    s.relink(&issue.id).unwrap();
    s.follow_github(&list).unwrap();
    assert_eq!(find(&s, "Issue").tags, ["pr"]);
}

#[test]
fn tasks_linked_before_the_tags_get_theirs_once() {
    let s = store();
    let list = [review(2, "Review"), wanted(1, "Issue")];
    s.follow_github(&[list[0].clone(), list[1].clone(), wanted(3, "Closed")])
        .unwrap();
    s.follow_github(&[issue(3, "Closed", IssueState::Closed)])
        .unwrap();
    before_kind_tags(&s);
    assert_eq!(find(&s, "Issue").tags, ["github", "helloworld"]);
    s.follow_github(&list).unwrap();
    assert_eq!(find(&s, "Issue").tags, ["github", "helloworld", "issue"]);
    assert_eq!(find(&s, "Review").tags, ["github", "helloworld", "pr"]);
    assert_eq!(find(&s, "Closed").tags, ["github", "helloworld", "issue"]);
    s.set_tags(&find(&s, "Issue").id, &[]).unwrap();
    s.follow_github(&list).unwrap();
    assert!(find(&s, "Issue").tags.is_empty());
}

#[test]
fn unlinking_takes_the_tag_and_undoing_it_brings_it_back() {
    let s = store();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let id = find(&s, "a").id;
    let tags = |s: &Store| s.task_by_id(&id).unwrap().tags;
    let (with, without) = (["github", "helloworld", "issue"], ["github", "helloworld"]);
    s.unlink(&id).unwrap();
    assert_eq!(tags(&s), without);
    assert!(s.undo().unwrap());
    assert_eq!(tags(&s), with);
    s.unlink(&id).unwrap();
    s.relink(&id).unwrap();
    assert_eq!(tags(&s), with);
    // Disconnecting GitHub unlinks too.
    s.release_github().unwrap();
    assert_eq!(tags(&s), without);
    s.follow_github(&[wanted(1, "a")]).unwrap();
    assert_eq!(tags(&s), with);
}

#[test]
fn a_task_can_follow_an_issue_opened_from_it() {
    let s = store();
    let (mine, other) = (
        s.add_task("inbox", "Mine", today()).unwrap(),
        s.add_task("inbox", "Other", today()).unwrap(),
    );
    s.link_issue(&mine, &wanted(1, "Mine"), true).unwrap();
    s.link_issue(&other, &wanted(2, "Other"), false).unwrap();
    assert!(s.knows_issue(42, 1) && !s.knows_issue(42, 3));
    assert!(matches!(
        s.link_issue(&mine, &wanted(3, "Mine"), true),
        Err(Error::Linked)
    ));
    // It isn't brought in again. Unassigned, only the one that was theirs goes.
    s.follow_github(&[wanted(1, "Mine")]).unwrap();
    assert_eq!(titles(&s).len(), 2);
    let unwanted = |n, title| issue(n, title, IssueState::Unwanted);
    s.follow_github(&[unwanted(1, "Mine"), unwanted(2, "Other")])
        .unwrap();
    assert_eq!(titles(&s), ["Other"]);
    s.follow_github(&[issue(2, "Other", IssueState::Closed)]).unwrap();
    assert!(find(&s, "Other").completed_at.is_some());
}

#[test]
fn only_open_tasks_that_dont_repeat_can_become_issues() {
    let s = store();
    let id = s.add_task("inbox", "x", today()).unwrap();
    s.can_link(&id).unwrap();
    let weekly = Schedule {
        start: Some(today()),
        repeat: Some(Repeat::parse_rrule("FREQ=WEEKLY").unwrap()),
        ..Default::default()
    };
    s.set_schedule(&id, &weekly).unwrap();
    assert!(s.can_link(&id).is_err());
    s.set_schedule(&id, &Schedule::default()).unwrap();
    s.set_completed(&id, true, today()).unwrap();
    assert!(s.can_link(&id).is_err());
}

#[test]
fn a_draft_has_the_notes_and_a_checklist_without_pictures() {
    let s = store();
    let id = s.add_task("inbox", "Crash", today()).unwrap();
    assert_eq!(s.issue_draft(&id).unwrap().body, "");
    let picture = not_core::markdown::image_markup(&s.add_image(b"\x89PNG\r\n\x1a\nx").unwrap());
    s.set_notes(
        &id,
        &format!("It crashes.\n{picture}\nOften.\n```\n{picture}\n```"),
    )
    .unwrap();
    let first = s.add_task(&id, "Find it", today()).unwrap();
    s.add_task(&first, "Bisect", today()).unwrap();
    let done = s.add_task(&id, "Reproduce", today()).unwrap();
    s.set_completed(&done, true, today()).unwrap();
    let draft = s.issue_draft(&id).unwrap();
    assert_eq!((draft.title.as_str(), draft.pictures), ("Crash", 1));
    assert_eq!(
        draft.body,
        format!("It crashes.\nOften.\n```\n{picture}\n```\n\n- [ ] Find it\n  - [ ] Bisect\n- [x] Reproduce")
    );
}

#[test]
fn issues_come_in_once_and_follow_github() {
    let s = store();
    let list = [wanted(2, "Newer"), wanted(1, "Older\n one")];
    s.follow_github(&list).unwrap();
    s.follow_github(&list).unwrap();
    assert_eq!(titles(&s), ["Newer", "Older one"]);
    let task = find(&s, "Older one");
    assert_eq!(task.tags, ["github", "helloworld", "issue"]);
    assert_eq!((task.start, task.deadline, task.priority), (None, None, 0));
    let link = task.link.unwrap();
    assert_eq!((link.repo.as_str(), link.number), ("octocat/hello.world", 1));
    assert_eq!(link.url, "https://github.com/octocat/hello.world/issues/1");

    // What the user added stays; the title, repository and state follow.
    s.set_notes(&task.id, "mine").unwrap();
    s.set_tags(&task.id, &["work".into()]).unwrap();
    let renamed = GithubIssue {
        repo: "octocat/hi".into(),
        ..issue(1, "Renamed", IssueState::Closed)
    };
    s.follow_github(&[renamed]).unwrap();
    let now = s.task_by_id(&task.id).unwrap();
    assert_eq!((now.title.as_str(), now.notes.as_str()), ("Renamed", "mine"));
    assert_eq!(now.tags, ["work"]);
    assert_eq!(now.link.unwrap().repo, "octocat/hi");
    assert!(now.completed_at.is_some());
    s.follow_github(&[wanted(1, "Renamed")]).unwrap();
    assert_eq!(s.task_by_id(&task.id).unwrap().completed_at, None, "reopened");

    // Nothing comes in for issues that aren't wanted.
    s.follow_github(&[
        issue(8, "x", IssueState::Closed),
        issue(9, "y", IssueState::Unwanted),
    ])
    .unwrap();
    assert_eq!(s.all_tasks().unwrap().len(), 2);
}

#[test]
fn following_an_unchanged_issue_writes_nothing_and_is_never_undone() {
    let s = store();
    s.add_task("inbox", "mine", today()).unwrap();
    let edits = s.edits();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let before = s.backup().unwrap();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    assert_eq!(s.backup().unwrap().len(), before.len());
    assert_eq!(
        s.edits(),
        edits,
        "an Undo offered for the user's change still holds"
    );
    assert!(s.undo().unwrap());
    assert_eq!(titles(&s), ["a"], "undo takes back the user's own change");
}

#[test]
fn a_linked_task_is_only_changed_on_github() {
    let s = store();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let id = find(&s, "a").id;
    let refused = |r: not_core::Result<()>| assert!(matches!(r, Err(Error::Linked)), "{r:?}");
    let schedule = Schedule {
        start: Some(today()),
        ..Schedule::default()
    };
    let repeating = Schedule {
        repeat: Some(Repeat::parse_rrule("FREQ=DAILY").unwrap()),
        ..schedule
    };
    refused(s.set_completed(&id, true, today()));
    refused(s.set_completed_all(std::slice::from_ref(&id), true, today()));
    refused(s.rename(&id, "b"));
    refused(s.set_schedule(&id, &repeating));
    s.follow_github(&[issue(1, "a", IssueState::Closed)]).unwrap();
    refused(s.set_completed(&id, false, today()));
    s.follow_github(&[wanted(1, "a")]).unwrap();

    // The rest is the user's.
    s.rename(&id, "a").unwrap();
    s.set_schedule(&id, &schedule).unwrap();
    s.set_priority(&id, 3).unwrap();
    // Several at once: the others are completed.
    let other = s.add_task("inbox", "other", today()).unwrap();
    s.set_completed_all(&[id.clone(), other.clone()], true, today())
        .unwrap();
    assert!(s.task_by_id(&other).unwrap().completed_at.is_some());
    assert!(s.task_by_id(&id).unwrap().completed_at.is_none());
}

#[test]
fn what_an_older_app_does_to_a_linked_task_is_put_right() {
    let s = store();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let id = find(&s, "a").id;
    change_with_an_old_app(&s, &id);
    let task = s.task_by_id(&id).unwrap();
    assert_eq!((task.title.as_str(), task.completed_at), ("typed", Some(1)));
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let task = s.task_by_id(&id).unwrap();
    assert_eq!((task.title.as_str(), task.completed_at), ("a", None));
}

#[test]
fn completing_a_parent_leaves_the_linked_subtask_open() {
    let s = store();
    let parent = s.add_task("inbox", "parent", today()).unwrap();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let id = find(&s, "a").id;
    s.move_task_before(&id, Some(&parent), None).unwrap();
    s.set_completed(&parent, true, today()).unwrap();
    assert!(s.task_by_id(&parent).unwrap().completed_at.is_some());
    assert_eq!(s.task_by_id(&id).unwrap().completed_at, None);
    s.follow_github(&[issue(1, "a", IssueState::Closed)]).unwrap();
    assert!(s.task_by_id(&id).unwrap().completed_at.is_some());
}

#[test]
fn a_repeating_parent_moves_on_without_reopening_an_issue() {
    let s = store();
    let daily = Schedule {
        start: Some(today()),
        repeat: Some(Repeat::parse_rrule("FREQ=DAILY").unwrap()),
        ..Schedule::default()
    };
    let parent = s
        .add_task_with("inbox", "parent", &daily, 0, &[], today())
        .unwrap();
    s.follow_github(&[wanted(2, "open"), wanted(1, "closed")])
        .unwrap();
    let (open, closed) = (find(&s, "open").id, find(&s, "closed").id);
    for id in [&open, &closed] {
        s.move_task_before(id, Some(&parent), None).unwrap();
    }
    s.follow_github(&[issue(1, "closed", IssueState::Closed)])
        .unwrap();
    s.set_completed(&parent, true, today()).unwrap();

    let open = s.task_by_id(&open).unwrap();
    assert_eq!(
        (open.parent_id.as_deref(), open.completed_at),
        (Some(&*parent), None)
    );
    let closed = s.task_by_id(&closed).unwrap();
    assert!(closed.completed_at.is_some());
    assert_ne!(
        closed.parent_id.as_deref(),
        Some(&*parent),
        "with the day it was done"
    );
    assert_eq!(s.all_tasks().unwrap().len(), 4, "no copies of either");
}

#[test]
fn an_unlinked_or_deleted_task_is_left_alone() {
    let s = store();
    let list = [wanted(3, "purged"), wanted(2, "deleted"), wanted(1, "unlinked")];
    s.follow_github(&list).unwrap();
    let unlinked = find(&s, "unlinked").id;
    s.unlink(&unlinked).unwrap();
    assert_eq!(s.task_by_id(&unlinked).unwrap().link, None);
    assert!(s.unlink(&unlinked).is_err());
    s.rename(&unlinked, "own").unwrap();
    s.delete(&find(&s, "purged").id).unwrap();
    s.empty_trash().unwrap();
    let deleted = find(&s, "deleted").id;
    s.delete(&deleted).unwrap();

    for state in [
        IssueState::Closed,
        IssueState::Wanted,
        IssueState::Unwanted,
        IssueState::Wanted,
    ] {
        let now: Vec<_> = list.iter().map(|i| GithubIssue { state, ..i.clone() }).collect();
        s.follow_github(&now).unwrap();
        assert_eq!(titles(&s), ["own"], "{state:?}");
        assert_eq!(find(&s, "own").completed_at, None);
    }
    // Taken out of the trash, it follows again.
    s.restore_from_trash(&deleted).unwrap();
    s.follow_github(&[issue(2, "now", IssueState::Closed)]).unwrap();
    assert!(s.task_by_id(&deleted).unwrap().completed_at.is_some());
}

#[test]
fn undoing_an_unlink_links_again() {
    let s = store();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let id = find(&s, "a").id;
    s.unlink(&id).unwrap();
    s.follow_github(&[wanted(1, "b")]).unwrap();
    assert_eq!(s.task_by_id(&id).unwrap().title, "a");
    assert!(s.undo().unwrap());
    assert!(s.task_by_id(&id).unwrap().link.is_some());
    s.follow_github(&[wanted(1, "b")]).unwrap();
    assert_eq!(s.task_by_id(&id).unwrap().title, "b");
}

#[test]
fn an_unlinked_task_can_be_linked_again() {
    let s = store();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let id = find(&s, "a").id;
    let link = s.task_by_id(&id).unwrap().link;
    s.unlink(&id).unwrap();
    assert!(s.is_unlinked(&id));
    s.relink(&id).unwrap();
    assert!(!s.is_unlinked(&id));
    assert_eq!(s.task_by_id(&id).unwrap().link, link);
    let own = s.add_task("inbox", "own", today()).unwrap();
    assert!(!s.is_unlinked(&own));
    assert!(s.relink(&own).is_err());
    // Nobody reads the issue after disconnecting.
    s.release_github().unwrap();
    assert!(s.relink(&id).is_err());
}

#[test]
fn an_unwanted_issue_goes_to_the_trash_and_comes_back() {
    let s = store();
    s.follow_github(&[wanted(1, "a")]).unwrap();
    let id = find(&s, "a").id;
    s.set_notes(&id, "mine").unwrap();
    let unwanted = [issue(1, "a", IssueState::Unwanted)];
    s.follow_github(&unwanted).unwrap();
    assert!(titles(&s).is_empty());
    assert_eq!(s.trash().unwrap().len(), 1);
    s.follow_github(&[wanted(1, "a2")]).unwrap();
    let back = s.task_by_id(&id).unwrap();
    assert_eq!((back.title.as_str(), back.notes.as_str()), ("a2", "mine"));

    // Restored by hand, it stays and still follows.
    s.follow_github(&unwanted).unwrap();
    s.restore_from_trash(&id).unwrap();
    s.follow_github(&[issue(1, "a3", IssueState::Unwanted)]).unwrap();
    assert_eq!(titles(&s), ["a3"]);

    // Purged by the time it's wanted again: a new task.
    s.follow_github(&[wanted(1, "a3")]).unwrap();
    s.follow_github(&unwanted).unwrap();
    s.empty_trash().unwrap();
    s.follow_github(&[wanted(1, "a4")]).unwrap();
    assert_eq!(titles(&s), ["a4"]);
}

#[test]
fn disconnecting_keeps_normal_tasks_and_connecting_again_links_them() {
    let s = store();
    let list = [wanted(3, "deleted"), wanted(2, "unlinked"), wanted(1, "a")];
    s.follow_github(&list).unwrap();
    let id = find(&s, "a").id;
    s.unlink(&find(&s, "unlinked").id).unwrap();
    let deleted = find(&s, "deleted").id;
    s.delete(&deleted).unwrap();
    s.release_github().unwrap();
    assert!(s.github_links().is_empty());
    s.set_completed(&id, true, today()).unwrap();
    s.restore_from_trash(&deleted).unwrap();
    s.rename(&deleted, "restored").unwrap();

    s.follow_github(&list).unwrap();
    let all = s.all_tasks().unwrap();
    assert_eq!(all.len(), 3, "no duplicates");
    let again = s.task_by_id(&id).unwrap();
    assert!(again.link.is_some());
    assert_eq!(again.completed_at, None);
    assert_eq!(find(&s, "unlinked").link, None);
}

#[test]
fn changes_on_two_devices_merge() {
    let (server, phone, mut log) = (store(), store(), Log::default());
    server
        .follow_github(&[wanted(3, "c"), wanted(2, "b"), wanted(1, "a")])
        .unwrap();
    let sync = |log: &mut Log| {
        for _ in 0..2 {
            log.sync(&server);
            log.sync(&phone);
        }
    };
    sync(&mut log);
    assert_eq!(titles(&phone), ["c", "b", "a"]);
    assert!(matches!(
        phone.set_completed(&find(&phone, "a").id, true, today()),
        Err(Error::Linked)
    ));

    // At the same time: unlinked and closed; deleted and renamed; unlinked and unassigned.
    let (a, b, c) = (find(&phone, "a").id, find(&phone, "b").id, find(&phone, "c").id);
    phone.unlink(&a).unwrap();
    phone.delete(&b).unwrap();
    phone.unlink(&c).unwrap();
    let now = [
        issue(3, "c", IssueState::Unwanted),
        wanted(2, "b2"),
        GithubIssue {
            repo: "octocat/moved".into(),
            ..issue(1, "a2", IssueState::Closed)
        },
    ];
    server.follow_github(&now).unwrap();
    sync(&mut log);
    server.follow_github(&now).unwrap();
    sync(&mut log);
    for s in [&server, &phone] {
        assert_eq!(titles(s), ["a2"], "b and c are in the trash");
        assert_eq!(
            s.task_by_id(&a).unwrap().link,
            None,
            "the update doesn't link it again"
        );
        assert_eq!(s.trash().unwrap().len(), 2);
    }
    // A normal task now: what GitHub did last stays, and can be changed.
    phone.set_completed(&a, false, today()).unwrap();
    sync(&mut log);
    server.follow_github(&now).unwrap();
    assert_eq!(server.task_by_id(&a).unwrap().completed_at, None);
}
