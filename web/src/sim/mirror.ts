// Mirror store: the UI-side copy of the worker's projection + revision + news log.
// React subscribes through useSyncExternalStore; the authoritative World stays in the worker.

import { SimClient, SimError } from './client';
import { decodeDeltaFrame, type DeltaFrame } from './delta';
import type {
  CommandAck,
  CountryProjection,
  Header,
  Projection,
  SnapshotResult,
  TickReport,
} from './types';

export interface NewsEntry {
  id: number;
  tick: number;
  key: string;
  vars?: Record<string, string | number>;
  /** Localisation key resolved at render time (rejections, crises, templates). */
  labelKey?: string;
  /** Country tag for crises/templates, localised at render time. */
  countryTag?: string;
}

export interface MirrorState {
  status: 'loading' | 'ready' | 'error';
  errorCode: string | null;
  header: Header | null;
  projection: Projection | null;
  tick: number;
  rev: number;
  lastHash: string | null;
  lastDeltaBytes: number;
  advancing: boolean;
  selected: number;
  news: NewsEntry[];
  timeline: NewsEntry[];
  lastRejection: { code: string; tick: number | null } | null;
  lastDelta: (DeltaFrame & { fenced: boolean }) | null;
  /** What last changed the tick: drives autosave only on real advances. */
  tickSource: 'init' | 'tick' | 'restore';
  /** Startup progress for the loading screen (stage key + 0..100). */
  bootStage: string;
  bootProgress: number;
}

const CRISIS_KEYS = [
  'crisis.bondMarket',
  'crisis.inflationSpike',
  'crisis.recessionSlump',
  'crisis.socialUnrest',
  'crisis.securityCrisis',
  'crisis.currencyStrain',
];

const TEMPLATE_KEYS = [
  'template.commoditySwing',
  'template.naturalDisaster',
  'template.politicalScandal',
];

const MAX_NEWS = 60;
const MAX_TIMELINE = 200;

/** Events that belong in the world timeline (not routine ticks or command rejects). */
function isTimelineKey(key: string): boolean {
  return (
    key.startsWith('news.crisis') ||
    key === 'news.template' ||
    key.startsWith('news.un.') ||
    key === 'news.occupied'
  );
}

function errorCodeOf(error: unknown): string {
  if (error instanceof SimError) return error.code;
  if (error && typeof error === 'object' && 'message' in error) {
    const message = String((error as { message: unknown }).message);
    if (message.startsWith('reject.') || message.startsWith('sim.') || message.startsWith('save.')) {
      return message;
    }
  }
  return 'sim.error';
}

function staggeredForSlot(tick: number, slot: number): boolean {
  // Mirrors dzygar_core::calendar::Tick::is_stagger_day (day of month == (slot % 28) + 1).
  const date = new Date(Date.UTC(2000, 0, 1) + tick * 86_400_000);
  return date.getUTCDate() === (slot % 28) + 1;
}

/** Infer crisis/template dispatches by diffing two projections around one simulated tick. */
export function inferNews(
  prev: Projection | null,
  next: Projection,
  report: TickReport,
  allocateId: () => number,
): NewsEntry[] {
  const out: NewsEntry[] = [];
  const displayTick = next.tick;
  const prevBySlot = new Map<number, CountryProjection>();
  if (prev) for (const c of prev.countries) prevBySlot.set(c.slot, c);

  for (const c of next.countries) {
    const before = prevBySlot.get(c.slot);
    if (!before) continue;
    const resolvedNew = c.crisis.resolvedMask & ~before.crisis.resolvedMask;
    const armedNew = c.crisis.armedMask & ~before.crisis.armedMask;
    for (let card = 0; card < CRISIS_KEYS.length; card += 1) {
      const bit = 1 << card;
      if (resolvedNew & bit) {
        const alt = (c.crisis.altMask & bit) !== 0;
        out.push({
          id: allocateId(),
          tick: displayTick,
          key: alt ? 'news.crisis.alt' : 'news.crisis.fired',
          labelKey: CRISIS_KEYS[card],
          countryTag: c.tag,
        });
      } else if (armedNew & bit) {
        out.push({
          id: allocateId(),
          tick: displayTick,
          key: 'news.crisis.armed',
          labelKey: CRISIS_KEYS[card],
          countryTag: c.tag,
        });
      }
    }

    // Templates are not persisted as a mask; infer them from magnitude-matched diffs on the
    // country's monthly staggered day. The ticker labels these honestly as inferred.
    if (staggeredForSlot(report.tick, c.slot)) {
      const dS = c.stabilityBps - before.stabilityBps;
      const dT = c.treasury - before.treasury;
      const dP = c.pp - before.pp;
      let template = -1;
      if (dS <= -195 && dS >= -450 && dT <= -950_000) template = 1;
      else if (dS <= -145 && dS >= -340 && dP <= -9 && dP >= -35) template = 2;
      else if (Math.abs(dT) >= 280_000 && Math.abs(dT) <= 1_900_000 && Math.abs(dS) <= 10 && Math.abs(dP) <= 2) {
        template = 0;
      }
      if (template >= 0) {
        out.push({
          id: allocateId(),
          tick: displayTick,
          key: 'news.template',
          labelKey: TEMPLATE_KEYS[template],
          countryTag: c.tag,
        });
      }
    }
  }

  if (prev) {
    if (prev.un.active && !next.un.active) {
      out.push({
        id: allocateId(),
        tick: displayTick,
        key: next.un.lastResultPassed ? 'news.un.passed' : 'news.un.failed',
        labelKey: `diplomacy.motion.${next.un.motionKey}`,
      });
    }
    const prevStates = new Map(prev.states.map((st) => [st.slot, st]));
    for (const st of next.states) {
      const before = prevStates.get(st.slot);
      if (before && !before.occupied && st.occupied) {
        const controller = next.countries.find((c) => c.slot === st.controller);
        out.push({
          id: allocateId(),
          tick: displayTick,
          key: 'news.occupied',
          vars: { state: st.slot },
          countryTag: controller?.tag,
        });
      }
    }
  }

  for (const code of report.rejected) {
    out.push({
      id: allocateId(),
      tick: displayTick,
      key: 'news.rejected',
      labelKey: code,
    });
  }
  return out;
}

export class MirrorStore {
  readonly client: SimClient;
  private state: MirrorState = {
    status: 'loading',
    errorCode: null,
    header: null,
    projection: null,
    tick: 0,
    rev: 0,
    lastHash: null,
    lastDeltaBytes: 0,
    advancing: false,
    selected: 0,
    news: [],
    timeline: [],
    lastRejection: null,
    lastDelta: null,
    tickSource: 'init',
    bootStage: 'starting',
    bootProgress: 0,
  };
  private listeners = new Set<() => void>();
  private nextNewsId = 1;
  private seq = 0;
  private transportError: string | null = null;

  constructor() {
    this.client = new SimClient();
    this.client.onError = (code) => {
      this.transportError = code;
    };
    this.client.onStage = (stage, progress) => {
      const next = Math.max(this.state.bootProgress, Math.max(0, Math.min(100, Math.round(progress))));
      if (stage !== this.state.bootStage || next !== this.state.bootProgress) {
        this.set({ bootStage: stage, bootProgress: next });
      }
    };
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getSnapshot = (): MirrorState => this.state;

  private set(partial: Partial<MirrorState>): void {
    this.state = { ...this.state, ...partial };
    for (const listener of this.listeners) listener();
  }

  private allocateNewsId(): number {
    return this.nextNewsId++;
  }

  private withNews(entries: NewsEntry[], extra: Partial<MirrorState> = {}): void {
    if (entries.length === 0) {
      this.set(extra);
      return;
    }
    const news = [...this.state.news, ...entries].slice(-MAX_NEWS);
    const notable = entries.filter((e) => isTimelineKey(e.key));
    const timeline =
      notable.length > 0
        ? [...this.state.timeline, ...notable].slice(-MAX_TIMELINE)
        : this.state.timeline;
    this.set({ ...extra, news, timeline });
  }

  setSelected(slot: number): void {
    if (this.state.selected !== slot) this.set({ selected: slot });
  }

  async init(seed: number, selectedSlot = 0, startDate?: string): Promise<void> {
    this.transportError = null;
    this.set({
      status: 'loading',
      errorCode: null,
      advancing: false,
      lastRejection: null,
      lastHash: null,
      lastDeltaBytes: 0,
      bootStage: 'starting',
      bootProgress: 0,
    });
    try {
      const ready = await this.client.init(seed, startDate);
      this.seq = 0;
      const news: NewsEntry[] = [
        {
          id: this.allocateNewsId(),
          tick: ready.projection.tick,
          key: 'news.cleared',
          vars: { seed },
        },
      ];
      this.set({
        status: 'ready',
        errorCode: null,
        header: ready.header,
        projection: ready.projection,
        tick: ready.projection.tick,
        rev: ready.projection.rev,
        lastHash: null,
        lastDeltaBytes: 0,
        advancing: false,
        selected: selectedSlot,
        news,
        timeline: [],
        lastRejection: null,
        lastDelta: null,
        tickSource: 'init',
        bootStage: 'ready',
        bootProgress: 100,
      });
    } catch (error) {
      this.set({
        status: 'error',
        errorCode: errorCodeOf(error),
        advancing: false,
        bootStage: 'error',
      });
    }
  }

  async advance(ticks: number): Promise<void> {
    const state = this.state;
    if (state.status !== 'ready' || !state.projection || state.advancing) return;
    const slice = Math.max(1, Math.min(8, Math.trunc(ticks)));
    this.set({ advancing: true });
    try {
      const result = await this.client.advance(slice);
      const prev = this.state.projection;
      const report = result.report;
      // Revision fence: a delta must start at the mirror revision and end at the reported
      // revision; otherwise re-request the projection instead of guessing.
      let projection = result.projection;
      let lastDelta: DeltaFrame & { fenced: boolean };
      try {
        const frame = decodeDeltaFrame(new Uint8Array(result.delta));
        const mismatch =
          frame.revBefore !== this.state.rev ||
          frame.revAfter !== report.revAfter ||
          frame.tick !== report.tick;
        if (mismatch) {
          projection = await this.client.projection();
          lastDelta = { ...frame, fenced: true };
        } else {
          lastDelta = { ...frame, fenced: false };
        }
      } catch {
        projection = await this.client.projection();
        lastDelta = {
          revBefore: this.state.rev,
          revAfter: report.revAfter,
          tick: report.tick,
          sections: 0,
          changedRows: 0,
          fenced: true,
        };
      }
      const entries: NewsEntry[] = [
        {
          id: this.allocateNewsId(),
          tick: projection.tick,
          key: 'news.advanced',
          vars: { tick: projection.tick, hash: report.hash.slice(0, 10) },
        },
        ...inferNews(prev, projection, report, () => this.allocateNewsId()),
      ];
      const rejected = report.rejected[0];
      this.withNews(entries, {
        projection,
        tick: projection.tick,
        rev: report.revAfter,
        lastHash: report.hash,
        lastDeltaBytes: report.deltaBytes,
        lastDelta,
        advancing: false,
        errorCode: null,
        tickSource: 'tick',
        lastRejection: rejected ? { code: rejected, tick: projection.tick } : null,
      });
    } catch (error) {
      const code = this.transportError ?? errorCodeOf(error);
      this.transportError = null;
      const entry: NewsEntry = {
        id: this.allocateNewsId(),
        tick: this.state.tick,
        key: 'news.rejected',
        labelKey: code,
      };
      this.withNews([entry], {
        advancing: false,
        errorCode: code,
        lastRejection: { code, tick: this.state.tick },
      });
    }
  }

  /** Queue one command envelope stamped with the current tick guard and next sequence. */
  async submit(action: { action: string; [key: string]: string | number }): Promise<CommandAck> {
    const state = this.state;
    if (state.status !== 'ready' || !state.projection) {
      return { cmdId: 0, ok: false, code: 'sim.notInitialized', rev: state.rev };
    }
    this.seq += 1;
    const envelope = {
      ...action,
      seat: 0,
      seq: this.seq,
      tickGuard: state.projection.tick,
    };
    try {
      const ack = await this.client.cmd(envelope);
      if (!ack.ok) {
        const code = ack.code ?? 'reject.unknown';
        this.withNews(
          [
            {
              id: this.allocateNewsId(),
              tick: state.tick,
              key: 'news.rejected',
              labelKey: code,
            },
          ],
          { lastRejection: { code, tick: state.tick } },
        );
      } else {
        this.set({ lastRejection: null });
      }
      return ack;
    } catch (error) {
      const code = errorCodeOf(error);
      this.withNews(
        [{ id: this.allocateNewsId(), tick: state.tick, key: 'news.rejected', labelKey: code }],
        { lastRejection: { code, tick: state.tick } },
      );
      return { cmdId: 0, ok: false, code, rev: state.rev };
    }
  }

  /** Fetch the latest projection after a direct simulation command (posture/diplomacy). */
  async refreshProjection(): Promise<void> {
    if (this.state.status !== 'ready') return;
    try {
      const projection = await this.client.projection();
      this.set({ projection });
    } catch { /* next tick will refresh */ }
  }

  /**
   * Submit one campaign-systems command (`op` + camelCase args) to the simulation worker.
   * The command is applied immediately to authoritative campaign state; on success the public
   * projection is refreshed so every panel renders the new authoritative view.
   */
  async campaign(op: string, args: Record<string, unknown> = {}, opts: { refresh?: boolean } = {}): Promise<CommandAck> {
    const state = this.state;
    if (state.status !== 'ready' || !state.projection) {
      return { cmdId: 0, ok: false, code: 'sim.notInitialized', rev: state.rev };
    }
    this.seq += 1;
    const envelope = { ...args, action: 'campaign', op, seat: 0, seq: this.seq, tickGuard: state.projection.tick };
    try {
      const ack = await this.client.cmd(envelope);
      if (ack.ok) {
        if (opts.refresh !== false) {
          const projection = await this.client.projection();
          this.set({ projection, lastRejection: null });
        } else {
          this.set({ lastRejection: null });
        }
      } else {
        const code = ack.code ?? 'reject.unknown';
        this.withNews(
          [{ id: this.allocateNewsId(), tick: state.tick, key: 'news.rejected', labelKey: code }],
          { lastRejection: { code, tick: state.tick } },
        );
      }
      return ack;
    } catch (error) {
      const code = errorCodeOf(error);
      return { cmdId: 0, ok: false, code, rev: state.rev };
    }
  }

  snapshot(): Promise<SnapshotResult> {
    return this.client.save();
  }

  /**
   * Cold-start restore: build the worker session directly from a sealed snapshot without first
   * synthesising a fresh world, so a browser reload resumes at the saved tick quickly.
   */
  async restoreBoot(bytes: Uint8Array): Promise<Header> {
    this.transportError = null;
    this.set({
      status: 'loading',
      errorCode: null,
      advancing: false,
      lastRejection: null,
      lastHash: null,
      lastDeltaBytes: 0,
      bootStage: 'starting',
      bootProgress: 0,
    });
    try {
      const ready = await this.client.restore(bytes);
      this.seq = 0;
      this.set({
        status: 'ready',
        errorCode: null,
        header: ready.header,
        projection: ready.projection,
        tick: ready.projection.tick,
        rev: ready.projection.rev,
        lastHash: null,
        lastDeltaBytes: 0,
        advancing: false,
        selected: this.state.selected,
        news: [],
        timeline: [],
        lastRejection: null,
        lastDelta: null,
        tickSource: 'restore',
        bootStage: 'ready',
        bootProgress: 100,
      });
      return ready.header;
    } catch (error) {
      this.set({
        status: 'error',
        errorCode: errorCodeOf(error),
        advancing: false,
        bootStage: 'error',
      });
      throw error;
    }
  }

  async loadSnapshot(bytes: Uint8Array): Promise<Header> {
    const ready = await this.client.restore(bytes);
    const entry: NewsEntry = {
      id: this.allocateNewsId(),
      tick: ready.projection.tick,
      key: 'news.restored',
      vars: { tick: ready.projection.tick },
    };
    const selected = ready.projection.countries.some((c) => c.slot === this.state.selected)
      ? this.state.selected
      : 0;
    this.withNews([entry], {
      status: 'ready',
      errorCode: null,
      header: ready.header,
      projection: ready.projection,
      tick: ready.projection.tick,
      rev: ready.projection.rev,
      lastHash: null,
      lastDeltaBytes: 0,
      advancing: false,
      selected,
      lastRejection: null,
      lastDelta: null,
      tickSource: 'restore',
      bootStage: 'ready',
      bootProgress: 100,
    });
    return ready.header;
  }
}
