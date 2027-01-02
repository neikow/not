# not — architecture

Personal, self-hosted replacement for TickTick (tasks, habits) and Samsung Notes (markdown notes).
Clients: native macOS app (Raycast extension planned), native Android app (+ widgets), light web companion.
Single user. Bundle/package prefix: `dev.lysen.not`
(debug builds: `dev.lysen.not.dev`, a separate app with its own data).

The product bet is **speed and system integration**: every action must feel instant, work offline,
and be reachable without opening the app (hotkey panel, Raycast, widgets, notifications).

## Principles

1. **Local-first.** Every client holds the full dataset locally. UI reads and writes local state only;
   the network is never on the interaction path.
2. **CRDT everywhere.** All user data lives in [Loro](https://loro.dev) documents. Merges are automatic
   and deterministic; there is no conflict UI and no server-side merge logic.
3. **One core, native shells.** Domain logic, storage, sync, parsing and recurrence live in one Rust
   crate. UIs are fully native (SwiftUI, Jetpack Compose) and stay thin.
4. **Sync is a dumb relay.** The server stores and relays opaque CRDT update blobs, and devices never
   depend on it understanding them. Beside the log it keeps a readable replica of the workspace
   ([ADR 0009](adr/0009-server-replica-for-web-and-sharing.md)), only for the web pages, shared lists, AI
   agents and log compaction. So the server can read your data: end-to-end encryption would mean
   dropping or reworking those ([ADR 0016](adr/0016-encryption-at-rest-not-end-to-end.md)).

## Components

```
crates/
  not-core       Rust: Loro docs, SQLite read model, commands, quick-add parser, rrule, sync client
  not-protocol   Rust: wire types shared by core and server
  not-server     Rust (axum): sync relay, device auth, web pages, shared lists and MCP from its replica
  not-ffi        uniffi bindings → Swift / Kotlin (`NotStore`, `StoreObserver` callback)
  uniffi-bindgen bindings generator used by scripts/
apple/           SwiftUI macOS app (xcodegen `project.yml`) + `NotCore` SwiftPM wrapper
android/         Compose app, with Glance widgets, Quick Settings tile and share target
scripts/         build-apple.sh (xcframework + Swift bindings), build-android.sh (cargo-ndk + Kotlin bindings)
```

```
           ┌────────────── Docker host ──────────────┐
           │ not-server ─┬ SQLite: updates log       │
           │             └ replica (not-core)        │
           │   ├ /v1: push, pull, ws (from the log)  │
           │   └ web pages, /s, /mcp (from replica)  │
           └───────────────────▲─────────────────────┘
                               │ HTTPS + WebSocket pokes
        ┌──────────────────────┼──────────────────────┐
   macOS app              Android app            browser, AI agent
   not-core (Swift)       not-core (Kotlin)      no core, no local data
   ├ menu bar extra       ├ Glance widgets
   ├ notifications        ├ QS tile, share target
   └ Services, not://     └ notification actions
```

Planned, not built: a global hotkey panel and a Raycast extension on the Mac, instant push on Android
through ntfy (see the [roadmap](#roadmap)).

## Data model

All data lives in Loro documents. Two kinds of doc:

**`workspace`** — one per user, holds everything small and structural.

| Container | Type | Contents |
|---|---|---|
| `tasks` | `LoroTree` | Nodes are tasks; subtasks are children. Since [ADR 0014](adr/0014-tags-and-smart-lists.md) there are no lists: tasks carry `#tags` (mergeable `tags` map) and the user's smart lists are saved filters in the root map `views`, with per-view manual order in `view_order`. The order of the lists themselves is in `view_places`, and hidden ones in `views_hidden` ([ADR 0041](adr/0041-order-and-hide-lists.md)). Built-in views Inbox (untagged), Today, Upcoming, Someday, All tasks. Meta: `kind`, `title`, `notes` (mergeable `LoroText`), `completed_at`, `deleted_at`, `due` (the start date), `due_time`, `deadline`, `someday`, `priority`, `repeat` (RRULE subset; `BYMONTHDAY` only for days a shorter month cuts, [ADR 0036](adr/0036-the-day-a-monthly-repeat-means.md)), `tags`, `occurrence_of` (on a repeating task's logged copy, [ADR 0020](adr/0020-repeating-tasks-with-subtasks.md)), `link`, `link_repo` and `link_url` (the GitHub issue or review it follows, [ADR 0039](adr/0039-tasks-linked-to-github-issues.md)), `repo` (GitHub's id of the repository a task without a link is in, [ADR 0048](adr/0048-repositories-in-lists-and-quick-add.md)), `issue_wanted` (the issue quick add asked for and the server is to open: `{repo, title, private}`) or `issue_refused` (why it opened none), `link_tag` (the tag it was given for that, `issue` or `pr`, [ADR 0047](adr/0047-issue-and-pr-tags.md)). Old list nodes are migrated on open. Deletes are soft (`deleted_at`) so undo restores the same nodes ([ADR 0007](adr/0007-soft-delete-and-undo.md)). |
| `links` | `LoroMap` | What became of each GitHub issue and review that came in: `github:<repository id>/<number>` → `kept`, `away` (trashed as no longer wanted) or `released` (GitHub disconnected), and its task's id. Outlives the task, so an unlinked or deleted issue doesn't come in again. |
| `repos` | `LoroMap` | The GitHub repositories a list can show (`@owner/repo`): GitHub's id → `{name, private, installed}`. Only the server writes it, at each check ([ADR 0048](adr/0048-repositories-in-lists-and-quick-add.md)). |
| `notes` | `LoroTree` | Folders (nesting) and notes. Note meta: `body` (mergeable `LoroText`, markdown), `pinned`, `created_at`, `updated_at`, `deleted_at`; folder meta: `title`, `order` (`"manual"` keeps notes in dragged order, by fractional index; absent sorts by latest edit — the first drag switches a folder to manual, starting from the order shown). Title and preview are derived from the body ([ADR 0008](adr/0008-notes-in-the-workspace-doc.md)). |
| `habits` | `LoroTree` | Flat; the tree only gives habits a mergeable order. Meta: `title`, `goal` (check-ins per period, or minutes per day for timed habits), `period`, `days` (weekday bit mask, bit 0 = Monday), `deleted_at`. Timed habits ([ADR 0015](adr/0015-timed-habits.md)) also have `aim` (`on` = at least, `off` = at most off), `usual`, `nudge` and a `switches` map (switch id → Unix millis, negative for off). Any habit can have `remind_at` (minutes after midnight) and `holds` (first day on hold → day taken up again, or empty; [ADR 0031](adr/0031-habits-on-hold-and-their-reminders.md)). |
| `workouts` | `LoroTree` | Sessions are roots (meta: `date` `YYYY-MM-DD`, optional `title`, `created_at`, `deleted_at`); their children are exercises (meta: `name`, `sets`, `deleted_at`). `sets` is the shorthand as typed, one line per group (`24kg x 10 x 3`, `E 18kg x 10`, `24.8kg x (10 x 2 + 8)`), parsed by `workouts::parse_sets` for display and stats, so nothing typed is lost. Exercises match across sessions by name, ignoring case and spacing, for the "last time" hint, history and the "one more" suggestions once a session is done ([ADR 0021](adr/0021-finishing-a-workout.md)). |
| `workout_pins` | `LoroMap` | Pinned workouts, at most three: title key → mergeable map (`title`, `icon`, `position`, `deleted_at`). A pin starts a copy of the latest session with that title ([ADR 0022](adr/0022-pinned-workouts.md)). |
| `exercise_links` | `LoroMap` | The user's exercise name key → id in the bundled exercise catalogue (wger's database, `crates/not-core/data/exercises.json`, refreshed by `scripts/fetch-exercises.sh`; CC-BY-SA/CC0, credited in the apps). `""` unlinks. Without an entry a name links when it matches a catalogue name or alias, ignoring case and accents. Names linked to one exercise share history and the "last time" hint; links also give muscles for weekly sets per muscle. |
| `habit_log` | `LoroMap` of `LoroCounter` | Key `habitId:YYYY-MM-DD` (local calendar date from the app, never a timestamp). Counters sum concurrent check-ins; streaks are computed from the read model. A tap adds one up to the goal, then takes one back ([ADR 0025](adr/0025-a-tap-takes-back-one-check-in.md)). |
| `completions` | `LoroMap` (planned) | Recurring-task history keyed `taskId:occurrenceDate`, so completing the same occurrence twice offline is idempotent. |

**`note:<id>`** — per-note docs are deferred: bodies live in the workspace doc for now
([ADR 0008](adr/0008-notes-in-the-workspace-doc.md)).

Moves (task between lists, subtask re-parenting, folder reorganisation) are tree moves: concurrent moves
never duplicate or orphan a node and never create cycles.

## Local storage and the read model

Each client keeps one SQLite file containing:

- **Doc storage** — Loro snapshot + appended update blobs per doc, compacted periodically.
- **Read model** — plain tables (`task`, `note`, `folder`, `habit`, `workout`, …) projected from the docs.
  UI queries and widgets read only these tables.
- **Sync state** — pull cursor, the last position seen in the server's log ([ADR 0035](adr/0035-noticing-a-restored-server.md)),
  per-doc version vector the server is known to have, and this device's
  credentials (server URL, device id, token; see [ADR 0006](adr/0006-device-pairing.md)).

The read model is a disposable cache: it can always be rebuilt from the docs. `Store::outline(list)` shapes
it for display (open tasks with their subtrees, then completed ones, latest first) so both apps, the
widget and the menu bar panel share one implementation.

A backup file is the workspace's Loro snapshot plus the pictures its notes point at; restoring merges
it in like a sync ([ADR 0037](adr/0037-pictures-in-backups.md)).

Undo/redo is a per-session `UndoManager` in the core covering this device's own changes only.
`Store::edits` counts those changes, so an "Undo" offered for one goes away once another is made
([ADR 0024](adr/0024-undo-only-its-own-change.md)).

Write path:

```
UI action → core command → Loro transaction commit
          → Loro events → dirty node ids → read-model upsert/delete → UI observers
          → update blob appended to doc storage → pushed on next sync
```

Every step is local; target latency for an action is single-digit milliseconds.

### Peer ids

Loro peer ids are random per session (Loro's default). Two processes on one device therefore never share
a peer id. Only one process per device writes to the SQLite file; other processes (Raycast, macOS
extensions) read the read model and send writes to the app over IPC.

## Sync protocol

The server is an append-only log of opaque updates with a global sequence number. Every endpoint but
`/pair` needs `Authorization: Bearer <device token>`, which also tells the server who is calling. An AI
agent's token gets 403 on all of them: it only opens `/mcp` ([below](#ai-agents-mcp)).

| Endpoint | Purpose |
|---|---|
| `POST /v1/push` | Client sends `{updates: [{doc, data}]}`. Server appends each, returns last `seq`, pokes WebSocket listeners. |
| `GET /v1/pull?since=<seq>` | Returns other devices' updates with `seq > since`, paged. Client imports them; importing a known update is a no-op. |
| `GET /v1/ws` | Server sends `{"seq": n}` after every push so clients pull immediately. |
| `POST /v1/pair` | No token. Trades a one-time pairing code and a device name for a device token. |
| `POST /v1/pairings` | Mints a pairing code for another device. |
| `POST /v1/agents` | Makes a token for an AI agent, `{name}` ([ADR 0034](adr/0034-mcp-server.md)). |
| `GET /v1/devices`, `DELETE /v1/devices/{id}` | List paired devices and agents (`agent: true`); revoke one. |

Client sync loop (`LiveSync` in `not-core`): push (export updates since the server-known version vector)
→ pull (import since cursor) → advance cursor. Triggered by local commits (150 ms debounce), WebSocket
pokes, app foreground (`sync_now`), and every 60 s as a safety net. Failures back off from 1 s to 30 s;
a 401 (device revoked) pauses sync until the user pairs again. The server sends its head on WebSocket
connect, so a reconnect always catches up. With each local change, on coming to the foreground and after 30 s of quiet,
the client pings the WebSocket, and reconnects when nothing comes back within 5 s: a phone can hold a dead one without
hearing of it. Pairing (again) resets the cursor and server version vector,
so a new or reset server receives the full history.

Restored servers: each start of the server is a *run*, with a random id and the log's head at that moment.
Push and pull answers carry the log's position (`log: {run, seq}`), and devices send the last one they saw
(`log` in a push; `run` and `seen` in a pull's query). If that run isn't in the log, or ended before that seq,
the files were put back from an older copy: the server answers `reset: true` and appends nothing, and the
device starts over as after pairing. The fields are optional, so older apps and servers sync as before
([ADR 0035](adr/0035-noticing-a-restored-server.md)).

Client transport: `reqwest` + `tokio-tungstenite` over rustls with the ring provider and Mozilla's root
store (`webpki-roots`). No platform verifier means no JNI setup on Android and no aws-lc cross-compile;
the trade-off is that the server needs a publicly trusted certificate (Tailscale/Caddy/Let's Encrypt are
fine; a private CA is not, yet).

Compaction: past 2000 workspace rows, a push sets off a background compaction on the server. The rows
up to what its replica has merged become one Loro snapshot row that keeps the last row's seq; devices
behind it import the snapshot (a merge, like any update) and devices past it never see it, so the
protocol is unchanged. `not-server compact` runs it on demand, also beside a running server: it folds the
log rows themselves, as commands never open the replica (the server has it in memory). No row is replaced
by a snapshot that lacks one of its changes ([ADR 0016](adr/0016-encryption-at-rest-not-end-to-end.md)).

Encoding: JSON with base64 payloads for now (easy to debug, web-friendly); can move to a binary framing
without changing the model.

## Server

- One container: `not-server` binary + SQLite volume. Litestream optional for continuous backup.
- At rest, the log and the replica are encrypted with SQLCipher when `NOT_DB_KEY` is set; the apps'
  databases stay plain SQLite ([ADR 0016](adr/0016-encryption-at-rest-not-end-to-end.md)). Encrypting a
  plain log is safe to interrupt: the encrypted copy (`not.encrypting`) replaces it in one rename.
- Single user. The only secrets in the environment are `NOT_DB_KEY` and the owner's GitHub App. Devices pair with one-time codes and get revocable
  per-device tokens (stored hashed). The first code comes from the CLI on the host
  (`not-server pair`); paired devices mint more. See [ADR 0006](adr/0006-device-pairing.md).
- CLI: `not-server [serve]`, `pair [public URL]` (prints a QR code when the URL is known),
  `mcp [public URL [name]]` (a token for an AI agent),
  `devices`, `revoke <id>`, `compact`.
- Runs behind the user's reverse proxy or Tailscale; TLS is terminated there.

## Reminders and notifications

Reminders are scheduled **on each device** from synced data, never pushed by the server, so they fire
offline and on time. Completing a task anywhere cancels its reminder everywhere on the next sync.

- macOS: `UNUserNotificationCenter` with Complete / Snooze actions. The app keeps running after its
  window closes (menu bar extra, live sync over the WebSocket); `not://` links are handled without
  opening the window.
- Android (sideloaded, no Play policy limits): `AlarmManager` exact alarms (`USE_EXACT_ALARM`), WorkManager
  for periodic sync, optional UnifiedPush via self-hosted ntfy for instant wake-ups.

## Background sync on Android

Live sync runs whenever the process is up (the `Application` opens the store and starts it, for the
activity, widgets and workers alike). `SyncWorker` (WorkManager, network-constrained) covers the rest:
every 15 minutes, so widgets stay fresh, and right after edits made from a widget or quick add, so they
reach the server even if the app is never opened. It calls the FFI's one-shot `sync()`; a pull cursor
never moves backwards, so a worker and live sync running at once are harmless.

## System integration

| macOS | Android |
|---|---|
| Menu bar extra ✅ (quick add, open tasks of a chosen list); global hotkey → quick-add panel (planned) | Widgets ✅: tasks, up next, habits, timed habit, notes, one note; each with a setup screen (content and look, live preview) and layouts by size |
| Raycast extension over a local unix socket (add, search, today, check habit, new note) | Quick Settings tile ✅ and app-icon shortcut ✅ → quick-add dialog |
| Local notifications with actions | Share target ✅ → task or note (text, links, pictures) |
| `not://` URL scheme ✅; App Intents (Shortcuts), Core Spotlight indexing (planned) | Notification actions ✅, app shortcuts ✅, live notification for timed habits ✅ |
| Later (needs paid Apple Developer account): WidgetKit widgets, share extension, notarized builds | |

## Web companion

Plain HTML pages rendered by the server from its replica (ADR 0009); online only. Tasks can be added
(quick add), ticked and searched (with everything else), and each has a page to edit all of it, with its subtasks and a
delete that can be undone. Saving writes only the fields edited on that page, so what another device
changed meanwhile stays; notes changed in both places are shown before anything is replaced. Notes
can be written, moved between folders, pinned and deleted with undo (`web/note.rs`); a note edited on
another device meanwhile is merged when the edits are in different places (`merge_bodies`), otherwise
the page shows the other version first. Folders and images are made in the apps. Habits are
made, edited, checked in and deleted (`web/habit.rs`); timed ones are switched, now or as of a while ago,
by the visitor's clock. A switch says which way it goes, so a stale page can't flip one back. Smart
lists are made and edited by picking what they show (any or all of some tags, a date…) or typing a filter
(`web/smart.rs`, `picks.rs`), and
deleted with undo. Workouts are started (empty, from a pin, or like an earlier one) and their sets logged,
ticked and edited as text (`web/workout.rs`); the rest timer, muscle statistics and exercise catalogue are
only in the apps. Guests of a shared list never reach these pages. `web/ui.rs` holds the frame, icons and assets; a small script makes ticks and adds quick, and
everything works without it.

## Calendar feed

`GET /calendar/<token>.ics` lists the open tasks with a date as iCalendar events, for calendar apps to subscribe to
([ADR 0043](adr/0043-calendar-feed.md)), in the owner's time zone
([ADR 0050](adr/0050-calendar-times-have-a-zone.md)). The link is made on the web page `/calendar` (`web/calendar.rs`) and kept in
the server's log database. `Store::calendar` (`crates/not-core/src/calendar.rs`) writes the events.

## AI agents (MCP)

`POST /mcp` gives an agent tools to read and change tasks, notes and workouts, through the replica like the
web pages ([ADR 0034](adr/0034-mcp-server.md)). `crates/not-server/src/mcp.rs` is the protocol (stateless, no
SDK) and `mcp/tools.rs` the tools. An agent signs in with a token made in
the apps (Settings → Sync → Add an AI agent) or by `not-server mcp`. It's a row of the `device` table marked
`agent`, and is let in at `/mcp` only: not to the sync API, nor as a browser's session. Devices' tokens work at
`/mcp` too, as agents added with 0.6.1 are stored as devices; those keep full access until revoked and added again.

## GitHub

The server can act as a GitHub App its owner registers by hand ([ADR 0038](adr/0038-github-app.md), set up as in
[github-app.md](github-app.md)). `crates/not-server/src/github.rs` signs in as the owner (OAuth with PKCE), keeps the
access token renewed, and reads the repositories the app is installed on; `web/github.rs` is its page, and
`github/settings.rs` the same for the apps ([ADR 0046](adr/0046-github-settings-in-the-apps.md)). `POST
/github/webhook` checks GitHub's signature and only sets off a check, which also runs at start and every 15 minutes.
A check reads the open issues assigned to the owner, those of the chosen repositories and the reviews asked of the
owner ([ADR 0042](adr/0042-reviews-as-tasks.md)), also in public repositories without the app
([ADR 0044](adr/0044-public-repositories-without-the-app.md)) and, with the owner's personal access token, private ones
(`github/token.rs`, [ADR 0049](adr/0049-a-token-for-other-private-repositories.md)), and hands them to
`Store::follow_github` (`crates/not-core/src/links.rs`), which adds, renames, completes, reopens and trashes their tasks
([ADR 0039](adr/0039-tasks-linked-to-github-issues.md)). It also runs, without asking GitHub, when a device syncs.
The account, tokens and chosen repositories are in the server's log database (`github_account`, `github_repo`, `github_token`), never
in the synced doc; the repositories' names are, for lists of one (`Store::follow_repos`, `repos.rs`,
[ADR 0048](adr/0048-repositories-in-lists-and-quick-add.md)). An issue is opened from a task by `POST
/v1/github/issues` (`github/create.rs`, [ADR 0045](adr/0045-issues-from-tasks.md)); what was sent waits in
`github_sent` until GitHub's answer is known. One asked for in quick add comes as `issue_wanted` on the task
(`wanted.rs`), and the server opens it when it hears of it (`open_wanted`).

## Roadmap

| Phase | Scope |
|---|---|
| P0–P0.5 ✅ | Core, relay server, live sync, uniffi, Mac + Android apps; Inbox, device pairing, revocation |
| P1 ✅ | Quick add (English + French), start dates and deadlines, repeats, Today / Upcoming / Someday, tags and smart lists (ADR 0014), reminders, Android widgets and Quick Settings tile, Mac menu bar extra, undo, `done` views (ADR 0018), trash, share target, first run, import from Todoist and TickTick (ADR 0019) |
| P2 ✅ | Notes: folders, pinning, search (over everything, [ADR 0032](adr/0032-one-search.md)), live-styled markdown, checklists, pictures, links that open ([ADR 0027](adr/0027-links-in-notes.md)) |
| P3 ✅ | Habits: check-ins, goals per day / week / month, streaks, history that can be corrected a year back ([ADR 0028](adr/0028-correcting-past-check-ins.md)); timed habits (ADR 0015) with widget, live notification and reminders |
| P4 ✅ | Workouts; web companion and shared lists (ADR 0009); log compaction and encryption at rest (ADR 0016); signed APK releases for Obtainium; Mac app build on demand |
| Next | Mac global hotkey panel, Raycast extension, Shortcuts / Spotlight, end-to-end encryption (ADR 0016), instant push on Android (ntfy) |

## Decision records

See [`adr/`](adr/).
