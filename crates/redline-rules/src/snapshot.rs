//! Lossless snapshot of the whole Redline [`World`] (paper §05, D9): every column, slot table,
//! free stack, dirty bitset, due row and the dormant-card count round-trips byte-for-byte in
//! meaning, so a restored world continues to the same canonical hash.
//!
//! The derived influence buckets are rebuilt from the edge slots on decode, never stored.

use dzygar_core::{Bps, Cents, Micro};
use dzygar_snapshot::{ByteReader, ByteWriter, SnapshotError};
use dzygar_world::{BitSet, Slots};

use crate::arenas::{CountryArena, DueRow, FrontArena, InfluenceArena, StateArena};
use crate::world::{STAGGER_BUCKETS, World};

/// Magic + layout version of the Redline world snapshot body.
pub const WORLD_SNAPSHOT_MAGIC: [u8; 4] = *b"RLW1";
pub const WORLD_SNAPSHOT_VERSION: u16 = 1;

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

/// Encode the whole world into a self-describing little-endian snapshot body.
pub fn encode_world(world: &World) -> Vec<u8> {
    let mut w = ByteWriter::with_capacity(8192 + world.hot_bytes());

    w.write_raw(&WORLD_SNAPSHOT_MAGIC);
    w.write_u16(WORLD_SNAPSHOT_VERSION);
    w.write_u32(world.dormant_cards);
    w.write_u64(world.due_head as u64);
    w.write_u32(world.due_rows.len() as u32);
    for row in &world.due_rows {
        w.write_u64(row.due_tick);
        w.write_u32(row.event_id);
        w.write_u32(row.country);
    }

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
    let treasury: Vec<i64> = c.treasury.iter().map(|v| v.0).collect();
    let debt: Vec<i64> = c.debt.iter().map(|v| v.0).collect();
    let gdp: Vec<i64> = c.gdp_micro.iter().map(|v| v.0).collect();
    let tax_corp: Vec<i32> = c.tax_corp.iter().map(|v| v.0).collect();
    let tax_pop: Vec<i32> = c.tax_pop.iter().map(|v| v.0).collect();
    let stability: Vec<i32> = c.stability.iter().map(|v| v.0).collect();
    let war_support: Vec<i32> = c.war_support.iter().map(|v| v.0).collect();
    w.write_i64_slice(&treasury).expect("fits u32");
    w.write_i64_slice(&debt).expect("fits u32");
    w.write_i64_slice(&gdp).expect("fits u32");
    w.write_i32_slice(&tax_corp).expect("fits u32");
    w.write_i32_slice(&tax_pop).expect("fits u32");
    w.write_i32_slice(&stability).expect("fits u32");
    w.write_i32_slice(&war_support).expect("fits u32");
    w.write_i32_slice(&c.pp).expect("fits u32");
    w.write_blob(&c.power_rank).expect("fits u32");
    w.write_u32_slice(&c.ai_serial).expect("fits u32");
    write_bitset(&mut w, &c.dirty).expect("fits u32");

    // States.
    let s = &world.states;
    w.write_u32_slice(&s.owner).expect("fits u32");
    w.write_u32_slice(&s.controller).expect("fits u32");
    w.write_i64_slice(&s.gdp_share_micro).expect("fits u32");
    let infra: Vec<i32> = s.infra_bps.iter().map(|v| v.0).collect();
    let unrest: Vec<i32> = s.unrest_bps.iter().map(|v| v.0).collect();
    let supply: Vec<i32> = s.supply_bps.iter().map(|v| v.0).collect();
    w.write_i32_slice(&infra).expect("fits u32");
    w.write_i32_slice(&unrest).expect("fits u32");
    w.write_i32_slice(&supply).expect("fits u32");
    w.write_blob(&s.terrain).expect("fits u32");
    write_bitset(&mut w, &s.dirty).expect("fits u32");

    // Fronts.
    let f = &world.fronts;
    w.write_u32_slice(&f.a).expect("fits u32");
    w.write_u32_slice(&f.b).expect("fits u32");
    w.write_i32_slice(&f.strength_a).expect("fits u32");
    w.write_i32_slice(&f.strength_b).expect("fits u32");
    let supply_a: Vec<i32> = f.supply_a.iter().map(|v| v.0).collect();
    let supply_b: Vec<i32> = f.supply_b.iter().map(|v| v.0).collect();
    w.write_i32_slice(&supply_a).expect("fits u32");
    w.write_i32_slice(&supply_b).expect("fits u32");
    write_bitset(&mut w, &f.dirty).expect("fits u32");

    // Influence edges.
    let e = &world.influence;
    w.write_u32_slice(&e.owner).expect("fits u32");
    w.write_u32_slice(&e.target).expect("fits u32");
    let shares: Vec<i32> = e.share_bps.iter().map(|v| v.0).collect();
    w.write_i32_slice(&shares).expect("fits u32");
    write_bitset(&mut w, &e.dirty).expect("fits u32");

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
    let tax_corp = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let tax_pop = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let stability = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let war_support = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let pp = r.read_i32_vec()?;
    let power_rank = r.read_blob()?.to_vec();
    let ai_serial = r.read_u32_vec()?;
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
        dirty: country_dirty,
    };

    // States.
    let s_rows = state_slots.row_count();
    let owner = r.read_u32_vec()?;
    let controller = r.read_u32_vec()?;
    let gdp_share_micro = r.read_i64_vec()?;
    let infra_bps = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let unrest_bps = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let supply_bps = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let terrain = r.read_blob()?.to_vec();
    let state_dirty = read_bitset(&mut r)?;
    for (name, len) in [
        ("owner", owner.len()),
        ("controller", controller.len()),
        ("gdp_share_micro", gdp_share_micro.len()),
        ("infra_bps", infra_bps.len()),
        ("unrest_bps", unrest_bps.len()),
        ("supply_bps", supply_bps.len()),
        ("terrain", terrain.len()),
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
        dirty: state_dirty,
    };

    // Fronts.
    let f_rows = front_slots.row_count();
    let a = r.read_u32_vec()?;
    let b = r.read_u32_vec()?;
    let strength_a = r.read_i32_vec()?;
    let strength_b = r.read_i32_vec()?;
    let supply_a = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let supply_b = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
    let front_dirty = read_bitset(&mut r)?;
    for (name, len) in [
        ("front a", a.len()),
        ("front b", b.len()),
        ("strength_a", strength_a.len()),
        ("strength_b", strength_b.len()),
        ("supply_a", supply_a.len()),
        ("supply_b", supply_b.len()),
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
        dirty: front_dirty,
    };

    // Influence edges.
    let e_rows = edge_slots.row_count();
    let edge_owner = r.read_u32_vec()?;
    let target = r.read_u32_vec()?;
    let share_bps = r.read_i32_vec()?.into_iter().map(Bps).collect::<Vec<_>>();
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
    };
    world.rebuild_influence_buckets();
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
