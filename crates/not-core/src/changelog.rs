//! What's new, in the apps' words: a few lines per release, newest first. The apps show the
//! releases since the version last opened, once after an update (never on a fresh install), and
//! all of them from About. Add an entry with each release tag; the full commit list stays in the
//! GitHub release notes.

/// One release's highlights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: &'static str,
    pub highlights: &'static [&'static str],
}

/// Newest first.
pub const RELEASES: &[Release] = &[
    Release {
        version: "0.7.1",
        highlights: &[
            "Adding a task with @owner/repo opens an issue in that GitHub repository, also when you're offline: it goes out later. In a public repository you confirm first. Update your server first.",
            "A smart list can show one GitHub repository, with @owner/repo in its filter.",
            "GitHub issues and reviews from private repositories where the app can't be installed, with a token you give your server in Settings → GitHub on Android or in the web companion.",
            "Tasks from GitHub say whether they are an issue or a pull request.",
            "A smart list can ask for all of its tags, not just any of them.",
            "Android: task titles on several lines sit closer together.",
            "Fixed: changes from your other devices could take up to a minute to show after the phone slept or changed networks.",
        ],
    },
    Release {
        version: "0.7.0",
        highlights: &[
            "GitHub issues assigned to you and reviews asked of you come in as tasks, and are done when they're done on GitHub. You can also create an issue from a task. Update your server first, then set it up in Settings → GitHub on Android, or in the web companion.",
            "Your lists in any order, built-in and smart ones mixed, and the ones you don't use hidden. A new list, All tasks, shows every open task.",
            "Tasks with subtasks can be folded in the lists.",
            "Calendar apps can show your tasks with a date, through a private link from the web companion.",
            "Backups now hold the pictures in your notes. Earlier versions can't open these backups.",
            "AI agents can add a whole plan in one go, subtasks included.",
            "Fixed: monthly tasks on the 31st drifting to an earlier day, subtasks ringing after the task above them was completed, one refused picture holding up all the others, and devices missing changes after the server was restored from a backup.",
        ],
    },
    Release {
        version: "0.6.1",
        highlights: &[
            "AI agents such as Claude Code can read and change your tasks, notes and workouts, through your own sync server. Add one in Settings → Sync, once the server is updated too.",
        ],
    },
    Release {
        version: "0.6.0",
        highlights: &[
            "One search over tasks, habits, notes and workouts, from every tab on Android and every page of the web companion.",
            "Habits can have their own reminder, and go on hold without losing their streak. Check-ins from more than a week ago can be corrected.",
            "Links in notes and tasks open, and a task shows its first one right in the list.",
            "Android: swiping right does a row's thing and left deletes it, in every list, so a left swipe no longer takes back a check-in. Settings → Gestures lists every shortcut.",
            "Android: log sets on a number pad that starts from the set before.",
            "Android: a calmer task sheet and Process Inbox, and subtasks can be renamed, moved and deleted in the task.",
            "Android: list names show in full, tabs sit at the side in landscape, and what you typed in quick add is kept until you add it.",
            "Mac: act on several tasks at once, make smart lists by choosing, and reach every section from the keyboard.",
            "Fixed: one tap too many on a habit cleared the whole day, and on Android reminders didn't open their task and swiped rows jumped back into place.",
        ],
    },
    Release {
        version: "0.5.0",
        highlights: &[
            "The web companion does what the apps do: write notes, make and edit habits and smart lists, start workouts and log sets.",
            "Android: settings are tidier, and Sync shows live how it's doing. Adding a device tells you when it has joined.",
            "Android: a new note toolbar that follows what you're writing, and the title moves into the header as you scroll.",
            "Android: pinning a workout shows how it will look, and can name it or replace another pin.",
            "Android: a new workout closed untouched is deleted, with Undo.",
            "Android: clearer exercise stats, and last time's sets in full with a Copy button.",
            "Android: a simpler trash, grouped by day, and a new app icon.",
            "Fixed on Android: typing right under a note's title changed the title.",
        ],
    },
    Release {
        version: "0.4.1",
        highlights: &[
            "The web companion has a new look to match the app, and tasks can be edited there: dates, repeats, tags, notes and subtasks, with Undo after deleting.",
            "Android: make a smart list by tapping what it shows; no filter to type.",
            "Android: hold a task or a timed habit for a menu right beside it.",
            "Android: pages, notes and workouts open into place, and subtasks slide as you drag them.",
            "Android: drag today's habits into the order you want, timed ones too.",
            "The weekly review is gone, along with its Sunday notification.",
            "Fixed: the Mac app crashing when opening Notes, the + button cut off in compact widgets, and text sitting far below a picture in notes on Android.",
        ],
    },
    Release {
        version: "0.3.0",
        highlights: &[
            "A new look on Android: soft, moulded surfaces, a new typeface, and widgets and light mode to match.",
            "Android: pin up to three workouts above the tab bar and start them in one tap.",
            "Android: ticking off the last exercise wraps up the workout, or offers one more. Finished exercises fold away.",
            "Android: the rest countdown follows you around the app as a bubble, and can sit in the workout's top bar.",
            "Android: a timed habit's ring shows whether it's on, paused or stopped; tap it to switch.",
            "Android: menus open under what you hold, dragging is smoother, and Process sits in thumb reach in the Inbox.",
            "Fixed on Android: a crash when completing a task while Completed was open, and the rest notification's bar starting almost full.",
        ],
    },
    Release {
        version: "0.2.2",
        highlights: &[
            "Widgets update right away when you tick something on them.",
            "Repeating tasks with subtasks: each round is logged with its checklist, repeating subtasks no longer pile up, and dated subtasks move along.",
            "Steadier dragging and nesting of subtasks; in Upcoming, subtasks stay under their task's day.",
            "The web companion has Habits (check in from the browser), Workouts, search, tags and Upcoming by day.",
            "Bring your tasks from Todoist or TickTick: Settings → Import, export and backup.",
            "New “done” filter word: a smart list like “done #work” keeps everything you finished.",
            "A first run that starts fresh, with a few example tasks that show the basics.",
            "About: request a feature, report a bug, see what's new and the open-source licenses.",
            "Settings are simpler: the Archive is now the Logbook and “done” lists.",
        ],
    },
];

/// Releases newer than `since` and no newer than `current`, newest first. Nothing when `since`
/// is empty (a fresh install has nothing to catch up on) or a version doesn't parse.
pub fn whats_new(since: &str, current: &str) -> Vec<Release> {
    let (Some(since), Some(current)) = (parse(since), parse(current)) else {
        return Vec::new();
    };
    RELEASES
        .iter()
        .filter(|r| parse(r.version).is_some_and(|v| v > since && v <= current))
        .cloned()
        .collect()
}

/// "1.2.3" (or "v1.2.3") → (1, 2, 3).
fn parse(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.parse().ok());
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_are_newest_first_with_valid_versions() {
        let versions: Vec<_> = RELEASES.iter().map(|r| parse(r.version).unwrap()).collect();
        assert!(versions.windows(2).all(|w| w[0] > w[1]));
        assert!(RELEASES.iter().all(|r| !r.highlights.is_empty()));
    }

    #[test]
    fn only_what_came_since_the_last_version_opened() {
        assert_eq!(whats_new("0.2.0", "0.2.2").len(), 1);
        assert!(whats_new("0.2.2", "0.2.2").is_empty(), "already seen");
        assert!(whats_new("", "0.2.2").is_empty(), "fresh install");
        assert!(
            whats_new("0.1.0", "0.2.0").is_empty(),
            "not past the installed version"
        );
        assert_eq!(whats_new("v0.1.11", "v0.2.2").len(), 1);
        assert_eq!(parse("1.2"), None);
        assert_eq!(parse("1.2.3.4"), None);
    }
}
