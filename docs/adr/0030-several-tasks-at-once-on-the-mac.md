# 0030 — Several tasks at once on the Mac

Status: accepted (2026-12-23)

## Context
The Mac's task list kept one selected task, so moving ten tasks to tomorrow took ten times the work
(issue #70).

## Decision
- ⇧- and ⌘-click select several tasks. The context menu, the Task menu, Space, Delete and the inspector
  then act on all of them: complete, when, priority, tags, delete.
- Each is one command of the core on a list of ids (`set_completed_all`, `set_tag_all`…), so one undo step.
- Complete and delete leave out subtasks of another selected task, which covers them already.
- With some done and some open, Complete finishes the open ones. Only when all are done does it reopen.

## Consequences
- Editing a title, indenting and moving with ⌘↑ and ⌘↓ need one selected task; dragging moves one too.
- The commands are there for Android and the web, if they get a selection.
