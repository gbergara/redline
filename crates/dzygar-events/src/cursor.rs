//! Runtime record per live `(event, country)` pair and the inverted signal index.
//!
//! Dormant cards live in the static pack; only armed/pending/resolved rows exist in hot memory.
//! `SignalIndex` is a sorted-key table (binary search, no HashMap) built once at load time.

/// Lifecycle of one event cursor.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EvState {
    Dormant,
    Armed,
    PendingDecision,
    Resolved,
    Suppressed,
    Archived,
}

/// One live event instance. 24 bytes, matches the paper's due-row memory budget.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EventCursor {
    pub state: EvState,
    /// Tick the gate last passed (the window opens the pressure clock).
    pub armed_tick: u32,
    /// Next weekly / monthly evaluation slot.
    pub next_eval_tick: u32,
    /// Player choice deadline → auto-resolve by cabinet weights.
    pub deadline_tick: Option<u32>,
    pub alt_fired: bool,
}

impl EventCursor {
    pub const fn dormant() -> Self {
        Self {
            state: EvState::Dormant,
            armed_tick: 0,
            next_eval_tick: 0,
            deadline_tick: None,
            alt_fired: false,
        }
    }

    pub const fn arm(tick: u32, next_eval_tick: u32) -> Self {
        Self {
            state: EvState::Armed,
            armed_tick: tick,
            next_eval_tick,
            deadline_tick: None,
            alt_fired: false,
        }
    }

    /// True when the cursor is live (armed or waiting on a player decision).
    #[inline]
    pub const fn is_live(&self) -> bool {
        matches!(self.state, EvState::Armed | EvState::PendingDecision)
    }
}

/// Inverted index: signal key → ascending event ids subscribed to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignalIndex {
    entries: Vec<(u32, Vec<u32>)>,
}

impl SignalIndex {
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Subscribe `event_id` to `signal`. Duplicate subscriptions are ignored; the list stays
    /// ascending so the runtime wakes events in a deterministic order.
    pub fn subscribe(&mut self, signal: u32, event_id: u32) {
        match self.entries.binary_search_by_key(&signal, |(k, _)| *k) {
            Ok(pos) => {
                let list = &mut self.entries[pos].1;
                match list.binary_search(&event_id) {
                    Ok(_) => {}
                    Err(at) => list.insert(at, event_id),
                }
            }
            Err(pos) => {
                self.entries.insert(pos, (signal, vec![event_id]));
            }
        }
    }

    /// Subscribers for `signal` in ascending event-id order (empty slice if none).
    pub fn subscribers(&self, signal: u32) -> &[u32] {
        match self.entries.binary_search_by_key(&signal, |(k, _)| *k) {
            Ok(pos) => &self.entries[pos].1,
            Err(_) => &[],
        }
    }

    pub fn signal_count(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_lifecycle_predicates() {
        let d = EventCursor::dormant();
        assert!(!d.is_live());
        let a = EventCursor::arm(10, 17);
        assert!(a.is_live());
        assert_eq!(a.state, EvState::Armed);
        let p = EventCursor {
            state: EvState::PendingDecision,
            deadline_tick: Some(25),
            ..a
        };
        assert!(p.is_live());
        for s in [EvState::Resolved, EvState::Suppressed, EvState::Archived] {
            assert!(!EventCursor { state: s, ..a }.is_live());
        }
    }

    #[test]
    fn signal_index_keeps_sorted_unique_subscribers() {
        let mut idx = SignalIndex::new();
        idx.subscribe(9, 5);
        idx.subscribe(3, 7);
        idx.subscribe(9, 2);
        idx.subscribe(9, 5); // duplicate
        idx.subscribe(9, 8);
        assert_eq!(idx.signal_count(), 2);
        assert_eq!(idx.subscribers(9), &[2, 5, 8]);
        assert_eq!(idx.subscribers(3), &[7]);
        assert!(idx.subscribers(4).is_empty());

        // Iterating every event of every signal visits events in ascending order per signal.
        let mut all = Vec::new();
        for (_, list) in &idx.entries {
            assert!(list.windows(2).all(|w| w[0] < w[1]));
            all.extend_from_slice(list);
        }
        assert_eq!(all.len(), 4);
    }
}
