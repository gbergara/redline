//! Redline's [`RuleSet`]: the eight phases, cadence table, shard planning, deterministic merge
//! and tick-boundary command intake.

use crate::calendar::RedlineTick;
use dzygar_core::{Bps, Cents};
use dzygar_flow::{Cadence, Command, MergeOutcome, RejectCode, RuleSet, SimError, TickCtx};

use crate::ids::CountryId;
use crate::phases::{self, Patch};
use crate::world::World;

/// Gameplay-rule semantics version recorded in saves and hashed into every state hash (D10).
pub const RULE_VERSION: u16 = 10;

/// The eight phases, always in this order (paper §04, Fig. 2).
pub const PHASE_COUNT: usize = 8;

pub const PHASE_KEYS: [&str; PHASE_COUNT] = [
    "phase.economy",
    "phase.politics",
    "phase.diplomacy",
    "phase.influence",
    "phase.ai",
    "phase.supply",
    "phase.combat",
    "phase.events",
];

/// Language-neutral command actions accepted at the tick boundary (D6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    Noop,
    SetStability {
        country: CountryId,
        value: Bps,
    },
    AddTreasury {
        country: CountryId,
        delta: Cents,
    },
    /// Fiscal policy: set combined corporate and personal tax rates (each 0..=6000 bps).
    SetTaxRates {
        country: CountryId,
        corp_bps: Bps,
        pop_bps: Bps,
    },
    /// Monetary policy: set the central-bank policy rate (0..=2000 bps).
    SetPolicyRate {
        country: CountryId,
        rate_bps: Bps,
    },
    /// Budget policy: set the baseline spending envelope as bps of monthly revenue (1000..=15000).
    SetSpendingEnvelope {
        country: CountryId,
        spend_bps: Bps,
    },
    /// Manual influence spread (Appendix B card 4): 50 PP, 30-day cooldown, +150 bps × rank
    /// modifier, slot and pool limits enforced at the tick boundary.
    SpreadInfluence {
        from: CountryId,
        to: CountryId,
    },
    /// Coup attempt: unlocked at ≥ 50% influence share in the target.
    AttemptCoup {
        from: CountryId,
        to: CountryId,
    },
    /// Reduce the target's autonomy by one step (5% share, 50 PP, 15-day cooldown, 30 days).
    ReduceAutonomy {
        from: CountryId,
        to: CountryId,
    },
    /// Enact one of the eight authored policy programs.
    EnactPolicy {
        country: CountryId,
        policy: u16,
    },
    /// Set the attacker posture on a land front (see `crate::war`).
    SetFrontPosture {
        front: crate::ids::FrontId,
        posture: u8,
    },
    /// Set a country's combat readiness factor (`WAR.READINESS`, 0..=10 000 bps) from campaign
    /// formation readiness. Applied at the tick boundary before the phases run.
    SetCountryReadiness {
        country: CountryId,
        readiness_bps: Bps,
    },
    /// Invite a party (1..=3) into the governing coalition (card 5).
    InviteCoalition {
        country: CountryId,
        party: u8,
    },
    /// Dismiss a coalition partner with the 75% refund.
    DismissCoalition {
        country: CountryId,
        party: u8,
    },
    /// Seat one of the 23 internal-faction archetypes (1500 PP, 3 slots).
    SeatFaction {
        country: CountryId,
        archetype: u8,
    },
    /// Free one active faction slot.
    DismissFaction {
        country: CountryId,
        slot: u8,
    },
    /// Change one of the 12 core laws to a stance (PP + lockout).
    ChangeLaw {
        country: CountryId,
        law: u8,
        stance: u8,
    },
    /// Propose a UN motion (card 6): motion id, optional target slot, budget-rate bps.
    ProposeUn {
        country: CountryId,
        motion: u8,
        target: u32,
        rate_bps: i32,
    },
    /// Apply to the NATO-style program (50 PP, 30-day processing).
    NatoApply {
        country: CountryId,
    },
    /// Alliance leader blacklists a non-member.
    NatoBlacklist {
        actor: CountryId,
        target: CountryId,
    },
    /// Leave the alliance (100 PP, 270-day re-apply cooldown).
    NatoLeave {
        country: CountryId,
    },
    /// Invoke Article 5 for a member under attack.
    InvokeArticle5 {
        country: CountryId,
    },
    /// Establish a Satellite State at ≥ 81% influence share (card 8).
    MakeSatellite {
        from: CountryId,
        to: CountryId,
    },
    /// Set a country's strategic posture (0..=5 SURVIVE..EXPAND) for compiled history gates.
    SetPosture {
        country: CountryId,
        posture: u8,
    },
    /// Start researching a compiled tech (year gate, prerequisites, 3 slots).
    StartResearch {
        country: CountryId,
        tech: u16,
    },
    /// Pick a doctrine option once the axis XP threshold is met.
    SetDoctrine {
        country: CountryId,
        axis: u8,
        option: u8,
    },
    /// Set training level 0..=3 (20 PP).
    SetTrainingLevel {
        country: CountryId,
        level: u8,
    },
    /// Assign/clear a production line (0 clears; capacity in bps).
    SetProductionLine {
        country: CountryId,
        line: u8,
        equipment: u16,
        capacity_bps: u16,
    },
    /// Anti-corruption drive: 60 PP -> corruption −500 bps, stability +50 bps.
    AntiCorruptionDrive {
        country: CountryId,
    },
    /// Impose/refresh a typed sanction edge (40 PP, duration days).
    ImposeSanction {
        from: CountryId,
        to: CountryId,
        kind: u8,
        days: u16,
    },
    /// Take a compiled decision (visibility Cond, PP cost, cooldown, Effects).
    TakeDecision {
        country: CountryId,
        decision: u16,
    },
}

/// Zero-sized marker implementing the Dzygar [`RuleSet`] for Redline.
#[derive(Copy, Clone, Debug, Default)]
pub struct RedlineRules;

impl RuleSet for RedlineRules {
    type World = World;
    type Shard = u32;
    type Patch = Patch;
    type Cmd = Cmd;

    const PHASES: usize = PHASE_COUNT;

    fn phase_key(phase: usize) -> &'static str {
        PHASE_KEYS.get(phase).copied().unwrap_or("phase.unknown")
    }

    fn phase_cadence(phase: usize) -> Cadence {
        match phase {
            // Economy: D drift · W prices/trade · M budget close · Q inflation/GDP/cycle.
            0 => Cadence::D
                .union(Cadence::W)
                .union(Cadence::M)
                .union(Cadence::Q),
            // Politics: D drift · M faction decay · Q rank inputs.
            1 => Cadence::D.union(Cadence::M).union(Cadence::Q),
            // Diplomacy: W vote tally / bloc agenda · M.
            2 => Cadence::W.union(Cadence::M),
            // Influence: D drift · W auto-influence · M auto-influence / independence.
            3 => Cadence::D.union(Cadence::W).union(Cadence::M),
            // AI: D ops · W fronts · M cabinet (staggered) · Q grand strategy.
            4 => Cadence::D
                .union(Cadence::W)
                .union(Cadence::M)
                .union(Cadence::Q),
            // Supply: D active fronts · W network reflow.
            5 => Cadence::D.union(Cadence::W),
            // Combat: D.
            6 => Cadence::D,
            // Events: D timing-wheel drains · M condition cadence.
            7 => Cadence::D.union(Cadence::M),
            _ => Cadence::NONE,
        }
    }

    fn plan_phase(world: &Self::World, phase: usize, cx: &TickCtx) -> Vec<u32> {
        match phase {
            0 => phases::economy::plan(world, cx),
            1 => phases::politics::plan(world, cx),
            2 => phases::diplomacy::plan(world, cx),
            3 => phases::influence::plan(world, cx),
            4 => phases::ai::plan(world, cx),
            5 => phases::supply::plan(world, cx),
            6 => phases::combat::plan(world, cx),
            7 => phases::events::plan(world, cx),
            _ => Vec::new(),
        }
    }

    fn eval_shard(world: &Self::World, phase: usize, shard: &u32, cx: &TickCtx) -> Patch {
        match phase {
            0 => Patch::Economy(phases::economy::eval(world, *shard, cx)),
            1 => Patch::Politics(phases::politics::eval(world, *shard, cx)),
            2 => Patch::Diplomacy(phases::diplomacy::eval(world, *shard, cx)),
            3 => Patch::Influence(phases::influence::eval(world, *shard, cx)),
            4 => Patch::Ai(phases::ai::eval(world, *shard, cx)),
            5 => Patch::Supply(phases::supply::eval(world, *shard, cx)),
            6 => Patch::Combat(phases::combat::eval(world, *shard, cx)),
            7 => Patch::Events(phases::events::eval(world, *shard, cx)),
            _ => unreachable!("phase index validated by the driver"),
        }
    }

    fn merge_phase(
        world: &mut Self::World,
        phase: usize,
        patches: Vec<Patch>,
        cx: &TickCtx,
    ) -> MergeOutcome {
        // The driver hands patches over in plan order; every phase module asserts ascending keys.
        match phase {
            0 => {
                let touched = weekly_touched_slots(&patches, cx, 0);
                let out = phases::economy::merge(
                    world,
                    collect(patches, |p| match p {
                        Patch::Economy(x) => Some(x),
                        _ => None,
                    }),
                    cx,
                );
                refresh_signals(world, &touched);
                out
            }
            1 => {
                let touched = weekly_touched_slots(&patches, cx, 1);
                let out = phases::politics::merge(
                    world,
                    collect(patches, |p| match p {
                        Patch::Politics(x) => Some(x),
                        _ => None,
                    }),
                    cx,
                );
                refresh_signals(world, &touched);
                out
            }
            2 => {
                let touched = weekly_touched_slots(&patches, cx, 2);
                let out = phases::diplomacy::merge(
                    world,
                    collect(patches, |p| match p {
                        Patch::Diplomacy(x) => Some(x),
                        _ => None,
                    }),
                    cx,
                );
                refresh_signals(world, &touched);
                out
            }
            3 => phases::influence::merge(
                world,
                collect(patches, |p| match p {
                    Patch::Influence(x) => Some(x),
                    _ => None,
                }),
                cx,
            ),
            4 => phases::ai::merge(
                world,
                collect(patches, |p| match p {
                    Patch::Ai(x) => Some(x),
                    _ => None,
                }),
                cx,
            ),
            5 => phases::supply::merge(
                world,
                collect(patches, |p| match p {
                    Patch::Supply(x) => Some(x),
                    _ => None,
                }),
                cx,
            ),
            6 => phases::combat::merge(
                world,
                collect(patches, |p| match p {
                    Patch::Combat(x) => Some(x),
                    _ => None,
                }),
                cx,
            ),
            7 => phases::events::merge(
                world,
                collect(patches, |p| match p {
                    Patch::Events(x) => Some(x),
                    _ => None,
                }),
                cx,
            ),
            _ => MergeOutcome::default(),
        }
    }

    fn apply_command(
        world: &mut Self::World,
        cmd: &Command<Cmd>,
        cx: &TickCtx,
    ) -> Result<(), RejectCode> {
        match &cmd.action {
            Cmd::Noop => Ok(()),
            Cmd::SetStability { country, value } => {
                if !world.country_slots.is_valid(*country) {
                    return Err(RejectCode::InvalidTarget);
                }
                if !(0..=10_000).contains(&value.0) {
                    return Err(RejectCode::OutOfRange);
                }
                let slot = country.slot();
                world.countries.stability[slot] = *value;
                world.countries.dirty.set(slot as u32);
                crate::signals::refresh_country_signals(world, slot as u32);
                Ok(())
            }
            Cmd::AddTreasury { country, delta } => {
                if !world.country_slots.is_valid(*country) {
                    return Err(RejectCode::InvalidTarget);
                }
                let slot = country.slot();
                world.countries.treasury[slot] =
                    world.countries.treasury[slot].saturating_add(*delta);
                world.countries.dirty.set(slot as u32);
                Ok(())
            }
            Cmd::SetTaxRates {
                country,
                corp_bps,
                pop_bps,
            } => {
                if !world.country_slots.is_valid(*country) {
                    return Err(RejectCode::InvalidTarget);
                }
                if !(0..=6_000).contains(&corp_bps.0) || !(0..=6_000).contains(&pop_bps.0) {
                    return Err(RejectCode::OutOfRange);
                }
                let slot = country.slot();
                world.countries.tax_corp[slot] = *corp_bps;
                world.countries.tax_pop[slot] = *pop_bps;
                world.countries.dirty.set(slot as u32);
                Ok(())
            }
            Cmd::SetPolicyRate { country, rate_bps } => {
                if !world.country_slots.is_valid(*country) {
                    return Err(RejectCode::InvalidTarget);
                }
                if !(0..=2_000).contains(&rate_bps.0) {
                    return Err(RejectCode::OutOfRange);
                }
                let slot = country.slot();
                world.countries.policy_rate[slot] = *rate_bps;
                world.countries.dirty.set(slot as u32);
                Ok(())
            }
            Cmd::SetSpendingEnvelope { country, spend_bps } => {
                if !world.country_slots.is_valid(*country) {
                    return Err(RejectCode::InvalidTarget);
                }
                if !(1_000..=15_000).contains(&spend_bps.0) {
                    return Err(RejectCode::OutOfRange);
                }
                let slot = country.slot();
                world.countries.baseline_spend[slot] = *spend_bps;
                world.countries.dirty.set(slot as u32);
                Ok(())
            }
            Cmd::SpreadInfluence { from, to } => {
                crate::influence::spread_influence(world, *from, *to, cx.tick).map(|_| ())
            }
            Cmd::AttemptCoup { from, to } => crate::influence::attempt_coup(world, *from, *to),
            Cmd::ReduceAutonomy { from, to } => {
                crate::influence::reduce_autonomy(world, *from, *to, cx.tick)
            }
            Cmd::EnactPolicy { country, policy } => {
                crate::policy::enact_policy(world, *country, *policy, cx.tick)
            }
            Cmd::SetFrontPosture { front, posture } => {
                if !world.front_slots.is_valid(*front) {
                    return Err(RejectCode::InvalidTarget);
                }
                if *posture >= crate::war::POSTURE_COUNT {
                    return Err(RejectCode::OutOfRange);
                }
                let s = front.slot();
                world.fronts.posture[s] = *posture;
                world.fronts.manual_order[s] = 1;
                world.fronts.wake.clear(s as u32);
                world.fronts.dirty.set(s as u32);
                Ok(())
            }
            Cmd::SetCountryReadiness {
                country,
                readiness_bps,
            } => {
                if !world.country_slots.is_valid(*country) {
                    return Err(RejectCode::InvalidTarget);
                }
                if !(0..=10_000).contains(&readiness_bps.0) {
                    return Err(RejectCode::OutOfRange);
                }
                let slot = country.slot();
                if world.countries.readiness_bps[slot] != *readiness_bps {
                    world.countries.readiness_bps[slot] = *readiness_bps;
                    world.countries.dirty.set(slot as u32);
                }
                Ok(())
            }
            Cmd::InviteCoalition { country, party } => {
                crate::politics::invite_coalition(world, *country, *party).map(|_| ())
            }
            Cmd::DismissCoalition { country, party } => {
                crate::politics::dismiss_coalition(world, *country, *party).map(|_| ())
            }
            Cmd::SeatFaction { country, archetype } => {
                crate::politics::seat_faction(world, *country, *archetype)
            }
            Cmd::DismissFaction { country, slot } => {
                crate::politics::dismiss_faction(world, *country, *slot)
            }
            Cmd::ChangeLaw {
                country,
                law,
                stance,
            } => crate::politics::change_law(world, *country, *law, *stance, cx.tick),
            Cmd::ProposeUn {
                country,
                motion,
                target,
                rate_bps,
            } => crate::un::propose(world, *country, *motion, *target, *rate_bps, cx.tick),
            Cmd::NatoApply { country } => crate::diplomacy::nato_apply(world, *country, cx.tick),
            Cmd::NatoBlacklist { actor, target } => {
                crate::diplomacy::nato_blacklist(world, *actor, *target, cx.tick)
            }
            Cmd::NatoLeave { country } => crate::diplomacy::nato_leave(world, *country, cx.tick),
            Cmd::InvokeArticle5 { country } => {
                crate::diplomacy::invoke_article5(world, *country, cx.tick)
            }
            Cmd::MakeSatellite { from, to } => crate::diplomacy::make_satellite(world, *from, *to),
            Cmd::SetPosture { country, posture } => {
                if !world.country_slots.is_valid(*country) {
                    return Err(RejectCode::InvalidTarget);
                }
                if *posture > 5 {
                    return Err(RejectCode::OutOfRange);
                }
                let slot = country.slot();
                world.countries.posture[slot] = *posture;
                world.countries.dirty.set(slot as u32);
                Ok(())
            }
            Cmd::StartResearch { country, tech } => {
                crate::tech::start_research(world, *country, *tech, cx.tick)
            }
            Cmd::SetDoctrine {
                country,
                axis,
                option,
            } => crate::tech::set_doctrine(world, *country, *axis, *option),
            Cmd::SetTrainingLevel { country, level } => {
                crate::tech::set_training_level(world, *country, *level)
            }
            Cmd::SetProductionLine {
                country,
                line,
                equipment,
                capacity_bps,
            } => crate::industry::set_production_line(
                world,
                *country,
                *line,
                *equipment,
                *capacity_bps,
            ),
            Cmd::AntiCorruptionDrive { country } => {
                crate::corruption::anti_corruption_drive(world, *country)
            }
            Cmd::ImposeSanction {
                from,
                to,
                kind,
                days,
            } => crate::sanctions::impose_sanction(world, *from, *to, *kind, *days, cx.tick),
            Cmd::TakeDecision { country, decision } => {
                crate::decisions::take_decision(world, *country, *decision, cx.tick)
            }
        }
    }

    fn on_commit(world: &mut Self::World, _cx: &TickCtx) {
        // Commit boundary: dirty sets from this tick's merges are cleared for the next one.
        world.countries.dirty.clear_all();
        world.states.dirty.clear_all();
        world.fronts.dirty.clear_all();
        world.influence.dirty.clear_all();
    }

    fn encode_delta(world: &Self::World, cx: &TickCtx, out: &mut Vec<u8>) {
        let mut delta = dzygar_proto::WorldDelta::for_tick(cx.rev, cx.tick);
        delta.push_rows(dzygar_proto::KIND_COUNTRIES, &world.countries.dirty);
        delta.push_rows(dzygar_proto::KIND_STATES, &world.states.dirty);
        delta.push_rows(dzygar_proto::KIND_FRONTS, &world.fronts.dirty);
        delta.push_rows(dzygar_proto::KIND_EDGES, &world.influence.dirty);
        out.extend_from_slice(&delta.encode(&crate::REDLINE_PROFILE));
    }

    fn encode_snapshot(world: &Self::World) -> Vec<u8> {
        crate::snapshot::encode_world(world)
    }

    fn decode_snapshot(bytes: &[u8]) -> Result<Self::World, SimError> {
        crate::snapshot::decode_world(bytes)
            .map_err(|_| SimError::Unsupported("sim.snapshotCorrupt"))
    }
}

/// Countries touched by economy/politics/diplomacy patches on weekly cadence, used to publish
/// crisis signal crossings through the inverted index (empty on non-Monday ticks).
fn weekly_touched_slots(patches: &[Patch], cx: &TickCtx, phase: usize) -> Vec<u32> {
    if !cx.day().is_weekly() || cx.tick < crate::signals::SIGNAL_EPOCH_TICK {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in patches {
        let slot = match (phase, p) {
            (0, Patch::Economy(x)) => Some(x.slot),
            (1, Patch::Politics(x)) => Some(x.slot),
            (2, Patch::Diplomacy(x)) => Some(x.slot),
            _ => None,
        };
        if let Some(s) = slot {
            out.push(s);
        }
    }
    out
}

fn refresh_signals(world: &mut World, slots: &[u32]) {
    for &slot in slots {
        crate::signals::refresh_country_signals(world, slot);
    }
}

fn collect<T>(patches: Vec<Patch>, f: impl Fn(Patch) -> Option<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(patches.len());
    for p in patches {
        match f(p) {
            Some(v) => out.push(v),
            None => debug_assert!(false, "patch variant does not match its phase"),
        }
    }
    out
}
