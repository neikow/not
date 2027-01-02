//! Time zones for the calendar's feed, from the bundled IANA database.

use jiff::Timestamp;
use jiff::tz::{Offset, TimeZone};
use not_core::CalendarZone;

/// How far ahead the clock changes are listed. The feed is read again long before they run out.
const YEARS_AHEAD: i64 = 10;

/// The database's spelling of a zone's name; `None` for one it doesn't have.
pub fn name(name: &str) -> Option<String> {
    let zone = TimeZone::get(name).ok().filter(|z| !z.is_unknown())?;
    zone.iana_name().map(str::to_owned)
}

/// The zone and every change of its clocks from 1970.
pub fn definition(name: &str, now_millis: i64) -> Option<CalendarZone> {
    let zone = TimeZone::get(name).ok()?;
    let end = now_millis / 1000 + YEARS_AHEAD * 366 * 86_400;
    let first = zone.to_offset_info(Timestamp::UNIX_EPOCH);
    let mut lines = vec!["BEGIN:VTIMEZONE".to_owned(), format!("TZID:{name}")];
    let mut observe = |daylight: bool, at: Timestamp, from: Offset, to: Offset, short: &str| {
        let kind = if daylight { "DAYLIGHT" } else { "STANDARD" };
        lines.extend([
            format!("BEGIN:{kind}"),
            // The time on the clock just before it changes.
            format!("DTSTART:{}", from.to_datetime(at).strftime("%Y%m%dT%H%M%S")),
            format!("TZOFFSETFROM:{}", offset(from)),
            format!("TZOFFSETTO:{}", offset(to)),
            format!("TZNAME:{short}"),
            format!("END:{kind}"),
        ]);
    };
    let mut from = first.offset();
    observe(
        first.dst().is_dst(),
        Timestamp::UNIX_EPOCH,
        from,
        from,
        first.abbreviation(),
    );
    let changes = zone.following(Timestamp::UNIX_EPOCH);
    for change in changes.take_while(|c| c.timestamp().as_second() <= end) {
        let to = change.offset();
        if to != from {
            observe(
                change.dst().is_dst(),
                change.timestamp(),
                from,
                to,
                change.abbreviation(),
            );
            from = to;
        }
    }
    lines.push("END:VTIMEZONE".to_owned());
    Some(CalendarZone {
        name: name.to_owned(),
        definition: lines,
    })
}

/// `+0100`, with seconds for the few offsets that have them.
fn offset(offset: Offset) -> String {
    let seconds = offset.seconds();
    let sign = if seconds < 0 { '-' } else { '+' };
    let s = seconds.unsigned_abs();
    let mut out = format!("{sign}{:02}{:02}", s / 3600, s / 60 % 60);
    if s % 60 != 0 {
        out.push_str(&format!("{:02}", s % 60));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-08 09:05:07 UTC.
    const NOW: i64 = 1_794_128_707_000;

    fn observance(zone: &CalendarZone, start: &str) -> Vec<String> {
        let at = zone.definition.iter().position(|l| l == start).unwrap();
        zone.definition[at - 1..at + 5].to_vec()
    }

    #[test]
    fn clock_changes_are_listed_years_ahead() {
        let paris = definition("Europe/Paris", NOW).unwrap();
        assert_eq!(
            observance(&paris, "DTSTART:20270328T020000"),
            [
                "BEGIN:DAYLIGHT",
                "DTSTART:20270328T020000",
                "TZOFFSETFROM:+0100",
                "TZOFFSETTO:+0200",
                "TZNAME:CEST",
                "END:DAYLIGHT",
            ]
        );
        assert_eq!(
            observance(&paris, "DTSTART:20361026T030000")[3],
            "TZOFFSETTO:+0100"
        );
        assert!(!paris.definition.iter().any(|l| l.starts_with("DTSTART:2040")));
    }

    #[test]
    fn a_zone_that_never_changes_has_one_offset() {
        let tokyo = definition("Asia/Tokyo", NOW).unwrap();
        assert_eq!(
            tokyo.definition[2..8],
            [
                "BEGIN:STANDARD",
                "DTSTART:19700101T090000",
                "TZOFFSETFROM:+0900",
                "TZOFFSETTO:+0900",
                "TZNAME:JST",
                "END:STANDARD",
            ]
        );
        assert_eq!(tokyo.definition.len(), 9);
    }

    #[test]
    fn only_zones_of_the_database_are_taken() {
        assert_eq!(name("europe/paris").as_deref(), Some("Europe/Paris"));
        for other in ["", "Etc/Unknown", "Mars/Olympus", "Europe/Paris\r\nX:1"] {
            assert_eq!(name(other), None, "{other:?}");
        }
    }
}
