//! The game-facing contract: [`RuleSet`] plus the tick context, report and diagnostic codes.

use dzygar_core::hash::{CanonicalHasher, StateHash};
use dzygar_core::{Calendar, DZYGAR_DEMO_PROFILE, GameProfile};
use dzygar_world::CanonicalState;

use crate::cadence::Cadence;

/// Hard cap for one tick's phase list (the paper's eight phases fit with room to spare).
pub const MAX_PHASES: usize = 8;

/// Per-tick wall-clock guard. Telemetry/fuse only: never hashed, never part of a decision.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TickBudget {
    /// 0 = unlimited. Emergency wall-clock fuse in microseconds.
    pub max_micros: u32,
}

impl TickBudget {
    pub const fn unlimited() -> Self {
        Self { max_micros: 0 }
    }

    pub const fn micros(micros: u32) -> Self {
        Self { max_micros: micros }
    }
}

/// Immutable per-tick inputs. Owns the hashes (cheap copies) instead of borrowing a pack set, so
/// the kernel has no lifetime parameter and works identically on wasm32 and native.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickCtx {
    /// Days since the game calendar epoch.
    pub tick: u64,
    /// World revision before this tick commits.
    pub rev: u32,
    /// Run seed, immutable for the campaign's life.
    pub seed: u64,
    /// Content pack hash, pinned in the save manifest.
    pub pack_hash: [u8; 32],
    /// Gameplay-rule semantics version.
    pub rule_version: u16,
    /// Wall-clock guard, telemetry only.
    pub budget: TickBudget,
    /// Game-supplied calendar for civil-date and cadence helpers.
    pub calendar: Calendar,
}

impl TickCtx {
    #[inline]
    pub fn day(&self) -> dzygar_core::Tick {
        dzygar_core::Tick(self.tick)
    }
}

/// Inputs a game hands the driver once per campaign / bench run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickConfig {
    pub seed: u64,
    pub pack_hash: [u8; 32],
    pub rule_version: u16,
    pub budget: TickBudget,
    /// Game-supplied engine profile: calendar epoch, markers and hash labels.
    pub profile: GameProfile,
}

impl TickConfig {
    pub const fn new(seed: u64, rule_version: u16) -> Self {
        Self {
            seed,
            pack_hash: [0u8; 32],
            rule_version,
            budget: TickBudget::unlimited(),
            profile: DZYGAR_DEMO_PROFILE,
        }
    }

    pub const fn with_pack_hash(mut self, pack_hash: [u8; 32]) -> Self {
        self.pack_hash = pack_hash;
        self
    }

    pub const fn with_profile(mut self, profile: GameProfile) -> Self {
        self.profile = profile;
        self
    }
}

/// Language-neutral diagnostic key. Formatted into a sentence only at the UI boundary (§05).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum RejectCode {
    #[default]
    None,
    StaleGuard,
    DuplicateSeq,
    Unsupported,
    InvalidTarget,
    OutOfRange,
    InsufficientPp,
    CooldownActive,
    SlotsFull,
    PoolExhausted,
    GateClosed,
    UnknownPolicy,
    AlreadyActive,
}

impl RejectCode {
    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "",
            Self::StaleGuard => "reject.staleGuard",
            Self::DuplicateSeq => "reject.duplicateSeq",
            Self::Unsupported => "reject.unsupported",
            Self::InvalidTarget => "reject.invalidTarget",
            Self::OutOfRange => "reject.outOfRange",
            Self::InsufficientPp => "reject.insufficientPp",
            Self::CooldownActive => "reject.cooldownActive",
            Self::SlotsFull => "reject.slotsFull",
            Self::PoolExhausted => "reject.poolExhausted",
            Self::GateClosed => "reject.gateClosed",
            Self::UnknownPolicy => "reject.unknownPolicy",
            Self::AlreadyActive => "reject.alreadyActive",
        }
    }
}

/// Telemetry for one phase on one tick (nanoseconds + work units). Never hashed.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PhaseCost {
    pub nanos: u64,
    /// Number of shards evaluated (or due rows drained).
    pub units: u32,
}

/// What a phase reports back after its merge step.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeOutcome {
    /// Signals published to subscribers (event/AI/projection hooks) after the barrier.
    pub signals: u32,
}

/// Output of [`run_phase`](crate::run_phase).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhaseWrites {
    pub cost: PhaseCost,
    pub outcome: MergeOutcome,
}

/// What the worker receives as its TickReport message. Telemetry fields are excluded from `hash`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickReport {
    pub tick: u64,
    pub rev: u32,
    pub phases: [PhaseCost; MAX_PHASES],
    /// Canonical state hash after the phases ran, before commit increments rev.
    pub hash: StateHash,
    pub delta_bytes: u32,
    pub rejected: [RejectCode; 4],
    pub signals_published: u32,
}

impl TickReport {
    pub(crate) fn empty(tick: u64, rev: u32) -> Self {
        Self {
            tick,
            rev,
            phases: [PhaseCost::default(); MAX_PHASES],
            hash: [0u8; 16],
            delta_bytes: 0,
            rejected: [RejectCode::None; 4],
            signals_published: 0,
        }
    }
}

/// Simulation-level failure. Codes are language-neutral keys.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SimError {
    /// The game declared more than [`MAX_PHASES`] phases or asked for an invalid index.
    PhaseOutOfRange(usize),
    /// The game runtime asked for a rule that is not available in this build.
    Unsupported(&'static str),
}

impl SimError {
    pub const fn key(self) -> &'static str {
        match self {
            Self::PhaseOutOfRange(_) => "sim.phaseOutOfRange",
            Self::Unsupported(k) => k,
        }
    }
}

impl core::fmt::Display for SimError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.key())
    }
}

impl std::error::Error for SimError {}

/// The one interface a game implements to run on Dzygar.
///
/// `plan_phase` returns only active / dirty / due shards in ascending shard order (for example
/// ascending entity slot). `eval_shard` sees an immutable world. `merge_phase` receives the
/// patches in that same order and is the only writer.
pub trait RuleSet {
    type World: CanonicalState + Sync;
    type Shard: Send + Sync;
    type Patch: Send;
    type Cmd: Send + Sync;

    /// Number of phases, `<= MAX_PHASES`. Execution order is always `0..PHASES`.
    const PHASES: usize;

    /// Stable language-neutral key for telemetry and diagnostics, e.g. `"phase.economy"`.
    fn phase_key(phase: usize) -> &'static str;

    /// Cadence tiers that wake this phase.
    fn phase_cadence(phase: usize) -> Cadence;

    /// Active / due shards for this tick, ascending. Never a whole-world scan.
    fn plan_phase(world: &Self::World, phase: usize, cx: &TickCtx) -> Vec<Self::Shard>;

    /// Evaluate one shard against the immutable world. Pure: no mutation, no globals.
    fn eval_shard(
        world: &Self::World,
        phase: usize,
        shard: &Self::Shard,
        cx: &TickCtx,
    ) -> Self::Patch;

    /// Single-writer merge, in the same ascending order as the plan. Returns published signals.
    fn merge_phase(
        world: &mut Self::World,
        phase: usize,
        patches: Vec<Self::Patch>,
        cx: &TickCtx,
    ) -> MergeOutcome;

    /// Validate and apply one ordered command at the tick boundary (contract D6).
    fn apply_command(
        _world: &mut Self::World,
        _cmd: &crate::command::Command<Self::Cmd>,
        _cx: &TickCtx,
    ) -> Result<(), RejectCode> {
        Err(RejectCode::Unsupported)
    }

    /// Commit-boundary hook: clear dirty bitsets, rotate wheels (paper §04).
    fn on_commit(_world: &mut Self::World, _cx: &TickCtx) {}

    /// Append the binary delta frame for the tick that is finishing. Called after every due
    /// phase merged and before `on_commit` clears dirty sets; the default emits nothing.
    fn encode_delta(_world: &Self::World, _cx: &TickCtx, _out: &mut Vec<u8>) {}

    /// Lossless snapshot bytes of the world (used by saves and snapshot/restore tests).
    fn encode_snapshot(_world: &Self::World) -> Vec<u8> {
        Vec::new()
    }

    /// Rebuild a world from [`encode_snapshot`](Self::encode_snapshot) bytes.
    fn decode_snapshot(_bytes: &[u8]) -> Result<Self::World, SimError> {
        Err(SimError::Unsupported("sim.snapshot"))
    }

    /// Canonical hash = xxh3-128 over LE column bytes + tick + rev + pack_hash + rule_version (D7).
    fn canonical_hash(world: &Self::World, cx: &TickCtx) -> StateHash {
        let mut h = CanonicalHasher::new();
        world.write_canonical(&mut h);
        h.write_u64(cx.tick);
        h.write_u32(cx.rev);
        h.write_bytes(&cx.pack_hash);
        h.write_u16(cx.rule_version);
        h.finish()
    }
}
