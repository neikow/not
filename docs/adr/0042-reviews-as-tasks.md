# 0042 — Reviews asked of you as tasks

Status: accepted (2026-12-24). Builds on [0039](0039-tasks-linked-to-github-issues.md).

## Context
A pull request waiting for the owner's review is something to do, like an issue assigned to them (#113).

## Decision
- **It's a linked task like an issue's**: same tags, mark, Unlink and rules. GitHub numbers issues and pull requests
  together, so the link's key is the same; its address (`/pull/`) tells them apart.
- **Only when the owner is asked by name**, not through a team, and not while it's a draft.
- **Done when nobody waits for it anymore**: reviewed, withdrawn, merged, closed or a draft again. Asked again, the
  same task reopens. Unlike an unassigned issue, it doesn't go to the trash.
- **It says "Done when you review on GitHub"**, then "Done on GitHub", as it isn't always a review that ended it. The
  words come from the core.
- **Choosing every open issue of a repository doesn't bring in its pull requests.**
- **One search finds them, then each is read.** The search covers all repositories at once but may be behind, so only
  the pull request itself decides. A webhook's check runs once more a minute later, for what the search missed.

## Consequences
- A search that is more than a minute behind delays a new review until the next check, 15 minutes at most.
- A check costs one search, and one more request per waiting review.
- An app from before this says "Closes on GitHub" on a review.
