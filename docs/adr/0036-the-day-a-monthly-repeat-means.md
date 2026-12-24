# 0036 — The day a monthly repeat means

Status: accepted (2026-12-23)

## Context
A repeat moves on from the task's date. A monthly task on 31 January went to 28 February, and from
there to 28 March: the date was the only record of the day meant, and February had cut it short
(issue #94). Yearly repeats from 29 February drifted to the 28th the same way.

## Decision
- The rule remembers the day as `BYMONTHDAY` (`FREQ=MONTHLY;BYMONTHDAY=31`), and each date is that
  day cut to the month's length. It's written only when a shorter month could cut it: the 29th to
  31st for monthly rules, 29 February for yearly ones. Other rules stay as they were. Rules for a
  weekday of the month or counted from completion never have it.
- The core sets it wherever a schedule is written (`write_schedule`); apps, web page and agents
  pass rules as before, and labels don't change.
- Moving the task's date changes the day meant to the new date's, as before. Saving the same date
  again keeps the day, whether the rule comes back with it or in words ("Monthly").
- A remembered day that can't give the task's date (edits merged from two devices) is ignored.
- Imported rules keep their `BYMONTHDAY` when it fits the task's date; `-1` (the last day) is the 31st.

## Consequences
- Versions up to 0.6.1 ignore the part, so they read these rules, but drop it when they complete or
  reschedule the task. Until every device is updated, a task completed on an old one can still drift.
- Tasks that had already drifted stay on the 28th: what they meant isn't recorded. Moving one to the
  31st once fixes it.
- A task on 28 February that means the 31st can't be made to mean the 28th by picking the same date
  again: remove the repeat first, or move it in March.
