//! United Nations core (Appendix B card 6): UNSC 15 seats (5 P5 + 10 elected, ≥9 yes and no P5
//! veto), GA simple-majority and two-thirds motions, 4-day voting window closing on day 5 with
//! early mathematical lock, 20/50-day cooldowns, proposal costs, budget-rate band and the
//! ~40% ascension eligibility gate.
//!
//! Pure tally functions are the parity surface; the world owns at most one active proposal.

use dzygar_core::rng::{PURP_UN_VOTE, substream};
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::world::World;

pub const UNSC_SEATS: u16 = 15;
pub const UNSC_PERMANENT_SEATS: u16 = 5;
pub const UNSC_ELECTED_SEATS: u16 = 10;
/// UNSC passes with at least 9 yes votes and no P5 "no".
pub const UNSC_PASS_YES: u16 = 9;

/// Voting window: 4 days, closes at day 5.
pub const UN_VOTING_WINDOW_DAYS: u64 = 4;
pub const UN_VOTE_CLOSE_DAY: u64 = 5;

pub const UN_UNSC_COOLDOWN_DAYS: u64 = 20;
pub const UN_GA_COOLDOWN_DAYS: u64 = 50;

pub const UNSC_PROPOSAL_PP_COST: i32 = 250;
pub const GA_DEV_PROPOSAL_PP_COST: i32 = 150;
pub const GA_BUDGET_RATE_PP_COST: i32 = 200;

/// Budget contribution rate band: 0.01%–0.1% in bps (1 bp ..= 10 bps).
pub const UN_BUDGET_RATE_MIN_BPS: i32 = 1;
pub const UN_BUDGET_RATE_MAX_BPS: i32 = 10;

/// Ascension eligibility: bilateral recognitions ≥ ~40% of GA membership.
pub const UN_ASCENSION_ELIGIBILITY_BPS: i32 = 4_000;

/// UN membership bonus: +1% stability and +10% political-power gain.
pub const UN_MEMBER_STABILITY_BONUS_BPS: i32 = 100;
pub const UN_MEMBER_PP_GAIN_BONUS_BPS: i32 = 1_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum UnChamber {
    Unsc = 0,
    Ga = 1,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ProposalMotion {
    UnscResolution = 0,
    GaRaidSanctions = 1,
    GaDevelopment = 2,
    GaAscension = 3,
    GaUnscSeat = 4,
    GaBudgetRate = 5,
}

pub const PROPOSAL_MOTION_COUNT: u8 = 6;

impl ProposalMotion {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::UnscResolution),
            1 => Some(Self::GaRaidSanctions),
            2 => Some(Self::GaDevelopment),
            3 => Some(Self::GaAscension),
            4 => Some(Self::GaUnscSeat),
            5 => Some(Self::GaBudgetRate),
            _ => None,
        }
    }

    pub const fn chamber(self) -> UnChamber {
        match self {
            Self::UnscResolution => UnChamber::Unsc,
            _ => UnChamber::Ga,
        }
    }

    pub const fn pp_cost(self) -> i32 {
        match self {
            Self::UnscResolution => UNSC_PROPOSAL_PP_COST,
            Self::GaDevelopment => GA_DEV_PROPOSAL_PP_COST,
            Self::GaBudgetRate => GA_BUDGET_RATE_PP_COST,
            _ => GA_DEV_PROPOSAL_PP_COST,
        }
    }

    pub const fn cooldown_days(self) -> u64 {
        match self.chamber() {
            UnChamber::Unsc => UN_UNSC_COOLDOWN_DAYS,
            UnChamber::Ga => UN_GA_COOLDOWN_DAYS,
        }
    }
}

/// UNSC fixture rule: 9+ yes and no P5 veto.
#[inline]
pub const fn unsc_passes(yes: u16, p5_veto: bool) -> bool {
    yes >= UNSC_PASS_YES && !p5_veto
}

/// GA simple majority: more yes than no; abstentions count in neither side.
#[inline]
pub const fn ga_simple_majority(yes: u16, no: u16) -> bool {
    yes > no
}

/// GA two-thirds: yes ≥ 2/3 of (yes + no); exact two-thirds passes.
#[inline]
pub const fn ga_two_thirds(yes: u16, no: u16) -> bool {
    let total = (yes as u32) + (no as u32);
    total > 0 && (yes as u32) * 3 >= total * 2
}

/// Apply the motion's chamber threshold. `p5_veto` only affects UNSC motions.
pub fn motion_passes(motion: ProposalMotion, yes: u16, no: u16, p5_veto: bool) -> bool {
    match motion {
        ProposalMotion::UnscResolution => unsc_passes(yes, p5_veto),
        ProposalMotion::GaRaidSanctions | ProposalMotion::GaDevelopment => {
            ga_simple_majority(yes, no)
        }
        ProposalMotion::GaAscension | ProposalMotion::GaUnscSeat | ProposalMotion::GaBudgetRate => {
            ga_two_thirds(yes, no)
        }
    }
}

/// Ascension eligibility: bilateral recognitions × 10 000 ≥ 40% × GA membership.
#[inline]
pub fn ascension_eligible(recognitions: u32, ga_members: u32) -> bool {
    ga_members > 0
        && u64::from(recognitions) * 10_000
            >= u64::from(ga_members) * (UN_ASCENSION_ELIGIBILITY_BPS as u64)
}

/// Budget rate band: 0.01% (1 bp) through 0.1% (10 bps) inclusive.
#[inline]
pub const fn valid_budget_rate_bps(rate_bps: i32) -> bool {
    rate_bps >= UN_BUDGET_RATE_MIN_BPS && rate_bps <= UN_BUDGET_RATE_MAX_BPS
}

/// Voting closes at day 5 after opening (ticks are inclusive: opened + 5).
#[inline]
pub const fn vote_window_closed(opened_tick: u64, tick: u64) -> bool {
    tick >= opened_tick.saturating_add(UN_VOTE_CLOSE_DAY)
}

/// Mathematically locked outcome with `remaining` voters still to cast (they may all vote
/// either way; abstentions cannot change a lock). Returns `Some(passed)` when locked.
pub fn early_lock(
    motion: ProposalMotion,
    yes: u16,
    no: u16,
    remaining: u16,
    p5_veto: bool,
) -> Option<bool> {
    match motion.chamber() {
        UnChamber::Unsc => {
            if p5_veto {
                return Some(false);
            }
            if yes >= UNSC_PASS_YES {
                return Some(true);
            }
            if yes.saturating_add(remaining) < UNSC_PASS_YES {
                return Some(false);
            }
            None
        }
        UnChamber::Ga => {
            let total = u32::from(yes) + u32::from(no);
            match motion {
                ProposalMotion::GaRaidSanctions | ProposalMotion::GaDevelopment => {
                    let y = u32::from(yes);
                    let n = u32::from(no);
                    let r = u32::from(remaining);
                    if y > n.saturating_add(r) {
                        Some(true)
                    } else if y.saturating_add(r) <= n {
                        Some(false)
                    } else {
                        let _ = total;
                        None
                    }
                }
                _ => {
                    let y = u32::from(yes);
                    let n = u32::from(no);
                    let r = u32::from(remaining);
                    // Pass locked if yes*3 >= 2*(yes+no+remaining) even if all remaining vote no.
                    if y * 3 >= 2 * (y + n + r) && (y + n + r) > 0 {
                        Some(true)
                    // Fail locked if even all remaining voting yes cannot reach 2/3.
                    } else if (y + r) * 3 < 2 * (y + r + n) {
                        Some(false)
                    } else {
                        None
                    }
                }
            }
        }
    }
}

/// Active UN proposal (one at a time world-wide). Pending voters are drained as they vote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnProposal {
    pub active: bool,
    pub motion: u8,
    pub proposer: u32,
    pub target: u32,
    pub rate_bps: i32,
    pub opened_tick: u64,
    pub closes_tick: u64,
    pub yes: u16,
    pub no: u16,
    pub abstain: u16,
    pub p5_veto: bool,
    pub seats_total: u16,
    pub pending_voters: Vec<u32>,
}

/// Propose a motion at the tick boundary: membership → range → active proposal → budget rate →
/// PP cost → chamber cooldown → create proposal with deterministic pending-voter list.
#[allow(clippy::too_many_arguments)]
pub fn propose(
    world: &mut World,
    country: CountryId,
    motion: u8,
    target: u32,
    rate_bps: i32,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    let motion = ProposalMotion::from_u8(motion).ok_or(RejectCode::OutOfRange)?;
    if world.countries.un_member[slot] == 0 {
        return Err(RejectCode::GateClosed);
    }
    if world.un.active {
        return Err(RejectCode::AlreadyActive);
    }
    if motion == ProposalMotion::GaBudgetRate && !valid_budget_rate_bps(rate_bps) {
        return Err(RejectCode::OutOfRange);
    }
    if matches!(
        motion,
        ProposalMotion::GaAscension | ProposalMotion::GaUnscSeat
    ) && target as usize >= world.countries.len()
    {
        return Err(RejectCode::InvalidTarget);
    }
    let cost = motion.pp_cost();
    if world.countries.pp[slot] < cost {
        return Err(RejectCode::InsufficientPp);
    }
    let cooldown_until = match motion.chamber() {
        UnChamber::Unsc => world.countries.unsc_cooldown_until[slot],
        UnChamber::Ga => world.countries.ga_cooldown_until[slot],
    };
    if tick < cooldown_until {
        return Err(RejectCode::CooldownActive);
    }
    let mut pending = Vec::new();
    for s in world.country_slots.iter_alive() {
        let idx = s as usize;
        if world.countries.un_member[idx] == 0 {
            continue;
        }
        let eligible = match motion.chamber() {
            UnChamber::Unsc => world.countries.un_sc_seat[idx] != 0,
            UnChamber::Ga => true,
        };
        if eligible {
            pending.push(s);
        }
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(cost);
    let until = tick.saturating_add(motion.cooldown_days());
    match motion.chamber() {
        UnChamber::Unsc => c.unsc_cooldown_until[slot] = until,
        UnChamber::Ga => c.ga_cooldown_until[slot] = until,
    }
    c.dirty.set(slot as u32);
    world.un = UnProposal {
        active: true,
        motion: motion as u8,
        proposer: slot as u32,
        target: if target == u32::MAX { 0 } else { target },
        rate_bps,
        opened_tick: tick,
        closes_tick: tick.saturating_add(UN_VOTE_CLOSE_DAY),
        yes: 0,
        no: 0,
        abstain: 0,
        p5_veto: false,
        seats_total: match motion.chamber() {
            UnChamber::Unsc => UNSC_SEATS,
            UnChamber::Ga => world.country_slots.alive_count() as u16,
        },
        pending_voters: pending,
    };
    Ok(())
}

fn cast_vote(world: &World, voter_slot: u32, seed: u64, tick: u64) -> u8 {
    // 0 = abstain, 1 = yes, 2 = no.
    if voter_slot == world.un.proposer {
        return 1;
    }
    let mut rng = substream(seed, tick, voter_slot, PURP_UN_VOTE);
    let roll = rng.next_below(10_000) as i32;
    if roll < 1_500 {
        2
    } else if roll < 2_500 {
        0
    } else {
        1
    }
}

/// Advance the active proposal: drain one voting round (all pending voters cast at `tick`),
/// resolve early on mathematical lock or when the window closes. Returns the number of votes
/// cast (signals). No-op when no proposal is active.
pub fn step(world: &mut World, tick: u64, seed: u64) -> u32 {
    if !world.un.active {
        return 0;
    }
    let motion = match ProposalMotion::from_u8(world.un.motion) {
        Some(m) => m,
        None => {
            world.un.active = false;
            world.un.pending_voters.clear();
            return 0;
        }
    };
    let voters = core::mem::take(&mut world.un.pending_voters);
    let mut cast = 0u32;
    for voter in &voters {
        let v = cast_vote(world, *voter, seed, tick);
        match v {
            1 => world.un.yes = world.un.yes.saturating_add(1),
            2 => {
                world.un.no = world.un.no.saturating_add(1);
                if motion.chamber() == UnChamber::Unsc
                    && world.countries.un_sc_seat[*voter as usize] == 1
                {
                    world.un.p5_veto = true;
                }
            }
            _ => world.un.abstain = world.un.abstain.saturating_add(1),
        }
        cast += 1;
    }
    let remaining = world.un.pending_voters.len() as u16;
    let locked = early_lock(
        motion,
        world.un.yes,
        world.un.no,
        remaining,
        world.un.p5_veto,
    );
    let finalize = locked.is_some() || vote_window_closed(world.un.opened_tick, tick);
    if finalize {
        let passed = match locked {
            Some(p) => p,
            None => motion_passes(motion, world.un.yes, world.un.no, world.un.p5_veto),
        };
        if passed {
            apply_motion(world, motion);
        }
        world.un.active = false;
        world.un.pending_voters.clear();
        world.un_last_result_passed = u8::from(passed);
        world.un_last_result_tick = tick;
    }
    cast
}

fn apply_motion(world: &mut World, motion: ProposalMotion) {
    match motion {
        ProposalMotion::GaAscension => {
            let target = world.un.target as usize;
            if target < world.countries.len() && world.countries.un_member[target] == 0 {
                world.countries.un_member[target] = 1;
                world.un_ga_members = world.un_ga_members.saturating_add(1);
                world.countries.dirty.set(target as u32);
            }
        }
        ProposalMotion::GaUnscSeat => {
            let target = world.un.target as usize;
            if target < world.countries.len() {
                world.countries.un_sc_seat[target] = 2;
                world.countries.dirty.set(target as u32);
            }
        }
        ProposalMotion::GaBudgetRate if valid_budget_rate_bps(world.un.rate_bps) => {
            world.un_budget_rate_bps = world.un.rate_bps;
        }
        _ => {}
    }
}

/// UN membership bonus: +1% stability (100 bps) for members.
#[inline]
pub const fn stability_bonus_bps(is_member: bool) -> i32 {
    if is_member {
        UN_MEMBER_STABILITY_BONUS_BPS
    } else {
        0
    }
}

/// UN membership PP gain: +10% of the base gain, rounded half away from zero.
#[inline]
pub fn pp_gain_with_bonus(base_pp: i32, is_member: bool) -> i32 {
    if !is_member || base_pp <= 0 {
        base_pp
    } else {
        base_pp
            + dzygar_core::div_round(
                i64::from(base_pp) * i64::from(UN_MEMBER_PP_GAIN_BONUS_BPS),
                10_000,
            ) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsc_and_ga_thresholds_match_card_6() {
        assert!(unsc_passes(9, false));
        assert!(!unsc_passes(9, true));
        assert!(!unsc_passes(8, false));
        assert!(unsc_passes(11, false));
        assert!(ga_simple_majority(6, 5));
        assert!(!ga_simple_majority(5, 5));
        assert!(ga_two_thirds(67, 33));
        assert!(!ga_two_thirds(66, 34));
        assert_eq!(UN_UNSC_COOLDOWN_DAYS, 20);
        assert_eq!(UN_GA_COOLDOWN_DAYS, 50);
    }
}
