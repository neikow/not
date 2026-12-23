# 0029 — Sets are entered by their numbers

Status: accepted (2026-12-23)

## Context
On Android, logging a set meant typing `24kg x 10` on the letter keyboard, between sets and one-handed
(issue #57).

## Decision
- Add set opens a pad: weight and reps, each with − and +, and a number pad when the number is tapped.
- It starts from the last working set of the session, or the first of last time (`Store::next_set`). It
  stays open after logging, so the same set again is one tap.
- Weights step by 1 kg up to 30 and by 2.5 kg above, or by 5 lb, landing on round ones.
- Shorthand is one tap away. The phone remembers which way was used last.
- Tapping a set to edit it uses the same pad, and keeps its tick, its warm-up mark and its note.

## Consequences
- What's stored is still shorthand text: `set_line` writes it, so nothing changes for sync or older apps.
- Exercises logged by distance or time keep the text field.
- Warm-ups are entered as a set, then marked from the set's menu, or typed.
