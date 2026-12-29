//! Technology tree, equipment archetypes/variants, doctrines and training (paper §02 Industry /
//! Tech v1.0 rows; provenance `INDUSTRY.*`, `TECH.*`). Compiled definitions come from the
//! `core.tech` pack through `build.rs`; all arithmetic is integer fixed point.

use crate::calendar::RedlineTick;
use std::sync::LazyLock;

use dzygar_core::{Bps, Tick, div_round};
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::world::World;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/tech_catalog.rs"));
}

pub use generated::LAW_KEYS;

pub struct TechCatalog {
    pub techs: Vec<redline_data::TechDef>,
    pub equipment: Vec<redline_data::EquipmentDef>,
    pub doctrines: Vec<redline_data::DoctrineDef>,
    pub training: Vec<redline_data::TrainingDef>,
}

static CATALOG: LazyLock<TechCatalog> = LazyLock::new(|| TechCatalog {
    techs: generated::builtin_techs(),
    equipment: generated::builtin_equipment(),
    doctrines: generated::builtin_doctrines(),
    training: generated::builtin_training(),
});

pub fn catalog() -> &'static TechCatalog {
    &CATALOG
}

/// Active research slots per country.
pub const TECH_SLOTS: usize = 3;
/// Maximum compiled tech id representable in the 64-bit unlock column.
pub const TECH_UNLOCK_BITS: u16 = 64;
/// Fixed stockpile/unlock columns for equipment archetypes.
pub const EQUIPMENT_SLOTS: usize = 8;
/// Fixed unlock bitset width for buildings.
pub const BUILDING_SLOTS: usize = 16;
/// Cost in PP to change training level.
pub const TRAINING_LEVEL_PP_COST: i32 = 20;
/// Doctrine XP cap per axis.
pub const DOCTRINE_XP_MAX: i32 = 1_000;

impl TechCatalog {
    pub fn tech(&self, id: u16) -> Option<&redline_data::TechDef> {
        self.techs.iter().find(|t| t.id == id)
    }

    pub fn equipment_id(&self, key: &str) -> Option<usize> {
        self.equipment
            .iter()
            .position(|e| e.key.as_ref() == key)
            .map(|i| i + 1)
    }

    pub fn equipment(&self, id: u16) -> Option<&redline_data::EquipmentDef> {
        if id == 0 {
            return None;
        }
        self.equipment.get((id - 1) as usize)
    }

    pub fn doctrine(&self, axis: u8, option: u8) -> Option<&redline_data::DoctrineDef> {
        self.doctrines
            .iter()
            .find(|d| d.axis == axis && d.option == option)
    }

    pub fn training_level(&self, level: u8) -> Option<&redline_data::TrainingDef> {
        self.training.iter().find(|t| t.level == level)
    }
}

#[inline]
pub fn tech_unlocked(world: &World, slot: usize, tech_id: u16) -> bool {
    if tech_id == 0 || tech_id > TECH_UNLOCK_BITS {
        return false;
    }
    world.countries.tech_unlocked[slot] & (1u64 << (tech_id - 1)) != 0
}

#[inline]
pub fn equipment_unlocked(world: &World, slot: usize, equipment_id: u16) -> bool {
    if equipment_id == 0 || equipment_id as usize > EQUIPMENT_SLOTS {
        return false;
    }
    world.countries.equipment_unlocked[slot] & (1u32 << (equipment_id - 1)) != 0
}

#[inline]
pub fn building_unlocked(world: &World, slot: usize, building_id: u16) -> bool {
    if building_id == 0 || building_id as usize > BUILDING_SLOTS {
        return false;
    }
    world.countries.buildings_unlocked[slot] & (1u32 << (building_id - 1)) != 0
}

#[inline]
pub fn law_unlocked(world: &World, slot: usize, law_index: usize) -> bool {
    law_index < 16 && world.countries.laws_unlocked[slot] & (1u16 << law_index) != 0
}

/// Daily research gain in bps of one slot (`slot_days` at 100% speed): round(10 000 / days).
#[inline]
pub fn research_daily_gain_bps(tech: &redline_data::TechDef) -> u16 {
    let gain = div_round(10_000, i64::from(tech.slot_days.max(1)));
    gain.clamp(1, 10_000) as u16
}

/// Start researching a tech: valid id → not unlocked → year gate → prerequisites unlocked →
/// already researching check → free research slot.
pub fn start_research(
    world: &mut World,
    country: CountryId,
    tech_id: u16,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    let cat = catalog();
    let tech = cat.tech(tech_id).ok_or(RejectCode::UnknownPolicy)?;
    if tech_unlocked(world, slot, tech_id) {
        return Err(RejectCode::AlreadyActive);
    }
    let year = Tick(tick).year();
    if year < tech.year {
        return Err(RejectCode::GateClosed);
    }
    for req in &tech.requires {
        if !tech_unlocked(world, slot, *req) {
            return Err(RejectCode::GateClosed);
        }
    }
    if world.countries.research_tech[slot].contains(&tech_id) {
        return Err(RejectCode::AlreadyActive);
    }
    let Some(free) = world.countries.research_tech[slot]
        .iter()
        .position(|id| *id == 0)
    else {
        return Err(RejectCode::SlotsFull);
    };
    let c = &mut world.countries;
    c.research_tech[slot][free] = tech_id;
    c.research_progress_bps[slot][free] = 0;
    c.dirty.set(slot as u32);
    Ok(())
}

/// Unlock one tech and apply its typed unlocks (equipment / building / law / policy metadata).
pub fn complete_tech(world: &mut World, slot: usize, tech_id: u16) -> u32 {
    let cat = catalog();
    let Some(tech) = cat.tech(tech_id) else {
        return 0;
    };
    if tech_id == 0 || tech_id > TECH_UNLOCK_BITS {
        return 0;
    }
    let mut applied = 0u32;
    for i in 0..TECH_SLOTS {
        if world.countries.research_tech[slot][i] == tech_id {
            world.countries.research_tech[slot][i] = 0;
            world.countries.research_progress_bps[slot][i] = 0;
        }
    }
    world.countries.tech_unlocked[slot] |= 1u64 << (tech_id - 1);
    for unlock in &tech.unlocks {
        match unlock.kind {
            0 => {
                if let Some(id) = cat.equipment_id(&unlock.key) {
                    if id <= EQUIPMENT_SLOTS {
                        world.countries.equipment_unlocked[slot] |= 1u32 << (id - 1);
                        applied += 1;
                    }
                }
            }
            1 => {
                if let Some(id) = crate::industry::building_id(&unlock.key) {
                    if usize::from(id) <= BUILDING_SLOTS {
                        world.countries.buildings_unlocked[slot] |= 1u32 << (id - 1);
                        applied += 1;
                    }
                }
            }
            2 => {
                if let Some(idx) = LAW_KEYS.iter().position(|k| *k == unlock.key.as_ref()) {
                    if idx < 16 {
                        world.countries.laws_unlocked[slot] |= 1u16 << idx;
                        applied += 1;
                    }
                }
            }
            3 => {
                // Policy-program unlock is compiled and validated; the policy runtime exposes
                // the key table. Count it as an applied typed unlock for telemetry.
                applied += 1;
            }
            4 => {
                // Modifier unlock: applied as a permanent modifier marker when positive days.
                if let Some(mod_id) = crate::history::modifier_id_from_key(&unlock.key) {
                    world.apply_modifier(slot as u32, mod_id, 3_650);
                    applied += 1;
                }
            }
            _ => {}
        }
    }
    world.countries.dirty.set(slot as u32);
    applied
}

/// Advance one country's active research by one day. Returns number of techs completed.
pub fn advance_research_day(world: &mut World, slot: usize, tick: u64) -> u32 {
    let mut completed = 0u32;
    let penalty = crate::sanctions::research_penalty_bps(world, slot as u32, tick);
    let cat = catalog();
    for i in 0..TECH_SLOTS {
        let tech_id = world.countries.research_tech[slot][i];
        if tech_id == 0 {
            continue;
        }
        let Some(tech) = cat.tech(tech_id) else {
            world.countries.research_tech[slot][i] = 0;
            continue;
        };
        let base_gain = i64::from(research_daily_gain_bps(tech));
        let gain = dzygar_core::mul_bps(base_gain, Bps((10_000 - penalty).clamp(0, 10_000)));
        let next = i64::from(world.countries.research_progress_bps[slot][i]) + gain;
        if next >= 10_000 {
            world.countries.research_progress_bps[slot][i] = 0;
            let _ = complete_tech(world, slot, tech_id);
            completed += 1;
        } else {
            world.countries.research_progress_bps[slot][i] = next.clamp(0, 10_000) as u16;
        }
    }
    completed
}

/// Set a doctrine option once the axis has enough training XP.
pub fn set_doctrine(
    world: &mut World,
    country: CountryId,
    axis: u8,
    option: u8,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    if axis > 2 || option > 2 {
        return Err(RejectCode::OutOfRange);
    }
    let slot = country.slot();
    let def = catalog()
        .doctrine(axis, option)
        .ok_or(RejectCode::OutOfRange)?;
    if world.countries.doctrine_xp[slot][axis as usize] < def.required_xp {
        return Err(RejectCode::GateClosed);
    }
    if world.countries.doctrine_axis[slot][axis as usize] == option {
        return Err(RejectCode::AlreadyActive);
    }
    world.countries.doctrine_axis[slot][axis as usize] = option;
    world.countries.dirty.set(slot as u32);
    Ok(())
}

/// Set training level (0..=3 compiled levels); costs `TRAINING_LEVEL_PP_COST` PP.
pub fn set_training_level(
    world: &mut World,
    country: CountryId,
    level: u8,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    if catalog().training_level(level).is_none() {
        return Err(RejectCode::OutOfRange);
    }
    if world.countries.training_level[slot] == level {
        return Err(RejectCode::AlreadyActive);
    }
    if world.countries.pp[slot] < TRAINING_LEVEL_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(TRAINING_LEVEL_PP_COST);
    c.training_level[slot] = level;
    c.dirty.set(slot as u32);
    Ok(())
}

/// Monthly doctrine XP accrual from the current training level (applied on the country's
/// staggered politics day). XP is granted to all three doctrine axes and capped at 1000.
pub fn advance_doctrine_month(world: &mut World, slot: usize) {
    let level = world.countries.training_level[slot];
    let xp = catalog()
        .training_level(level)
        .map_or(0, |t| t.xp_per_month);
    if xp <= 0 {
        return;
    }
    let axes = &mut world.countries.doctrine_xp[slot];
    for axis in axes.iter_mut() {
        *axis = axis.saturating_add(xp).clamp(0, DOCTRINE_XP_MAX);
    }
}

/// Equipment stats including a variant's bonus pips.
pub fn variant_stats(equipment_id: u16, variant_index: usize) -> Option<(i16, i16, i16)> {
    let eq = catalog().equipment(equipment_id)?;
    let v = eq.variants.get(variant_index)?;
    Some((
        eq.firepower.saturating_add(v.firepower_bonus),
        eq.protection.saturating_add(v.protection_bonus),
        eq.mobility.saturating_add(v.mobility_bonus),
    ))
}
