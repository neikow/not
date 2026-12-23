# 0028 — Check-ins can be corrected a year back

Status: accepted (2026-12-23)

## Context
Only the last 7 days could be shown and checked in on. Back from two weeks away, a missed check-in stayed
missed and the streak was wrong for good (issue #60).

## Decision
- Android's day strip scrolls back a year. The Mac's goes back a week at a time.
- Days in a habit's history can be picked. On Android the check-ins of the picked day are corrected right
  there; on the Mac the whole page goes to that day.
- Picking a day changes nothing by itself: the dots are small, and a slip shouldn't break a streak.

## Consequences
- Streaks follow, since the core computes them from the check-ins.
- Timed habits aren't corrected from the history: their past days are fixed in the timeline, on Android.
