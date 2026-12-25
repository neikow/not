//! The user's GitHub repositories, for `@owner/repo` in smart lists (ADR 0048). The server writes them to
//! the root map `repos`, so that every device has them offline: GitHub's id, which outlives a rename, →
//! `{name, private, installed}`. A task without an issue can have one too ([`REPO`]).

use std::collections::HashMap;

use loro::{LoroMap, LoroTree, LoroValue, ValueOrContainer};
use rusqlite::{Connection, params};

use crate::filter::rename_repo_in;
use crate::links::{self, LINK, LINK_REPO, ORIGIN};
use crate::projection::{KIND_TASK, meta_i64, meta_str};
use crate::store::Store;
use crate::{Error, Result, wanted};

/// On a task: GitHub's id of its repository. A linked task's link says it instead.
pub(crate) const REPO: &str = "repo";

const NAME: &str = "name";
const PRIVATE: &str = "private";
const INSTALLED: &str = "installed";

/// A repository a list can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    /// GitHub's.
    pub id: i64,
    /// `owner/name`.
    pub name: String,
    pub private: bool,
    /// The GitHub App is on it, so issues can be opened there.
    pub installed: bool,
}

/// A repository that finishes what is being typed in a filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoCompletion {
    pub name: String,
    /// The whole filter with it.
    pub query: String,
}

/// `owner/name` as GitHub allows them.
pub(crate) fn is_repo_name(name: &str) -> bool {
    let part = |s: &str, more: &[char]| {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(&c))
    };
    name.split_once('/')
        .is_some_and(|(owner, repo)| part(owner, &['-', '_']) && part(repo, &['-', '_', '.']))
}

/// The repository a task is in: its link's, else its own.
pub(crate) fn repo_of(meta: &LoroMap) -> Option<i64> {
    meta_str(meta, LINK)
        .and_then(|key| links::repo_of_key(&key))
        .or_else(|| meta_i64(meta, REPO))
}

fn read(repos: &LoroMap) -> Vec<Repo> {
    let mut out = Vec::new();
    repos.for_each(|key, value| {
        let (Ok(id), ValueOrContainer::Value(LoroValue::Map(v))) = (key.parse(), value) else {
            return;
        };
        if let Some(LoroValue::String(name)) = v.get(NAME) {
            out.push(Repo {
                id,
                name: name.to_string(),
                private: matches!(v.get(PRIVATE), Some(LoroValue::Bool(true))),
                installed: matches!(v.get(INSTALLED), Some(LoroValue::Bool(true))),
            });
        }
    });
    out.sort_by_key(|r| r.name.to_lowercase());
    out
}

pub(crate) fn rebuild(repos: &LoroMap, db: &Connection) -> Result<()> {
    db.execute("DELETE FROM repo", [])?;
    for repo in read(repos) {
        db.execute(
            "INSERT INTO repo (id, name) VALUES (?1, ?2)",
            params![repo.id, repo.name],
        )?;
    }
    Ok(())
}

impl Store {
    /// By name.
    pub fn repos(&self) -> Vec<Repo> {
        read(&self.repos)
    }

    pub(crate) fn repo_id(&self, name: &str) -> Option<i64> {
        let repo = self
            .repos()
            .into_iter()
            .find(|r| r.name.eq_ignore_ascii_case(name))?;
        Some(repo.id)
    }

    /// Puts a task in a repository, or in none. Nothing is published by that.
    pub fn set_repo(&self, id: &str, name: Option<&str>) -> Result<()> {
        let meta = self.tasks.get_meta(self.node(id, &[KIND_TASK])?)?;
        links::refuse_linked(&meta)?;
        let repo = name
            .map(|n| self.repo_id(n).ok_or_else(|| Error::NotFound(n.to_owned())))
            .transpose()?;
        self.write(|_| {
            // Confirmed for the one it was in.
            wanted::clear(&meta)?;
            match repo {
                Some(repo) => Ok(meta.insert(REPO, repo)?),
                None => Ok(meta.delete(REPO)?),
            }
        })
    }

    /// Repositories that finish a filter ending in `@…`, as it's typed.
    pub fn complete_repo(&self, query: &str) -> Vec<RepoCompletion> {
        let start = query
            .rfind(char::is_whitespace)
            .map_or(0, |at| at + query[at..].chars().next().map_or(1, char::len_utf8));
        let word = &query[start..];
        let sign = if word.starts_with('-') { "-" } else { "" };
        let Some(typed) = word[sign.len()..].strip_prefix('@') else {
            return Vec::new();
        };
        let typed = typed.to_lowercase();
        self.repos()
            .into_iter()
            .filter(|r| {
                let name = r.name.to_lowercase();
                name.contains(&typed) && name != typed
            })
            .map(|r| RepoCompletion {
                query: format!("{}{sign}@{}", &query[..start], r.name),
                name: r.name,
            })
            .collect()
    }

    /// Brings the repositories in line with `installed`, those the GitHub App is on, and keeps the others
    /// a task is in. The lists that name a renamed one follow. Doing it again changes nothing. For the server.
    pub fn follow_repos(&self, installed: &[Repo]) -> Result<()> {
        let known: HashMap<i64, Repo> = self.repos().into_iter().map(|r| (r.id, r)).collect();
        let mut now: HashMap<i64, Repo> = used(&self.tasks)
            .into_iter()
            .filter_map(|(id, (open, name))| {
                let known = known.get(&id);
                // Only an open issue's is current: GitHub is no longer asked about closed ones.
                let better = known.filter(|_| !open).map(|r| r.name.clone());
                Some((
                    id,
                    Repo {
                        id,
                        name: better.or(name).or_else(|| known.map(|r| r.name.clone()))?,
                        private: known.is_some_and(|r| r.private),
                        installed: false,
                    },
                ))
            })
            .collect();
        now.extend(installed.iter().map(|r| {
            let on = Repo {
                installed: true,
                ..r.clone()
            };
            (r.id, on)
        }));
        if now == known {
            return Ok(());
        }
        self.transact_with_origin(ORIGIN, || {
            for id in known.keys().filter(|id| !now.contains_key(id)) {
                self.repos.delete(&id.to_string())?;
            }
            for repo in now.values() {
                let was = known.get(&repo.id);
                if was == Some(repo) {
                    continue;
                }
                let value = HashMap::from([
                    (NAME.to_owned(), LoroValue::from(repo.name.as_str())),
                    (PRIVATE.to_owned(), LoroValue::from(repo.private)),
                    (INSTALLED.to_owned(), LoroValue::from(repo.installed)),
                ]);
                self.repos.insert(&repo.id.to_string(), LoroValue::from(value))?;
                if let Some(was) = was.filter(|was| was.name != repo.name) {
                    self.rewrite_queries(|q| rename_repo_in(q, &was.name, &repo.name))?;
                }
            }
            Ok(())
        })
    }
}

/// The repositories of all tasks, in the trash too: one restored from there still has its own. With the
/// name its issues have, and whether that is from an open one.
fn used(tasks: &LoroTree) -> HashMap<i64, (bool, Option<String>)> {
    let mut out: HashMap<i64, (bool, Option<String>)> = HashMap::new();
    for id in tasks.nodes() {
        if tasks.is_node_deleted(&id).unwrap_or(true) {
            continue;
        }
        let Ok(meta) = tasks.get_meta(id) else { continue };
        let Some(repo) = repo_of(&meta) else { continue };
        let linked = links::is_linked(&meta);
        let open = linked
            && meta.get(crate::projection::COMPLETED_AT).is_none()
            && meta.get(crate::projection::DELETED_AT).is_none();
        let name = linked.then(|| meta_str(&meta, LINK_REPO)).flatten();
        let entry = out.entry(repo).or_default();
        if open {
            *entry = (true, name);
        } else if entry.1.is_none() {
            entry.1 = name;
        }
    }
    out
}
