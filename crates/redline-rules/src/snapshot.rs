//! Lossless snapshot of the whole Redline [`World`] (paper §05, D9): every column, slot table,
//! free stack, dirty bitset, due row, bloc record and the dormant-card count round-trips
//! byte-for-byte in meaning, so a restored world continues to the same canonical hash.
//!
//! The derived influence buckets are rebuilt from the edge slots on decode, never stored.

use dzygar_core::{Bps, Cents, Micro};
use dzygar_snapshot::{ByteReader, ByteWriter, SnapshotError};
use dzygar_world::{BitSet, Slots};

use crate::arenas::{CountryArena, DueRow, FrontArena, InfluenceArena, StateArena};
use crate::supply::StateNetwork;
use crate::world::{BlocRecord, STAGGER_BUCKETS, World};

/// Magic + layout version of the Redline world snapshot body. v8 combines the Phase 1 slice
/// columns, the Phase 2 statecraft/content state (politics, UN/NATO/subjects, compiled history
/// runtime, industry/tech, corruption, sanctions, decisions) and the Phase 3 runtime state
/// (supply network, occupation, air/naval pools, warheads/deterrence, crisis signal wake masks,
/// front wake bitsets/manual orders, AI sweep cursor).
pub const WORLD_SNAPSHOT_MAGIC: [u8; 4] = *b"RLW8";
pub const WORLD_SNAPSHOT_VERSION: u16 = 8;

fn write_bitset(w: &mut ByteWriter, b: &BitSet) -> Result<(), SnapshotError> {
    w.write_u32(b.len());
    let word_count = u32::try_from(b.words().len()).map_err(|_| SnapshotError::BadLength)?;
    w.write_u32(word_count);
    for word in b.words() {
        w.write_u64(*word);
    }
    Ok(())
}

fn read_bitset(r: &mut ByteReader<'_>) -> Result<BitSet, SnapshotError> {
    let len = r.read_u32()?;
    let word_count = r.read_u32()? as usize;
    if word_count.saturating_mul(8) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut words = Vec::with_capacity(word_count);
    for _ in 0..word_count {
        words.push(r.read_u64()?);
    }
    Ok(BitSet::from_words(words, len))
}

fn write_slots(w: &mut ByteWriter, slots: &Slots) -> Result<(), SnapshotError> {
    w.write_blob(slots.generations())?;
    write_bitset(w, slots.alive_bits())?;
    w.write_u32_slice(slots.free_stack())?;
    Ok(())
}

fn read_slots(r: &mut ByteReader<'_>) -> Result<Slots, SnapshotError> {
    let gens = r.read_blob()?.to_vec();
    let alive = read_bitset(r)?;
    let free = r.read_u32_vec()?;
    if free.iter().any(|slot| (*slot as usize) >= gens.len()) {
        return Err(SnapshotError::Corrupt("slot free list"));
    }
    Ok(Slots::from_parts(gens, alive, free))
}

fn check_len(rows: usize, len: usize, what: &'static str) -> Result<(), SnapshotError> {
    if len != rows {
        return Err(SnapshotError::Corrupt(what));
    }
    Ok(())
}

fn write_i32s<T>(
    w: &mut ByteWriter,
    values: &[T],
    f: impl Fn(&T) -> i32,
) -> Result<(), SnapshotError> {
    let v: Vec<i32> = values.iter().map(f).collect();
    w.write_i32_slice(&v)
}

fn write_i64s<T>(
    w: &mut ByteWriter,
    values: &[T],
    f: impl Fn(&T) -> i64,
) -> Result<(), SnapshotError> {
    let v: Vec<i64> = values.iter().map(f).collect();
    w.write_i64_slice(&v)
}

fn i32_vec_to_bps(v: Vec<i32>) -> Vec<Bps> {
    v.into_iter().map(Bps).collect()
}

/// Encode the whole world into a self-describing little-endian snapshot body.
pub fn encode_world(world: &World) -> Vec<u8> {
    let mut w = ByteWriter::with_capacity(12_000 + world.hot_bytes());

    w.write_raw(&WORLD_SNAPSHOT_MAGIC);
    w.write_u16(WORLD_SNAPSHOT_VERSION);
    w.write_u32(world.dormant_cards);
    w.write_u32(world.blocs.len() as u32);
    for bloc in &world.blocs {
        w.write_raw(&bloc.tag);
        w.write_u16(bloc.member_mask);
    }
    w.write_u32(world.nato_leader);
    w.write_u32(world.un_ga_members);
    w.write_i32(world.un_budget_rate_bps);
    w.write_u64(world.un_last_result_tick);
    w.write_u8(world.un_last_result_passed);
    w.write_u8(u8::from(world.un.active));
    w.write_u8(world.un.motion);
    w.write_u32(world.un.proposer);
    w.write_u32(world.un.target);
    w.write_i32(world.un.rate_bps);
    w.write_u64(world.un.opened_tick);
    w.write_u64(world.un.closes_tick);
    w.write_u16(world.un.yes);
    w.write_u16(world.un.no);
    w.write_u16(world.un.abstain);
    w.write_u8(u8::from(world.un.p5_veto));
    w.write_u16(world.un.seats_total);
    w.write_u32(world.un.pending_voters.len() as u32);
    for v in &world.un.pending_voters {
        w.write_u32(*v);
    }
    w.write_u64(world.autonomy_expiry_head as u64);
    w.write_u32(world.autonomy_expiries.len() as u32);
    for (tick, slot) in &world.autonomy_expiries {
        w.write_u64(*tick);
        w.write_u32(*slot);
    }
    w.write_u64(world.due_head as u64);
    w.write_u32(world.due_rows.len() as u32);
    for row in &world.due_rows {
        w.write_u64(row.due_tick);
        w.write_u32(row.event_id);
        w.write_u32(row.country);
    }
    w.write_u32(world.front_cursor);

    write_slots(&mut w, &world.country_slots).expect("slot table fits u32");
    write_slots(&mut w, &world.state_slots).expect("slot table fits u32");
    write_slots(&mut w, &world.front_slots).expect("slot table fits u32");
    write_slots(&mut w, &world.edge_slots).expect("slot table fits u32");

    // Countries.
    let c = &world.countries;
    w.write_u32(c.tag.len() as u32);
    for tag in &c.tag {
        w.write_raw(tag);
    }
    write_i64s(&mut w, &c.treasury, |v| v.0).expect("fits u32");
    write_i64s(&mut w, &c.debt, |v| v.0).expect("fits u32");
    write_i64s(&mut w, &c.gdp_micro, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.tax_corp, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.tax_pop, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.stability, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.war_support, |v| v.0).expect("fits u32");
    w.write_i32_slice(&c.pp).expect("fits u32");
    w.write_blob(&c.power_rank).expect("fits u32");
    w.write_u32_slice(&c.ai_serial).expect("fits u32");
    write_i32s(&mut w, &c.policy_rate, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.threat, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.tension, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.fx_factor, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.baseline_spend, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.potential_growth, |v| v.0).expect("fits u32");
    for ring in &c.inflation_ring {
        write_i32s(&mut w, ring, |v| v.0).expect("fits u32");
    }
    w.write_blob(&c.inflation_head).expect("fits u32");
    w.write_blob(&c.cycle_stage).expect("fits u32");
    write_i32s(&mut w, &c.last_balance_bps, |v| v.0).expect("fits u32");
    w.write_blob(&c.restructuring_flag).expect("fits u32");
    w.write_u64_slice(&c.last_spread_tick).expect("fits u32");
    for row in &c.active_policy_id {
        for id in row {
            w.write_u16(*id);
        }
    }
    for row in &c.active_policy_until {
        for until in row {
            w.write_u64(*until);
        }
    }
    w.write_blob(&c.crisis_resolved).expect("fits u32");
    w.write_blob(&c.crisis_armed).expect("fits u32");
    w.write_blob(&c.crisis_alt).expect("fits u32");
    write_i32s(&mut w, &c.autonomy_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.autonomy_restore_bps, |v| v.0).expect("fits u32");
    w.write_u64_slice(&c.autonomy_until).expect("fits u32");
    w.write_u64_slice(&c.last_autonomy_tick).expect("fits u32");
    w.write_blob(&c.ideology_group).expect("fits u32");
    w.write_blob(&c.subideology).expect("fits u32");
    for row in &c.party_subideo {
        w.write_raw(row);
    }
    for row in &c.party_seats_bps {
        for v in row {
            w.write_u16(*v);
        }
    }
    w.write_blob(&c.coalition_mask).expect("fits u32");
    for row in &c.coalition_cost_paid {
        for v in row {
            w.write_i32(*v);
        }
    }
    for row in &c.law_stance {
        for v in row {
            w.write_u8(*v);
        }
    }
    for row in &c.law_changed_tick {
        for v in row {
            w.write_u64(*v);
        }
    }
    for row in &c.faction_id {
        for v in row {
            w.write_u8(*v);
        }
    }
    for row in &c.faction_opinion {
        for v in row {
            w.write_u8(*v);
        }
    }
    w.write_blob(&c.nato_status).expect("fits u32");
    w.write_u64_slice(&c.nato_applied_tick).expect("fits u32");
    w.write_u64_slice(&c.nato_reapply_after).expect("fits u32");
    w.write_blob(&c.nato_blacklisted).expect("fits u32");
    w.write_u64_slice(&c.nato_article5_until).expect("fits u32");
    w.write_blob(&c.un_member).expect("fits u32");
    w.write_blob(&c.un_sc_seat).expect("fits u32");
    w.write_u64_slice(&c.unsc_cooldown_until).expect("fits u32");
    w.write_u64_slice(&c.ga_cooldown_until).expect("fits u32");
    w.write_blob(&c.subject_tier).expect("fits u32");
    w.write_u32_slice(&c.subject_overlord).expect("fits u32");
    w.write_u64_slice(&c.flags).expect("fits u32");
    w.write_blob(&c.posture).expect("fits u32");
    w.write_u64_slice(&c.tech_unlocked).expect("fits u32");
    for row in &c.research_tech {
        for v in row {
            w.write_u16(*v);
        }
    }
    for row in &c.research_progress_bps {
        for v in row {
            w.write_u16(*v);
        }
    }
    w.write_u32_slice(&c.equipment_unlocked).expect("fits u32");
    w.write_u32_slice(&c.buildings_unlocked).expect("fits u32");
    for v in &c.laws_unlocked {
        w.write_u16(*v);
    }
    for row in &c.line_equipment {
        for v in row {
            w.write_u16(*v);
        }
    }
    for row in &c.line_capacity_bps {
        for v in row {
            w.write_u16(*v);
        }
    }
    for row in &c.line_efficiency_bps {
        for v in row {
            w.write_u16(*v);
        }
    }
    for row in &c.stockpiles {
        for v in row {
            w.write_u32(*v);
        }
    }
    for row in &c.resources {
        for v in row {
            w.write_i32(*v);
        }
    }
    for row in &c.doctrine_axis {
        for v in row {
            w.write_u8(*v);
        }
    }
    for row in &c.doctrine_xp {
        for v in row {
            w.write_i32(*v);
        }
    }
    w.write_blob(&c.training_level).expect("fits u32");
    write_i32s(&mut w, &c.corruption_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.air_pool_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &c.naval_pool_bps, |v| v.0).expect("fits u32");
    let warheads: Vec<u32> = c.warheads.iter().map(|v| u32::from(*v)).collect();
    w.write_u32_slice(&warheads).expect("fits u32");
    write_i32s(&mut w, &c.survivable_fraction_bps, |v| v.0).expect("fits u32");
    let deterrence: Vec<u32> = c.deterrence_score.iter().map(|v| u32::from(*v)).collect();
    w.write_u32_slice(&deterrence).expect("fits u32");
    w.write_blob(&c.crisis_dirty_mask).expect("fits u32");
    w.write_blob(&c.crisis_signal_state).expect("fits u32");
    write_bitset(&mut w, &c.crisis_dirty).expect("fits u32");
    write_bitset(&mut w, &c.dirty).expect("fits u32");

    // States.
    let s = &world.states;
    w.write_u32_slice(&s.owner).expect("fits u32");
    w.write_u32_slice(&s.controller).expect("fits u32");
    w.write_i64_slice(&s.gdp_share_micro).expect("fits u32");
    write_i32s(&mut w, &s.infra_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &s.unrest_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &s.supply_bps, |v| v.0).expect("fits u32");
    w.write_blob(&s.terrain).expect("fits u32");
    write_i32s(&mut w, &s.depot_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &s.control_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &s.resistance_bps, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &s.garrison_bps, |v| v.0).expect("fits u32");
    write_bitset(&mut w, &s.dirty).expect("fits u32");

    // Fronts.
    let f = &world.fronts;
    w.write_u32_slice(&f.a).expect("fits u32");
    w.write_u32_slice(&f.b).expect("fits u32");
    w.write_i32_slice(&f.strength_a).expect("fits u32");
    w.write_i32_slice(&f.strength_b).expect("fits u32");
    write_i32s(&mut w, &f.supply_a, |v| v.0).expect("fits u32");
    write_i32s(&mut w, &f.supply_b, |v| v.0).expect("fits u32");
    w.write_blob(&f.posture).expect("fits u32");
    w.write_blob(&f.status).expect("fits u32");
    w.write_u32_slice(&f.state_a).expect("fits u32");
    w.write_u32_slice(&f.state_b).expect("fits u32");
    w.write_i32_slice(&f.reserves_a).expect("fits u32");
    w.write_i32_slice(&f.reserves_b).expect("fits u32");
    w.write_blob(&f.manual_order).expect("fits u32");
    w.write_blob(&f.cut_a).expect("fits u32");
    w.write_blob(&f.cut_b).expect("fits u32");
    write_bitset(&mut w, &f.wake).expect("fits u32");
    write_bitset(&mut w, &f.dirty).expect("fits u32");

    // Influence edges.
    let e = &world.influence;
    w.write_u32_slice(&e.owner).expect("fits u32");
    w.write_u32_slice(&e.target).expect("fits u32");
    write_i32s(&mut w, &e.share_bps, |v| v.0).expect("fits u32");
    write_bitset(&mut w, &e.dirty).expect("fits u32");

    // State supply network topology + active occupation set.
    w.write_u32_slice(&world.network.offsets).expect("fits u32");
    w.write_u32_slice(&world.network.neighbors)
        .expect("fits u32");
    write_i32s(&mut w, &world.network.rail_bps, |v| v.0).expect("fits u32");
    w.write_u32_slice(&world.occupied_states).expect("fits u32");
    w.write_i32(world.world_tension_bps.0);
    w.write_u8(world.campaign_mode);
    w.write_u32(world.active_modifiers.len() as u32);
    for (slot, modifier, days) in &world.active_modifiers {
        w.write_u32(*slot);
        w.write_u16(*modifier);
        w.write_u16(*days);
    }
    w.write_u32(world.history.cursors.len() as u32);
    for c in &world.history.cursors {
        w.write_u8(c.state);
        w.write_u64(c.armed_tick);
        w.write_u64(c.next_eval_tick);
        w.write_u8(c.fired_choice);
        w.write_u8(c.alt_fired);
        w.write_u64(c.resolved_tick);
    }
    w.write_u64(world.history.scheduled_head as u64);
    w.write_u32(world.history.scheduled.len() as u32);
    for d in &world.history.scheduled {
        w.write_u64(d.tick);
        w.write_u32(d.event_id);
        w.write_u8(d.kind);
    }
    w.write_u32(world.history.dirty.len() as u32);
    for id in &world.history.dirty {
        w.write_u32(*id);
    }
    w.write_u32(world.decision_cooldowns.len() as u32);
    for (slot, decision, until) in &world.decision_cooldowns {
        w.write_u32(*slot);
        w.write_u32(*decision);
        w.write_u64(*until);
    }
    w.write_u32(world.sanctions.len() as u32);
    for e in &world.sanctions {
        w.write_u32(e.target);
        w.write_u32(e.sender);
        w.write_u8(e.kind);
        w.write_u64(e.until_tick);
        w.write_u16(e.compliance_bps);
    }

    w.into_vec()
}

/// Decode a snapshot body produced by [`encode_world`], validating every length.
pub fn decode_world(bytes: &[u8]) -> Result<World, SnapshotError> {
    let mut r = ByteReader::new(bytes);
    if r.read_raw(4)? != WORLD_SNAPSHOT_MAGIC {
        return Err(SnapshotError::BadMagic);
    }
    let version = r.read_u16()?;
    if version != WORLD_SNAPSHOT_VERSION {
        return Err(if version > WORLD_SNAPSHOT_VERSION {
            SnapshotError::NewerSchema(version)
        } else {
            SnapshotError::UnsupportedSchema(version)
        });
    }
    let dormant_cards = r.read_u32()?;
    let bloc_count = r.read_u32()? as usize;
    if bloc_count.saturating_mul(10) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut blocs = Vec::with_capacity(bloc_count);
    for _ in 0..bloc_count {
        let raw = r.read_raw(8)?;
        let mut tag = [0u8; 8];
        tag.copy_from_slice(raw);
        let member_mask = r.read_u16()?;
        blocs.push(BlocRecord { tag, member_mask });
    }
    let nato_leader = r.read_u32()?;
    let un_ga_members = r.read_u32()?;
    let un_budget_rate_bps = r.read_i32()?;
    let un_last_result_tick = r.read_u64()?;
    let un_last_result_passed = r.read_u8()?;
    let un_active = r.read_u8()? != 0;
    let un_motion = r.read_u8()?;
    let un_proposer = r.read_u32()?;
    let un_target = r.read_u32()?;
    let un_rate_bps = r.read_i32()?;
    let un_opened_tick = r.read_u64()?;
    let un_closes_tick = r.read_u64()?;
    let un_yes = r.read_u16()?;
    let un_no = r.read_u16()?;
    let un_abstain = r.read_u16()?;
    let un_p5_veto = r.read_u8()? != 0;
    let un_seats_total = r.read_u16()?;
    let un_pending_len = r.read_u32()? as usize;
    if un_pending_len.saturating_mul(4) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut un_pending_voters = Vec::with_capacity(un_pending_len);
    for _ in 0..un_pending_len {
        un_pending_voters.push(r.read_u32()?);
    }
    let autonomy_expiry_head =
        usize::try_from(r.read_u64()?).map_err(|_| SnapshotError::BadLength)?;
    let expiry_count = r.read_u32()? as usize;
    if expiry_count.saturating_mul(16) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut autonomy_expiries = Vec::with_capacity(expiry_count);
    for _ in 0..expiry_count {
        autonomy_expiries.push((r.read_u64()?, r.read_u32()?));
    }
    if autonomy_expiry_head > autonomy_expiries.len() {
        return Err(SnapshotError::Corrupt("autonomy_expiry_head"));
    }
    let due_head = usize::try_from(r.read_u64()?).map_err(|_| SnapshotError::BadLength)?;
    let due_count = r.read_u32()? as usize;
    if due_count.saturating_mul(16) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut due_rows = Vec::with_capacity(due_count);
    for _ in 0..due_count {
        due_rows.push(DueRow {
            due_tick: r.read_u64()?,
            event_id: r.read_u32()?,
            country: r.read_u32()?,
        });
    }
    if due_head > due_rows.len() {
        return Err(SnapshotError::Corrupt("due_head"));
    }
    let front_cursor = r.read_u32()?;

    let country_slots = read_slots(&mut r)?;
    let state_slots = read_slots(&mut r)?;
    let front_slots = read_slots(&mut r)?;
    let edge_slots = read_slots(&mut r)?;

    // Countries.
    let c_rows = country_slots.row_count();
    let tag_len = r.read_u32()? as usize;
    if tag_len != c_rows {
        return Err(SnapshotError::Corrupt("country tag count"));
    }
    if tag_len.saturating_mul(3) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut tag = Vec::with_capacity(tag_len);
    for _ in 0..tag_len {
        let raw = r.read_raw(3)?;
        tag.push([raw[0], raw[1], raw[2]]);
    }
    let treasury = r.read_i64_vec()?.into_iter().map(Cents).collect::<Vec<_>>();
    let debt = r.read_i64_vec()?.into_iter().map(Cents).collect::<Vec<_>>();
    let gdp_micro = r.read_i64_vec()?.into_iter().map(Micro).collect::<Vec<_>>();
    let tax_corp = i32_vec_to_bps(r.read_i32_vec()?);
    let tax_pop = i32_vec_to_bps(r.read_i32_vec()?);
    let stability = i32_vec_to_bps(r.read_i32_vec()?);
    let war_support = i32_vec_to_bps(r.read_i32_vec()?);
    let pp = r.read_i32_vec()?;
    let power_rank = r.read_blob()?.to_vec();
    let ai_serial = r.read_u32_vec()?;
    let policy_rate = i32_vec_to_bps(r.read_i32_vec()?);
    let threat = i32_vec_to_bps(r.read_i32_vec()?);
    let tension = i32_vec_to_bps(r.read_i32_vec()?);
    let fx_factor = i32_vec_to_bps(r.read_i32_vec()?);
    let baseline_spend = i32_vec_to_bps(r.read_i32_vec()?);
    let potential_growth = i32_vec_to_bps(r.read_i32_vec()?);
    let inflation_ring = [
        i32_vec_to_bps(r.read_i32_vec()?),
        i32_vec_to_bps(r.read_i32_vec()?),
        i32_vec_to_bps(r.read_i32_vec()?),
        i32_vec_to_bps(r.read_i32_vec()?),
    ];
    let inflation_head = r.read_blob()?.to_vec();
    let cycle_stage = r.read_blob()?.to_vec();
    let last_balance_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let restructuring_flag = r.read_blob()?.to_vec();
    let last_spread_tick = r.read_u64_vec()?;
    let mut active_policy_id = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u16; 4];
        for id in &mut row {
            *id = r.read_u16()?;
        }
        active_policy_id.push(row);
    }
    let mut active_policy_until = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u64; 4];
        for until in &mut row {
            *until = r.read_u64()?;
        }
        active_policy_until.push(row);
    }
    let crisis_resolved = r.read_blob()?.to_vec();
    let crisis_armed = r.read_blob()?.to_vec();
    let crisis_alt = r.read_blob()?.to_vec();
    let autonomy_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let autonomy_restore_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let autonomy_until = r.read_u64_vec()?;
    let last_autonomy_tick = r.read_u64_vec()?;
    let ideology_group = r.read_blob()?.to_vec();
    let subideology = r.read_blob()?.to_vec();
    let mut party_subideo = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let raw = r.read_raw(4)?;
        party_subideo.push([raw[0], raw[1], raw[2], raw[3]]);
    }
    let mut party_seats_bps = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u16; 4];
        for v in &mut row {
            *v = r.read_u16()?;
        }
        party_seats_bps.push(row);
    }
    let coalition_mask = r.read_blob()?.to_vec();
    let mut coalition_cost_paid = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0i32; 4];
        for v in &mut row {
            *v = r.read_i32()?;
        }
        coalition_cost_paid.push(row);
    }
    let mut law_stance = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u8; 12];
        for v in &mut row {
            *v = r.read_u8()?;
        }
        law_stance.push(row);
    }
    let mut law_changed_tick = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u64; 12];
        for v in &mut row {
            *v = r.read_u64()?;
        }
        law_changed_tick.push(row);
    }
    let mut faction_id = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let raw = r.read_raw(3)?;
        faction_id.push([raw[0], raw[1], raw[2]]);
    }
    let mut faction_opinion = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let raw = r.read_raw(3)?;
        faction_opinion.push([raw[0], raw[1], raw[2]]);
    }
    let nato_status = r.read_blob()?.to_vec();
    let nato_applied_tick = r.read_u64_vec()?;
    let nato_reapply_after = r.read_u64_vec()?;
    let nato_blacklisted = r.read_blob()?.to_vec();
    let nato_article5_until = r.read_u64_vec()?;
    let un_member = r.read_blob()?.to_vec();
    let un_sc_seat = r.read_blob()?.to_vec();
    let unsc_cooldown_until = r.read_u64_vec()?;
    let ga_cooldown_until = r.read_u64_vec()?;
    let subject_tier = r.read_blob()?.to_vec();
    let subject_overlord = r.read_u32_vec()?;
    let flags = r.read_u64_vec()?;
    let posture = r.read_blob()?.to_vec();
    let tech_unlocked = r.read_u64_vec()?;
    let mut research_tech = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u16; 3];
        for v in &mut row {
            *v = r.read_u16()?;
        }
        research_tech.push(row);
    }
    let mut research_progress_bps = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u16; 3];
        for v in &mut row {
            *v = r.read_u16()?;
        }
        research_progress_bps.push(row);
    }
    let equipment_unlocked = r.read_u32_vec()?;
    let buildings_unlocked = r.read_u32_vec()?;
    let mut laws_unlocked = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        laws_unlocked.push(r.read_u16()?);
    }
    let mut line_equipment = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u16; 4];
        for v in &mut row {
            *v = r.read_u16()?;
        }
        line_equipment.push(row);
    }
    let mut line_capacity_bps = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u16; 4];
        for v in &mut row {
            *v = r.read_u16()?;
        }
        line_capacity_bps.push(row);
    }
    let mut line_efficiency_bps = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u16; 4];
        for v in &mut row {
            *v = r.read_u16()?;
        }
        line_efficiency_bps.push(row);
    }
    let mut stockpiles = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u32; 8];
        for v in &mut row {
            *v = r.read_u32()?;
        }
        stockpiles.push(row);
    }
    let mut resources = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0i32; 4];
        for v in &mut row {
            *v = r.read_i32()?;
        }
        resources.push(row);
    }
    let mut doctrine_axis = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0u8; 3];
        for v in &mut row {
            *v = r.read_u8()?;
        }
        doctrine_axis.push(row);
    }
    let mut doctrine_xp = Vec::with_capacity(c_rows);
    for _ in 0..c_rows {
        let mut row = [0i32; 3];
        for v in &mut row {
            *v = r.read_i32()?;
        }
        doctrine_xp.push(row);
    }
    let training_level = r.read_blob()?.to_vec();
    let corruption_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let air_pool_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let naval_pool_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let warheads_raw = r.read_u32_vec()?;
    let warheads: Vec<u16> = warheads_raw
        .into_iter()
        .map(u16::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| SnapshotError::Corrupt("warheads"))?;
    let survivable_fraction_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let deterrence_raw = r.read_u32_vec()?;
    let deterrence_score: Vec<u16> = deterrence_raw
        .into_iter()
        .map(u16::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| SnapshotError::Corrupt("deterrence_score"))?;
    let crisis_dirty_mask = r.read_blob()?.to_vec();
    let crisis_signal_state = r.read_blob()?.to_vec();
    let crisis_dirty = read_bitset(&mut r)?;
    let country_dirty = read_bitset(&mut r)?;
    for (name, len) in [
        ("treasury", treasury.len()),
        ("debt", debt.len()),
        ("gdp_micro", gdp_micro.len()),
        ("tax_corp", tax_corp.len()),
        ("tax_pop", tax_pop.len()),
        ("stability", stability.len()),
        ("war_support", war_support.len()),
        ("pp", pp.len()),
        ("power_rank", power_rank.len()),
        ("ai_serial", ai_serial.len()),
        ("policy_rate", policy_rate.len()),
        ("threat", threat.len()),
        ("tension", tension.len()),
        ("fx_factor", fx_factor.len()),
        ("baseline_spend", baseline_spend.len()),
        ("potential_growth", potential_growth.len()),
        ("inflation_ring[0]", inflation_ring[0].len()),
        ("inflation_ring[1]", inflation_ring[1].len()),
        ("inflation_ring[2]", inflation_ring[2].len()),
        ("inflation_ring[3]", inflation_ring[3].len()),
        ("inflation_head", inflation_head.len()),
        ("cycle_stage", cycle_stage.len()),
        ("last_balance_bps", last_balance_bps.len()),
        ("restructuring_flag", restructuring_flag.len()),
        ("last_spread_tick", last_spread_tick.len()),
        ("active_policy_until", active_policy_until.len()),
        ("crisis_resolved", crisis_resolved.len()),
        ("crisis_armed", crisis_armed.len()),
        ("crisis_alt", crisis_alt.len()),
        ("autonomy_bps", autonomy_bps.len()),
        ("autonomy_restore_bps", autonomy_restore_bps.len()),
        ("autonomy_until", autonomy_until.len()),
        ("last_autonomy_tick", last_autonomy_tick.len()),
        ("ideology_group", ideology_group.len()),
        ("subideology", subideology.len()),
        ("party_subideo", party_subideo.len()),
        ("party_seats_bps", party_seats_bps.len()),
        ("coalition_mask", coalition_mask.len()),
        ("coalition_cost_paid", coalition_cost_paid.len()),
        ("law_stance", law_stance.len()),
        ("law_changed_tick", law_changed_tick.len()),
        ("faction_id", faction_id.len()),
        ("faction_opinion", faction_opinion.len()),
        ("nato_status", nato_status.len()),
        ("nato_applied_tick", nato_applied_tick.len()),
        ("nato_reapply_after", nato_reapply_after.len()),
        ("nato_blacklisted", nato_blacklisted.len()),
        ("nato_article5_until", nato_article5_until.len()),
        ("un_member", un_member.len()),
        ("un_sc_seat", un_sc_seat.len()),
        ("unsc_cooldown_until", unsc_cooldown_until.len()),
        ("ga_cooldown_until", ga_cooldown_until.len()),
        ("subject_tier", subject_tier.len()),
        ("subject_overlord", subject_overlord.len()),
        ("flags", flags.len()),
        ("posture", posture.len()),
        ("tech_unlocked", tech_unlocked.len()),
        ("research_tech", research_tech.len()),
        ("research_progress_bps", research_progress_bps.len()),
        ("equipment_unlocked", equipment_unlocked.len()),
        ("buildings_unlocked", buildings_unlocked.len()),
        ("laws_unlocked", laws_unlocked.len()),
        ("line_equipment", line_equipment.len()),
        ("line_capacity_bps", line_capacity_bps.len()),
        ("line_efficiency_bps", line_efficiency_bps.len()),
        ("stockpiles", stockpiles.len()),
        ("resources", resources.len()),
        ("doctrine_axis", doctrine_axis.len()),
        ("doctrine_xp", doctrine_xp.len()),
        ("training_level", training_level.len()),
        ("corruption_bps", corruption_bps.len()),
        ("air_pool_bps", air_pool_bps.len()),
        ("naval_pool_bps", naval_pool_bps.len()),
        ("warheads", warheads.len()),
        ("survivable_fraction_bps", survivable_fraction_bps.len()),
        ("deterrence_score", deterrence_score.len()),
        ("crisis_dirty_mask", crisis_dirty_mask.len()),
        ("crisis_signal_state", crisis_signal_state.len()),
    ] {
        check_len(c_rows, len, name)?;
    }
    let countries = CountryArena {
        tag,
        treasury,
        debt,
        gdp_micro,
        tax_corp,
        tax_pop,
        stability,
        war_support,
        pp,
        power_rank,
        ai_serial,
        policy_rate,
        threat,
        tension,
        fx_factor,
        baseline_spend,
        potential_growth,
        inflation_ring,
        inflation_head,
        cycle_stage,
        last_balance_bps,
        restructuring_flag,
        last_spread_tick,
        active_policy_id,
        active_policy_until,
        crisis_resolved,
        crisis_armed,
        crisis_alt,
        autonomy_bps,
        autonomy_restore_bps,
        autonomy_until,
        last_autonomy_tick,
        ideology_group,
        subideology,
        party_subideo,
        party_seats_bps,
        coalition_mask,
        coalition_cost_paid,
        law_stance,
        law_changed_tick,
        faction_id,
        faction_opinion,
        nato_status,
        nato_applied_tick,
        nato_reapply_after,
        nato_blacklisted,
        nato_article5_until,
        un_member,
        un_sc_seat,
        unsc_cooldown_until,
        ga_cooldown_until,
        subject_tier,
        subject_overlord,
        flags,
        posture,
        tech_unlocked,
        research_tech,
        research_progress_bps,
        equipment_unlocked,
        buildings_unlocked,
        laws_unlocked,
        line_equipment,
        line_capacity_bps,
        line_efficiency_bps,
        stockpiles,
        resources,
        doctrine_axis,
        doctrine_xp,
        training_level,
        corruption_bps,
        air_pool_bps,
        naval_pool_bps,
        warheads,
        survivable_fraction_bps,
        deterrence_score,
        crisis_dirty_mask,
        crisis_signal_state,
        crisis_dirty,
        dirty: country_dirty,
    };

    // States.
    let s_rows = state_slots.row_count();
    let owner = r.read_u32_vec()?;
    let controller = r.read_u32_vec()?;
    let gdp_share_micro = r.read_i64_vec()?;
    let infra_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let unrest_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let supply_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let terrain = r.read_blob()?.to_vec();
    let depot_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let control_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let resistance_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let garrison_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let state_dirty = read_bitset(&mut r)?;
    for (name, len) in [
        ("owner", owner.len()),
        ("controller", controller.len()),
        ("gdp_share_micro", gdp_share_micro.len()),
        ("infra_bps", infra_bps.len()),
        ("unrest_bps", unrest_bps.len()),
        ("supply_bps", supply_bps.len()),
        ("terrain", terrain.len()),
        ("depot_bps", depot_bps.len()),
        ("control_bps", control_bps.len()),
        ("resistance_bps", resistance_bps.len()),
        ("garrison_bps", garrison_bps.len()),
    ] {
        check_len(s_rows, len, name)?;
    }
    let states = StateArena {
        owner,
        controller,
        gdp_share_micro,
        infra_bps,
        unrest_bps,
        supply_bps,
        terrain,
        depot_bps,
        control_bps,
        resistance_bps,
        garrison_bps,
        dirty: state_dirty,
    };

    // Fronts.
    let f_rows = front_slots.row_count();
    let a = r.read_u32_vec()?;
    let b = r.read_u32_vec()?;
    let strength_a = r.read_i32_vec()?;
    let strength_b = r.read_i32_vec()?;
    let supply_a = i32_vec_to_bps(r.read_i32_vec()?);
    let supply_b = i32_vec_to_bps(r.read_i32_vec()?);
    let posture = r.read_blob()?.to_vec();
    let status = r.read_blob()?.to_vec();
    let state_a = r.read_u32_vec()?;
    let state_b = r.read_u32_vec()?;
    let reserves_a = r.read_i32_vec()?;
    let reserves_b = r.read_i32_vec()?;
    let manual_order = r.read_blob()?.to_vec();
    let cut_a = r.read_blob()?.to_vec();
    let cut_b = r.read_blob()?.to_vec();
    let wake = read_bitset(&mut r)?;
    let front_dirty = read_bitset(&mut r)?;
    for (name, len) in [
        ("front a", a.len()),
        ("front b", b.len()),
        ("strength_a", strength_a.len()),
        ("strength_b", strength_b.len()),
        ("supply_a", supply_a.len()),
        ("supply_b", supply_b.len()),
        ("posture", posture.len()),
        ("status", status.len()),
        ("state_a", state_a.len()),
        ("state_b", state_b.len()),
        ("reserves_a", reserves_a.len()),
        ("reserves_b", reserves_b.len()),
        ("manual_order", manual_order.len()),
        ("cut_a", cut_a.len()),
        ("cut_b", cut_b.len()),
    ] {
        check_len(f_rows, len, name)?;
    }
    let fronts = FrontArena {
        a,
        b,
        strength_a,
        strength_b,
        supply_a,
        supply_b,
        posture,
        status,
        state_a,
        state_b,
        reserves_a,
        reserves_b,
        manual_order,
        cut_a,
        cut_b,
        wake,
        dirty: front_dirty,
    };

    // Influence edges.
    let e_rows = edge_slots.row_count();
    let edge_owner = r.read_u32_vec()?;
    let target = r.read_u32_vec()?;
    let share_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let edge_dirty = read_bitset(&mut r)?;
    for (name, len) in [
        ("edge owner", edge_owner.len()),
        ("edge target", target.len()),
        ("share_bps", share_bps.len()),
    ] {
        check_len(e_rows, len, name)?;
    }
    let influence = InfluenceArena {
        owner: edge_owner,
        target,
        share_bps,
        dirty: edge_dirty,
    };

    // State supply network topology + active occupation set.
    let offsets = r.read_u32_vec()?;
    let neighbors = r.read_u32_vec()?;
    let rail_bps = i32_vec_to_bps(r.read_i32_vec()?);
    let occupied_states = r.read_u32_vec()?;
    if offsets.len() != s_rows + 1 {
        return Err(SnapshotError::Corrupt("network offsets"));
    }
    if neighbors.len() != rail_bps.len() {
        return Err(SnapshotError::Corrupt("network arcs"));
    }
    if offsets.first().copied() != Some(0) {
        return Err(SnapshotError::Corrupt("network offsets"));
    }
    for w in offsets.windows(2) {
        if w[0] > w[1] || w[1] as usize > neighbors.len() {
            return Err(SnapshotError::Corrupt("network offsets"));
        }
    }
    if offsets.last().copied().unwrap_or(0) as usize != neighbors.len() {
        return Err(SnapshotError::Corrupt("network offsets"));
    }
    if neighbors.iter().any(|&n| n as usize >= s_rows) {
        return Err(SnapshotError::Corrupt("network target"));
    }
    if occupied_states.iter().any(|&s| s as usize >= s_rows)
        || occupied_states.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(SnapshotError::Corrupt("occupied states"));
    }
    let network = StateNetwork {
        offsets,
        neighbors,
        rail_bps,
    };
    let world_tension_bps = Bps(r.read_i32()?);
    let campaign_mode = r.read_u8()?;
    let mod_len = r.read_u32()? as usize;
    if mod_len.saturating_mul(8) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut active_modifiers = Vec::with_capacity(mod_len);
    for _ in 0..mod_len {
        active_modifiers.push((r.read_u32()?, r.read_u16()?, r.read_u16()?));
    }
    let cursor_len = r.read_u32()? as usize;
    if cursor_len.saturating_mul(28) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut cursors = Vec::with_capacity(cursor_len);
    for _ in 0..cursor_len {
        cursors.push(crate::history::HistoryCursor {
            state: r.read_u8()?,
            armed_tick: r.read_u64()?,
            next_eval_tick: r.read_u64()?,
            fired_choice: r.read_u8()?,
            alt_fired: r.read_u8()?,
            resolved_tick: r.read_u64()?,
        });
    }
    let scheduled_head = usize::try_from(r.read_u64()?).map_err(|_| SnapshotError::BadLength)?;
    let sched_len = r.read_u32()? as usize;
    if sched_len.saturating_mul(13) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut scheduled = Vec::with_capacity(sched_len);
    for _ in 0..sched_len {
        scheduled.push(crate::history::HistoryDue {
            tick: r.read_u64()?,
            event_id: r.read_u32()?,
            kind: r.read_u8()?,
        });
    }
    if scheduled_head > scheduled.len() {
        return Err(SnapshotError::Corrupt("history scheduled_head"));
    }
    let dirty_len = r.read_u32()? as usize;
    if dirty_len.saturating_mul(4) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut dirty = Vec::with_capacity(dirty_len);
    for _ in 0..dirty_len {
        dirty.push(r.read_u32()?);
    }
    let cd_len = r.read_u32()? as usize;
    if cd_len.saturating_mul(16) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut decision_cooldowns = Vec::with_capacity(cd_len);
    for _ in 0..cd_len {
        decision_cooldowns.push((r.read_u32()?, r.read_u32()?, r.read_u64()?));
    }
    let sanction_len = r.read_u32()? as usize;
    if sanction_len.saturating_mul(19) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut sanctions = Vec::with_capacity(sanction_len);
    for _ in 0..sanction_len {
        sanctions.push(crate::sanctions::SanctionEdge {
            target: r.read_u32()?,
            sender: r.read_u32()?,
            kind: r.read_u8()?,
            until_tick: r.read_u64()?,
            compliance_bps: r.read_u16()?,
        });
    }

    r.expect_end()?;

    let mut world = World {
        countries,
        states,
        fronts,
        influence,
        influence_buckets: vec![Vec::new(); STAGGER_BUCKETS],
        country_slots,
        state_slots,
        front_slots,
        edge_slots,
        due_rows,
        due_head,
        dormant_cards,
        blocs,
        autonomy_expiries,
        autonomy_expiry_head,
        nato_leader,
        un: crate::un::UnProposal {
            active: un_active,
            motion: un_motion,
            proposer: un_proposer,
            target: un_target,
            rate_bps: un_rate_bps,
            opened_tick: un_opened_tick,
            closes_tick: un_closes_tick,
            yes: un_yes,
            no: un_no,
            abstain: un_abstain,
            p5_veto: un_p5_veto,
            seats_total: un_seats_total,
            pending_voters: un_pending_voters,
        },
        un_ga_members,
        un_budget_rate_bps,
        un_last_result_passed,
        un_last_result_tick,
        network,
        occupied_states,
        world_tension_bps,
        campaign_mode,
        active_modifiers,
        history: crate::history::HistoryRuntime {
            cursors,
            scheduled,
            scheduled_head,
            dirty,
            tag_slots: Vec::new(),
        },
        decision_cooldowns,
        sanctions,
        country_buckets: vec![Vec::new(); STAGGER_BUCKETS],
        crisis_signal_index: crate::signals::crisis_signal_index(),
        front_cursor,
    };
    world.rebuild_influence_buckets();
    world.history.rebuild_tag_slots(&world.countries.tag);
    world.rebuild_derived();
    Ok(world)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Rung;

    #[test]
    fn world_snapshot_round_trips_losslessly() {
        let mut world = World::synthetic(Rung::S.counts().unwrap(), 42);
        // Mutate a few stateful bits so dirty sets, free lists and generations are exercised.
        world.countries.treasury[3] = Cents(123);
        world.countries.dirty.set(3);
        assert!(world.country_slots.free(crate::CountryId::new(0, 0)));
        let bytes = encode_world(&world);
        let back = decode_world(&bytes).unwrap();
        assert_eq!(
            dzygar_world::write_hash(&world),
            dzygar_world::write_hash(&back)
        );
        assert_eq!(back.influence_buckets, world.influence_buckets);
        assert_eq!(back.hot_bytes(), world.hot_bytes());
    }

    #[test]
    fn scenario_snapshot_round_trips_with_blocs_and_economy_columns() {
        let mut world = World::scenario_s12();
        world.countries.inflation_ring[2][3] = Bps(777);
        world.countries.inflation_head[3] = 2;
        world.countries.last_spread_tick[5] = 1234;
        world.countries.restructuring_flag[7] = 1;
        let bytes = encode_world(&world);
        let back = decode_world(&bytes).unwrap();
        assert_eq!(
            dzygar_world::write_hash(&world),
            dzygar_world::write_hash(&back)
        );
        assert_eq!(back.blocs, world.blocs);
        assert_eq!(back.countries.inflation_ring[2][3], Bps(777));
        assert_eq!(back.countries.inflation_head[3], 2);
        assert_eq!(back.countries.last_spread_tick[5], 1234);
        assert_eq!(back.countries.restructuring_flag[7], 1);
    }

    #[test]
    fn damaged_snapshots_are_rejected() {
        let world = World::synthetic(Rung::S.counts().unwrap(), 1);
        let bytes = encode_world(&world);
        let mut bad_magic = bytes.clone();
        bad_magic[0] ^= 0xFF;
        assert_eq!(
            decode_world(&bad_magic).err(),
            Some(SnapshotError::BadMagic)
        );
        assert_eq!(
            decode_world(&bytes[..bytes.len() - 3]).err(),
            Some(SnapshotError::Truncated)
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            decode_world(&trailing).err(),
            Some(SnapshotError::Corrupt("trailing bytes"))
        );
    }
}
