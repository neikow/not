//! Shared core of `not`: Loro documents, SQLite persistence and read model, commands, sync.

mod calendar;
mod catalog;
pub mod changelog;
mod checklist;
pub mod date;
mod error;
mod export;
mod filter;
mod habits;
mod images;
mod import;
mod issue_draft;
mod links;
pub mod markdown;
mod notes;
mod parse;
mod picks;
mod projection;
mod repos;
mod schedule;
mod search;
mod starter;
mod storage;
mod store;
mod sync;
mod timed;
mod trash;
mod views;
mod wanted;
mod workout_pins;
mod workouts;

pub use calendar::CalendarZone;
pub use catalog::{CatalogExercise, MuscleSets};
pub use checklist::{Checklist, ChecklistItem, ChecklistMoved, checklist};
pub use error::{Error, Result};
pub use filter::Defaults as ViewDefaults;
pub use habits::{EVERY_DAY, Habit, HabitDay, HabitSummary, Period};
pub use import::{ImportReport, ImportSource};
pub use issue_draft::IssueDraft;
pub use links::{GithubIssue, GithubLink, IssueState, TaskLink};
pub use not_protocol::{
    CreateIssue, CreatedIssue, GithubRepoChoice, GithubRepoInfo, GithubSettings, GithubStatus, IMAGE_SCHEME,
    PairingLink, ShareInfo, claude_code_command, image_mime, is_image_id, mcp_url, share_url,
};
pub use notes::{Folder, NoteSort, NoteSummary, merge_bodies};
pub use parse::{ParsedTask, Token, TokenKind, normalize_tag, parse_task, parse_task_at};
pub use picks::{FilterPicks, FilterWhen};
pub use repos::{Repo, RepoCompletion};
pub use schedule::{Freq, Repeat, Schedule, due_label};
pub use search::{HabitHit, SearchResults};
pub use starter::STARTER_TAG;
pub use store::{
    ALL_TASKS, ARCHIVE_AFTER_MS, ChangeOrigin, INBOX, ListenerId, NewTask, Outline, OutlineRow, SOMEDAY_VIEW,
    Snooze, Store, TODAY, Task, TaskSort, UPCOMING, WORKSPACE,
};
pub use sync::{Credentials, NextPull, Outgoing, Snapshot, SyncRound};
#[cfg(feature = "net")]
pub use sync::{DeviceInfo, LiveSync, PairingCode, SyncClient, SyncReport, SyncStatus};
pub use timed::{Clock, Segment, TimedRule, TimedState};
pub use trash::{TRASH_DAYS, TrashItem, TrashKind};
pub use views::{TagInfo, View};
pub use wanted::{IssueAsk, IssueWait, NoIssue, RepoAsk, WantedIssue};
pub use workout_pins::{MAX_PINS, WorkoutPin};
pub use workouts::{
    DONE_MARK, ExerciseLog, NextSet, SetLine, Workout, WorkoutExercise, WorkoutSummary, expand_sets,
    parse_sets, set_line, step_weight,
};
