//! The phone's wall clock in the user's zone: the date and weekday in the
//! prompts' temporal block and the tools' "HARD RULE" footer, and "today"
//! (local midnight to midnight) for plans, entries and the check-in.
//!
//! The zone is the shared setting `time.city` (a POSIX TZ rule per city,
//! `violet::time`). Tests build a `Clock` at a fixed instant in a fixed zone.
use violet::time;

const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

#[derive(Debug, Clone, PartialEq)]
pub struct Clock {
    /// Milliseconds since 1970, UTC.
    pub utc_ms: i64,
    /// POSIX TZ rule ("PST8PDT,M3.2.0,M11.1.0").
    pub tz: String,
    /// What the prompts call the zone ("Los Angeles").
    pub zone_name: String,
}

/// A wall-clock reading in the clock's zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 0 = Monday.
    pub weekday: usize,
    /// Seconds east of UTC.
    pub offset: i64,
    /// Local day number (days since 1970-01-01 in this zone).
    pub days: i64,
}

impl Clock {
    /// Now, in the zone Settings names.
    pub fn now() -> Clock {
        let city: usize = violet::sys("get time.city").trim().parse().ok().filter(|&n| n < time::CITIES.len()).unwrap_or(0);
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        Clock { utc_ms: ms, tz: time::zone(city).into(), zone_name: time::CITIES[city].into() }
    }

    pub fn at(utc_ms: i64, tz: &str, zone_name: &str) -> Clock {
        Clock { utc_ms, tz: tz.into(), zone_name: zone_name.into() }
    }

    /// The same zone at another instant.
    pub fn with_ms(&self, utc_ms: i64) -> Clock {
        Clock { utc_ms, ..self.clone() }
    }

    pub fn wall(&self) -> Wall {
        self.wall_at(self.utc_ms)
    }

    pub fn wall_at(&self, utc_ms: i64) -> Wall {
        let secs = utc_ms.div_euclid(1000);
        match time::local(&self.tz, secs) {
            Some(l) => Wall {
                year: l.year,
                month: l.month,
                day: l.day,
                hour: l.hour,
                minute: l.minute,
                second: l.second,
                weekday: l.weekday,
                offset: l.offset.seconds,
                days: (secs + l.offset.seconds).div_euclid(86_400),
            },
            None => {
                let days = secs.div_euclid(86_400);
                let (year, month, day) = time::civil(days);
                let s = secs.rem_euclid(86_400);
                Wall {
                    year,
                    month,
                    day,
                    hour: (s / 3600) as u32,
                    minute: (s / 60 % 60) as u32,
                    second: (s % 60) as u32,
                    weekday: (days + 3).rem_euclid(7) as usize,
                    offset: 0,
                    days,
                }
            }
        }
    }

    /// "PST", "CEST"; "UTC" for a rule this cannot read.
    pub fn abbr(&self) -> String {
        time::offset(&self.tz, self.utc_ms.div_euclid(1000)).map(|o| o.name.to_string()).unwrap_or_else(|| "UTC".into())
    }

    /// Today's local day number.
    pub fn today(&self) -> i64 {
        self.wall().days
    }

    /// The local day `utc_ms` falls on.
    pub fn day_of(&self, utc_ms: i64) -> i64 {
        self.wall_at(utc_ms).days
    }

    /// UTC milliseconds of the local midnight that starts day `days`.
    pub fn midnight(&self, days: i64) -> i64 {
        // The offset at noon of that day is the one midnight has, except on
        // the night a change happens, where the day starts at the earlier offset.
        let guess = days * 86_400_000;
        let off = self.wall_at(guess + 12 * 3_600_000).offset;
        let t = guess - off * 1000;
        if self.day_of(t) == days {
            t
        } else {
            guess - self.wall_at(guess).offset * 1000
        }
    }

    /// "2027-01-01"
    pub fn ymd(&self) -> String {
        ymd(&self.wall())
    }

    /// "Friday"
    pub fn weekday(&self) -> &'static str {
        WEEKDAYS[self.wall().weekday]
    }

    /// "2027-01-01 09:05:00"
    pub fn stamp(&self) -> String {
        let w = self.wall();
        format!("{} {:02}:{:02}:{:02}", ymd(&w), w.hour, w.minute, w.second)
    }

    /// The zone as the prompts name it: "Los Angeles (PST)".
    pub fn zone(&self) -> String {
        format!("{} ({})", self.zone_name, self.abbr())
    }

    /// The footer on every data tool's result.
    pub fn footer(&self) -> String {
        format!(
            "\n\n---\nHARD RULE: Today is {} ({}). Do not mention today as any other day. Current time and timezone for user and assistant: {} {}",
            self.ymd(),
            self.weekday(),
            self.stamp(),
            self.zone()
        )
    }

    /// The same words as a message of its own (typed chat's input).
    pub fn hard_rule(&self) -> String {
        self.footer().trim_start_matches("\n\n---\n").to_string()
    }

    /// Appended to every persona's prompt, at start and on handoff.
    pub fn temporal_block(&self) -> String {
        let w = self.wall();
        format!(
            "\n\nIMPORTANT TEMPORAL CONTEXT:\n- Current time: {} {:02}:{:02}:{:02} {} ({})\n- Your timezone: {}\n- When you reference \"today\", \"yesterday\", \"this week\", etc., use this timezone and current time",
            ymd(&w),
            w.hour,
            w.minute,
            w.second,
            self.abbr(),
            WEEKDAYS[w.weekday],
            self.zone()
        )
    }

    /// "2027-01-01T09:05:00-08:00" for `utc_ms`.
    pub fn iso(&self, utc_ms: i64) -> String {
        let w = self.wall_at(utc_ms);
        let o = w.offset;
        let sign = if o < 0 { '-' } else { '+' };
        format!("{}T{:02}:{:02}:{:02}{}{:02}:{:02}", ymd(&w), w.hour, w.minute, w.second, sign, o.abs() / 3600, o.abs() / 60 % 60)
    }

    /// "06:45 PM" for `utc_ms`.
    pub fn hhmm_ampm(&self, utc_ms: i64) -> String {
        let w = self.wall_at(utc_ms);
        let h12 = match w.hour % 12 {
            0 => 12,
            h => h,
        };
        format!("{:02}:{:02} {}", h12, w.minute, if w.hour < 12 { "AM" } else { "PM" })
    }

    /// "2027-01-01" for `utc_ms`.
    pub fn ymd_of(&self, utc_ms: i64) -> String {
        ymd(&self.wall_at(utc_ms))
    }

    /// "Friday, January 1" for a local day number.
    pub fn long_day(&self, days: i64) -> String {
        let (_, m, d) = time::civil(days);
        format!("{}, {} {}", WEEKDAYS[(days + 3).rem_euclid(7) as usize], MONTHS[m as usize - 1], d)
    }
}

pub fn ymd(w: &Wall) -> String {
    format!("{:04}-{:02}-{:02}", w.year, w.month, w.day)
}

/// "2027-01-01" to a local day number.
pub fn parse_ymd(s: &str) -> Option<i64> {
    let mut it = s.trim().splitn(3, '-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(time::days_from_civil(y, m, d))
}

/// One unit, full words: "5 minutes", "1 hour", "3 days".
pub fn ago(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    let (n, unit) = if s >= 86_400 {
        (s / 86_400, "day")
    } else if s >= 3600 {
        (s / 3600, "hour")
    } else if s >= 60 {
        (s / 60, "minute")
    } else {
        (s, "second")
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const LA: &str = "PST8PDT,M3.2.0,M11.1.0";

    /// 2027-01-01 09:05:00 in Los Angeles (17:05 UTC).
    pub fn clock() -> Clock {
        let ms = (time::days_from_civil(2027, 1, 1) * 86_400 + 17 * 3600 + 5 * 60) * 1000;
        Clock::at(ms, LA, "Los Angeles")
    }

    #[test]
    fn footer_and_temporal_block_name_the_local_day() {
        let c = clock();
        assert_eq!(c.ymd(), "2027-01-01");
        assert_eq!(c.weekday(), "Friday");
        assert_eq!(
            c.footer(),
            "\n\n---\nHARD RULE: Today is 2027-01-01 (Friday). Do not mention today as any other day. Current time and timezone for user and assistant: 2027-01-01 09:05:00 Los Angeles (PST)"
        );
        assert!(c.temporal_block().starts_with("\n\nIMPORTANT TEMPORAL CONTEXT:\n- Current time: 2027-01-01 09:05:00 PST (Friday)\n- Your timezone: Los Angeles (PST)\n"));
        assert_eq!(c.iso(c.utc_ms), "2027-01-01T09:05:00-08:00");
        assert_eq!(c.hhmm_ampm(c.utc_ms), "09:05 AM");
    }

    #[test]
    fn midnight_is_local() {
        let c = clock();
        let m = c.midnight(c.today());
        assert_eq!(c.with_ms(m).stamp(), "2027-01-01 00:00:00");
        assert_eq!(c.day_of(m - 1), c.today() - 1);
        assert_eq!(parse_ymd("2027-01-01"), Some(c.today()));
        assert_eq!(ago(5 * 60_000 + 10), "5 minutes");
        assert_eq!(ago(3_600_000), "1 hour");
    }
}
