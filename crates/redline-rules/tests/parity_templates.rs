//! Parity fixtures for the three generic procedural shock templates (Phase 1 slice; provenance
//! rows `TEMPLATE.*`): eligibility, monthly hazard, keyed magnitudes, merge application and
//! staggered scheduling in the Events phase.
use redline_rules::calendar::{RedlineTick, from_ymd};

use dzygar_core::rng::substream;
use dzygar_core::{Bps, Cents, Tick};
use dzygar_flow::{CommandQueue, Scheduler, TickBudget, TickCtx, advance_tick};
use redline_rules::crisis::CrisisEffect;
use redline_rules::phases::events::{self, EventsPatch, TEMPLATE_TAG};
use redline_rules::templates::{
    PURP_TEMPLATE, PURP_TEMPLATE_MAG, TEMPLATE_COUNT, TEMPLATES, TemplateTrigger, actor_key,
    eligible, evaluate,
};
use redline_rules::{Cmd, RedlineRules, SYNTHETIC_PACK_HASH, World, synthetic_config};

fn cx(tick: u64) -> TickCtx {
    TickCtx {
        tick,
        rev: 0,
        seed: 42,
        pack_hash: SYNTHETIC_PACK_HASH,
        rule_version: redline_rules::RULE_VERSION,
        budget: TickBudget::unlimited(),
        calendar: redline_rules::REDLINE_CALENDAR,
    }
}

#[test]
fn parity_templates_metadata_and_eligibility() {
    assert_eq!(TEMPLATES.len(), TEMPLATE_COUNT);
    assert_eq!(TEMPLATE_COUNT, 3);
    let w = World::scenario_s12();

    // Template 0 (commodity swing) and 2 (scandal) need rank >= regional (3) / large (2).
    assert!(matches!(
        TEMPLATES[0].trigger,
        TemplateTrigger::RankAtLeast(3)
    ));
    assert!(matches!(
        TEMPLATES[2].trigger,
        TemplateTrigger::RankAtLeast(2)
    ));
    assert!(matches!(
        TEMPLATES[1].trigger,
        TemplateTrigger::StabilityBelow(Bps(7_000))
    ));

    // BRA (slot 8, regional rank 3, stability 5700): all three templates eligible.
    assert!(eligible(&w, 8, 0));
    assert!(eligible(&w, 8, 1));
    assert!(eligible(&w, 8, 2));
    // USA (slot 0, superpower rank 0, stability 6500): only the disaster template applies.
    assert!(!eligible(&w, 0, 0));
    assert!(eligible(&w, 0, 1));
    assert!(!eligible(&w, 0, 2));
    // JPN (slot 4, large rank 2, stability 7600): scandal yes, commodity no, disaster no.
    assert!(!eligible(&w, 4, 0));
    assert!(!eligible(&w, 4, 1));
    assert!(eligible(&w, 4, 2));
}

#[test]
fn parity_templates_never_fire_for_ineligible_countries() {
    let w = World::scenario_s12();
    for year in 2024..2034 {
        let tick = from_ymd(year, 1, 3).0;
        assert_eq!(
            evaluate(&w, 0, 0, tick, 42),
            None,
            "USA cannot get commodity shock"
        );
        assert_eq!(evaluate(&w, 0, 2, tick, 42), None, "USA cannot get scandal");
    }
}

#[test]
fn parity_templates_fire_with_keyed_magnitude_on_monthly_staggered_slot() {
    let w = World::scenario_s12();
    // Find the first month in 2024.. where the commodity template fires for BRA (slot 8):
    // BRA's staggered day is (8 mod 28) + 1 = 9.
    let mut fired = None;
    for year in 2024..2040 {
        for month in 1..=12u32 {
            let tick = from_ymd(year, month, 9).0;
            if let Some(effect) = evaluate(&w, 8, 0, tick, 42) {
                fired = Some((tick, effect));
                break;
            }
        }
        if fired.is_some() {
            break;
        }
    }
    let (tick, effect) = fired.expect("commodity swing should fire for BRA within a few years");
    // Exact expected effect from the keyed substreams (proves actor key + magnitude formula).
    let actor = actor_key(0, 8);
    let p = dzygar_events::hazard_bps(
        TEMPLATES[0].base_mtth_days,
        dzygar_events::HazardCadence::Monthly,
    );
    let roll = substream(42, tick, actor, PURP_TEMPLATE).next_below(10_000) as i32;
    assert!(roll < p.0, "fire condition");
    let mut mag = substream(42, tick, actor, PURP_TEMPLATE_MAG);
    let a = mag.next_below(1_000) as i64;
    let b = mag.next_below(1_000) as i64;
    let amount = 300_000 + 1_500 * a;
    let signed = if b % 2 == 0 { amount } else { -amount };
    assert_eq!(
        effect,
        CrisisEffect {
            treasury_cents: signed,
            ..CrisisEffect::default()
        }
    );
    // Deterministic on repeat.
    assert_eq!(evaluate(&w, 8, 0, tick, 42), Some(effect));
    // At a tick where the roll misses (or another non-firing month) the result is None.
    let misses = (1..=12u32)
        .filter(|m| evaluate(&w, 8, 0, from_ymd(2024, *m, 9).0, 42).is_none())
        .count();
    assert!(misses > 0, "hazard must not always fire");

    // Apply the template patch through the real Events phase merge on a high-treasury world.
    let mut w2 = World::scenario_s12();
    let treasury_before = 50_000_000i64;
    w2.countries.treasury[8] = Cents(treasury_before);
    let shard = TEMPLATE_TAG | (8u32 << 8);
    let patch = events::eval(&w2, shard, &cx(tick));
    let EventsPatch::Template {
        slot,
        template,
        effect: applied,
    } = patch
    else {
        panic!("expected template patch");
    };
    assert_eq!((slot, template, applied), (8, 0, Some(effect)));
    events::merge(&mut w2, vec![patch], &cx(tick));
    assert_eq!(w2.countries.treasury[8], Cents(treasury_before + signed));
    assert!(w2.countries.dirty.contains(8));
}

#[test]
fn parity_templates_are_scheduled_on_the_country_stagger_day() {
    // 2024-01-09 is a Tuesday, day-of-month 9 → only slot 8 (8 mod 28 + 1 = 9) is staggered,
    // and it is not a Monday, so the only Events shards are the 3 templates for slot 8.
    let mut w = World::scenario_s12();
    let tick = from_ymd(2024, 1, 9).0;
    assert!(!Tick(tick).is_weekly());
    assert!(Tick(tick).is_stagger_day(8));
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    let report =
        advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &synthetic_config(42)).unwrap();
    assert_eq!(report.phases[7].units, TEMPLATE_COUNT as u32);
}
