use std::fs::Metadata;
use std::time::{SystemTime, UNIX_EPOCH};

use time::{Duration, OffsetDateTime};

/// The date and time columns. With `clock` the time is already what the clock
/// showed, as an archive records it, so it needs no display zone.
pub(super) fn columns(modified: Option<SystemTime>, clock: bool) -> (String, String) {
    modified
        .and_then(timestamp)
        .and_then(|time| dos_columns(time, if clock { |time| time } else { display_clock }))
        .unwrap_or_else(|| ("----------".into(), "--------".into()))
}

pub(super) fn utc_modified(metadata: &Metadata) -> Option<String> {
    Some(utc_text(timestamp(metadata.modified().ok()?)?))
}

/// A time in UTC as text, for a message.
pub(in crate::terminal) fn utc_time(time: SystemTime) -> String {
    timestamp(time).map_or_else(|| "a time out of range".into(), utc_text)
}

fn utc_text(utc: OffsetDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second()
    )
}

fn dos_columns(
    utc: OffsetDateTime,
    display_clock: impl FnOnce(OffsetDateTime) -> OffsetDateTime,
) -> Option<(String, String)> {
    // The DOS conversion rounds to the next even second. HIEW shows the
    // encoded two-second counter as-is. Round the instant before converting
    // to the display zone so the carry can cross a daylight-saving boundary.
    let rounded = utc.checked_add(Duration::seconds(i64::from(utc.second() % 2)))?;
    let clock = display_clock(rounded);
    let ticks = clock.second() / 2;
    Some((
        format!(
            "{:02}-{:02}-{:04}",
            clock.day(),
            u8::from(clock.month()),
            clock.year()
        ),
        format!("{:02}:{:02}:{ticks:02}", clock.hour(), clock.minute()),
    ))
}

fn timestamp(time: SystemTime) -> Option<OffsetDateTime> {
    let nanos = match time.duration_since(UNIX_EPOCH) {
        Ok(age) => i128::try_from(age.as_nanos()).ok()?,
        Err(age) => -i128::try_from(age.duration().as_nanos()).ok()?,
    };
    OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()
}

#[cfg(not(windows))]
fn display_clock(utc: OffsetDateTime) -> OffsetDateTime {
    utc
}

#[cfg(windows)]
fn display_clock(utc: OffsetDateTime) -> OffsetDateTime {
    time::UtcOffset::local_offset_at(utc)
        .ok()
        .and_then(|offset| utc.checked_to_offset(offset))
        .unwrap_or(utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_columns_round_before_a_change_of_display_offset() {
        use time::{Date, Month, UtcOffset};

        let standard = UtcOffset::from_hms(1, 0, 0).unwrap();
        let daylight = UtcOffset::from_hms(2, 0, 0).unwrap();
        for (month, day, before, after, prior_time, carried_time) in [
            (Month::March, 29, standard, daylight, "01:59:29", "03:00:00"),
            (
                Month::October,
                25,
                daylight,
                standard,
                "02:59:29",
                "02:00:00",
            ),
        ] {
            let transition = Date::from_calendar_date(2026, month, day)
                .unwrap()
                .with_hms(1, 0, 0)
                .unwrap()
                .assume_utc();
            for (seconds_before, expected) in
                [(2, prior_time), (1, carried_time), (0, carried_time)]
            {
                let utc = transition - Duration::seconds(seconds_before);
                let (_, clock) = dos_columns(utc, |rounded| {
                    rounded.to_offset(if rounded < transition { before } else { after })
                })
                .unwrap();
                assert_eq!(clock, expected);
            }
        }
    }

    #[test]
    fn dos_display_rounds_up_across_minutes_and_days() {
        for (seconds, expected_date, expected_time) in [
            (1_776_428_430, "17-04-2026", "12:20:15"),
            (1_776_428_439, "17-04-2026", "12:20:20"),
            (1_776_428_459, "17-04-2026", "12:21:00"),
            (1_767_225_599, "01-01-2026", "00:00:00"),
        ] {
            let date = OffsetDateTime::from_unix_timestamp(seconds).unwrap();
            let (date, clock) = dos_columns(date, |utc| utc).unwrap();
            assert_eq!(
                (date.as_str(), clock.as_str()),
                (expected_date, expected_time)
            );
        }
    }
}
