# 0026 — Tabs at the side when the phone lies on its side

Status: accepted (2026-12-22)

## Context
In landscape the floating tab bar, the + and the list's button covered a good part of the few rows
that fit, and rows stretched over the whole width (issue #56).

## Decision
- In a window wider than tall and under 480 dp high, the tabs and the + are a column at the left.
- What floats above the tab bar elsewhere (Process, Move to today) sits beside the title there.
- Pages are at most 720 dp wide, centred, in any window.

## Consequences
- The rail stays while typing, so the page doesn't change width when the keyboard opens.
- Tablets and upright split screens keep the bar at the bottom.
