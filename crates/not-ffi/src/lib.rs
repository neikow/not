//! uniffi surface of `not-core` for the Swift (macOS) and Kotlin (Android) apps.
//!
//! Naming avoids Swift's `Task`: records are `TaskList` / `TaskItem`.
//!
//! Network calls are `async` (Swift `async`, Kotlin `suspend`). They run on the store's own tokio
//! runtime; the foreign side only awaits the result.

use std::sync::{Arc, Mutex};

use not_core::{Credentials, LiveSync, Store, SyncClient, SyncStatus};

uniffi::setup_scaffolding!();

/// Built-in views (ADR 0014). Inbox: untagged tasks.
#[uniffi::export]
pub fn inbox_id() -> String {
    not_core::INBOX.into()
}

/// Tasks starting or due on or before today.
#[uniffi::export]
pub fn today_view_id() -> String {
    not_core::TODAY.into()
}

/// Tasks starting or due after today; always by date.
#[uniffi::export]
pub fn upcoming_view_id() -> String {
    not_core::UPCOMING.into()
}

#[uniffi::export]
pub fn someday_view_id() -> String {
    not_core::SOMEDAY_VIEW.into()
}

/// Every open task, those that start later and Someday ones included.
#[uniffi::export]
pub fn all_tasks_view_id() -> String {
    not_core::ALL_TASKS.into()
}

/// "Today", "Tomorrow 9:00", "Fri", "12 Nov" for a date (`YYYY-MM-DD`) seen on `today`.
#[uniffi::export]
pub fn due_label(due: String, due_time: Option<u32>, today: String) -> Result<String, NotError> {
    Ok(not_core::due_label(date(&due)?, due_time, date(&today)?))
}

/// "Daily", "Every 2 weeks on Mon", "Monthly on the last Fri", "Every 3 days after done" for a
/// task's `repeat` rule; `None` if it isn't one this app reads.
#[uniffi::export]
pub fn repeat_label(rule: String) -> Option<String> {
    not_core::Repeat::parse_rrule(&rule).ok().map(|r| r.label())
}

/// A tag as stored: lowercase, no `#`, spaces as `-`. Empty when nothing is left.
#[uniffi::export]
pub fn normalize_tag(tag: String) -> String {
    not_core::normalize_tag(&tag)
}

/// Which tasks a smart list shows by date; one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FilterWhen {
    Today,
    Week,
    Overdue,
    Upcoming,
    NoDate,
    Someday,
}

/// A smart list's filter as choices to tap: any of `tags` (or all of them), `repo`, and everything else that's set.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FilterPicks {
    pub tags: Vec<String>,
    /// Every one of `tags` instead of any; says nothing with fewer than two.
    pub all_tags: bool,
    pub untagged: bool,
    /// `owner/name`, in whatever case it was typed.
    pub repo: Option<String>,
    pub when: Option<FilterWhen>,
    pub high_priority: bool,
    pub deadline: bool,
    pub repeating: bool,
    pub done: bool,
}

macro_rules! convert_when {
    ($from:ty => $to:ty) => {
        impl From<$from> for $to {
            fn from(w: $from) -> Self {
                match w {
                    <$from>::Today => Self::Today,
                    <$from>::Week => Self::Week,
                    <$from>::Overdue => Self::Overdue,
                    <$from>::Upcoming => Self::Upcoming,
                    <$from>::NoDate => Self::NoDate,
                    <$from>::Someday => Self::Someday,
                }
            }
        }
    };
}
convert_when!(FilterWhen => not_core::FilterWhen);
convert_when!(not_core::FilterWhen => FilterWhen);

impl From<FilterPicks> for not_core::FilterPicks {
    fn from(p: FilterPicks) -> Self {
        Self {
            tags: p.tags,
            all_tags: p.all_tags,
            untagged: p.untagged,
            repo: p.repo,
            when: p.when.map(Into::into),
            high_priority: p.high_priority,
            deadline: p.deadline,
            repeating: p.repeating,
            done: p.done,
        }
    }
}

/// The query for a smart list's choices; empty when nothing is picked.
#[uniffi::export]
pub fn picks_query(picks: FilterPicks) -> String {
    not_core::FilterPicks::from(picks).query()
}

/// A name for a smart list from its choices, like "Home or work, this week".
#[uniffi::export]
pub fn picks_title(picks: FilterPicks) -> String {
    not_core::FilterPicks::from(picks).title()
}

/// The choices that say exactly what `query` does; `None` when it needs to be edited as text.
#[uniffi::export]
pub fn picks_from_query(query: String) -> Option<FilterPicks> {
    not_core::FilterPicks::from_query(&query).map(|p| FilterPicks {
        tags: p.tags,
        all_tags: p.all_tags,
        untagged: p.untagged,
        repo: p.repo,
        when: p.when.map(Into::into),
        high_priority: p.high_priority,
        deadline: p.deadline,
        repeating: p.repeating,
        done: p.done,
    })
}

fn date(s: &str) -> Result<not_core::date::Date, NotError> {
    Ok(not_core::date::Date::parse(s)?)
}

fn schedule(
    start: Option<String>,
    time: Option<u32>,
    deadline: Option<String>,
    someday: bool,
    repeat: Option<String>,
) -> Result<not_core::Schedule, NotError> {
    Ok(not_core::Schedule {
        start: start.as_deref().map(date).transpose()?,
        time,
        deadline: deadline.as_deref().map(date).transpose()?,
        someday,
        repeat: repeat.as_deref().map(not_core::Repeat::parse_rrule).transpose()?,
    })
}

/// One release's highlights, for What's new.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Release {
    pub version: String,
    pub highlights: Vec<String>,
}

fn release(r: &not_core::changelog::Release) -> Release {
    Release {
        version: r.version.into(),
        highlights: r.highlights.iter().map(|h| (*h).into()).collect(),
    }
}

/// Releases newer than `since` (the version last opened) up to `current`, newest first; empty on
/// a fresh install (`since` empty). Shown once after an update.
#[uniffi::export]
pub fn whats_new(since: String, current: String) -> Vec<Release> {
    not_core::changelog::whats_new(&since, &current)
        .iter()
        .map(release)
        .collect()
}

/// Every release's highlights, newest first (About → What's new).
#[uniffi::export]
pub fn all_releases() -> Vec<Release> {
    not_core::changelog::RELEASES.iter().map(release).collect()
}

/// Which app an imported file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ImportSource {
    Todoist,
    TickTick,
}

/// What an import brought in.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ImportReport {
    pub source: ImportSource,
    /// Tasks added, subtasks included.
    pub added: u32,
    /// Completed tasks left out.
    pub skipped_done: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TokenKind {
    /// The start date.
    Date,
    Deadline,
    Time,
    Repeat,
    Someday,
    Priority,
    Tag,
    /// `@owner/repo`.
    Repo,
}

/// A recognised piece of quick-add input. Offsets are UTF-16 code units.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ParsedToken {
    pub start: u32,
    pub end: u32,
    pub kind: TokenKind,
    /// Pass back in `dismissed` to keep this text in the title.
    pub text: String,
}

/// What quick add will create from some input.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ParsedTask {
    pub title: String,
    pub start: Option<String>,
    pub time: Option<u32>,
    pub deadline: Option<String>,
    pub someday: bool,
    pub repeat: Option<String>,
    pub priority: u8,
    pub tags: Vec<String>,
    /// `owner/name` of the GitHub repository typed, as it is known.
    pub repo: Option<String>,
    pub tokens: Vec<ParsedToken>,
}

/// Days an item waits in the trash before it goes for good.
#[uniffi::export]
pub fn trash_days() -> u32 {
    not_core::TRASH_DAYS as u32
}

/// Habit `days` mask for a daily habit. Bit 0 = Monday … bit 6 = Sunday.
#[uniffi::export]
pub fn every_day() -> u8 {
    not_core::EVERY_DAY
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MarkdownStyle {
    /// Level 1–3.
    Heading {
        level: u8,
    },
    Bold,
    Italic,
    Code,
    Strike,
    Quote,
    Bullet,
    Checkbox {
        checked: bool,
    },
    /// Text of a checked checklist item.
    Done,
    /// Markup characters, drawn dimmed.
    Syntax,
    /// A link: `text_links` says where it goes.
    Link,
}

/// A range to style, in UTF-16 code units.
#[derive(Debug, Clone, uniffi::Record)]
pub struct MarkdownSpan {
    pub start: u32,
    pub end: u32,
    pub style: MarkdownStyle,
}

/// A web link in a note or a task's notes, at a UTF-16 range.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TextLink {
    pub start: u32,
    pub end: u32,
    /// Always `http://…` or `https://…`.
    pub url: String,
    /// The site, to show for it: `example.com`.
    pub host: String,
}

/// The web links of a text, in order: plain addresses and `[words](address)`.
#[uniffi::export]
pub fn text_links(text: String) -> Vec<TextLink> {
    not_core::markdown::links(&text)
        .into_iter()
        .map(|l| TextLink {
            start: l.start,
            end: l.end,
            url: l.url,
            host: l.host,
        })
        .collect()
}

/// Styling for live markdown editing: the text stays markdown, the editor styles it in place.
#[uniffi::export]
pub fn markdown_spans(text: String) -> Vec<MarkdownSpan> {
    use not_core::markdown::Style;
    not_core::markdown::spans(&text)
        .into_iter()
        .map(|s| MarkdownSpan {
            start: s.start,
            end: s.end,
            style: match s.style {
                Style::Heading(level) => MarkdownStyle::Heading { level },
                Style::Bold => MarkdownStyle::Bold,
                Style::Italic => MarkdownStyle::Italic,
                Style::Code => MarkdownStyle::Code,
                Style::Strike => MarkdownStyle::Strike,
                Style::Quote => MarkdownStyle::Quote,
                Style::Bullet => MarkdownStyle::Bullet,
                Style::Checkbox { checked } => MarkdownStyle::Checkbox { checked },
                Style::Done => MarkdownStyle::Done,
                Style::Syntax => MarkdownStyle::Syntax,
                Style::Link => MarkdownStyle::Link,
            },
        })
        .collect()
}

/// An image line in a note: UTF-16 range of the line and the image's id.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NoteImage {
    pub start: u32,
    pub end: u32,
    pub id: String,
}

/// The image lines (`![](not-image:<id>)` alone on a line) of a note, for the editor to draw.
#[uniffi::export]
pub fn markdown_images(text: String) -> Vec<NoteImage> {
    not_core::markdown::images(&text)
        .into_iter()
        .map(|i| NoteImage {
            start: i.start,
            end: i.end,
            id: i.id,
        })
        .collect()
}

/// The line to insert for an image added with `add_image`.
#[uniffi::export]
pub fn image_markup(id: String) -> String {
    not_core::markdown::image_markup(&id)
}

/// What "Make tasks" would take from a note: see [`note_checklist`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct NoteChecklist {
    /// Items found, in order.
    pub count: u32,
    /// Titles in order, for the picker's preview.
    pub titles: Vec<String>,
    /// For a new tag: the nearest heading above the items, else the note's title.
    pub suggested_title: String,
}

/// The checklist items (`- [ ] …`) on the lines the selection `start..end` (UTF-16) touches in
/// `body`; `None` when there are none, so "Make tasks" can hide.
#[uniffi::export]
pub fn note_checklist(body: String, start: u32, end: u32) -> Option<NoteChecklist> {
    not_core::checklist(&body, start, end).map(|c| NoteChecklist {
        count: c.items.len() as u32,
        titles: c.items.into_iter().map(|i| i.title).collect(),
        suggested_title: c.suggested_title,
    })
}

/// What making tasks of a checklist did: `count` new tasks tagged `tag` (`None`: in the Inbox);
/// the note is unchanged.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ChecklistMoved {
    pub tag: Option<String>,
    pub count: u32,
}

/// Server URL and one-time code, as carried by a pairing QR code.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PairingLink {
    pub server_url: String,
    pub code: String,
}

/// The text to put in a pairing QR code: `not://pair?server=…&code=…`.
#[uniffi::export]
pub fn pairing_link(server_url: String, code: String) -> String {
    not_core::PairingLink { server_url, code }.to_string()
}

/// `None` if `text` (e.g. a scanned QR code) isn't a pairing link.
#[uniffi::export]
pub fn parse_pairing_link(text: String) -> Option<PairingLink> {
    not_core::PairingLink::parse(&text).map(|l| PairingLink {
        server_url: l.server_url,
        code: l.code,
    })
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
// Variant fields can't be called `message`: it would clash with Kotlin's `Throwable.message`.
pub enum NotError {
    #[error("not found: {detail}")]
    NotFound { detail: String },
    #[error("invalid: {detail}")]
    Invalid { detail: String },
    #[error("{detail}")]
    Internal { detail: String },
}

impl From<not_core::Error> for NotError {
    fn from(e: not_core::Error) -> Self {
        match e {
            not_core::Error::NotFound(detail) => Self::NotFound { detail },
            not_core::Error::Invalid(detail) => Self::Invalid { detail },
            e @ not_core::Error::Linked => Self::Invalid {
                detail: e.to_string(),
            },
            other => Self::Internal {
                detail: other.to_string(),
            },
        }
    }
}

/// What a task added in a view starts with, so it shows there.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ViewDefaults {
    pub tags: Vec<String>,
    /// `owner/name`.
    pub repo: Option<String>,
    /// 0 for none, up to 3 (`!1`).
    pub priority: u8,
    /// `YYYY-MM-DD`.
    pub start: Option<String>,
    pub someday: bool,
}

/// A view: built in (Inbox, Today, Upcoming, Someday) or a saved smart list.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TaskView {
    pub id: String,
    pub title: String,
    /// The filter; empty for built-in views. See `check_query`.
    pub query: String,
    pub built_in: bool,
    pub sort: TaskSort,
    /// Open top-level tasks, for badges.
    pub open_count: u32,
    /// Not among the lists browsed; pickers still offer it, and it still opens.
    pub hidden: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TagInfo {
    pub name: String,
    /// Open tasks carrying it.
    pub open_count: u32,
}

/// Where `snooze` puts tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Snooze {
    /// Three hours from now, or tomorrow 9:00 late in the evening.
    LaterToday,
    /// Today 19:00 (tomorrow once past).
    ThisEvening,
    /// Tomorrow, keeping the time.
    Tomorrow,
    /// The coming Saturday.
    Weekend,
    NextWeek,
}

impl From<Snooze> for not_core::Snooze {
    fn from(s: Snooze) -> Self {
        match s {
            Snooze::LaterToday => Self::LaterToday,
            Snooze::ThisEvening => Self::ThisEvening,
            Snooze::Tomorrow => Self::Tomorrow,
            Snooze::Weekend => Self::Weekend,
            Snooze::NextWeek => Self::NextWeek,
        }
    }
}

/// How a view orders its open tasks; ties keep the manual order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TaskSort {
    /// Drag order; new tasks go first.
    Manual,
    Due,
    Priority,
    Title,
}

impl From<not_core::TaskSort> for TaskSort {
    fn from(s: not_core::TaskSort) -> Self {
        match s {
            not_core::TaskSort::Manual => Self::Manual,
            not_core::TaskSort::Due => Self::Due,
            not_core::TaskSort::Priority => Self::Priority,
            not_core::TaskSort::Title => Self::Title,
        }
    }
}

impl From<TaskSort> for not_core::TaskSort {
    fn from(s: TaskSort) -> Self {
        match s {
            TaskSort::Manual => Self::Manual,
            TaskSort::Due => Self::Due,
            TaskSort::Priority => Self::Priority,
            TaskSort::Title => Self::Title,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TaskItem {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    /// Markdown.
    pub notes: String,
    /// Unix millis.
    pub completed_at: Option<i64>,
    /// Start date `YYYY-MM-DD` (when it's planned; hidden from views before); see `due_label`.
    pub start: Option<String>,
    /// Minutes after midnight, on the start date.
    pub time: Option<u32>,
    /// `YYYY-MM-DD`.
    pub deadline: Option<String>,
    pub someday: bool,
    /// 0 = none, 1 = low, 2 = medium, 3 = high.
    pub priority: u8,
    /// Repeat rule; see `repeat_label`.
    pub repeat: Option<String>,
    /// Its own tags (subtasks also show in their parent's tag views).
    pub tags: Vec<String>,
    /// The GitHub issue or review it follows: only GitHub completes, reopens and renames it.
    #[uniffi(default = None)]
    pub link: Option<IssueLink>,
    /// `owner/name` of its GitHub repository: the link's, else its own (see `set_repo`).
    #[uniffi(default = None)]
    pub repo: Option<String>,
    /// The issue asked for when it was added, until it follows that.
    #[uniffi(default = None)]
    pub issue: Option<IssueNote>,
}

/// How the issue asked for in quick add is doing.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IssueNote {
    /// "Issue waiting" or "No issue opened".
    pub label: String,
    /// Why none was opened.
    pub why: Option<String>,
}

/// The repository a quick-added task would be in, and whether that opens an issue. Handed back to
/// `quick_add` as it was shown.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RepoAsk {
    /// `owner/name`.
    pub repo: String,
    /// Typed, rather than the list's: the list's has no token to show or dismiss.
    pub typed: bool,
    /// The issue's, exactly.
    pub title: String,
    /// An issue is opened in a repository anyone can read: to be said and confirmed first.
    pub public: bool,
    /// Why no issue is opened; none when one is.
    pub no_issue: Option<NoIssue>,
    /// To show before adding; empty when there's nothing to say.
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NoIssue {
    /// There is none yet.
    Title,
    Repeats,
    /// The GitHub app isn't on the repository.
    NoApp,
}

/// A repository that finishes what is being typed in a filter.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RepoCompletion {
    pub name: String,
    /// The whole filter with it.
    pub query: String,
}

/// The GitHub issue or review a task follows (ADRs 0039 and 0042).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IssueLink {
    /// `owner/name#12`.
    pub name: String,
    pub url: String,
    /// Who completes the task, or did: "Closes on GitHub".
    pub says: String,
    /// What a row shows in place of `#tag`: "issue" or "PR"; `None` when the task doesn't have the tag.
    pub pill: Option<String>,
    /// The tag that says which it is, `issue` or `pr` (ADR 0047).
    pub tag: String,
}

/// The owner's GitHub, as the server has it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct GithubStatus {
    /// Who is signed in; none when GitHub isn't connected, or has to be again.
    pub account: Option<String>,
    pub repos: Vec<GithubRepo>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct GithubRepo {
    pub id: i64,
    /// `owner/name`.
    pub name: String,
    pub private: bool,
}

/// GitHub as the owner set it up on the server (ADR 0046).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GithubSettings {
    /// Whether the server has a GitHub App to connect with.
    pub available: bool,
    /// Who is connected, also when they have to sign in again.
    pub login: Option<String>,
    /// GitHub no longer accepts the sign-in.
    pub signed_out: bool,
    /// Unix millis.
    pub checked_at: Option<i64>,
    /// What went wrong at that check.
    pub problem: Option<String>,
    pub repos: Vec<GithubRepoChoice>,
    /// The personal access token for private repositories without the app, if there is one.
    pub token: Option<GithubTokenInfo>,
}

/// About the token (ADR 0049); it stays on the server.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GithubTokenInfo {
    /// Reaches every repository of the owner's, code included; else only what it was made for.
    pub classic: bool,
    /// GitHub no longer accepts it: expired, or deleted there.
    pub refused: bool,
    /// What went wrong at the last check, when it's something else.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GithubRepoChoice {
    pub id: i64,
    /// `owner/name`.
    pub name: String,
    pub private: bool,
    /// Every open issue comes in, not only the owner's.
    pub all_issues: bool,
}

impl From<not_core::GithubSettings> for GithubSettings {
    fn from(s: not_core::GithubSettings) -> Self {
        Self {
            available: s.available,
            login: s.login,
            signed_out: s.signed_out,
            checked_at: s.checked_at,
            problem: s.problem,
            repos: s
                .repos
                .into_iter()
                .map(|r| GithubRepoChoice {
                    id: r.id,
                    name: r.name,
                    private: r.private,
                    all_issues: r.all_issues,
                })
                .collect(),
            token: s.token.map(|t| GithubTokenInfo {
                classic: t.classic,
                refused: t.refused,
                problem: t.problem,
            }),
        }
    }
}

/// What a task becomes as a GitHub issue (ADR 0045).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IssueDraft {
    pub title: String,
    /// Markdown.
    pub body: String,
    /// Pictures in the notes, which are left out.
    pub pictures: u32,
}

/// A task in display order with its nesting depth.
#[derive(Debug, Clone, uniffi::Record)]
pub struct OutlineRow {
    pub task: TaskItem,
    pub depth: u32,
    /// The task or one of its ancestors is completed.
    pub done: bool,
    /// Direct subtasks, and how many of those are completed.
    pub subtasks: u32,
    pub subtasks_done: u32,
}

/// A view as shown: open tasks with all their subtasks, then completed ones (latest first).
#[derive(Debug, Clone, uniffi::Record)]
pub struct Outline {
    pub open: Vec<OutlineRow>,
    pub completed: Vec<OutlineRow>,
}

/// What a habit's goal counts over. Weeks run Monday to Sunday, months by the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HabitPeriod {
    Day,
    Week,
    Month,
}

impl From<not_core::Period> for HabitPeriod {
    fn from(p: not_core::Period) -> Self {
        match p {
            not_core::Period::Day => Self::Day,
            not_core::Period::Week => Self::Week,
            not_core::Period::Month => Self::Month,
        }
    }
}

impl From<HabitPeriod> for not_core::Period {
    fn from(p: HabitPeriod) -> Self {
        match p {
            HabitPeriod::Day => Self::Day,
            HabitPeriod::Week => Self::Week,
            HabitPeriod::Month => Self::Month,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Habit {
    pub id: String,
    pub title: String,
    /// Check-ins per period.
    pub goal: u32,
    /// Scheduled weekdays: bit 0 = Monday … bit 6 = Sunday. All of them for weekly and monthly habits.
    pub days: u8,
    pub period: HabitPeriod,
    /// Set for timed habits: `goal` is then minutes per day.
    pub timed: Option<TimedRule>,
    /// Minutes after midnight to remind about it at, on days it's still to do. Changed with
    /// `set_habit_reminder` only.
    #[uniffi(default = None)]
    pub remind_at: Option<u32>,
}

/// How a timed habit is judged and worded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TimedRule {
    /// The goal caps time off ("at most 2 h off") instead of asking for time on.
    pub at_most_off: bool,
    /// Normally on (worn, fasting): offer Pause/Resume and watch the time off. Normally off
    /// (reading): Start/Stop, and watch the time on.
    pub usual_on: bool,
    /// Minutes out of the usual state before a reminder; 0 for none.
    pub nudge_minutes: u32,
}

impl From<TimedRule> for not_core::TimedRule {
    fn from(r: TimedRule) -> Self {
        Self {
            at_most_off: r.at_most_off,
            usual_on: r.usual_on,
            nudge_minutes: r.nudge_minutes,
        }
    }
}

impl From<not_core::TimedRule> for TimedRule {
    fn from(r: not_core::TimedRule) -> Self {
        Self {
            at_most_off: r.at_most_off,
            usual_on: r.usual_on,
            nudge_minutes: r.nudge_minutes,
        }
    }
}

/// A timed habit on one day, up to now when that day is today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TimedState {
    /// On at the end of the day (or now); false before tracking starts.
    pub on: bool,
    /// Unix millis the current stretch started; `None` before the first switch.
    pub since: Option<i64>,
    /// Millis on and off that day; untracked time is neither.
    pub on_ms: i64,
    pub off_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TrashKind {
    Task,
    Note,
    Folder,
    Habit,
    Workout,
    Exercise,
}

/// Something deleted, waiting in the trash.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TrashItem {
    pub id: String,
    pub kind: TrashKind,
    pub title: String,
    /// Unix millis.
    pub deleted_at: i64,
    /// Deleted along with it: subtasks, a folder's notes, a workout's exercises.
    pub inside: u32,
}

/// One stretch of a day's timeline, in Unix millis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TimeSegment {
    pub start: i64,
    pub end: i64,
    pub on: bool,
}

/// A habit as of one day (the user's today).
#[derive(Debug, Clone, uniffi::Record)]
pub struct HabitSummary {
    pub habit: Habit,
    /// Check-ins that day.
    pub count: u32,
    /// Check-ins in the period so far, that day included; `count` for daily habits.
    pub progress: u32,
    /// `progress` reached the goal.
    pub done: bool,
    /// Daily: that day is a scheduled weekday. Weekly/monthly: the goal now needs every day left.
    pub due: bool,
    /// Periods in a row that met the goal (scheduled days, weeks or months); the open one doesn't break it.
    pub streak: u32,
    pub best_streak: u32,
    /// Check-ins of the 7 days ending that day, oldest first.
    pub week: Vec<u32>,
    /// Timed habits: the state that day. `count`, `progress` and `week` are then the minutes
    /// that count toward the goal (on, or off for "at most" habits); `done` = goal met (for
    /// "at most": still within the allowance).
    pub timed: Option<TimedState>,
    /// Put on hold that day: nothing is due, and the streak waits.
    #[uniffi(default = false)]
    pub on_hold: bool,
    /// Still to do that day, so worth its reminder.
    #[uniffi(default = false)]
    pub wants_reminder: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HabitDay {
    /// `YYYY-MM-DD`.
    pub date: String,
    pub count: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Folder {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    /// Below the top level, for indenting.
    pub depth: u32,
    /// Notes directly inside.
    pub note_count: u32,
    /// Notes keep the order they were dragged into, instead of latest edit first.
    pub manual_order: bool,
    pub sort: NoteSort,
}

/// How a folder (or All Notes) orders its notes, after the pinned ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NoteSort {
    Edited,
    Created,
    Title,
    /// Folders only.
    Manual,
}

impl From<not_core::NoteSort> for NoteSort {
    fn from(s: not_core::NoteSort) -> Self {
        match s {
            not_core::NoteSort::Edited => Self::Edited,
            not_core::NoteSort::Created => Self::Created,
            not_core::NoteSort::Title => Self::Title,
            not_core::NoteSort::Manual => Self::Manual,
        }
    }
}

impl From<NoteSort> for not_core::NoteSort {
    fn from(s: NoteSort) -> Self {
        match s {
            NoteSort::Edited => Self::Edited,
            NoteSort::Created => Self::Created,
            NoteSort::Title => Self::Title,
            NoteSort::Manual => Self::Manual,
        }
    }
}

/// One line of an exercise's sets, read from shorthand like `24kg x 10 x 3`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SetLine {
    pub raw: String,
    /// False: not read as sets; show `label` (the raw text) as a note.
    pub parsed: bool,
    pub warmup: bool,
    /// `None` for bodyweight.
    pub weight: Option<f64>,
    pub unit: String,
    /// Empty for cardio.
    pub reps: Vec<u32>,
    /// Cardio: metres (`unit` is then `m`, `km` or `mi` as typed).
    pub distance: Option<f64>,
    /// Cardio: seconds.
    pub duration: Option<u32>,
    /// Text after a quote on the line, shown beside the sets.
    pub note: Option<String>,
    /// Tidy form, e.g. `24 kg × 10 × 3`, `500 m · 14 min · 2:48 /100 m`.
    pub label: String,
    /// Ticked off in this session (the line starts with ✓).
    pub done: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct WorkoutSummary {
    pub id: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// May be empty.
    pub title: String,
    pub exercise_names: Vec<String>,
    /// Working sets, warm-ups excluded.
    pub set_count: u32,
}

impl From<not_core::WorkoutSummary> for WorkoutSummary {
    fn from(w: not_core::WorkoutSummary) -> Self {
        Self {
            id: w.id,
            date: w.date,
            title: w.title,
            exercise_names: w.exercise_names,
            set_count: w.set_count,
        }
    }
}

/// What a search over everything found, by kind.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SearchResults {
    /// Open ones first, then completed ones, latest first.
    pub tasks: Vec<TaskItem>,
    pub habits: Vec<HabitHit>,
    pub notes: Vec<NoteSummary>,
    /// By title or exercise, latest first.
    pub workouts: Vec<WorkoutSummary>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HabitHit {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Workout {
    pub id: String,
    pub date: String,
    pub title: String,
    pub exercises: Vec<WorkoutExercise>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct WorkoutExercise {
    pub id: String,
    pub name: String,
    /// As typed, one line per group of sets.
    pub sets: String,
    pub lines: Vec<SetLine>,
    /// Ticked off for this session.
    pub done: bool,
    /// The latest earlier session with this exercise logged.
    pub previous: Option<ExerciseLog>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ExerciseLog {
    pub workout_id: String,
    pub date: String,
    pub sets: String,
    pub lines: Vec<SetLine>,
    /// Heaviest working set.
    pub top_weight: Option<f64>,
    /// Σ weight × reps over working sets.
    pub volume: f64,
    pub set_count: u32,
    /// Cardio: metres over all lines.
    pub distance: f64,
    /// Cardio: seconds over all lines.
    pub duration: u32,
}

/// An exercise from wger's database (CC-BY-SA / CC0; credit wger and `author` where shown).
#[derive(Debug, Clone, uniffi::Record)]
pub struct CatalogExercise {
    pub id: String,
    pub name_en: String,
    pub name_fr: Option<String>,
    pub aliases: Vec<String>,
    pub category: String,
    pub muscles: Vec<String>,
    pub secondary_muscles: Vec<String>,
    pub equipment: Vec<String>,
    pub license: String,
    /// May be empty.
    pub author: String,
}

impl From<CatalogExercise> for not_core::CatalogExercise {
    fn from(e: CatalogExercise) -> Self {
        Self {
            id: e.id,
            name_en: e.name_en,
            name_fr: e.name_fr,
            aliases: e.aliases,
            category: e.category,
            muscles: e.muscles,
            secondary_muscles: e.secondary_muscles,
            equipment: e.equipment,
            license: e.license,
            author: e.author,
        }
    }
}

impl From<not_core::CatalogExercise> for CatalogExercise {
    fn from(e: not_core::CatalogExercise) -> Self {
        Self {
            id: e.id,
            name_en: e.name_en,
            name_fr: e.name_fr,
            aliases: e.aliases,
            category: e.category,
            muscles: e.muscles,
            secondary_muscles: e.secondary_muscles,
            equipment: e.equipment,
            license: e.license,
            author: e.author,
        }
    }
}

/// A pinned workout (ADR 0022): started from the latest session with this title.
#[derive(Debug, Clone, uniffi::Record)]
pub struct WorkoutPin {
    pub title: String,
    /// One of the app's pin icons, by name.
    pub icon: String,
}

impl From<not_core::WorkoutPin> for WorkoutPin {
    fn from(p: not_core::WorkoutPin) -> Self {
        Self {
            title: p.title,
            icon: p.icon,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MuscleSets {
    pub muscle: String,
    pub sets: u32,
}

/// The name to offer for a catalogue exercise: in `language` (the device's, like `fr-FR`), unless
/// what was `typed` is only in the other one.
#[uniffi::export]
pub fn exercise_name(exercise: CatalogExercise, typed: String, language: String) -> String {
    not_core::CatalogExercise::from(exercise)
        .name(&typed, &language)
        .to_string()
}

/// What else a catalogue exercise is called, to show beside `shown`: in `language` if that isn't it.
#[uniffi::export]
pub fn exercise_other_name(exercise: CatalogExercise, shown: String, language: String) -> Option<String> {
    not_core::CatalogExercise::from(exercise)
        .other_name(&shown, &language)
        .map(str::to_string)
}

/// Puts each repeated set on its own line: `24kg x 10 x 3` becomes three `24kg x 10` lines.
#[uniffi::export]
pub fn expand_sets(text: String) -> String {
    not_core::expand_sets(&text)
}

/// Reads exercise sets shorthand, for live previews while typing.
#[uniffi::export]
pub fn parse_sets(text: String) -> Vec<SetLine> {
    not_core::parse_sets(&text)
        .into_iter()
        .map(SetLine::from)
        .collect()
}

/// A set to start from when logging one by its numbers.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NextSet {
    /// `None` for bodyweight.
    pub weight: Option<f64>,
    /// `kg` or `lb`, even for bodyweight: what a weight would be in.
    pub unit: String,
    pub reps: u32,
}

/// The line for one set by its numbers. `raw` is the line it replaces, whose done mark, warm-up and
/// note are kept; empty for a new one.
#[uniffi::export]
pub fn set_line(raw: String, weight: Option<f64>, unit: String, reps: u32) -> String {
    not_core::set_line(&raw, weight, &unit, reps)
}

/// The next heavier or lighter weight to offer; `None` is bodyweight.
#[uniffi::export]
pub fn step_weight(weight: Option<f64>, unit: String, up: bool) -> Option<f64> {
    not_core::step_weight(weight, &unit, up)
}

/// A note without its body.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NoteSummary {
    pub id: String,
    pub folder_id: Option<String>,
    /// First line of the body, without markdown.
    pub title: String,
    /// Following text, shortened.
    pub preview: String,
    pub pinned: bool,
    /// Unix millis.
    pub updated_at: i64,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum SyncState {
    Syncing,
    Synced {
        /// What to tell the user when pictures couldn't be sent. Everything else is in sync.
        picture_problem: Option<String>,
    },
    Offline {
        reason: String,
    },
    /// The server rejected this device (revoked or server reset). Pair again.
    Unauthorized,
}

/// The pairing of this device. The token never leaves the core.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncInfo {
    pub server_url: String,
    pub device_id: i64,
    pub device_name: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PairingCode {
    /// Formatted for display, e.g. `7KQ2M-X9CHD`.
    pub code: String,
    /// Unix millis.
    pub expires_at: i64,
}

/// An AI agent just let in. Its token can't be shown again.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NewAgent {
    /// Its id among the devices.
    pub device_id: i64,
    pub name: String,
    /// The MCP endpoint it connects to.
    pub url: String,
    pub token: String,
    /// To run in a terminal, for Claude Code.
    pub command: String,
}

/// A link that shows one list in a browser, to anyone who has it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ListShare {
    pub id: i64,
    pub list_id: String,
    /// Visitors can tick tasks off and add new ones; else read only.
    pub can_edit: bool,
    pub url: String,
    /// Unix millis.
    pub created_at: i64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Device {
    pub id: i64,
    pub name: String,
    /// Unix millis.
    pub created_at: i64,
    /// Unix millis.
    pub last_seen_at: Option<i64>,
    /// This device.
    pub is_current: bool,
}

/// Implemented by the app. Called from background threads: hop to the UI thread yourself.
#[uniffi::export(with_foreign)]
pub trait StoreObserver: Send + Sync {
    /// The read model changed (local command or pulled updates). Re-query what is on screen.
    fn on_change(&self);
    fn on_sync_state(&self, state: SyncState);
}

type SharedObserver = Arc<Mutex<Option<Arc<dyn StoreObserver>>>>;

#[derive(uniffi::Object)]
pub struct NotStore {
    store: Arc<Store>,
    observer: SharedObserver,
    // Dropped before `runtime`: stopping sync aborts tasks on it.
    live: Mutex<Option<LiveSync>>,
    runtime: tokio::runtime::Runtime,
}

#[uniffi::export]
impl NotStore {
    #[uniffi::constructor]
    pub fn new(path: String) -> Result<Arc<Self>, NotError> {
        let store = Arc::new(Store::open(path)?);
        let observer = SharedObserver::default();
        store.add_listener({
            let observer = observer.clone();
            move |_| {
                if let Some(o) = current(&observer) {
                    o.on_change();
                }
            }
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("not-sync")
            .enable_all()
            .build()
            .map_err(|e| NotError::Internal {
                detail: e.to_string(),
            })?;
        Ok(Arc::new(Self {
            store,
            observer,
            live: Mutex::new(None),
            runtime,
        }))
    }

    pub fn set_observer(&self, observer: Arc<dyn StoreObserver>) {
        *self.observer.lock().unwrap() = Some(observer);
    }

    // ---- commands ----

    /// Adds a subtask (last) when `target` is a task, else a task (first) in view `target`, with
    /// what that view gives new tasks (its tags, priority, Today's date…).
    pub fn add_task(&self, target: String, title: String, today: String) -> Result<String, NotError> {
        Ok(self.store.add_task(&target, &title, date(&today)?)?)
    }

    /// A few tasks that show the basics, for a fresh install (one undo step). Returns how many.
    pub fn add_starter_tasks(&self, today: String) -> Result<u32, NotError> {
        Ok(self.store.add_starter_tasks(date(&today)?)?)
    }

    pub fn rename(&self, id: String, title: String) -> Result<(), NotError> {
        Ok(self.store.rename(&id, &title)?)
    }

    /// Makes a task that follows GitHub a normal one. One undo step.
    pub fn unlink(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.unlink(&id)?)
    }

    /// Completing a repeating task moves it to its next date after `today` (`YYYY-MM-DD`).
    pub fn set_completed(&self, id: String, completed: bool, today: String) -> Result<(), NotError> {
        Ok(self.store.set_completed(&id, completed, date(&today)?)?)
    }

    /// Adds a task from quick-add input ("Buy milk tomorrow 9am #groceries !1 by fri") to
    /// `target` as `add_task` does; typed tags add to the view's. Texts in `dismissed` (from
    /// `ParsedToken.text`) stay in the title. `minute` (minutes after midnight, now) lets "in 2
    /// hours" work. Only with `confirmed` (see `quick_add_repo`) it asks for a GitHub issue.
    #[uniffi::method(default(confirmed = None))]
    pub fn quick_add(
        &self,
        target: String,
        input: String,
        today: String,
        minute: Option<u32>,
        dismissed: Vec<String>,
        confirmed: Option<RepoAsk>,
    ) -> Result<String, NotError> {
        let confirmed = confirmed.map(not_core::RepoAsk::from);
        Ok(self.store.quick_add_confirmed(
            &target,
            &input,
            date(&today)?,
            minute,
            &dismissed,
            confirmed.as_ref(),
        )?)
    }

    /// What `quick_add` would do about GitHub, to show and then hand back to it. None without a
    /// repository. The list's own is left out with `@owner/repo` in `dismissed`.
    pub fn quick_add_repo(
        &self,
        target: String,
        input: String,
        today: String,
        dismissed: Vec<String>,
    ) -> Result<Option<RepoAsk>, NotError> {
        let ask = self
            .store
            .quick_add_repo(&target, &input, date(&today)?, &dismissed)?;
        Ok(ask.map(RepoAsk::from))
    }

    /// A task per line of pasted `text` (list markers dropped, indented lines as subtasks, `[x]`
    /// lines completed), each parsed like quick add. One undo step. Returns the top-level ids.
    pub fn quick_add_lines(
        &self,
        target: String,
        text: String,
        today: String,
        minute: Option<u32>,
    ) -> Result<Vec<String>, NotError> {
        Ok(self
            .store
            .quick_add_lines(&target, &text, date(&today)?, minute)?)
    }

    /// What `quick_add` would make of `input`, for live highlighting.
    pub fn parse_task(
        &self,
        input: String,
        today: String,
        minute: Option<u32>,
        dismissed: Vec<String>,
    ) -> Result<ParsedTask, NotError> {
        let p = self.store.parse_known(&input, date(&today)?, minute, &dismissed);
        Ok(ParsedTask {
            title: p.title,
            start: p.schedule.start.map(|d| d.to_string()),
            time: p.schedule.time,
            deadline: p.schedule.deadline.map(|d| d.to_string()),
            someday: p.schedule.someday,
            repeat: p.schedule.repeat.map(|r| r.to_rrule()),
            repo: p.repo,
            priority: p.priority,
            tags: p.tags,
            tokens: p
                .tokens
                .into_iter()
                .map(|t| ParsedToken {
                    start: t.start,
                    end: t.end,
                    kind: match t.kind {
                        not_core::TokenKind::Date => TokenKind::Date,
                        not_core::TokenKind::Deadline => TokenKind::Deadline,
                        not_core::TokenKind::Time => TokenKind::Time,
                        not_core::TokenKind::Repeat => TokenKind::Repeat,
                        not_core::TokenKind::Someday => TokenKind::Someday,
                        not_core::TokenKind::Priority => TokenKind::Priority,
                        not_core::TokenKind::Tag => TokenKind::Tag,
                        not_core::TokenKind::Repo => TokenKind::Repo,
                    },
                    text: t.text,
                })
                .collect(),
        })
    }

    /// Start date (with `time`), deadline, Someday and repeat. A time needs a start date, a
    /// repeat a start date or deadline; a start date ends Someday.
    pub fn set_schedule(
        &self,
        id: String,
        start: Option<String>,
        time: Option<u32>,
        deadline: Option<String>,
        someday: bool,
        repeat: Option<String>,
    ) -> Result<(), NotError> {
        Ok(self
            .store
            .set_schedule(&id, &schedule(start, time, deadline, someday, repeat)?)?)
    }

    /// Sets the start date of several tasks in one undo step, keeping times and deadlines
    /// ("Move to today" for what slipped). `None` clears it.
    pub fn reschedule(&self, ids: Vec<String>, start: Option<String>) -> Result<(), NotError> {
        let start = start.as_deref().map(date).transpose()?;
        Ok(self.store.reschedule(&ids, start)?)
    }

    /// Puts tasks off to a snooze point, from `today` at `minute` (minutes after midnight). One
    /// undo step. Returns the new start date.
    pub fn snooze(
        &self,
        ids: Vec<String>,
        to: Snooze,
        today: String,
        minute: u32,
    ) -> Result<String, NotError> {
        let s = self.store.snooze(&ids, to.into(), date(&today)?, minute)?;
        Ok(s.start.map(|d| d.to_string()).unwrap_or_default())
    }

    /// 0 = none … 3 = high.
    pub fn set_priority(&self, id: String, priority: u8) -> Result<(), NotError> {
        Ok(self.store.set_priority(&id, priority)?)
    }

    /// Replaces a task's own tags (normalised).
    pub fn set_tags(&self, id: String, tags: Vec<String>) -> Result<(), NotError> {
        Ok(self.store.set_tags(&id, &tags)?)
    }

    /// Completes or reopens several tasks in one undo step.
    pub fn set_completed_all(
        &self,
        ids: Vec<String>,
        completed: bool,
        today: String,
    ) -> Result<(), NotError> {
        Ok(self.store.set_completed_all(&ids, completed, date(&today)?)?)
    }

    /// Puts several tasks away for someday, in one undo step.
    pub fn set_someday_all(&self, ids: Vec<String>) -> Result<(), NotError> {
        Ok(self.store.set_someday_all(&ids)?)
    }

    /// 0 = none … 3 = high, for several tasks in one undo step.
    pub fn set_priority_all(&self, ids: Vec<String>, priority: u8) -> Result<(), NotError> {
        Ok(self.store.set_priority_all(&ids, priority)?)
    }

    /// Adds a tag to several tasks, or takes it off them, in one undo step.
    pub fn set_tag_all(&self, ids: Vec<String>, tag: String, on: bool) -> Result<(), NotError> {
        Ok(self.store.set_tag_all(&ids, &tag, on)?)
    }

    /// Deletes several tasks with their subtasks, in one undo step.
    pub fn delete_all(&self, ids: Vec<String>) -> Result<(), NotError> {
        Ok(self.store.delete_all(&ids)?)
    }

    pub fn set_notes(&self, id: String, notes: String) -> Result<(), NotError> {
        Ok(self.store.set_notes(&id, &notes)?)
    }

    /// Moves a task under `parent_id` (a task; `None` for top level) right before its child
    /// `before_id`, or to the end. For reordering subtasks; top-level order is `move_in_view`.
    pub fn move_task_before(
        &self,
        id: String,
        parent_id: Option<String>,
        before_id: Option<String>,
    ) -> Result<(), NotError> {
        Ok(self
            .store
            .move_task_before(&id, parent_id.as_deref(), before_id.as_deref())?)
    }

    /// Moves a task shown at the top level of `view` right before `before_id` (also shown there),
    /// or last. Each view keeps its own order; a sorted view switches to manual.
    pub fn move_in_view(
        &self,
        view: String,
        id: String,
        before_id: Option<String>,
        today: String,
    ) -> Result<(), NotError> {
        Ok(self
            .store
            .move_in_view(&view, &id, before_id.as_deref(), date(&today)?)?)
    }

    /// Moves a task under `parent_id` right before its child `before_id` (or last), or with no
    /// parent to the top level of `view`, right before `before_id` shown there (or last). One undo
    /// step; tags it had only through the tasks it leaves stay on it.
    pub fn nest_in_view(
        &self,
        view: String,
        id: String,
        parent_id: Option<String>,
        before_id: Option<String>,
        today: String,
    ) -> Result<(), NotError> {
        Ok(self.store.nest_in_view(
            &view,
            &id,
            parent_id.as_deref(),
            before_id.as_deref(),
            date(&today)?,
        )?)
    }

    /// Makes the task a subtask of the open task shown above it in `view`. False if there is none.
    pub fn indent_in_view(&self, view: String, id: String, today: String) -> Result<bool, NotError> {
        Ok(self.store.indent_in_view(&view, &id, date(&today)?)?)
    }

    /// Makes a subtask a sibling of its parent, right after it (in `view` too), keeping the tags it
    /// had through it. False for top-level tasks.
    pub fn outdent_in_view(&self, view: String, id: String) -> Result<bool, NotError> {
        Ok(self.store.outdent_in_view(&view, &id)?)
    }

    /// Deletes a task and its subtasks. Undoable.
    pub fn delete_item(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.delete(&id)?)
    }

    // ---- views and tags ----

    /// Saves a smart list. The query must be valid (`check_query`).
    pub fn create_view(&self, title: String, query: String) -> Result<String, NotError> {
        Ok(self.store.create_view(&title, &query)?)
    }

    pub fn update_view(&self, id: String, title: String, query: String) -> Result<(), NotError> {
        Ok(self.store.update_view(&id, &title, &query)?)
    }

    /// Deletes a saved view (not its tasks). Undoable.
    pub fn delete_view(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.delete_view(&id)?)
    }

    /// Moves a view, built-in or saved, right before the view `before`, or last without one.
    pub fn move_view(&self, id: String, before: Option<String>) -> Result<(), NotError> {
        Ok(self.store.move_view(&id, before.as_deref())?)
    }

    /// Keeps a view, built-in or saved, out of the lists browsed, or shows it there again.
    pub fn set_view_hidden(&self, id: String, hidden: bool) -> Result<(), NotError> {
        Ok(self.store.set_view_hidden(&id, hidden)?)
    }

    /// How a view sorts its open tasks (Upcoming is always by date).
    pub fn set_view_sort(&self, id: String, sort: TaskSort) -> Result<(), NotError> {
        Ok(self.store.set_view_sort(&id, sort.into())?)
    }

    /// `None` if `query` is a valid filter, else what's wrong with it.
    pub fn check_query(&self, query: String) -> Option<String> {
        self.store.check_query(&query).err().map(|e| match e {
            not_core::Error::Invalid(m) => m,
            other => other.to_string(),
        })
    }

    /// The GitHub repositories a list can show (`@owner/repo`), by name. Known offline too.
    pub fn repos(&self) -> Vec<String> {
        self.store.repos().into_iter().map(|r| r.name).collect()
    }

    /// Repositories that finish a filter ending in `@…`, as it's typed.
    pub fn complete_repo(&self, query: String) -> Vec<RepoCompletion> {
        let found = self.store.complete_repo(&query).into_iter();
        found
            .map(|c| RepoCompletion {
                name: c.name,
                query: c.query,
            })
            .collect()
    }

    /// Puts a task in a repository of [`Self::repos`], or in none. Publishes nothing.
    pub fn set_repo(&self, id: String, repo: Option<String>) -> Result<(), NotError> {
        Ok(self.store.set_repo(&id, repo.as_deref())?)
    }

    /// How many open tasks `query` would show, for previewing a view being edited.
    pub fn count_query(&self, query: String, today: String) -> Result<u32, NotError> {
        Ok(self.store.count_query(&query, date(&today)?)?)
    }

    /// Renames a tag on every task and in saved views. One undo step.
    pub fn rename_tag(&self, old: String, new: String) -> Result<(), NotError> {
        Ok(self.store.rename_tag(&old, &new)?)
    }

    /// Takes a tag off every task. One undo step.
    pub fn delete_tag(&self, tag: String) -> Result<(), NotError> {
        Ok(self.store.delete_tag(&tag)?)
    }

    // ---- habits ----
    // Dates are the user's local calendar dates as `YYYY-MM-DD`.

    pub fn create_habit(&self, title: String, goal: u32, days: u8) -> Result<String, NotError> {
        Ok(self.store.create_habit(&title, goal, days)?)
    }

    pub fn update_habit(
        &self,
        id: String,
        title: String,
        goal: u32,
        days: u8,
        period: HabitPeriod,
    ) -> Result<(), NotError> {
        Ok(self.store.update_habit(&id, &title, goal, days, period.into())?)
    }

    pub fn move_habit(&self, id: String, index: u32) -> Result<(), NotError> {
        Ok(self.store.move_habit(&id, index as usize)?)
    }

    /// Reminds about the habit at `minutes` after midnight on days it's still to do; `None` doesn't.
    pub fn set_habit_reminder(&self, id: String, minutes: Option<u32>) -> Result<(), NotError> {
        Ok(self.store.set_habit_reminder(&id, minutes)?)
    }

    /// Puts a habit on hold from `today`: it's never due and its streak waits.
    pub fn hold_habit(&self, id: String, today: String) -> Result<(), NotError> {
        Ok(self.store.hold_habit(&id, date(&today)?)?)
    }

    /// Takes a habit on hold up again as of `today`.
    pub fn take_up_habit(&self, id: String, today: String) -> Result<(), NotError> {
        Ok(self.store.take_up_habit(&id, date(&today)?)?)
    }

    /// Moves a habit within a list that shows only some of them: `shown` is that list's ids in their
    /// new order. The habits not shown keep their places.
    pub fn place_habit(&self, id: String, shown: Vec<String>) -> Result<(), NotError> {
        Ok(self.store.place_habit(&id, &shown)?)
    }

    /// Undoable; check-ins are kept.
    pub fn delete_habit(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.delete_habit(&id)?)
    }

    /// Adds (or with a negative `delta` removes) check-ins on `date`. Returns the new count.
    pub fn log_habit(&self, id: String, date: String, delta: i64) -> Result<u32, NotError> {
        Ok(self.store.log_habit(&id, &date, delta)?)
    }

    /// One tap: a check-in until the goal is met, then back to zero. Returns the new count.
    /// A timed habit flips now (returns 0).
    pub fn toggle_habit(&self, id: String, date: String) -> Result<u32, NotError> {
        Ok(self.store.toggle_habit(&id, &date)?)
    }

    /// A timed habit with a goal of `minutes` per scheduled day.
    pub fn create_timed_habit(
        &self,
        title: String,
        minutes: u32,
        days: u8,
        rule: TimedRule,
    ) -> Result<String, NotError> {
        Ok(self
            .store
            .create_timed_habit(&title, minutes, days, rule.into())?)
    }

    pub fn update_timed_habit(
        &self,
        id: String,
        title: String,
        minutes: u32,
        days: u8,
        rule: TimedRule,
    ) -> Result<(), NotError> {
        Ok(self
            .store
            .update_timed_habit(&id, &title, minutes, days, rule.into())?)
    }

    /// A timed habit was on (or off) from `from` until `to`, or from `from` on when `to` is
    /// `None`: a tap (`from` = now), backdating ("since 15 min ago") or a timeline fix. Unix
    /// millis; `now` is the device's clock. One undo step.
    pub fn set_habit_state(
        &self,
        id: String,
        on: bool,
        from: i64,
        to: Option<i64>,
        now: i64,
    ) -> Result<(), NotError> {
        Ok(self.store.set_habit_state(&id, on, from, to, now)?)
    }

    /// The tracked stretches of `date`, up to `now_ms` when it's today. `utc_offset_minutes`
    /// places the local day (UTC+1 = 60).
    pub fn habit_timeline(
        &self,
        id: String,
        date: String,
        now_ms: i64,
        utc_offset_minutes: i32,
    ) -> Result<Vec<TimeSegment>, NotError> {
        let clock = not_core::Clock {
            now_ms,
            offset_minutes: utc_offset_minutes,
        };
        Ok(self
            .store
            .habit_timeline(&id, &date, clock)?
            .into_iter()
            .map(|s| TimeSegment {
                start: s.start,
                end: s.end,
                on: s.on,
            })
            .collect())
    }

    /// Habits as of `date`; timed ones up to `now_ms`, with local days placed by
    /// `utc_offset_minutes` (UTC+1 = 60).
    pub fn habits(
        &self,
        date: String,
        now_ms: i64,
        utc_offset_minutes: i32,
    ) -> Result<Vec<HabitSummary>, NotError> {
        let clock = not_core::Clock {
            now_ms,
            offset_minutes: utc_offset_minutes,
        };
        Ok(self
            .store
            .habits_at(&date, clock)?
            .into_iter()
            .map(HabitSummary::from)
            .collect())
    }

    /// Days in `from..=to` with check-ins (timed habits: with tracked time, `count` in
    /// minutes), for history grids.
    pub fn habit_days(
        &self,
        id: String,
        from: String,
        to: String,
        now_ms: i64,
        utc_offset_minutes: i32,
    ) -> Result<Vec<HabitDay>, NotError> {
        let clock = not_core::Clock {
            now_ms,
            offset_minutes: utc_offset_minutes,
        };
        Ok(self
            .store
            .habit_days_at(&id, &from, &to, clock)?
            .into_iter()
            .map(|d| HabitDay {
                date: d.date,
                count: d.count,
            })
            .collect())
    }

    // ---- notes ----
    // `folder_id` `None` means the top level (for queries: all notes).

    pub fn create_folder(&self, parent_id: Option<String>, title: String) -> Result<String, NotError> {
        Ok(self.store.create_folder(parent_id.as_deref(), &title)?)
    }

    pub fn rename_folder(&self, id: String, title: String) -> Result<(), NotError> {
        Ok(self.store.rename_folder(&id, &title)?)
    }

    pub fn move_folder(&self, id: String, parent_id: Option<String>) -> Result<(), NotError> {
        Ok(self.store.move_folder(&id, parent_id.as_deref())?)
    }

    pub fn create_note(&self, folder_id: Option<String>, body: String) -> Result<String, NotError> {
        Ok(self.store.create_note(folder_id.as_deref(), &body)?)
    }

    /// Keeps an image (JPEG, PNG, WebP or GIF bytes, already downscaled) for notes; returns the id
    /// for [`image_markup`]. Syncs beside the doc.
    pub fn add_image(&self, bytes: Vec<u8>) -> Result<String, NotError> {
        Ok(self.store.add_image(&bytes)?)
    }

    /// An image's bytes; `None` until it has arrived from the server.
    pub fn image(&self, id: String) -> Result<Option<Vec<u8>>, NotError> {
        Ok(self.store.image(&id)?)
    }

    /// Makes tasks of the checklist items the selection touches in `body` (what the editor shows,
    /// saved first), tagged `tag` (empty: from the suggested title), or untagged (Inbox) when
    /// `None`. The note's lines stay as they are; one undo step.
    pub fn checklist_to_tasks(
        &self,
        note_id: String,
        body: String,
        start: u32,
        end: u32,
        tag: Option<String>,
    ) -> Result<ChecklistMoved, NotError> {
        let m = self
            .store
            .checklist_to_tasks(&note_id, &body, start, end, tag.as_deref())?;
        Ok(ChecklistMoved {
            tag: m.tag,
            count: m.count,
        })
    }

    /// Replaces the markdown body; merges with concurrent edits from other devices.
    pub fn set_note_body(&self, id: String, body: String) -> Result<(), NotError> {
        Ok(self.store.set_note_body(&id, &body)?)
    }

    /// The body for the editor to open (notes from earlier versions brought up to date first).
    pub fn open_note(&self, id: String) -> Result<String, NotError> {
        Ok(self.store.open_note(&id)?)
    }

    pub fn set_note_pinned(&self, id: String, pinned: bool) -> Result<(), NotError> {
        Ok(self.store.set_note_pinned(&id, pinned)?)
    }

    pub fn move_note(&self, id: String, folder_id: Option<String>) -> Result<(), NotError> {
        Ok(self.store.move_note(&id, folder_id.as_deref())?)
    }

    /// Places a note right before `before_id` in its folder, or last. A folder sorted by latest
    /// edit switches to manual order, keeping the order shown.
    pub fn move_note_before(&self, id: String, before_id: Option<String>) -> Result<(), NotError> {
        Ok(self.store.move_note_before(&id, before_id.as_deref())?)
    }

    /// Manual order starts from the order shown; `false` sorts by latest edit again.
    /// How `folder_id` (or All Notes, for `None`) sorts; Manual starts from the order shown.
    pub fn set_note_sort(&self, folder_id: Option<String>, sort: NoteSort) -> Result<(), NotError> {
        Ok(self.store.set_note_sort(folder_id.as_deref(), sort.into())?)
    }

    pub fn all_notes_sort(&self) -> NoteSort {
        self.store.all_notes_sort().into()
    }

    pub fn set_folder_manual_order(&self, id: String, manual: bool) -> Result<(), NotError> {
        Ok(self.store.set_folder_manual_order(&id, manual)?)
    }

    /// Deletes a note, or a folder with everything in it. Undoable.
    pub fn delete_note(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.delete_note_or_folder(&id)?)
    }

    /// Depth-first, each level by title.
    pub fn folders(&self) -> Result<Vec<Folder>, NotError> {
        Ok(self
            .store
            .folders()?
            .into_iter()
            .map(|f| Folder {
                id: f.id,
                parent_id: f.parent_id,
                title: f.title,
                depth: f.depth,
                note_count: f.note_count,
                manual_order: f.manual_order,
                sort: f.sort.into(),
            })
            .collect())
    }

    /// Notes directly in `folder_id`, or all notes when `None`. Pinned first, then latest edit.
    pub fn notes(&self, folder_id: Option<String>) -> Result<Vec<NoteSummary>, NotError> {
        Ok(self
            .store
            .notes(folder_id.as_deref())?
            .into_iter()
            .map(NoteSummary::from)
            .collect())
    }

    /// Notes containing every word of `query`, ignoring case.
    pub fn search_notes(&self, query: String) -> Result<Vec<NoteSummary>, NotError> {
        Ok(self
            .store
            .search_notes(&query)?
            .into_iter()
            .map(NoteSummary::from)
            .collect())
    }

    pub fn note_body(&self, id: String) -> Result<String, NotError> {
        Ok(self.store.note_body(&id)?)
    }

    // ---- workouts ----
    // Dates are local calendar dates, `YYYY-MM-DD`.

    pub fn create_workout(&self, date: String, title: String) -> Result<String, NotError> {
        Ok(self.store.create_workout(&date, &title)?)
    }

    /// A new session on `date` with the same title and exercises as `from_id`, sets left empty.
    pub fn repeat_workout(&self, from_id: String, date: String) -> Result<String, NotError> {
        Ok(self.store.repeat_workout(&from_id, &date)?)
    }

    /// Pinned workouts in order, at most three.
    pub fn workout_pins(&self) -> Vec<WorkoutPin> {
        self.store.workout_pins().into_iter().map(Into::into).collect()
    }

    /// The pin for workouts titled `title`, if pinned.
    pub fn workout_pin(&self, title: String) -> Option<WorkoutPin> {
        self.store.workout_pin(&title).map(Into::into)
    }

    /// Pins workouts titled `title`, or changes the pin's icon; at most three pins.
    pub fn pin_workout(&self, title: String, icon: String) -> Result<(), NotError> {
        Ok(self.store.pin_workout(&title, &icon)?)
    }

    /// Pins workouts titled `title` in the place of the pin `old`, as one undoable change.
    pub fn replace_pin(&self, old: String, title: String, icon: String) -> Result<(), NotError> {
        Ok(self.store.replace_pin(&old, &title, &icon)?)
    }

    pub fn unpin_workout(&self, title: String) -> Result<(), NotError> {
        Ok(self.store.unpin_workout(&title)?)
    }

    /// Starts a workout from a pin on `date` (`YYYY-MM-DD`): the latest session titled `title`,
    /// copied fresh, or that session itself when it's already on `date`. Returns its id.
    pub fn start_pinned(&self, title: String, date: String) -> Result<String, NotError> {
        Ok(self.store.start_pinned(&title, &date)?)
    }

    pub fn update_workout(&self, id: String, date: String, title: String) -> Result<(), NotError> {
        Ok(self.store.update_workout(&id, &date, &title)?)
    }

    /// Undoable.
    pub fn delete_workout(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.delete_workout(&id)?)
    }

    /// Removes a workout that was made and left as it was, skipping the trash; undoable.
    pub fn discard_workout(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.discard_workout(&id)?)
    }

    pub fn add_exercise(&self, workout_id: String, name: String, sets: String) -> Result<String, NotError> {
        Ok(self.store.add_exercise(&workout_id, &name, &sets)?)
    }

    pub fn update_exercise(&self, id: String, name: String, sets: String) -> Result<(), NotError> {
        Ok(self.store.update_exercise(&id, &name, &sets)?)
    }

    /// Ticks an exercise off for this session (or back on).
    pub fn set_exercise_done(&self, id: String, done: bool) -> Result<(), NotError> {
        Ok(self.store.set_exercise_done(&id, done)?)
    }

    /// What the next set probably is: today's last, or the first of last time. `None` when the
    /// exercise is logged by distance or time.
    pub fn next_set(&self, exercise_id: String) -> Result<Option<NextSet>, NotError> {
        Ok(self.store.next_set(&exercise_id)?.map(|n| NextSet {
            weight: n.weight,
            unit: n.unit,
            reps: n.reps,
        }))
    }

    pub fn delete_exercise(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.delete_exercise(&id)?)
    }

    pub fn move_exercise(&self, id: String, index: u32) -> Result<(), NotError> {
        Ok(self.store.move_exercise(&id, index as usize)?)
    }

    /// Latest first.
    pub fn workouts(&self) -> Result<Vec<WorkoutSummary>, NotError> {
        Ok(self
            .store
            .workouts()?
            .into_iter()
            .map(WorkoutSummary::from)
            .collect())
    }

    pub fn workout(&self, id: String) -> Result<Workout, NotError> {
        let w = self.store.workout(&id)?;
        Ok(Workout {
            id: w.id,
            date: w.date,
            title: w.title,
            exercises: w
                .exercises
                .into_iter()
                .map(|e| WorkoutExercise {
                    id: e.id,
                    name: e.name,
                    sets: e.sets,
                    lines: e.lines.into_iter().map(SetLine::from).collect(),
                    done: e.done,
                    previous: e.previous.map(ExerciseLog::from),
                })
                .collect(),
        })
    }

    /// Sessions with this exercise (matched by name, ignoring case), latest first.
    pub fn exercise_history(&self, name: String, limit: u32) -> Result<Vec<ExerciseLog>, NotError> {
        Ok(self
            .store
            .exercise_history(&name, limit)?
            .into_iter()
            .map(ExerciseLog::from)
            .collect())
    }

    /// Names used so far, most recent first.
    pub fn exercise_names(&self) -> Result<Vec<String>, NotError> {
        Ok(self.store.exercise_names()?)
    }

    /// Exercises to offer for one more once `workout` is done: those often done alongside its
    /// exercises, then recent ones; never one already in it.
    pub fn exercise_suggestions(&self, workout: String, limit: u32) -> Result<Vec<String>, NotError> {
        Ok(self.store.exercise_suggestions(&workout, limit)?)
    }

    /// Catalogue exercises matching `query` (English, French or alias; accents ignored).
    pub fn search_exercises(&self, query: String, limit: u32) -> Vec<CatalogExercise> {
        self.store
            .search_exercises(&query, limit as usize)
            .into_iter()
            .map(CatalogExercise::from)
            .collect()
    }

    /// The catalogue exercise a name is linked to, by hand or by matching its name.
    pub fn exercise_info(&self, name: String) -> Option<CatalogExercise> {
        self.store.exercise_info(&name).map(CatalogExercise::from)
    }

    /// Links a name to a catalogue exercise; `None` unlinks it.
    pub fn link_exercise(&self, name: String, catalog_id: Option<String>) -> Result<(), NotError> {
        Ok(self.store.link_exercise(&name, catalog_id.as_deref())?)
    }

    /// Working sets per primary muscle in sessions dated `from..=to`, most first.
    pub fn muscle_sets(&self, from: String, to: String) -> Result<Vec<MuscleSets>, NotError> {
        Ok(self
            .store
            .muscle_sets(&from, &to)?
            .into_iter()
            .map(|m| MuscleSets {
                muscle: m.muscle,
                sets: m.sets,
            })
            .collect())
    }

    /// Adds sessions from a text log (`dd/mm` lines, exercise names, set lines). Returns how many.
    pub fn import_workouts(&self, text: String, today: String) -> Result<u32, NotError> {
        Ok(self.store.import_workouts(&text, &today)?)
    }

    // ---- undo ----

    /// Reverts this session's last change on this device. False if there was nothing to undo.
    pub fn undo(&self) -> Result<bool, NotError> {
        Ok(self.store.undo()?)
    }

    pub fn redo(&self) -> Result<bool, NotError> {
        Ok(self.store.redo()?)
    }

    pub fn can_undo(&self) -> bool {
        self.store.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.store.can_redo()
    }

    /// How many changes this session has made itself (not what sync brought in). An "Undo" offered
    /// for one change holds only while this stays the same.
    pub fn edits(&self) -> u64 {
        self.store.edits()
    }

    // ---- queries ----

    /// Every view in the user's order, hidden ones too: leave those out where lists are browsed.
    pub fn views(&self, today: String) -> Result<Vec<TaskView>, NotError> {
        Ok(self
            .store
            .views(date(&today)?)?
            .into_iter()
            .map(|v| TaskView {
                id: v.id,
                title: v.title,
                query: v.query,
                built_in: v.built_in,
                sort: v.sort.into(),
                open_count: v.open_count,
                hidden: v.hidden,
            })
            .collect())
    }

    /// Every tag in use, by name.
    pub fn tags(&self) -> Result<Vec<TagInfo>, NotError> {
        Ok(self
            .store
            .tags()?
            .into_iter()
            .map(|t| TagInfo {
                name: t.name,
                open_count: t.open_count,
            })
            .collect())
    }

    pub fn task_by_id(&self, id: String) -> Result<TaskItem, NotError> {
        Ok(self.store.task_by_id(&id)?.into())
    }

    /// Whether the task or one above it, at any depth, is completed.
    pub fn is_done(&self, id: String) -> Result<bool, NotError> {
        Ok(self.store.is_done(&id)?)
    }

    /// A task's direct subtasks, in order.
    pub fn subtasks(&self, id: String) -> Result<Vec<TaskItem>, NotError> {
        Ok(self
            .store
            .subtasks(&id)?
            .into_iter()
            .map(TaskItem::from)
            .collect())
    }

    /// Open tasks with a start date and time, soonest first: what reminders are set for.
    pub fn timed_tasks(&self) -> Result<Vec<TaskItem>, NotError> {
        Ok(self
            .store
            .timed_tasks()?
            .into_iter()
            .map(TaskItem::from)
            .collect())
    }

    /// Completed top-level tasks, latest first, at most `limit`.
    pub fn logbook(&self, limit: u32) -> Result<Vec<TaskItem>, NotError> {
        Ok(self
            .store
            .logbook(limit)?
            .into_iter()
            .map(TaskItem::from)
            .collect())
    }

    /// Everything with each word of `query`: at most `limit` of each kind.
    pub fn search(&self, query: String, limit: u32) -> Result<SearchResults, NotError> {
        let found = self.store.search(&query, limit)?;
        Ok(SearchResults {
            tasks: found.tasks.into_iter().map(TaskItem::from).collect(),
            habits: found
                .habits
                .into_iter()
                .map(|h| HabitHit {
                    id: h.id,
                    title: h.title,
                })
                .collect(),
            notes: found.notes.into_iter().map(NoteSummary::from).collect(),
            workouts: found.workouts.into_iter().map(WorkoutSummary::from).collect(),
        })
    }

    /// Tasks whose title or notes contain every word of `query`, open first. At most `limit`.
    pub fn search_tasks(&self, query: String, limit: u32) -> Result<Vec<TaskItem>, NotError> {
        Ok(self
            .store
            .search_tasks(&query, limit)?
            .into_iter()
            .map(TaskItem::from)
            .collect())
    }

    /// Open tasks a view will show once their start day comes, soonest first: for an empty list.
    pub fn view_later(&self, view: String, today: String) -> Result<Vec<TaskItem>, NotError> {
        Ok(self
            .store
            .view_later(&view, date(&today)?)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// What a task added in `view` starts with (its tags, priority, start day or Someday).
    pub fn view_defaults(&self, view: String, today: String) -> Result<ViewDefaults, NotError> {
        let d = self.store.view_defaults(&view, date(&today)?)?;
        Ok(ViewDefaults {
            tags: d.tags,
            repo: d.repo,
            priority: d.priority,
            start: d.start.map(|s| s.to_string()),
            someday: d.someday,
        })
    }

    /// A view's tasks as shown (`view` may also be a `#tag` query, to browse a tag).
    pub fn view_outline(&self, view: String, today: String) -> Result<Outline, NotError> {
        self.view_outline_collapsed(view, today, Vec::new())
    }

    /// [`Self::view_outline`] without the subtasks of the tasks in `collapsed`. The app keeps those
    /// ids; ones that aren't in the view are ignored.
    pub fn view_outline_collapsed(
        &self,
        view: String,
        today: String,
        collapsed: Vec<String>,
    ) -> Result<Outline, NotError> {
        let mut outline = self.store.view_outline(&view, date(&today)?)?;
        outline.collapse(&collapsed.into_iter().collect());
        let rows = |rows: Vec<not_core::OutlineRow>| {
            rows.into_iter()
                .map(|r| OutlineRow {
                    task: r.task.into(),
                    depth: r.depth,
                    done: r.done,
                    subtasks: r.subtasks,
                    subtasks_done: r.subtasks_done,
                })
                .collect()
        };
        Ok(Outline {
            open: rows(outline.open),
            completed: rows(outline.completed),
        })
    }

    // ---- trash ----

    /// What was deleted, newest first; a folder lists once, not each of its notes.
    pub fn trash(&self) -> Result<Vec<TrashItem>, NotError> {
        Ok(self
            .store
            .trash()?
            .into_iter()
            .map(|i| TrashItem {
                id: i.id,
                kind: match i.kind {
                    not_core::TrashKind::Task => TrashKind::Task,
                    not_core::TrashKind::Note => TrashKind::Note,
                    not_core::TrashKind::Folder => TrashKind::Folder,
                    not_core::TrashKind::Habit => TrashKind::Habit,
                    not_core::TrashKind::Workout => TrashKind::Workout,
                    not_core::TrashKind::Exercise => TrashKind::Exercise,
                },
                title: i.title,
                deleted_at: i.deleted_at,
                inside: i.inside,
            })
            .collect())
    }

    pub fn restore_from_trash(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.restore_from_trash(&id)?)
    }

    /// Undoable until the app closes.
    pub fn delete_forever(&self, id: String) -> Result<(), NotError> {
        Ok(self.store.delete_forever(&id)?)
    }

    pub fn empty_trash(&self) -> Result<u32, NotError> {
        Ok(self.store.empty_trash()?)
    }

    /// Deletes for good what's been in the trash over 30 days; call now and then (Unix millis).
    pub fn purge_trash(&self, now_ms: i64) -> Result<u32, NotError> {
        Ok(self.store.purge_trash(now_ms)?)
    }

    // ---- export ----

    /// Everything as readable JSON: tasks and views, habits and check-ins, notes, workouts.
    pub fn export_json(&self, today: String) -> Result<String, NotError> {
        Ok(self.store.export_json(date(&today)?)?)
    }

    /// Writes the whole workspace with its history and the notes' images to a file at `path`, for
    /// `restore_backup`. Returns how many images it leaves out, as they aren't on this device. After
    /// an error, the file is incomplete: throw it away. Call it off the main thread.
    pub fn save_backup(&self, path: String) -> Result<u32, NotError> {
        Ok(self.store.save_backup(path.as_ref())?)
    }

    /// Merges the backup file at `path` in, like a sync: nothing on this device is lost or undone.
    /// Call it off the main thread.
    pub fn restore_backup(&self, path: String) -> Result<(), NotError> {
        Ok(self.store.restore_backup_file(path.as_ref())?)
    }

    /// Imports a Todoist project CSV or a TickTick backup CSV (one undo step). `file_name` names
    /// the Todoist project ("Groceries.csv" → #groceries); `utc_offset_minutes` is the device's.
    pub fn import_tasks(
        &self,
        text: String,
        file_name: String,
        today: String,
        utc_offset_minutes: i32,
    ) -> Result<ImportReport, NotError> {
        let r = self
            .store
            .import_tasks(&text, &file_name, date(&today)?, utc_offset_minutes)?;
        Ok(ImportReport {
            source: match r.source {
                not_core::ImportSource::Todoist => ImportSource::Todoist,
                not_core::ImportSource::TickTick => ImportSource::TickTick,
            },
            added: r.added,
            skipped_done: r.skipped_done,
        })
    }

    // ---- sync ----

    /// `None` until this device is paired.
    pub fn sync_info(&self) -> Result<Option<SyncInfo>, NotError> {
        Ok(self.store.credentials()?.as_ref().map(SyncInfo::from))
    }

    /// Starts (or restarts) background sync if this device is paired. Call once at launch.
    pub fn start_sync(&self) -> Result<(), NotError> {
        let mut live = self.live.lock().unwrap();
        live.take();
        let Some(credentials) = self.store.credentials()? else {
            return Ok(());
        };
        let observer = self.observer.clone();
        *live = Some(LiveSync::start(
            self.runtime.handle(),
            self.store.clone(),
            SyncClient::from_credentials(&credentials),
            move |status| {
                if let Some(o) = current(&observer) {
                    o.on_sync_state(status.into());
                }
            },
        ));
        Ok(())
    }

    pub fn stop_sync(&self) {
        self.live.lock().unwrap().take();
    }

    /// Sync immediately, e.g. when the app comes to the foreground. No-op if sync isn't started.
    pub fn sync_now(&self) {
        if let Some(live) = &*self.live.lock().unwrap() {
            live.sync_now();
        }
    }

    /// One full round (push, then pull) that completes before returning, for background work such
    /// as Android's WorkManager. No-op if this device isn't paired.
    pub async fn sync(&self) -> Result<(), NotError> {
        let Some(credentials) = self.store.credentials()? else {
            return Ok(());
        };
        let client = SyncClient::from_credentials(&credentials);
        let store = self.store.clone();
        self.on_runtime(async move { client.sync(&store).await.map(drop) })
            .await
    }

    // ---- pairing ----

    /// Pairs with a server using a code from `not-server pair` or another device's "Add device",
    /// then starts syncing. Replaces any previous pairing; local data is kept and merged.
    pub async fn pair(
        &self,
        server_url: String,
        code: String,
        device_name: String,
    ) -> Result<SyncInfo, NotError> {
        let credentials = self
            .on_runtime(async move { SyncClient::pair(&server_url, &code, &device_name).await })
            .await?;
        self.stop_sync();
        self.store.set_credentials(&credentials)?;
        self.start_sync()?;
        Ok(SyncInfo::from(&credentials))
    }

    /// Stops syncing and forgets the pairing. Local data stays. Also revokes this device on the
    /// server when reachable; otherwise revoke it later from another device.
    pub async fn unpair(&self) -> Result<(), NotError> {
        self.stop_sync();
        if let Some(credentials) = self.store.credentials()? {
            let client = SyncClient::from_credentials(&credentials);
            let _ = self
                .on_runtime(async move { client.revoke(credentials.device_id).await })
                .await;
        }
        Ok(self.store.clear_credentials()?)
    }

    /// A one-time code (valid 10 minutes) for pairing another device.
    pub async fn create_pairing_code(&self) -> Result<PairingCode, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        let code = self
            .on_runtime(async move { client.create_pairing_code().await })
            .await?;
        Ok(PairingCode {
            code: code.code,
            expires_at: code.expires_at,
        })
    }

    /// Lets an AI agent in, as a device called `name` that can be revoked like any other.
    pub async fn add_agent(&self, name: String) -> Result<NewAgent, NotError> {
        let credentials = self.paired()?;
        let client = SyncClient::from_credentials(&credentials);
        let added = self
            .on_runtime(async move { client.add_agent(&name).await })
            .await?;
        Ok(NewAgent {
            device_id: added.device.id,
            name: added.device.name,
            url: not_core::mcp_url(&credentials.server_url),
            command: not_core::claude_code_command(&credentials.server_url, &added.token),
            token: added.token,
        })
    }

    pub async fn devices(&self) -> Result<Vec<Device>, NotError> {
        let credentials = self.paired()?;
        let client = SyncClient::from_credentials(&credentials);
        let devices = self.on_runtime(async move { client.devices().await }).await?;
        Ok(devices
            .into_iter()
            .map(|d| Device {
                is_current: d.id == credentials.device_id,
                id: d.id,
                name: d.name,
                created_at: d.created_at,
                last_seen_at: d.last_seen_at,
            })
            .collect())
    }

    /// Unpairs another device. Revoking this device is the same as [`Self::unpair`].
    /// Share links of `list_id` (all lists for `None`), oldest first.
    pub async fn shares(&self, list_id: Option<String>) -> Result<Vec<ListShare>, NotError> {
        let credentials = self.paired()?;
        let client = SyncClient::from_credentials(&credentials);
        let shares = self.on_runtime(async move { client.shares().await }).await?;
        Ok(shares
            .into_iter()
            .filter(|s| list_id.as_ref().is_none_or(|l| *l == s.list_id))
            .map(|s| share(&credentials.server_url, s))
            .collect())
    }

    /// A new link to `list_id`; with `can_edit`, visitors can tick off and add tasks.
    pub async fn share_list(&self, list_id: String, can_edit: bool) -> Result<ListShare, NotError> {
        let credentials = self.paired()?;
        let client = SyncClient::from_credentials(&credentials);
        let created = self
            .on_runtime(async move { client.create_share(&list_id, can_edit).await })
            .await?;
        Ok(share(&credentials.server_url, created))
    }

    /// Who is signed in to GitHub on the server, and where issues can be opened.
    pub async fn github(&self) -> Result<GithubStatus, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        let status = self.on_runtime(async move { client.github().await }).await?;
        Ok(GithubStatus {
            account: status.account,
            repos: status
                .repos
                .into_iter()
                .map(|r| GithubRepo {
                    id: r.id,
                    name: r.name,
                    private: r.private,
                })
                .collect(),
        })
    }

    /// GitHub as the owner set it up on the server.
    pub async fn github_settings(&self) -> Result<GithubSettings, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        let settings = self.on_runtime(async move { client.github_settings().await });
        Ok(settings.await?.into())
    }

    /// Has the server look at GitHub now.
    pub async fn check_github(&self) -> Result<GithubSettings, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        let settings = self.on_runtime(async move { client.check_github().await });
        Ok(settings.await?.into())
    }

    /// Where to sign in to GitHub, in any browser. Works once, for ten minutes.
    pub async fn connect_github(&self) -> Result<String, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        self.on_runtime(async move { client.connect_github().await })
            .await
    }

    /// Forgets the GitHub account on the server; its tasks become normal ones. Returns whether GitHub
    /// confirmed that the app's access is gone.
    pub async fn disconnect_github(&self) -> Result<bool, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        self.on_runtime(async move { client.disconnect_github().await })
            .await
    }

    /// Whether every open issue of a repository comes in, or only the owner's.
    pub async fn choose_github_repo(&self, id: i64, all_issues: bool) -> Result<(), NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        self.on_runtime(async move { client.choose_github_repo(id, all_issues).await })
            .await
    }

    /// Gives the server a personal access token, for private repositories without the app. It isn't kept
    /// on this device.
    pub async fn set_github_token(&self, token: String) -> Result<GithubSettings, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        let settings = self.on_runtime(async move { client.set_github_token(&token).await });
        Ok(settings.await?.into())
    }

    /// Has the server forget the token. GitHub accepts it until it's deleted there.
    pub async fn remove_github_token(&self) -> Result<GithubSettings, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        let settings = self.on_runtime(async move { client.remove_github_token().await });
        Ok(settings.await?.into())
    }

    /// What `issue_from_task` would publish, to show first.
    pub fn issue_draft(&self, task_id: String) -> Result<IssueDraft, NotError> {
        let draft = self.store.issue_draft(&task_id)?;
        Ok(IssueDraft {
            title: draft.title,
            body: draft.body,
            pictures: draft.pictures,
        })
    }

    /// Opens an issue as `draft` says in a repository of `github`, and links the task to it. Returns its
    /// name (`owner/name#12`). Needs the server; trying again never opens a second one.
    pub async fn issue_from_task(
        &self,
        task_id: String,
        repo_id: i64,
        draft: IssueDraft,
    ) -> Result<String, NotError> {
        let client = SyncClient::from_credentials(&self.paired()?);
        let store = self.store.clone();
        let issue = not_core::CreateIssue {
            task_id,
            repo_id,
            title: draft.title,
            body: draft.body,
        };
        let created = self
            .on_runtime(async move { client.create_issue(&store, &issue).await })
            .await?;
        Ok(created.name)
    }

    /// The link stops working at once.
    pub async fn revoke_share(&self, id: i64) -> Result<(), NotError> {
        let credentials = self.paired()?;
        let client = SyncClient::from_credentials(&credentials);
        self.on_runtime(async move { client.revoke_share(id).await })
            .await
    }

    pub async fn revoke_device(&self, id: i64) -> Result<(), NotError> {
        let credentials = self.paired()?;
        if id == credentials.device_id {
            return self.unpair().await;
        }
        let client = SyncClient::from_credentials(&credentials);
        self.on_runtime(async move { client.revoke(id).await }).await
    }
}

impl NotStore {
    fn paired(&self) -> Result<Credentials, NotError> {
        self.store.credentials()?.ok_or_else(|| NotError::Invalid {
            detail: "this device isn't paired with a server".into(),
        })
    }

    /// Runs `work` on the store's runtime (reqwest needs tokio). The returned future doesn't, so
    /// the Swift/Kotlin executors can poll it.
    async fn on_runtime<T: Send + 'static>(
        &self,
        work: impl Future<Output = not_core::Result<T>> + Send + 'static,
    ) -> Result<T, NotError> {
        match self.runtime.spawn(work).await {
            Ok(result) => Ok(result?),
            Err(e) => Err(NotError::Internal {
                detail: e.to_string(),
            }),
        }
    }
}

impl From<not_core::RepoAsk> for RepoAsk {
    fn from(a: not_core::RepoAsk) -> Self {
        Self {
            repo: a.repo,
            typed: a.typed,
            title: a.title,
            public: a.issue == not_core::IssueAsk::Public,
            note: a.issue.note().to_owned(),
            no_issue: match a.issue {
                not_core::IssueAsk::No(why) => Some(why.into()),
                _ => None,
            },
        }
    }
}

impl From<not_core::NoIssue> for NoIssue {
    fn from(why: not_core::NoIssue) -> Self {
        match why {
            not_core::NoIssue::Title => Self::Title,
            not_core::NoIssue::Repeats => Self::Repeats,
            not_core::NoIssue::NoApp => Self::NoApp,
        }
    }
}

impl From<NoIssue> for not_core::NoIssue {
    fn from(why: NoIssue) -> Self {
        match why {
            NoIssue::Title => Self::Title,
            NoIssue::Repeats => Self::Repeats,
            NoIssue::NoApp => Self::NoApp,
        }
    }
}

impl From<RepoAsk> for not_core::RepoAsk {
    fn from(a: RepoAsk) -> Self {
        Self {
            repo: a.repo,
            typed: a.typed,
            title: a.title,
            issue: match (a.no_issue, a.public) {
                (Some(why), _) => not_core::IssueAsk::No(why.into()),
                (None, true) => not_core::IssueAsk::Public,
                (None, false) => not_core::IssueAsk::Private,
            },
        }
    }
}

impl From<not_core::Task> for TaskItem {
    fn from(t: not_core::Task) -> Self {
        Self {
            id: t.id,
            parent_id: t.parent_id,
            title: t.title,
            notes: t.notes,
            completed_at: t.completed_at,
            start: t.start,
            time: t.time,
            deadline: t.deadline,
            someday: t.someday,
            priority: t.priority,
            repeat: t.repeat,
            link: t.link.map(|l| IssueLink {
                pill: l.pill(&t.tags).map(str::to_owned),
                tag: l.tag().to_owned(),
                says: l.says(t.completed_at.is_some()).to_owned(),
                name: format!("{}#{}", l.repo, l.number),
                url: l.url,
            }),
            tags: t.tags,
            repo: t.repo,
            issue: t.issue.map(|i| IssueNote {
                label: i.label().to_owned(),
                why: match i {
                    not_core::IssueWait::Waiting => None,
                    not_core::IssueWait::Refused(why) => Some(why),
                },
            }),
        }
    }
}

impl From<not_core::HabitSummary> for HabitSummary {
    fn from(s: not_core::HabitSummary) -> Self {
        Self {
            habit: Habit {
                id: s.habit.id,
                title: s.habit.title,
                goal: s.habit.goal,
                days: s.habit.days,
                period: s.habit.period.into(),
                timed: s.habit.timed.map(Into::into),
                remind_at: s.habit.remind_at,
            },
            count: s.count,
            progress: s.progress,
            done: s.done,
            due: s.due,
            streak: s.streak,
            best_streak: s.best_streak,
            week: s.week,
            on_hold: s.on_hold,
            wants_reminder: s.wants_reminder,
            timed: s.timed.map(|t| TimedState {
                on: t.on,
                since: t.since,
                on_ms: t.on_ms,
                off_ms: t.off_ms,
            }),
        }
    }
}

impl From<not_core::NoteSummary> for NoteSummary {
    fn from(n: not_core::NoteSummary) -> Self {
        Self {
            id: n.id,
            folder_id: n.folder_id,
            title: n.title,
            preview: n.preview,
            pinned: n.pinned,
            updated_at: n.updated_at,
        }
    }
}

impl From<not_core::SetLine> for SetLine {
    fn from(l: not_core::SetLine) -> Self {
        Self {
            raw: l.raw,
            parsed: l.parsed,
            warmup: l.warmup,
            weight: l.weight,
            unit: l.unit,
            reps: l.reps,
            distance: l.distance,
            duration: l.duration,
            note: l.note,
            label: l.label,
            done: l.done,
        }
    }
}

impl From<not_core::ExerciseLog> for ExerciseLog {
    fn from(l: not_core::ExerciseLog) -> Self {
        Self {
            workout_id: l.workout_id,
            date: l.date,
            sets: l.sets,
            lines: l.lines.into_iter().map(SetLine::from).collect(),
            top_weight: l.top_weight,
            volume: l.volume,
            set_count: l.set_count,
            distance: l.distance,
            duration: l.duration,
        }
    }
}

impl From<&Credentials> for SyncInfo {
    fn from(c: &Credentials) -> Self {
        Self {
            server_url: c.server_url.clone(),
            device_id: c.device_id,
            device_name: c.device_name.clone(),
        }
    }
}

impl From<SyncStatus> for SyncState {
    fn from(s: SyncStatus) -> Self {
        match s {
            SyncStatus::Syncing => Self::Syncing,
            SyncStatus::Synced { picture_problem } => Self::Synced { picture_problem },
            SyncStatus::Offline(reason) => Self::Offline { reason },
            SyncStatus::Unauthorized => Self::Unauthorized,
        }
    }
}

/// Clones the observer out so callbacks never run while holding the lock.
fn current(observer: &SharedObserver) -> Option<Arc<dyn StoreObserver>> {
    observer.lock().unwrap().clone()
}

fn share(server_url: &str, s: not_core::ShareInfo) -> ListShare {
    ListShare {
        url: not_core::share_url(server_url, &s.token),
        id: s.id,
        list_id: s.list_id,
        can_edit: s.can_edit,
        created_at: s.created_at,
    }
}
