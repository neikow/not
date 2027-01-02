# 0050 — The calendar feed's times have a time zone

Status: accepted (2027-01-02). Changes [0043](0043-calendar-feed.md).

## Context
The feed's times had no time zone. Some calendar apps take such a feed for UTC and show every timed task off by the
user's offset (#160). The server only knows a browser's current offset, which can't follow daylight saving time, and
calendar apps read the feed without cookies.

## Decision
- **Every page of the web companion reports the browser's IANA time zone** in a cookie. The server keeps it with the
  calendar's link when the owner makes one or opens the Calendar page, which says which zone it is.
- **Timed events are in that zone** (`TZID`, with its `VTIMEZONE`, and `X-WR-TIMEZONE`). All-day events have none.
- **The zone database is bundled in the server** (`jiff`), so the image and the apps need none.

## Consequences
- A link made before has no zone until the Calendar page is opened.
- 9:00 no longer follows the user to another zone: it does once they open the Calendar page there.
- Whoever has the link can read the zone.
