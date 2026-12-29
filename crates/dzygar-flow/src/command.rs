//! Revision-fenced command intake (contract D6): commands are validated, stamped, sorted by
//! `(seat, seq)` and applied once at the tick boundary. Nothing else mutates state from outside
//! a phase.

use crate::rule::{RejectCode, RuleSet, TickCtx};

/// One player/AI action travelling to the worker. `tick_guard` must equal the tick being advanced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command<A> {
    pub seat: u16,
    pub seq: u32,
    pub tick_guard: u64,
    pub action: A,
}

impl<A> Command<A> {
    pub const fn new(seat: u16, seq: u32, tick_guard: u64, action: A) -> Self {
        Self {
            seat,
            seq,
            tick_guard,
            action,
        }
    }
}

/// Summary of one intake pass.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct IntakeReport {
    pub applied: u32,
    pub rejected: u32,
    pub codes: [RejectCode; 4],
}

impl IntakeReport {
    fn reject(&mut self, code: RejectCode) {
        self.rejected = self.rejected.saturating_add(1);
        if let Some(slot) = self.codes.iter_mut().find(|c| **c == RejectCode::None) {
            *slot = code;
        }
    }
}

/// Buffered command queue. `seen` keeps every `(seat, seq)` already accepted, sorted, so shuffled
/// arrival order and duplicate deliveries produce the same state.
#[derive(Clone, Debug)]
pub struct CommandQueue<A> {
    pending: Vec<Command<A>>,
    seen: Vec<(u16, u32)>,
}

impl<A> Default for CommandQueue<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A> CommandQueue<A> {
    pub const fn new() -> Self {
        Self {
            pending: Vec::new(),
            seen: Vec::new(),
        }
    }

    pub fn push(&mut self, cmd: Command<A>) {
        self.pending.push(cmd);
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    fn is_seen(&self, key: (u16, u32)) -> bool {
        self.seen.binary_search(&key).is_ok()
    }

    fn mark_seen(&mut self, key: (u16, u32)) {
        if let Err(pos) = self.seen.binary_search(&key) {
            self.seen.insert(pos, key);
        }
    }

    /// Sort, validate and apply every pending command in `(seat, seq)` order.
    pub fn intake<R: RuleSet<Cmd = A>>(
        &mut self,
        world: &mut R::World,
        cx: &TickCtx,
    ) -> IntakeReport {
        let mut batch = core::mem::take(&mut self.pending);
        // Stable sort: identical (seat, seq) pairs stay in arrival order; only the first applies.
        batch.sort_by_key(|c| (c.seat, c.seq));
        let mut report = IntakeReport::default();
        let mut last_key: Option<(u16, u32)> = None;

        for cmd in &batch {
            let key = (cmd.seat, cmd.seq);
            if cmd.tick_guard != cx.tick {
                report.reject(RejectCode::StaleGuard);
                continue;
            }
            if last_key == Some(key) || self.is_seen(key) {
                report.reject(RejectCode::DuplicateSeq);
                continue;
            }
            last_key = Some(key);
            self.mark_seen(key);
            match R::apply_command(world, cmd, cx) {
                Ok(()) => report.applied = report.applied.saturating_add(1),
                Err(code) => report.reject(code),
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cadence::Cadence;
    use crate::rule::{MergeOutcome, TickConfig, TickReport};
    use crate::scheduler::Scheduler;
    use dzygar_world::CanonicalState;

    #[derive(Default, Clone)]
    struct TinyWorld {
        counter: i64,
    }
    impl CanonicalState for TinyWorld {
        fn write_canonical(&self, w: &mut dzygar_core::hash::CanonicalHasher) {
            w.write_i64(self.counter);
        }
    }
    struct TinyRules;
    impl RuleSet for TinyRules {
        type World = TinyWorld;
        type Shard = u32;
        type Patch = i64;
        type Cmd = i64;
        const PHASES: usize = 1;
        fn phase_key(_: usize) -> &'static str {
            "phase.tiny"
        }
        fn phase_cadence(_: usize) -> Cadence {
            Cadence::D
        }
        fn plan_phase(_: &TinyWorld, _: usize, _: &TickCtx) -> Vec<u32> {
            Vec::new()
        }
        fn eval_shard(_: &TinyWorld, _: usize, _: &u32, _: &TickCtx) -> i64 {
            0
        }
        fn merge_phase(_: &mut TinyWorld, _: usize, _: Vec<i64>, _: &TickCtx) -> MergeOutcome {
            MergeOutcome::default()
        }
        fn apply_command(
            w: &mut TinyWorld,
            cmd: &Command<i64>,
            _: &TickCtx,
        ) -> Result<(), RejectCode> {
            if cmd.action < 0 {
                return Err(RejectCode::OutOfRange);
            }
            w.counter = w.counter.saturating_add(cmd.action);
            Ok(())
        }
    }

    fn cx(tick: u64) -> TickCtx {
        let cfg = TickConfig::new(1, 1);
        TickCtx {
            tick,
            rev: 0,
            seed: cfg.seed,
            pack_hash: cfg.pack_hash,
            rule_version: cfg.rule_version,
            budget: cfg.budget,
            calendar: cfg.profile.calendar,
        }
    }

    #[test]
    fn shuffled_arrival_produces_identical_world() {
        let mk = |order: &[u32]| {
            let mut world = TinyWorld::default();
            let mut q = CommandQueue::new();
            let mut all = vec![
                Command::new(0, 2, 5, 20),
                Command::new(0, 1, 5, 10),
                Command::new(1, 1, 5, 5),
                Command::new(1, 3, 5, 1),
                Command::new(0, 4, 5, 7),
            ];
            for &i in order {
                let idx = (i as usize) % all.len();
                let cmd = all.swap_remove(idx.min(all.len() - 1));
                q.push(cmd);
            }
            let report = q.intake::<TinyRules>(&mut world, &cx(5));
            (world.counter, report)
        };
        let base = mk(&[0, 1, 2, 3, 4]);
        assert_eq!(base.0, 20 + 10 + 5 + 1 + 7);
        for order in [[4, 3, 2, 1, 0], [2, 0, 4, 1, 3], [1, 1, 1, 1, 1]] {
            let got = mk(&order);
            assert_eq!(got.0, base.0, "order {order:?}");
            assert_eq!(got.1.applied, base.1.applied);
        }
    }

    #[test]
    fn duplicates_and_stale_guards_are_rejected() {
        let mut world = TinyWorld::default();
        let mut q = CommandQueue::new();
        q.push(Command::new(0, 1, 5, 10));
        q.push(Command::new(0, 1, 5, 10)); // duplicate seq
        q.push(Command::new(0, 2, 4, 99)); // stale guard: tick 4 != 5
        q.push(Command::new(0, 3, 5, -1)); // invalid action
        let report = q.intake::<TinyRules>(&mut world, &cx(5));
        assert_eq!(world.counter, 10);
        assert_eq!(report.applied, 1);
        assert_eq!(report.rejected, 3);
        assert!(report.codes.contains(&RejectCode::DuplicateSeq));
        assert!(report.codes.contains(&RejectCode::StaleGuard));
        assert!(report.codes.contains(&RejectCode::OutOfRange));

        // Re-delivering an already applied (seat, seq) in a later intake is a no-op.
        q.push(Command::new(0, 1, 5, 10));
        let again = q.intake::<TinyRules>(&mut world, &cx(5));
        assert_eq!(world.counter, 10);
        assert_eq!(again.rejected, 1);
        assert_eq!(again.codes[0], RejectCode::DuplicateSeq);
    }

    #[test]
    fn command_ordering_reaches_driver_same_hash() {
        // Two arrival orders through the real driver must yield one canonical hash.
        let run = |reverse: bool| {
            let mut world = TinyWorld::default();
            let mut sched = Scheduler::new(0);
            let mut q = CommandQueue::new();
            let cmds = [
                Command::new(1, 2, 0, 3),
                Command::new(0, 2, 0, 2),
                Command::new(1, 1, 0, 1),
                Command::new(0, 1, 0, 5),
            ];
            if reverse {
                for c in cmds.iter().rev() {
                    q.push(c.clone());
                }
            } else {
                for c in &cmds {
                    q.push(c.clone());
                }
            }
            let cfg = TickConfig::new(7, 1);
            let r: TickReport =
                crate::advance_tick::<TinyRules>(&mut world, &mut sched, &mut q, &cfg).unwrap();
            (world.counter, r.hash)
        };
        assert_eq!(run(false), run(true));
        assert_eq!(run(false).0, 11);
    }
}
