//! Parity fixtures for the compiled dynamic-history runtime (paper §07, §11; provenance rows
//! `HISTORY.RUNTIME` and `HISTORY.MODE_CURVE`). Covers the compiled `core.history` pack,
//! mode-padded windows / damped MTTH / hazard curves / relaxed gates, the 9/11-class security
//! shock and Iraq-class disarmament crisis across Historical, Dynamic and Sandbox, alt-history
//! fallback, signal-indexed waking and determinism.
use redline_rules::calendar::{RedlineTick, from_ymd};

use dzygar_core::rng::{PURP_EVENT_HAZARD, substream};
use dzygar_core::{Bps, Tick};
use dzygar_events::{HazardCadence, hazard_bps};
use dzygar_flow::{CommandQueue, Scheduler, advance_tick};
use redline_data::{Cond, ModeProfile};
use redline_rules::history::{
    self, DUE_GATE, HISTORY_ALT, HISTORY_ARCHIVED, HISTORY_ARMED, HISTORY_FIRED, MODE_DYNAMIC,
    MODE_HISTORICAL, MODE_SANDBOX, flag_set, flag_signal_key, posture_signal_key,
    stability_signal_key,
};
use redline_rules::{Cmd, RedlineRules, World, synthetic_config};

fn mode_list() -> [(u8, ModeProfile); 3] {
    [
        (MODE_HISTORICAL, ModeProfile::historical()),
        (MODE_DYNAMIC, ModeProfile::dynamic()),
        (MODE_SANDBOX, ModeProfile::sandbox()),
    ]
}

fn scenario_in_mode(mode: u8) -> World {
    let mut w = World::scenario_s12();
    w.set_campaign_mode(mode);
    w
}

fn first_monday_on_or_after(tick: u64) -> u64 {
    let mut t = tick;
    while !Tick(t).is_weekly() {
        t += 1;
    }
    t
}

fn run_ticks(world: &mut World, start_tick: u64, seed: u64, ticks: u32) {
    let mut sched = Scheduler::new(start_tick);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(seed);
    for _ in 0..ticks {
        advance_tick::<RedlineRules>(world, &mut sched, &mut q, &cfg).unwrap();
    }
}

#[test]
fn parity_history_catalog_equals_compiled_history_pack() {
    let dir = redline_data::repo_content_dir();
    let content = redline_data::compile_dir(&dir).expect("content compiles");
    let pack = content.history().expect("core.history");
    let cat = history::catalog();
    assert_eq!(cat.events, pack.events);
    assert_eq!(cat.events.len(), 15);
    assert_eq!(cat.tags.len(), 193);
    let security = cat
        .event_by_key("era.2001.transcontinental_security_shock")
        .expect("9/11-class card");
    let iraq = cat
        .event_by_key("era.2003.transcontinental_disarmament_crisis")
        .expect("Iraq-class card");
    let liquidity = cat
        .event_by_key("era.2008.liquidity_contagion")
        .expect("2008 card");
    assert_eq!(security.id, 1);
    assert_eq!(iraq.id, 2);
    assert_eq!(liquidity.id, 3);
    // Exact authored windows / MTTH from content/history/core.history.toml.
    assert_eq!(security.earliest_tick, from_ymd(2001, 4, 1).0);
    assert_eq!(security.latest_tick, from_ymd(2003, 9, 30).0);
    assert_eq!(security.base_mtth_days, 420);
    assert_eq!(iraq.earliest_tick, from_ymd(2002, 9, 1).0);
    assert_eq!(iraq.latest_tick, from_ymd(2004, 6, 30).0);
    assert_eq!(iraq.base_mtth_days, 240);
    assert!(!liquidity.weekly);
    assert_eq!(liquidity.base_mtth_days, 360);

    // Extracted signal keys and derived indices: stability USA, flag USA, posture USA, etc.
    assert!(security.signal_keys.contains(&stability_signal_key(1)));
    assert!(security.signal_keys.contains(&flag_signal_key(1, 2)));
    assert!(iraq.signal_keys.contains(&posture_signal_key(1, 4)));
    assert!(cat.subscribers_for_tag(1).contains(&security.id));
    assert!(cat.subscribers_for_tag(1).contains(&iraq.id));
    assert!(cat.subscribers_for_tag(6).contains(&iraq.id)); // TagId 6 = GBR
    assert!(cat.subscribers_for_tag(4).contains(&liquidity.id)); // TagId 4 = DEU
    // Event 1 is subscribed to USA stability key and event 2 to GBR stability key.
    assert!(
        cat.signal_index
            .subscribers(stability_signal_key(1))
            .contains(&security.id)
    );
    assert!(
        cat.signal_index
            .subscribers(posture_signal_key(1, 4))
            .contains(&iraq.id)
    );
    // Global world-tension subscribers include the two cards with tension predicates.
    assert!(cat.tension_events.contains(&security.id));
    assert!(cat.tension_events.contains(&liquidity.id));
    assert!(!cat.tension_events.contains(&iraq.id));
}

#[test]
fn parity_history_mode_windows_mtth_damping_and_hazard_curve() {
    let cat = history::catalog();
    let security = cat
        .event_by_key("era.2001.transcontinental_security_shock")
        .unwrap();
    let iraq = cat
        .event_by_key("era.2003.transcontinental_disarmament_crisis")
        .unwrap();

    // Window padding per mode: Historical 0, Dynamic 5 000 bps (50% span), Sandbox 30 000.
    let w_h = history::padded_window(security, ModeProfile::historical());
    let w_d = history::padded_window(security, ModeProfile::dynamic());
    let w_s = history::padded_window(security, ModeProfile::sandbox());
    assert_eq!((w_h.earliest, w_h.latest), (456, 1368));
    assert_eq!((w_d.earliest, w_d.latest), (0, 1824));
    assert_eq!((w_s.earliest, w_s.latest), (0, 4104));
    let i_h = history::padded_window(iraq, ModeProfile::historical());
    let i_d = history::padded_window(iraq, ModeProfile::dynamic());
    let i_s = history::padded_window(iraq, ModeProfile::sandbox());
    assert_eq!((i_h.earliest, i_h.latest), (974, 1642));
    assert_eq!((i_d.earliest, i_d.latest), (640, 1976));
    assert_eq!((i_s.earliest, i_s.latest), (0, 3646));

    // Conditional MTTH modifier damping: USA posture=assert activates factor 7000 bps.
    let mut w = scenario_in_mode(MODE_DYNAMIC);
    w.countries.posture[0] = 4; // assert
    let mtth_d = history::effective_mtth_for(&w, security, ModeProfile::dynamic());
    let mtth_h = history::effective_mtth_for(&w, security, ModeProfile::historical());
    let mtth_s = history::effective_mtth_for(&w, security, ModeProfile::sandbox());
    // Dynamic factor 7000 -> 420 × 0.70 = 294 exact.
    assert_eq!(mtth_d, 294);
    // Historical damping 2500: factor 7000 -> 9250; 420 × 0.925 = 388.5 -> 389.
    assert_eq!(mtth_h, 389);
    // Sandbox damping 5000: factor 7000 -> 8500; 420 × 0.85 = 357.
    assert_eq!(mtth_s, 357);

    // Hazard curve: dynamic = geometric base (70 000 / 294 = 238 bps);
    // historical peaks near the anchor (midpoint 912) with 14 500 bps multiplier:
    // 238 × 14 500 / 10 000 = 345 bps; at the window edge multiplier is 10 000 => 238.
    w.set_campaign_mode(MODE_DYNAMIC);
    let h_dyn = history::hazard_for(&w, security, ModeProfile::dynamic(), 912);
    assert_eq!(h_dyn, hazard_bps(294, HazardCadence::Weekly));
    assert_eq!(h_dyn, Bps(238));
    w.set_campaign_mode(MODE_HISTORICAL);
    let h_hist_anchor = history::hazard_for(&w, security, ModeProfile::historical(), 912);
    let h_hist_edge = history::hazard_for(&w, security, ModeProfile::historical(), 456);
    // Historical MTTH uses damped factor 9250 -> mtth 389 -> base hazard 70 000/389 = 179;
    // anchor multiplier 14 500 -> 179 × 14 500 / 10 000 = 259 bps; edge 179 bps.
    assert_eq!(h_hist_anchor, Bps(259));
    assert_eq!(h_hist_edge, Bps(179));
    assert!(h_hist_anchor > h_hist_edge);
    w.set_campaign_mode(MODE_SANDBOX);
    let h_sand = history::hazard_for(&w, security, ModeProfile::sandbox(), 912);
    // Flat sandbox = geometric at damped MTTH 357: 70 000 / 357 = 196 bps.
    assert_eq!(h_sand, Bps(196));
    assert_eq!(h_sand, hazard_bps(357, HazardCadence::Weekly));
}

#[test]
fn parity_history_gates_across_modes_and_relaxed_sandbox() {
    let cat = history::catalog();
    let security = cat
        .event_by_key("era.2001.transcontinental_security_shock")
        .unwrap();
    let iraq = cat
        .event_by_key("era.2003.transcontinental_disarmament_crisis")
        .unwrap();
    let w = scenario_in_mode(MODE_DYNAMIC);
    // 9/11-class card: tension 3200 in 2800..9000, USA stability 6500 >= 4500, no detente flag.
    assert_eq!(w.world_tension_bps, Bps(3_200));
    for (_, mode) in mode_list() {
        assert!(history::eval_cond(&security.prereqs, &w, mode), "{mode:?}");
    }
    // Iraq-class card: Any[flag USA global_security_mandate, posture USA assert] fails under
    // Strict/Standard; Sandbox Relaxed treats top-level All as any-child and passes on the two
    // independent leaves (GBR stability and not CHN cooperation flag).
    assert!(!history::eval_cond(
        &iraq.prereqs,
        &w,
        ModeProfile::historical()
    ));
    assert!(!history::eval_cond(
        &iraq.prereqs,
        &w,
        ModeProfile::dynamic()
    ));
    assert!(history::eval_cond(
        &iraq.prereqs,
        &w,
        ModeProfile::sandbox()
    ));
    // With USA posture = assert (4), all three modes pass.
    let mut w2 = scenario_in_mode(MODE_DYNAMIC);
    w2.countries.posture[0] = 4;
    for (_, mode) in mode_list() {
        assert!(history::eval_cond(&iraq.prereqs, &w2, mode), "{mode:?}");
    }
    // SetFlag effect: `cooperation_verified` flag ID 1 set on CHN flips the Not gate.
    let mut w3 = scenario_in_mode(MODE_DYNAMIC);
    assert!(!history::eval_cond(
        &iraq.prereqs,
        &w3,
        ModeProfile::dynamic()
    ));
    w3.countries.posture[0] = 4;
    assert!(history::eval_cond(
        &iraq.prereqs,
        &w3,
        ModeProfile::dynamic()
    ));
    flag_set(&mut w3, 1, 1); // slot 1 = CHN, flag id 1 = cooperation_verified
    assert!(!history::eval_cond(
        &iraq.prereqs,
        &w3,
        ModeProfile::dynamic()
    ));
}

#[test]
fn parity_history_911_and_iraq_cards_fire_in_every_mode() {
    let cat = history::catalog();
    for (mode_id, mode) in mode_list() {
        for key in [
            "era.2001.transcontinental_security_shock",
            "era.2003.transcontinental_disarmament_crisis",
        ] {
            let event = cat.event_by_key(key).unwrap();
            let mut w = scenario_in_mode(mode_id);
            // Make the Iraq-class card eligible in every mode via USA posture assert; the
            // security card remains eligible (posture only changes its MTTH modifier).
            if key.contains("disarmament") || key.contains("security") {
                w.countries.posture[0] = 4;
            }
            let window = history::padded_window(event, mode);
            let gate_tick = first_monday_on_or_after(window.earliest);
            assert!(
                gate_tick <= window.latest,
                "mode {mode_id} {key}: gate tick {gate_tick} outside window"
            );
            // Arm the card at its first cadence slot inside the window.
            run_ticks(&mut w, gate_tick, 42, 1);
            let cursor = *w.history.cursor(event.id).unwrap();
            assert_eq!(cursor.state, HISTORY_ARMED, "mode {mode_id} {key}");
            assert_eq!(
                cursor.next_eval_tick,
                history::next_cadence_tick(event, gate_tick)
            );
            let roll_tick = cursor.next_eval_tick;
            assert!(roll_tick <= window.latest);
            let p = history::hazard_for(&w, event, mode, roll_tick);
            assert!(p.0 > 0, "mode {mode_id} {key}: hazard must be positive");
            // Find a deterministic seed whose keyed roll fires on the first roll tick.
            let seed = (0..2_000u64)
                .find(|s| {
                    let mut rng = substream(*s, roll_tick, event.id, PURP_EVENT_HAZARD);
                    (rng.next_below(10_000) as i32) < p.0
                })
                .expect("a seed fires at this hazard");
            run_ticks(&mut w, roll_tick, seed, 1);
            let cursor = *w.history.cursor(event.id).unwrap();
            assert_eq!(cursor.state, HISTORY_FIRED, "mode {mode_id} {key}");
            assert!(cursor.fired_choice >= 1);
            assert_eq!(cursor.alt_fired, 0);
            let expected = history::select_choice(event, seed, roll_tick).unwrap() + 1;
            assert_eq!(cursor.fired_choice, expected);
            // Determinism: replay same world/mode/ticks gives identical hash.
            let mut w2 = scenario_in_mode(mode_id);
            w2.countries.posture[0] = 4;
            run_ticks(&mut w2, gate_tick, 42, 1);
            run_ticks(&mut w2, roll_tick, seed, 1);
            assert_eq!(dzygar_world::write_hash(&w), dzygar_world::write_hash(&w2));
        }
    }
}

#[test]
fn parity_history_signal_wake_alt_fallback_archive_and_effects() {
    let cat = history::catalog();
    let iraq = cat
        .event_by_key("era.2003.transcontinental_disarmament_crisis")
        .unwrap();
    let security = cat
        .event_by_key("era.2001.transcontinental_security_shock")
        .unwrap();

    // Signal-indexed wake: Historical Strict gate fails at window open; later setting USA
    // posture assert and publishing the posture signal wakes only subscribed event 2.
    let mut w = scenario_in_mode(MODE_HISTORICAL);
    let window = history::padded_window(iraq, ModeProfile::historical());
    let gate_tick = first_monday_on_or_after(window.earliest);
    run_ticks(&mut w, gate_tick, 42, 1);
    assert_eq!(w.history.cursor(iraq.id).unwrap().state, 0);
    // Advance a week to a second cadence slot and publish the posture=assert signal.
    let next_monday = gate_tick + 7;
    w.countries.posture[0] = 4;
    history::publish_signal(&mut w, posture_signal_key(1, 4));
    assert!(w.history.dirty.contains(&iraq.id));
    assert!(!w.history.dirty.contains(&security.id));
    run_ticks(&mut w, next_monday, 42, 1);
    assert_eq!(w.history.cursor(iraq.id).unwrap().state, HISTORY_ARMED);
    assert!(w.history.dirty.is_empty());

    // Armed cursor reaching the window close fires the alt-history fallback.
    let mut w_alt = scenario_in_mode(MODE_HISTORICAL);
    w_alt.history.cursor_mut(security.id).unwrap().state = HISTORY_ARMED;
    let close_tick = history::padded_window(security, ModeProfile::historical()).latest + 1;
    let close_monday = first_monday_on_or_after(close_tick);
    let stability_before = w_alt.countries.stability[0].0;
    run_ticks(&mut w_alt, close_monday, 7, 1);
    let cursor = *w_alt.history.cursor(security.id).unwrap();
    assert_eq!(cursor.state, HISTORY_ALT);
    assert_eq!(cursor.alt_fired, 1);
    // Alt effect is stability −50 bps (plus same-tick drift), so stability dropped below the
    // pre-close value by at least 50 minus daily drift.
    assert!(w_alt.countries.stability[0].0 <= stability_before - 48);

    // Never-eligible dormant card archives with no side effect at window close.
    let mut w_arch = scenario_in_mode(MODE_HISTORICAL);
    let after = history::padded_window(iraq, ModeProfile::historical()).latest + 1;
    let after_monday = first_monday_on_or_after(after);
    let pp_before = w_arch.countries.pp[0];
    run_ticks(&mut w_arch, after_monday, 7, 1);
    assert_eq!(
        w_arch.history.cursor(iraq.id).unwrap().state,
        HISTORY_ARCHIVED
    );
    assert_eq!(w_arch.history.cursor(iraq.id).unwrap().alt_fired, 0);
    // No event effect touched PP; only weekly diplomacy (+11 per week) moves PP.
    assert!(w_arch.countries.pp[0] >= pp_before);

    // Compiled Effects apply exact typed deltas: AddStability, AddWarSupport, SetFlag,
    // AddTreasury shortfall -> debt, ChangeTax, ApplyModifier.
    let mut w_eff = World::scenario_s12();
    let usa = redline_data::TagId(1);
    let stab0 = w_eff.countries.stability[0];
    let ws0 = w_eff.countries.war_support[0];
    let tax0 = w_eff.countries.tax_corp[0];
    let mod_id = 2u16; // sanctions_regime sorted modifiers: oil_shock=1, sanctions_regime=2
    history::apply_effects(
        &mut w_eff,
        &[
            redline_data::Effect::AddStability {
                country: usa,
                delta_bps: 125,
            },
            redline_data::Effect::AddWarSupport {
                country: usa,
                delta_bps: -75,
            },
            redline_data::Effect::SetFlag {
                country: usa,
                flag: 2,
            },
            redline_data::Effect::ChangeTax {
                country: usa,
                tax: redline_data::TaxKind::Corporate,
                delta_bps: 40,
            },
            redline_data::Effect::AddTreasury {
                country: usa,
                cents: -400_000_000,
            },
            redline_data::Effect::ApplyModifier {
                country: usa,
                modifier: mod_id,
                days: 90,
            },
        ],
    );
    assert_eq!(w_eff.countries.stability[0], Bps(stab0.0 + 125));
    assert_eq!(w_eff.countries.war_support[0], Bps(ws0.0 - 75));
    assert_eq!(w_eff.countries.tax_corp[0], Bps(tax0.0 + 40));
    assert!(history::flag_get(&w_eff, 0, 2));
    assert_eq!(w_eff.countries.treasury[0].0, 0);
    assert!(w_eff.countries.debt[0].0 > 0);
    assert_eq!(w_eff.active_modifiers, vec![(0u32, mod_id, 90u16)]);
    // Generic Condition::Always / Flag / Not sanity and mode GateTier direct check.
    assert!(history::eval_cond(
        &Cond::Always,
        &w_eff,
        ModeProfile::historical()
    ));
    let _ = DUE_GATE;
}
