# 0046 — GitHub is also set up from the apps

Status: accepted (2026-12-25). Replaces "settings are in the web pages only" of [0038](0038-github-app.md); the rest
of it stands.

## Context
Connecting GitHub and choosing repositories needed the web pages, signed in there with a pairing code. On a phone that
already syncs, that is a second sign-in only to change a switch.

## Decision
- **Settings → GitHub on Android** connects, shows the last check, chooses repositories and disconnects, over the sync API
  (`/v1/github/…`). It's there once the phone is paired. The web page stays, and does the same.
- **The app's keys stay in the server's environment.** Registering the app is still done by hand.
- **Signing in happens in the phone's browser**, which GitHub needs and which isn't signed in to the server. So a
  sign-in an app started is accepted from any browser that brings back its `state`: a random value that only a paired
  device can ask for, that works once, for ten minutes, and not after that device is removed.
- **A sign-in started in the web pages still needs that browser's session**, and a code nobody asked for is still
  not used.
- **That browser is only told how it went**, not whose account it is.
- **Any paired device can do this**, as any can already pair others. AI agents can't: their tokens don't open the sync API.

## Consequences
- Whoever gets hold of an app's sign-in link within ten minutes, before it's used, could connect their own GitHub account.
  The page would show that account.
- The app looks again when it comes back to the front; there is no link from the browser back into it.
- The Mac app doesn't have the page yet; the core and its bindings do.
