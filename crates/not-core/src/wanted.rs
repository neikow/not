//! Issues asked for in quick add with `@owner/repo` (ADR 0048). Publishing can't be undone, so the app shows
//! a [`RepoAsk`] and hands it back once it's confirmed. The task then waits, also offline, until the server
//! has opened the issue or says why not.

use std::collections::HashMap;

use loro::{LoroMap, LoroValue, ValueOrContainer};

use crate::date::Date;
use crate::links::ORIGIN;
use crate::parse::ParsedTask;
use crate::projection::{self, COMPLETED_AT, KIND_TASK, meta_i64, meta_str};
use crate::repos::REPO;
use crate::store::{NewTask, Store, clean_title};
use crate::{Error, Result, links, parse};

/// On a task: the issue it waits for, `{repo, title, private}`.
const WANTED: &str = "issue_wanted";
/// On a task: why no issue was opened.
const REFUSED: &str = "issue_refused";

/// The repository a quick-added task would be in, and whether that opens an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoAsk {
    /// `owner/name`.
    pub repo: String,
    /// Typed, rather than the list's.
    pub typed: bool,
    /// The issue's, exactly.
    pub title: String,
    pub issue: IssueAsk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueAsk {
    /// One press opens it.
    Private,
    /// Anyone could read it: to be said, and confirmed.
    Public,
    No(NoIssue),
}

impl IssueAsk {
    /// To say before the task is added; empty when there's nothing to know.
    pub fn note(&self) -> &'static str {
        match self {
            Self::Private => "",
            Self::Public => "Public: anyone can read this",
            Self::No(why) => why.label(),
        }
    }
}

/// Why quick add opens no issue in a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoIssue {
    /// There is none yet.
    Title,
    Repeats,
    /// The GitHub app isn't on the repository.
    NoApp,
}

impl NoIssue {
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "No issue: it needs a title",
            Self::Repeats => "No issue: the task repeats",
            Self::NoApp => "No issue: the GitHub app isn't on this repository",
        }
    }
}

/// How the issue asked for with a task is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueWait {
    Waiting,
    /// Why there is none.
    Refused(String),
}

impl IssueWait {
    /// For the task's row.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Waiting => "Issue waiting",
            Self::Refused(_) => "No issue opened",
        }
    }
}

/// An issue the server is to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedIssue {
    pub task: String,
    /// GitHub's id.
    pub repo: i64,
    pub title: String,
    /// The repository was private when this was confirmed.
    pub private: bool,
}

pub(crate) fn clear(meta: &LoroMap) -> Result<()> {
    for key in [WANTED, REFUSED] {
        if meta.get(key).is_some() {
            meta.delete(key)?;
        }
    }
    Ok(())
}

fn read(meta: &LoroMap, task: String) -> Option<WantedIssue> {
    let Some(ValueOrContainer::Value(LoroValue::Map(v))) = meta.get(WANTED) else {
        return None;
    };
    let (Some(LoroValue::I64(repo)), Some(LoroValue::String(title)), Some(LoroValue::Bool(private))) =
        (v.get("repo"), v.get("title"), v.get("private"))
    else {
        return None;
    };
    Some(WantedIssue {
        task,
        repo: *repo,
        title: title.to_string(),
        private: *private,
    })
}

/// As the read model keeps it: whether it waits, and why it was refused.
pub(crate) fn columns(meta: &LoroMap) -> (bool, Option<String>) {
    if links::is_linked(meta) || meta.get(COMPLETED_AT).is_some() {
        return (false, None);
    }
    (read(meta, String::new()).is_some(), meta_str(meta, REFUSED))
}

impl Store {
    /// What quick add makes of `input`, with the GitHub repositories there are.
    pub fn parse_known(
        &self,
        input: &str,
        today: Date,
        minute: Option<u32>,
        dismissed: &[String],
    ) -> ParsedTask {
        let repos: Vec<String> = if input.contains('@') {
            self.repos().into_iter().map(|r| r.name).collect()
        } else {
            Vec::new()
        };
        parse::parse_task_in(input, today, minute, dismissed, &repos)
    }

    /// What adding `input` to `target` would do about GitHub: nothing without a repository, typed or the
    /// list's. The list's is left out with `@owner/repo` in `dismissed`.
    pub fn quick_add_repo(
        &self,
        target: &str,
        input: &str,
        today: Date,
        dismissed: &[String],
    ) -> Result<Option<RepoAsk>> {
        let parsed = self.parse_known(input, today, None, dismissed);
        self.ask(target, &parsed, today, dismissed)
    }

    fn ask(
        &self,
        target: &str,
        parsed: &ParsedTask,
        today: Date,
        dismissed: &[String],
    ) -> Result<Option<RepoAsk>> {
        let typed = parsed.repo.is_some();
        let from_list = || -> Result<Option<String>> {
            let list = self.target(target, today)?.1.and_then(|d| d.repo);
            Ok(list.filter(|r| !is_dismissed(r, dismissed)))
        };
        let name = match &parsed.repo {
            Some(repo) => Some(repo.clone()),
            None => from_list()?,
        };
        let known = name.and_then(|n| self.repos().into_iter().find(|r| r.name.eq_ignore_ascii_case(&n)));
        let Some(repo) = known else { return Ok(None) };
        let issue = if parsed.title.is_empty() {
            IssueAsk::No(NoIssue::Title)
        } else if parsed.schedule.repeat.is_some() {
            IssueAsk::No(NoIssue::Repeats)
        } else if !repo.installed {
            IssueAsk::No(NoIssue::NoApp)
        } else if repo.private {
            IssueAsk::Private
        } else {
            IssueAsk::Public
        };
        Ok(Some(RepoAsk {
            repo: repo.name,
            typed,
            title: clean_title(&parsed.title).unwrap_or_default(),
            issue,
        }))
    }

    /// Parses `input` (see [`parse::parse_task`]) and adds the task as [`Store::add_task_with`] does.
    /// With `confirmed`, what [`Store::quick_add_repo`] said and the user saw, it also asks for the
    /// issue. Refused when that is no longer what would happen. Returns the new task's id.
    pub fn quick_add_confirmed(
        &self,
        target: &str,
        input: &str,
        today: Date,
        minute: Option<u32>,
        dismissed: &[String],
        confirmed: Option<&RepoAsk>,
    ) -> Result<String> {
        let parsed = self.parse_known(input, today, minute, dismissed);
        let mut wanted = None;
        if let Some(confirmed) = confirmed {
            let now = self.ask(target, &parsed, today, dismissed)?;
            if now.as_ref() != Some(confirmed) {
                return Err(Error::Invalid(
                    "the repository changed meanwhile: check it, then add the task again".into(),
                ));
            }
            wanted = match confirmed.issue {
                IssueAsk::No(_) => None,
                IssueAsk::Private | IssueAsk::Public => self.repo_id(&confirmed.repo),
            }
            .map(|repo| {
                HashMap::from([
                    ("repo".to_owned(), LoroValue::from(repo)),
                    ("title".to_owned(), LoroValue::from(confirmed.title.as_str())),
                    (
                        "private".to_owned(),
                        LoroValue::from(confirmed.issue == IssueAsk::Private),
                    ),
                ])
            });
        }
        self.add_parsed(target, input, parsed, today, dismissed, wanted)
    }

    /// Quick add by a guest of a shared list. `@owner/repo` stays text: taken out of the title, it would tell
    /// them which private repositories there are.
    pub fn quick_add_as_guest(&self, target: &str, input: &str, today: Date) -> Result<String> {
        let parsed = parse::parse_task(input, today, &[]);
        self.add_parsed(target, input, parsed, today, &[], None)
    }

    fn add_parsed(
        &self,
        target: &str,
        input: &str,
        parsed: ParsedTask,
        today: Date,
        dismissed: &[String],
        wanted: Option<HashMap<String, LoroValue>>,
    ) -> Result<String> {
        // A title made only of tokens ("tomorrow") keeps its words rather than being refused.
        let title = if parsed.title.is_empty() {
            input.to_owned()
        } else {
            parsed.title
        };
        let without_lists = parsed.repo.is_none()
            && self
                .target(target, today)?
                .1
                .and_then(|d| d.repo)
                .is_some_and(|r| is_dismissed(&r, dismissed));
        let task = NewTask {
            title,
            schedule: parsed.schedule,
            priority: parsed.priority,
            tags: parsed.tags,
            repo: parsed.repo,
            ..NewTask::default()
        };
        let ids = self.add_tasks_and(&[(target.to_owned(), task)], today, |metas| {
            for meta in metas {
                if without_lists {
                    meta.delete(REPO)?;
                }
                if let Some(wanted) = &wanted {
                    meta.insert(WANTED, LoroValue::from(wanted.clone()))?;
                }
            }
            Ok(())
        })?;
        Ok(ids.into_iter().next().unwrap_or_default())
    }

    /// The issues tasks wait for. Those of tasks done or deleted meanwhile aren't wanted anymore.
    pub fn wanted_issues(&self) -> Vec<WantedIssue> {
        let live = self.tasks.nodes().into_iter();
        live.filter(|id| projection::is_alive(&self.tasks, *id))
            .filter_map(|id| {
                let meta = self.tasks.get_meta(id).ok()?;
                if links::is_linked(&meta) || meta.get(COMPLETED_AT).is_some() {
                    return None;
                }
                let wanted = read(&meta, id.to_string())?;
                // Put in another repository by an app that doesn't know of this.
                (meta_i64(&meta, REPO) == Some(wanted.repo)).then_some(wanted)
            })
            .collect()
    }

    /// Ends the wait for an issue: none was opened. For the server.
    pub fn refuse_issue(&self, task: &str, why: &str) -> Result<()> {
        let meta = self.tasks.get_meta(self.node(task, &[KIND_TASK])?)?;
        self.transact_with_origin(ORIGIN, || {
            clear(&meta)?;
            Ok(meta.insert(REFUSED, why)?)
        })
    }
}

/// Whether the list's repository was taken off in quick add.
fn is_dismissed(repo: &str, dismissed: &[String]) -> bool {
    dismissed
        .iter()
        .filter_map(|d| d.strip_prefix('@'))
        .any(|d| d.eq_ignore_ascii_case(repo))
}
