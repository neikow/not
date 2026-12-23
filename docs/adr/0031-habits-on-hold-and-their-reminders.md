# 0031 — Habits on hold, and a reminder for each

Status: accepted (2026-12-23)

## Context
All habits shared one evening nudge, so "vitamins at 8:00" couldn't be said. And a habit dropped for a
while (an injury, a trip) either broke its streak or had to be deleted (issue #62).

## Decision
- A habit can have one reminder time (`remind_at`, minutes after midnight). It's synced, since it's part
  of the habit; whether a device rings is a setting of that device: on by default on Android, off on
  the Mac, like the other reminders. It rings only on days the habit is still to do: scheduled, not
  done, not on hold. Weekly and monthly habits ring until the goal is met, on days without a check-in.
  Timed ones ring while off.
- A habit can be put **on hold** and taken up again. `holds` maps the first day to the day it was taken
  up. A held day isn't due, and a missed one doesn't break the streak; for weekly and monthly goals
  that goes for any week or month the hold touches. One that is met still counts.
- "On hold" rather than "paused": timed habits already use Pause and Resume for their switch.
- One state, not two: there's no separate archive. Habits on hold stay in the list, dimmed, at the end
  (the core sorts them), and their history stays open.

## Consequences
- Days before a hold keep how they went, since a hold is dated rather than a flag.
- Holding and taking up on the same day leaves nothing behind.
- The evening nudge still names every habit left, those with their own time included.
- Apps from before this don't know holds: there the habit stays due.
