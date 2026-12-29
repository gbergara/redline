//! Industry core (paper §02 Industry / Tech v1.0 rows; provenance `INDUSTRY.*`):
//! equipment archetypes/variants come from `core.tech`, production lines consume input
//! resources with a hard resource constraint, output accrues to national stockpiles and line
//! efficiency grows with operating time.

use std::sync::LazyLock;

use dzygar_core::Bps;
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::world::World;

mod econ_generated {
    include!(concat!(env!("OUT_DIR"), "/econ_catalog.rs"));
}

pub struct EconCatalog {
    pub commodities: Vec<redline_data::CommodityDef>,
    pub buildings: Vec<redline_data::BuildingDef>,
}

static ECON: LazyLock<EconCatalog> = LazyLock::new(|| EconCatalog {
    commodities: econ_generated::builtin_commodities(),
    buildings: econ_generated::builtin_buildings(),
});

pub fn econ_catalog() -> &'static EconCatalog {
    &ECON
}

/// 1-based building archetype id by key (for tech unlocks).
pub fn building_id(key: &str) -> Option<u16> {
    ECON.buildings
        .iter()
        .position(|b| b.key.as_ref() == key)
        .map(|i| i as u16 + 1)
}

pub const PRODUCTION_LINE_SLOTS: usize = 4;
pub const STOCKPILE_SLOTS: usize = 8;
pub const RESOURCE_SLOTS: usize = 4;
pub const PRODUCTION_BASE_EFFICIENCY_BPS: u16 = 5_000;
pub const PRODUCTION_EFFICIENCY_MAX_BPS: u16 = 10_000;
pub const PRODUCTION_EFFICIENCY_GAIN_PER_DAY_BPS: u16 = 25;
/// Full-capacity daily output units and input-resource demand at 100% capacity.
pub const PRODUCTION_FULL_CAPACITY_UNITS_PER_DAY: i64 = 100;
pub const PRODUCTION_FULL_CAPACITY_RESOURCE_DEMAND: i32 = 10;
pub const RESOURCE_START_UNITS: i32 = 10_000;

/// Exact daily production for one line: output = capacity × efficiency scaling with a hard
/// resource input constraint (if stock < demand, output scales by stock/demand).
pub fn daily_production(capacity_bps: u16, efficiency_bps: u16, resource_stock: i32) -> (u32, i32) {
    let cap = i32::from(capacity_bps.min(10_000));
    if cap <= 0 {
        return (0, 0);
    }
    let eff = i32::from(efficiency_bps.min(10_000));
    let base_units = dzygar_core::mul_bps(PRODUCTION_FULL_CAPACITY_UNITS_PER_DAY, Bps(cap));
    let full_output = dzygar_core::mul_bps(base_units, Bps(eff)).max(0);
    let demand = dzygar_core::mul_bps(
        i64::from(PRODUCTION_FULL_CAPACITY_RESOURCE_DEMAND),
        Bps(cap),
    );
    let demand = demand.max(0) as i32;
    if demand <= 0 || full_output <= 0 {
        return (0, 0);
    }
    let stock = resource_stock.max(0);
    if stock >= demand {
        (full_output as u32, demand)
    } else if stock > 0 {
        let scaled = dzygar_core::div_round(full_output * i64::from(stock), i64::from(demand));
        (scaled.clamp(0, i64::from(u32::MAX)) as u32, stock)
    } else {
        (0, 0)
    }
}

/// Assign/clear a production line. Equipment 0 clears the line; nonzero requires the
/// equipment archetype to be unlocked by a completed tech. Changing equipment resets
/// efficiency to `PRODUCTION_BASE_EFFICIENCY_BPS`.
pub fn set_production_line(
    world: &mut World,
    country: CountryId,
    line: u8,
    equipment: u16,
    capacity_bps: u16,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    if line as usize >= PRODUCTION_LINE_SLOTS || capacity_bps > 10_000 {
        return Err(RejectCode::OutOfRange);
    }
    let slot = country.slot();
    let li = line as usize;
    if equipment == 0 {
        let c = &mut world.countries;
        c.line_equipment[slot][li] = 0;
        c.line_capacity_bps[slot][li] = 0;
        c.line_efficiency_bps[slot][li] = 0;
        c.dirty.set(slot as u32);
        return Ok(());
    }
    let cat = crate::tech::catalog();
    if cat.equipment(equipment).is_none() || equipment as usize > STOCKPILE_SLOTS {
        return Err(RejectCode::OutOfRange);
    }
    if !crate::tech::equipment_unlocked(world, slot, equipment) {
        return Err(RejectCode::GateClosed);
    }
    let c = &mut world.countries;
    let changed = c.line_equipment[slot][li] != equipment;
    c.line_equipment[slot][li] = equipment;
    c.line_capacity_bps[slot][li] = capacity_bps;
    if changed || c.line_efficiency_bps[slot][li] == 0 {
        c.line_efficiency_bps[slot][li] = PRODUCTION_BASE_EFFICIENCY_BPS;
    }
    c.dirty.set(slot as u32);
    Ok(())
}

/// Advance one country's production lines by one day: consume input resources (hard
/// constraint per line; resource pool index = (equipment-1) % 4), accrue output into the
/// equipment stockpile, and grow line efficiency by +25 bps/day up to 100%.
pub fn advance_production_day(world: &mut World, slot: usize) {
    let mut totals: [u32; PRODUCTION_LINE_SLOTS] = [0; PRODUCTION_LINE_SLOTS];
    let mut next_eff: [u16; PRODUCTION_LINE_SLOTS] = [0; PRODUCTION_LINE_SLOTS];
    for li in 0..PRODUCTION_LINE_SLOTS {
        let equipment = world.countries.line_equipment[slot][li];
        let capacity = world.countries.line_capacity_bps[slot][li];
        let eff = world.countries.line_efficiency_bps[slot][li];
        if equipment == 0 || capacity == 0 || equipment as usize > STOCKPILE_SLOTS {
            next_eff[li] = eff;
            continue;
        }
        let res_idx = (equipment as usize - 1) % RESOURCE_SLOTS;
        let stock = world.countries.resources[slot][res_idx];
        let (output, used) = daily_production(capacity, eff, stock);
        world.countries.resources[slot][res_idx] = stock.saturating_sub(used);
        let eq_idx = equipment as usize - 1;
        let cur = world.countries.stockpiles[slot][eq_idx];
        world.countries.stockpiles[slot][eq_idx] = cur.saturating_add(output);
        totals[li] = output;
        next_eff[li] = eff
            .saturating_add(PRODUCTION_EFFICIENCY_GAIN_PER_DAY_BPS)
            .min(PRODUCTION_EFFICIENCY_MAX_BPS);
        world.countries.line_efficiency_bps[slot][li] = next_eff[li];
        if output > 0 {
            world.countries.dirty.set(slot as u32);
        }
    }
    let _ = totals;
}
