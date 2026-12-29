//! Compiled decision catalog and runtime `TakeDecision` command (paper §02 Tech / Decisions
//! v1.0 row; provenance `DECISION.*`). Definitions are baked from the policy pack's
//! `[[decisions]]` tables by `build.rs`: visibility Cond, PP cost, cooldown and compiled
//! Effects. Per-country cooldowns are a sparse sorted list in `World`.

use std::sync::LazyLock;

use dzygar_flow::RejectCode;

use crate::history;
use crate::ids::CountryId;
use crate::world::World;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/decision_catalog.rs"));
}

static DECISIONS: LazyLock<Vec<redline_data::CompiledDecision>> =
    LazyLock::new(generated::builtin_decisions);

pub fn catalog() -> &'static [redline_data::CompiledDecision] {
    &DECISIONS
}

pub fn decision(id: u16) -> Option<&'static redline_data::CompiledDecision> {
    catalog().iter().find(|d| d.id == id)
}

pub fn decision_by_key(key: &str) -> Option<&'static redline_data::CompiledDecision> {
    catalog().iter().find(|d| d.key.as_ref() == key)
}

pub fn cooldown_until(world: &World, slot: u32, decision_id: u16) -> u64 {
    world
        .decision_cooldowns
        .binary_search_by_key(&(slot, decision_id as u32), |(s, d, _)| (*s, *d))
        .ok()
        .map_or(0, |idx| world.decision_cooldowns[idx].2)
}

/// Take a compiled decision: target valid → decision exists → major ownership → visibility
/// Cond under campaign mode → cooldown → PP cost → deduct PP, apply compiled Effects,
/// stamp cooldown.
pub fn take_decision(
    world: &mut World,
    country: CountryId,
    decision_id: u16,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    let dec = decision(decision_id).ok_or(RejectCode::UnknownPolicy)?;
    if let Some(tag) = dec.major {
        if history::tag_slot(world, tag) != Some(slot) {
            return Err(RejectCode::GateClosed);
        }
    }
    let mode = history::mode_profile(world.campaign_mode);
    if !history::eval_cond(&dec.visible, world, mode) {
        return Err(RejectCode::GateClosed);
    }
    let until = cooldown_until(world, slot as u32, decision_id);
    if tick < until {
        return Err(RejectCode::CooldownActive);
    }
    if world.countries.pp[slot] < dec.cost_pp {
        return Err(RejectCode::InsufficientPp);
    }
    world.countries.pp[slot] = world.countries.pp[slot].saturating_sub(dec.cost_pp);
    let new_until = tick.saturating_add(u64::from(dec.cooldown_days));
    match world
        .decision_cooldowns
        .binary_search_by_key(&(slot as u32, decision_id as u32), |(s, d, _)| (*s, *d))
    {
        Ok(idx) => world.decision_cooldowns[idx].2 = new_until,
        Err(pos) => world
            .decision_cooldowns
            .insert(pos, (slot as u32, decision_id as u32, new_until)),
    }
    world.countries.dirty.set(slot as u32);
    let effects = dec.effects.clone();
    history::apply_effects(world, &effects);
    Ok(())
}
