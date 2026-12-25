# 0048 — `@owner/repo` in smart lists and quick add

Status: accepted (2026-12-25). Builds on [0014](0014-tags-and-smart-lists.md),
[0039](0039-tasks-linked-to-github-issues.md) and [0045](0045-issues-from-tasks.md). Smart lists (#146) and
quick add (#147) are built.

## Context
A smart list should be able to show one GitHub repository (#146), and a task typed with `@owner/repo` should become an
issue there (#147). Both need the same things: the repositories on the device, also offline, and a task that knows its
repository before it has an issue. Publishing can't be undone, and quick add is made to be fast.

## Decision

### Repositories on the device
- **The server writes the repositories to the workspace doc**: a root map `repos`, GitHub's id → `{name, private,
  installed}`. It updates them at each check, so autocomplete works offline and on every device.
- **Those the app is installed on, plus those a task is in** (public ones without the app, or any after GitHub is
  disconnected; a task in the trash counts). A list can show both; only the first kind, marked `installed`, can get new
  issues. Choosing "All open issues" on the GitHub page doesn't matter here.
- **In quick add, `@owner/repo` counts only when it's a known repository**; anything else stays text. Times never have a slash
  (`@ 7`, `@18:30`), so they keep working.

### A task's repository
- **A task can have a repository without an issue**: `repo`, GitHub's id. Adding `@owner/repo` sets it. For a linked
  task the link's repository counts instead.
- **Subtasks are in the repository of the nearest task above them**, unless they have their own, as with tags. One moved
  out keeps it, so it stays in the list.
- **Unlinking a task, or disconnecting GitHub, leaves it in its repository**: a list doesn't lose tasks by that. It can
  be removed in the task's details.
- **Having a repository publishes nothing.** Asking for an issue is a separate field, `issue_wanted`, which only the
  owner's own quick add sets, after the confirmation below.

### Smart lists (#146)
- **`@owner/repo` is a term like a tag**: it can be negated and joined with `or`. It matches a task by its link's
  repository, else by its `repo`.
- **In a filter, anything shaped like `@owner/repo` is a repository**, known or not, in any case. A list then doesn't
  change its meaning when the app is uninstalled or before the first sync.
- **Picking filters by tapping gets a "Repository" group**, shown once there are repositories.
  One can be picked, as a task is only in one; a filter with several stays text. While a filter is typed, the
  repositories that finish `@…` are offered under it.
- **A task added in the list gets the repository**, as it gets the filter's tags. In quick add it shows as a chip that can
  be removed, and works as if it had been typed.
- **When a repository is renamed, the server rewrites the lists that name it**, as renaming a tag does.
- **An app from before this takes the term for text to look for**, so there the list is nearly empty. The filter
  itself isn't changed by that.

### Quick add (#147)
- **A public repository takes two presses of Add.** The first only says "Public: anyone can read this" where the hint is,
  and the button turns into "Publish". Editing the title or the repository, or removing it, starts over. A private one
  takes one press.
- **Not known whether it's public** (no list yet): treated as public.
- **Quick add shows no draft**, unlike ADR 0045: the issue is the title alone, which is on screen when it's confirmed.
- **Exactly the confirmed title is sent.** `issue_wanted` holds it, with whether the repository was private. Notes or a new
  title added before the sync aren't published. If the repository has become public since, nothing is sent and the
  task asks again.
- **What was shown is handed back to be added.** The core says what adding the text would do (repository, title, and
  whether an issue is opened); the apps show it, and give it back with the confirmed press. If it would do something else
  by then, nothing is added and it's shown again. So no app can publish what it didn't show.
- **The list's repository is taken off with its chip**, which counts as taking back `@owner/repo`.
- **Offline, the task is kept and the issue opened when the server hears of it.** Until then the row says "Issue waiting".
  The server opens it the way ADR 0045 does, so a lost answer doesn't open a second one.
- **When GitHub refuses, the task stays** and says why, with Create GitHub issue to try again. The row says "No issue
  opened". Moving the task to another repository clears that.
- **When GitHub can't be reached, or the sign-in ended, it keeps waiting** and is tried again at the next check.
- **Before opening an issue confirmed as private, the server asks GitHub again** whether the repository still is: what it
  knows is as old as the last check.
- **A task done, deleted, undone or moved to another repository before that isn't published.** Disconnecting
  GitHub ends every wait, and the tasks say so.
- **Only the owner's quick add on Android, the Mac and the web opens issues.** Tasks from AI agents, shared lists,
  pasted lines, widgets' one-tap adds and notes' checklists get the repository but no issue: nobody confirmed. For
  guests of a shared list, a typed `@owner/repo` stays text: taken out of the title, it would tell them which private
  repositories there are.
- **A subtask can become an issue** the same way, and stays a subtask. **A repeating task can't**, as before: it gets the
  repository, and quick add says that no issue will be opened.

## Consequences
- The names of private repositories are in the synced data and in backups. Those of linked tasks already are.
- A task can sit in a repository's list without an issue. Its row has a normal check, which tells them apart.
- Without a server there are no repositories, so `@owner/repo` stays text.
- Two devices adding offline each open their own issue, as each task is its own.
- It can be built in two steps: repositories, `repo` and lists first (#146), then issues from quick add (#147).

## Considered
- **Looking the names up on the server while typing**: no data to sync, but nothing offline, and the network would sit on
  the way of typing.
- **Matching a list by the repository's tag** (`#not`): needs nothing new, but two owners' repositories of one name
  mix, and the user may take the tag off.
- **Refusing to add while offline**, as ADR 0045 does: simpler, but quick add would lose what was typed or fail.
