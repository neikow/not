# 0049 — A token for private repositories without the app

Status: accepted (2026-12-25). Builds on [0039](0039-tasks-linked-to-github-issues.md),
[0042](0042-reviews-as-tasks.md) and [0044](0044-public-repositories-without-the-app.md).

## Context
Private repositories where the owner can't install the app, such as an organization's, stay out of reach (#116). A
[personal access token](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens)
reads them. A fine-grained one can be limited to reading issues and pull requests in chosen repositories, but covers one
owner, and the organization can require approval or not allow it. A classic one needs the `repo` scope, which also
[writes code](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/scopes-for-oauth-apps).

## Decision
- **One optional token, beside the app**, not instead of it: GitHub has to be connected, and the token has to be the same
  account's.
- **It only reads**: the issues assigned to the owner and the reviews asked of them, as in public repositories
  without the app. "All open issues" and opening issues stay for repositories with the app, so that the narrowest
  token is enough.
- **Only private repositories without the app are read with it.** The others are followed as before.
- **The fine-grained one is suggested first**, with a link that fills in GitHub's form. What a token can reach is said
  by its kind; GitHub doesn't list a fine-grained one's repositories to the server.
- **It's checked before it's kept**: that it's a personal access token, whose it is, and that a classic one has `repo`.
- **It stays in the server's database**, as the sign-in does, and is never sent back to an app or page. It's given,
  replaced and removed on the web page and in Settings → GitHub on Android.
- **When GitHub refuses it, that is said and the token is forgotten**; it's not known whether it expired or was deleted. Its
  tasks stay as they were. Other trouble is shown too, and the rest of GitHub still follows.

## Consequences
- Changes there take up to 15 minutes: no webhook tells of them.
- After removing the token, its tasks stay linked and no longer change, to unlink by hand. The token works until it's
  deleted at GitHub, which the server can't do.
- Whoever reads a server's files without `NOT_DB_KEY` gets the token.
- A fine-grained token that waits for the organization's approval is taken, but finds nothing until then.
- Repositories of a second organization need a classic token, or the app made
  [public](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/making-a-github-app-public-or-private)
  so that the organization can install it.
