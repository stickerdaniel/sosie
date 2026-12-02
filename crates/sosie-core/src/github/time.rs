use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant {
    ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeError(pub String);

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is not a UTC time of the form 2026-12-01T19:57:33Z",
            self.0
        )
    }
}

impl std::error::Error for TimeError {}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAY_MS: i64 = 86_400_000;

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)
}

impl Instant {
    pub const fn from_unix_ms(ms: i64) -> Instant {
        Instant { ms }
    }

    pub fn unix_ms(self) -> i64 {
        self.ms
    }

    pub fn parse(s: &str) -> Result<Instant, TimeError> {
        let fail = || TimeError(s.to_string());
        let b = s.as_bytes();
        if !s.is_ascii()
            || b.len() < 20
            || b[4] != b'-'
            || b[7] != b'-'
            || b[10] != b'T'
            || b[13] != b':'
        {
            return Err(fail());
        }
        if b[16] != b':' || *b.last().ok_or_else(fail)? != b'Z' {
            return Err(fail());
        }
        let num = |r: std::ops::Range<usize>| -> Result<i64, TimeError> {
            let t = &s[r];
            if t.bytes().all(|c| c.is_ascii_digit()) {
                t.parse().map_err(|_| fail())
            } else {
                Err(fail())
            }
        };
        let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
        let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
        let frac = &s[19..s.len() - 1];
        let ms = match frac.strip_prefix('.') {
            None if frac.is_empty() => 0,
            Some(f) if !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit()) => {
                let mut digits: String = f.chars().take(3).collect();
                while digits.len() < 3 {
                    digits.push('0');
                }
                digits.parse::<i64>().map_err(|_| fail())?
            }
            _ => return Err(fail()),
        };
        if !(1..=12).contains(&mo)
            || d < 1
            || d > days_in_month(y, mo)
            || h > 23
            || mi > 59
            || sec > 59
        {
            return Err(fail());
        }
        let days = days_from_civil(y, mo, d);
        Ok(Instant {
            ms: ((days * 24 + h) * 60 + mi) * 60_000 + sec * 1000 + ms,
        })
    }

    fn civil(self) -> (i64, i64, i64) {
        civil_from_days(self.ms.div_euclid(DAY_MS))
    }

    fn time_of_day(self) -> i64 {
        self.ms.rem_euclid(DAY_MS)
    }

    fn add_civil(self, years: i64, months: i64, days: i64) -> Instant {
        let (y, m, d) = self.civil();
        let total = (y + years) * 12 + (m - 1) + months;
        let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
        let day = days_from_civil(ny, nm, 1) + (d - 1) + days;
        Instant {
            ms: day * DAY_MS + self.time_of_day(),
        }
    }
}

impl fmt::Display for Instant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.civil();
        let t = self.time_of_day();
        let (h, mi, s, ms) = (t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000);
        if ms == 0 {
            write!(f, "{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
        } else {
            write!(f, "{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{ms:03}Z")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Year,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Duration {
    sign: i64,
    years: i64,
    months: i64,
    weeks: i64,
    days: i64,
    hours: i64,
    minutes: i64,
    seconds: i64,
    millis: i64,
}

impl Duration {
    fn blank(&self) -> bool {
        self.sign == 0
            || [
                self.years,
                self.months,
                self.weeks,
                self.days,
                self.hours,
                self.minutes,
                self.seconds,
                self.millis,
            ]
            .iter()
            .all(|v| *v == 0)
    }

    fn single(&self) -> Option<(i64, Unit)> {
        [
            (self.years, Unit::Year),
            (self.months, Unit::Month),
            (self.weeks, Unit::Week),
            (self.days, Unit::Day),
            (self.hours, Unit::Hour),
            (self.minutes, Unit::Minute),
            (self.seconds, Unit::Second),
        ]
        .into_iter()
        .find(|(v, _)| *v != 0)
    }
}

fn elapsed(date: Instant, now: Instant) -> Duration {
    let delta = date.ms - now.ms;
    if delta == 0 {
        return Duration::default();
    }
    let ms = delta.abs();
    let sec = ms / 1000;
    let min = sec / 60;
    let hr = min / 60;
    let day = hr / 24;
    let month = day / 30;
    let year = month / 12;
    Duration {
        sign: delta.signum(),
        years: year,
        months: month - year * 12,
        weeks: 0,
        days: day - month * 30,
        hours: hr - day * 24,
        minutes: min - hr * 60,
        seconds: sec - min * 60,
        millis: ms - sec * 1000,
    }
}

fn round_div(a: i64, b: i64) -> i64 {
    (a as f64 / b as f64).round() as i64
}

fn calendar_days_between(a: Instant, b: Instant) -> i64 {
    b.ms.div_euclid(DAY_MS) - a.ms.div_euclid(DAY_MS)
}

fn round_to_single_unit(d: Duration, relative_to: Instant, date: Instant) -> Duration {
    if d.blank() {
        return d;
    }
    let Duration {
        sign,
        mut years,
        mut months,
        mut weeks,
        mut days,
        mut hours,
        mut minutes,
        mut seconds,
        mut millis,
    } = d;
    if millis >= 900 {
        seconds += round_div(millis, 1000);
    }
    if seconds != 0 || minutes != 0 || hours != 0 || days != 0 || months != 0 || years != 0 {
        millis = 0;
    }
    if seconds >= 55 {
        minutes += round_div(seconds, 60);
    }
    if minutes != 0 || hours != 0 || days != 0 || months != 0 || years != 0 {
        seconds = 0;
    }
    if minutes >= 55 {
        hours += round_div(minutes, 60);
    }
    if hours != 0 || days != 0 || months != 0 || years != 0 {
        minutes = 0;
    }
    if (days != 0 || hours >= 21) && weeks == 0 && months == 0 && years == 0 {
        let calendar = calendar_days_between(relative_to, date).abs();
        if calendar != 0 {
            days = calendar;
        } else if days != 0 {
            hours += days * 24;
            days = 0;
        } else {
            days += round_div(hours, 24);
        }
    } else if (days != 0 && hours >= 12) || (days == 0 && hours >= 21) {
        days += round_div(hours, 24);
    }
    if days != 0 || weeks != 0 || months != 0 || years != 0 {
        hours = 0;
    }
    if days >= 27 || years + months + days != 0 {
        let (cy, cm, cd) = relative_to.civil();
        let last = days_in_month(
            (cy * 12 + cm - 1 + months * sign).div_euclid(12),
            (cy * 12 + cm - 1 + months * sign).rem_euclid(12) + 1,
        );
        let correction = (cd - last).max(0);
        let shifted = Instant {
            ms: relative_to.ms - correction * DAY_MS,
        }
        .add_civil(years * sign, months * sign, days * sign);
        let (ny, nm, _) = shifted.civil();
        let year_diff = ny - cy;
        let month_diff = nm - cm;
        let days_diff = (round_div(shifted.ms - relative_to.ms, DAY_MS)).abs() + correction;
        let months_diff = (year_diff * 12 + month_diff).abs();
        if days_diff < 27 {
            if days >= 6 {
                weeks += round_div(days, 7);
                days = 0;
            } else {
                days = days_diff;
            }
            months = 0;
            years = 0;
        } else if months_diff <= 11 {
            months = months_diff;
            years = 0;
        } else {
            months = 0;
            years = year_diff * sign;
        }
        if months != 0 || years != 0 {
            days = 0;
        }
    }
    if years != 0 {
        months = 0;
    }
    if weeks >= 4 {
        months += round_div(weeks, 4);
    }
    if months != 0 || years != 0 {
        weeks = 0;
    }
    if days != 0 && weeks != 0 && months == 0 && years == 0 {
        weeks += round_div(days, 7);
        days = 0;
    }
    Duration {
        sign,
        years: years.abs(),
        months,
        weeks,
        days,
        hours,
        minutes,
        seconds,
        millis,
    }
}

fn absolute(date: Instant, now: Instant) -> String {
    let (y, m, d) = date.civil();
    let month = MONTHS[(m - 1) as usize];
    if y == now.civil().0 {
        format!("on {month} {d}")
    } else {
        format!("on {month} {d}, {y}")
    }
}

fn plural(n: i64, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

const THRESHOLD_MS: i64 = 30 * DAY_MS;

pub fn micro_label(date: Instant, now: Instant) -> String {
    if now.ms - date.ms >= THRESHOLD_MS {
        return absolute(date, now);
    }
    let rounded = round_to_single_unit(elapsed(date, now), now, date);
    let (n, unit) = match rounded.single() {
        Some(single) if rounded.sign < 0 || rounded.months != 0 => single,
        _ => (1, Unit::Minute),
    };
    let suffix = match unit {
        Unit::Year => "y",
        Unit::Month => "mo",
        Unit::Week => "w",
        Unit::Day => "d",
        Unit::Hour => "h",
        Unit::Minute => "m",
        Unit::Second => "s",
    };
    format!("{n}{suffix} ago")
}

pub fn relative_label(date: Instant, now: Instant) -> String {
    let age = now.ms - date.ms;
    if age.abs() >= THRESHOLD_MS {
        return absolute(date, now);
    }
    let rounded = round_to_single_unit(elapsed(date, now), now, date);
    let Some((n, unit)) = rounded.single() else {
        return "now".to_string();
    };
    if unit == Unit::Second && n < 10 {
        return "now".to_string();
    }
    let past = rounded.sign < 0;
    let name = match unit {
        Unit::Year => "year",
        Unit::Month => "month",
        Unit::Week => "week",
        Unit::Day => "day",
        Unit::Hour => "hour",
        Unit::Minute => "minute",
        Unit::Second => "second",
    };
    match (unit, n, past) {
        (Unit::Day, 1, true) => "yesterday".to_string(),
        (Unit::Day, 1, false) => "tomorrow".to_string(),
        (Unit::Week | Unit::Month | Unit::Year, 1, true) => format!("last {name}"),
        (Unit::Week | Unit::Month | Unit::Year, 1, false) => format!("next {name}"),
        (_, n, true) => format!("{} ago", plural(n, name)),
        (_, n, false) => format!("in {}", plural(n, name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Instant {
        Instant::parse(s).unwrap()
    }

    #[test]
    fn parse_and_print_round_trip() {
        for s in [
            "2026-12-01T19:57:33Z",
            "2000-02-29T00:00:00Z",
            "1970-01-01T00:00:00.250Z",
        ] {
            assert_eq!(at(s).to_string(), s);
        }
        assert_eq!(at("1970-01-01T00:00:01Z").unix_ms(), 1000);
        for bad in [
            "2026-13-01T00:00:00Z",
            "2026-02-30T00:00:00Z",
            "2026-12-01 19:57:33Z",
            "2026-12-01T19:57:33",
            "2026-12-01T19:57:33+01:00",
            "2026-12-01T19:57:0\u{e9}Z",
            "2026-12-01T19:5\u{e9}:00Z",
        ] {
            assert!(Instant::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn labels_follow_relative_time_element() {
        let now = at("2026-12-02T00:00:00Z");
        for (date, micro, relative) in [
            ("2026-12-01T19:57:33Z", "4h ago", "4 hours ago"),
            ("2026-12-01T20:04:00Z", "4h ago", "4 hours ago"),
            ("2026-12-01T23:59:58Z", "2s ago", "now"),
            ("2026-12-01T23:30:00Z", "30m ago", "30 minutes ago"),
            ("2026-11-30T23:00:00Z", "2d ago", "2 days ago"),
            ("2026-12-01T01:00:00Z", "1d ago", "yesterday"),
            ("2026-11-28T12:00:00Z", "4d ago", "4 days ago"),
            ("2026-11-24T12:00:00Z", "1w ago", "last week"),
            ("2026-11-04T12:00:00Z", "1mo ago", "last month"),
            ("2026-12-03T00:00:00Z", "1m ago", "tomorrow"),
            ("2026-10-01T00:00:00Z", "on Oct 1", "on Oct 1"),
            ("2025-10-01T00:00:00Z", "on Oct 1, 2025", "on Oct 1, 2025"),
        ] {
            assert_eq!(micro_label(at(date), now), micro, "micro {date}");
            assert_eq!(relative_label(at(date), now), relative, "relative {date}");
        }
    }
}
