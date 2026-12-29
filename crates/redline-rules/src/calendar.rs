//! Redline's calendar helpers on the game-agnostic Dzygar kernel.
//!
//! Dzygar knows no game start date; Redline supplies its 1 January 2000 epoch and container
//! profile. These extension methods keep the existing Redline call sites concise while the
//! arithmetic stays in `dzygar_core::Calendar`.

use dzygar_core::Tick;

pub use redline_data::{REDLINE_CALENDAR, REDLINE_PROFILE};

/// Tick for a civil date at or after 1 January 2000 (clamps earlier dates to 0).
#[inline]
pub const fn from_ymd(year: i32, month: u32, day: u32) -> Tick {
    REDLINE_CALENDAR.from_ymd(year, month, day)
}

/// Redline civil-date and cadence helpers for a raw day count.
pub trait RedlineTick {
    fn ymd(self) -> (i32, u32, u32);
    fn year(self) -> i32;
    fn month(self) -> u32;
    fn day(self) -> u32;
    fn quarter(self) -> u32;
    fn weekday(self) -> u8;
    fn is_weekly(&self) -> bool;
    fn is_quarter_start(&self) -> bool;
    fn is_quarter_month(&self) -> bool;
    fn is_stagger_day(&self, slot: u32) -> bool;
    fn is_quarter_slot_day(&self, slot: u32) -> bool;
}

impl RedlineTick for Tick {
    #[inline]
    fn ymd(self) -> (i32, u32, u32) {
        REDLINE_CALENDAR.ymd(self)
    }

    #[inline]
    fn year(self) -> i32 {
        REDLINE_CALENDAR.year(self)
    }

    #[inline]
    fn month(self) -> u32 {
        REDLINE_CALENDAR.month(self)
    }

    #[inline]
    fn day(self) -> u32 {
        REDLINE_CALENDAR.day(self)
    }

    #[inline]
    fn quarter(self) -> u32 {
        REDLINE_CALENDAR.quarter(self)
    }

    #[inline]
    fn weekday(self) -> u8 {
        REDLINE_CALENDAR.weekday(self)
    }

    #[inline]
    fn is_weekly(&self) -> bool {
        REDLINE_CALENDAR.is_weekly(*self)
    }

    #[inline]
    fn is_quarter_start(&self) -> bool {
        REDLINE_CALENDAR.is_quarter_start(*self)
    }

    #[inline]
    fn is_quarter_month(&self) -> bool {
        REDLINE_CALENDAR.is_quarter_month(*self)
    }

    #[inline]
    fn is_stagger_day(&self, slot: u32) -> bool {
        REDLINE_CALENDAR.is_stagger_day(*self, slot)
    }

    #[inline]
    fn is_quarter_slot_day(&self, slot: u32) -> bool {
        REDLINE_CALENDAR.is_quarter_slot_day(*self, slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redline_calendar_matches_the_2000_epoch() {
        assert_eq!(REDLINE_CALENDAR.ymd(Tick(0)), (2000, 1, 1));
        assert_eq!(REDLINE_CALENDAR.weekday(Tick(0)), 5); // Saturday, Monday = 0
        assert_eq!(from_ymd(2000, 3, 1), Tick(60));
        assert_eq!(from_ymd(2024, 1, 1).ymd(), (2024, 1, 1));
        assert_eq!(REDLINE_PROFILE.pack_hash_label, b"redline.packs.v1");
    }
}
