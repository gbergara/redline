// Module Web Worker for the Phase 0 WASM smoke test.
// Loads the wasm-pack --target web package emitted into web/src/pkg and exercises the same
// entry points the native bench and `SoloSession` tests use.
import init, {
  replay_hash,
  replay_hash_ticks,
  rules_version,
  phase_count,
  SoloSession,
} from '../src/pkg/redline_wasm.js';

self.onmessage = async (event) => {
  try {
    await init();
    const { seed } = event.data;
    const seedBig = BigInt(seed);

    const replay10y = replay_hash(seedBig, 10);
    const replay365 = replay_hash_ticks(seedBig, 0n, 365);

    const session = new SoloSession(seedBig);
    let last = '';
    for (let i = 0; i < 365; i += 1) last = session.advance(1);
    const soloHash = session.hash();
    const snapshot = session.snapshot();
    const restored = SoloSession.restore(snapshot);
    const restoredHashBefore = restored.hash();

    // Continue both the original and the restored session: hashes must match day by day.
    let continuedEqual = true;
    for (let slice = 0; slice < 3; slice += 1) {
      for (let i = 0; i < 10; i += 1) {
        const a = session.advance(1);
        const b = restored.advance(1);
        if (a !== b) continuedEqual = false;
      }
    }
    const delta = session.delta();

    // Snapshot pin validation: a truncated bundle must be rejected, not panic.
    let corruptRejected = false;
    try {
      SoloSession.restore(snapshot.slice(0, 17));
    } catch {
      corruptRejected = true;
    }

    self.postMessage({
      ok: true,
      rulesVersion: rules_version(),
      phaseCount: phase_count(),
      replay10y,
      replay365,
      solo365: last,
      soloHash,
      restoredHashBefore,
      continuedEqual,
      continuedHash: session.hash(),
      snapshotBytes: snapshot.length,
      deltaBytes: session.delta_bytes(),
      deltaLen: delta.length,
      corruptRejected,
    });
  } catch (error) {
    self.postMessage({ ok: false, error: String((error && error.stack) || error) });
  }
};
