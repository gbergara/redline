//! L3 event responder — deterministic utility choice over due crisis-card options (paper §06).
//!
//! Options are rows in one shared `dzygar_ai::UtilityTable` and are scored with the shared
//! integer dot-product scorer. Ties resolve to the lowest option/action id, and the work is a
//! bounded scan of the table rows (no auction, no time input).

use dzygar_ai::{ActionId, UtilityTable, score};
use dzygar_core::Bps;

/// Score every option of a responder table and return `(option_id, score)`.
pub fn score_options(table: &UtilityTable, features: &[i32]) -> Vec<(u16, Bps)> {
    table
        .actions
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let id = ActionId(i as u16);
            (i as u16, score(table, features, id))
        })
        .collect()
}

/// Choose the highest-utility option id; ties pick the lowest id. `None` when the table is
/// empty.
pub fn choose_option(table: &UtilityTable, features: &[i32]) -> Option<u16> {
    let mut best: Option<(u16, Bps)> = None;
    for (id, score) in score_options(table, features) {
        match best {
            Some((_, best_score)) if score.0 <= best_score.0 => {}
            _ => best = Some((id, score)),
        }
    }
    best.map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> (UtilityTable, u16, u16, u16) {
        let mut t = UtilityTable::new();
        t.push_weight(Bps(10_000)); // feature 0
        t.push_weight(Bps(10_000)); // feature 1
        let a = t.push_action(&[Bps(10_000)], Bps(0)).0;
        let b = t.push_action(&[Bps(10_000)], Bps(5_000)).0;
        let c = t.push_action(&[Bps(10_000)], Bps(0)).0;
        (t, a, b, c)
    }

    #[test]
    fn responder_picks_maximum_and_breaks_ties_by_lowest_id() {
        let (t, a, _b, _c) = table();
        // Base score = 0.4 + 0.3 = 0.7 → 7000; inertia 50% halves b to 3500.
        assert_eq!(choose_option(&t, &[4_000, 3_000]), Some(a));
        assert_eq!(score_options(&t, &[4_000, 3_000])[0], (a, Bps(7_000)));
        // Features [0, 4000]: a = 4000, b = 2000, c = 4000; tie a/c picks a.
        assert_eq!(choose_option(&t, &[0, 4_000]), Some(a));
        // Block a and b so only c is reachable.
        let (mut t2, _a, _b, c) = table();
        t2.actions[0].gates = vec![Bps(0)];
        t2.actions[1].gates = vec![Bps(0)];
        assert_eq!(choose_option(&t2, &[10_000, 10_000]), Some(c));
        assert_eq!(choose_option(&UtilityTable::new(), &[10_000]), None);
    }

    #[test]
    fn budgets_limit_responder_tasks_deterministically() {
        use crate::{AiBudget, AiCabinet, AiTask, TASK_CLASS_RESPONDER};
        let mut cab = AiCabinet::new();
        cab.enqueue(AiTask::new(TASK_CLASS_RESPONDER, 500, 0, 3));
        cab.enqueue(AiTask::new(TASK_CLASS_RESPONDER, 900, 0, 2));
        cab.enqueue(AiTask::new(TASK_CLASS_RESPONDER, 500, 0, 1));
        let tight = AiBudget {
            credits: 1,
            max_cabinet: 1,
            emergency_micros: 4_000,
        };
        let first = cab.run_budgeted(&tight);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].country, 2, "higher urgency first despite id");
        assert_eq!(cab.queued(), 2);
        let rest = cab.run_budgeted(&AiBudget {
            credits: 10,
            max_cabinet: 10,
            emergency_micros: 4_000,
        });
        let ids: Vec<u32> = rest.iter().map(|t| t.country).collect();
        assert_eq!(ids, vec![1, 3], "same urgency/age → lowest country first");
    }
}
