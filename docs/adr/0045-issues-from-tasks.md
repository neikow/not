# 0045 — GitHub issues from tasks

Status: accepted (2026-12-24). Builds on [0039](0039-tasks-linked-to-github-issues.md).

## Context
A task written in not can turn out to be an issue for a repository (#114). Publishing can't be undone, and an answer
that gets lost must not lead to a second issue.

## Decision
- **Create GitHub issue** is offered on an open task that doesn't repeat and isn't linked. The title and notes become the
  issue's; subtasks become a checklist in it, and stay subtasks. Pictures in the notes are left out, which is said.
- **What will be published is shown first**, with whether the repository is public. Exactly that text is sent.
- **The server opens it**, under the owner's name and assigned to them, in a repository with the app. The apps
  sync first, so that the server has the task. Without the server nothing happens, and that is said.
- **The task then follows the issue**, under the usual rules. If GitHub doesn't assign it (the owner can't push there),
  the task stays although the issue isn't theirs.
- **What is sent is written down first.** If GitHub's answer is lost, the next try or check looks for an issue by the
  owner with that title and text, opened since, and links it instead of opening another. After an hour it's given up.

## Consequences
- The issue doesn't follow later changes to the task's notes and subtasks.
- When the answer is lost and the title or text is changed at GitHub before the next check, the issue isn't
  recognised: it comes in as a second task.
- The text of an issue waiting for its answer is in the server's log database, encrypted with `NOT_DB_KEY`.
