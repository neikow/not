# 0040 — Collapsing a task's subtasks

Status: accepted (2026-12-24)

## Context
Lists show every task with all its subtasks, so a few long ones push the rest off the screen (#108).

## Decision
- **A chevron on a task with subtasks hides or shows them**, in every list and in Completed. How many are done still
  shows. On the Mac, ← and → do it for the selected task.
- **It's kept per task, on each device**, with the other per-device settings: folding a list on the phone doesn't
  change what the Mac shows, and nothing about it syncs. The apps pass the collapsed ids to the core, which leaves
  the rows out.
- **Moving a task under a collapsed one shows its subtasks again**, as the moved task would seem gone. So does adding
  a subtask from the Mac's list, and opening a hidden subtask from its notification there.
- **Dragging a collapsed task takes its subtasks along**, as before.
- **Widgets, the menu bar panel, the web pages and AI agents still show everything.** They are for seeing what's left.

## Consequences
- After a reinstall, everything is expanded.
- Undoing a move doesn't collapse the task again.
