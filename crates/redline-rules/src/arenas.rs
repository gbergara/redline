//! Structure-of-arrays arenas, written only by the tick's merge step (paper §04).
//!
//! Every hot entity family is a set of parallel `Vec` columns indexed by generational slot.
//! Copies are canonical-state encoders; column order is fixed and versioned by
//! [`crate::RULE_VERSION`].

use dzygar_core::hash::CanonicalHasher;
use dzygar_core::{Bps, Cents, Micro};
use dzygar_world::{BitSet, CanonicalState};

macro_rules! heap_vec_bytes {
    ($($v:expr),* $(,)?) => {
        0usize $(+ core::mem::size_of_val($v.as_slice()))*
    };
}

/// Country columns. Target ≤ 320 bytes/row hot.
#[derive(Clone, Debug, Default)]
pub struct CountryArena {
    pub tag: Vec<[u8; 3]>,
    pub treasury: Vec<Cents>,
    pub debt: Vec<Cents>,
    pub gdp_micro: Vec<Micro>,
    pub tax_corp: Vec<Bps>,
    pub tax_pop: Vec<Bps>,
    pub stability: Vec<Bps>,
    pub war_support: Vec<Bps>,
    pub pp: Vec<i32>,
    pub power_rank: Vec<u8>,
    /// AI scratch/telemetry column: number of cabinet calls merged so far.
    pub ai_serial: Vec<u32>,
    pub dirty: BitSet,
}

impl CountryArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            tag: Vec::with_capacity(n),
            treasury: Vec::with_capacity(n),
            debt: Vec::with_capacity(n),
            gdp_micro: Vec::with_capacity(n),
            tax_corp: Vec::with_capacity(n),
            tax_pop: Vec::with_capacity(n),
            stability: Vec::with_capacity(n),
            war_support: Vec::with_capacity(n),
            pp: Vec::with_capacity(n),
            power_rank: Vec::with_capacity(n),
            ai_serial: Vec::with_capacity(n),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.tag.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.tag.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        tag: [u8; 3],
        treasury: Cents,
        debt: Cents,
        gdp_micro: Micro,
        tax_corp: Bps,
        tax_pop: Bps,
        stability: Bps,
        war_support: Bps,
        pp: i32,
        power_rank: u8,
    ) {
        self.tag.push(tag);
        self.treasury.push(treasury);
        self.debt.push(debt);
        self.gdp_micro.push(gdp_micro);
        self.tax_corp.push(tax_corp);
        self.tax_pop.push(tax_pop);
        self.stability.push(stability);
        self.war_support.push(war_support);
        self.pp.push(pp);
        self.power_rank.push(power_rank);
        self.ai_serial.push(0);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(
            self.tag,
            self.treasury,
            self.debt,
            self.gdp_micro,
            self.tax_corp,
            self.tax_pop,
            self.stability,
            self.war_support,
            self.pp,
            self.power_rank,
            self.ai_serial
        ) + core::mem::size_of_val(self.dirty.words())
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.tag.write_canonical(w);
        self.treasury.write_canonical(w);
        self.debt.write_canonical(w);
        self.gdp_micro.write_canonical(w);
        self.tax_corp.write_canonical(w);
        self.tax_pop.write_canonical(w);
        self.stability.write_canonical(w);
        self.war_support.write_canonical(w);
        self.pp.write_canonical(w);
        self.power_rank.write_canonical(w);
        self.ai_serial.write_canonical(w);
    }
}

/// State (province) columns. Target ≈ 96 bytes/row hot once war columns land.
#[derive(Clone, Debug, Default)]
pub struct StateArena {
    pub owner: Vec<u32>,
    pub controller: Vec<u32>,
    pub gdp_share_micro: Vec<i64>,
    pub infra_bps: Vec<Bps>,
    pub unrest_bps: Vec<Bps>,
    pub supply_bps: Vec<Bps>,
    pub terrain: Vec<u8>,
    pub dirty: BitSet,
}

impl StateArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            owner: Vec::with_capacity(n),
            controller: Vec::with_capacity(n),
            gdp_share_micro: Vec::with_capacity(n),
            infra_bps: Vec::with_capacity(n),
            unrest_bps: Vec::with_capacity(n),
            supply_bps: Vec::with_capacity(n),
            terrain: Vec::with_capacity(n),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.owner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.owner.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        owner: u32,
        controller: u32,
        gdp_share_micro: i64,
        infra_bps: Bps,
        unrest_bps: Bps,
        supply_bps: Bps,
        terrain: u8,
    ) {
        self.owner.push(owner);
        self.controller.push(controller);
        self.gdp_share_micro.push(gdp_share_micro);
        self.infra_bps.push(infra_bps);
        self.unrest_bps.push(unrest_bps);
        self.supply_bps.push(supply_bps);
        self.terrain.push(terrain);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(
            self.owner,
            self.controller,
            self.gdp_share_micro,
            self.infra_bps,
            self.unrest_bps,
            self.supply_bps,
            self.terrain
        ) + core::mem::size_of_val(self.dirty.words())
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.owner.write_canonical(w);
        self.controller.write_canonical(w);
        self.gdp_share_micro.write_canonical(w);
        self.infra_bps.write_canonical(w);
        self.unrest_bps.write_canonical(w);
        self.supply_bps.write_canonical(w);
        self.terrain.write_canonical(w);
    }
}

/// Active front segments: only segments with formations on both sides exist.
#[derive(Clone, Debug, Default)]
pub struct FrontArena {
    pub a: Vec<u32>, // attacker country raw id
    pub b: Vec<u32>, // defender country raw id
    pub strength_a: Vec<i32>,
    pub strength_b: Vec<i32>,
    pub supply_a: Vec<Bps>,
    pub supply_b: Vec<Bps>,
    pub dirty: BitSet,
}

impl FrontArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            a: Vec::with_capacity(n),
            b: Vec::with_capacity(n),
            strength_a: Vec::with_capacity(n),
            strength_b: Vec::with_capacity(n),
            supply_a: Vec::with_capacity(n),
            supply_b: Vec::with_capacity(n),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.a.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.a.is_empty()
    }

    pub fn push(
        &mut self,
        a: u32,
        b: u32,
        strength_a: i32,
        strength_b: i32,
        supply_a: Bps,
        supply_b: Bps,
    ) {
        self.a.push(a);
        self.b.push(b);
        self.strength_a.push(strength_a);
        self.strength_b.push(strength_b);
        self.supply_a.push(supply_a);
        self.supply_b.push(supply_b);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(
            self.a,
            self.b,
            self.strength_a,
            self.strength_b,
            self.supply_a,
            self.supply_b
        )
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.a.write_canonical(w);
        self.b.write_canonical(w);
        self.strength_a.write_canonical(w);
        self.strength_b.write_canonical(w);
        self.supply_a.write_canonical(w);
        self.supply_b.write_canonical(w);
    }
}

/// Sparse influence edges (owner → target share in bps).
#[derive(Clone, Debug, Default)]
pub struct InfluenceArena {
    pub owner: Vec<u32>,
    pub target: Vec<u32>,
    pub share_bps: Vec<Bps>,
    pub dirty: BitSet,
}

impl InfluenceArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            owner: Vec::with_capacity(n),
            target: Vec::with_capacity(n),
            share_bps: Vec::with_capacity(n),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.owner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.owner.is_empty()
    }

    pub fn push(&mut self, owner: u32, target: u32, share_bps: Bps) {
        self.owner.push(owner);
        self.target.push(target);
        self.share_bps.push(share_bps);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(self.owner, self.target, self.share_bps)
            + core::mem::size_of_val(self.dirty.words())
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.owner.write_canonical(w);
        self.target.write_canonical(w);
        self.share_bps.write_canonical(w);
    }
}

/// One live due row. Dormant catalog rows stay in the static pack and never enter hot memory.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DueRow {
    pub due_tick: u64,
    pub event_id: u32,
    pub country: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arenas_report_bytes_and_len() {
        let mut c = CountryArena::with_capacity(4);
        c.push(
            *b"USA",
            Cents(1),
            Cents(2),
            Micro(3),
            Bps(10),
            Bps(20),
            Bps(5_000),
            Bps(5_000),
            50,
            0,
        );
        assert_eq!(c.len(), 1);
        assert!(c.heap_bytes() > 0);
        let s = StateArena::with_capacity(1);
        assert!(s.is_empty());
        let f = FrontArena::with_capacity(1);
        assert!(f.is_empty());
        let i = InfluenceArena::with_capacity(1);
        assert!(i.is_empty());
    }
}
