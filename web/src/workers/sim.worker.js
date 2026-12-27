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

async function ensureInit() {
  if (!ready) {
    await init();
    ready = true;
  }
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
    await ensureInit();
    switch (msg.t) {
      case 'init': {
        const seed = BigInt(msg.seed ?? 42);
        session = new GameSession(seed);
        attachCampaign(session, msg.pack);
        rev = session.rev();
        post({ t: 'ready', header: headerOf(session), projection: session.projection() });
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
        const bytes = msg.bytes instanceof ArrayBuffer ? new Uint8Array(msg.bytes) : new Uint8Array(msg.bytes.buffer);
        try {
          session = GameSession.restore(bytes);
        } catch (err) {
          // Keep the previous session; a failed restore never replaces the live world.
          return post({ t: 'failed', code: String(err), lastGoodRev: rev });
        }
        attachCampaign(session, msg.pack);
        rev = session.rev();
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
