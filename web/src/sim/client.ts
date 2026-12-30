// Worker client for web/src/workers/sim.worker.js. Wraps the revision-fenced protocol with
// promises, keeps exactly one advance in flight, transfers ArrayBuffers both ways and never
// exposes the authoritative World to the UI thread.

import type {
  CommandAck,
  CommandEnvelope,
  Header,
  Projection,
  SnapshotResult,
  TickReport,
  TickResult,
} from './types';
import { loadCampaignPack, startTickFor } from './campaignPack';

interface ReadyPayload {
  header: Header;
  projection: Projection;
}

interface Waiter<T> {
  resolve: (value: T) => void;
  reject: (error: Error) => void;
}

export class SimError extends Error {
  code: string;
  constructor(code: string) {
    super(code);
    this.name = 'SimError';
    this.code = code;
  }
}

type LooseMessage = {
  t: string;
  stage?: string;
  progress?: number;
  code?: string;
  lastGoodRev?: number;
  cmdId?: number;
  ok?: boolean;
  rev?: number;
  requestId?: number;
  header?: string | Header;
  projection?: string | Projection;
  report?: string | TickReport;
  delta?: ArrayBuffer;
  bytes?: ArrayBuffer;
  detail?: string;
  result?: unknown;
};

function asObject<T>(value: string | T | undefined, fallback: T): T {
  if (typeof value === 'string') return JSON.parse(value) as T;
  return (value as T | undefined) ?? fallback;
}

export class SimClient {
  private worker: Worker;
  private readyWaiters: Array<Waiter<ReadyPayload>> = [];
  private ackWaiters = new Map<number, Waiter<CommandAck>>();
  private tickWaiters = new Map<number, Waiter<TickResult>>();
  private projectionWaiters: Array<Waiter<Projection>> = [];
  private snapshotWaiters: Array<Waiter<SnapshotResult>> = [];
  private nextCmdId = 1;
  private nextRequestId = 1;
  private advanceInFlight = false;
  private closed = false;
  onError: ((code: string) => void) | null = null;
  onStage: ((stage: string, progress: number) => void) | null = null;

  constructor() {
    this.worker = new Worker(new URL('../workers/sim.worker.js', import.meta.url), {
      type: 'module',
      name: 'redline-sim',
    });
    this.worker.onmessage = (event: MessageEvent<LooseMessage>) => this.handle(event.data);
    this.worker.onerror = (event: ErrorEvent) => {
      this.rejectAll(new SimError(event.message || 'sim.workerError'));
      this.onError?.(event.message || 'sim.workerError');
    };
  }

  private parseProjection(value: string | Projection | undefined): Projection {
    return asObject<Projection>(value, {} as Projection);
  }

  private parseHeader(value: string | Header | undefined): Header {
    return asObject<Header>(value, {} as Header);
  }

  private rejectAll(error: SimError): void {
    for (const fn of [
      ...this.readyWaiters.map((w) => w.reject),
      ...[...this.ackWaiters.values()].map((w) => w.reject),
      ...[...this.tickWaiters.values()].map((w) => w.reject),
      ...this.projectionWaiters.map((w) => w.reject),
      ...this.snapshotWaiters.map((w) => w.reject),
    ]) {
      fn(error);
    }
    this.readyWaiters = [];
    this.ackWaiters.clear();
    this.tickWaiters.clear();
    this.projectionWaiters = [];
    this.snapshotWaiters = [];
    this.advanceInFlight = false;
  }

  private handle(msg: LooseMessage): void {
    switch (msg.t) {
      case 'ready': {
        const waiter = this.readyWaiters.shift();
        const payload: ReadyPayload = {
          header: this.parseHeader(msg.header),
          projection: this.parseProjection(msg.projection),
        };
        waiter?.resolve(payload);
        break;
      }
      case 'ack': {
        const cmdId = msg.cmdId ?? 0;
        const waiter = this.ackWaiters.get(cmdId);
        this.ackWaiters.delete(cmdId);
        waiter?.resolve({
          cmdId,
          ok: Boolean(msg.ok),
          code: msg.code,
          detail: typeof msg.detail === 'string' ? msg.detail : undefined,
          result: msg.result,
          rev: msg.rev ?? 0,
        });
        break;
      }
      case 'tick': {
        const requestId = msg.requestId ?? 0;
        const waiter = this.tickWaiters.get(requestId);
        this.tickWaiters.delete(requestId);
        this.advanceInFlight = false;
        if (!waiter) break;
        waiter.resolve({
          report: asObject<TickReport>(msg.report, {} as TickReport),
          delta: msg.delta instanceof ArrayBuffer ? msg.delta : new ArrayBuffer(0),
          projection: this.parseProjection(msg.projection),
        });
        break;
      }
      case 'projection': {
        const waiter = this.projectionWaiters.shift();
        waiter?.resolve(this.parseProjection(msg.projection));
        break;
      }
      case 'snapshot': {
        const waiter = this.snapshotWaiters.shift();
        if (!waiter) break;
        const raw = msg.bytes instanceof ArrayBuffer ? msg.bytes : new ArrayBuffer(0);
        waiter.resolve({ bytes: new Uint8Array(raw), header: this.parseHeader(msg.header) });
        break;
      }
      case 'stage': {
        this.onStage?.(msg.stage ?? 'working', msg.progress ?? 0);
        break;
      }
      case 'failed': {
        const error = new SimError(String(msg.code ?? 'sim.error'));
        this.rejectAll(error);
        this.onError?.(error.code);
        break;
      }
      default:
        break;
    }
  }

  private async loadPackWithStages(baseProgress: number, startDate?: string): Promise<string> {
    this.onStage?.('pack', baseProgress);
    return loadCampaignPack((p) => {
      if (p.phase === 'manifest') this.onStage?.('pack', baseProgress + 2);
      else if (p.phase === 'files') {
        const ratio = p.total > 0 ? p.loaded / p.total : 1;
        this.onStage?.('pack', baseProgress + Math.round(ratio * 20));
      } else {
        this.onStage?.('pack', baseProgress + 24);
      }
    }, startDate);
  }

  async init(seed: number, startDate?: string): Promise<ReadyPayload> {
    const pack = await this.loadPackWithStages(6, startDate);
    return new Promise((resolve, reject) => {
      this.readyWaiters.push({ resolve, reject });
      this.worker.postMessage({ t: 'init', seed, pack, startTick: startTickFor(startDate) });
    });
  }

  cmd(cmd: CommandEnvelope): Promise<CommandAck> {
    const cmdId = this.nextCmdId++;
    return new Promise((resolve, reject) => {
      this.ackWaiters.set(cmdId, { resolve, reject });
      this.worker.postMessage({ t: 'cmd', cmdId, cmd });
    });
  }

  /** Advance 1..8 days. Exactly one advance may be in flight at a time. */
  advance(ticks: number): Promise<TickResult> {
    if (this.advanceInFlight) return Promise.reject(new SimError('sim.advanceInFlight'));
    this.advanceInFlight = true;
    const requestId = this.nextRequestId++;
    return new Promise<TickResult>((resolve, reject) => {
      this.tickWaiters.set(requestId, { resolve, reject });
      this.worker.postMessage({ t: 'advance', ticks, requestId });
    }).catch((error) => {
      this.advanceInFlight = false;
      throw error;
    });
  }

  projection(): Promise<Projection> {
    return new Promise((resolve, reject) => {
      this.projectionWaiters.push({ resolve, reject });
      this.worker.postMessage({ t: 'projection' });
    });
  }

  save(): Promise<SnapshotResult> {
    return new Promise((resolve, reject) => {
      this.snapshotWaiters.push({ resolve, reject });
      this.worker.postMessage({ t: 'save' });
    });
  }

  async restore(bytes: Uint8Array): Promise<ReadyPayload> {
    // Copy so the caller's view is never detached by the transfer.
    const copy = bytes.slice();
    const pack = await this.loadPackWithStages(6);
    return new Promise((resolve, reject) => {
      this.readyWaiters.push({ resolve, reject });
      this.worker.postMessage({ t: 'restore', bytes: copy.buffer, pack }, [copy.buffer]);
    });
  }

  terminate(): void {
    if (this.closed) return;
    this.closed = true;
    this.worker.terminate();
  }
}
