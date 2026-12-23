//! One search over everything: tasks, habits, notes and workouts.

use crate::{NoteSummary, Result, Store, Task, WorkoutSummary};

/// What matched, by kind. Each list has the most useful first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResults {
    /// Open ones first, then completed ones, latest first.
    pub tasks: Vec<Task>,
    /// In the user's order.
    pub habits: Vec<HabitHit>,
    /// Pinned first, then by latest edit.
    pub notes: Vec<NoteSummary>,
    /// By title or exercise, latest first.
    pub workouts: Vec<WorkoutSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HabitHit {
    pub id: String,
    pub title: String,
}

impl SearchResults {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty() && self.habits.is_empty() && self.notes.is_empty() && self.workouts.is_empty()
    }
}

/// The words of a search, to be found in any order and any case (also beyond ASCII: "été" finds
/// "Été", which SQLite's LIKE doesn't).
pub(crate) struct Words(Vec<String>);

impl Words {
    /// `None` when there is nothing to look for.
    pub(crate) fn of(query: &str) -> Option<Self> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| w.trim_start_matches('#').to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        (!words.is_empty()).then_some(Self(words))
    }

    pub(crate) fn match_all(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.0.iter().all(|w| text.contains(w.as_str()))
    }
}

impl Store {
    /// Everything with each word of `query`: at most `limit` of each kind.
    pub fn search(&self, query: &str, limit: u32) -> Result<SearchResults> {
        let Some(words) = Words::of(query) else {
            return Ok(SearchResults::default());
        };
        let max = limit as usize;
        let mut notes = self.search_notes(query)?;
        notes.truncate(max);
        let mut workouts = self.workouts()?;
        workouts.retain(|w| words.match_all(&format!("{}\n{}", w.title, w.exercise_names.join("\n"))));
        workouts.truncate(max);
        Ok(SearchResults {
            tasks: self.search_tasks(query, limit)?,
            habits: self
                .habit_titles()?
                .into_iter()
                .filter(|h| words.match_all(&h.title))
                .take(max)
                .collect(),
            notes,
            workouts,
        })
    }

    fn habit_titles(&self) -> Result<Vec<HabitHit>> {
        let inner = self.lock();
        let mut stmt = inner
            .db
            .prepare_cached("SELECT id, title FROM habit ORDER BY position, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(HabitHit {
                id: r.get(0)?,
                title: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
