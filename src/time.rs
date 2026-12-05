//! Times are message times, in microseconds. Mostik gives each call its time (see `store::now`); from an
//! older one that gives none, "now" is the newest message seen. Ages are told in hours and days, and when a
//! question was asked by the user's clock and calendar.

use mostik_plugin_api::Clock;

use crate::lang::{either, plural, tr};

pub const MINUTE: u64 = 60_000_000;
pub const HOUR: u64 = 60 * MINUTE;
pub const DAY: u64 = 24 * HOUR;

/// The period looked at until the user picks another in the plugin's settings ([`PERIOD`], one of
/// [`PERIODS`]), unless the command names one, and the longest it may name.
pub const DAYS: u64 = 7;
pub const MAX_DAYS: u64 = 30;
/// The setting of the period, and its values.
pub const PERIOD: &str = "period";
pub const PERIODS: [u64; 4] = [1, 3, 7, 14];

/// The value of [`PERIOD`] of `days`.
pub fn period_id(days: u64) -> String {
    format!("d{days}")
}

/// When `ts` was, by the user's clock and its offset `clock`, as the list tells it: `сегодня 14:20`, `вчера 9:05`,
/// `пн 18:30` within a week, `28 ноя` before. It stays the same as time goes on but at midnight, so the list does
/// not change by itself every hour.
pub fn when(clock: Clock, ts: u64) -> String {
    const WEEKDAYS: [[&str; 2]; 7] = [
        ["пн", "Mon"],
        ["вт", "Tue"],
        ["ср", "Wed"],
        ["чт", "Thu"],
        ["пт", "Fri"],
        ["сб", "Sat"],
        ["вс", "Sun"],
    ];
    const MONTHS: [[&str; 2]; 12] = [
        ["янв", "Jan"],
        ["фев", "Feb"],
        ["мар", "Mar"],
        ["апр", "Apr"],
        ["мая", "May"],
        ["июн", "Jun"],
        ["июл", "Jul"],
        ["авг", "Aug"],
        ["сен", "Sep"],
        ["окт", "Oct"],
        ["ноя", "Nov"],
        ["дек", "Dec"],
    ];
    let offset = i64::from(clock.utc_offset_min) * MINUTE as i64;
    let local = |at: u64| (at as i64 + offset).max(0) as u64;
    let (day, in_day) = (local(ts) / DAY, local(ts) % DAY);
    let time = format!("{}:{:02}", in_day / HOUR, in_day % HOUR / MINUTE);
    let today = local(clock.ts.max(ts)) / DAY;
    let pick = |words: [&'static str; 2]| either(words[0], words[1]);
    match today - day {
        0 => tr!("сегодня {time}", "today {time}"),
        1 => tr!("вчера {time}", "yesterday {time}"),
        // 1970-01-01 was a Thursday.
        2..=6 => format!("{} {time}", pick(WEEKDAYS[((day + 3) % 7) as usize])),
        _ => {
            let (month, date) = month_and_date(day);
            tr!("{date} {}", "{} {date}", pick(MONTHS[month as usize - 1]))
        }
    }
}

/// The month (1 to 12) and its day of the day `days` after 1970-01-01, in the Gregorian calendar.
fn month_and_date(days: u64) -> (u64, u64) {
    // Howard Hinnant's `civil_from_days`, for days since 1970.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let date = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (month, date)
}

/// The days of a value of [`PERIOD`], when it is one.
pub fn period_days(id: &str) -> Option<u64> {
    let days = id.strip_prefix('d')?.parse().ok()?;
    PERIODS.contains(&days).then_some(days)
}

/// The choice of how long a question waits for an answer before its first reminder, and its values in hours: the
/// first, the shortest, is the one it has until the user picks another.
pub const DELAY: &str = "remind-after";
pub const DELAYS: [u64; 5] = [4, 8, 24, 48, 72];

/// The value of [`DELAY`] of `hours`.
pub fn delay_id(hours: u64) -> String {
    format!("h{hours}")
}

/// The hours of a value of [`DELAY`].
pub fn delay_hours(id: &str) -> Option<u64> {
    let hours = id.strip_prefix('h')?.parse().ok()?;
    DELAYS.contains(&hours).then_some(hours)
}

/// A wait of `hours` as the setting names it: `4 часа`, `1 день`, `2 days`.
pub fn delay(hours: u64) -> String {
    match hours % 24 {
        0 => days(hours / 24),
        _ => plural(hours as usize, ["час", "часа", "часов"], ["hour", "hours"]),
    }
}

/// The same after «больше»: `4 часов`, `1 дня`, `2 дней`; `4 hours`, `1 day`.
pub fn over(hours: u64) -> String {
    let (n, words) = match hours % 24 {
        0 => (hours / 24, ["дня", "дней"]),
        _ => (hours, ["часа", "часов"]),
    };
    let one = n % 10 == 1 && n % 100 != 11;
    either(format!("{n} {}", words[usize::from(!one)]), delay(hours))
}

/// How old `ts` is at `now`: `5 дн.`, `3 ч`, `<1 ч`.
pub fn age(now: u64, ts: u64) -> String {
    let gone = now.saturating_sub(ts);
    match (gone / DAY, gone / HOUR) {
        (0, 0) => tr!("<1 ч", "<1 h"),
        (0, h) => tr!("{h} ч", "{h} h"),
        (d, _) => tr!("{d} дн.", "{d} d"),
    }
}

/// A number of days: `3 дня`, `1 day`.
pub fn days(n: u64) -> String {
    plural(n as usize, ["день", "дня", "дней"], ["day", "days"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use mostik_plugin_api::{Lang, guest::in_lang};

    #[test]
    fn waits_are_told_in_hours_then_days() {
        in_lang(Lang::Ru, || {
            let named: Vec<String> = DELAYS.map(delay).into();
            assert_eq!(named, ["4 часа", "8 часов", "1 день", "2 дня", "3 дня"]);
            let after: Vec<String> = DELAYS.map(over).into();
            assert_eq!(after, ["4 часов", "8 часов", "1 дня", "2 дней", "3 дней"]);
        });
        in_lang(Lang::En, || {
            let after: Vec<String> = [4, 24, 48].map(over).into();
            assert_eq!(after, ["4 hours", "1 day", "2 days"]);
        });
        for hours in DELAYS {
            assert_eq!(delay_hours(&delay_id(hours)), Some(hours));
        }
        assert_eq!((delay_hours("h5"), delay_hours("d4")), (None, None));
        // Never sooner than it was before it could be picked.
        assert_eq!(DELAYS.iter().min(), Some(&4));
    }

    #[test]
    fn ages_go_by_hours_then_days() {
        in_lang(Lang::Ru, || {
            assert_eq!(age(10 * DAY, 10 * DAY - 30 * MINUTE), "<1 ч");
            assert_eq!(age(10 * DAY, 10 * DAY - 5 * HOUR), "5 ч");
            assert_eq!(age(10 * DAY, 5 * DAY - HOUR), "5 дн.");
            // A message newer than "now" is not of the future.
            assert_eq!(age(DAY, 2 * DAY), "<1 ч");
            assert_eq!(days(3), "3 дня");
        });
        in_lang(Lang::En, || assert_eq!(age(3 * DAY, 0), "3 d"));
    }

    #[test]
    fn a_question_is_dated_by_the_users_calendar() {
        // 2026-12-01 02:30 Moscow is 2026-11-30 23:30 UTC, a Tuesday in Moscow.
        let now = crate::fake::NOW;
        let msk = Clock {
            ts: now,
            utc_offset_min: 180,
        };
        in_lang(Lang::Ru, || {
            assert_eq!(when(msk, now - 30 * MINUTE), "сегодня 2:00");
            assert_eq!(when(msk, now - 3 * HOUR), "вчера 23:30");
            assert_eq!(when(msk, now - 2 * DAY), "вс 2:30");
            assert_eq!(when(msk, now - 8 * DAY), "23 ноя");
            // By UTC the same moment is yesterday's.
            assert_eq!(
                when(
                    Clock {
                        ts: now,
                        utc_offset_min: 0
                    },
                    now - 30 * MINUTE
                ),
                "сегодня 23:00"
            );
        });
        in_lang(Lang::En, || {
            assert_eq!(when(msk, now - 3 * HOUR), "yesterday 23:30");
            assert_eq!(when(msk, now - 2 * DAY), "Sun 2:30");
            assert_eq!(when(msk, now - 40 * DAY), "Oct 22");
        });
    }
}
