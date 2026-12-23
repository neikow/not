# 0032 — One search over everything

Status: accepted (2026-12-23)

## Context
On Android, task search sat inside the lists sheet, notes had their own, and habits and workouts had
none. On the web, every page offered "Search tasks". You had to know what a thing was before looking for
it (issue #64).

## Decision
- The core has one `search(query, limit)`: tasks, habits, notes and workouts (by title or exercise) with
  every word of the query, in any case, accented capitals included.
- Android: a magnifier next to the Settings button, in the same place on every tab, opens a search page. Results are
  grouped by kind, the current tab's first, five of each until "Show all". The searches in the lists sheet
  and in Notes are gone; pulling Notes down or tapping its tab again opens this one.
- Web: the search in the sidebar covers everything too, the section it was asked from first.

## Consequences
- Search in Notes covers every folder, as before.
- The Mac keeps its search field, which filters the page shown.
- Matching reads every note's text, without an index. That's fast enough for one person's notes; an FTS
  index can come behind the same call.
