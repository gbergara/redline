//! Compiled dynamic-history runtime (paper §07, §11): event definitions are baked from the
//! `core.history` TOML pack by `build.rs` into closed `redline_data::CompiledEvent` values, and
//! the simulation evaluates them with signal-indexed subscriptions, a timing wheel, weekly or
//! monthly MTTH hazard and the three `ModeProfile` campaign modes. No catalog scan runs per
//! tick: only timing-wheel entries due now and dirty signal subscribers on cadence are shards.
//!
//! Provenance rows: `HISTORY.COMPILED`, `HISTORY.RUNTIME`, `HISTORY.MODE_CURVE` in
//! `docs/provenance.md`; fixtures in `tests/parity_history.rs`.

use crate::calendar::RedlineTick;
use std::sync::LazyLock;

use dzygar_core::rng::substream;
use dzygar_core::{Bps, Tick, div_round};
use dzygar_events::{
    HAZARD_CAP_BPS, HazardCadence, SignalIndex, TickWindow, damp_factor, effective_mtth_days,
    hazard_bps, roll_fires,
};
use redline_data::{
    CompiledEvent, Cond, Effect, GateTier, HazardCurve, LocKey, ModeProfile, TagId, TaxKind,
};

use crate::ids::EdgeKind;
use crate::world::World;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/history_catalog.rs"));
}

/// Campaign-mode selector stored in `World::campaign_mode`.
pub const MODE_HISTORICAL: u8 = 0;
pub const MODE_DYNAMIC: u8 = 1;
pub const MODE_SANDBOX: u8 = 2;

/// Local RNG purpose: weighted event choice selection.
pub const PURP_EVENT_CHOICE: u16 = 9;

/// Cursor lifecycle states.
pub const HISTORY_DORMANT: u8 = 0;
pub const HISTORY_ARMED: u8 = 1;
pub const HISTORY_FIRED: u8 = 2;
pub const HISTORY_ALT: u8 = 3;
pub const HISTORY_ARCHIVED: u8 = 4;

/// Timing-wheel entry kinds.
pub const DUE_GATE: u8 = 0;
pub const DUE_ROLL: u8 = 1;
pub const DUE_CLOSE: u8 = 2;
/// Dirty-signal gate evaluation shard kind (cadence-gated).
pub const EVAL_SIGNAL_GATE: u8 = 3;

/// Shard tag for compiled-history evaluation (`1 << 28`); low 4 bits carry the eval kind,
/// bits 4.. carry the 1-based compiled event id.
pub const HISTORY_TAG: u32 = 1 << 28;
const HISTORY_KIND_MASK: u32 = 0xF;
const HISTORY_EVENT_SHIFT: u32 = 4;

#[inline]
pub const fn encode_history_shard(event_id: u32, kind: u8) -> u32 {
    HISTORY_TAG | (event_id << HISTORY_EVENT_SHIFT) | (kind as u32 & HISTORY_KIND_MASK)
}

#[inline]
pub const fn decode_history_shard(shard: u32) -> Option<(u32, u8)> {
    if shard & HISTORY_TAG == 0 {
        return None;
    }
    Some((
        (shard & !HISTORY_TAG) >> HISTORY_EVENT_SHIFT,
        (shard & HISTORY_KIND_MASK) as u8,
    ))
}

/// Compiled event catalog: events, extracted signal index, tag table and per-tag subscriber
/// lists (all built once at load time from the compiled pack).
#[derive(Clone, Debug)]
pub struct HistoryCatalog {
    pub events: Vec<CompiledEvent>,
    pub tags: Vec<[u8; 3]>,
    pub signal_index: SignalIndex,
    /// 1-based tag id → ascending compiled event ids subscribed to any signal for that tag.
    pub by_tag: Vec<Vec<u32>>,
    /// Events subscribed to the global world-tension signal.
    pub tension_events: Vec<u32>,
}

impl HistoryCatalog {
    pub fn build(events: Vec<CompiledEvent>, tags: Vec<[u8; 3]>) -> Self {
        let mut signal_index = SignalIndex::new();
        let mut by_tag: Vec<Vec<u32>> = vec![Vec::new(); tags.len() + 1];
        let mut tension_events = Vec::new();
        for ev in &events {
            for key in &ev.signal_keys {
                signal_index.subscribe(*key, ev.id);
                if let Some(tag) = signal_key_tag(*key) {
                    if let Some(list) = by_tag.get_mut(tag as usize) {
                        list.push(ev.id);
                    }
                }
                if (*key >> 28) == 3 && !tension_events.contains(&ev.id) {
                    tension_events.push(ev.id);
                }
            }
        }
        for list in &mut by_tag {
            list.sort_unstable();
            list.dedup();
        }
        tension_events.sort_unstable();
        Self {
            events,
            tags,
            signal_index,
            by_tag,
            tension_events,
        }
    }

    pub fn event(&self, event_id: u32) -> Option<&CompiledEvent> {
        self.events.iter().find(|e| e.id == event_id)
    }

    pub fn event_by_key(&self, key: &str) -> Option<&CompiledEvent> {
        self.events.iter().find(|e| e.key.as_ref() == key)
    }

    pub fn subscribers_for_tag(&self, tag_id: u16) -> &[u32] {
        self.by_tag
            .get(tag_id as usize)
            .map_or(&[], |v| v.as_slice())
    }
}

static CATALOG: LazyLock<HistoryCatalog> = LazyLock::new(|| {
    let events = generated::builtin_events();
    let tags = generated::WORLD_TAGS.to_vec();
    HistoryCatalog::build(events, tags)
});

/// The compiled history catalog baked from `content/history/core.history.toml`.
pub fn catalog() -> &'static HistoryCatalog {
    &CATALOG
}

/// Resolve a world-pack modifier key to its 1-based id (for typed tech unlocks).
pub fn modifier_id_from_key(key: &str) -> Option<u16> {
    generated::MODIFIER_KEYS
        .iter()
        .position(|k| *k == key)
        .map(|i| i as u16 + 1)
}

fn signal_key_tag(key: u32) -> Option<u16> {
    match key >> 28 {
        1 => Some(((key >> 12) & 0xFFFF) as u16),
        2 => Some((key & 0xFFFF) as u16),
        4 => Some(((key >> 8) & 0xFFFF) as u16),
        _ => None,
    }
}

/// Stable signal keys used by the runtime publisher.
#[inline]
pub const fn flag_signal_key(tag: u16, flag: u16) -> u32 {
    (1u32 << 28) | ((tag as u32) << 12) | (flag as u32)
}
#[inline]
pub const fn stability_signal_key(tag: u16) -> u32 {
    (2u32 << 28) | (tag as u32)
}
#[inline]
pub const fn tension_signal_key() -> u32 {
    3u32 << 28
}
#[inline]
pub const fn posture_signal_key(tag: u16, posture: u8) -> u32 {
    (4u32 << 28) | ((tag as u32) << 8) | (posture as u32)
}

/// One live event cursor. Only cards that have been touched, armed or resolved get state
/// changes; the array itself is fixed to catalog size and compact (state + timestamps).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryCursor {
    pub state: u8,
    pub armed_tick: u64,
    pub next_eval_tick: u64,
    /// 0 = none, otherwise 1-based index into the fired choice list.
    pub fired_choice: u8,
    pub alt_fired: u8,
    pub resolved_tick: u64,
}

/// One timing-wheel/timing-heap row.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct HistoryDue {
    pub tick: u64,
    pub event_id: u32,
    pub kind: u8,
}

/// Per-world history runtime state (small; definitions stay in the static catalog).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryRuntime {
    pub cursors: Vec<HistoryCursor>,
    /// Sorted timing wheel/heap rows; `scheduled_head` rows have been consumed/dropped.
    pub scheduled: Vec<HistoryDue>,
    pub scheduled_head: usize,
    /// Sorted unique subscribed event ids woken by signals, awaiting their cadence slot.
    pub dirty: Vec<u32>,
    /// Catalog tag id (1-based, index 0) → runtime country slot, or `u32::MAX` if absent.
    pub tag_slots: Vec<u32>,
}

impl HistoryRuntime {
    pub fn new(country_tags: &[[u8; 3]]) -> Self {
        Self::new_with_mode(country_tags, MODE_DYNAMIC)
    }

    pub fn new_with_mode(country_tags: &[[u8; 3]], mode_id: u8) -> Self {
        let cat = catalog();
        let mode = mode_profile(mode_id);
        let mut cursors = vec![HistoryCursor::default(); cat.events.len()];
        for cursor in &mut cursors {
            cursor.state = HISTORY_DORMANT;
        }
        let mut scheduled = Vec::with_capacity(cat.events.len() * 2);
        for ev in &cat.events {
            let window = padded_window(ev, mode);
            scheduled.push(HistoryDue {
                tick: window.earliest,
                event_id: ev.id,
                kind: DUE_GATE,
            });
            scheduled.push(HistoryDue {
                tick: window.latest.saturating_add(1),
                event_id: ev.id,
                kind: DUE_CLOSE,
            });
        }
        scheduled.sort_unstable();
        Self {
            cursors,
            scheduled,
            scheduled_head: 0,
            dirty: Vec::new(),
            tag_slots: resolve_tag_slots(&cat.tags, country_tags),
        }
    }

    /// Rebuild the compiled-catalog tag → runtime slot map (after snapshot decode).
    pub fn rebuild_tag_slots(&mut self, country_tags: &[[u8; 3]]) {
        self.tag_slots = resolve_tag_slots(&catalog().tags, country_tags);
    }

    pub fn cursor(&self, event_id: u32) -> Option<&HistoryCursor> {
        let idx = (event_id as usize).checked_sub(1)?;
        self.cursors.get(idx)
    }

    pub fn cursor_mut(&mut self, event_id: u32) -> Option<&mut HistoryCursor> {
        let idx = (event_id as usize).checked_sub(1)?;
        self.cursors.get_mut(idx)
    }

    /// Insert a future timing-wheel row in sorted order.
    pub fn schedule(&mut self, due: HistoryDue) {
        if due.tick == 0 && due.event_id == 0 {
            return;
        }
        let pos = self.scheduled.binary_search(&due).unwrap_or_else(|p| p);
        // Never insert before the consumed prefix (ticks are monotonic; due rows are future).
        let pos = pos.max(self.scheduled_head);
        self.scheduled.insert(pos, due);
    }
}

fn resolve_tag_slots(catalog_tags: &[[u8; 3]], country_tags: &[[u8; 3]]) -> Vec<u32> {
    catalog_tags
        .iter()
        .map(|tag| {
            country_tags
                .iter()
                .position(|ct| ct == tag)
                .map_or(u32::MAX, |slot| slot as u32)
        })
        .collect()
}

/// Campaign mode profile for a world.
#[inline]
pub fn mode_profile(mode: u8) -> ModeProfile {
    match mode {
        MODE_HISTORICAL => ModeProfile::historical(),
        MODE_SANDBOX => ModeProfile::sandbox(),
        _ => ModeProfile::dynamic(),
    }
}

/// Padded firing window for `event` under the active mode.
pub fn padded_window(event: &CompiledEvent, mode: ModeProfile) -> TickWindow {
    TickWindow::new(event.earliest_tick, event.latest_tick).padded(mode.window_pad_bps)
}

/// Resolve a compiled `TagId` to a runtime country slot through the catalog tag table.
#[inline]
pub fn tag_slot(world: &World, tag: TagId) -> Option<usize> {
    let id = tag.0 as usize;
    if id == 0 {
        return None;
    }
    let slot = *world.history.tag_slots.get(id - 1)?;
    if slot == u32::MAX || slot as usize >= world.countries.len() {
        None
    } else {
        Some(slot as usize)
    }
}

/// Closed predicate evaluation over the world. `Relaxed` mode treats `All` as "any child"
/// (paper §07 gate tiers), making sandbox cards eligible on partial prerequisites.
pub fn eval_cond(cond: &Cond, world: &World, mode: ModeProfile) -> bool {
    match cond {
        Cond::Always => true,
        Cond::Flag { country, flag } => {
            tag_slot(world, *country).is_some_and(|s| flag_get(world, s, *flag))
        }
        Cond::CountryStabilityGte { country, bps } => tag_slot(world, *country)
            .is_some_and(|s| world.countries.stability[s].0 >= i32::from(*bps)),
        Cond::WorldTensionBetween { lo_bps, hi_bps } => {
            let t = world.world_tension_bps.0;
            t >= i32::from(*lo_bps) && t <= i32::from(*hi_bps)
        }
        Cond::HasPosture { country, posture } => {
            tag_slot(world, *country).is_some_and(|s| world.countries.posture[s] == *posture)
        }
        Cond::Not(inner) => !eval_cond(inner, world, mode),
        Cond::All(items) => {
            if items.is_empty() {
                false
            } else if mode.gate_tier == GateTier::Relaxed {
                items.iter().any(|c| eval_cond(c, world, mode))
            } else {
                items.iter().all(|c| eval_cond(c, world, mode))
            }
        }
        Cond::Any(items) => items.iter().any(|c| eval_cond(c, world, mode)),
    }
}

#[inline]
pub fn flag_get(world: &World, slot: usize, flag: u16) -> bool {
    if flag == 0 || flag > 64 {
        return false;
    }
    world.countries.flags[slot] & (1u64 << (flag - 1)) != 0
}

#[inline]
pub fn flag_set(world: &mut World, slot: usize, flag: u16) {
    if flag > 0 && flag <= 64 {
        world.countries.flags[slot] |= 1u64 << (flag - 1);
        world.countries.dirty.set(slot as u32);
    }
}

/// Effective MTTH after mode-damped conditional modifiers.
pub fn effective_mtth_for(world: &World, event: &CompiledEvent, mode: ModeProfile) -> u32 {
    let mut factors = Vec::with_capacity(event.mtth_modifiers.len());
    for m in &event.mtth_modifiers {
        if eval_cond(&m.cond, world, mode) {
            factors.push(damp_factor(m.factor_bps, mode.factor_damp_bps));
        }
    }
    effective_mtth_days(
        event.base_mtth_days,
        &factors,
        event.min_mtth_days,
        event.max_mtth_days,
    )
}

/// Per-slot hazard in bps under the active mode curve.
///
/// * Dynamic: geometric `hazard_bps(mtth_eff)`.
/// * Sandbox: flat = geometric at damped modifiers (window is wide, gates relaxed).
/// * Historical: geometric × logistic-like peak around the authored anchor:
///   `mult_bps = 10 000 + steepness × (10 000 − dist_bps) / 20 000`, where `dist_bps` is the
///   distance from the window midpoint in bps (0 at anchor, 10 000 at edges).
pub fn hazard_for(world: &World, event: &CompiledEvent, mode: ModeProfile, tick: u64) -> Bps {
    let mtth = effective_mtth_for(world, event, mode);
    let cadence = if event.weekly {
        HazardCadence::Weekly
    } else {
        HazardCadence::Monthly
    };
    let base = hazard_bps(mtth, cadence);
    match mode.hazard_curve {
        HazardCurve::Geometric | HazardCurve::Flat => base,
        HazardCurve::Logistic { steepness_bps } => {
            let window = padded_window(event, mode);
            let span = window.span_days().max(1) as i64;
            let midpoint = (window.earliest + window.latest) / 2;
            let half = (span / 2).max(1);
            let dist = (tick as i64 - midpoint as i64).unsigned_abs() as i64;
            let dist_bps = (dist.saturating_mul(10_000) / half).clamp(0, 10_000);
            let mult = 10_000 + i64::from(steepness_bps) * (10_000 - dist_bps) / 20_000;
            let scaled = i64::from(base.0) * mult / 10_000;
            Bps(scaled.clamp(0, i64::from(HAZARD_CAP_BPS)) as i32)
        }
    }
}

/// Weighted deterministic choice selection from `ai_weights` using a keyed substream.
pub fn select_choice(event: &CompiledEvent, seed: u64, tick: u64) -> Option<u8> {
    if event.choices.is_empty() {
        return None;
    }
    let total: u64 = event.choices.iter().map(|c| u64::from(c.ai_weight)).sum();
    if total == 0 {
        return Some(0);
    }
    let roll = substream(seed, tick, event.id, PURP_EVENT_CHOICE).next_below(total);
    let mut acc = 0u64;
    for (i, c) in event.choices.iter().enumerate() {
        acc += u64::from(c.ai_weight);
        if roll < acc {
            return Some(i as u8);
        }
    }
    Some((event.choices.len() - 1) as u8)
}

/// True when a card's cadence slot falls on `tick`.
#[inline]
pub fn cadence_due(event: &CompiledEvent, tick: u64) -> bool {
    if event.weekly {
        Tick(tick).is_weekly()
    } else {
        Tick(tick).day() == (event.id % 28) + 1
    }
}

/// Next cadence slot strictly after `after_tick`.
pub fn next_cadence_tick(event: &CompiledEvent, after_tick: u64) -> u64 {
    if event.weekly {
        let wd = u64::from(Tick(after_tick).weekday()); // Monday = 0
        let delta = if wd == 0 { 7 } else { 7 - wd };
        after_tick.saturating_add(delta)
    } else {
        let day = (event.id % 28) + 1;
        let mut t = after_tick.saturating_add(1);
        for _ in 0..31 {
            if Tick(t).day() == day {
                return t;
            }
            t = t.saturating_add(1);
        }
        t
    }
}

/// Action produced by one pure eval shard and applied at the commit barrier.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HistoryAction {
    Noop,
    Armed { next_eval_tick: u64 },
    Rescheduled { next_eval_tick: u64 },
    Fired { choice_index: u8 },
    AltFired,
    Archived,
}

/// Pure evaluation of one compiled-history shard kind.
pub fn evaluate(world: &World, event_id: u32, kind: u8, tick: u64, seed: u64) -> HistoryAction {
    let cat = catalog();
    let Some(event) = cat.event(event_id) else {
        return HistoryAction::Noop;
    };
    let Some(cursor) = world.history.cursor(event_id) else {
        return HistoryAction::Noop;
    };
    let mode = mode_profile(world.campaign_mode);
    let window = padded_window(event, mode);
    match kind {
        DUE_GATE | EVAL_SIGNAL_GATE => {
            if cursor.state != HISTORY_DORMANT || !window.contains(tick) {
                return HistoryAction::Noop;
            }
            if !eval_cond(&event.prereqs, world, mode) {
                return HistoryAction::Noop;
            }
            HistoryAction::Armed {
                next_eval_tick: next_cadence_tick(event, tick),
            }
        }
        DUE_ROLL => {
            if cursor.state != HISTORY_ARMED || tick > window.latest {
                return HistoryAction::Noop;
            }
            let p = hazard_for(world, event, mode, tick);
            if roll_fires(seed, tick, event.id, p) {
                HistoryAction::Fired {
                    choice_index: select_choice(event, seed, tick).unwrap_or(0),
                }
            } else {
                HistoryAction::Rescheduled {
                    next_eval_tick: next_cadence_tick(event, tick),
                }
            }
        }
        DUE_CLOSE => match cursor.state {
            HISTORY_ARMED => {
                if event.alt.is_some() {
                    HistoryAction::AltFired
                } else {
                    HistoryAction::Archived
                }
            }
            HISTORY_DORMANT => HistoryAction::Archived,
            _ => HistoryAction::Noop,
        },
        _ => HistoryAction::Noop,
    }
}

/// Enqueue a dormant subscribed event into the runtime dirty queue (sorted unique).
pub fn enqueue_dirty(world: &mut World, event_id: u32) {
    let Some(cursor) = world.history.cursor(event_id) else {
        return;
    };
    if cursor.state != HISTORY_DORMANT {
        return;
    }
    match world.history.dirty.binary_search(&event_id) {
        Ok(_) => {}
        Err(pos) => world.history.dirty.insert(pos, event_id),
    }
}

/// Publish one signal key: wake only its subscribers into the dirty queue.
pub fn publish_signal(world: &mut World, signal_key: u32) {
    let subs: Vec<u32> = catalog().signal_index.subscribers(signal_key).to_vec();
    for id in subs {
        enqueue_dirty(world, id);
    }
}

/// Publish all signals associated with a compiled tag (used after flag/stability effects).
pub fn publish_for_tag(world: &mut World, tag_id: u16) {
    let subs: Vec<u32> = catalog().subscribers_for_tag(tag_id).to_vec();
    for id in subs {
        enqueue_dirty(world, id);
    }
}

fn remove_dirty(world: &mut World, event_id: u32) {
    if let Ok(pos) = world.history.dirty.binary_search(&event_id) {
        world.history.dirty.remove(pos);
    }
}

/// Apply one compiled effect at the commit barrier (settling treasury shortfalls into debt).
pub fn apply_effect(world: &mut World, effect: &Effect) {
    match effect {
        Effect::AddTreasury { country, cents } => {
            if let Some(slot) = tag_slot(world, *country) {
                let c = &mut world.countries;
                if *cents >= 0 {
                    c.treasury[slot] = c.treasury[slot].saturating_add(dzygar_core::Cents(*cents));
                } else {
                    let need = cents.saturating_neg();
                    let have = c.treasury[slot].0.max(0);
                    if have >= need {
                        c.treasury[slot] = dzygar_core::Cents(have - need);
                    } else {
                        c.treasury[slot] = dzygar_core::Cents(0);
                        c.debt[slot] = c.debt[slot].saturating_add(dzygar_core::Cents(need - have));
                    }
                }
                c.dirty.set(slot as u32);
            }
        }
        Effect::ChangeTax {
            country,
            tax,
            delta_bps,
        } => {
            if let Some(slot) = tag_slot(world, *country) {
                let c = &mut world.countries;
                let delta = i32::from(*delta_bps);
                match tax {
                    TaxKind::Corporate => {
                        c.tax_corp[slot] =
                            Bps(c.tax_corp[slot].0.saturating_add(delta).clamp(0, 5_000));
                    }
                    TaxKind::Personal => {
                        c.tax_pop[slot] =
                            Bps(c.tax_pop[slot].0.saturating_add(delta).clamp(0, 5_000));
                    }
                }
                c.dirty.set(slot as u32);
            }
        }
        Effect::AddInfluence {
            from,
            to,
            delta_bps,
        } => {
            if let (Some(fs), Some(ts)) = (tag_slot(world, *from), tag_slot(world, *to)) {
                if fs != ts {
                    let from_raw = fs as u32;
                    let to_raw = ts as u32;
                    if let Some(e) = crate::influence::find_edge(world, from_raw, to_raw) {
                        let next = world.influence.share_bps[e]
                            .0
                            .saturating_add(*delta_bps)
                            .clamp(0, 10_000);
                        world.influence.share_bps[e] = Bps(next);
                        world.influence.dirty.set(e as u32);
                    } else if *delta_bps > 0 {
                        let id = world.edge_slots.alloc::<EdgeKind>();
                        debug_assert_eq!(id.slot(), world.influence.len());
                        world
                            .influence
                            .push(from_raw, to_raw, Bps((*delta_bps).min(10_000)));
                        let slot = id.slot();
                        world.influence.dirty.set(slot as u32);
                        world.rebuild_influence_buckets();
                    }
                    world.countries.dirty.set(fs as u32);
                    world.countries.dirty.set(ts as u32);
                }
            }
        }
        Effect::AddStability { country, delta_bps } => {
            if let Some(slot) = tag_slot(world, *country) {
                let c = &mut world.countries;
                c.stability[slot] = Bps(c.stability[slot]
                    .0
                    .saturating_add(*delta_bps)
                    .clamp(0, 10_000));
                c.dirty.set(slot as u32);
            }
        }
        Effect::AddWarSupport { country, delta_bps } => {
            if let Some(slot) = tag_slot(world, *country) {
                let c = &mut world.countries;
                c.war_support[slot] = Bps(c.war_support[slot]
                    .0
                    .saturating_add(*delta_bps)
                    .clamp(0, 10_000));
                c.dirty.set(slot as u32);
            }
        }
        Effect::SetFlag { country, flag } => {
            if let Some(slot) = tag_slot(world, *country) {
                flag_set(world, slot, *flag);
            }
        }
        Effect::ApplyModifier {
            country,
            modifier,
            days,
        } => {
            if let Some(slot) = tag_slot(world, *country) {
                world.apply_modifier(slot as u32, *modifier, *days);
            }
        }
    }
}

/// Apply a list of compiled effects and publish signals for touched tags.
pub fn apply_effects(world: &mut World, effects: &[Effect]) {
    let mut tags = Vec::new();
    for effect in effects {
        apply_effect(world, effect);
        let tag = effect.primary_country().0;
        if tag != 0 && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    for tag in tags {
        publish_for_tag(world, tag);
    }
}

/// Merge one history patch into the world runtime (single-writer step).
pub fn merge_patch(
    world: &mut World,
    event_id: u32,
    kind: u8,
    action: HistoryAction,
    tick: u64,
) -> bool {
    let cat = catalog();
    let Some(event) = cat.event(event_id) else {
        return false;
    };
    let mut signal = false;
    match action {
        HistoryAction::Noop => {}
        HistoryAction::Armed { next_eval_tick } => {
            if let Some(cursor) = world.history.cursor_mut(event_id) {
                cursor.state = HISTORY_ARMED;
                cursor.armed_tick = tick;
                cursor.next_eval_tick = next_eval_tick;
            }
            world.history.schedule(HistoryDue {
                tick: next_eval_tick,
                event_id,
                kind: DUE_ROLL,
            });
            remove_dirty(world, event_id);
            signal = true;
        }
        HistoryAction::Rescheduled { next_eval_tick } => {
            if let Some(cursor) = world.history.cursor_mut(event_id) {
                cursor.next_eval_tick = next_eval_tick;
            }
            world.history.schedule(HistoryDue {
                tick: next_eval_tick,
                event_id,
                kind: DUE_ROLL,
            });
            remove_dirty(world, event_id);
            signal = true;
        }
        HistoryAction::Fired { choice_index } => {
            let effects = event
                .choices
                .get(choice_index as usize)
                .map(|c| c.effects.clone())
                .unwrap_or_default();
            if let Some(cursor) = world.history.cursor_mut(event_id) {
                cursor.state = HISTORY_FIRED;
                cursor.fired_choice = choice_index.saturating_add(1);
                cursor.resolved_tick = tick;
            }
            remove_dirty(world, event_id);
            apply_effects(world, &effects);
            signal = true;
        }
        HistoryAction::AltFired => {
            let effects = event
                .alt
                .as_ref()
                .map(|a| a.effects.clone())
                .unwrap_or_default();
            if let Some(cursor) = world.history.cursor_mut(event_id) {
                cursor.state = HISTORY_ALT;
                cursor.alt_fired = 1;
                cursor.resolved_tick = tick;
            }
            remove_dirty(world, event_id);
            apply_effects(world, &effects);
            signal = true;
        }
        HistoryAction::Archived => {
            if let Some(cursor) = world.history.cursor_mut(event_id) {
                cursor.state = HISTORY_ARCHIVED;
                cursor.resolved_tick = tick;
            }
            remove_dirty(world, event_id);
        }
    }
    if kind == EVAL_SIGNAL_GATE {
        remove_dirty(world, event_id);
    }
    signal
}

/// Catch up an overdue window row dropped by plan/merge when a world starts after its window:
/// dormant cursors are archived, armed cursors route to the alt fallback if authored.
pub fn catch_up_overdue(world: &mut World, event_id: u32, tick: u64) -> bool {
    let Some(event) = catalog().event(event_id) else {
        return false;
    };
    let state = world
        .history
        .cursor(event_id)
        .map_or(HISTORY_DORMANT, |c| c.state);
    if state == HISTORY_DORMANT {
        if let Some(cursor) = world.history.cursor_mut(event_id) {
            cursor.state = HISTORY_ARCHIVED;
            cursor.resolved_tick = tick;
        }
        remove_dirty(world, event_id);
        return false;
    }
    if state == HISTORY_ARMED {
        if event.alt.is_some() {
            return merge_patch(world, event_id, DUE_CLOSE, HistoryAction::AltFired, tick);
        }
        if let Some(cursor) = world.history.cursor_mut(event_id) {
            cursor.state = HISTORY_ARCHIVED;
            cursor.resolved_tick = tick;
        }
        remove_dirty(world, event_id);
    }
    false
}

/// Fixture/helper: read the default summary loc key for a compiled event.
pub fn event_title(event: &CompiledEvent) -> LocKey {
    event.title
}

/// Fixture/helper: exact `pb`-style average helper used nowhere in sim (keeps integer math
/// visible in provenance tests for danger-free rounding).
pub fn round_half_away(num: i64, den: i64) -> i64 {
    if den <= 0 { 0 } else { div_round(num, den) }
}
