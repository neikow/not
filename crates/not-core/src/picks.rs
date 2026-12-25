//! Smart list filters as choices to tap (tags, a repository, a date, a few switches) instead of a query to type.
//! [`FilterPicks::query`] writes them as a [`crate::filter`] query, which is what's stored;
//! [`FilterPicks::from_query`] reads a query back when these choices can say all of it.

use crate::filter::{Atom, Query, Term};

/// Which tasks by date; one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterWhen {
    Today,
    Week,
    Overdue,
    Upcoming,
    NoDate,
    Someday,
}

/// A filter as choices. Tasks need any of `tags` (or all of them), and everything else that's set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterPicks {
    pub tags: Vec<String>,
    /// Every one of `tags` instead of any; says nothing with fewer than two.
    pub all_tags: bool,
    /// No tag at all; `tags` win over it.
    pub untagged: bool,
    /// `owner/name`; one at a time, as a task has only one.
    pub repo: Option<String>,
    pub when: Option<FilterWhen>,
    pub high_priority: bool,
    pub deadline: bool,
    pub repeating: bool,
    /// Completed tasks instead of open ones.
    pub done: bool,
}

impl FilterWhen {
    fn word(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Week => "week",
            Self::Overdue => "overdue",
            Self::Upcoming => "upcoming",
            Self::NoDate => "nodate",
            Self::Someday => "someday",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Week => "this week",
            Self::NoDate => "no date",
            other => other.word(),
        }
    }
}

impl FilterPicks {
    /// The query for these choices; empty when nothing is picked. The language has no parentheses,
    /// so with any of several tags the rest is repeated for each: `#home week or #work week`. All of
    /// them are one group: `#home #work week`.
    pub fn query(&self) -> String {
        let repo = self.repo.as_ref().map(|r| format!("@{r}"));
        let mut rest: Vec<&str> = Vec::new();
        if self.untagged && self.tags.is_empty() {
            rest.push("untagged");
        }
        rest.extend(repo.as_deref());
        rest.extend(self.when.map(FilterWhen::word));
        for (on, word) in [
            (self.high_priority, "!1"),
            (self.deadline, "deadline"),
            (self.repeating, "repeating"),
            (self.done, "done"),
        ] {
            if on {
                rest.push(word);
            }
        }
        let rest = rest.join(" ");
        if self.tags.is_empty() {
            return rest;
        }
        let tags: Vec<String> = self.tags.iter().map(|tag| format!("#{tag}")).collect();
        let groups = if self.all_tags { vec![tags.join(" ")] } else { tags };
        let groups: Vec<String> = groups
            .iter()
            .map(|tags| format!("{tags} {rest}").trim_end().to_owned())
            .collect();
        groups.join(" or ")
    }

    /// The choices that say exactly what `query` does; `None` when it's invalid or needs more than
    /// they offer (words, `-`, alternatives that differ in more than a tag…).
    pub fn from_query(query: &str) -> Option<Self> {
        if query.trim().is_empty() {
            return Some(Self::default());
        }
        let query = Query::parse(query).ok()?;
        let mut groups = query.groups().iter().map(|group| Self::from_group(group));
        let mut picks = groups.next()??;
        for group in groups {
            let mut group = group?;
            // Alternatives may only differ in their tag, and have one each.
            if picks.all_tags || picks.tags.is_empty() || group.tags.len() != 1 {
                return None;
            }
            let tags = std::mem::take(&mut group.tags);
            if group
                != (Self {
                    tags: Vec::new(),
                    ..picks.clone()
                })
            {
                return None;
            }
            picks.tags.extend(
                tags.into_iter()
                    .filter(|t| !picks.tags.contains(t))
                    .collect::<Vec<_>>(),
            );
        }
        Some(picks)
    }

    fn from_group(group: &[Term]) -> Option<Self> {
        let mut picks = Self::default();
        for term in group {
            if term.negated {
                return None;
            }
            let when = match &term.atom {
                Atom::Tag(tag) => {
                    if !picks.tags.contains(tag) {
                        picks.tags.push(tag.clone());
                    }
                    continue;
                }
                Atom::Repo(repo) => {
                    if picks.repo.as_ref().is_some_and(|r| !r.eq_ignore_ascii_case(repo)) {
                        return None;
                    }
                    picks.repo = Some(repo.clone());
                    continue;
                }
                Atom::Untagged => {
                    picks.untagged = true;
                    continue;
                }
                Atom::Priority(Some(3)) => {
                    picks.high_priority = true;
                    continue;
                }
                Atom::Deadline => {
                    picks.deadline = true;
                    continue;
                }
                Atom::Repeating => {
                    picks.repeating = true;
                    continue;
                }
                Atom::Done => {
                    picks.done = true;
                    continue;
                }
                Atom::Today => FilterWhen::Today,
                Atom::Week => FilterWhen::Week,
                Atom::Overdue => FilterWhen::Overdue,
                Atom::Upcoming => FilterWhen::Upcoming,
                Atom::NoDate => FilterWhen::NoDate,
                Atom::Someday => FilterWhen::Someday,
                _ => return None,
            };
            if picks.when.is_some_and(|w| w != when) {
                return None;
            }
            picks.when = Some(when);
        }
        picks.all_tags = picks.tags.len() > 1;
        (!picks.untagged || picks.tags.is_empty()).then_some(picks)
    }

    /// A name for the list, for when none is typed: "Home or work, this week". Empty when nothing
    /// is picked.
    pub fn title(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.tags.is_empty() {
            parts.push(self.tags.join(if self.all_tags { " and " } else { " or " }));
        } else if self.untagged {
            parts.push("untagged".into());
        }
        let repo = self.repo.as_deref().and_then(|r| r.rsplit('/').next());
        parts.extend(repo.map(str::to_owned));
        parts.extend(self.when.map(|w| w.label().to_owned()));
        for (on, label) in [
            (self.high_priority, "high priority"),
            (self.deadline, "with a deadline"),
            (self.repeating, "repeating"),
            (self.done, "completed"),
        ] {
            if on {
                parts.push(label.into());
            }
        }
        let title = parts.join(", ");
        let mut chars = title.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    #[test]
    fn several_tags_mean_any_of_them_with_the_rest() {
        let picks = FilterPicks {
            tags: tags(&["home", "work"]),
            when: Some(FilterWhen::Week),
            high_priority: true,
            ..Default::default()
        };
        assert_eq!(picks.query(), "#home week !1 or #work week !1");
        assert_eq!(picks.title(), "Home or work, this week, high priority");
    }

    #[test]
    fn all_of_several_tags_are_one_group() {
        let picks = FilterPicks {
            tags: tags(&["home", "work"]),
            all_tags: true,
            when: Some(FilterWhen::Week),
            ..Default::default()
        };
        assert_eq!(picks.query(), "#home #work week");
        assert_eq!(picks.title(), "Home and work, this week");
        // In whatever order it was typed, and the same tag twice is one.
        assert_eq!(FilterPicks::from_query("week #home #Work #home"), Some(picks));
        let one = FilterPicks::from_query("#home #home").unwrap();
        assert_eq!((one.tags, one.all_tags), (tags(&["home"]), false));
    }

    #[test]
    fn a_repository_goes_with_each_tag() {
        let picks = FilterPicks {
            tags: tags(&["bug", "idea"]),
            repo: Some("neikow/not".into()),
            ..Default::default()
        };
        assert_eq!(picks.query(), "#bug @neikow/not or #idea @neikow/not");
        assert_eq!(picks.title(), "Bug or idea, not");
        let alone = FilterPicks::from_query("@neikow/not").unwrap();
        assert_eq!(
            (alone.query(), alone.title()),
            ("@neikow/not".into(), "Not".into())
        );
    }

    #[test]
    fn every_choice_reads_back_from_its_query() {
        let whens = [
            None,
            Some(FilterWhen::Today),
            Some(FilterWhen::Week),
            Some(FilterWhen::Overdue),
            Some(FilterWhen::Upcoming),
            Some(FilterWhen::NoDate),
            Some(FilterWhen::Someday),
        ];
        for tags in [tags(&[]), tags(&["home"]), tags(&["home", "work", "or"])] {
            for when in whens {
                for bits in 0..128u8 {
                    let picks = FilterPicks {
                        untagged: bits & 1 != 0 && tags.is_empty(),
                        high_priority: bits & 2 != 0,
                        deadline: bits & 4 != 0,
                        repeating: bits & 8 != 0,
                        done: bits & 16 != 0,
                        all_tags: bits & 32 != 0 && tags.len() > 1,
                        repo: (bits & 64 != 0).then(|| "Neikow/not".to_owned()),
                        tags: tags.clone(),
                        when,
                    };
                    let query = picks.query();
                    assert_eq!(FilterPicks::from_query(&query), Some(picks), "{query:?}");
                }
            }
        }
    }

    #[test]
    fn queries_beyond_the_choices_stay_text() {
        for query in [
            "report",
            "-#work",
            "#home #work or #errands",
            "#errands or #home #work",
            "#home #work or #home #work",
            "#home today or #work",
            "#home or today",
            "today week",
            "tomorrow",
            "-@neikow/not",
            "@neikow/not @neikow/other",
            "@neikow/not or @neikow/other",
            "!2",
            "#home untagged",
            "all",
            "#",
        ] {
            assert_eq!(FilterPicks::from_query(query), None, "{query:?}");
        }
    }

    #[test]
    fn nothing_picked_is_empty() {
        let none = FilterPicks::default();
        assert_eq!((none.query(), none.title()), (String::new(), String::new()));
        assert_eq!(FilterPicks::from_query("  "), Some(none));
    }
}
