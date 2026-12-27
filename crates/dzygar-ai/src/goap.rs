//! GOAP-lite planning over bitmask facts (paper §06 L2 "tiny A* over action preconditions").
//!
//! Deterministic breadth-first search capped at depth 3. Facts are bits in a `u64`; each action
//! has preconditions (`requires`), blocked facts (`forbids`) and effects (`enables`). Actions are
//! tried in slice order, so callers sort actions by id for stable tie-breaking.

/// Hard depth bound for GOAP-lite plans (paper §06: depth ≤ 3).
pub const GOAP_MAX_DEPTH: u32 = 3;
/// Hard ceiling on expanded search states (bounded anytime work).
pub const GOAP_MAX_STATES: usize = 256;

/// One game-agnostic GOAP action over bitmask facts.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GoapAction {
    pub id: u16,
    pub requires: u64,
    pub forbids: u64,
    pub enables: u64,
}

impl GoapAction {
    pub const fn new(id: u16, requires: u64, forbids: u64, enables: u64) -> Self {
        Self {
            id,
            requires,
            forbids,
            enables,
        }
    }

    #[inline]
    pub fn applicable(&self, facts: u64) -> bool {
        facts & self.requires == self.requires && facts & self.forbids == 0
    }
}

/// Find the shortest deterministic action sequence reaching `goal_mask` from `initial`, using at
/// most `max_depth` actions (clamped to [`GOAP_MAX_DEPTH`]).
pub fn plan(
    initial: u64,
    goal_mask: u64,
    actions: &[GoapAction],
    max_depth: u32,
) -> Option<Vec<u16>> {
    let depth_cap = max_depth.min(GOAP_MAX_DEPTH);
    if initial & goal_mask == goal_mask {
        return Some(Vec::new());
    }
    if depth_cap == 0 || actions.is_empty() {
        return None;
    }
    let mut frontier: Vec<(u64, Vec<u16>)> = vec![(initial, Vec::new())];
    let mut seen: Vec<u64> = vec![initial];
    for _depth in 0..depth_cap {
        let mut next: Vec<(u64, Vec<u16>)> = Vec::new();
        for (facts, path) in &frontier {
            for action in actions {
                if seen.len() >= GOAP_MAX_STATES {
                    break;
                }
                if !action.applicable(*facts) {
                    continue;
                }
                let after = *facts | action.enables;
                if seen.contains(&after) {
                    continue;
                }
                let mut new_path = path.clone();
                new_path.push(action.id);
                if after & goal_mask == goal_mask {
                    return Some(new_path);
                }
                seen.push(after);
                next.push((after, new_path));
            }
        }
        if next.is_empty() {
            return None;
        }
        frontier = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_shortest_chain_deterministically() {
        // facts: bit0 depot, bit1 corridor, bit2 goal.
        let actions = [
            GoapAction::new(1, 1, 0, 1 << 1),            // depot -> corridor
            GoapAction::new(2, 1 << 1, 0, 1 << 2),       // corridor -> goal
            GoapAction::new(3, 1 | (1 << 1), 0, 1 << 2), // needs the corridor too
        ];
        let got = plan(1, 1 << 2, &actions, 3).unwrap();
        assert_eq!(got, vec![1, 2]);
        // Sorted action order matters for equal-length alternatives.
        let tied = [
            GoapAction::new(5, 0, 0, 1 << 2),
            GoapAction::new(4, 0, 0, 1 << 2),
        ];
        assert_eq!(plan(0, 1 << 2, &tied, 1), Some(vec![5]));
    }

    #[test]
    fn respects_goal_depth_forbid_and_state_cap() {
        let actions = [GoapAction::new(1, 0, 1, 1 << 1)];
        assert_eq!(plan(1 << 5, 1 << 5, &actions, 3), Some(Vec::new()));
        assert_eq!(plan(0, 1 << 2, &actions, 0), None);
        // Forbidden fact blocks the action.
        assert_eq!(
            plan(1, 1 << 1, &[GoapAction::new(1, 1, 1, 1 << 1)], 3),
            None
        );
        // Depth cap: three chained actions need depth 3; four need depth 4 (unsupported).
        let chain = [
            GoapAction::new(1, 1, 0, 1 << 1),
            GoapAction::new(2, 1 << 1, 0, 1 << 2),
            GoapAction::new(3, 1 << 2, 0, 1 << 3),
        ];
        assert_eq!(plan(1, 1 << 3, &chain, 10), Some(vec![1, 2, 3]));
        assert_eq!(plan(1, 1 << 4, &chain, 10), None);
        // Already-seen states never re-expand.
        let loop_actions = [
            GoapAction::new(1, 0, 0, 0),
            GoapAction::new(2, 0, 0, 0),
            GoapAction::new(3, 0, 0, 0),
        ];
        assert_eq!(plan(0, 1 << 9, &loop_actions, 3), None);
    }
}
