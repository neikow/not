# 0024 — An offered undo only takes back its own change

Status: accepted (2026-12-22)

## Context
The core has one undo stack per session. Android's toasts offered "Undo" for 4 seconds and called that
stack, so a second change made while the first toast was up could be the one taken back. Once the
toast was gone there was no other way to undo, and Process Inbox hid the toasts altogether
(issues #45 and #46).

## Decision
- `Store::edits` counts this session's own changes, undo and redo included; synced changes don't
  count. A toast's Undo goes away as soon as the count moves, so it only ever takes back what it
  names.
- Toasts with an action stay 10 seconds, longer when the system's accessibility settings ask for it.
- The Tasks menu has **Undo last change** while there is something to take back.
- Process Inbox has its own **Undo** (or **Back**, after a skip) that returns to the previous task.

## Consequences
- The stack is still one per session: "Undo last change" can take back a habit or a note edit made
  just before.
- The Mac app keeps its own Undo menu and doesn't use the count.
