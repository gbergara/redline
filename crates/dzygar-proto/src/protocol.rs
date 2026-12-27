//! Small wire structs shared by the worker bridge and its future TypeScript side. The full
//! request/response envelope lands with the web worker client; these are the stable payloads.

/// One command from a seat, revision-fenced to the tick the UI was showing when it was issued.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEnvelope<A> {
    pub seat: u16,
    pub seq: u32,
    pub tick_guard: u64,
    pub action: A,
}

impl<A> CommandEnvelope<A> {
    pub const fn new(seat: u16, seq: u32, tick_guard: u64, action: A) -> Self {
        Self {
            seat,
            seq,
            tick_guard,
            action,
        }
    }
}

/// What the worker answers once at `init`: identity and build pins of the running world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldHeader {
    pub tick: u64,
    pub rev: u32,
    pub seed: u64,
    pub pack_hash: [u8; 32],
    pub wasm_hash: [u8; 32],
    pub rule_version: u16,
}

/// Compact per-tick summary carried alongside the delta (telemetry stays out of the hash).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickSummary {
    pub tick: u64,
    pub rev: u32,
    pub hash: [u8; 16],
    pub delta_bytes: u32,
    pub signals_published: u32,
}
