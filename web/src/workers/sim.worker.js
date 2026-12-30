// Redline simulation worker (Phase 1 slice): the only owner of the authoritative World.
//
// The UI mirror speaks the revision-fenced protocol from paper §05:
//   UI → worker: init · cmd · advance(1..8) · projection · save · restore
//   worker → UI: ready · ack · tick(report, delta, projection) · projection · snapshot · failed
// ArrayBuffers are transferred, never the world. Every advance is synchronous in the worker;
// the client keeps one advance in flight at a time (await tick before sending the next).

import init, { GameSession } from '../pkg/redline_wasm.js';

let ready = false;
let session = null;
let rev = 0;
let advancing = false;

const post = (message, transfer) => self.postMessage(message, transfer ?? []);

const fail = (code) => {
  post({ t: 'failed', code: String(code), lastGoodRev: rev });
};

let initError = null;
let warmPromise = null;
async function ensureInit() {
  if (!ready) {
    try {
      await init();
      ready = true;
    } catch (err) {
      initError = err;
      throw err;
    }
  }
}
function warm() {
  if (!warmPromise) warmPromise = ensureInit().catch(() => {});
  return warmPromise;
}

function headerOf(s) {
  return JSON.parse(s.header());
}

// Campaign content pack: parsed from editable YAML by the UI thread (lazy YAML chunk) and sent
// here as JSON, then handed to the Rust engine. Invalid packs are rejected by the engine.
function attachCampaign(session, pack) {
  if (!pack || !session.needsCampaignDefs()) return;
  try {
    const res = JSON.parse(session.loadCampaignDefs(pack));
    if (!res.ok) console.error('campaign pack rejected', res.errors);
  } catch (err) {
    console.error('campaign pack rejected', err);
  }
}

self.onmessage = async (event) => {
  const msg = event.data;
  try {
    if (msg.t === 'stage') return;
    await warm();
    if (initError) throw initError;
    switch (msg.t) {
      case 'init': {
        post({ t: 'stage', stage: 'engine', progress: 35 });
        const seed = BigInt(msg.seed ?? 42);
        const startTick = Number(msg.startTick ?? 0);
        session = startTick > 0 ? GameSession.newAt(seed, BigInt(startTick)) : new GameSession(seed);
        post({ t: 'stage', stage: 'world', progress: 58 });
        attachCampaign(session, msg.pack);
        post({ t: 'stage', stage: 'pack', progress: 82 });
        rev = session.rev();
        const projection = session.projection();
        post({ t: 'stage', stage: 'build', progress: 94 });
        post({ t: 'ready', header: headerOf(session), projection });
        break;
      }
      case 'cmd': {
        if (!session) return fail('sim.notInitialized');
        const envelope = msg.cmd;
        const result = JSON.parse(session.submit(JSON.stringify(envelope)));
        if (!result.ok) {
          post({ t: 'ack', cmdId: msg.cmdId, ok: false, code: result.code, detail: result.detail, rev });
        } else {
          post({ t: 'ack', cmdId: msg.cmdId, ok: true, result: result.result, rev });
        }
        break;
      }
      case 'advance': {
        if (!session) return fail('sim.notInitialized');
        const ticks = Number(msg.ticks ?? 1);
        if (!Number.isInteger(ticks) || ticks < 1 || ticks > 8) {
          return fail('sim.ticksOutOfRange');
        }
        if (advancing) return fail('sim.advanceInFlight');
        advancing = true;
        const report = JSON.parse(session.advance(ticks));
        rev = session.rev();
        const delta = session.delta();
        const projection = session.projection();
        post(
          { t: 'tick', requestId: msg.requestId ?? 0, report, delta: delta.buffer, projection },
          [delta.buffer],
        );
        advancing = false;
        break;
      }
      case 'projection': {
        if (!session) return fail('sim.notInitialized');
        post({ t: 'projection', projection: session.projection() });
        break;
      }
      case 'save': {
        if (!session) return fail('sim.notInitialized');
        const bytes = session.snapshot();
        const header = headerOf(session);
        post({ t: 'snapshot', header, bytes: bytes.buffer }, [bytes.buffer]);
        break;
      }
      case 'restore': {
        post({ t: 'stage', stage: 'engine', progress: 35 });
        const bytes = msg.bytes instanceof ArrayBuffer ? new Uint8Array(msg.bytes) : new Uint8Array(msg.bytes.buffer);
        try {
          post({ t: 'stage', stage: 'restore', progress: 55 });
          session = GameSession.restore(bytes);
        } catch (err) {
          // Keep the previous session; a failed restore never replaces the live world.
          return post({ t: 'failed', code: String(err), lastGoodRev: rev });
        }
        post({ t: 'stage', stage: 'pack', progress: 78 });
        attachCampaign(session, msg.pack);
        rev = session.rev();
        post({ t: 'stage', stage: 'build', progress: 94 });
        post({ t: 'ready', header: headerOf(session), projection: session.projection() });
        break;
      }
      default:
        fail('sim.unknownMessage');
    }
  } catch (err) {
    advancing = false;
    fail(err && err.message ? err.message : err);
  }
};

// Start compiling the wasm engine while the UI fetches/parses the editable campaign pack.
void warm();
