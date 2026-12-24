# 0034 — The server lets AI agents in over MCP

Status: accepted (2026-12-23). Builds on [0009](0009-server-replica-for-web-and-sharing.md).

## Context
The owner wants to ask an AI agent (Claude Code, for one) about their tasks, notes and workouts, and have
it change them. Agents reach outside data through MCP servers: a set of tools behind one endpoint. A
local one on the Mac would need the app's database, which only the app may write to, or a replica of its
own that works on that Mac alone.

## Decision
- **`POST /mcp` on the sync server**, on the replica the web pages use. A tool's change is appended to
  the log as theirs are, so devices have it within seconds.
- **An agent is listed as a device.** Settings → Sync → Add an AI agent makes a token (`POST /v1/agents`) and shows, once,
  how to connect Claude Code; `not-server mcp` does the same on the host. Any device may, since any can
  already pair others. The agent shows in Devices and is revoked there. A server from before this answers
  404, and the app says to update it. No OAuth yet: clients that can't be given a header,
  such as connectors on claude.ai, can't connect.
- **An agent's token opens `/mcp` and nothing else** (since 2026-12-23; see the addendum).
- **Tools for tasks, notes and workouts**, with fields rather than quick-add text, so a title with "today" in it
  stays a title. A task's dates follow the same rules as the web's form. Habits, smart lists, folders,
  images and shares stay in the apps.
- **A plan is added in one call** (`add_tasks`, #109): up to 100 tasks, subtasks to any depth included, all or
  none, in one write. So a failure never leaves part of a list behind.
- **An agent can't lose data for good.** Deleting goes to the trash, and there is no tool to empty it.
  Notes are edited by replacing a passage that must still be there, so what was written elsewhere since the
  agent read it stays. Task notes and sets are replaced whole, and the answer carries the old ones.
- **The agent says what day it is** (`today`), as the apps do. Without it the server takes the date in UTC,
  and answers with the day it took.
- **Written by hand, without the MCP SDK.** Tools alone, one JSON answer per request and no sessions come
  to a small file. It speaks 2026-07-28, which is stateless, and answers the handshake of the two versions
  before it. Requests with an `Origin` are refused: no web page has business here.

## Consequences
- What an agent reads goes to whoever runs its model. That's the owner's choice, made by handing out a token.
- A token reads and changes all tasks, notes and workouts. There are no read-only ones.
- Guests of a shared list can write text that an agent will read. The server tells agents that such text is
  data, not instructions, but whether they listen is up to them.
- A new protocol version needs a change here.

## Addendum (2026-12-23): agents' tokens only open `/mcp`
In 0.6.1 an agent's token was a device's: it could sync everything, sign in to the web pages, revoke devices,
and make shares, pairing codes and more tokens, which outlived its own revocation (#96). Now:

- Tokens from `POST /v1/agents` and `not-server mcp` are marked in the `device` table (`agent`). Every `/v1`
  route that needs a token, the WebSocket included, answers them 403, and as a session cookie they count as signed out.
  Not 401, which tells an app that its device was revoked and must pair again.
- Devices' tokens still work at `/mcp`. Agents added with 0.6.1 are stored as devices and the server can't tell
  them apart, so **they keep full access until they are revoked and added again**. So does anything they
  made: look through the devices and shares too.
- Pairing with a code always makes a device. `not-server devices` and `GET /v1/devices` say which are agents.
- A server put back to 0.6.1 doesn't know the mark, and gives agents full access again.
