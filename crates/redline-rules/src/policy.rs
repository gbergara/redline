//! Policy programs (Phase 1 slice: 8 authored programs). Compiled data table — ids are numeric,
//! effects are integer fixed point; the UI resolves `policy.<id>` localisation keys at render
//! time. Provenance rows under `POLICY.*` in `docs/provenance.md`.

use dzygar_core::Bps;
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::world::World;

/// Number of fixed policy slots per country.
pub const POLICY_SLOTS: usize = 4;
/// Number of authored policy programs (ids are 1..=8; 0 = empty slot).
pub const POLICY_COUNT: u16 = 8;

/// One-shot effects applied when the program is enacted.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ImmediateEffects {
    pub stability_bps: i32,
    pub war_support_bps: i32,
    /// Positive adds to treasury; negative draws from treasury and capitalises any shortfall
    /// into debt (same settlement rule as the monthly budget close).
    pub treasury_cents: i64,
    pub tax_corp_bps: i32,
    pub tax_pop_bps: i32,
    pub policy_rate_bps: i32,
}

/// Modifiers while the program is active (read by the economy phase on its cadence days).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct OngoingEffects {
    pub growth_bps: i32,
    pub inflation_bps: i32,
    pub stability_per_month_bps: i32,
    pub spending_offset_bps: i32,
}

/// One compiled policy program.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PolicyDef {
    pub cost_pp: i32,
    pub duration_days: u64,
    pub immediate: ImmediateEffects,
    pub ongoing: OngoingEffects,
}

const ZERO_IMM: ImmediateEffects = ImmediateEffects {
    stability_bps: 0,
    war_support_bps: 0,
    treasury_cents: 0,
    tax_corp_bps: 0,
    tax_pop_bps: 0,
    policy_rate_bps: 0,
};
const ZERO_ON: OngoingEffects = OngoingEffects {
    growth_bps: 0,
    inflation_bps: 0,
    stability_per_month_bps: 0,
    spending_offset_bps: 0,
};

/// The eight authored programs, indexed by `policy_id - 1`.
pub const POLICIES: [PolicyDef; POLICY_COUNT as usize] = [
    // 1 · Fiscal Consolidation: cut the envelope, accept unpopularity, cool inflation.
    PolicyDef {
        cost_pp: 100,
        duration_days: 180,
        immediate: ImmediateEffects {
            stability_bps: -250,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: -15,
            inflation_bps: -20,
            spending_offset_bps: -500,
            ..ZERO_ON
        },
    },
    // 2 · Public Investment Program: spend now, grow later, a little inflation.
    PolicyDef {
        cost_pp: 120,
        duration_days: 360,
        immediate: ImmediateEffects {
            treasury_cents: -5_000_000,
            stability_bps: 100,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: 35,
            inflation_bps: 10,
            spending_offset_bps: 300,
            ..ZERO_ON
        },
    },
    // 3 · Monetary Tightening: hike the policy rate, cool inflation, slow growth.
    PolicyDef {
        cost_pp: 80,
        duration_days: 180,
        immediate: ImmediateEffects {
            policy_rate_bps: 200,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: -20,
            inflation_bps: -60,
            ..ZERO_ON
        },
    },
    // 4 · Tax Reform: broaden the base, gain growth, lose some goodwill.
    PolicyDef {
        cost_pp: 100,
        duration_days: 360,
        immediate: ImmediateEffects {
            tax_corp_bps: 200,
            tax_pop_bps: 150,
            stability_bps: -150,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: 10,
            inflation_bps: -10,
            ..ZERO_ON
        },
    },
    // 5 · Social Compact: buy stability with cash and steady monthly support.
    PolicyDef {
        cost_pp: 90,
        duration_days: 240,
        immediate: ImmediateEffects {
            stability_bps: 400,
            treasury_cents: -2_000_000,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: 10,
            stability_per_month_bps: 40,
            ..ZERO_ON
        },
    },
    // 6 · Defense Build-up: war support up, spending and prices up.
    PolicyDef {
        cost_pp: 100,
        duration_days: 360,
        immediate: ImmediateEffects {
            war_support_bps: 500,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: 15,
            inflation_bps: 10,
            spending_offset_bps: 400,
            ..ZERO_ON
        },
    },
    // 7 · Energy Modernization: capital cost upfront, durable growth, cheaper prices.
    PolicyDef {
        cost_pp: 110,
        duration_days: 360,
        immediate: ImmediateEffects {
            treasury_cents: -4_000_000,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: 25,
            inflation_bps: -20,
            ..ZERO_ON
        },
    },
    // 8 · Trade Liberalization: lower corporate tax, open markets, growth up, prices down.
    PolicyDef {
        cost_pp: 90,
        duration_days: 300,
        immediate: ImmediateEffects {
            tax_corp_bps: -150,
            stability_bps: 100,
            ..ZERO_IMM
        },
        ongoing: OngoingEffects {
            growth_bps: 30,
            inflation_bps: -15,
            spending_offset_bps: -100,
            ..ZERO_ON
        },
    },
];

/// Look up a policy program by id (`1..=8`).
#[inline]
pub fn policy_def(policy_id: u16) -> Option<&'static PolicyDef> {
    if policy_id == 0 || policy_id > POLICY_COUNT {
        return None;
    }
    Some(&POLICIES[(policy_id - 1) as usize])
}

/// Summed ongoing modifiers of a country's currently active policy slots.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PolicyModifiers {
    pub growth_bps: i32,
    pub inflation_bps: i32,
    pub stability_per_month_bps: i32,
    pub spending_offset_bps: i32,
}

/// Sum the ongoing effects of every slot whose program is still running at `tick`
/// (expired slots and slot id 0 are ignored).
pub fn policy_modifiers(world: &World, slot: usize, tick: u64) -> PolicyModifiers {
    let mut m = PolicyModifiers::default();
    let ids = world.countries.active_policy_id[slot];
    let untils = world.countries.active_policy_until[slot];
    for i in 0..POLICY_SLOTS {
        let id = ids[i];
        if id == 0 || untils[i] <= tick {
            continue;
        }
        if let Some(def) = policy_def(id) {
            m.growth_bps = m.growth_bps.saturating_add(def.ongoing.growth_bps);
            m.inflation_bps = m.inflation_bps.saturating_add(def.ongoing.inflation_bps);
            m.stability_per_month_bps = m
                .stability_per_month_bps
                .saturating_add(def.ongoing.stability_per_month_bps);
            m.spending_offset_bps = m
                .spending_offset_bps
                .saturating_add(def.ongoing.spending_offset_bps);
        }
    }
    m
}

/// POLICY.ENACT — the tick-boundary command to start a program. Validates target → policy →
/// PP cost → already active → free slot (expired slots count as free).
pub fn enact_policy(
    world: &mut World,
    country: CountryId,
    policy_id: u16,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let def = policy_def(policy_id).ok_or(RejectCode::UnknownPolicy)?;
    let slot = country.slot();
    let c = &world.countries;
    if c.pp[slot] < def.cost_pp {
        return Err(RejectCode::InsufficientPp);
    }
    for i in 0..POLICY_SLOTS {
        if c.active_policy_id[slot][i] == policy_id && c.active_policy_until[slot][i] > tick {
            return Err(RejectCode::AlreadyActive);
        }
    }
    let free = (0..POLICY_SLOTS)
        .find(|&i| c.active_policy_id[slot][i] == 0 || c.active_policy_until[slot][i] <= tick)
        .ok_or(RejectCode::SlotsFull)?;

    // Apply immediate effects; bounded columns clamp like every other merge.
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(def.cost_pp);
    if def.immediate.stability_bps != 0 {
        c.stability[slot] = Bps(c.stability[slot]
            .0
            .saturating_add(def.immediate.stability_bps)
            .clamp(0, 10_000));
    }
    if def.immediate.war_support_bps != 0 {
        c.war_support[slot] = Bps(c.war_support[slot]
            .0
            .saturating_add(def.immediate.war_support_bps)
            .clamp(0, 10_000));
    }
    if def.immediate.tax_corp_bps != 0 {
        c.tax_corp[slot] = Bps(c.tax_corp[slot]
            .0
            .saturating_add(def.immediate.tax_corp_bps)
            .clamp(0, 5_000));
    }
    if def.immediate.tax_pop_bps != 0 {
        c.tax_pop[slot] = Bps(c.tax_pop[slot]
            .0
            .saturating_add(def.immediate.tax_pop_bps)
            .clamp(0, 5_000));
    }
    if def.immediate.policy_rate_bps != 0 {
        c.policy_rate[slot] = Bps(c.policy_rate[slot]
            .0
            .saturating_add(def.immediate.policy_rate_bps)
            .clamp(0, 5_000));
    }
    if def.immediate.treasury_cents > 0 {
        c.treasury[slot] =
            c.treasury[slot].saturating_add(dzygar_core::Cents(def.immediate.treasury_cents));
    } else if def.immediate.treasury_cents < 0 {
        let need = def.immediate.treasury_cents.saturating_neg();
        let have = c.treasury[slot].0.max(0);
        if have >= need {
            c.treasury[slot] = dzygar_core::Cents(have - need);
        } else {
            c.treasury[slot] = dzygar_core::Cents(0);
            c.debt[slot] = c.debt[slot].saturating_add(dzygar_core::Cents(need - have));
        }
    }
    let until = tick.saturating_add(def.duration_days);
    c.active_policy_id[slot][free] = policy_id;
    c.active_policy_until[slot][free] = until;
    c.dirty.set(slot as u32);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_eight_valid_programs_with_bounded_constants() {
        assert_eq!(POLICIES.len(), POLICY_COUNT as usize);
        assert!(policy_def(0).is_none());
        assert!(policy_def(9).is_none());
        for (i, def) in POLICIES.iter().enumerate() {
            let id = i as u16 + 1;
            assert!(policy_def(id).is_some(), "id {id}");
            assert!(def.cost_pp > 0 && def.duration_days >= 180, "id {id}");
            assert!(def.ongoing.growth_bps.abs() <= 100, "id {id}");
            assert!(def.ongoing.inflation_bps.abs() <= 100, "id {id}");
            assert!(def.ongoing.spending_offset_bps.abs() <= 1000, "id {id}");
        }
    }
}
