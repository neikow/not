# 0033 — Gestures: one meaning each, with a button beside them

Status: accepted (2026-12-23)

## Context
The Android app has many gestures and nothing listed them. Swiping left deleted a task but took back a
check-in on a habit, in two lists that look alike, and next to each other in Today (issue #67).

## Decision
- In every list, swiping **right does the row's thing** (complete, check in, repeat) and **left deletes**
  it, with Undo. Where a swipe would have to mean something else, that side doesn't move: habits have no
  left swipe. Deleting a habit takes its sheet, since its history goes too; the ring or − takes a
  check-in back.
- Every gesture but dragging to reorder is a shortcut for something with a visible button. This added ⋮ on subtasks and beside a
  set's numbers, and a caret on the shown folder's chip.
- Settings has a Gestures page listing them all.

## Consequences
- A new gesture needs its button, and a line on that page.
- Those used to swiping a check-in back find that the row stays still, rather than deleting the habit.
