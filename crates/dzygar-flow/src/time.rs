//! Telemetry clock. Wall-clock numbers are telemetry only: they never enter a hash, a save or a
//! decision (contract D8). On wasm32 the clock reports zero — deterministic by construction.

/// Nanoseconds from an arbitrary fixed origin, monotonic within a process.
#[inline]
pub fn now_nanos() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        let origin = ORIGIN.get_or_init(Instant::now);
        origin.elapsed().as_nanos() as u64
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}
