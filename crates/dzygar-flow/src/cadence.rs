//! Cadence tiers and phase masks.
//!
//! D daily · W weekly (Mon) · M monthly, staggered across days 1..=28 by entity slot ·
//! Q quarterly (March / June / September / December, same stagger).

use dzygar_core::{Calendar, Tick};

/// Bit flags describing which cadence tiers wake a phase.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default, Hash)]
pub struct Cadence(pub u8);

impl Cadence {
    pub const NONE: Self = Self(0);
    pub const D: Self = Self(1);
    pub const W: Self = Self(2);
    pub const M: Self = Self(4);
    pub const Q: Self = Self(8);

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Is a phase with this cadence due on `tick`?
    ///
    /// Monthly work is *staggered*: the phase is planned on every day 1..=28 and the game's
    /// `plan_phase` selects the entity slots whose calendar stagger day is true, so about
    /// 1/28 of the world runs each day and days 29–31 carry no monthly work.
    #[inline]
    pub fn is_due(self, tick: Tick, calendar: &Calendar) -> bool {
        if self.contains(Self::D) {
            return true;
        }
        if self.contains(Self::W) && calendar.is_weekly(tick) {
            return true;
        }
        if self.contains(Self::M) && (1..=28).contains(&calendar.day(tick)) {
            return true;
        }
        if self.contains(Self::Q) && calendar.is_quarter_month(tick) {
            return true;
        }
        false
    }
}

/// Bitmask of phases due on one tick. Iteration is always ascending phase index.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct PhaseMask(u16);

impl PhaseMask {
    pub const EMPTY: Self = Self(0);

    #[inline]
    pub fn insert(&mut self, phase: usize) {
        debug_assert!(phase < 16);
        self.0 |= 1 << phase;
    }

    #[inline]
    pub const fn contains(self, phase: usize) -> bool {
        phase < 16 && self.0 & (1 << phase) != 0
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Ascending phase indices present in the mask.
    pub fn iter(self) -> impl Iterator<Item = usize> {
        (0..16usize).filter(move |p| self.contains(*p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_runs_every_tick() {
        let cal = Calendar::new(2024, 1, 1);
        for day in 0..400 {
            assert!(Cadence::D.is_due(Tick(day), &cal));
        }
    }

    #[test]
    fn weekly_runs_only_on_mondays() {
        // 2024-01-01 was a Monday; Mondays are ticks 0, 7, 14 ...
        let cal = Calendar::new(2024, 1, 1);
        for day in 0..400 {
            assert_eq!(
                Cadence::W.is_due(Tick(day), &cal),
                day % 7 == 0,
                "day {day}"
            );
        }
    }

    #[test]
    fn monthly_runs_days_1_to_28_only() {
        let cal = Calendar::new(2024, 1, 1);
        let jan = cal.from_ymd(2024, 1, 1).0;
        for d in 0..40 {
            let due = Cadence::M.is_due(Tick(jan + d), &cal);
            let dom = cal.day(Tick(jan + d));
            assert_eq!(due, dom <= 28, "day-of-month {dom}");
        }
    }

    #[test]
    fn quarterly_runs_in_quarter_months() {
        let cal = Calendar::new(2024, 1, 1);
        let start = cal.from_ymd(2024, 1, 1).0;
        for d in 0..366 {
            let t = Tick(start + d);
            let expected = matches!(cal.month(t), 3 | 6 | 9 | 12);
            assert_eq!(Cadence::Q.is_due(t, &cal), expected);
        }
    }

    #[test]
    fn combined_cadence_and_mask_iteration_is_ascending() {
        let c = Cadence::W.union(Cadence::M);
        assert!(c.contains(Cadence::W));
        assert!(c.contains(Cadence::M));
        assert!(!c.contains(Cadence::D));
        let mut m = PhaseMask::EMPTY;
        m.insert(5);
        m.insert(1);
        m.insert(3);
        assert_eq!(m.iter().collect::<Vec<_>>(), vec![1, 3, 5]);
        assert!(PhaseMask::EMPTY.is_empty());
    }
}
