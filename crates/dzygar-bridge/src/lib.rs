//! Дзиґар bridge: one game-agnostic [`Session`] that owns a world behind the worker protocol.
//!
//! The worker (browser or native test) creates a session, feeds it commands, advances 1..N
//! days per slice, forwards the encoded [`WorldDelta`] to the UI mirror and takes occasional
//! snapshots. Snapshot restore validates the build pins (schema, rule_version, pack_hash,
//! wasm_hash) and refuses a mismatched binary instead of silently continuing (D10).
#![forbid(unsafe_code)]

use dzygar_core::GameProfile;
use dzygar_core::hash::StateHash;
use dzygar_flow::{
    Command, CommandQueue, RuleSet, Scheduler, SimError, TickConfig, TickReport,
    advance_tick_with_delta,
};
use dzygar_proto::{WorldDelta, WorldHeader};
use dzygar_snapshot::{
    SNAPSHOT_SCHEMA, SaveManifest, SnapshotError, SnapshotMeta, decode_bundle, decode_snapshot,
    encode_bundle, encode_snapshot,
};

/// Why a session operation failed. All variants carry language-neutral keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeError {
    Snapshot(SnapshotError),
    Sim(SimError),
}

impl BridgeError {
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Snapshot(e) => e.key(),
            Self::Sim(e) => e.key(),
        }
    }
}

impl core::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Snapshot(e) => e.fmt(f),
            Self::Sim(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<SnapshotError> for BridgeError {
    fn from(e: SnapshotError) -> Self {
        Self::Snapshot(e)
    }
}

impl From<SimError> for BridgeError {
    fn from(e: SimError) -> Self {
        Self::Sim(e)
    }
}

/// Result of one advancing slice: the last tick's report and its delta frame.
#[derive(Clone, Debug)]
pub struct AdvanceOutcome {
    pub report: TickReport,
    /// Encoded [`WorldDelta`] for the last tick of the slice (empty if the game emits none).
    pub delta: Vec<u8>,
    /// Total delta bytes across every tick in the slice (telemetry for the UI/storage budget).
    pub delta_bytes_total: u32,
}

/// Snapshot header metadata that travels with a restored bundle, in addition to the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub manifest: SaveManifest,
    pub raw_bytes: usize,
    pub encoded_bytes: usize,
}

/// Owns `World` for one campaign behind the worker protocol.
pub struct Session<R: RuleSet> {
    world: R::World,
    sched: Scheduler,
    cmds: CommandQueue<R::Cmd>,
    cfg: TickConfig,
    wasm_hash: [u8; 32],
}

impl<R: RuleSet> Session<R> {
    /// Wrap an initialized world. `start_tick` is the first day to simulate (0 = game epoch).
    pub fn new(world: R::World, cfg: TickConfig, wasm_hash: [u8; 32], start_tick: u64) -> Self {
        Self {
            world,
            sched: Scheduler::new(start_tick),
            cmds: CommandQueue::new(),
            cfg,
            wasm_hash,
        }
    }

    #[inline]
    pub fn world(&self) -> &R::World {
        &self.world
    }

    #[inline]
    pub fn tick(&self) -> u64 {
        self.sched.tick()
    }

    #[inline]
    pub fn rev(&self) -> u32 {
        self.sched.rev()
    }

    #[inline]
    pub fn config(&self) -> &TickConfig {
        &self.cfg
    }

    /// Identity + pins the UI receives at `init` / after restore.
    pub fn header(&self) -> WorldHeader {
        WorldHeader {
            tick: self.sched.tick(),
            rev: self.sched.rev(),
            seed: self.cfg.seed,
            pack_hash: self.cfg.pack_hash,
            wasm_hash: self.wasm_hash,
            rule_version: self.cfg.rule_version,
        }
    }

    /// Queue one command for the next tick boundary (applied in `(seat, seq)` order).
    pub fn enqueue(&mut self, cmd: Command<R::Cmd>) {
        self.cmds.push(cmd);
    }

    #[inline]
    pub fn pending_commands(&self) -> usize {
        self.cmds.pending_len()
    }

    /// Advance `ticks` days (1..=8 per worker slice is the UI convention; any count works).
    /// Returns the last tick's report plus one delta frame covering the whole slice:
    /// `rev_before` is the first tick's revision, `rev_after` the revision after the last
    /// tick, and each section's row bitmap is the union of the ticks' dirty rows. A game that
    /// emits non-`WorldDelta` bytes keeps the last tick's frame unchanged.
    pub fn advance(&mut self, ticks: u32) -> Result<AdvanceOutcome, BridgeError> {
        if ticks == 0 {
            return Err(SimError::Unsupported("sim.zeroTicks").into());
        }
        let profile = self.cfg.profile;
        let mut last: Option<TickReport> = None;
        let mut merged: Option<WorldDelta> = None;
        let mut last_frame = Vec::new();
        let mut delta_bytes_total = 0u32;
        for _ in 0..ticks {
            let (report, frame) = advance_tick_with_delta::<R>(
                &mut self.world,
                &mut self.sched,
                &mut self.cmds,
                &self.cfg,
            )?;
            delta_bytes_total = delta_bytes_total.saturating_add(report.delta_bytes);
            if !frame.is_empty() {
                if let Ok(decoded) = WorldDelta::decode(&frame, &profile) {
                    match &mut merged {
                        None => merged = Some(decoded),
                        Some(acc) => {
                            acc.rev_after = decoded.rev_after;
                            acc.tick = decoded.tick;
                            for section in decoded.sections {
                                match acc.sections.iter_mut().find(|s| s.kind == section.kind) {
                                    Some(existing) => existing.rows.union_with(&section.rows),
                                    None => acc.sections.push(section),
                                }
                            }
                        }
                    }
                }
            }
            last = Some(report);
            last_frame = frame;
        }
        let delta = merged.map_or(last_frame, |d| d.encode(&profile));
        Ok(AdvanceOutcome {
            report: last.expect("ticks >= 1"),
            delta,
            delta_bytes_total,
        })
    }

    /// The canonical state hash of the world as it stands after the last committed tick. For a
    /// fresh session (`rev == 0`) this hashes the initial world with the starting tick; after
    /// any advance it equals the `hash` of the last [`TickReport`].
    pub fn state_hash(&self) -> StateHash {
        let (tick, rev) = if self.sched.rev() > 0 {
            (self.sched.tick().saturating_sub(1), self.sched.rev() - 1)
        } else {
            (self.sched.tick(), self.sched.rev())
        };
        let cx = dzygar_flow::TickCtx {
            tick,
            rev,
            seed: self.cfg.seed,
            pack_hash: self.cfg.pack_hash,
            rule_version: self.cfg.rule_version,
            budget: self.cfg.budget,
            calendar: self.cfg.profile.calendar,
        };
        R::canonical_hash(&self.world, &cx)
    }

    /// Encode the world and wrap it in a chunked, hashed save bundle. `zstd_level`: 0 = raw,
    /// negative = codec default (Zstd when compiled in, raw otherwise).
    pub fn snapshot_bundle(&self, zstd_level: i32) -> Result<(Vec<u8>, SaveManifest), BridgeError> {
        let raw = R::encode_snapshot(&self.world);
        let meta = SnapshotMeta {
            save_id: [0u8; 16],
            rule_version: self.cfg.rule_version,
            wasm_hash: self.wasm_hash,
            pack_hash: self.cfg.pack_hash,
            seed: self.cfg.seed,
            tick: self.sched.tick(),
            rev: self.sched.rev(),
            scenario: 0,
            mode: 0,
            created_at: 0,
            updated_at: 0,
            parent_rev: if self.sched.rev() > 0 {
                Some(self.sched.rev() - 1)
            } else {
                None
            },
        };
        let (manifest, chunks) = encode_snapshot(&raw, &meta, zstd_level)?;
        let bundle = encode_bundle(&manifest, &chunks, &self.cfg.profile)?;
        Ok((bundle, manifest))
    }

    /// Validate build pins and restore a session from a bundle made by `snapshot_bundle`.
    /// A newer schema, a different rule_version / pack_hash / wasm_hash or another seed is
    /// refused with a typed error (D10).
    pub fn restore_bundle(
        bytes: &[u8],
        cfg: TickConfig,
        wasm_hash: [u8; 32],
    ) -> Result<Self, BridgeError> {
        let (manifest, chunks) = decode_bundle(bytes, &cfg.profile)?;
        manifest.check_compatible(
            SNAPSHOT_SCHEMA,
            cfg.rule_version,
            &cfg.pack_hash,
            Some(&wasm_hash),
        )?;
        if manifest.seed != cfg.seed {
            return Err(SnapshotError::Mismatch("seed").into());
        }
        let raw = decode_snapshot(&manifest, &chunks)?;
        let world = R::decode_snapshot(&raw)?;
        Ok(Self {
            world,
            sched: Scheduler::from_state(manifest.tick, manifest.rev),
            cmds: CommandQueue::new(),
            cfg,
            wasm_hash,
        })
    }

    /// Decode the delta frame attached to an [`AdvanceOutcome`] (for the UI mirror and tests).
    pub fn decode_delta(
        outcome: &AdvanceOutcome,
        profile: &GameProfile,
    ) -> Result<WorldDelta, dzygar_proto::DeltaError> {
        WorldDelta::decode(&outcome.delta, profile)
    }
}
