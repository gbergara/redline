//! Diplomacy core (Appendix B cards 6 & 8): NATO-style program, subject ladder and satellite
//! tribute columns, power-rank names and the auto-influence satellite tier refresh.
//!
//! Constants are recorded in `docs/provenance.md` under `DIPLOMACY.*` and locked by
//! `tests/parity_diplomacy.rs`.

use dzygar_core::Bps;
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::influence::{
    RANK_GREAT, RANK_LARGE, RANK_MINOR, RANK_REGIONAL, RANK_SUPERPOWER, SATELLITE_GATE_BPS,
    edge_share,
};
use crate::world::World;

/// Power ranking tiers (0 = strongest; matches `CountryArena::power_rank`).
pub const POWER_RANK_COUNT: usize = 5;
pub const POWER_RANK_KEYS: [&str; POWER_RANK_COUNT] = [
    "superpower",
    "great_power",
    "large_power",
    "regional_power",
    "minor_power",
];
pub const POWER_RANK_ORDER: [u8; POWER_RANK_COUNT] = [
    RANK_SUPERPOWER,
    RANK_GREAT,
    RANK_LARGE,
    RANK_REGIONAL,
    RANK_MINOR,
];

pub fn power_rank_key(rank: u8) -> &'static str {
    POWER_RANK_KEYS
        .get(rank as usize)
        .copied()
        .unwrap_or("minor_power")
}

/// NATO-style program constants (card 8).
pub const NATO_APPLY_PP_COST: i32 = 50;
pub const NATO_PROCESSING_DAYS: u64 = 30;
pub const NATO_REAPPLY_COOLDOWN_DAYS: u64 = 270;
pub const NATO_LEAVE_PP_COST: i32 = 100;
pub const NATO_ARTICLE5_DAYS: u64 = 30;

/// `CountryArena::nato_status` values.
pub const NATO_NONE: u8 = 0;
pub const NATO_PENDING: u8 = 1;
pub const NATO_MEMBER: u8 = 2;

/// Apply to the NATO-style program: open to any eligible state; 50 PP; leader blacklist and
/// 270-day re-apply cooldown block the request.
pub fn nato_apply(world: &mut World, country: CountryId, tick: u64) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    let status = world.countries.nato_status[slot];
    if status == NATO_MEMBER || status == NATO_PENDING {
        return Err(RejectCode::AlreadyActive);
    }
    if world.countries.nato_blacklisted[slot] != 0 {
        return Err(RejectCode::GateClosed);
    }
    if tick < world.countries.nato_reapply_after[slot] {
        return Err(RejectCode::CooldownActive);
    }
    if world.countries.pp[slot] < NATO_APPLY_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(NATO_APPLY_PP_COST);
    c.nato_status[slot] = NATO_PENDING;
    c.nato_applied_tick[slot] = tick;
    c.dirty.set(slot as u32);
    Ok(())
}

/// Leader blacklists a non-member (and cancels any pending application).
pub fn nato_blacklist(
    world: &mut World,
    actor: CountryId,
    target: CountryId,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(actor) || !world.country_slots.is_valid(target) {
        return Err(RejectCode::InvalidTarget);
    }
    if actor.slot() as u32 != world.nato_leader || actor == target {
        return Err(RejectCode::GateClosed);
    }
    let tslot = target.slot();
    if world.countries.nato_status[tslot] == NATO_MEMBER {
        return Err(RejectCode::GateClosed);
    }
    let c = &mut world.countries;
    c.nato_blacklisted[tslot] = 1;
    if c.nato_status[tslot] == NATO_PENDING {
        c.nato_status[tslot] = NATO_NONE;
        c.nato_reapply_after[tslot] = tick.saturating_add(NATO_REAPPLY_COOLDOWN_DAYS);
    }
    c.dirty.set(tslot as u32);
    Ok(())
}

/// Leave the alliance: 100 PP, then a 270-day re-apply cooldown.
pub fn nato_leave(world: &mut World, country: CountryId, tick: u64) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    if world.countries.nato_status[slot] != NATO_MEMBER {
        return Err(RejectCode::GateClosed);
    }
    if world.countries.pp[slot] < NATO_LEAVE_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(NATO_LEAVE_PP_COST);
    c.nato_status[slot] = NATO_NONE;
    c.nato_article5_until[slot] = 0;
    c.nato_reapply_after[slot] = tick.saturating_add(NATO_REAPPLY_COOLDOWN_DAYS);
    c.dirty.set(slot as u32);
    Ok(())
}

/// Does Article 5 apply to this defender? True while the country is a member.
#[inline]
pub fn article5_triggers(world: &World, defender_slot: usize) -> bool {
    world.countries.nato_status[defender_slot] == NATO_MEMBER
}

/// Invoke Article 5 for a member; sets a 30-day active window and requires another member.
pub fn invoke_article5(world: &mut World, country: CountryId, tick: u64) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    if world.countries.nato_status[slot] != NATO_MEMBER {
        return Err(RejectCode::GateClosed);
    }
    let mut other_member = false;
    for s in world.country_slots.iter_alive() {
        let i = s as usize;
        if i != slot && world.countries.nato_status[i] == NATO_MEMBER {
            other_member = true;
            break;
        }
    }
    if !other_member {
        return Err(RejectCode::GateClosed);
    }
    let c = &mut world.countries;
    c.nato_article5_until[slot] = tick.saturating_add(NATO_ARTICLE5_DAYS);
    c.dirty.set(slot as u32);
    Ok(())
}

#[inline]
pub fn article5_active(world: &World, slot: usize, tick: u64) -> bool {
    world.countries.nato_article5_until[slot] > tick
}

/// 30-day processing: pending applicant becomes a member unless blacklisted.
pub fn process_nato_application(world: &mut World, slot: usize, tick: u64) -> bool {
    if world.countries.nato_status[slot] != NATO_PENDING {
        return false;
    }
    if tick < world.countries.nato_applied_tick[slot].saturating_add(NATO_PROCESSING_DAYS) {
        return false;
    }
    let c = &mut world.countries;
    if c.nato_blacklisted[slot] != 0 {
        c.nato_status[slot] = NATO_NONE;
        c.nato_reapply_after[slot] = tick.saturating_add(NATO_REAPPLY_COOLDOWN_DAYS);
    } else {
        c.nato_status[slot] = NATO_MEMBER;
    }
    c.dirty.set(slot as u32);
    true
}

/// Subject ladder tiers (card 8): Associated → Satellite → Puppet → Autonomous.
pub const SUBJECT_INDEPENDENT: u8 = 0;
pub const SUBJECT_ASSOCIATED: u8 = 1;
pub const SUBJECT_SATELLITE: u8 = 2;
pub const SUBJECT_PUPPET: u8 = 3;
pub const SUBJECT_AUTONOMOUS: u8 = 4;
pub const SUBJECT_TIER_COUNT: u8 = 5;
pub const SUBJECT_TIER_KEYS: [&str; SUBJECT_TIER_COUNT as usize] = [
    "independent",
    "associated",
    "satellite",
    "puppet",
    "autonomous",
];

/// Share gates that auto-create subject tiers; satellite at ≥ 81% (8100 bps).
pub const ASSOCIATED_SHARE_GATE_BPS: i32 = 5_000;
pub const SATELLITE_SHARE_GATE_BPS: i32 = 8_100;
/// Make-satellite action cost (authored, locked by fixture).
pub const MAKE_SATELLITE_PP_COST: i32 = 50;

/// Satellite tribute columns (card 8): 25% CIC, 25% MIC, 40% extra trade, −40% trade cost,
/// 70% manpower share, cannot declare war independently.
pub const SAT_CIVILIAN_INDUSTRY_BPS: i32 = 2_500;
pub const SAT_MILITARY_INDUSTRY_BPS: i32 = 2_500;
pub const SAT_EXTRA_TRADE_BPS: i32 = 4_000;
pub const SAT_TRADE_COST_REDUCTION_BPS: i32 = 4_000;
pub const SAT_MANPOWER_SHARE_BPS: i32 = 7_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SubjectTribute {
    pub civilian_industry_bps: i32,
    pub military_industry_bps: i32,
    pub extra_trade_bps: i32,
    pub trade_cost_reduction_bps: i32,
    pub manpower_share_bps: i32,
    pub can_declare_war: bool,
}

impl SubjectTribute {
    pub const NONE: Self = Self {
        civilian_industry_bps: 0,
        military_industry_bps: 0,
        extra_trade_bps: 0,
        trade_cost_reduction_bps: 0,
        manpower_share_bps: 0,
        can_declare_war: true,
    };
}

/// Typed tribute columns by subject tier. Satellite row is the Appendix B card 8 fixture;
/// adjacent tiers are authored clean-room steps of the same ladder.
pub const fn subject_tribute(tier: u8) -> SubjectTribute {
    match tier {
        SUBJECT_INDEPENDENT => SubjectTribute::NONE,
        SUBJECT_ASSOCIATED => SubjectTribute {
            civilian_industry_bps: 500,
            military_industry_bps: 500,
            extra_trade_bps: 1_000,
            trade_cost_reduction_bps: 1_000,
            manpower_share_bps: 2_500,
            can_declare_war: true,
        },
        SUBJECT_SATELLITE => SubjectTribute {
            civilian_industry_bps: SAT_CIVILIAN_INDUSTRY_BPS,
            military_industry_bps: SAT_MILITARY_INDUSTRY_BPS,
            extra_trade_bps: SAT_EXTRA_TRADE_BPS,
            trade_cost_reduction_bps: SAT_TRADE_COST_REDUCTION_BPS,
            manpower_share_bps: SAT_MANPOWER_SHARE_BPS,
            can_declare_war: false,
        },
        SUBJECT_PUPPET => SubjectTribute {
            civilian_industry_bps: 5_000,
            military_industry_bps: 5_000,
            extra_trade_bps: 6_000,
            trade_cost_reduction_bps: 6_000,
            manpower_share_bps: 8_500,
            can_declare_war: false,
        },
        _ => SubjectTribute {
            civilian_industry_bps: 7_500,
            military_industry_bps: 7_500,
            extra_trade_bps: 8_000,
            trade_cost_reduction_bps: 8_000,
            manpower_share_bps: 10_000,
            can_declare_war: false,
        },
    }
}

#[inline]
pub fn subject_can_declare_war(world: &World, slot: usize) -> bool {
    subject_tribute(world.countries.subject_tier[slot]).can_declare_war
}

/// Tier implied by an influence share alone (auto-influence tier refresh).
#[inline]
pub fn tier_for_share(share_bps: Bps) -> u8 {
    if share_bps.0 >= SATELLITE_SHARE_GATE_BPS {
        SUBJECT_SATELLITE
    } else if share_bps.0 >= ASSOCIATED_SHARE_GATE_BPS {
        SUBJECT_ASSOCIATED
    } else {
        SUBJECT_INDEPENDENT
    }
}

/// Auto-influence tier refresh: any target whose share crosses 50% becomes at least Associated
/// and crosses 81% becomes at least Satellite. Only promotes, never downgrades. Returns count
/// of tier changes. Iterates live influence edges (sparse active graph), never all countries.
pub fn refresh_subject_tiers(world: &mut World) -> u32 {
    let mut changes = 0u32;
    let inf = &world.influence;
    for e in 0..inf.owner.len() {
        let raw_target = inf.target[e];
        let target_slot = (raw_target & 0x00FF_FFFF) as usize;
        if target_slot >= world.countries.len() {
            continue;
        }
        let implied = tier_for_share(inf.share_bps[e]);
        if implied > world.countries.subject_tier[target_slot] {
            let owner_slot = inf.owner[e] & 0x00FF_FFFF;
            world.countries.subject_tier[target_slot] = implied;
            world.countries.subject_overlord[target_slot] = owner_slot;
            world.countries.dirty.set(target_slot as u32);
            changes += 1;
        }
    }
    changes
}

/// Enslavement action (card 8): at ≥ 81% share, spend 50 PP to establish a Satellite State.
pub fn make_satellite(world: &mut World, from: CountryId, to: CountryId) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(from) || !world.country_slots.is_valid(to) || from == to {
        return Err(RejectCode::InvalidTarget);
    }
    let share = edge_share(world, from.raw(), to.raw());
    if share.0 < SATELLITE_GATE_BPS {
        return Err(RejectCode::GateClosed);
    }
    let fs = from.slot();
    let ts = to.slot();
    if world.countries.pp[fs] < MAKE_SATELLITE_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[fs] = c.pp[fs].saturating_sub(MAKE_SATELLITE_PP_COST);
    if c.subject_tier[ts] < SUBJECT_SATELLITE {
        c.subject_tier[ts] = SUBJECT_SATELLITE;
    }
    c.subject_overlord[ts] = fs as u32;
    c.dirty.set(fs as u32);
    c.dirty.set(ts as u32);
    Ok(())
}

/// Promotion on an autonomy-reduction action: independent → Associated → Satellite → Puppet →
/// Autonomous (capped at Autonomous). The 12% stacking step itself lives in `influence`.
pub fn advance_subject_tier(world: &mut World, slot: usize) -> u8 {
    let tier = world.countries.subject_tier[slot];
    if tier < SUBJECT_AUTONOMOUS {
        world.countries.subject_tier[slot] = tier + 1;
        world.countries.dirty.set(slot as u32);
    }
    world.countries.subject_tier[slot]
}
