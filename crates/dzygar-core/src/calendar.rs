//! Calendar math on compiled day numbers — no timezone, no locale, no wall clock (contract D8).
//!
//! A [`Tick`] is one simulated day counted from the game's chosen epoch. The epoch is supplied
//! by the game as a [`Calendar`] value (see [`crate::profile::GameProfile`]); the kernel has no
//! baked-in start date. Conversion uses Howard Hinnant's civil-date algorithms, which are exact
//! proleptic Gregorian integer math.

/// One simulated day since the game's calendar epoch.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(transparent)]
pub struct Tick(pub u64);

impl Tick {
    #[inline]
    pub const fn new(days: u64) -> Self {
        Self(days)
    }

    #[inline]
    pub const fn days(self) -> u64 {
        self.0
    }
}

/// Civil calendar anchored at a game-supplied epoch date. Tick 0 is the epoch day and weekdays
/// follow the proleptic Gregorian calendar (Monday = 0 ... Sunday = 6).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Calendar {
    epoch_unix_day: i64,
    epoch_weekday_mon0: u8,
    epoch_year: i32,
}

impl Calendar {
    /// Calendar whose tick 0 is the supplied civil date.
    pub const fn new(year: i32, month: u32, day: u32) -> Self {
        let unix_day = days_from_civil(year, month, day);
        let weekday = weekday_from_unix_day(unix_day);
        Self {
            epoch_unix_day: unix_day,
            epoch_weekday_mon0: weekday,
            epoch_year: year,
        }
    }

    /// Calendar anchored at Unix day 0 (1970-01-01).
    pub const fn unix_epoch() -> Self {
        Self::new(1970, 1, 1)
    }

    #[inline]
    pub const fn epoch_year(&self) -> i32 {
        self.epoch_year
    }

    #[inline]
    pub const fn epoch_unix_day(&self) -> i64 {
        self.epoch_unix_day
    }

    /// Monday = 0 ... Sunday = 6 for a tick.
    #[inline]
    pub const fn weekday(&self, tick: Tick) -> u8 {
        ((self.epoch_weekday_mon0 as u64 + tick.0 % 7) % 7) as u8
    }

    /// True on Mondays (the weekly cadence tick).
    #[inline]
    pub const fn is_weekly(&self, tick: Tick) -> bool {
        self.weekday(tick) == 0
    }

    /// Civil date `(year, month 1..=12, day 1..=31)`.
    #[inline]
    pub const fn ymd(&self, tick: Tick) -> (i32, u32, u32) {
        civil_from_days(self.epoch_unix_day + tick.0 as i64)
    }

    #[inline]
    pub const fn year(&self, tick: Tick) -> i32 {
        self.ymd(tick).0
    }

    #[inline]
    pub const fn month(&self, tick: Tick) -> u32 {
        self.ymd(tick).1
    }

    #[inline]
    pub const fn day(&self, tick: Tick) -> u32 {
        self.ymd(tick).2
    }

    /// Quarter 1..=4.
    #[inline]
    pub const fn quarter(&self, tick: Tick) -> u32 {
        (self.month(tick) - 1) / 3 + 1
    }

    /// First day of a quarter: 1 March, 1 June, 1 September or 1 December.
    #[inline]
    pub const fn is_quarter_start(&self, tick: Tick) -> bool {
        self.month(tick) % 3 == 0 && self.day(tick) == 1
    }

    /// True in the quarterly months (March, June, September, December).
    #[inline]
    pub const fn is_quarter_month(&self, tick: Tick) -> bool {
        self.month(tick) % 3 == 0
    }

    /// Monthly work is staggered across days 1..=28: country slot `i` runs on day `(i mod 28) + 1`.
    #[inline]
    pub const fn is_stagger_day(&self, tick: Tick, slot: u32) -> bool {
        self.day(tick) == (slot % 28) + 1
    }

    /// Quarterly work follows the same country stagger inside March / June / September / December.
    #[inline]
    pub const fn is_quarter_slot_day(&self, tick: Tick, slot: u32) -> bool {
        self.is_quarter_month(tick) && self.is_stagger_day(tick, slot)
    }

    /// Tick for a civil date at or after the epoch. Earlier dates clamp to tick 0.
    #[inline]
    pub const fn from_ymd(&self, year: i32, month: u32, day: u32) -> Tick {
        let days = days_from_civil(year, month, day) - self.epoch_unix_day;
        Tick(if days < 0 { 0 } else { days as u64 })
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
pub const fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = (m as i64 + 9) % 12; // March = 0 ... February = 11
    let doy = (153 * mp + 2) / 5 + d as i64 - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe - 719_468
}

/// Civil date `(year, month, day)` for days since 1970-01-01.
pub const fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

/// Monday = 0 ... Sunday = 6 for a day number since 1970-01-01 (1970-01-01 was a Thursday).
const fn weekday_from_unix_day(unix_day: i64) -> u8 {
    ((unix_day + 3).rem_euclid(7)) as u8
}

/// True for Gregorian leap years.
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Length of a month in days.
pub const fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_epoch_comes_from_the_supplied_date() {
        let y2024 = Calendar::new(2024, 1, 1);
        assert_eq!(y2024.ymd(Tick(0)), (2024, 1, 1));
        assert_eq!(y2024.weekday(Tick(0)), 0); // Monday
        assert!(y2024.is_weekly(Tick(0)));
        assert!(!y2024.is_weekly(Tick(1)));

        let unix = Calendar::unix_epoch();
        assert_eq!(unix.ymd(Tick(0)), (1970, 1, 1));
        assert_eq!(unix.weekday(Tick(0)), 3); // Thursday
    }

    #[test]
    fn known_dates_round_trip_in_supplied_calendar() {
        let cal = Calendar::new(2024, 1, 1);
        for (y, m, d, tick) in [
            (2024, 1, 1, 0u64),
            (2024, 2, 29, 59),
            (2024, 3, 1, 60),
            (2025, 1, 1, 366),
            (2026, 12, 27, 1_091),
            (2100, 3, 1, 27_818),
            (2400, 2, 29, 137_390),
        ] {
            assert_eq!(cal.from_ymd(y, m, d), Tick(tick), "{y}-{m}-{d}");
            assert_eq!(cal.ymd(Tick(tick)), (y, m, d), "tick {tick}");
        }
    }

    #[test]
    fn every_day_of_two_centuries_round_trips() {
        let cal = Calendar::new(2024, 1, 1);
        let mut day = cal.from_ymd(2024, 1, 1).0;
        let end = cal.from_ymd(2224, 1, 1).0;
        while day < end {
            let (y, m, d) = cal.ymd(Tick(day));
            assert_eq!(cal.from_ymd(y, m, d).0, day);
            assert!(d >= 1 && d <= days_in_month(y, m));
            day += 1;
        }
    }

    #[test]
    fn leap_years_follow_gregorian_rules() {
        assert!(is_leap_year(2000));
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2100));
        assert!(!is_leap_year(2023));
        assert!(is_leap_year(2400));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2023, 2), 28);
        assert_eq!(days_in_month(2024, 4), 30);
    }

    #[test]
    fn quarters_and_stagger_days() {
        let cal = Calendar::new(2024, 1, 1);
        assert_eq!(cal.quarter(cal.from_ymd(2024, 1, 15)), 1);
        assert_eq!(cal.quarter(cal.from_ymd(2024, 6, 30)), 2);
        assert_eq!(cal.quarter(cal.from_ymd(2024, 9, 1)), 3);
        assert_eq!(cal.quarter(cal.from_ymd(2024, 12, 1)), 4);
        assert!(cal.is_quarter_start(cal.from_ymd(2024, 3, 1)));
        assert!(cal.is_quarter_start(cal.from_ymd(2024, 6, 1)));
        assert!(!cal.is_quarter_start(cal.from_ymd(2024, 4, 1)));

        let march5 = cal.from_ymd(2024, 3, 5);
        assert_eq!(cal.day(march5), 5);
        assert!(cal.is_stagger_day(march5, 4));
        assert!(cal.is_quarter_slot_day(march5, 4));
        assert!(!cal.is_stagger_day(march5, 5));
        assert!(!cal.is_quarter_slot_day(cal.from_ymd(2024, 4, 5), 4));

        for slot in 0..28u32 {
            let day = cal.day(cal.from_ymd(2024, 1, 1));
            assert!(day >= 1);
            assert!(!cal.is_stagger_day(cal.from_ymd(2024, 1, 29), slot));
            assert!(!cal.is_stagger_day(cal.from_ymd(2024, 1, 31), slot));
        }
    }
}
