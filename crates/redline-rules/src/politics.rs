//! Politics core (Appendix B card 5): ideology groups + subideologies, coalition cost/refund
//! rules, 23 internal-faction archetypes with opinion tiers and election funding, ~12 core
//! laws and seat allocation by largest remainder with a threshold.
//!
//! Every calibrated constant is recorded in `docs/provenance.md` under `POLITICS.*` and locked
//! by `tests/parity_politics.rs`.

use dzygar_core::div_round;
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::influence::NO_TICK;
use crate::world::World;

/// Five ideology groups (paper §02 politics row).
pub const IDEOLOGY_GROUP_COUNT: usize = 5;
pub const IDEOLOGY_GROUPS: [&str; IDEOLOGY_GROUP_COUNT] = [
    "market_liberal",
    "social_democratic",
    "conservative",
    "nationalist",
    "socialist",
];

/// 24 data-driven subideologies.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SubideologyDef {
    pub id: u8,
    pub key: &'static str,
    pub group: u8,
}

pub const SUBIDEOLOGY_COUNT: usize = 24;
pub const SUBIDEOLOGIES: [SubideologyDef; SUBIDEOLOGY_COUNT] = [
    SubideologyDef {
        id: 0,
        key: "free_market",
        group: 0,
    },
    SubideologyDef {
        id: 1,
        key: "ordoliberal",
        group: 0,
    },
    SubideologyDef {
        id: 2,
        key: "classical_liberal",
        group: 0,
    },
    SubideologyDef {
        id: 3,
        key: "civic_reform",
        group: 0,
    },
    SubideologyDef {
        id: 4,
        key: "technocratic_liberal",
        group: 0,
    },
    SubideologyDef {
        id: 5,
        key: "social_democratic",
        group: 1,
    },
    SubideologyDef {
        id: 6,
        key: "labour_solidarity",
        group: 1,
    },
    SubideologyDef {
        id: 7,
        key: "green_social",
        group: 1,
    },
    SubideologyDef {
        id: 8,
        key: "cooperative_socialist",
        group: 1,
    },
    SubideologyDef {
        id: 9,
        key: "progressive_centre",
        group: 1,
    },
    SubideologyDef {
        id: 10,
        key: "christian_democratic",
        group: 2,
    },
    SubideologyDef {
        id: 11,
        key: "fiscal_conservative",
        group: 2,
    },
    SubideologyDef {
        id: 12,
        key: "one_nation",
        group: 2,
    },
    SubideologyDef {
        id: 13,
        key: "agrarian_conservative",
        group: 2,
    },
    SubideologyDef {
        id: 14,
        key: "constitutionalist",
        group: 2,
    },
    SubideologyDef {
        id: 15,
        key: "national_conservative",
        group: 3,
    },
    SubideologyDef {
        id: 16,
        key: "populist_right",
        group: 3,
    },
    SubideologyDef {
        id: 17,
        key: "sovereignty_first",
        group: 3,
    },
    SubideologyDef {
        id: 18,
        key: "militarist_national",
        group: 3,
    },
    SubideologyDef {
        id: 19,
        key: "regionalist_right",
        group: 3,
    },
    SubideologyDef {
        id: 20,
        key: "democratic_socialist",
        group: 4,
    },
    SubideologyDef {
        id: 21,
        key: "marxist_left",
        group: 4,
    },
    SubideologyDef {
        id: 22,
        key: "workers_front",
        group: 4,
    },
    SubideologyDef {
        id: 23,
        key: "eco_socialist",
        group: 4,
    },
];

/// Group-to-group ideological distance in bps (symmetric, 0..=10 000).
pub const GROUP_DISTANCE_BPS: [[i32; IDEOLOGY_GROUP_COUNT]; IDEOLOGY_GROUP_COUNT] = [
    [0, 1_500, 3_500, 5_500, 4_500],
    [1_500, 0, 2_500, 6_000, 3_000],
    [3_500, 2_500, 0, 3_500, 7_000],
    [5_500, 6_000, 3_500, 0, 8_500],
    [4_500, 3_000, 7_000, 8_500, 0],
];
/// Distance between two distinct subideologies inside one group.
pub const SAME_GROUP_SUBIDEO_DISTANCE_BPS: i32 = 1_000;
pub const MAX_IDEOLOGY_DISTANCE_BPS: i32 = 10_000;

#[inline]
pub fn subideology_group(subideology: u8) -> u8 {
    SUBIDEOLOGIES
        .get(subideology as usize)
        .map_or(2, |d| d.group)
}

/// Coalition distance between two subideologies in bps (0 same subideology, 1 000 within a
/// group, otherwise the symmetric group matrix value).
pub fn ideology_distance_bps(a: u8, b: u8) -> i32 {
    if a == b {
        return 0;
    }
    let ga = subideology_group(a);
    let gb = subideology_group(b);
    if ga == gb {
        SAME_GROUP_SUBIDEO_DISTANCE_BPS
    } else {
        GROUP_DISTANCE_BPS[ga as usize][gb as usize]
    }
}

/// Coalition constants (Appendix B card 5).
pub const PARTY_SLOTS: usize = 4;
/// Default seat threshold: 5% of the legislature.
pub const SEAT_THRESHOLD_BPS: u16 = 500;
/// Must EXCEED 50% of seats to govern (5000 exactly is not a majority).
pub const COALITION_MAJORITY_BPS: u16 = 5_000;
/// Dismissal refunds 75% of the invite cost paid.
pub const COALITION_REFUND_BPS: i32 = 7_500;
/// Invite cost: `round(seat_share_bps × (40 000 + 16 × distance_bps) / 100 000)`.
/// 5% close partner (distance 0) = 200 PP; 20% distant partner (distance 10 000) = 4000 PP.
pub const COALITION_COST_BASE_NUM: i64 = 40_000;
pub const COALITION_COST_DISTANCE_FACTOR: i64 = 16;
pub const COALITION_COST_DEN: i64 = 100_000;

/// Invite cost in PP for a partner with `seat_share_bps` and `distance_bps`.
pub fn coalition_invite_cost_pp(seat_share_bps: u16, distance_bps: i32) -> i32 {
    let share = i64::from(seat_share_bps.min(10_000));
    let dist = i64::from(distance_bps.clamp(0, MAX_IDEOLOGY_DISTANCE_BPS));
    let num = share.saturating_mul(COALITION_COST_BASE_NUM + COALITION_COST_DISTANCE_FACTOR * dist);
    let cost = (num + COALITION_COST_DEN / 2) / COALITION_COST_DEN;
    cost.clamp(0, i64::from(i32::MAX)) as i32
}

/// 75% refund on dismissal, rounded half away from zero.
pub fn coalition_dismiss_refund_pp(paid_pp: i32) -> i32 {
    if paid_pp <= 0 {
        return 0;
    }
    div_round(i64::from(paid_pp) * i64::from(COALITION_REFUND_BPS), 10_000) as i32
}

/// Internal-faction constants (card 5).
pub const FACTION_ARCHETYPE_COUNT: usize = 23;
pub const FACTION_SLOTS: usize = 3;
pub const FACTION_SEAT_PP_COST: i32 = 1_500;
pub const FACTION_OPINION_MIN: u8 = 0;
pub const FACTION_OPINION_MAX: u8 = 100;
pub const FACTION_OPINION_NEUTRAL: u8 = 50;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FactionDef {
    /// 1-based archetype id stored in the country's faction slots.
    pub id: u8,
    pub key: &'static str,
    pub preferred_group: u8,
}

pub const FACTIONS: [FactionDef; FACTION_ARCHETYPE_COUNT] = [
    FactionDef {
        id: 1,
        key: "industrialists",
        preferred_group: 0,
    },
    FactionDef {
        id: 2,
        key: "labour_unions",
        preferred_group: 1,
    },
    FactionDef {
        id: 3,
        key: "agrarian_league",
        preferred_group: 2,
    },
    FactionDef {
        id: 4,
        key: "military_officers",
        preferred_group: 3,
    },
    FactionDef {
        id: 5,
        key: "religious_conservatives",
        preferred_group: 2,
    },
    FactionDef {
        id: 6,
        key: "regional_autonomists",
        preferred_group: 3,
    },
    FactionDef {
        id: 7,
        key: "technocrats",
        preferred_group: 0,
    },
    FactionDef {
        id: 8,
        key: "civil_service",
        preferred_group: 2,
    },
    FactionDef {
        id: 9,
        key: "small_business",
        preferred_group: 0,
    },
    FactionDef {
        id: 10,
        key: "state_media",
        preferred_group: 3,
    },
    FactionDef {
        id: 11,
        key: "student_movement",
        preferred_group: 1,
    },
    FactionDef {
        id: 12,
        key: "veterans",
        preferred_group: 3,
    },
    FactionDef {
        id: 13,
        key: "security_services",
        preferred_group: 3,
    },
    FactionDef {
        id: 14,
        key: "energy_sector",
        preferred_group: 0,
    },
    FactionDef {
        id: 15,
        key: "transport_workers",
        preferred_group: 1,
    },
    FactionDef {
        id: 16,
        key: "health_professionals",
        preferred_group: 1,
    },
    FactionDef {
        id: 17,
        key: "educators",
        preferred_group: 1,
    },
    FactionDef {
        id: 18,
        key: "judiciary",
        preferred_group: 2,
    },
    FactionDef {
        id: 19,
        key: "central_bank",
        preferred_group: 0,
    },
    FactionDef {
        id: 20,
        key: "exporters",
        preferred_group: 0,
    },
    FactionDef {
        id: 21,
        key: "importers",
        preferred_group: 2,
    },
    FactionDef {
        id: 22,
        key: "minority_communities",
        preferred_group: 4,
    },
    FactionDef {
        id: 23,
        key: "environmentalists",
        preferred_group: 4,
    },
];

/// Opinion tier boundaries from card 5: `<20 hostile, 20–39 negative, 40–60 indifferent,
/// 61–79 positive, ≥80 enthusiastic`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FactionTier {
    Hostile,
    Negative,
    Indifferent,
    Positive,
    Enthusiastic,
}

pub fn faction_tier(opinion: u8) -> FactionTier {
    match opinion {
        0..=19 => FactionTier::Hostile,
        20..=39 => FactionTier::Negative,
        40..=60 => FactionTier::Indifferent,
        61..=79 => FactionTier::Positive,
        _ => FactionTier::Enthusiastic,
    }
}

/// Election funding contribution by opinion tier: −2 / −1 / 0 / +1 / +2.
pub fn faction_election_funding(opinion: u8) -> i32 {
    match faction_tier(opinion) {
        FactionTier::Hostile => -2,
        FactionTier::Negative => -1,
        FactionTier::Indifferent => 0,
        FactionTier::Positive => 1,
        FactionTier::Enthusiastic => 2,
    }
}

/// Monthly faction opinion decay toward neutral 50 (clamped 0..=100).
pub fn faction_monthly_drift(opinion: u8) -> u8 {
    if opinion < FACTION_OPINION_NEUTRAL {
        (opinion + 1).min(FACTION_OPINION_NEUTRAL)
    } else if opinion > FACTION_OPINION_NEUTRAL {
        (opinion - 1).max(FACTION_OPINION_NEUTRAL)
    } else {
        FACTION_OPINION_NEUTRAL
    }
}

/// ~12 core laws with 2–4 stances each (card 5 / §02 laws row).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LawStance {
    pub key: &'static str,
    pub stability_per_month_bps: i32,
    pub war_support_per_month_bps: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LawDef {
    pub key: &'static str,
    /// Ideology groups whose parties may unlock this law (bit = group index).
    pub allowed_group_mask: u8,
    pub cost_pp: i32,
    pub lockout_days: u64,
    pub stances: &'static [LawStance],
}

const S0: LawStance = LawStance {
    key: "a",
    stability_per_month_bps: 0,
    war_support_per_month_bps: 0,
};

pub const LAW_COUNT: usize = 12;
pub const LAWS: [LawDef; LAW_COUNT] = [
    LawDef {
        key: "fiscal_rule",
        allowed_group_mask: 0b1_1111,
        cost_pp: 80,
        lockout_days: 180,
        stances: &[
            LawStance {
                key: "strict",
                stability_per_month_bps: -10,
                ..S0
            },
            LawStance {
                key: "flexible",
                ..S0
            },
            LawStance {
                key: "loose",
                stability_per_month_bps: 10,
                ..S0
            },
        ],
    },
    LawDef {
        key: "tax_structure",
        allowed_group_mask: 0b1_1111,
        cost_pp: 90,
        lockout_days: 180,
        stances: &[
            LawStance {
                key: "flat",
                stability_per_month_bps: -10,
                ..S0
            },
            LawStance {
                key: "progressive",
                stability_per_month_bps: 15,
                ..S0
            },
            LawStance {
                key: "consumption",
                stability_per_month_bps: 5,
                ..S0
            },
        ],
    },
    LawDef {
        key: "labour_market",
        allowed_group_mask: 0b1_0111,
        cost_pp: 80,
        lockout_days: 150,
        stances: &[
            LawStance {
                key: "flexible",
                stability_per_month_bps: -10,
                ..S0
            },
            LawStance {
                key: "protected",
                stability_per_month_bps: 15,
                ..S0
            },
            LawStance {
                key: "sectoral",
                stability_per_month_bps: 5,
                ..S0
            },
        ],
    },
    LawDef {
        key: "welfare_state",
        allowed_group_mask: 0b1_1111,
        cost_pp: 100,
        lockout_days: 240,
        stances: &[
            LawStance {
                key: "minimal",
                stability_per_month_bps: -15,
                ..S0
            },
            LawStance {
                key: "standard",
                ..S0
            },
            LawStance {
                key: "universal",
                stability_per_month_bps: 20,
                ..S0
            },
        ],
    },
    LawDef {
        key: "immigration_policy",
        allowed_group_mask: 0b1_1111,
        cost_pp: 70,
        lockout_days: 120,
        stances: &[
            LawStance {
                key: "open",
                stability_per_month_bps: 5,
                ..S0
            },
            LawStance {
                key: "managed",
                ..S0
            },
            LawStance {
                key: "restrictive",
                stability_per_month_bps: -5,
                ..S0
            },
        ],
    },
    LawDef {
        key: "energy_policy",
        allowed_group_mask: 0b1_1111,
        cost_pp: 90,
        lockout_days: 180,
        stances: &[
            LawStance {
                key: "market",
                ..S0
            },
            LawStance {
                key: "mixed",
                stability_per_month_bps: 5,
                ..S0
            },
            LawStance {
                key: "strategic",
                stability_per_month_bps: 10,
                ..S0
            },
        ],
    },
    LawDef {
        key: "defence_posture",
        allowed_group_mask: 0b1_1101,
        cost_pp: 100,
        lockout_days: 180,
        stances: &[
            LawStance {
                key: "reserve",
                war_support_per_month_bps: -10,
                ..S0
            },
            LawStance {
                key: "balanced",
                ..S0
            },
            LawStance {
                key: "expeditionary",
                war_support_per_month_bps: 15,
                ..S0
            },
        ],
    },
    LawDef {
        key: "civil_liberties",
        allowed_group_mask: 0b1_1111,
        cost_pp: 80,
        lockout_days: 150,
        stances: &[
            LawStance {
                key: "secured",
                stability_per_month_bps: -10,
                ..S0
            },
            LawStance {
                key: "balanced",
                ..S0
            },
            LawStance {
                key: "emergency",
                stability_per_month_bps: 15,
                war_support_per_month_bps: 10,
            },
        ],
    },
    LawDef {
        key: "education_model",
        allowed_group_mask: 0b1_1111,
        cost_pp: 70,
        lockout_days: 120,
        stances: &[
            LawStance {
                key: "public",
                stability_per_month_bps: 10,
                ..S0
            },
            LawStance { key: "mixed", ..S0 },
            LawStance {
                key: "vocational",
                stability_per_month_bps: 5,
                ..S0
            },
        ],
    },
    LawDef {
        key: "health_system",
        allowed_group_mask: 0b1_1111,
        cost_pp: 90,
        lockout_days: 180,
        stances: &[
            LawStance {
                key: "public",
                stability_per_month_bps: 15,
                ..S0
            },
            LawStance {
                key: "insurance",
                stability_per_month_bps: 5,
                ..S0
            },
            LawStance { key: "mixed", ..S0 },
        ],
    },
    LawDef {
        key: "trade_policy",
        allowed_group_mask: 0b1_1111,
        cost_pp: 80,
        lockout_days: 150,
        stances: &[
            LawStance {
                key: "open",
                stability_per_month_bps: 10,
                ..S0
            },
            LawStance {
                key: "managed",
                ..S0
            },
            LawStance {
                key: "protective",
                stability_per_month_bps: -5,
                ..S0
            },
        ],
    },
    LawDef {
        key: "regional_governance",
        allowed_group_mask: 0b1_1111,
        cost_pp: 75,
        lockout_days: 120,
        stances: &[
            LawStance {
                key: "centralized",
                stability_per_month_bps: 5,
                ..S0
            },
            LawStance {
                key: "federal",
                stability_per_month_bps: 10,
                ..S0
            },
            LawStance {
                key: "local",
                stability_per_month_bps: 5,
                ..S0
            },
        ],
    },
];

/// Stance effect constants used by the monthly politics phase (card 5 / §02 laws row).
pub const UN_MEMBER_STABILITY_BONUS_BPS: i32 = 100;
pub const NON_GOVERNING_STABILITY_PENALTY_BPS: i32 = 50;

#[inline]
pub fn coalition_seats_bps(world: &World, slot: usize) -> u16 {
    let seats = world.countries.party_seats_bps[slot];
    let mask = world.countries.coalition_mask[slot];
    let mut total = 0u16;
    for (p, seat) in seats.iter().enumerate() {
        if mask & (1u8 << p) != 0 {
            total = total.saturating_add(*seat);
        }
    }
    total
}

/// Must strictly exceed 50% of seats to govern.
#[inline]
pub fn coalition_governs_seats(seats_bps: u16) -> bool {
    seats_bps > COALITION_MAJORITY_BPS
}

#[inline]
pub fn coalition_governs(world: &World, slot: usize) -> bool {
    coalition_governs_seats(coalition_seats_bps(world, slot))
}

/// Invite a coalition partner. Validation: country → party range → not already invited →
/// threshold eligible → PP cost → mutate.
pub fn invite_coalition(
    world: &mut World,
    country: CountryId,
    party: u8,
) -> Result<i32, RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    if party as usize >= PARTY_SLOTS {
        return Err(RejectCode::OutOfRange);
    }
    let slot = country.slot();
    let bit = 1u8 << party;
    if world.countries.coalition_mask[slot] & bit != 0 {
        return Err(RejectCode::AlreadyActive);
    }
    let seats = world.countries.party_seats_bps[slot][party as usize];
    if seats < SEAT_THRESHOLD_BPS {
        return Err(RejectCode::GateClosed);
    }
    let ruling_sub = world.countries.party_subideo[slot][0];
    let partner_sub = world.countries.party_subideo[slot][party as usize];
    let distance = ideology_distance_bps(ruling_sub, partner_sub);
    let cost = coalition_invite_cost_pp(seats, distance);
    if world.countries.pp[slot] < cost {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(cost);
    c.coalition_mask[slot] |= bit;
    c.coalition_cost_paid[slot][party as usize] = cost;
    c.dirty.set(slot as u32);
    Ok(cost)
}

/// Dismiss a coalition partner with a 75% refund of the invite cost paid. Party 0 (the ruling
/// party) cannot be dismissed; dismissing a partner that is not in the coalition is refused.
pub fn dismiss_coalition(
    world: &mut World,
    country: CountryId,
    party: u8,
) -> Result<i32, RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    if party as usize >= PARTY_SLOTS {
        return Err(RejectCode::OutOfRange);
    }
    if party == 0 {
        return Err(RejectCode::GateClosed);
    }
    let slot = country.slot();
    let bit = 1u8 << party;
    if world.countries.coalition_mask[slot] & bit == 0 {
        return Err(RejectCode::InvalidTarget);
    }
    let paid = world.countries.coalition_cost_paid[slot][party as usize].max(0);
    let refund = coalition_dismiss_refund_pp(paid);
    let c = &mut world.countries;
    c.coalition_mask[slot] &= !bit;
    c.coalition_cost_paid[slot][party as usize] = 0;
    c.pp[slot] = c.pp[slot].saturating_add(refund).clamp(0, 5_000);
    c.dirty.set(slot as u32);
    Ok(refund)
}

/// Seat one of the 23 faction archetypes (1500 PP, max 3 active slots, neutral opinion 50).
pub fn seat_faction(
    world: &mut World,
    country: CountryId,
    archetype: u8,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    if archetype == 0 || archetype as usize > FACTION_ARCHETYPE_COUNT {
        return Err(RejectCode::OutOfRange);
    }
    let slot = country.slot();
    let ids = world.countries.faction_id[slot];
    if ids.contains(&archetype) {
        return Err(RejectCode::AlreadyActive);
    }
    let Some(free) = ids.iter().position(|id| *id == 0) else {
        return Err(RejectCode::SlotsFull);
    };
    if world.countries.pp[slot] < FACTION_SEAT_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(FACTION_SEAT_PP_COST);
    c.faction_id[slot][free] = archetype;
    c.faction_opinion[slot][free] = FACTION_OPINION_NEUTRAL;
    c.dirty.set(slot as u32);
    Ok(())
}

/// Free a faction slot (no PP refund; the archetype can be re-seated later).
pub fn dismiss_faction(
    world: &mut World,
    country: CountryId,
    slot_index: u8,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    if slot_index as usize >= FACTION_SLOTS {
        return Err(RejectCode::OutOfRange);
    }
    let slot = country.slot();
    if world.countries.faction_id[slot][slot_index as usize] == 0 {
        return Err(RejectCode::InvalidTarget);
    }
    let c = &mut world.countries;
    c.faction_id[slot][slot_index as usize] = 0;
    c.faction_opinion[slot][slot_index as usize] = 0;
    c.dirty.set(slot as u32);
    Ok(())
}

/// Sum of election funding contributions of a country's active factions (−6..=+6).
pub fn campaign_funding_total(world: &World, slot: usize) -> i32 {
    let ids = world.countries.faction_id[slot];
    let ops = world.countries.faction_opinion[slot];
    let mut total = 0;
    for i in 0..FACTION_SLOTS {
        if ids[i] != 0 {
            total += faction_election_funding(ops[i]);
        }
    }
    total
}

/// Whether a law is unlocked by the ruling party's ideology or any invited coalition partner.
pub fn law_unlocked(world: &World, slot: usize, law: usize) -> bool {
    let Some(def) = LAWS.get(law) else {
        return false;
    };
    let mask = world.countries.coalition_mask[slot];
    for (p, sub) in world.countries.party_subideo[slot].iter().enumerate() {
        if mask & (1u8 << p) == 0 {
            continue;
        }
        let group = subideology_group(*sub);
        if def.allowed_group_mask & (1u8 << group) != 0 {
            return true;
        }
    }
    // Ruling country group always counts even if the party table wasn't populated.
    let group = world.countries.ideology_group[slot];
    group < IDEOLOGY_GROUP_COUNT as u8 && def.allowed_group_mask & (1u8 << group) != 0
}

/// Summed monthly law stance effects (stability, war support) for a country.
pub fn law_monthly_effects(world: &World, slot: usize) -> (i32, i32) {
    let stances = world.countries.law_stance[slot];
    let mut stab = 0i32;
    let mut ws = 0i32;
    for (law, def) in LAWS.iter().enumerate() {
        let stance = stances[law] as usize;
        if let Some(s) = def.stances.get(stance) {
            stab = stab.saturating_add(s.stability_per_month_bps);
            ws = ws.saturating_add(s.war_support_per_month_bps);
        }
    }
    (stab, ws)
}

/// Change a law stance: range → unlock by ideology/coalition → not already → cooldown → PP.
pub fn change_law(
    world: &mut World,
    country: CountryId,
    law: u8,
    stance: u8,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let def = LAWS.get(law as usize).ok_or(RejectCode::OutOfRange)?;
    if stance as usize >= def.stances.len() {
        return Err(RejectCode::OutOfRange);
    }
    let slot = country.slot();
    if !law_unlocked(world, slot, law as usize) {
        return Err(RejectCode::GateClosed);
    }
    if world.countries.law_stance[slot][law as usize] == stance {
        return Err(RejectCode::AlreadyActive);
    }
    let last = world.countries.law_changed_tick[slot][law as usize];
    if last != NO_TICK && tick < last.saturating_add(def.lockout_days) {
        return Err(RejectCode::CooldownActive);
    }
    if world.countries.pp[slot] < def.cost_pp {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(def.cost_pp);
    c.law_stance[slot][law as usize] = stance;
    c.law_changed_tick[slot][law as usize] = tick;
    c.dirty.set(slot as u32);
    Ok(())
}

/// Allocate seats (returned as bps of total seats, summing to 10 000) from raw party votes
/// using a largest-remainder method with a threshold. Parties below `threshold_bps` get 0;
/// votes for excluded parties do not count in the divisor. Deterministic tie-break: lower
/// party index wins. Returns all-zero when no party crosses the threshold.
pub fn allocate_seats_bps(votes: &[u32; PARTY_SLOTS], threshold_bps: u16) -> [u16; PARTY_SLOTS] {
    let total_votes: u64 = votes.iter().map(|v| u64::from(*v)).sum();
    if total_votes == 0 {
        return [0; PARTY_SLOTS];
    }
    let mut eligible_votes: u64 = 0;
    let mut eligible = [false; PARTY_SLOTS];
    for (i, v) in votes.iter().enumerate() {
        let v = u64::from(*v);
        // v / total >= threshold_bps / 10000  ⇔  v × 10000 >= total × threshold_bps
        if v.saturating_mul(10_000) >= total_votes.saturating_mul(u64::from(threshold_bps)) && v > 0
        {
            eligible[i] = true;
            eligible_votes += v;
        }
    }
    if eligible_votes == 0 {
        return [0; PARTY_SLOTS];
    }
    const TOTAL_SEATS_BPS: u64 = 10_000;
    let mut seats = [0u64; PARTY_SLOTS];
    let mut remainders = [(0u64, 0usize); PARTY_SLOTS];
    let mut assigned = 0u64;
    for i in 0..PARTY_SLOTS {
        if !eligible[i] {
            remainders[i] = (0, i);
            continue;
        }
        let num = u64::from(votes[i]).saturating_mul(TOTAL_SEATS_BPS);
        let exact = num / eligible_votes;
        let rem = num % eligible_votes;
        seats[i] = exact;
        assigned += exact;
        remainders[i] = (rem, i);
    }
    let mut leftover = TOTAL_SEATS_BPS.saturating_sub(assigned);
    while leftover > 0 {
        // Pick the eligible party with the largest remainder; tie-break lower index.
        let mut best = None;
        for i in 0..PARTY_SLOTS {
            if !eligible[i] {
                continue;
            }
            let (rem, idx) = remainders[i];
            match best {
                None => best = Some((rem, idx)),
                Some((brem, bidx)) => {
                    if rem > brem || (rem == brem && idx < bidx) {
                        best = Some((rem, idx));
                    }
                }
            }
        }
        let Some((_, idx)) = best else { break };
        seats[idx] += 1;
        // This party's remainder is consumed; prevent it winning again in the same round.
        remainders[idx] = (0, usize::MAX - idx);
        leftover -= 1;
        if leftover > PARTY_SLOTS as u64 {
            // Safe guard for inconsistent state; cannot normally happen.
            break;
        }
    }
    [
        seats[0] as u16,
        seats[1] as u16,
        seats[2] as u16,
        seats[3] as u16,
    ]
}

/// Monthly faction opinion drift for one country (applied in the politics phase).
pub fn drift_faction_opinions(world: &mut World, slot: usize) {
    let ids = world.countries.faction_id[slot];
    let mut ops = world.countries.faction_opinion[slot];
    for i in 0..FACTION_SLOTS {
        if ids[i] != 0 {
            ops[i] = faction_monthly_drift(ops[i]);
        }
    }
    world.countries.faction_opinion[slot] = ops;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_have_the_card_tabulated_sizes() {
        assert_eq!(IDEOLOGY_GROUPS.len(), 5);
        assert_eq!(SUBIDEOLOGIES.len(), 24);
        assert_eq!(FACTIONS.len(), 23);
        assert_eq!(LAWS.len(), 12);
        for d in SUBIDEOLOGIES {
            assert!((d.group as usize) < IDEOLOGY_GROUP_COUNT);
        }
        for (i, f) in FACTIONS.iter().enumerate() {
            assert_eq!(f.id, i as u8 + 1);
        }
        for law in LAWS {
            assert!((2..=4).contains(&law.stances.len()));
        }
    }

    #[test]
    fn cost_reference_points_and_boundaries() {
        assert_eq!(coalition_invite_cost_pp(500, 0), 200);
        assert_eq!(coalition_invite_cost_pp(2_000, 10_000), 4_000);
        assert_eq!(coalition_dismiss_refund_pp(200), 150);
        assert_eq!(coalition_dismiss_refund_pp(4_000), 3_000);
        assert!(!coalition_governs_seats(5_000));
        assert!(coalition_governs_seats(5_001));
    }
}
