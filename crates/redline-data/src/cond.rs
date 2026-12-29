//! Closed predicate vocabulary. The compiler extracts signal keys from these trees once; the
//! runtime evaluates them over a game-supplied view.

use core::fmt;

/// Numeric tag handle resolved at load time. `TagId(0)` is reserved for "world / no country".
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct TagId(pub u16);

/// Maximum predicate nesting accepted by the validator (content skill: predicate depth ≤ 8).
pub const MAX_PREDICATE_DEPTH: u8 = 8;

/// One world condition. `All([])` is true and `Any([])` is false (vacuous truth convention).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    Always,
    Flag { country: TagId, flag: u16 },
    CountryStabilityGte { country: TagId, bps: u16 },
    WorldTensionBetween { lo_bps: u16, hi_bps: u16 },
    HasPosture { country: TagId, posture: u8 },
    Not(Box<Cond>),
    All(Box<[Cond]>),
    Any(Box<[Cond]>),
}

/// Nesting depth of a predicate tree (leaf = 1).
pub fn predicate_depth(cond: &Cond) -> u8 {
    match cond {
        Cond::Always
        | Cond::Flag { .. }
        | Cond::CountryStabilityGte { .. }
        | Cond::WorldTensionBetween { .. }
        | Cond::HasPosture { .. } => 1,
        Cond::Not(inner) => predicate_depth(inner).saturating_add(1),
        Cond::All(items) | Cond::Any(items) => items
            .iter()
            .map(predicate_depth)
            .max()
            .unwrap_or(0)
            .saturating_add(1),
    }
}

/// Validation error for a compiled predicate tree.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CondError {
    TooDeep { depth: u8, max: u8 },
    EmptyCombinator,
    InvertedRange { lo_bps: u16, hi_bps: u16 },
}

impl fmt::Display for CondError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooDeep { depth, max } => write!(f, "predicate depth {depth} exceeds {max}"),
            Self::EmptyCombinator => f.write_str("combinator with no children"),
            Self::InvertedRange { lo_bps, hi_bps } => {
                write!(f, "world tension range {lo_bps}..{hi_bps} is inverted")
            }
        }
    }
}

impl std::error::Error for CondError {}

/// Validate nesting depth, non-empty combinators and numeric ranges.
pub fn validate_predicate(cond: &Cond) -> Result<(), CondError> {
    validate_at(cond, 1)
}

fn validate_at(cond: &Cond, depth: u8) -> Result<(), CondError> {
    if depth > MAX_PREDICATE_DEPTH {
        return Err(CondError::TooDeep {
            depth,
            max: MAX_PREDICATE_DEPTH,
        });
    }
    match cond {
        Cond::Always
        | Cond::Flag { .. }
        | Cond::CountryStabilityGte { .. }
        | Cond::HasPosture { .. } => Ok(()),
        Cond::WorldTensionBetween { lo_bps, hi_bps } => {
            if lo_bps > hi_bps {
                Err(CondError::InvertedRange {
                    lo_bps: *lo_bps,
                    hi_bps: *hi_bps,
                })
            } else {
                Ok(())
            }
        }
        Cond::Not(inner) => validate_at(inner, depth + 1),
        Cond::All(items) | Cond::Any(items) => {
            if items.is_empty() {
                return Err(CondError::EmptyCombinator);
            }
            for c in items.iter() {
                validate_at(c, depth + 1)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nest(depth: u8) -> Cond {
        let mut c = Cond::Always;
        for _ in 1..depth {
            c = Cond::Not(Box::new(c));
        }
        c
    }

    #[test]
    fn depth_counts_leaves_as_one_and_caps_at_eight() {
        assert_eq!(predicate_depth(&Cond::Always), 1);
        assert_eq!(predicate_depth(&nest(8)), 8);
        assert!(validate_predicate(&nest(8)).is_ok());
        assert_eq!(
            validate_predicate(&nest(9)),
            Err(CondError::TooDeep {
                depth: 9,
                max: MAX_PREDICATE_DEPTH
            })
        );
    }

    #[test]
    fn combinators_need_children_and_ranges_must_be_ordered() {
        assert_eq!(
            validate_predicate(&Cond::All(Box::new([]))),
            Err(CondError::EmptyCombinator)
        );
        assert_eq!(
            validate_predicate(&Cond::Any(Box::new([]))),
            Err(CondError::EmptyCombinator)
        );
        let bad = Cond::WorldTensionBetween {
            lo_bps: 6_000,
            hi_bps: 4_000,
        };
        assert_eq!(
            validate_predicate(&bad),
            Err(CondError::InvertedRange {
                lo_bps: 6_000,
                hi_bps: 4_000
            })
        );
        let good = Cond::All(Box::new([
            Cond::Flag {
                country: TagId(1),
                flag: 7,
            },
            Cond::WorldTensionBetween {
                lo_bps: 1_000,
                hi_bps: 6_000,
            },
        ]));
        assert!(validate_predicate(&good).is_ok());
        assert_eq!(predicate_depth(&good), 2);
    }
}
