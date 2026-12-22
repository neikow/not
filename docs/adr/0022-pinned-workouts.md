# 0022 — Pinned workouts

Status: accepted (2026-12-20)

## Context
Issue #5: starting a usual workout takes a hold on + and a pick in a sheet. The ask is up to three
pinned workouts at the bottom of the Workouts screen, each with an icon, that start one in a tap.

## Decision
- A pin names a workout **by title**, not by session: tapping it starts a copy of the latest
  session with that title (case and spacing ignored), exercises in order, nothing ticked and no
  sets, like Repeat. When that latest session is already today's, the pin reopens it instead of
  starting a second one. Untitled workouts can't be pinned; the sheet asks for a name.
- Pins are **synced**: a `workout_pins` map in the workspace doc, title key → mergeable map of
  `title`, `icon`, `position`, `deleted_at`. Keyed by title, so two devices pinning the same
  workout end with one pin. Unpinning is soft, so undo and concurrent edits work (ADR 0007).
- At most three (`MAX_PINS`). The core refuses a fourth; should two devices each add one at once,
  the first three in order show.
- The icon is a name (`strength`, `run`, `bike`, `yoga`, `heart`, `flame`, `timer`); an app shows
  its default for a name it doesn't know, so new icons don't break older versions.
- Android: the pins sit above the tab bar on the Workouts list. Pin from a card's hold menu or a
  workout's More menu, or next to its name in the + sheet. The pin sheet previews the row of pins as
  it will be, and its button pins; an untitled workout is named right there. With three pinned, the
  new one takes the place of the one tapped, as one change to undo. Hold a pin to edit or unpin it.
- A workout made just now (empty, repeated or from a pin) and closed without a change is removed, with
  Undo in the toast: starting one is a tap, so it's easily done by mistake. Nothing in it can be lost,
  so it skips the trash. A running rest timer counts as using it.

## Consequences
- Renaming every session of a routine leaves its pin pointing to the old title, which then fails
  with "not found" until re-pinned. Pins also appear in the JSON export.
- The Mac app can show the same pins from the same core calls.
