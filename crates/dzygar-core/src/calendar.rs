//! Calendar math on compiled day numbers — no timezone, no locale, no wall clock (contract D8).
//!
//! A [`Tick`] is one simulated day, counted from 2000-01-01 (tick 0). Conversion uses Howard
//! Hinnant's civil-date algorithms, which are exact proleptic Gregorian integer math.

/// One simulated day; `Tick(0)` is 2000-01-01.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(transparent)]
pub struct Tick(pub u64);

/// Days from 1970-01-01 to the Redline epoch 2000-01-01 (30 years, 7 leap days).
const UNIX_TO_EPOCH_DAYS: i64 = 10_957;

/// Weekday of tick 0 (2000-01-01 was a Saturday). Monday = 0 ... Sunday = 6.
const EPOCH_WEEKDAY_MON0: u64 = 5;

impl Tick {
    pub const EPOCH_YEAR: i32 = 2000;

    #[inline]
    pub const fn new(days: u64) -> Self {
        Self(days)
    }

    #[inline]
    pub const fn days(self) -> u64 {
        self.0
    }

    /// Monday = 0 ... Sunday = 6.
    #[inline]
    pub const fn weekday(self) -> u8 {
        ((self.0 + EPOCH_WEEKDAY_MON0) % 7) as u8
    }

    /// True on Mondays (the weekly cadence tick).
    #[inline]
    pub const fn is_weekly(self) -> bool {
        self.weekday() == 0
    }

    /// Civil date `(year, month 1..=12, day 1..=31)`.
    #[inline]
    pub const fn ymd(self) -> (i32, u32, u32) {
        civil_from_days(self.0 as i64 + UNIX_TO_EPOCH_DAYS)
    }

    #[inline]
    pub const fn year(self) -> i32 {
        self.ymd().0
    }

    #[inline]
    pub const fn month(self) -> u32 {
        self.ymd().1
    }

    #[inline]
    pub const fn day(self) -> u32 {
        self.ymd().2
    }

    /// Quarter 1..=4.
    #[inline]
    pub const fn quarter(self) -> u32 {
        (self.month() - 1) / 3 + 1
    }

    /// First day of a quarter: 1 March, 1 June, 1 September or 1 December.
    #[inline]
    pub const fn is_quarter_start(self) -> bool {
        self.month() % 3 == 0 && self.day() == 1
    }

    /// True in the quarterly months (March, June, September, December).
    #[inline]
    pub const fn is_quarter_month(self) -> bool {
        self.month() % 3 == 0
    }

    /// Monthly work is staggered across days 1..=28: country slot `i` runs on day `(i mod 28) + 1`.
    #[inline]
    pub const fn is_stagger_day(self, slot: u32) -> bool {
        self.day() == (slot % 28) + 1
    }

    /// Quarterly work follows the same country stagger inside March / June / September / December.
    #[inline]
    pub const fn is_quarter_slot_day(self, slot: u32) -> bool {
        self.is_quarter_month() && self.is_stagger_day(slot)
    }

    /// Tick for a civil date at or after 2000-01-01.
    #[inline]
    pub const fn from_ymd(year: i32, month: u32, day: u32) -> Self {
        let days = days_from_civil(year, month, day) - UNIX_TO_EPOCH_DAYS;
        Self(if days < 0 { 0 } else { days as u64 })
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
    fn epoch_is_saturday_2000_01_01() {
        let t = Tick(0);
        assert_eq!(t.ymd(), (2000, 1, 1));
        assert_eq!(t.weekday(), 5); // Saturday, Monday = 0
        assert!(!t.is_weekly());
        assert!(Tick(2).is_weekly()); // 2000-01-03 was a Monday
    }

    #[test]
    fn known_dates_round_trip() {
        for (y, m, d, tick) in [
            (2000, 1, 1, 0u64),
            (2000, 2, 29, 59),
            (2000, 3, 1, 60),
            (2001, 1, 1, 366),
            (2024, 2, 29, 8_825),
            (2024, 3, 1, 8_826),
            (2026, 12, 27, 9_857),
            (2100, 3, 1, 36_584),
            (2400, 2, 29, 146_156),
        ] {
            assert_eq!(Tick::from_ymd(y, m, d), Tick(tick), "{y}-{m}-{d}");
            assert_eq!(Tick(tick).ymd(), (y, m, d), "tick {tick}");
        }
    }

    #[test]
    fn every_day_of_two_centuries_round_trips() {
        let mut day = Tick::from_ymd(2000, 1, 1).0;
        let end = Tick::from_ymd(2200, 1, 1).0;
        while day < end {
            let (y, m, d) = Tick(day).ymd();
            assert_eq!(Tick::from_ymd(y, m, d).0, day);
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
        assert_eq!(Tick::from_ymd(2024, 1, 15).quarter(), 1);
        assert_eq!(Tick::from_ymd(2024, 6, 30).quarter(), 2);
        assert_eq!(Tick::from_ymd(2024, 9, 1).quarter(), 3);
        assert_eq!(Tick::from_ymd(2024, 12, 1).quarter(), 4);
        assert!(Tick::from_ymd(2024, 3, 1).is_quarter_start());
        assert!(Tick::from_ymd(2024, 6, 1).is_quarter_start());
        assert!(!Tick::from_ymd(2024, 4, 1).is_quarter_start());

        let march5 = Tick::from_ymd(2024, 3, 5);
        // slot 4 -> day (4 % 28) + 1 = 5
        assert!(march5.is_stagger_day(4));
        assert!(march5.is_quarter_slot_day(4));
        assert!(!march5.is_stagger_day(5));
        assert!(!Tick::from_ymd(2024, 4, 5).is_quarter_slot_day(4));
        // Days 29..31 never run monthly stagger work.
        for slot in 0..200u32 {
            let day = Tick::from_ymd(2024, 1, 1).day();
            assert_eq!(day, 1);
            assert!(!Tick::from_ymd(2024, 1, 29).is_stagger_day(slot));
            assert!(!Tick::from_ymd(2024, 1, 31).is_stagger_day(slot));
        }
    }
}
