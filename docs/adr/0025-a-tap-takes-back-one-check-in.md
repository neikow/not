# 0025 — A tap past the goal takes back one check-in

Status: accepted (2026-12-22)

## Context
A tap on a daily habit added a check-in until the goal was met, and the next one cleared the day.
Counting habits invite repeated taps, so one too many turned 8 glasses into 0 (issue #61).

## Decision
- With the goal met, `Store::toggle_habit` takes one check-in back; the tap after that adds it again.
- Weekly and monthly habits do the same with the day's check-ins, usually one.

## Consequences
- With a goal of 1 nothing changes: a tap checks in, the next one takes it back.
- Emptying a day takes as many taps on minus (or swipes) as it has check-ins.
- It holds everywhere the core is used: Android and its widget, the Mac app, the web pages.
