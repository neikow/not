# 0021 — Finishing a workout

Status: accepted (2026-12-20)

## Context
A session had no end: after the last exercise you went back to the list, and the rest countdown
kept running. Issue #1 asks for a well done when the last exercise is ticked off, a few exercises
to pick for one more, and a choice between ending and going on.

## Decision
- Ticking off the session's last open exercise (directly, or through its last set) brings up a
  full screen: "Workout done", how many exercises and working sets, then **One more?** and two
  buttons, **Keep going** and **End workout**. Nothing is stored about it: "done" stays what
  the exercises' ticks say.
- **End workout** stops the rest countdown and closes the session. **Keep going**, or Back,
  returns to it as it is.
- The exercises offered come from the core (`Store::exercise_suggestions`): those done most
  often in earlier sessions together with this session's exercises, ties to the most recent,
  then the ones used lately. Names linked to the same catalogue exercise count as one, and
  nothing already in the session is offered.
- Picking one adds it, with its sets field ready. That exercise is then the last: ticking it
  off doesn't bring the screen up again for that session. This is remembered per device
  (`ScreenMemory.oneMoreIn`), not synced.

## Consequences
- No new data in the workspace doc; the Mac can call the same core function for its own screen.
- Once one more was picked, the session is ended with Back, as before.
