//! Fixed-point arithmetic — the only arithmetic the simulation knows (paper §04, rules O1–O5).
//!
//! O1 widen, never wrap · O2 narrowing saturates in debug, release and wasm alike · O3 the design
//! envelope is |amount| ≤ 1e15 cents and |rate| ≤ 10_000 bps, so a tripped debug assertion means a
//! caller bug · O4 signed rates round half away from zero on the magnitude · O5 additions saturate
//! and `div_round` requires `den > 0`.

/// Money: 1 unit = 0.01 currency.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(transparent)]
pub struct Cents(pub i64);

/// Micro: 1 unit = 10^-6 currency (GDP, productivity, prices).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(transparent)]
pub struct Micro(pub i64);

/// Signed rate / share: 10_000 bps = 100% (modifiers may be negative).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(transparent)]
pub struct Bps(pub i32);

/// Signed Q32.32 ratio: debt/GDP, mobilisation, elasticity.
pub type Q32 = i64;

impl Cents {
    pub const ZERO: Self = Self(0);

    #[inline]
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    #[inline]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

impl Micro {
    pub const ZERO: Self = Self(0);

    #[inline]
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    #[inline]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

impl Bps {
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(1);
    pub const FULL: Self = Self(10_000);

    #[inline]
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    #[inline]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }

    /// Clamp to `[lo, hi]` in basis points (both inclusive).
    #[inline]
    pub const fn clamp(self, lo: Bps, hi: Bps) -> Self {
        if self.0 < lo.0 {
            lo
        } else if self.0 > hi.0 {
            hi
        } else {
            self
        }
    }
}

/// Narrow an i128 back into a column. Saturation is the spec (same result in debug, release and
/// wasm); the debug assertion is a loud test failure when a caller leaves the design envelope.
#[inline]
pub fn clamp_i64(v: i128) -> i64 {
    if v > i64::MAX as i128 {
        debug_assert!(
            false,
            "fixed-point overflow: widen the column or tighten the design envelope"
        );
        i64::MAX
    } else if v < i64::MIN as i128 {
        debug_assert!(
            false,
            "fixed-point underflow: widen the column or tighten the design envelope"
        );
        i64::MIN
    } else {
        v as i64
    }
}

/// `amount × rate / 10_000` — round half away from zero on the magnitude, then saturate.
///
/// The signs are XOR-ed and the magnitude is rounded, so `-0.5 → -1` and `+0.5 → +1` are symmetric.
/// The intermediate product is exact in u128.
#[inline]
pub fn mul_bps(amount: i64, rate: Bps) -> i64 {
    let neg = (amount < 0) ^ (rate.0 < 0);
    let num = (amount as i128).unsigned_abs() * (rate.0 as i128).unsigned_abs();
    let mag = (num + 5_000) / 10_000; // half away from zero on the magnitude
    clamp_i64(if neg { -(mag as i128) } else { mag as i128 })
}

/// `amount × micro / 1_000_000` — same sign split and rounding rule as [`mul_bps`].
#[inline]
pub fn mul_micro(amount: i64, micro: Micro) -> i64 {
    let neg = (amount < 0) ^ (micro.0 < 0);
    let num = (amount as i128).unsigned_abs() * (micro.0 as i128).unsigned_abs();
    let mag = (num + 500_000) / 1_000_000;
    clamp_i64(if neg { -(mag as i128) } else { mag as i128 })
}

/// `amount × q` where `q` is signed Q32.32. The magnitude product is exact in u128 (≤ 2^126) and
/// the final Q32.32 → integer shift rounds half away from zero.
#[inline]
pub fn mul_q32(amount: i64, q: Q32) -> i64 {
    let neg = (amount < 0) ^ (q < 0);
    let num = (amount as i128).unsigned_abs() * (q as i128).unsigned_abs();
    let mag = (num + (1u128 << 31)) >> 32; // add half a unit, then shift
    clamp_i64(if neg { -(mag as i128) } else { mag as i128 })
}

/// `num / den` with half-away-from-zero rounding. `den` must be positive (form ratios with
/// `max(1)` first). Debug builds trip on `den <= 0`; release returns a saturated value.
#[inline]
pub fn div_round(num: i64, den: i64) -> i64 {
    debug_assert!(den > 0, "div_round: denominator must be positive");
    if den <= 0 {
        return if num < 0 { i64::MIN } else { i64::MAX };
    }
    let neg = num < 0;
    let mag = ((num as i128).unsigned_abs() + (den as u128) / 2) / (den as u128);
    clamp_i64(if neg { -(mag as i128) } else { mag as i128 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expect_saturating(f: impl FnOnce() -> i64 + std::panic::UnwindSafe, expected: i64) {
        let outcome = std::panic::catch_unwind(f);
        match outcome {
            Ok(v) => assert_eq!(v, expected, "release/debug without assertions saturates"),
            Err(_) => {
                if !cfg!(debug_assertions) {
                    panic!("saturation must not assert outside debug builds");
                }
            }
        }
    }

    #[test]
    fn mul_bps_rounds_half_away_from_zero_symmetrically() {
        assert_eq!(mul_bps(1, Bps(5_000)), 1);
        assert_eq!(mul_bps(-1, Bps(5_000)), -1);
        assert_eq!(mul_bps(1, Bps(-5_000)), -1);
        assert_eq!(mul_bps(-1, Bps(-5_000)), 1);
        assert_eq!(mul_bps(3, Bps(5_000)), 2); // 1.5 -> 2
        assert_eq!(mul_bps(-3, Bps(5_000)), -2);
        assert_eq!(mul_bps(4_999, Bps(1)), 0); // 0.4999 -> 0
        assert_eq!(mul_bps(5_000, Bps(1)), 1); // 0.5 -> 1
        assert_eq!(mul_bps(-5_000, Bps(1)), -1);
        assert_eq!(mul_bps(100, Bps(2_500)), 25);
        assert_eq!(mul_bps(0, Bps(9_999)), 0);
        assert_eq!(mul_bps(-123_456, Bps(10_000)), -123_456);
    }

    #[test]
    fn mul_micro_and_mul_q32_round_like_bps() {
        assert_eq!(mul_micro(1_000_000, Micro(1_500_000)), 1_500_000);
        assert_eq!(mul_micro(1, Micro(500_000)), 1);
        assert_eq!(mul_micro(-1, Micro(500_000)), -1);
        assert_eq!(mul_q32(100, 1 << 31), 50);
        assert_eq!(mul_q32(-100, 1 << 31), -50);
        assert_eq!(mul_q32(1, 1 << 31), 1);
        assert_eq!(mul_q32(-1, 1 << 31), -1);
        assert_eq!(mul_q32(1, 1 << 31) + mul_q32(-1, 1 << 31), 0);
    }

    #[test]
    fn div_round_rounds_half_away_from_zero() {
        assert_eq!(div_round(1, 2), 1);
        assert_eq!(div_round(-1, 2), -1);
        assert_eq!(div_round(3, 2), 2);
        assert_eq!(div_round(-3, 2), -2);
        assert_eq!(div_round(5, 3), 2);
        assert_eq!(div_round(-5, 3), -2);
        assert_eq!(div_round(0, 7), 0);
    }

    #[test]
    fn saturation_is_the_spec_and_debug_asserts() {
        // |amount| ≤ 1e15 cents and |rate| ≤ 10_000 bps is the design envelope (O3).
        let big = i64::MAX / 2;
        expect_saturating(|| mul_bps(big, Bps(10_000)), big);
        expect_saturating(|| mul_bps(i64::MAX, Bps(20_000)), i64::MAX);
        expect_saturating(|| mul_bps(i64::MAX, Bps(-20_000)), i64::MIN);
        expect_saturating(|| mul_q32(i64::MAX, i64::MAX), i64::MAX);
        expect_saturating(|| mul_micro(i64::MAX, Micro(i64::MAX)), i64::MAX);
    }

    #[test]
    fn div_round_rejects_non_positive_denominator() {
        let outcome = std::panic::catch_unwind(|| div_round(1, 0));
        match outcome {
            Ok(v) => assert!(v == i64::MAX || v == i64::MIN),
            Err(_) => {
                if !cfg!(debug_assertions) {
                    panic!("div_round must only assert on den <= 0 in debug builds");
                }
            }
        }
    }

    #[test]
    fn property_matches_wide_reference_inside_envelope() {
        // Deterministic sweep: 2^21 pseudo-random pairs inside the design envelope.
        let mut s = 0x1234_5678_9ABC_DEF0u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..(1 << 20) {
            let amount = ((next() % 2_000_000_000_000_001) as i64) - 1_000_000_000_000_000;
            let rate = ((next() % 20_001) as i64) - 10_000;
            let got = mul_bps(amount, Bps(rate as i32));
            let neg = (amount < 0) ^ (rate < 0);
            let num = (amount as i128).unsigned_abs() * (rate as i128).unsigned_abs();
            let mag = ((num + 5_000) / 10_000) as i128;
            let want = if neg { -(mag as i64) } else { mag as i64 };
            assert_eq!(got, want, "amount={amount} rate={rate}");
        }
    }

    #[test]
    fn wrapper_additions_saturate() {
        assert_eq!(Cents(i64::MAX).saturating_add(Cents(1)), Cents(i64::MAX));
        assert_eq!(Cents(i64::MIN).saturating_sub(Cents(1)), Cents(i64::MIN));
        assert_eq!(Bps(9_000).saturating_add(Bps(2_000)), Bps(11_000));
        assert_eq!(Bps(15_000).clamp(Bps(0), Bps(10_000)), Bps(10_000));
        assert_eq!(Bps(-5).clamp(Bps(0), Bps(10_000)), Bps(0));
        assert_eq!(Micro(5).saturating_sub(Micro(7)), Micro(-2));
    }
}
