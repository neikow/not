# 0038 — The server is a GitHub App its owner registers

Status: accepted (2026-12-24). Builds on [0009](0009-server-replica-for-web-and-sharing.md) and
[0016](0016-encryption-at-rest-not-end-to-end.md).
Settings are no longer in the web pages only: [0046](0046-github-settings-in-the-apps.md).

## Context
Issues and review requests should come in as tasks (#110). Something has to hold GitHub's keys, hear about
changes, and know whose issues to bring in. One app shared by every server would need its secrets in each of
them, or a service in between run by the developer.

## Decision
- **Each owner registers their own app**, by hand, and gives the server its keys in the environment. GitHub's
  manifest flow would save some copying, but adds a second way to set up, with keys that only the database holds.
- **Everything is asked as the owner**, with a user access token. The app's private key isn't needed, so the
  server never has it: with it, one could act wherever the app is installed.
- **Tokens stay in the server's database**, encrypted when `NOT_DB_KEY` is set, and never sync to devices. They
  are renewed one at a time, as a refresh token works once. When GitHub refuses it, the page asks to sign
  in again, and what was chosen stays.
- **A webhook only says "look again".** Once its signature is checked, nothing in it is read: the server asks GitHub
  what's true now. The same check runs at start and every 15 minutes, as GitHub doesn't resend failed
  deliveries. So lost, repeated and late deliveries need no handling of their own.
- **Only a sign-in started from the server's own page is accepted.** After installing the app, GitHub also sends a
  code, but one the browser didn't ask for; accepting those would let a link connect the server to someone else's
  account. So installing ends on the page with a Connect button.
- **Settings are in the web pages only**, where the browser already is for GitHub's part.
- **`reqwest` is the HTTP client**, with the same TLS as the apps' sync (rustls, ring, Mozilla's roots). It was already in
  the workspace, through not-core.

## Consequences
- The server must be reachable by GitHub over HTTPS, at `NOT_PUBLIC_URL`. Without webhooks, changes take up to 15
  minutes.
- Every delivery reads all repositories again, not only the one that changed. Deliveries within two seconds share a check.
- Without `NOT_DB_KEY`, whoever reads the server's files gets the GitHub sign-in.
- One GitHub account per server.
- If the server stops between GitHub renewing a token and the server saving it, the owner has to sign in again.
