# 0041 — One order for all lists, and hidden ones

Status: accepted (2026-12-24)

## Context
Only smart lists could be reordered, and only on the Mac. Built-in lists always came first, and an unused list
always took up space (#117).

## Decision
- **One order for all lists**: built-in and smart lists mix freely, so they no longer have groups of their own on the
  Mac and Android.
- **Any list can be hidden**, all of them included. Hidden lists leave the places where lists are browsed: the Mac's
  sidebar and View menu, Android's lists sheet, the step to the next or previous list, and the web sidebar. They keep
  their tasks, place and settings, and still open from links and widgets.
- **Pickers and AI agents still offer hidden lists** (widget setup, the menu bar panel, sharing to not, quick add). For
  agents they are marked `hidden`.
- **An edit mode shows every list**, to move and to switch on or off. It opens from beside the lists, not from one, so
  it's there with all of them hidden.
- **⌘1 to ⌘4 open the first four lists shown**, whichever they are.
- **Both sync and can be undone.** Two root maps in the workspace doc: `view_places` (view id → number) and
  `views_hidden` (view id → `true`). `Store::views` returns every list in order with a `hidden` flag.
- **Without a place, a list comes after those that have one**: built-in ones, then smart lists by their old
  `position`. So nothing changes until the first move, which gives every list a place; a later one writes only the
  moved list's, between its neighbours, so moves on two devices both survive.

## Consequences
- An app from before this ignores both maps: it shows every list in the old order, and reordering smart lists there
  changes nothing in the newer ones once a list has been moved in them.
- When the list shown is gone, the apps go to Inbox, or the first list shown if Inbox is hidden.
- Android's lists sheet no longer folds smart lists past the fourth behind "Show all": hiding does that by choice.
