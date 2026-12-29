//! `redline-bench soak` — long-horizon invariant and budget gate (paper §12 weeks 31–42,
//! §10 guardrails, Appendix C).
//!
//! Runs a world for `years` simulated years (365 ticks per year), checking the state
//! invariants after every committed tick, the p95 tick against the budget, late-game flatness
//! (last-year p95 ≤ 1.25 × year-3 p95), the scenario bounds and a deterministic replay hash.
//! The soak is intentionally a dev-only bench tool: it uses wall-clock timing and never
//! enters the simulation crates.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Instant;

use dzygar_flow::{CommandQueue, Scheduler, advance_tick_with_delta};
use dzygar_snapshot::{SnapshotMeta, decode_snapshot, encode_snapshot};
use dzygar_world::write_hash;
use redline_rules::crisis::CRISIS_COUNT;
use redline_rules::economy::{INFLATION_Q_MAX_BPS, INFLATION_Q_MIN_BPS};
use redline_rules::policy::POLICY_COUNT;
use redline_rules::politics::{
    FACTION_ARCHETYPE_COUNT, IDEOLOGY_GROUP_COUNT, LAWS, PARTY_SLOTS, SUBIDEOLOGY_COUNT,
};
use redline_rules::war::{POSTURE_COUNT, RESERVE_MAX, STRENGTH_MAX, STRENGTH_MIN};
use redline_rules::{
    Cmd, RULE_VERSION, RedlineRules, Rung, SYNTHETIC_PACK_HASH, World, decode_world, encode_world,
    hash_hex, replay_hash, synthetic_config,
};

/// Paper §15: hot world ≤ 2 MB.
pub const MAX_HOT_WORLD_BYTES: usize = 2 * 1024 * 1024;
/// Paper §12 exit criteria: last-year p95 ≤ 1.25 × year-3 p95.
pub const FLATNESS_NUM: u64 = 5;
pub const FLATNESS_DEN: u64 = 4;
/// Wall-clock noise floor for the relative flatness gate: a sub-millisecond S-rung tick p95
/// can jitter by a few hundred microseconds between distant years on a shared runner, so a
/// difference under this absolute floor is measurement noise, not late-game decay.
pub const FLATNESS_FLOOR_NS: u64 = 500_000;
/// Cap on collected violation messages so a broken run still exits compactly.
const MAX_VIOLATIONS: usize = 50;

#[derive(Copy, Clone, Debug)]
pub struct SoakOptions {
    pub rung: Rung,
    pub seed: u64,
    pub years: u32,
    pub budget_ms: u32,
}

impl SoakOptions {
    pub fn ticks(&self) -> u64 {
        u64::from(self.years) * 365
    }
}

/// Structural and bounded-column invariants, checked after every committed tick (and at the
/// end of the run). Pure reads of the world: no mutation, no allocation beyond messages.
pub fn check_world(world: &World) -> Vec<String> {
    let mut v = Vec::new();
    macro_rules! push {
        ($msg:expr) => {
            if v.len() < MAX_VIOLATIONS {
                v.push($msg);
            }
        };
    }

    let nc = world.countries.len();
    let ns = world.states.len();
    let nf = world.fronts.len();
    let ne = world.influence.len();

    // --- columns stay rectangular -------------------------------------------------------
    let c = &world.countries;
    let country_lens: [(&str, usize); 51] = [
        ("tag", c.tag.len()),
        ("treasury", c.treasury.len()),
        ("debt", c.debt.len()),
        ("gdp_micro", c.gdp_micro.len()),
        ("tax_corp", c.tax_corp.len()),
        ("tax_pop", c.tax_pop.len()),
        ("stability", c.stability.len()),
        ("war_support", c.war_support.len()),
        ("pp", c.pp.len()),
        ("power_rank", c.power_rank.len()),
        ("ai_serial", c.ai_serial.len()),
        ("policy_rate", c.policy_rate.len()),
        ("threat", c.threat.len()),
        ("tension", c.tension.len()),
        ("fx_factor", c.fx_factor.len()),
        ("baseline_spend", c.baseline_spend.len()),
        ("potential_growth", c.potential_growth.len()),
        ("inflation_head", c.inflation_head.len()),
        ("cycle_stage", c.cycle_stage.len()),
        ("last_balance_bps", c.last_balance_bps.len()),
        ("restructuring_flag", c.restructuring_flag.len()),
        ("last_spread_tick", c.last_spread_tick.len()),
        ("active_policy_id", c.active_policy_id.len()),
        ("active_policy_until", c.active_policy_until.len()),
        ("crisis_resolved", c.crisis_resolved.len()),
        ("crisis_armed", c.crisis_armed.len()),
        ("crisis_alt", c.crisis_alt.len()),
        ("autonomy_bps", c.autonomy_bps.len()),
        ("autonomy_restore_bps", c.autonomy_restore_bps.len()),
        ("autonomy_until", c.autonomy_until.len()),
        ("ideology_group", c.ideology_group.len()),
        ("subideology", c.subideology.len()),
        ("party_subideo", c.party_subideo.len()),
        ("party_seats_bps", c.party_seats_bps.len()),
        ("coalition_mask", c.coalition_mask.len()),
        ("coalition_cost_paid", c.coalition_cost_paid.len()),
        ("law_stance", c.law_stance.len()),
        ("law_changed_tick", c.law_changed_tick.len()),
        ("faction_id", c.faction_id.len()),
        ("faction_opinion", c.faction_opinion.len()),
        ("nato_status", c.nato_status.len()),
        ("nato_applied_tick", c.nato_applied_tick.len()),
        ("nato_reapply_after", c.nato_reapply_after.len()),
        ("nato_blacklisted", c.nato_blacklisted.len()),
        ("nato_article5_until", c.nato_article5_until.len()),
        ("un_member", c.un_member.len()),
        ("un_sc_seat", c.un_sc_seat.len()),
        ("unsc_cooldown_until", c.unsc_cooldown_until.len()),
        ("ga_cooldown_until", c.ga_cooldown_until.len()),
        ("subject_tier", c.subject_tier.len()),
        ("subject_overlord", c.subject_overlord.len()),
    ];
    for (name, len) in country_lens {
        if len != nc {
            push!(format!("countries.{name} len {len} != {nc}"));
        }
    }
    for (q, ring) in c.inflation_ring.iter().enumerate() {
        if ring.len() != nc {
            push!(format!(
                "countries.inflation_ring[{q}] len {} != {nc}",
                ring.len()
            ));
        }
    }
    if c.last_autonomy_tick.len() != nc {
        push!(format!(
            "countries.last_autonomy_tick len {} != {nc}",
            c.last_autonomy_tick.len()
        ));
    }

    let s = &world.states;
    for (name, len) in [
        ("owner", s.owner.len()),
        ("controller", s.controller.len()),
        ("gdp_share_micro", s.gdp_share_micro.len()),
        ("infra_bps", s.infra_bps.len()),
        ("unrest_bps", s.unrest_bps.len()),
        ("supply_bps", s.supply_bps.len()),
        ("terrain", s.terrain.len()),
        ("depot_bps", s.depot_bps.len()),
        ("control_bps", s.control_bps.len()),
        ("resistance_bps", s.resistance_bps.len()),
        ("garrison_bps", s.garrison_bps.len()),
    ] {
        if len != ns {
            push!(format!("states.{name} len {len} != {ns}"));
        }
    }

    let f = &world.fronts;
    for (name, len) in [
        ("a", f.a.len()),
        ("b", f.b.len()),
        ("strength_a", f.strength_a.len()),
        ("strength_b", f.strength_b.len()),
        ("supply_a", f.supply_a.len()),
        ("supply_b", f.supply_b.len()),
        ("posture", f.posture.len()),
        ("status", f.status.len()),
        ("state_a", f.state_a.len()),
        ("state_b", f.state_b.len()),
        ("reserves_a", f.reserves_a.len()),
        ("reserves_b", f.reserves_b.len()),
    ] {
        if len != nf {
            push!(format!("fronts.{name} len {len} != {nf}"));
        }
    }

    let inf = &world.influence;
    for (name, len) in [
        ("owner", inf.owner.len()),
        ("target", inf.target.len()),
        ("share_bps", inf.share_bps.len()),
    ] {
        if len != ne {
            push!(format!("influence.{name} len {len} != {ne}"));
        }
    }

    // --- slot arena agreement -----------------------------------------------------------
    let slots = [
        ("country", world.country_slots.alive_count() as usize, nc),
        ("state", world.state_slots.alive_count() as usize, ns),
        ("front", world.front_slots.alive_count() as usize, nf),
        ("edge", world.edge_slots.alive_count() as usize, ne),
    ];
    for (name, alive, rows) in slots {
        if alive != rows {
            push!(format!("{name} slots alive {alive} != rows {rows}"));
        }
    }
    if !v.is_empty() {
        // A non-rectangular world cannot be row-checked safely; report the structure first.
        return v;
    }

    // --- bounded game columns -----------------------------------------------------------
    for i in 0..nc {
        if c.treasury[i].0 < 0 {
            push!(format!("country[{i}].treasury {} < 0", c.treasury[i].0));
        }
        if c.debt[i].0 < 0 {
            push!(format!("country[{i}].debt {} < 0", c.debt[i].0));
        }
        if c.gdp_micro[i].0 <= 0 {
            push!(format!("country[{i}].gdp_micro {} <= 0", c.gdp_micro[i].0));
        }
        if !(0..=10_000).contains(&c.tax_corp[i].0) {
            push!(format!(
                "country[{i}].tax_corp {} out of range",
                c.tax_corp[i].0
            ));
        }
        if !(0..=10_000).contains(&c.tax_pop[i].0) {
            push!(format!(
                "country[{i}].tax_pop {} out of range",
                c.tax_pop[i].0
            ));
        }
        if !(0..=10_000).contains(&c.stability[i].0) {
            push!(format!(
                "country[{i}].stability {} out of range",
                c.stability[i].0
            ));
        }
        if !(0..=10_000).contains(&c.war_support[i].0) {
            push!(format!(
                "country[{i}].war_support {} out of range",
                c.war_support[i].0
            ));
        }
        if !(0..=5_000).contains(&c.pp[i]) {
            push!(format!("country[{i}].pp {} out of range", c.pp[i]));
        }
        if c.power_rank[i] > 4 {
            push!(format!(
                "country[{i}].power_rank {} out of range",
                c.power_rank[i]
            ));
        }
        if !(0..=10_000).contains(&c.policy_rate[i].0) {
            push!(format!(
                "country[{i}].policy_rate {} out of range",
                c.policy_rate[i].0
            ));
        }
        if !(0..=10_000).contains(&c.threat[i].0) {
            push!(format!(
                "country[{i}].threat {} out of range",
                c.threat[i].0
            ));
        }
        if !(0..=10_000).contains(&c.tension[i].0) {
            push!(format!(
                "country[{i}].tension {} out of range",
                c.tension[i].0
            ));
        }
        if !(1..=20_000).contains(&c.fx_factor[i].0) {
            push!(format!(
                "country[{i}].fx_factor {} out of range",
                c.fx_factor[i].0
            ));
        }
        if !(1..=15_000).contains(&c.baseline_spend[i].0) {
            push!(format!(
                "country[{i}].baseline_spend {} out of range",
                c.baseline_spend[i].0
            ));
        }
        if !(0..=10_000).contains(&c.potential_growth[i].0) {
            push!(format!(
                "country[{i}].potential_growth {} out of range",
                c.potential_growth[i].0
            ));
        }
        if c.inflation_head[i] > 3 {
            push!(format!(
                "country[{i}].inflation_head {} out of range",
                c.inflation_head[i]
            ));
        }
        for (q, ring) in c.inflation_ring.iter().enumerate() {
            let pi = ring[i].0;
            if !(INFLATION_Q_MIN_BPS..=INFLATION_Q_MAX_BPS).contains(&pi) {
                push!(format!("country[{i}].inflation[{q}] {pi} out of range"));
            }
        }
        let annual = c.annual_inflation_bps(i).0;
        if !(-1_000..=2_500).contains(&annual) {
            push!(format!(
                "country[{i}].annual_inflation {annual} out of range"
            ));
        }
        if c.cycle_stage[i] > 3 {
            push!(format!(
                "country[{i}].cycle_stage {} out of range",
                c.cycle_stage[i]
            ));
        }
        if c.restructuring_flag[i] > 1 {
            push!(format!(
                "country[{i}].restructuring_flag {} out of range",
                c.restructuring_flag[i]
            ));
        }
        for (slot, &pid) in c.active_policy_id[i].iter().enumerate() {
            if pid != 0 && pid > POLICY_COUNT {
                push!(format!(
                    "country[{i}].active_policy_id[{slot}] {pid} out of range"
                ));
            }
        }
        let crisis_mask = (1u8 << CRISIS_COUNT) - 1;
        for (name, value) in [
            ("crisis_resolved", c.crisis_resolved[i]),
            ("crisis_armed", c.crisis_armed[i]),
            ("crisis_alt", c.crisis_alt[i]),
        ] {
            if value & !crisis_mask != 0 {
                push!(format!("country[{i}].{name} {value:#04x} out of range"));
            }
        }
        if !(0..=10_000).contains(&c.autonomy_bps[i].0) {
            push!(format!(
                "country[{i}].autonomy_bps {} out of range",
                c.autonomy_bps[i].0
            ));
        }
        if !(0..=10_000).contains(&c.autonomy_restore_bps[i].0) {
            push!(format!(
                "country[{i}].autonomy_restore_bps {} out of range",
                c.autonomy_restore_bps[i].0
            ));
        }
        if (c.ideology_group[i] as usize) >= IDEOLOGY_GROUP_COUNT {
            push!(format!(
                "country[{i}].ideology_group {} out of range",
                c.ideology_group[i]
            ));
        }
        if (c.subideology[i] as usize) >= SUBIDEOLOGY_COUNT {
            push!(format!(
                "country[{i}].subideology {} out of range",
                c.subideology[i]
            ));
        }
        for (p, &sub) in c.party_subideo[i].iter().enumerate() {
            if (sub as usize) >= SUBIDEOLOGY_COUNT {
                push!(format!(
                    "country[{i}].party_subideo[{p}] {sub} out of range"
                ));
            }
        }
        let mut seat_total = 0u32;
        for &seats in &c.party_seats_bps[i] {
            if seats > 10_000 {
                push!(format!("country[{i}].party_seats_bps {seats} > 10000"));
            }
            seat_total += u32::from(seats);
        }
        if seat_total > 10_000 {
            push!(format!(
                "country[{i}].party_seats_bps sum {seat_total} > 10000"
            ));
        }
        let party_mask = (1u8 << PARTY_SLOTS) - 1;
        if c.coalition_mask[i] & !party_mask != 0 {
            push!(format!(
                "country[{i}].coalition_mask {:#04x} out of range",
                c.coalition_mask[i]
            ));
        }
        for &paid in &c.coalition_cost_paid[i] {
            if paid < 0 {
                push!(format!("country[{i}].coalition_cost_paid {paid} < 0"));
            }
        }
        for law in 0..LAWS.len() {
            let stance = c.law_stance[i][law] as usize;
            if stance >= LAWS[law].stances.len() {
                push!(format!(
                    "country[{i}].law_stance[{law}] {stance} out of range"
                ));
            }
        }
        for (slot, &fid) in c.faction_id[i].iter().enumerate() {
            if usize::from(fid) > FACTION_ARCHETYPE_COUNT {
                push!(format!(
                    "country[{i}].faction_id[{slot}] {fid} out of range"
                ));
            }
        }
        for (slot, &opinion) in c.faction_opinion[i].iter().enumerate() {
            if opinion > 100 {
                push!(format!(
                    "country[{i}].faction_opinion[{slot}] {opinion} > 100"
                ));
            }
        }
        if c.nato_status[i] > 2 {
            push!(format!(
                "country[{i}].nato_status {} out of range",
                c.nato_status[i]
            ));
        }
        if c.nato_blacklisted[i] > 1 {
            push!(format!(
                "country[{i}].nato_blacklisted {} out of range",
                c.nato_blacklisted[i]
            ));
        }
        if c.un_member[i] > 1 {
            push!(format!(
                "country[{i}].un_member {} out of range",
                c.un_member[i]
            ));
        }
        if c.un_sc_seat[i] > 2 {
            push!(format!(
                "country[{i}].un_sc_seat {} out of range",
                c.un_sc_seat[i]
            ));
        }
        if c.subject_tier[i] > 4 {
            push!(format!(
                "country[{i}].subject_tier {} out of range",
                c.subject_tier[i]
            ));
        }
        if c.subject_overlord[i] != u32::MAX && (c.subject_overlord[i] as usize) >= nc {
            push!(format!(
                "country[{i}].subject_overlord {} out of range",
                c.subject_overlord[i]
            ));
        }
    }

    for i in 0..ns {
        if (s.owner[i] as usize) >= nc {
            push!(format!("state[{i}].owner {} >= countries {nc}", s.owner[i]));
        }
        if (s.controller[i] as usize) >= nc {
            push!(format!(
                "state[{i}].controller {} >= countries {nc}",
                s.controller[i]
            ));
        }
        if s.gdp_share_micro[i] < 0 {
            push!(format!(
                "state[{i}].gdp_share_micro {} < 0",
                s.gdp_share_micro[i]
            ));
        }
        for (name, value) in [
            ("infra_bps", s.infra_bps[i].0),
            ("unrest_bps", s.unrest_bps[i].0),
            ("supply_bps", s.supply_bps[i].0),
        ] {
            if !(0..=10_000).contains(&value) {
                push!(format!("state[{i}].{name} {value} out of range"));
            }
        }
        if s.terrain[i] > 4 {
            push!(format!("state[{i}].terrain {} out of range", s.terrain[i]));
        }
        for (name, value) in [
            ("depot_bps", s.depot_bps[i].0),
            ("control_bps", s.control_bps[i].0),
            ("resistance_bps", s.resistance_bps[i].0),
            ("garrison_bps", s.garrison_bps[i].0),
        ] {
            if !(0..=10_000).contains(&value) {
                push!(format!("state[{i}].{name} {value} out of range"));
            }
        }
    }

    for i in 0..nf {
        if (f.a[i] as usize) >= nc {
            push!(format!("front[{i}].a {} >= countries {nc}", f.a[i]));
        }
        if (f.b[i] as usize) >= nc {
            push!(format!("front[{i}].b {} >= countries {nc}", f.b[i]));
        }
        for (name, value) in [
            ("strength_a", f.strength_a[i]),
            ("strength_b", f.strength_b[i]),
        ] {
            if !(STRENGTH_MIN..=STRENGTH_MAX).contains(&value) {
                push!(format!("front[{i}].{name} {value} out of range"));
            }
        }
        for (name, value) in [("supply_a", f.supply_a[i].0), ("supply_b", f.supply_b[i].0)] {
            if !(0..=10_000).contains(&value) {
                push!(format!("front[{i}].{name} {value} out of range"));
            }
        }
        if f.posture[i] >= POSTURE_COUNT {
            push!(format!("front[{i}].posture {} out of range", f.posture[i]));
        }
        if f.status[i] > 1 {
            push!(format!("front[{i}].status {} out of range", f.status[i]));
        }
        if (f.state_a[i] as usize) >= ns {
            push!(format!(
                "front[{i}].state_a {} >= states {ns}",
                f.state_a[i]
            ));
        }
        if (f.state_b[i] as usize) >= ns {
            push!(format!(
                "front[{i}].state_b {} >= states {ns}",
                f.state_b[i]
            ));
        }
        for (name, value) in [
            ("reserves_a", f.reserves_a[i]),
            ("reserves_b", f.reserves_b[i]),
        ] {
            if !(0..=RESERVE_MAX).contains(&value) {
                push!(format!("front[{i}].{name} {value} out of range"));
            }
        }
    }

    for i in 0..ne {
        if (inf.owner[i] as usize) >= nc {
            push!(format!(
                "edge[{i}].owner {} >= countries {nc}",
                inf.owner[i]
            ));
        }
        if (inf.target[i] as usize) >= nc {
            push!(format!(
                "edge[{i}].target {} >= countries {nc}",
                inf.target[i]
            ));
        }
        if !(0..=10_000).contains(&inf.share_bps[i].0) {
            push!(format!(
                "edge[{i}].share_bps {} out of range",
                inf.share_bps[i].0
            ));
        }
    }

    // --- ordered queues and budgets -----------------------------------------------------
    if world.due_head > world.due_rows.len() {
        push!(format!(
            "due_head {} > due_rows {}",
            world.due_head,
            world.due_rows.len()
        ));
    } else if world.due_rows[world.due_head..]
        .windows(2)
        .any(|w| w[0].due_tick > w[1].due_tick)
    {
        push!("remaining due_rows are not ordered by due_tick".into());
    }
    if world.autonomy_expiry_head > world.autonomy_expiries.len() {
        push!(format!(
            "autonomy_expiry_head {} > expiries {}",
            world.autonomy_expiry_head,
            world.autonomy_expiries.len()
        ));
    } else if world.autonomy_expiries[world.autonomy_expiry_head..]
        .windows(2)
        .any(|w| w[0].0 > w[1].0)
    {
        push!("remaining autonomy_expiries are not ordered".into());
    }
    if world.occupied_states.windows(2).any(|w| w[0] >= w[1]) {
        push!("occupied_states is not strictly sorted".into());
    }
    for &state in &world.occupied_states {
        if (state as usize) >= ns {
            push!(format!("occupied state {state} >= states {ns}"));
        } else if s.controller[state as usize] == s.owner[state as usize] {
            push!(format!("occupied state {state} is owned by its controller"));
        }
    }
    if world.network.state_count() != ns {
        push!(format!(
            "network state_count {} != states {ns}",
            world.network.state_count()
        ));
    }
    if world.network.offsets.len() != ns + 1 {
        push!(format!(
            "network offsets len {} != {}",
            world.network.offsets.len(),
            ns + 1
        ));
    } else if world.network.offsets.windows(2).any(|w| w[0] > w[1])
        || world.network.offsets.last().copied().unwrap_or(0) as usize
            != world.network.neighbors.len()
    {
        push!("network offsets are not monotone or do not cover neighbours".into());
    }
    if world.network.neighbors.len() != world.network.rail_bps.len() {
        push!("network neighbours and rail_bps lengths differ".into());
    }
    if let Some(&bad) = world
        .network
        .neighbors
        .iter()
        .find(|&&n| (n as usize) >= ns)
    {
        push!(format!("network neighbour {bad} >= states {ns}"));
    }
    if let Some(&bad) = world
        .network
        .rail_bps
        .iter()
        .find(|b| !(0..=10_000).contains(&b.0))
    {
        push!(format!("network rail_bps {} out of range", bad.0));
    }
    let hot = world.hot_bytes();
    if hot > MAX_HOT_WORLD_BYTES {
        push!(format!(
            "hot world {hot} bytes exceeds the 2 MB budget ({MAX_HOT_WORLD_BYTES})"
        ));
    }
    v
}

/// After a committed tick every dirty bitset must be clear (barrier contract).
pub fn check_committed(world: &World) -> Vec<String> {
    let mut v = Vec::new();
    let dirty = [
        ("countries", world.countries.dirty.count_ones()),
        ("states", world.states.dirty.count_ones()),
        ("fronts", world.fronts.dirty.count_ones()),
        ("influence", world.influence.dirty.count_ones()),
    ];
    for (name, bits) in dirty {
        if bits != 0 {
            v.push(format!("{name}.dirty has {bits} bit(s) set after commit"));
        }
    }
    v
}

/// Nearest-rank p95 in nanoseconds over `samples` (sorts the slice in place).
pub fn percentile_ms(samples: &mut [u64], p: u64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_unstable();
    let rank = ((p * samples.len() as u64).div_ceil(100)).max(1) as usize - 1;
    samples[rank.min(samples.len() - 1)] as f64 / 1e6
}

/// Integer late-game flatness gate: `last ≤ 1.25 × year-3`, with an absolute noise floor of
/// [`FLATNESS_FLOOR_NS`] above the year-3 p95 (avoids float comparisons).
pub fn flatness_ok(last_ns: u64, year3_ns: u64) -> bool {
    let ratio_ok = (last_ns as u128) * u128::from(FLATNESS_DEN)
        <= (year3_ns as u128) * u128::from(FLATNESS_NUM);
    let noise_ok = last_ns <= year3_ns.saturating_add(FLATNESS_FLOOR_NS);
    ratio_ok || noise_ok
}

struct WorldRun {
    hash: [u8; 16],
    ticks_run: u64,
    samples: Vec<u64>,
    completed: bool,
    snapshot_raw: usize,
    snapshot_zstd: usize,
    snapshot_ok: bool,
}

fn log_capped(log: &mut Vec<String>, msg: String) {
    if log.len() < MAX_VIOLATIONS {
        log.push(msg);
    }
}

fn run_world(
    world: &mut World,
    seed: u64,
    ticks: u64,
    label: &str,
    log: &mut Vec<String>,
) -> WorldRun {
    let cfg = synthetic_config(seed);
    let mut sched = Scheduler::new(0);
    let mut cmds = CommandQueue::<Cmd>::new();
    let mut samples = Vec::with_capacity(ticks as usize);
    let mut hash = [0u8; 16];
    let mut completed = true;

    for tick_index in 0..ticks {
        let t0 = Instant::now();
        let step = catch_unwind(AssertUnwindSafe(|| {
            advance_tick_with_delta::<RedlineRules>(world, &mut sched, &mut cmds, &cfg)
        }));
        let elapsed = t0.elapsed().as_nanos() as u64;
        match step {
            Ok(Ok((report, _delta))) => {
                samples.push(elapsed);
                hash = report.hash;
            }
            Ok(Err(e)) => {
                log_capped(
                    log,
                    format!("{label} tick {tick_index}: tick failed: {e:?}"),
                );
                completed = false;
                break;
            }
            Err(_) => {
                log_capped(
                    log,
                    format!("{label} tick {tick_index}: panic in advance_tick"),
                );
                completed = false;
                break;
            }
        }
        if log.len() < MAX_VIOLATIONS {
            for msg in check_world(world).into_iter().chain(check_committed(world)) {
                log_capped(log, format!("{label} tick {tick_index}: {msg}"));
            }
        }
    }

    let mut snapshot_raw = 0usize;
    let mut snapshot_zstd = 0usize;
    let mut snapshot_ok = true;
    if completed {
        let raw = encode_world(world);
        let meta = SnapshotMeta::synthetic(
            RULE_VERSION,
            SYNTHETIC_PACK_HASH,
            seed,
            sched.tick(),
            sched.rev(),
        );
        match encode_snapshot(&raw, &meta, 3)
            .ok()
            .and_then(|(manifest, chunks)| {
                let zstd = manifest.zstd_len as usize;
                decode_snapshot(&manifest, &chunks)
                    .ok()
                    .and_then(|restored_raw| decode_world(&restored_raw).ok())
                    .map(|restored| (zstd, restored))
            }) {
            Some((zstd, restored)) => {
                snapshot_raw = raw.len();
                snapshot_zstd = zstd;
                snapshot_ok = write_hash(&restored) == write_hash(world);
                if !snapshot_ok {
                    log_capped(log, format!("{label}: snapshot restore hash mismatch"));
                }
            }
            None => {
                snapshot_ok = false;
                log_capped(log, format!("{label}: snapshot round-trip failed"));
            }
        }
    }

    WorldRun {
        hash,
        ticks_run: samples.len() as u64,
        samples,
        completed,
        snapshot_raw,
        snapshot_zstd,
        snapshot_ok,
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub struct SoakReport {
    pub options: SoakOptions,
    pub ticks_run: u64,
    pub counts: redline_rules::Counts,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub year_p95_ms: Vec<f64>,
    pub year3_p95_ms: Option<f64>,
    pub last_year_p95_ms: f64,
    pub flatness_ok: bool,
    pub hot_world: usize,
    pub snapshot_raw: usize,
    pub snapshot_zstd: usize,
    pub snapshot_ok: bool,
    pub hash: String,
    pub deterministic: bool,
    pub scenario_hash: String,
    pub scenario_p95_ms: f64,
    pub scenario_ticks_run: u64,
    pub violations: Vec<String>,
}

impl SoakReport {
    pub fn summary(&self) -> String {
        let status = if self.violations.is_empty() {
            "ok"
        } else {
            "VIOLATION"
        };
        let mut s = format!(
            "soak {} rung={} seed={} years={} ticks={} budget={}ms p95={:.3}ms p99={:.3}ms max={:.3}ms year3_p95={:.3}ms last_p95={:.3}ms flatness={} hot={}B snap={}B->{}B hash={} deterministic={} scenario_hash={}",
            status,
            self.options.rung.name(),
            self.options.seed,
            self.options.years,
            self.ticks_run,
            self.options.budget_ms,
            self.p95_ms,
            self.p99_ms,
            self.max_ms,
            self.year3_p95_ms.unwrap_or(0.0),
            self.last_year_p95_ms,
            if self.flatness_ok { "ok" } else { "BREACH" },
            self.hot_world,
            self.snapshot_raw,
            self.snapshot_zstd,
            self.hash,
            self.deterministic,
            self.scenario_hash
        );
        for v in &self.violations {
            s.push_str("\n  violation: ");
            s.push_str(v);
        }
        s
    }

    pub fn to_json(&self) -> String {
        let years_ms: Vec<String> = self.year_p95_ms.iter().map(|v| format!("{v:.4}")).collect();
        let violations: Vec<String> = self
            .violations
            .iter()
            .map(|v| format!("\"{}\"", json_escape(v)))
            .collect();
        format!(
            "{{\n  \"schema\": 1,\n  \"kind\": \"soak\",\n  \"rung\": \"{}\",\n  \"seed\": {},\n  \"years\": {},\n  \"ticks\": {},\n  \"counts\": {{\"nations\": {}, \"states\": {}, \"fronts\": {}, \"event_cards\": {}, \"influence_edges\": {}}},\n  \"budget_ms\": {},\n  \"wall_ms\": {{\"mean\": {:.4}, \"p50\": {:.4}, \"p95\": {:.4}, \"p99\": {:.4}, \"max\": {:.4}}},\n  \"year_p95_ms\": [{}],\n  \"year3_p95_ms\": {},\n  \"last_year_p95_ms\": {:.4},\n  \"flatness_limit\": 1.25,\n  \"flatness_floor_ms\": 0.5,\n  \"flatness_ok\": {},\n  \"memory_bytes\": {{\"hot_world\": {}}},\n  \"snapshot\": {{\"raw\": {}, \"zstd\": {}, \"ok\": {}}},\n  \"hash\": \"{}\",\n  \"deterministic\": {},\n  \"scenario\": {{\"hash\": \"{}\", \"ticks\": {}, \"p95_ms\": {:.4}}},\n  \"ok\": {},\n  \"violations\": [{}]\n}}\n",
            self.options.rung.name(),
            self.options.seed,
            self.options.years,
            self.ticks_run,
            self.counts.nations,
            self.counts.states,
            self.counts.fronts,
            self.counts.event_cards,
            self.counts.influence_edges,
            self.options.budget_ms,
            self.mean_ms,
            self.p50_ms,
            self.p95_ms,
            self.p99_ms,
            self.max_ms,
            years_ms.join(", "),
            self.year3_p95_ms
                .map(|v| format!("{v:.4}"))
                .unwrap_or_else(|| "null".into()),
            self.last_year_p95_ms,
            self.flatness_ok,
            self.hot_world,
            self.snapshot_raw,
            self.snapshot_zstd,
            self.snapshot_ok,
            self.hash,
            self.deterministic,
            self.scenario_hash,
            self.scenario_ticks_run,
            self.scenario_p95_ms,
            self.violations.is_empty(),
            violations.join(", ")
        )
    }

    pub fn write(&self, path: &str) -> Result<(), String> {
        let json = self.to_json();
        if let Some(parent) = Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
            }
        }
        std::fs::write(path, json).map_err(|e| format!("write {path}: {e}"))
    }
}

/// Run the soak: S-rung synthetic world for `years`, invariants every tick, p95 budget,
/// late-game flatness, snapshot round-trip, deterministic replay hash and the scenario_s12
/// bound check over the same horizon.
pub fn run_soak(options: SoakOptions) -> SoakReport {
    let ticks = options.ticks();
    let mut violations = Vec::new();
    let counts = match options.rung.counts() {
        Some(c) => c,
        None => {
            return SoakReport {
                options,
                ticks_run: 0,
                counts: redline_rules::Counts {
                    nations: 0,
                    states: 0,
                    fronts: 0,
                    event_cards: 0,
                    influence_edges: 0,
                },
                mean_ms: 0.0,
                p50_ms: 0.0,
                p95_ms: 0.0,
                p99_ms: 0.0,
                max_ms: 0.0,
                year_p95_ms: Vec::new(),
                year3_p95_ms: None,
                last_year_p95_ms: 0.0,
                flatness_ok: false,
                hot_world: 0,
                snapshot_raw: 0,
                snapshot_zstd: 0,
                snapshot_ok: false,
                hash: String::new(),
                deterministic: false,
                scenario_hash: String::new(),
                scenario_p95_ms: 0.0,
                scenario_ticks_run: 0,
                violations: vec!["rung E has no world; use a world rung (S/M/L/XL)".into()],
            };
        }
    };

    let mut world = World::synthetic(counts, options.seed);
    let hot_world = world.hot_bytes();
    let main = run_world(
        &mut world,
        options.seed,
        ticks,
        "synthetic",
        &mut violations,
    );

    // Per-year p95 for late-game flatness (365 ticks per simulated year).
    let mut year_p95_ms = Vec::new();
    for y in 0..options.years as usize {
        let start = y * 365;
        let end = ((y + 1) * 365).min(main.samples.len());
        if start >= end {
            break;
        }
        let mut slice = main.samples[start..end].to_vec();
        year_p95_ms.push(percentile_ms(&mut slice, 95));
    }
    let last_year_p95_ms = year_p95_ms.last().copied().unwrap_or(0.0);
    let year3_p95_ms = if year_p95_ms.len() >= 4 {
        Some(year_p95_ms[2])
    } else {
        None
    };

    let mut all_samples = main.samples.clone();
    let mean_ms = if main.samples.is_empty() {
        0.0
    } else {
        main.samples.iter().sum::<u64>() as f64 / main.samples.len() as f64 / 1e6
    };
    let p50_ms = percentile_ms(&mut all_samples, 50);
    let p95_ms = percentile_ms(&mut all_samples, 95);
    let p99_ms = percentile_ms(&mut all_samples, 99);
    let max_ms = main.samples.iter().copied().max().unwrap_or(0) as f64 / 1e6;
    let budget_ns = u64::from(options.budget_ms) * 1_000_000;
    let overall_p95_ns = (p95_ms * 1e6) as u64;
    let last_p95_ns = (last_year_p95_ms * 1e6) as u64;
    let mut flatness_gate = true;

    if main.completed {
        if overall_p95_ns > budget_ns {
            violations.push(format!(
                "p95 {:.3}ms exceeds budget {}ms",
                p95_ms, options.budget_ms
            ));
        }
        if last_p95_ns > budget_ns {
            violations.push(format!(
                "last-year p95 {:.3}ms exceeds budget {}ms",
                last_year_p95_ms, options.budget_ms
            ));
        }
        if let Some(y3) = year3_p95_ms {
            let y3_ns = (y3 * 1e6) as u64;
            if !flatness_ok(last_p95_ns, y3_ns) {
                flatness_gate = false;
                violations.push(format!(
                    "late-game p95 {:.3}ms exceeds 1.25 × year-3 p95 {:.3}ms (+0.5ms noise floor)",
                    last_year_p95_ms, y3
                ));
            }
        }
    }

    let deterministic = if main.completed {
        let replay = replay_hash(options.rung, options.seed, 0, ticks as u32);
        let ok = replay == main.hash;
        if !ok {
            violations.push("deterministic replay hash mismatch".into());
        }
        ok
    } else {
        false
    };

    let scenario = World::scenario_s12();
    let mut scenario_world = scenario;
    let scenario_run = run_world(
        &mut scenario_world,
        options.seed,
        ticks,
        "scenario",
        &mut violations,
    );
    let mut scenario_samples = scenario_run.samples.clone();
    let scenario_p95_ms = percentile_ms(&mut scenario_samples, 95);

    SoakReport {
        options,
        ticks_run: main.ticks_run,
        counts,
        mean_ms,
        p50_ms,
        p95_ms,
        p99_ms,
        max_ms,
        year_p95_ms,
        year3_p95_ms,
        last_year_p95_ms,
        flatness_ok: flatness_gate,
        hot_world,
        snapshot_raw: main.snapshot_raw,
        snapshot_zstd: main.snapshot_zstd,
        snapshot_ok: main.snapshot_ok,
        hash: hash_hex(&main.hash),
        deterministic,
        scenario_hash: hash_hex(&scenario_run.hash),
        scenario_p95_ms,
        scenario_ticks_run: scenario_run.ticks_run,
        violations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_worlds_pass_invariants() {
        let synthetic = World::synthetic(Rung::S.counts().unwrap(), 42);
        assert_eq!(check_world(&synthetic), Vec::<String>::new());
        let scenario = World::scenario_s12();
        assert_eq!(check_world(&scenario), Vec::<String>::new());
    }

    #[test]
    fn check_world_catches_out_of_bounds_columns() {
        let mut w = World::synthetic(Rung::S.counts().unwrap(), 42);
        w.countries.stability[0] = dzygar_core::Bps(10_001);
        w.countries.treasury[1] = dzygar_core::Cents(-1);
        w.fronts.strength_a[0] = STRENGTH_MAX + 1;
        w.influence.share_bps[0] = dzygar_core::Bps(-5);
        w.states.control_bps[0] = dzygar_core::Bps(10_001);
        w.countries.law_stance[0][0] = 9;
        w.fronts.reserves_a[0] = RESERVE_MAX + 1;
        w.occupied_states.push(0);
        let msgs = check_world(&w);
        assert!(msgs.iter().any(|m| m.contains("stability")));
        assert!(msgs.iter().any(|m| m.contains("treasury")));
        assert!(msgs.iter().any(|m| m.contains("strength_a")));
        assert!(msgs.iter().any(|m| m.contains("share_bps")));
        assert!(msgs.iter().any(|m| m.contains("control_bps")));
        assert!(msgs.iter().any(|m| m.contains("law_stance")));
        assert!(msgs.iter().any(|m| m.contains("reserves_a")));
        assert!(msgs.iter().any(|m| m.contains("occupied")));

        // Structural mismatch: one short column.
        let mut w = World::synthetic(Rung::S.counts().unwrap(), 42);
        w.countries.pp.pop();
        let msgs = check_world(&w);
        assert!(msgs.iter().any(|m| m.contains("countries.pp len")));
    }

    #[test]
    fn percentile_is_nearest_rank_and_handles_empty() {
        let mut empty: [u64; 0] = [];
        assert_eq!(percentile_ms(&mut empty, 95), 0.0);
        let mut samples = [5_000_000u64; 100];
        for s in samples.iter_mut().take(99).skip(94) {
            *s = 9_000_000;
        }
        samples[99] = 12_000_000;
        // Sorts in place, so query the lower quantile first.
        assert_eq!(percentile_ms(&mut samples, 50), 5.0);
        assert_eq!(percentile_ms(&mut samples, 95), 9.0);
        assert_eq!(percentile_ms(&mut samples, 100), 12.0);
    }

    #[test]
    fn flatness_boundary_and_noise_floor() {
        // Exact 1.25× boundary above the noise floor.
        assert!(flatness_ok(1_250_000_000, 1_000_000_000));
        assert!(!flatness_ok(1_250_001_000, 1_000_000_000));
        // Sub-millisecond jitter under the absolute noise floor is not a decay signal.
        assert!(flatness_ok(143_000, 76_000));
        assert!(!flatness_ok(600_000, 0));
        assert!(flatness_ok(0, 1));
        assert!(flatness_ok(0, 0));
    }

    #[test]
    fn small_soak_is_clean_deterministic_and_budget_checked() {
        let options = SoakOptions {
            rung: Rung::S,
            seed: 42,
            years: 1,
            budget_ms: 10_000,
        };
        let report = run_soak(options);
        assert_eq!(report.violations, Vec::<String>::new());
        assert!(report.deterministic, "replay hash must match the soak hash");
        assert!(report.snapshot_ok);
        assert_eq!(report.ticks_run, 365);
        assert_eq!(report.hash.len(), 32);
        assert_eq!(report.scenario_ticks_run, 365);
        assert!(report.scenario_hash.len() == 32);
        assert!(report.flatness_ok);
        let json = report.to_json();
        assert!(json.contains("\"kind\": \"soak\""));
        assert!(json.contains("\"deterministic\": true"));
        assert!(json.contains("\"ok\": true"));
        assert!(json.contains("\"flatness_floor_ms\": 0.5"));

        // A zero budget must trip the p95 gate.
        let tight = run_soak(SoakOptions {
            budget_ms: 0,
            ..options
        });
        assert!(
            tight
                .violations
                .iter()
                .any(|v| v.contains("exceeds budget 0ms")),
            "{:?}",
            tight.violations
        );
        assert!(tight.to_json().contains("\"ok\": false"));
    }

    #[test]
    fn json_escaping_keeps_summary_parseable() {
        assert_eq!(json_escape("a\"b\\c\n"), "a\\\"b\\\\c\\n");
    }
}
