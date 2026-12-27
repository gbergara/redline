//! The tick driver: [`advance_tick`] is the only public way to move a world forward one day.
//!
//! ```text
//! intake commands (sorted, once) → plan due phases → for each phase in order:
//!   plan active shards → eval over an immutable view (seq, or native rayon under `parallel`)
//!   → merge patches in ascending shard order → collect signals
//! → canonical hash → commit (rev++, tick++, game clears dirty state)
//! ```

use crate::command::CommandQueue;
use crate::rule::{PhaseWrites, RuleSet, SimError, TickConfig, TickCtx, TickReport};
use crate::scheduler::Scheduler;
use crate::time::now_nanos;

/// Evaluate one phase over fixed, shard-ordered work and merge patches in the same order.
///
/// The shipped build is sequential. `feature = "parallel"` is native-only and changes the
/// schedule only — never the patches, the merge order or the hash.
pub fn run_phase<R: RuleSet>(
    world: &mut R::World,
    phase: usize,
    cx: &TickCtx,
) -> Result<PhaseWrites, SimError> {
    if phase >= R::PHASES {
        return Err(SimError::PhaseOutOfRange(phase));
    }
    let started = now_nanos();
    let plan = R::plan_phase(world, phase, cx);
    let units = plan.len() as u32;
    // `eval_shard` only sees `&R::World`; the borrow ends before the single-writer merge.
    let patches: Vec<R::Patch> = eval_plan::<R>(world, phase, &plan, cx);
    let outcome = R::merge_phase(world, phase, patches, cx);
    let nanos = now_nanos().saturating_sub(started);
    Ok(PhaseWrites {
        cost: crate::rule::PhaseCost { nanos, units },
        outcome,
    })
}

#[inline]
fn eval_plan<R: RuleSet>(
    world: &R::World,
    phase: usize,
    plan: &[R::Shard],
    cx: &TickCtx,
) -> Vec<R::Patch> {
    #[cfg(all(not(target_arch = "wasm32"), feature = "parallel"))]
    {
        use rayon::prelude::*;
        plan.par_iter()
            .map(|shard| R::eval_shard(world, phase, shard, cx))
            .collect()
    }
    #[cfg(not(all(not(target_arch = "wasm32"), feature = "parallel")))]
    {
        plan.iter()
            .map(|shard| R::eval_shard(world, phase, shard, cx))
            .collect()
    }
}

/// Move a campaign's world forward by exactly one simulated day.
pub fn advance_tick<R: RuleSet>(
    world: &mut R::World,
    sched: &mut Scheduler,
    cmds: &mut CommandQueue<R::Cmd>,
    cfg: &TickConfig,
) -> Result<TickReport, SimError> {
    if R::PHASES > crate::rule::MAX_PHASES {
        return Err(SimError::PhaseOutOfRange(R::PHASES));
    }
    let cx = sched.ctx(cfg);
    let intake = cmds.intake::<R>(world, &cx);

    let mut report = TickReport::empty(cx.tick, cx.rev);
    report.rejected = intake.codes;
    sched.reset_costs();

    let due = sched.plan::<R>();
    for phase in due.iter() {
        let writes = run_phase::<R>(world, phase, &cx)?;
        sched.set_cost(phase, writes.cost);
        report.signals_published = report
            .signals_published
            .saturating_add(writes.outcome.signals);
    }

    let hash = R::canonical_hash(world, &cx);
    sched.commit::<R>(world, &cx, hash);
    report.hash = hash;
    report.phases = *sched.costs();
    report.delta_bytes = 0; // WorldDelta encoding arrives with dzygar-proto/bridge in Phase 0 Week 2.
    Ok(report)
}

/// Convenience: run `n` consecutive ticks, returning the report of the last one.
pub fn advance_ticks<R: RuleSet>(
    world: &mut R::World,
    sched: &mut Scheduler,
    cmds: &mut CommandQueue<R::Cmd>,
    cfg: &TickConfig,
    n: u32,
) -> Result<TickReport, SimError> {
    let mut last = None;
    for _ in 0..n {
        last = Some(advance_tick::<R>(world, sched, cmds, cfg)?);
    }
    last.ok_or(SimError::Unsupported("sim.zeroTicks"))
}
