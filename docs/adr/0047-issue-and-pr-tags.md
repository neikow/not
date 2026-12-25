# 0047 — Issues and pull requests told apart

Status: accepted (2026-12-25). Builds on [0039](0039-tasks-linked-to-github-issues.md) and
[0042](0042-reviews-as-tasks.md).

## Context
Issues and reviews come in as the same kind of task, and only the address behind GitHub's mark tells them apart (#149).

## Decision
- **A linked task is also tagged `#issue` or `#pr`**, so lists and filters can use it. One turned into an issue from not
  gets `#issue`, but not the other two tags: its tags were the user's choice.
- **It's given once**, also to tasks linked before this. The task keeps what it was given in `link_tag`, so a tag the
  user takes off stays off.
- **A pill, "issue" or "PR", replaces the tag in rows** on Android, the Mac and the web. It needs both the link and the
  tag: without the tag there is no pill, and `#pr` on another task is an ordinary tag. A list of the tag itself shows
  neither, as with any tag.
- **Unlink takes the tag off**, and undoing it brings it back. So does disconnecting GitHub, and connecting it again.
  `#github` and the repository's name stay, as before.

## Consequences
- The server tags older linked tasks at its first check after the update, all at once.
- Unlinking in an app from before this leaves the tag, as an ordinary one.
- A tag `#issue` or `#pr` the user had already put on a linked task counts as the given one: Unlink takes it off.
- Widgets, reminders and the Logbook show the tag as text.
