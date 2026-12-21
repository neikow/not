# 0023 — A soft, moulded look for the Android app

Status: accepted (2026-12-21)

## Context

The app was redrawn in Figma: a page that eases from slate to blue with a fine grain, and surfaces
that look moulded, lit from the top left. The flat colours and two typefaces no longer fit it.

## Decision

- Surfaces are `Clay` (`ui/Clay.kt`): a fill, a light edge and a dark edge. `Not.colors.clay` names
  them by purpose (card, floating, menu, raised, accent, soft, danger, well), for light and dark.
  Screens use `Modifier.clay(...)`, not a flat background; `well` is for what's pressed in.
- A screen paints `Modifier.page(colors)`. List rows stay see-through over it, and `SwipeRow` draws
  its action only where the row has moved away.
- DM Sans replaces Bricolage Grotesque and Inter.
- Screens open on their content: no counts or dates under the titles. The Inbox's Process button
  floats above the tab bar.
- In a workout, a finished exercise folds its sets away and keeps its notes; unticking it brings the
  sets back. Progress sits beside the title.

## Consequences

- Widgets can only show drawables, so their clay is a set of layered gradients
  (`drawable/widget_clay_*`, chosen by `WidgetClay`), with fixed light and dark ones for widgets that
  pin a theme. See-through widgets stay flat.
- The Mac app keeps its own look for now.
