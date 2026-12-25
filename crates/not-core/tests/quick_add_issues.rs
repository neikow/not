//! `@owner/repo` in quick add opens an issue (ADR 0048). The "server" is a store that follows GitHub.

use not_core::date::Date;
use not_core::{
    GithubIssue, INBOX, IssueAsk, IssueState, IssueWait, NoIssue, Repo, RepoAsk, Store, Task, TokenKind,
    WantedIssue,
};
mod common;

use common::Log;

fn today() -> Date {
    Date::parse("2026-11-08").unwrap()
}

fn repo(id: i64, name: &str, private: bool) -> Repo {
    Repo {
        id,
        name: name.into(),
        private,
        installed: true,
    }
}

fn repos() -> [Repo; 2] {
    [repo(1, "acme/app", false), repo(2, "acme/secret", true)]
}

/// With public `acme/app` and private `acme/secret`.
fn store() -> Store {
    let s = Store::open_in_memory().unwrap();
    s.follow_repos(&repos()).unwrap();
    s
}

fn ask_in(s: &Store, target: &str, input: &str, dismissed: &[String]) -> Option<RepoAsk> {
    s.quick_add_repo(target, input, today(), dismissed).unwrap()
}

fn ask(s: &Store, input: &str) -> Option<RepoAsk> {
    ask_in(s, INBOX, input, &[])
}

fn add_with(s: &Store, input: &str, confirmed: Option<&RepoAsk>) -> not_core::Result<String> {
    s.quick_add_confirmed(INBOX, input, today(), None, &[], confirmed)
}

/// Adds `input` as asked and confirmed.
fn add(s: &Store, input: &str) -> String {
    add_with(s, input, ask(s, input).as_ref()).unwrap()
}

fn task(s: &Store, id: &str) -> Task {
    s.task_by_id(id).unwrap()
}

#[test]
fn only_known_repositories_are_recognised() {
    let s = store();
    let parse = |input: &str| s.parse_known(input, today(), None, &[]);
    let p = parse("Fix it @ACME/App, tomorrow");
    assert_eq!(
        (p.title.as_str(), p.repo.as_deref()),
        ("Fix it", Some("acme/app"))
    );
    assert!(p.tokens.iter().any(|t| t.kind == TokenKind::Repo));
    assert_eq!(p.schedule.start, Some(Date::parse("2026-11-09").unwrap()));

    for text in ["Ask @acme", "Ask @acme/unknown", "mail me@acme/app"] {
        let p = parse(text);
        assert_eq!((p.title.as_str(), p.repo), (text, None));
    }
    // What `@` already meant.
    assert_eq!(parse("Call @ 7").schedule.time, Some(7 * 60));
    let p = parse("Call @18:30 @acme/app");
    assert_eq!(
        (p.schedule.time, p.repo.as_deref()),
        (Some(18 * 60 + 30), Some("acme/app"))
    );

    let dismissed = ["@acme/app".to_owned()];
    let p = s.parse_known("Fix @acme/app", today(), None, &dismissed);
    assert_eq!((p.title.as_str(), p.repo), ("Fix @acme/app", None), "taken back");
}

#[test]
fn it_says_what_would_be_opened() {
    let s = store();
    let public = ask(&s, "Crash  at start tomorrow #bug @acme/app").unwrap();
    assert_eq!(
        public,
        RepoAsk {
            repo: "acme/app".into(),
            typed: true,
            title: "Crash at start".into(),
            issue: IssueAsk::Public,
        }
    );
    assert_eq!(ask(&s, "Crash @acme/secret").unwrap().issue, IssueAsk::Private);
    // Kept for its task after the app was taken off it.
    let [app, secret] = repos();
    s.follow_repos(&[app, secret, repo(3, "other/lib", false)])
        .unwrap();
    s.quick_add(INBOX, "Old @other/lib", today(), &[]).unwrap();
    s.follow_repos(&repos()).unwrap();
    for (input, why) in [
        ("@acme/app", NoIssue::Title),
        ("Crash every day @acme/app", NoIssue::Repeats),
        ("Crash @other/lib", NoIssue::NoApp),
    ] {
        assert_eq!(ask(&s, input).unwrap().issue, IssueAsk::No(why), "{input}");
    }
    assert_eq!(ask(&s, "Crash"), None);
}

#[test]
fn an_issue_is_only_asked_for_once_confirmed() {
    let s = store();
    let plain = task(&s, &s.quick_add(INBOX, "Crash @acme/app", today(), &[]).unwrap());
    assert_eq!((plain.repo.as_deref(), plain.issue), (Some("acme/app"), None));
    assert_eq!(s.wanted_issues(), []);

    let id = add(&s, "Leak @acme/secret");
    assert_eq!(task(&s, &id).issue, Some(IssueWait::Waiting));
    let wanted = WantedIssue {
        task: id.clone(),
        repo: 2,
        title: "Leak".into(),
        private: true,
    };
    assert_eq!(s.wanted_issues(), [wanted]);

    // The title of the issue is the one confirmed, whatever the task's becomes.
    s.rename(&id, "Leak, with my notes").unwrap();
    assert_eq!(s.wanted_issues()[0].title, "Leak");

    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.wanted_issues(), [], "undone before it was opened");
}

#[test]
fn what_changed_since_it_was_shown_is_refused() {
    let s = store();
    let shown = ask(&s, "Crash @acme/app").unwrap();
    for other in ["Crash!! @acme/app", "Crash @acme/secret", "Crash"] {
        assert!(add_with(&s, other, Some(&shown)).is_err(), "{other}");
    }
    // A date isn't in the issue.
    add_with(&s, "Crash @acme/app tomorrow", Some(&shown)).unwrap();

    let shown = ask(&s, "Leak @acme/secret").unwrap();
    let mut now = repos();
    now[1].private = false;
    s.follow_repos(&now).unwrap();
    assert!(
        add_with(&s, "Leak @acme/secret", Some(&shown)).is_err(),
        "public by now"
    );
    assert_eq!(s.all_tasks().unwrap().len(), 1);
}

#[test]
fn a_repository_list_works_as_if_it_was_typed() {
    let s = store();
    let list = s.create_view("App", "@acme/app").unwrap();
    let from_list = ask_in(&s, &list, "Crash", &[]).unwrap();
    assert_eq!((from_list.repo.as_str(), from_list.typed), ("acme/app", false));
    assert_eq!(from_list.issue, IssueAsk::Public);
    let add = |input: &str, dismissed: &[String], ask: Option<&RepoAsk>| {
        let id = s.quick_add_confirmed(&list, input, today(), None, dismissed, ask);
        task(&s, &id.unwrap())
    };
    let made = add("Crash", &[], Some(&from_list));
    assert_eq!(made.issue, Some(IssueWait::Waiting));

    // Another one typed wins.
    let typed = ask_in(&s, &list, "Leak @acme/secret", &[]).unwrap();
    assert_eq!((typed.repo.as_str(), typed.typed), ("acme/secret", true));

    // Taken off.
    let off = ["@acme/app".to_owned()];
    assert_eq!(ask_in(&s, &list, "Crash", &off), None);
    let made = add("Mine", &off, None);
    assert_eq!((made.repo, made.issue), (None, None));
}

#[test]
fn a_subtask_can_be_an_issue_too() {
    let s = store();
    let parent = s.add_task(INBOX, "Release", today()).unwrap();
    let shown = ask_in(&s, &parent, "Crash @acme/secret", &[]).unwrap();
    let id = s
        .quick_add_confirmed(&parent, "Crash @acme/secret", today(), None, &[], Some(&shown))
        .unwrap();
    assert_eq!(s.wanted_issues()[0].task, id);
}

#[test]
fn added_offline_it_waits_for_the_server() {
    let (phone, server) = (Store::open_in_memory().unwrap(), store());
    let mut log = Log::default();
    log.sync(&server);
    log.sync(&phone);
    let id = add(&phone, "Leak @acme/secret");
    assert_eq!(server.wanted_issues(), []);
    log.sync(&phone);
    log.sync(&server);
    assert_eq!(server.wanted_issues().len(), 1);

    let issue = GithubIssue {
        repo_id: 2,
        repo: "acme/secret".into(),
        number: 7,
        title: "Leak".into(),
        url: "https://github.com/acme/secret/issues/7".into(),
        state: IssueState::Wanted,
    };
    server.link_issue(&id, &issue, true).unwrap();
    log.sync(&server);
    log.sync(&phone);
    let t = task(&phone, &id);
    assert_eq!((t.link.unwrap().number, t.issue), (7, None));
    assert_eq!(phone.wanted_issues(), []);
}

#[test]
fn a_refusal_stays_on_the_task_until_its_repository_changes() {
    let s = store();
    let id = add(&s, "Leak @acme/secret");
    s.refuse_issue(&id, "Issues are turned off").unwrap();
    assert_eq!(
        task(&s, &id).issue,
        Some(IssueWait::Refused("Issues are turned off".into()))
    );
    assert_eq!(s.wanted_issues(), []);
    s.set_repo(&id, Some("acme/app")).unwrap();
    assert_eq!(task(&s, &id).issue, None);
}

#[test]
fn a_task_done_deleted_or_moved_is_not_published() {
    let s = store();
    let done = add(&s, "Done @acme/secret");
    s.set_completed(&done, true, today()).unwrap();
    assert_eq!(task(&s, &done).issue, None);
    let deleted = add(&s, "Deleted @acme/secret");
    s.delete(&deleted).unwrap();
    let moved = add(&s, "Moved @acme/secret");
    s.set_repo(&moved, Some("acme/app")).unwrap();
    assert_eq!(s.wanted_issues(), []);
}

#[test]
fn disconnecting_github_ends_the_wait() {
    let s = store();
    let id = add(&s, "Leak @acme/secret");
    s.release_github().unwrap();
    assert!(matches!(task(&s, &id).issue, Some(IssueWait::Refused(_))));
    assert_eq!(s.wanted_issues(), []);
}

#[test]
fn guests_and_pasted_lines_open_nothing() {
    let s = store();
    let guest = task(
        &s,
        &s.quick_add_as_guest(INBOX, "Hi @acme/secret", today()).unwrap(),
    );
    assert_eq!((guest.title.as_str(), guest.repo), ("Hi @acme/secret", None));

    s.quick_add_lines(INBOX, "One @acme/app\nTwo", today(), None)
        .unwrap();
    let all = s.all_tasks().unwrap();
    let one = all.iter().find(|t| t.title == "One").unwrap();
    assert_eq!(one.repo.as_deref(), Some("acme/app"));
    assert_eq!(s.wanted_issues(), []);
}
