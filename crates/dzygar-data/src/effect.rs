//! Closed effect vocabulary (content cannot extend it). Effects are compiled data, applied by
//! the game's phase 08 at the commit barrier; no script, no eval.

use crate::cond::TagId;

/// Which tax a `ChangeTax` effect moves.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TaxKind {
    Corporate,
    Personal,
}

/// One compiled effect. Handles are numeric (`TagId`, modifier/flag ids) resolved at load time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    AddTreasury {
        country: TagId,
        cents: i64,
    },
    ChangeTax {
        country: TagId,
        tax: TaxKind,
        delta_bps: i16,
    },
    AddInfluence {
        from: TagId,
        to: TagId,
        delta_bps: i32,
    },
    AddStability {
        country: TagId,
        delta_bps: i32,
    },
    AddWarSupport {
        country: TagId,
        delta_bps: i32,
    },
    SetFlag {
        country: TagId,
        flag: u16,
    },
    ApplyModifier {
        country: TagId,
        modifier: u16,
        days: u16,
    },
}

impl Effect {
    /// Country whose columns the effect primarily touches (for dirty-bit marking).
    pub const fn primary_country(&self) -> TagId {
        match self {
            Self::AddTreasury { country, .. }
            | Self::ChangeTax { country, .. }
            | Self::AddStability { country, .. }
            | Self::AddWarSupport { country, .. }
            | Self::SetFlag { country, .. }
            | Self::ApplyModifier { country, .. } => *country,
            Self::AddInfluence { to, .. } => *to,
        }
    }
}
