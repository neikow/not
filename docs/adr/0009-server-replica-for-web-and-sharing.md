# 0009 — The server keeps a replica for the web companion and shared lists

Status: accepted (2026-11-11). Amends [0003](0003-server-as-relay.md).

## Context
The light web companion and shared lists ("send my partner the groceries list") need something
that can read the workspace and write to it from a browser. A guest has no app, no pairing and must
only ever see the one list shared with them.

## Decision
- **The server embeds `not-core` and keeps its own replica** (`<NOT_DB>-replica`), fed from the
  update log it already stores. Before each web request it applies whatever is new; edits made on a
  page are exported like a device's push and appended to the log as pusher `web`, then the devices
  are poked. Sync itself is unchanged: devices still see opaque updates.
- **The owner signs a browser in with a pairing code.** The browser becomes a device (cookie holds
  its token), shows in Devices and is revoked the same way. No password or env secret.
- **Shared lists are capability URLs** (`/s/<token>`), stored in the server DB with the list id and
  whether visitors can edit. The sharer picks read-only or edit per link; editing means ticking off
  and adding tasks (no delete or rename, and `#list` in a guest's text can't move a task out). Apps
  create and revoke links through `/v1/shares`.
- Pages are plain server-rendered HTML forms. Scripts only report the browser's UTC offset so
  "tomorrow" means the visitor's tomorrow, and keep shared lists live: the page opens
  `/s/<token>/live`, a WebSocket that re-renders the list on every poke and sends its title and
  rows when they change (closing with 4404 once the link is revoked or the list deleted). Ticks and
  adds then post in the background. Without scripts the forms still work.
- The owner's pages work the same way (amended 2026-12-22): `web/app.js` posts ticks, adds and undo
  in the background and swaps the parts marked `data-live` for those of the page that comes back, so
  there's no second way of rendering anything. A form with unsaved edits is never swapped. Their look
  follows the Android app's (ADR 0023), with the font, stylesheet and script built into the binary.

## Consequences
- The server holds a readable copy of the data. End-to-end encryption (0003's open door) would now
  mean dropping the web companion and sharing, or moving them to the client.
- Losing the replica costs nothing: it is rebuilt from the log on the next request.
- Share tokens are kept in the clear so apps can show a link again; they grant access to one list.
