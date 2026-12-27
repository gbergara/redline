//! Keyed RNG substreams (contract D5): every draw comes from
//! `substream(seed, tick, actor, purpose)`. There is no global cursor, so adding a draw for one
//! actor can never move another actor's sequence.

/// Purpose tag for the RNG substreams. Values are stable forever: they are part of the replay contract.
pub const PURP_FRONT_COMBAT: u16 = 1; // per front segment per day
pub const PURP_EVENT_HAZARD: u16 = 2; // per event per cadence slot (paper §07)
pub const PURP_AI_TIEBREAK: u16 = 3; // per AI action evaluation
pub const PURP_UN_VOTE: u16 = 4; // per member per ballot

/// The 64-bit SplitMix64 mixer (pure function).
#[inline]
pub fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Stateful SplitMix64 step, used only to expand a seed into stream state.
#[inline]
fn splitmix_next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// xoshiro256** stream seeded by SplitMix64. All state is local to the value: clone it to fork.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamRng {
    s: [u64; 4],
}

impl StreamRng {
    /// Expand a 64-bit seed into four non-zero state words with SplitMix64.
    pub fn from_seed(seed: u64) -> Self {
        let mut x = seed;
        let mut s = [
            splitmix_next(&mut x),
            splitmix_next(&mut x),
            splitmix_next(&mut x),
            splitmix_next(&mut x),
        ];
        if s == [0; 4] {
            s[0] = 0x9E37_79B9_7F4A_7C15;
        }
        Self { s }
    }

    /// Next 64-bit word (xoshiro256**).
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Next 32-bit word (top half of the 64-bit output).
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Uniform integer in `0..bound` (unbiased, rejection sampling). `bound == 0` yields `0`.
    #[inline]
    pub fn next_below(&mut self, bound: u64) -> u64 {
        if bound <= 1 {
            return 0;
        }
        // Reject the low `2^64 mod bound` values so every residue is equally likely.
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let r = self.next_u64();
            if r >= threshold {
                return r % bound;
            }
        }
    }

    /// Fixed-point roll in `0..10_000` — never a float.
    #[inline]
    pub fn roll_bps(&mut self) -> crate::fixed::Bps {
        crate::fixed::Bps(self.next_below(10_000) as i32)
    }

    /// True with probability `p_bps / 10_000`; `p <= 0` never fires, `p >= 10_000` always fires.
    #[inline]
    pub fn chance(&mut self, p_bps: crate::fixed::Bps) -> bool {
        if p_bps.0 <= 0 {
            return false;
        }
        if p_bps.0 >= 10_000 {
            return true;
        }
        (self.next_below(10_000) as i32) < p_bps.0
    }
}

/// Keyed substream: `substream(seed, tick, actor, purpose)` (paper §05).
#[inline]
pub fn substream(seed: u64, tick: u64, actor: u32, purpose: u16) -> StreamRng {
    let mut h = seed ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h = mix64(h ^ ((actor as u64) << 32) ^ (purpose as u64));
    StreamRng::from_seed(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_sequence_is_stable() {
        // Locked output: changing the generator or the keying formula breaks every replay.
        let mut rng = substream(42, 0, 0, 0);
        let got: Vec<u64> = (0..4).map(|_| rng.next_u64()).collect();
        assert_eq!(
            got,
            vec![
                1_865_750_160_070_900_731,
                6_791_145_067_590_612_263,
                14_118_064_813_682_728_970,
                9_635_752_540_451_604_334,
            ]
        );
    }

    #[test]
    fn key_components_fully_separate_streams() {
        let mut base = substream(7, 100, 3, PURP_FRONT_COMBAT);
        let first = base.next_u64();
        for (seed, tick, actor, purpose) in [
            (8, 100, 3, PURP_FRONT_COMBAT),
            (7, 101, 3, PURP_FRONT_COMBAT),
            (7, 100, 4, PURP_FRONT_COMBAT),
            (7, 100, 3, PURP_EVENT_HAZARD),
        ] {
            let mut other = substream(seed, tick, actor, purpose);
            assert_ne!(other.next_u64(), first);
        }
    }

    #[test]
    fn one_actor_drawing_never_moves_another() {
        let mut a = substream(99, 10, 1, PURP_AI_TIEBREAK);
        let mut b = substream(99, 10, 2, PURP_AI_TIEBREAK);
        let mut probe = b.clone();
        let b_before: Vec<u64> = (0..8).map(|_| probe.next_u64()).collect();
        for _ in 0..1_000 {
            let _ = a.next_u64();
        }
        let b_after: Vec<u64> = (0..8).map(|_| b.next_u64()).collect();
        assert_eq!(b_before, b_after);
    }

    #[test]
    fn next_below_is_in_range_and_covers_small_bounds() {
        let mut rng = substream(1, 2, 3, 4);
        for bound in [0u64, 1, 2, 3, 7, 10, 10_000] {
            let mut seen_zero = false;
            for _ in 0..2_000 {
                let v = rng.next_below(bound);
                assert!(v < bound.max(1));
                seen_zero |= v == 0;
            }
            if bound > 0 {
                assert!(seen_zero);
            }
        }
    }

    #[test]
    fn chance_respects_saturation() {
        let mut rng = substream(5, 5, 5, 5);
        for _ in 0..100 {
            assert!(!rng.chance(crate::Bps(0)));
            assert!(rng.chance(crate::Bps(10_000)));
        }
        let hits = (0..10_000)
            .filter(|_| rng.chance(crate::Bps(2_500)))
            .count();
        assert!((2_300..2_700).contains(&hits), "hits={hits}");
    }
}
