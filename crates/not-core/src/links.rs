//! Tasks linked to a GitHub issue (ADR 0039) or a review asked of the user (ADR 0042), which here is an
//! issue too: GitHub numbers both together. GitHub owns the issue: a linked task's title and whether
//! it's done come from there, written by the server ([`Store::follow_github`]); the rest of the task is the
//! user's. The commands of [`crate::store`] refuse to complete, reopen, rename or repeat one.
//!
//! The link is on the task. What became of each issue is in the root map `links`, which outlives the
//! task: an issue whose task was unlinked, deleted or purged doesn't come in again.

use loro::{LoroMap, LoroTree, TreeID, TreeParentId, ValueOrContainer};

use crate::projection::{self, COMPLETED_AT, DELETED_AT, TITLE, meta_i64, meta_str};
use crate::repos::{REPO, repo_of};
use crate::schedule::Schedule;
use crate::store::{Store, clean_title, create_task_node, fill_task, now_millis, write_tags};
use crate::{Error, Result, parse};

/// On a task: the issue it follows, as in [`GithubIssue::key`]. Unlinking removes only this, so an
/// update of the others at the same time doesn't bring the link back.
pub(crate) const LINK: &str = "link";
/// `owner/name`; can change, so it isn't in [`LINK`].
pub(crate) const LINK_REPO: &str = "link_repo";
pub(crate) const LINK_URL: &str = "link_url";
/// The [`TaskLink::tag`] the task was given. It gets one once: taken off by the user, it stays off.
const LINK_TAG: &str = "link_tag";

/// Commits by the server on GitHub's behalf: not something to undo.
pub(crate) const ORIGIN: &str = "github";

/// The tag of every task from GitHub, beside its repository's name.
const TAG: &str = "github";

/// What a linked task follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskLink {
    /// `owner/name`.
    pub repo: String,
    pub number: u64,
    pub url: String,
}

impl TaskLink {
    /// Whether it follows a pull request to review, not an issue.
    pub fn is_review(&self) -> bool {
        self.url.ends_with(&format!("/pull/{}", self.number))
    }

    /// The tag that tells reviews and issues apart, beside [`TAG`] and the repository's (ADR 0047).
    pub fn tag(&self) -> &'static str {
        if self.is_review() { "pr" } else { "issue" }
    }

    /// What its pill says, in place of [`TaskLink::tag`] in a list's rows; `None` without that tag.
    pub fn pill(&self, tags: &[String]) -> Option<&'static str> {
        tags.iter()
            .any(|t| t == self.tag())
            .then(|| if self.is_review() { "PR" } else { "issue" })
    }

    /// Who completes the task, or did; in place of its check.
    pub fn says(&self, done: bool) -> &'static str {
        match (self.is_review(), done) {
            (false, false) => "Closes on GitHub",
            (false, true) => "Closed on GitHub",
            (true, false) => "Done when you review on GitHub",
            (true, true) => "Done on GitHub",
        }
    }
}

/// An issue as GitHub has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubIssue {
    /// GitHub's id: a renamed repository keeps it.
    pub repo_id: i64,
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: IssueState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueState {
    /// Open, and the owner wants it as a task.
    Wanted,
    /// Open, but not (or no longer) theirs to do.
    Unwanted,
    /// Also a review that is no longer waited for.
    Closed,
}

/// A live task's link, for the server to look after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubLink {
    pub repo_id: i64,
    /// `owner/name`, as last seen.
    pub repo: String,
    pub number: u64,
    /// Whether the task is done, so its issue was closed when last seen.
    pub done: bool,
}

impl GithubIssue {
    fn key(&self) -> String {
        key_of(self.repo_id, self.number)
    }

    fn one_line_title(&self) -> String {
        clean_title(&self.title.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|_| format!("{}#{}", self.repo, self.number))
    }
}

fn key_of(repo_id: i64, number: u64) -> String {
    format!("github:{repo_id}/{number}")
}

/// GitHub's id of the repository in a link's key.
pub(crate) fn repo_of_key(key: &str) -> Option<i64> {
    parse_key(key).map(|(repo, _)| repo)
}

fn parse_key(key: &str) -> Option<(i64, u64)> {
    let (repo, number) = key.strip_prefix("github:")?.split_once('/')?;
    Some((repo.parse().ok()?, number.parse().ok()?))
}

/// What became of an issue that came in, and its task.
#[derive(Clone, Copy)]
enum Seen {
    /// It has (or had) this task; without a link or gone, the user wanted that.
    Kept(TreeID),
    /// Its task went to the trash because the issue was no longer wanted.
    Away(TreeID),
    /// Its task was unlinked by disconnecting GitHub.
    Released(TreeID),
}

impl Seen {
    fn read(value: &str) -> Option<Self> {
        let (state, id) = value.split_once(' ')?;
        let id = TreeID::try_from(id).ok()?;
        match state {
            "kept" => Some(Self::Kept(id)),
            "away" => Some(Self::Away(id)),
            "released" => Some(Self::Released(id)),
            _ => None,
        }
    }

    fn write(self) -> String {
        match self {
            Self::Kept(id) => format!("kept {id}"),
            Self::Away(id) => format!("away {id}"),
            Self::Released(id) => format!("released {id}"),
        }
    }

    fn task(self) -> TreeID {
        match self {
            Self::Kept(id) | Self::Away(id) | Self::Released(id) => id,
        }
    }
}

/// Tags a linked task as an issue or a pull request, unless it was before.
fn give_tag(meta: &LoroMap) -> Result<()> {
    if meta.get(LINK_TAG).is_some() {
        return Ok(());
    }
    let key = meta_str(meta, LINK).unwrap_or_default();
    let url = meta_str(meta, LINK_URL).unwrap_or_default();
    let Some(link) = task_link(&key, String::new(), url) else {
        return Ok(());
    };
    let mut tags = projection::tags_of(meta);
    if !tags.iter().any(|t| t == link.tag()) {
        tags.push(link.tag().to_owned());
        write_tags(meta, &tags)?;
    }
    Ok(meta.insert(LINK_TAG, link.tag())?)
}

/// Makes a linked task a normal one, still in its repository, without the tag it was given. One the user
/// took off is still known to be, should the task be linked again.
fn remove_link(meta: &LoroMap) -> Result<()> {
    if let Some(repo) = repo_of(meta) {
        meta.insert(REPO, repo)?;
    }
    meta.delete(LINK)?;
    let mut tags = projection::tags_of(meta);
    if let Some(given) = meta_str(meta, LINK_TAG)
        && let Some(at) = tags.iter().position(|t| *t == given)
    {
        tags.remove(at);
        write_tags(meta, &tags)?;
        meta.delete(LINK_TAG)?;
    }
    Ok(())
}

pub(crate) fn is_linked(meta: &LoroMap) -> bool {
    meta.get(LINK).is_some()
}

/// For what only GitHub may change on a linked task.
pub(crate) fn refuse_linked(meta: &LoroMap) -> Result<()> {
    if is_linked(meta) {
        Err(Error::Linked)
    } else {
        Ok(())
    }
}

/// As the read model keeps it: the key, repository and address.
pub(crate) fn task_link(key: &str, repo: String, url: String) -> Option<TaskLink> {
    let (_, number) = parse_key(key)?;
    Some(TaskLink { repo, number, url })
}

impl Store {
    /// Makes a linked task a normal one. Its issue doesn't come in again.
    pub fn unlink(&self, id: &str) -> Result<()> {
        let id = self.node(id, &[projection::KIND_TASK])?;
        let meta = self.tasks.get_meta(id)?;
        if !is_linked(&meta) {
            return Err(Error::Invalid("the task isn't linked".into()));
        }
        self.write(|_| remove_link(&meta))
    }

    /// Whether [`Store::relink`] can link a task again.
    pub fn is_unlinked(&self, id: &str) -> bool {
        self.task_by_id(id).is_ok_and(|t| t.link.is_none()) && self.kept_key(id).is_some()
    }

    fn kept_key(&self, id: &str) -> Option<String> {
        let id = TreeID::try_from(id).ok()?;
        let kept = |seen: Seen| !matches!(seen, Seen::Released(_)) && seen.task() == id;
        self.seen()
            .into_iter()
            .find(|(_, s)| kept(*s))
            .map(|(key, _)| key)
    }

    /// Takes back [`Store::unlink`], for the web pages: they can't use this session's undo, which every
    /// browser shares.
    pub fn relink(&self, id: &str) -> Result<()> {
        let key = self
            .kept_key(id)
            .ok_or_else(|| Error::Invalid("the task wasn't linked".into()))?;
        let meta = self.tasks.get_meta(self.node(id, &[projection::KIND_TASK])?)?;
        self.write(|_| {
            meta.insert(LINK, key)?;
            give_tag(&meta)
        })
    }

    /// Brings tasks in line with their issues: new ones come in, titles and closing follow, and those
    /// no longer wanted go to the trash. Doing it again changes nothing, but for what an app that
    /// doesn't know about links did to a linked task: that is put right. For the server.
    pub fn follow_github(&self, issues: &[GithubIssue]) -> Result<()> {
        self.transact_with_origin(ORIGIN, || {
            // GitHub lists the newest first, and new tasks go on top.
            issues.iter().rev().try_for_each(|issue| self.follow(issue))?;
            // Those linked before there was a tag for it, open or not.
            for (key, seen) in self.seen() {
                if let Some(meta) = self.linked(seen.task(), &key) {
                    give_tag(&meta)?;
                }
            }
            Ok(())
        })
    }

    /// Whether an issue can be opened from a task: one that is open, doesn't repeat and follows none.
    pub fn can_link(&self, id: &str) -> Result<()> {
        let task = self.task_by_id(id)?;
        if task.link.is_some() {
            return Err(Error::Linked);
        }
        let why = if task.completed_at.is_some() {
            "a task that is done can't become an issue"
        } else if task.repeat.is_some() {
            "a task that repeats can't become an issue, as issues don't"
        } else {
            return Ok(());
        };
        Err(Error::Invalid(why.into()))
    }

    /// Whether this issue has, or had, a task.
    pub fn knows_issue(&self, repo_id: i64, number: u64) -> bool {
        self.links.get(&key_of(repo_id, number)).is_some()
    }

    /// Makes a task follow the issue opened from it. Not `mine` when GitHub didn't assign it to the
    /// owner: then it stays although it isn't theirs, as one taken out of the trash does. For the server.
    pub fn link_issue(&self, id: &str, issue: &GithubIssue, mine: bool) -> Result<()> {
        let node = self.node(id, &[projection::KIND_TASK])?;
        let meta = self.tasks.get_meta(node)?;
        refuse_linked(&meta)?;
        self.transact_with_origin(ORIGIN, || {
            crate::wanted::clear(&meta)?;
            meta.insert(LINK, issue.key())?;
            self.links.insert(&issue.key(), Seen::Kept(node).write())?;
            self.follow(issue)?;
            give_tag(&meta)?;
            if !mine {
                self.links.insert(&issue.key(), Seen::Away(node).write())?;
            }
            Ok(())
        })
    }

    /// Live linked tasks.
    pub fn github_links(&self) -> Vec<GithubLink> {
        self.seen()
            .into_iter()
            .filter_map(|(key, seen)| {
                let meta = self.linked(seen.task(), &key)?;
                let (repo_id, number) = parse_key(&key)?;
                Some(GithubLink {
                    repo_id,
                    repo: meta_str(&meta, LINK_REPO).unwrap_or_default(),
                    number,
                    done: meta.get(COMPLETED_AT).is_some(),
                })
            })
            .collect()
    }

    /// Makes all linked tasks normal ones, as GitHub is being disconnected. Should it be connected again,
    /// they are linked again. For the server.
    pub fn release_github(&self) -> Result<()> {
        for wanted in self.wanted_issues() {
            self.refuse_issue(
                &wanted.task,
                "GitHub was disconnected before the issue was opened.",
            )?;
        }
        self.transact_with_origin(ORIGIN, || {
            for (key, seen) in self.seen() {
                let id = seen.task();
                if !in_tree(&self.tasks, id) {
                    continue;
                }
                let meta = self.tasks.get_meta(id)?;
                if !is_linked(&meta) {
                    continue;
                }
                // In the trash too: restored from there, it would follow an issue nobody reads.
                remove_link(&meta)?;
                if projection::is_alive(&self.tasks, id) {
                    self.links.insert(&key, Seen::Released(id).write())?;
                }
            }
            Ok(())
        })
    }

    fn follow(&self, issue: &GithubIssue) -> Result<()> {
        let key = issue.key();
        let wanted = issue.state == IssueState::Wanted;
        let seen = match self.links.get(&key) {
            Some(ValueOrContainer::Value(v)) => v.as_string().and_then(|s| Seen::read(s)),
            _ => None,
        };
        let Some(seen) = seen else {
            return if wanted { self.bring_in(issue) } else { Ok(()) };
        };
        let id = seen.task();
        match seen {
            Seen::Away(_) if wanted => {
                if !in_tree(&self.tasks, id) {
                    return self.bring_in(issue);
                }
                let meta = self.tasks.get_meta(id)?;
                if meta.get(DELETED_AT).is_some() {
                    meta.delete(DELETED_AT)?;
                    meta.insert(LINK, key.as_str())?;
                }
                self.links.insert(&key, Seen::Kept(id).write())?;
            }
            Seen::Released(_) if wanted => {
                if projection::is_alive(&self.tasks, id) {
                    self.tasks.get_meta(id)?.insert(LINK, key.as_str())?;
                }
                self.links.insert(&key, Seen::Kept(id).write())?;
            }
            _ => {}
        }
        let Some(meta) = self.linked(id, &key) else {
            return Ok(());
        };
        // Restored by hand after it went away, it stays.
        if issue.state == IssueState::Unwanted && matches!(seen, Seen::Kept(_)) {
            meta.insert(DELETED_AT, now_millis())?;
            self.links.insert(&key, Seen::Away(id).write())?;
            return Ok(());
        }
        for (field, value) in [
            (TITLE, issue.one_line_title()),
            (LINK_REPO, issue.repo.clone()),
            (LINK_URL, issue.url.clone()),
        ] {
            if meta_str(&meta, field).as_deref() != Some(&value) {
                meta.insert(field, value)?;
            }
        }
        match (issue.state, meta_i64(&meta, COMPLETED_AT)) {
            (IssueState::Closed, None) => meta.insert(COMPLETED_AT, now_millis())?,
            (IssueState::Wanted | IssueState::Unwanted, Some(_)) => meta.delete(COMPLETED_AT)?,
            _ => {}
        }
        Ok(())
    }

    fn bring_in(&self, issue: &GithubIssue) -> Result<()> {
        let id = create_task_node(&self.tasks, TreeParentId::Root)?;
        let meta = self.tasks.get_meta(id)?;
        let mut tags = vec![TAG.to_owned()];
        let repo = parse::normalize_tag(issue.repo.rsplit('/').next().unwrap_or_default());
        if !repo.is_empty() && repo != TAG {
            tags.push(repo);
        }
        fill_task(&meta, &issue.one_line_title(), &Schedule::default(), 0, &tags)?;
        meta.insert(LINK, issue.key())?;
        meta.insert(LINK_REPO, issue.repo.as_str())?;
        meta.insert(LINK_URL, issue.url.as_str())?;
        give_tag(&meta)?;
        self.links.insert(&issue.key(), Seen::Kept(id).write())?;
        Ok(())
    }

    /// The meta of a live task still linked to the issue `key`.
    fn linked(&self, id: TreeID, key: &str) -> Option<LoroMap> {
        if !projection::is_alive(&self.tasks, id) {
            return None;
        }
        let meta = self.tasks.get_meta(id).ok()?;
        (meta_str(&meta, LINK).as_deref() == Some(key)).then_some(meta)
    }

    fn seen(&self) -> Vec<(String, Seen)> {
        let mut out = Vec::new();
        self.links.for_each(|key, value| {
            if let ValueOrContainer::Value(v) = value
                && let Some(seen) = v.as_string().and_then(|s| Seen::read(s))
            {
                out.push((key.to_string(), seen));
            }
        });
        out
    }
}

/// Not deleted for good; it may be in the trash.
fn in_tree(tree: &LoroTree, id: TreeID) -> bool {
    tree.contains(id) && !tree.is_node_deleted(&id).unwrap_or(true)
}
