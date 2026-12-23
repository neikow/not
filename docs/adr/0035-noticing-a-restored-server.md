# 0035 — Devices notice a server restored from an older copy

Status: accepted (2026-12-23). Builds on [0003](0003-server-as-relay.md) and [0006](0006-device-pairing.md).

## Context
Put the server's files back from yesterday's copy, and paired devices still hold a pull cursor and a version
vector from today. New updates get seqs the devices have already passed, so they are skipped without an
error; what the log lost isn't sent again; and a new device can't apply updates that build on it.

An id stored in the log doesn't help by itself: it is restored along with the rest. Nor does comparing the cursor with
the log's head: another device may have taken the head past it by then.

## Decision
- **Each start of the server is a run**: a row in `log_run` with a random id and the log's head at that moment.
  A run's updates end where the next run starts. The server is stopped while its files are put back, so whatever
  is appended after a restore belongs to a run no device has seen.
- **Devices remember a position**, the run and head in the server's last answer (`log` on push and pull), and send
  it with every push and pull. If the server doesn't know that run, or the run ended before that seq, the log
  lost something the device saw. This holds however far the log has grown since, and for each device by itself.
- **The server then answers `reset`** and, for a push, appends nothing: the update may build on lost history. The device
  forgets its cursor, the server's version vector and which images were uploaded, as pairing again does, then pushes
  everything and pulls from the start, in the same sync.
- **Forgetting is one transaction, and counted.** Two sync rounds can overlap on one store, so an answer to
  a request from before it still delivers its updates, but no longer says what the server has.
- **The web replica checks its position too.** If only the log was put back, it appends all it has, web edits included.
- **An update may come before the history it needs** within one pull: old apps can leave such rows in a restored log.
  The cursor still never passes an update that couldn't be applied.
- **All new fields are optional.** An older app or server on either side syncs as it did before.

## Consequences
- After a restore, each device ahead of it sends its whole history and images once. The log grows by that until it is compacted.
- Compaction, gaps in seqs and restarts aren't taken for a loss: only seqs are compared, and the last row keeps its own.
- What a restore also brings back is not fixed here: devices revoked since the copy are paired again, and those
  paired since have to pair again.
- Not noticed:
  - Apps from before this, and servers from before this.
  - A device's first sync with a server that has this, if a restore happened before it and the log has already grown
    past the device's cursor. Pairing again fixes it.
  - Files swapped, or a virtual machine rolled back, without starting the server again, once the log has grown past the
    device's position.
  - An image uploaded after the copy when nothing else the device saw came after it: images aren't in the log.
- One small row is kept per start, and per CLI command.
