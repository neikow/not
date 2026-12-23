# 0027 — Links in notes open

Status: accepted (2026-12-23)

## Context
An address in a note or in a task's notes was plain text, and the share sheet puts shared pages there
(issue #63).

## Decision
- The core finds links (`markdown::links`): `http://`, `https://` and `www.` addresses, and
  `[words](address)`. Nothing else is a link: no other schemes, nothing inside code.
- Android: a tap on a link opens it, holding it or tapping beside it edits. Mac: ⌘-click opens, a click edits.
- A task's notes are a plain field, so their links show under it; a task's row has a button for the first.
- The web pages open links in a new tab without saying where they were clicked.

## Consequences
- On Android the caret goes inside a link by holding it, or by moving there from beside it.
- An address right after a letter isn't found, and one with a space in it ends there.
