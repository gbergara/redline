//! Event firing window: days since the game calendar epoch, padded per campaign mode.

/// Inclusive firing window `earliest..=latest` on the tick calendar.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TickWindow {
    pub earliest: u64,
    pub latest: u64,
}

impl TickWindow {
    pub const fn new(earliest: u64, latest: u64) -> Self {
        Self { earliest, latest }
    }

    /// True when `tick` falls inside the window (an inverted window never contains a tick).
    #[inline]
    pub const fn contains(&self, tick: u64) -> bool {
        self.earliest <= self.latest && tick >= self.earliest && tick <= self.latest
    }

    #[inline]
    pub const fn span_days(&self) -> u64 {
        self.latest.saturating_sub(self.earliest)
    }

    /// Pad both ends by `pad_bps / 10_000` of the authored span (ModeProfile.window_pad_bps),
    /// rounded half away from zero and clamped at tick 0.
    pub fn padded(&self, pad_bps: i32) -> Self {
        if pad_bps <= 0 || self.latest < self.earliest {
            return *self;
        }
        let span = i128::from(self.latest - self.earliest);
        let pad = (span * i128::from(pad_bps) + 5_000) / 10_000;
        let pad = pad as u64;
        Self {
            earliest: self.earliest.saturating_sub(pad),
            latest: self.latest.saturating_add(pad),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_contains_is_inclusive_and_padding_follows_mode() {
        let w = TickWindow::new(100, 200); // span 100 days
        assert!(!w.contains(99));
        assert!(w.contains(100));
        assert!(w.contains(200));
        assert!(!w.contains(201));
        // Historical pads 0, Dynamic 5_000 bps -> ±50 days, Sandbox 30_000 -> ±300 (clamped at 0).
        assert_eq!(w.padded(0), w);
        assert_eq!(w.padded(5_000), TickWindow::new(50, 250));
        assert_eq!(w.padded(30_000), TickWindow::new(0, 500));
        // Inverted windows contain nothing and are left alone by padding.
        let bad = TickWindow::new(200, 100);
        assert!(!bad.contains(150));
        assert_eq!(bad.padded(5_000), bad);
    }
}
