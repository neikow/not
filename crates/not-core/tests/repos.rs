//! `@owner/repo` in smart lists (ADR 0048). The "server" is a store that follows GitHub.

use not_core::date::Date;
use not_core::{Error, GithubIssue, INBOX, IssueState, Repo, Store, Task};
mod common;

use common::Log;

fn today() -> Date {
    Date::parse("2026-11-08").unwrap()
}

fn repo(id: i64, name: &str) -> Repo {
    Repo {
        id,
        name: name.into(),
        private: false,
        installed: true,
    }
}

fn issue(repo: &Repo, number: u64, title: &str, state: IssueState) -> GithubIssue {
    GithubIssue {
        repo_id: repo.id,
        repo: repo.name.clone(),
        number,
        title: title.into(),
        url: format!("https://github.com/{}/issues/{number}", repo.name),
        state,
    }
}

/// With `acme/app` and `acme/site`.
fn store() -> Store {
    let s = Store::open_in_memory().unwrap();
    s.follow_repos(&[repo(1, "acme/app"), repo(2, "acme/site")])
        .unwrap();
    s
}

fn names(s: &Store) -> Vec<String> {
    s.repos().into_iter().map(|r| r.name).collect()
}

fn find(s: &Store, title: &str) -> Task {
    let all = s.all_tasks().unwrap();
    all.into_iter().find(|t| t.title == title).unwrap()
}

fn in_repo(s: &Store, title: &str, repo: &str) -> String {
    let id = s.add_task(INBOX, title, today()).unwrap();
    s.set_repo(&id, Some(repo)).unwrap();
    id
}

fn count(s: &Store, query: &str) -> u32 {
    s.count_query(query, today()).unwrap()
}

#[test]
fn a_list_shows_issues_and_other_tasks_of_a_repository() {
    let s = store();
    s.follow_github(&[
        issue(&repo(1, "acme/app"), 1, "Crash", IssueState::Wanted),
        issue(&repo(2, "acme/site"), 2, "Typo", IssueState::Wanted),
    ])
    .unwrap();
    in_repo(&s, "Plan", "ACME/app");
    s.add_task(INBOX, "Milk", today()).unwrap();
    assert_eq!(count(&s, "@acme/app"), 2);
    assert_eq!(count(&s, "@Acme/App"), 2, "case doesn't matter");
    assert_eq!(count(&s, "@acme/app or @acme/site"), 3);
    assert_eq!(count(&s, "-@acme/app"), 2);
    assert_eq!(count(&s, "@acme/app #issue"), 1);
    assert_eq!(count(&s, "@acme/unknown"), 0, "a repository, known or not");
    assert_eq!(find(&s, "Crash").repo.as_deref(), Some("acme/app"));
    assert_eq!(find(&s, "Plan").repo.as_deref(), Some("acme/app"));
    assert_eq!(find(&s, "Milk").repo, None);
}

#[test]
fn what_is_added_to_a_list_is_in_its_repository() {
    let s = store();
    let list = s.create_view("App", "@acme/app #bug").unwrap();
    s.add_task(&list, "Typed", today()).unwrap();
    s.quick_add(&list, "Quick !1", today(), &[]).unwrap();
    for title in ["Typed", "Quick"] {
        let task = find(&s, title);
        assert_eq!(task.repo.as_deref(), Some("acme/app"), "{title}");
        assert!(task.tags.contains(&"bug".to_owned()) && task.link.is_none());
    }
    assert_eq!(count(&s, "@acme/app #bug"), 2);
    // Of alternatives, the first, as with tags.
    let either = s.create_view("Either", "@acme/app or @acme/site").unwrap();
    s.add_task(&either, "Which", today()).unwrap();
    assert_eq!(find(&s, "Which").repo.as_deref(), Some("acme/app"));
}

#[test]
fn subtasks_are_in_the_repository_above_them() {
    let s = store();
    let list = s.create_view("App", "@acme/app").unwrap();
    let parent = in_repo(&s, "Parent", "acme/app");
    let child = s.add_task(&parent, "Child", today()).unwrap();
    assert_eq!(count(&s, "-@acme/app"), 0);
    s.set_repo(&child, Some("acme/site")).unwrap();
    assert_eq!(count(&s, "@acme/site"), 1, "its own comes first");
    s.set_repo(&child, None).unwrap();
    assert!(s.outdent_in_view(&list, &child).unwrap());
    assert_eq!(find(&s, "Child").parent_id, None);
    assert_eq!(count(&s, "@acme/app"), 2, "it stays in the list");
}

#[test]
fn a_repository_is_set_and_removed() {
    let s = store();
    let id = in_repo(&s, "Plan", "acme/app");
    assert!(matches!(
        s.set_repo(&id, Some("acme/unknown")),
        Err(Error::NotFound(_))
    ));
    s.set_repo(&id, None).unwrap();
    assert_eq!(s.task_by_id(&id).unwrap().repo, None);
    assert!(s.undo().unwrap());
    assert_eq!(s.task_by_id(&id).unwrap().repo.as_deref(), Some("acme/app"));

    s.follow_github(&[issue(&repo(1, "acme/app"), 1, "Crash", IssueState::Wanted)])
        .unwrap();
    let linked = find(&s, "Crash").id;
    assert!(matches!(
        s.set_repo(&linked, Some("acme/site")),
        Err(Error::Linked)
    ));
}

#[test]
fn an_unlinked_task_stays_in_its_repository() {
    let s = store();
    let app = repo(1, "acme/app");
    s.follow_github(&[
        issue(&app, 1, "Mine", IssueState::Wanted),
        issue(&app, 2, "Other", IssueState::Wanted),
    ])
    .unwrap();
    s.unlink(&find(&s, "Mine").id).unwrap();
    let mine = find(&s, "Mine");
    assert_eq!((mine.link, mine.repo.as_deref()), (None, Some("acme/app")));

    // Disconnected: what tasks are in is kept, the rest goes.
    s.release_github().unwrap();
    s.follow_repos(&[]).unwrap();
    assert_eq!(names(&s), ["acme/app"]);
    assert_eq!(count(&s, "@acme/app"), 2);
}

#[test]
fn a_repository_in_the_trash_is_kept_until_its_tasks_are_gone() {
    let s = store();
    let id = in_repo(&s, "Plan", "acme/app");
    s.delete(&id).unwrap();
    s.follow_repos(&[]).unwrap();
    assert_eq!(names(&s), ["acme/app"]);
    s.restore_from_trash(&id).unwrap();
    assert_eq!(s.task_by_id(&id).unwrap().repo.as_deref(), Some("acme/app"));
    s.delete(&id).unwrap();
    s.delete_forever(&id).unwrap();
    s.follow_repos(&[]).unwrap();
    assert!(names(&s).is_empty());
}

#[test]
fn lists_and_tasks_follow_a_renamed_repository() {
    let s = store();
    let id = in_repo(&s, "Plan", "acme/app");
    let list = s.create_view("App", "#bug or -@Acme/App !1").unwrap();
    s.follow_repos(&[repo(1, "acme/core"), repo(2, "acme/site")])
        .unwrap();
    let query = |s: &Store| {
        let views = s.views(today()).unwrap();
        views.into_iter().find(|v| v.id == list).unwrap().query
    };
    assert_eq!(query(&s), "#bug or -@acme/core !1");
    assert_eq!(s.task_by_id(&id).unwrap().repo.as_deref(), Some("acme/core"));
    assert_eq!(count(&s, "@acme/core"), 1);
}

#[test]
fn following_again_writes_nothing_and_undo_leaves_it() {
    let s = store();
    let mut log = Log::default();
    log.push(&s);
    let before = log.updates().len();
    s.follow_repos(&[repo(2, "acme/site"), repo(1, "acme/app")])
        .unwrap();
    log.push(&s);
    assert_eq!(log.updates().len(), before);
    assert!(!s.can_undo());
}

#[test]
fn a_filter_is_completed_as_it_is_typed() {
    let s = store();
    let complete = |query: &str| -> Vec<String> {
        let found = s.complete_repo(query).into_iter();
        found.map(|c| c.query).collect()
    };
    assert_eq!(complete("#bug @"), ["#bug @acme/app", "#bug @acme/site"]);
    assert_eq!(complete("#bug -@SI"), ["#bug -@acme/site"]);
    assert_eq!(complete("é\u{a0}@app"), ["é\u{a0}@acme/app"]);
    for nothing in ["", "#bug", "@acme/app", "@acme/app ", "@nope"] {
        assert!(complete(nothing).is_empty(), "{nothing}");
    }
}

#[test]
fn devices_have_the_repositories_and_merge_their_changes() {
    let (server, phone, mac) = (
        store(),
        Store::open_in_memory().unwrap(),
        Store::open_in_memory().unwrap(),
    );
    let mut log = Log::default();
    let id = phone.add_task(INBOX, "Plan", today()).unwrap();
    for s in [&server, &phone, &mac] {
        log.sync(s);
    }
    log.pull(&phone);
    assert_eq!(names(&phone), ["acme/app", "acme/site"]);

    // The repository set here, the title there, and it's renamed on GitHub, all at once.
    phone.set_repo(&id, Some("acme/app")).unwrap();
    mac.rename(&id, "Roadmap").unwrap();
    server
        .follow_repos(&[repo(1, "acme/core"), repo(2, "acme/site")])
        .unwrap();
    for _ in 0..2 {
        for s in [&server, &phone, &mac] {
            log.sync(s);
        }
    }
    for s in [&server, &phone, &mac] {
        let task = s.task_by_id(&id).unwrap();
        assert_eq!(
            (task.title.as_str(), task.repo.as_deref()),
            ("Roadmap", Some("acme/core"))
        );
        assert_eq!(count(s, "@acme/core"), 1);
    }
}

#[test]
fn an_export_says_the_repository() {
    let s = store();
    in_repo(&s, "Plan", "acme/app");
    assert!(s.export_json(today()).unwrap().contains(r#""repo": "acme/app""#));
}

#[test]
fn a_repeating_tasks_done_copy_is_in_its_repository() {
    let s = store();
    let list = s.create_view("App", "@acme/app").unwrap();
    let id = s.quick_add(&list, "Triage every day", today(), &[]).unwrap();
    s.set_completed(&id, true, today()).unwrap();
    let done = s.create_view("Done", "@acme/app done").unwrap();
    let outline = s.view_outline(&done, today()).unwrap();
    let repos: Vec<_> = outline.completed.iter().map(|r| r.task.repo.as_deref()).collect();
    assert_eq!(repos, [Some("acme/app")]);
}
