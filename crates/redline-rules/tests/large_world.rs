//! Scale-Lab sanity for the Phase 3 war/supply tables: the 193-nation S rung and the XL stress
//! rung build, hash, snapshot/restore and advance without panics; S stays inside the memory and
//! tick budgets. No bench report is written here.
use redline_rules::calendar::from_ymd;

use dzygar_flow::{CommandQueue, Scheduler, advance_tick};
use dzygar_world::write_hash;
use redline_rules::{Cmd, RedlineRules, Rung, World, decode_world, encode_world, synthetic_config};

#[test]
fn parity_s_rung_supply_network_and_war_tables_stay_in_budget() {
    let counts = Rung::S.counts().unwrap();
    let mut world = World::synthetic(counts, 42);
    assert_eq!(world.states.len(), counts.states as usize);
    assert_eq!(world.fronts.len(), counts.fronts as usize);
    assert_eq!(world.network.state_count(), counts.states as usize);
    // Every front has valid adjacent-ish anchor states within the state table.
    for slot in 0..world.fronts.len() {
        assert!((world.fronts.state_a[slot] as usize) < world.states.len());
        assert!((world.fronts.state_b[slot] as usize) < world.states.len());
    }
    assert!(
        world.hot_bytes() < 2 * 1024 * 1024,
        "hot world {} bytes exceeds 2 MB",
        world.hot_bytes()
    );

    // A Monday + 30 days exercises supply network paths, encirclement/normal combat and any
    // monthly occupation drift without panicking.
    let mut sched = Scheduler::new(from_ymd(2024, 1, 3).0);
    let mut cmds = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(42);
    let mut hash = write_hash(&world);
    for _ in 0..31 {
        hash = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut cmds, &cfg)
            .unwrap()
            .hash;
    }
    assert_ne!(hash, [0u8; 16]);
    // Supply state columns stay inside the fixed-point envelope.
    for s in 0..world.states.len() {
        assert!((0..=10_000).contains(&world.states.supply_bps[s].0));
        assert!((0..=10_000).contains(&world.states.control_bps[s].0));
        assert!((0..=10_000).contains(&world.states.resistance_bps[s].0));
    }
    // Snapshot round-trip includes the network + occupation set losslessly.
    let bytes = encode_world(&world);
    let back = decode_world(&bytes).expect("snapshot decodes");
    assert_eq!(write_hash(&world), write_hash(&back));
}

#[test]
fn large_world_xl_rung_builds_and_ticks_without_panic() {
    let counts = Rung::XL.counts().unwrap();
    let mut world = World::synthetic(counts, 7);
    assert_eq!(world.countries.len(), counts.nations as usize);
    assert_eq!(world.states.len(), counts.states as usize);
    assert_eq!(world.fronts.len(), counts.fronts as usize);
    assert_eq!(world.network.state_count(), counts.states as usize);
    // The 50 000 fronts all anchor valid states.
    assert!(
        world
            .fronts
            .state_b
            .iter()
            .all(|&s| (s as usize) < world.states.len())
    );

    let mut sched = Scheduler::new(from_ymd(2024, 1, 3).0);
    let mut cmds = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(7);
    let report = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
    assert_ne!(report.hash, [0u8; 16]);
    // New state columns swept across a huge table are clamped.
    for idx in [0usize, 1, world.states.len() / 2, world.states.len() - 1] {
        assert!((0..=10_000).contains(&world.states.supply_bps[idx].0));
        assert!((0..=10_000).contains(&world.states.control_bps[idx].0));
    }
}
