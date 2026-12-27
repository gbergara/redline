//! Redline's AI layer on top of `dzygar-ai` (paper §06).
//!
//! Phase 0 scaffold: the deterministic work budget and the priority queue that phase 05 will
//! drive. L2 front commanders ([`front`]) and L3 event responders ([`responder`]) are bounded,
//! deterministic pure functions over integer bps facts. When the credit quota is spent,
//! remaining tasks stay queued in the same order for the next tick — wall clock is only an
//! emergency fuse, never a scheduling input.
#![forbid(unsafe_code)]
#![deny(clippy::disallowed_types)]

pub mod front;
pub mod planner;
pub mod responder;

use std::collections::BinaryHeap;

/// Task class for L1 cabinet calls (routine priority queue).
pub const TASK_CLASS_CABINET: u8 = 1;
/// Task class for L2 operational front commander calls.
pub const TASK_CLASS_FRONT: u8 = 2;
/// Task class for L3 event responder calls (crisis response runs first).
pub const TASK_CLASS_RESPONDER: u8 = 3;
/// Hard cap on front orders the L2 commander issues per weekly pass (paper §06: 96 segments).
pub const MAX_FRONT_ORDERS_PER_WEEK: usize = 96;
/// Front commands funded per work credit (weekly sweep share; authored AI.BUDGET).
pub const FRONT_CALLS_PER_CREDIT: u32 = 7;
/// Event-responder evaluations funded per work credit (authored AI.BUDGET).
pub const RESPONDER_CALLS_PER_CREDIT: u32 = 16;
/// Hard per-tick cap on L3 responder calls (authored AI.BUDGET).
pub const MAX_RESPONDER_CALLS_PER_TICK: u32 = 512;

/// Deterministic work credits for one tick (1 credit ≈ one cabinet / front / responder call).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiBudget {
    pub credits: u32,
    /// Per-tick cabinet cap, e.g. `ceil(193 / 28) = 7` on ordinary days.
    pub max_cabinet: u16,
    /// Wall-clock emergency fuse in microseconds; firing it is a monitored incident.
    pub emergency_micros: u32,
}

impl AiBudget {
    /// Default budget sized for `nations`: about `nations / 28` cabinet calls per day, two
    /// credits each for the L1 ministers, and the paper's 4 ms hard-cap fuse.
    pub const fn for_world(nations: u32) -> Self {
        let cabinet = (nations.saturating_add(27)) / 28;
        let max_cabinet = if cabinet > u16::MAX as u32 {
            u16::MAX
        } else {
            cabinet as u16
        };
        Self {
            credits: max_cabinet as u32 * 2,
            max_cabinet,
            emergency_micros: 4_000,
        }
    }

    /// Deterministic weekly L2 front-commander call quota funded by this budget.
    pub const fn front_quota(&self) -> u32 {
        let q = self.credits.saturating_mul(FRONT_CALLS_PER_CREDIT);
        if q > MAX_FRONT_ORDERS_PER_WEEK as u32 {
            MAX_FRONT_ORDERS_PER_WEEK as u32
        } else {
            q
        }
    }

    /// Deterministic L3 responder evaluation quota funded by this budget.
    pub const fn responder_quota(&self) -> u32 {
        let q = self.credits.saturating_mul(RESPONDER_CALLS_PER_CREDIT);
        if q > MAX_RESPONDER_CALLS_PER_TICK {
            MAX_RESPONDER_CALLS_PER_TICK
        } else {
            q
        }
    }
}

/// Grand-strategy posture chosen by L0 (paper §06).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Posture {
    Survive = 0,
    Retrench = 1,
    Hedge = 2,
    Build = 3,
    Assert = 4,
    Expand = 5,
}

/// One queued AI task. Priority = (class, urgency, age), then lowest `country` id wins ties so
/// every nation eventually runs under a tight budget.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiTask {
    /// Task class (higher runs first; e.g. crisis response above routine cabinet work).
    pub class: u8,
    /// Urgency in bps-like units (higher first).
    pub urgency: u16,
    /// Ticks waited in the queue (higher = older first).
    pub age: u16,
    pub country: u32,
}

impl AiTask {
    pub const fn new(class: u8, urgency: u16, age: u16, country: u32) -> Self {
        Self {
            class,
            urgency,
            age,
            country,
        }
    }
}

impl Ord for AiTask {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.class
            .cmp(&other.class)
            .then_with(|| self.urgency.cmp(&other.urgency))
            .then_with(|| self.age.cmp(&other.age))
            // Reverse country order: in a max-heap the lowest id is popped first.
            .then_with(|| other.country.cmp(&self.country))
    }
}

impl PartialOrd for AiTask {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Priority queue + round-robin cursor for minor powers. Allocation-free run loop: `run` returns
/// the tasks it processed this tick; unprocessed tasks stay in the heap untouched.
#[derive(Clone, Debug, Default)]
pub struct AiCabinet {
    priority: BinaryHeap<AiTask>,
    /// Round-robin position used by later cabinets when the priority heap is empty.
    pub rr_cursor: u32,
}

impl AiCabinet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&mut self, task: AiTask) {
        self.priority.push(task);
    }

    pub fn queued(&self) -> usize {
        self.priority.len()
    }

    /// Pop and return up to `min(credits, max_cabinet)` tasks in priority order. Deterministic:
    /// same heap and budget always produce the same processed list.
    pub fn run_budgeted(&mut self, budget: &AiBudget) -> Vec<AiTask> {
        let mut quota = budget.credits.min(u32::from(budget.max_cabinet)) as usize;
        let mut processed = Vec::with_capacity(quota);
        while quota > 0 {
            let Some(task) = self.priority.pop() else {
                break;
            };
            processed.push(task);
            quota -= 1;
        }
        processed
    }
}

/// Thin wrapper over the shared scorer for Redline's utility tables (L0 policy beam, L1
/// ministers, L3 event responders). Keeps the game's cabinet on the `dzygar-ai` toolkit.
#[inline]
pub fn score_action(
    table: &dzygar_ai::UtilityTable,
    features: &[i32],
    action: dzygar_ai::ActionId,
) -> dzygar_core::Bps {
    dzygar_ai::score(table, features, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_for_193_nations_matches_the_paper_stagger() {
        let b = AiBudget::for_world(193);
        assert_eq!(b.max_cabinet, 7); // ceil(193 / 28)
        assert_eq!(b.credits, 14);
        assert_eq!(b.emergency_micros, 4_000);
        assert_eq!(AiBudget::for_world(0).max_cabinet, 0);
        assert_eq!(AiBudget::for_world(28).max_cabinet, 1);
        assert_eq!(AiBudget::for_world(29).max_cabinet, 2);
    }

    #[test]
    fn queue_orders_by_class_urgency_age_then_lowest_country() {
        let mut cab = AiCabinet::new();
        cab.enqueue(AiTask::new(1, 500, 10, 7));
        cab.enqueue(AiTask::new(2, 100, 0, 9)); // highest class
        cab.enqueue(AiTask::new(1, 900, 0, 3)); // higher urgency
        cab.enqueue(AiTask::new(1, 900, 0, 1)); // same as above, lower country first
        cab.enqueue(AiTask::new(1, 900, 5, 2)); // oldest
        let budget = AiBudget {
            credits: 100,
            max_cabinet: 100,
            emergency_micros: 4_000,
        };
        let got = cab.run_budgeted(&budget);
        let order: Vec<(u8, u16, u16, u32)> = got
            .iter()
            .map(|t| (t.class, t.urgency, t.age, t.country))
            .collect();
        assert_eq!(
            order,
            vec![
                (2, 100, 0, 9),
                (1, 900, 5, 2),
                (1, 900, 0, 1),
                (1, 900, 0, 3),
                (1, 500, 10, 7),
            ]
        );
        assert_eq!(cab.queued(), 0);
    }

    #[test]
    fn spent_quota_leaves_rest_queued_in_order_for_next_tick() {
        let mut cab = AiCabinet::new();
        for country in 0..10u32 {
            cab.enqueue(AiTask::new(1, 100, 0, country));
        }
        let budget = AiBudget::for_world(193); // max_cabinet 7
        let first = cab.run_budgeted(&budget);
        assert_eq!(first.len(), 7);
        let ids: Vec<u32> = first.iter().map(|t| t.country).collect();
        assert_eq!(ids, vec![0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(cab.queued(), 3);

        // A second tick processes the remainder; nothing was lost or reordered.
        let second = cab.run_budgeted(&budget);
        let ids: Vec<u32> = second.iter().map(|t| t.country).collect();
        assert_eq!(ids, vec![7, 8, 9]);
        assert!(cab.run_budgeted(&budget).is_empty());
    }

    #[test]
    fn credits_cap_applies_when_below_max_cabinet() {
        let mut cab = AiCabinet::new();
        for c in 0..5u32 {
            cab.enqueue(AiTask::new(1, 0, 0, c));
        }
        let tight = AiBudget {
            credits: 2,
            max_cabinet: 7,
            emergency_micros: 4_000,
        };
        assert_eq!(cab.run_budgeted(&tight).len(), 2);
        assert_eq!(cab.queued(), 3);
    }

    #[test]
    fn cabinet_scores_actions_through_the_dzygar_ai_toolkit() {
        let mut table = dzygar_ai::UtilityTable::new();
        table.push_weight(dzygar_core::Bps(10_000));
        let build = table.push_action(&[dzygar_core::Bps(10_000)], dzygar_core::Bps(0));
        let hesitate = table.push_action(&[dzygar_core::Bps(10_000)], dzygar_core::Bps(5_000));
        assert_eq!(
            score_action(&table, &[8_000], build),
            dzygar_core::Bps(8_000)
        );
        assert_eq!(
            score_action(&table, &[8_000], hesitate),
            dzygar_core::Bps(4_000)
        );
    }

    #[test]
    fn budgets_fund_bounded_front_and_responder_quotas() {
        let s = AiBudget::for_world(193);
        assert_eq!(s.front_quota(), 96);
        assert_eq!(s.responder_quota(), 224);
        let small = AiBudget::for_world(12);
        assert_eq!(small.front_quota(), 14);
        assert_eq!(small.responder_quota(), 32);
        let huge = AiBudget::for_world(100_000);
        assert_eq!(huge.front_quota(), 96);
        assert_eq!(huge.responder_quota(), 512);
        assert_eq!(AiBudget::for_world(0).front_quota(), 0);
        assert_eq!(AiBudget::for_world(0).responder_quota(), 0);
    }

    #[test]
    fn postures_have_the_paper_order() {
        let all = [
            Posture::Survive,
            Posture::Retrench,
            Posture::Hedge,
            Posture::Build,
            Posture::Assert,
            Posture::Expand,
        ];
        for (i, p) in all.iter().enumerate() {
            assert_eq!(*p as u8, i as u8);
        }
    }
}
