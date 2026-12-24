# 0044 — Public repositories without the app

Status: accepted (2026-12-24). Builds on [0039](0039-tasks-linked-to-github-issues.md) and
[0042](0042-reviews-as-tasks.md).

## Context
The owner is also assigned issues and asked for reviews in public repositories of others, where they can't install the
app (#115). By GitHub's documentation, the app's token
[only reaches accounts where it's installed](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/authenticating-with-a-github-app-on-behalf-of-a-user).

## Decision
- **They are read without signing in**, which works for anything public whatever the token may do. Two searches, by the
  owner's login, find the open issues assigned to them and the reviews asked of them.
- **An issue is read itself when the search shows it new or changed** (`updated_at`), as the search may be behind and
  doesn't tell everything; what was read is kept in memory. So is a linked one the search no longer finds: closed,
  unassigned and reviewed differ.
- **Only every 15 minutes**, not with webhooks, as those don't tell of these repositories.
- **It can fail alone**: when GitHub stops answering, the repositories with the app still follow.
- **A repository is known by GitHub's id**, so an issue is one task whether the app is there or not, also when it's
  installed later.
- **These repositories aren't on the GitHub page**: "All open issues" stays for those with the app.

## Consequences
- GitHub allows [60 such requests an hour](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)
  for each internet address. A new issue takes one, a review two, a new repository one more. Someone with many gets
  them over a few hours, also after the server restarts.
- After uninstalling the app from a public repository, its tasks still follow GitHub.
- When the owner renames their GitHub account, these stop coming in until they sign in again.
