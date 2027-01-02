# 0043 — Tasks in calendar apps

Status: accepted (2026-12-24). Builds on [0009](0009-server-replica-for-web-and-sharing.md) and
[0036](0036-the-day-a-monthly-repeat-means.md).

## Context
Tasks with a date should show in the user's calendar app (#129). A file has to be exported again after every change;
calendar apps can instead subscribe to an address and read it again by themselves.

## Decision
- **The server has one private link**, `/calendar/<token>.ics`, made, replaced and turned off on its web page. Whoever
  has it can read, not change. Only titles, dates and repeats are in it: notes stay out, as another company may read it.
- **Every open task with a date is an event** (`VEVENT`), subtasks too, but not under a completed task. It's on its
  start date, for 30 minutes if it has a time, else all day, and doesn't mark the user busy. A deadline is an
  all-day event, "Due: …".
- **Times have no time zone**, as in the apps. Changed by [0050](0050-calendar-times-have-a-zone.md).
- **Month-end repeats are translated**: `BYMONTHDAY=31` would skip shorter months in a calendar, so the days from the
  28th are listed and the last one counts (`BYSETPOS=-1`). Read back, such a rule is the 31st again.
- **Repeats counted from completion show their current date only**, as do deadlines of tasks that also have a start date.
- **A date moved off its rule** (a Monday task put on a Wednesday) is one event, and the series after it another.

## Consequences
- The calendar app decides how often it reads the feed; the feed suggests every hour.
- A calendar service may give times without a time zone a zone of its own.
- A completed task leaves the calendar; a repeating one moves on, so its past dates leave too.
