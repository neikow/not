# 0039 — Tasks linked to GitHub issues

Status: accepted (2026-12-24). Builds on [0007](0007-soft-delete-and-undo.md) and [0038](0038-github-app.md).

## Context
Issues should come in as tasks (#112). An issue is changed by other people, at GitHub, while its task sits in lists
with the user's own dates, tags and notes, on devices that may be offline or run an older version.

## Decision
- **An issue comes in once, as a top-level task** tagged `#github` and its repository's name, without a date. It
  comes in when it's open and assigned to the owner, or in a repository chosen on the GitHub page.
- **GitHub owns the title and whether it's done; everything else is the user's.** The apps, web pages and agents
  can't complete, reopen, rename or repeat a linked task. The core refuses it, so no screen can forget to.
- **GitHub's mark stands in for the check** while the issue is open. Tapping it says "Closes on GitHub", with the
  way there and Unlink. Once closed, it's a normal check that says "Closed on GitHub".
- **Only the server follows issues**, through its replica. Devices get ordinary synced changes and never contact GitHub.
  These changes are left out of undo.
- **Unlink makes it a normal task**, with Undo. Its issue doesn't come in again, and neither does one whose task was
  deleted. The root map `links` (issue → what became of it, and its task) remembers that after the task is purged.
- **No longer wanted** (unassigned, or its repository no longer chosen) moves the task to the trash. The same task comes
  back if the issue does. Taken out of the trash by hand, it stays.
- **Completing a parent leaves its linked subtasks open**, as only GitHub closes those. A repeating parent likewise
  moves on without reopening them.
- **An app from before this can still complete a linked task**: the server reopens it as soon as that syncs.
- **Disconnecting GitHub leaves normal tasks**; connecting again links them again.

## Consequences
- Closing an issue takes a visit to GitHub.
- A linked subtask left open under a completed parent is hidden with it, as any open subtask is.
- An issue the server can no longer read (deleted, transferred, access lost) leaves its task as it was, to unlink by hand.
- A task links to one issue, and an issue to one task.
- Titles and addresses of issues are synced user data, also in backups; the GitHub sign-in still isn't.
