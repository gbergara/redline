// CampaignStore — the player-facing campaign layer above the authoritative simulation.
// Map forces (armies, units, map orders) are owned by the Rust campaign engine and mirrored
// from `projection.campaign.map`; this store only holds view state (selection, mode, hover, plan
// draft) plus the remaining TypeScript POC slices (plans, construction, dispatches,
// appointments) until C3b moves them into the simulation.

import type { Projection } from '../sim/types';
import type { NewsEntry, MirrorStore } from '../sim/mirror';
import type { WorldCountry } from '../map/types';
import { CAPITALS, RUS_POL_FRONT_ANCHOR, makeRoute, routeLength } from './geo';
import { CONSTRUCTION_BY_KIND, UNIT_AIR, UNIT_NAVAL, hydrateCampaign, savePersisted } from './model';
import {
  activeAppointments, activeCountry, activeSlotFor, areFriendly, armyCommander, constructionCost, constructionDuration,
  hostileFront, unitSpeed,
} from './logic';
import type {
  Army, CampaignEvent, CampaignSnapshot, CampaignState, ConstructionKind, InteractionMode, OperationKind, Unit,
} from './types';
import { getCharacter } from './roster';

export interface OrderResult {
  ok: boolean;
  code?: string;
  targetTag?: string | null;
  noticeKey?: string;
}

const CAMPAIGN_EVENT_TICKS = [6, 18, 34, 52];

export class CampaignStore {
  private sim: MirrorStore;
  private state: CampaignState;
  private projection: Projection | null = null;
  private tick = 0;
  private snap!: CampaignSnapshot;
  private listeners = new Set<() => void>();
  private selectedUnitIds: string[] = [];
  private selectedArmyId: string | null = null;
  private mode: InteractionMode = 'default';
  private constructionKind: ConstructionKind | null = null;
  private planDraft: number[] = [];
  private planKind: OperationKind | null = null;
  private hoverUnitId: string | null = null;
  private persistTimer: number | null = null;
  private seenNews = new Set<string>();
  private lastSelectedSlot = -1;
  private rewindGuardedUntil = 0;

  constructor(sim: MirrorStore) {
    this.sim = sim;
    this.state = hydrateCampaign(42);
    this.rebuildSnap();
  }

  // ---------------------------------------------------------------------------------------------
  // External store plumbing
  // ---------------------------------------------------------------------------------------------
  subscribe = (fn: () => void): (() => void) => {
    this.listeners.add(fn);
    return () => { this.listeners.delete(fn); };
  };

  getSnapshot = (): CampaignSnapshot => this.snap;

  private rebuildSnap(): void {
    this.snap = {
      state: this.state,
      projection: this.projection,
      tick: this.tick,
      selectedUnitIds: this.selectedUnitIds,
      selectedArmyId: this.selectedArmyId,
      mode: this.mode,
      constructionKind: this.constructionKind,
      planDraft: this.planDraft,
      planKind: this.planKind,
      hoverUnitId: this.hoverUnitId,
    };
  }

  private publish(persist = true): void {
    this.rebuildSnap();
    for (const l of this.listeners) l();
    if (persist) this.schedulePersist();
  }

  private schedulePersist(): void {
    if (this.persistTimer !== null) return;
    this.persistTimer = window.setTimeout(() => {
      this.persistTimer = null;
      savePersisted(this.state);
    }, 180);
  }

  flushPersist(): void {
    if (this.persistTimer !== null) {
      window.clearTimeout(this.persistTimer);
      this.persistTimer = null;
    }
    savePersisted(this.state);
  }

  private setNotice(key: string, tone: 'info' | 'warn' | 'bad' | 'good' = 'info', vars?: Record<string, string | number>): void {
    this.state = { ...this.state, notice: { id: (this.state.notice?.id ?? 0) + 1, key, tone, vars } };
  }

  notify(key: string, tone: 'info' | 'warn' | 'bad' | 'good' = 'info', vars?: Record<string, string | number>): void {
    this.setNotice(key, tone, vars);
    this.publish(false);
  }

  dismissNotice(): void {
    if (!this.state.notice) return;
    this.state = { ...this.state, notice: null };
    this.publish(false);
  }

  private seq(): number {
    const n = this.state.seq + 1;
    return n;
  }

  resetForSeed(seed: number): void {
    this.state = hydrateCampaign(seed);
    this.selectedUnitIds = [];
    this.selectedArmyId = null;
    this.mode = 'default';
    this.planDraft = [];
    this.planKind = null;
    this.constructionKind = null;
    this.seenNews = new Set(this.state.events.map((e) => e.id));
    this.publish(false);
  }

  // ---------------------------------------------------------------------------------------------
  // Simulation synchronisation
  // ---------------------------------------------------------------------------------------------
  sync(projection: Projection | null, tick: number, seed: number, selectedSlot: number, news: NewsEntry[]): void {
    if (!projection) {
      if (this.projection !== null) { this.projection = null; this.publish(false); }
      return;
    }
    const projectionChanged = this.projection !== projection;
    let dirty = false;
    if (seed !== this.state.seed) {
      this.state = hydrateCampaign(seed);
      this.seenNews = new Set(this.state.events.map((e) => e.id));
      this.selectedUnitIds = [];
      this.selectedArmyId = null;
      this.mode = 'default';
      dirty = true;
    }
    const prevTick = this.state.lastTick;
    let delta = tick - prevTick;
    if (tick < prevTick) this.rewindGuardedUntil = Math.max(this.rewindGuardedUntil, prevTick);
    if (tick <= this.rewindGuardedUntil) delta = 0; // never double-advance orders while a reloaded session catches up
    if (delta > 0) {
      this.advance(delta, tick);
      dirty = true;
    } else if (this.state.lastTick !== tick) {
      // Re-anchor time after a save load / reload without moving campaign entities.
      this.state = { ...this.state, lastTick: tick };
      dirty = true;
    }
    const tag = projection.countries.find((c) => c.slot === selectedSlot)?.tag ?? this.state.activeTag;
    if (tag !== this.state.activeTag || selectedSlot !== this.lastSelectedSlot) {
      const changedTag = tag !== this.state.activeTag;
      this.lastSelectedSlot = selectedSlot;
      this.state = { ...this.state, activeTag: tag };
      if (changedTag) {
        this.selectedUnitIds = [];
        this.selectedArmyId = null;
        if (this.mode === 'construct' || this.mode === 'move' || this.mode === 'attack' || this.mode === 'plan' || this.mode === 'frontline') {
          this.mode = 'default';
          this.constructionKind = null;
          this.planDraft = [];
          this.planKind = null;
        }
      }
      dirty = true;
    }
    // Map forces (armies, units, orders) are Rust-owned and projected by the simulation; the
    // UI store only mirrors them. Selection, hover, mode and plan drafts remain view state.
    const map = projection.campaign?.map;
    if (map && (projectionChanged || this.state.units !== map.units || this.state.armies !== map.armies)) {
      this.state = {
        ...this.state,
        units: map.units as unknown as Record<string, Unit>,
        armies: map.armies as unknown as Record<string, Army>,
      };
      dirty = true;
    }
    this.projection = projection;
    this.tick = tick;
    if (this.ingestNews(news)) dirty = true;
    if (this.maybeGenerateEvents(tick, projection)) dirty = true;
    if (dirty) this.publish();
    else {
      this.rebuildSnap();
      // Panels read the systems projection from here: a new projection (even without a tick)
      // must re-render subscribers.
      if (projectionChanged) for (const l of this.listeners) l();
    }
  }

  private advance(deltaTicks: number, tick: number): void {
    const state = this.state;
    // Map orders step inside redline-campaign (mapforces::step_day). Until C3b moves them, the
    // TypeScript-owned operational plans and construction queue advance here.
    const operations = { ...state.operations };
    let changed = false;
    for (const [id, op] of Object.entries(operations)) {
      if (op.status !== 'active') continue;
      const goal = op.kind === 'offensive' ? 30 : 24;
      const p = Math.min(1, op.progress + deltaTicks / goal);
      operations[id] = { ...op, progress: p, status: p >= 1 ? 'completed' : 'active' };
      changed = true;
    }
    const constructions = { ...state.constructions };
    for (const [id, c] of Object.entries(constructions)) {
      if (c.status !== 'building' && c.status !== 'queued') continue;
      const p = Math.min(1, (tick - c.startedTick) / Math.max(1, c.durationTicks));
      constructions[id] = { ...c, progress: p, status: p >= 1 ? 'complete' : 'building' };
      changed = true;
    }
    if (changed) {
      this.state = { ...state, lastTick: tick, operations, constructions };
    } else {
      this.state = { ...state, lastTick: tick };
    }
  }

  private ingestNews(news: NewsEntry[]): boolean {
    let added = false;
    const events: CampaignEvent[] = [...this.state.events];
    for (const n of news) {
      const id = `news-${n.id}-${n.key}`;
      if (this.seenNews.has(id)) continue;
      const isCrisis = n.key === 'news.crisis.fired' || n.key === 'news.crisis.alt';
      const isTemplate = n.key === 'news.template';
      const isUn = n.key.startsWith('news.un.');
      const isOccupied = n.key === 'news.occupied';
      if (!isCrisis && !isTemplate && !isUn && !isOccupied) continue;
      this.seenNews.add(id);
      events.push({
        id,
        tick: n.tick,
        kind: isOccupied || isCrisis ? 'decision' : isUn ? 'diplomatic' : 'national',
        titleKey: isCrisis ? 'event.sim.crisis.title' : isTemplate ? 'event.sim.template.title' : isUn ? 'event.sim.un.title' : 'event.sim.occupied.title',
        bodyKey: n.key,
        source: 'sim',
        newsKey: n.key,
        labelKey: n.labelKey,
        countryTag: n.countryTag,
        tag: n.countryTag ?? this.state.activeTag,
        characterId: n.countryTag ? `${n.countryTag}-${isOccupied ? 'general' : 'finance'}` : undefined,
        choices: isCrisis || isTemplate
          ? [
              { id: 'austerity', labelKey: 'event.choice.austerity', effectKey: 'event.effect.austerity' },
              { id: 'stimulus', labelKey: 'event.choice.stimulus', effectKey: 'event.effect.stimulus' },
              { id: 'acknowledge', labelKey: 'event.choice.acknowledge' },
            ]
          : [{ id: 'acknowledge', labelKey: 'event.choice.acknowledge' }],
        read: false,
      });
      added = true;
    }
    if (added) {
      this.state = { ...this.state, events: events.slice(-40) };
    }
    return added;
  }

  private maybeGenerateEvents(tick: number, projection: Projection): boolean {
    const tag = this.state.activeTag;
    const events = [...this.state.events];
    let added = false;
    CAMPAIGN_EVENT_TICKS.forEach((threshold, idx) => {
      if (tick < threshold) return;
      const id = `evt-campaign-${tag}-${idx + 1}`;
      if (events.some((e) => e.id === id)) return;
      const meta = [
        { kind: 'decision' as const, titleKey: 'event.review.title', bodyKey: 'event.review.body', role: 'defence', choices: [
          { id: 'expand', labelKey: 'event.choice.expandReadiness', effectKey: 'event.effect.expandReadiness' },
          { id: 'hold', labelKey: 'event.choice.holdBudget', effectKey: 'event.effect.holdBudget' },
        ] },
        { kind: 'diplomatic' as const, titleKey: 'event.cable.title', bodyKey: 'event.cable.body', role: 'foreign', choices: [
          { id: 'backchannel', labelKey: 'event.choice.backchannel', effectKey: 'event.effect.backchannel' },
          { id: 'statement', labelKey: 'event.choice.statement', effectKey: 'event.effect.statement' },
        ] },
        { kind: 'decision' as const, titleKey: 'event.industrial.title', bodyKey: 'event.industrial.body', role: 'finance', choices: [
          { id: 'subsidies', labelKey: 'event.choice.subsidies', effectKey: 'event.effect.subsidies' },
          { id: 'balanced', labelKey: 'event.choice.balanced', effectKey: 'event.effect.balanced' },
        ] },
        { kind: 'military' as const, titleKey: 'event.staff.title', bodyKey: 'event.staff.body', role: 'general', choices: [
          { id: 'forward', labelKey: 'event.choice.forwardPosture', effectKey: 'event.effect.forwardPosture' },
          { id: 'defensive', labelKey: 'event.choice.defensivePosture', effectKey: 'event.effect.defensivePosture' },
        ] },
      ][idx];
      const char = this.state.appointments[tag]?.[meta.role as 'finance' | 'foreign' | 'defence'] ?? `${tag}-${meta.role}`;
      const capital = CAPITALS[tag] ?? [1024, 512];
      events.push({
        id, tick, kind: meta.kind, titleKey: meta.titleKey, bodyKey: meta.bodyKey, source: 'campaign',
        tag, characterId: char, countryId: projection.countries.find((c) => c.slot === activeSlotFor(this.state, projection))?.slot,
        x: capital[0] + 2, y: capital[1] - 1, choices: meta.choices, read: false,
      });
      added = true;
    });
    if (added) this.state = { ...this.state, events: events.slice(-40) };
    return added;
  }

  // ---------------------------------------------------------------------------------------------
  // Selection, modes and interaction
  // ---------------------------------------------------------------------------------------------
  setMode(mode: InteractionMode, constructionKind?: ConstructionKind | null): void {
    this.mode = mode;
    this.constructionKind = mode === 'construct' ? (constructionKind ?? this.constructionKind ?? 'infrastructure') : null;
    this.planDraft = [];
    this.planKind = mode === 'plan' ? 'offensive' : mode === 'frontline' ? 'frontline' : null;
    this.publish(false);
  }

  setConstructionKind(kind: ConstructionKind): void {
    this.mode = 'construct';
    this.constructionKind = kind;
    this.planDraft = [];
    this.publish(false);
  }

  selectUnit(id: string, additive = false): void {
    const unit = this.state.units[id];
    if (!unit) return;
    if (unit.tag !== this.state.activeTag) {
      this.setNotice('order.notYourUnit', 'warn');
      this.publish(false);
      return;
    }
    if (additive) {
      if (this.selectedUnitIds.includes(id)) {
        this.selectedUnitIds = this.selectedUnitIds.filter((x) => x !== id);
      } else {
        this.selectedUnitIds = [...this.selectedUnitIds, id];
      }
    } else {
      this.selectedUnitIds = [id];
    }
    this.selectedArmyId = null;
    const first = this.selectedUnitIds[0];
    if (first) {
      const u = this.state.units[first];
      const others = this.selectedUnitIds.every((x) => this.state.units[x]?.armyId === u.armyId);
      if (others && this.selectedUnitIds.length === this.state.armies[u.armyId]?.unitIds.length) this.selectedArmyId = u.armyId;
      else if (this.selectedUnitIds.length === 1) this.selectedArmyId = u.armyId;
    }
    this.publish(false);
  }

  selectUnits(ids: string[], additive = false): void {
    const valid = ids.filter((id) => this.state.units[id]?.tag === this.state.activeTag);
    if (additive) {
      const set = new Set(this.selectedUnitIds);
      for (const id of valid) set.add(id);
      this.selectedUnitIds = [...set];
    } else {
      this.selectedUnitIds = valid;
    }
    this.selectedArmyId = this.selectedUnitIds.length === 1 ? this.state.units[this.selectedUnitIds[0]]?.armyId ?? null : null;
    this.publish(false);
  }

  selectArmy(armyId: string | null): void {
    if (!armyId) {
      this.clearSelection();
      return;
    }
    const army = this.state.armies[armyId];
    if (!army) return;
    if (army.tag !== this.state.activeTag) {
      this.setNotice('order.notYourArmy', 'warn');
      this.publish(false);
      return;
    }
    this.selectedArmyId = armyId;
    this.selectedUnitIds = [...army.unitIds];
    this.publish(false);
  }

  clearSelection(): void {
    this.selectedUnitIds = [];
    this.selectedArmyId = null;
    this.publish(false);
  }

  setHoverUnit(id: string | null): void {
    if (this.hoverUnitId === id) return;
    this.hoverUnitId = id;
    this.publish(false);
  }

  // ---------------------------------------------------------------------------------------------
  // Orders
  // ---------------------------------------------------------------------------------------------
  private selectedUnits(): Unit[] {
    return this.selectedUnitIds.map((id) => this.state.units[id]).filter((u): u is Unit => !!u && u.tag === this.state.activeTag);
  }

  /** Send a map-forces command to the authoritative Rust campaign engine. */
  private sendMap(op: string, args: Record<string, unknown>): void {
    void this.sim.campaign(op, args).then((ack) => {
      if (!ack.ok) {
        this.setNotice('sys.error', 'bad', { code: ack.code ?? 'reject.unknown' });
        this.publish(false);
      }
    });
  }

  /** Display-only ETA estimate for the immediate notice (the order itself carries Rust ETA). */
  private estimateOrderEta(unit: Unit, x: number, y: number): number {
    const speed = Math.max(0.4, unitSpeed(this.state, unit));
    const path = makeRoute(unit.x, unit.y, x, y, 0.10, 16);
    return Math.max(1, Math.ceil(routeLength(path) / speed));
  }

  issueOrderAt(kind: 'move' | 'attack', x: number, y: number, targetCountry: WorldCountry | null, opts: { queue?: boolean; count?: number } = {}): OrderResult {
    const projection = this.projection;
    if (!projection) return { ok: false, code: 'sim.error' };
    const active = activeCountry(this.state, projection);
    const units = this.selectedUnits();
    if (units.length === 0) {
      this.setNotice('order.noSelection', 'warn');
      this.publish(false);
      return { ok: false, code: 'noSelection' };
    }
    const targetTag = targetCountry?.t ?? null;
    const targetSlot = targetCountry && targetCountry.s >= 0 ? targetCountry.s : null;
    const tx = Math.round(x * 1000);
    const ty = Math.round(y * 1000);
    const unitIds = units.map((u) => u.id);
    const eta = this.estimateOrderEta(units[0], x, y);
    if (kind === 'move') {
      const friendly = targetCountry === null || areFriendly(projection, active.slot, targetSlot);
      if (!friendly) {
        this.setNotice('order.noAccess', 'warn', { country: targetTag ?? '' });
        this.publish(false);
        return { ok: false, code: 'notFriendly', targetTag };
      }
      this.sendMap('issue_order', {
        tag: active.tag, unitIds, kind: 'move', x: tx, y: ty,
        targetTag, targetCountryId: targetCountry?.i ?? null, queue: !!opts.queue,
      });
      this.setNotice('order.moveIssued', 'good', { count: units.length, eta });
      this.publish(false);
      return { ok: true };
    }
    // Attack: the simulation validates the order and, on acceptance, pushes the real front
    // posture through the engine command queue (GameSession::submit → SetFrontPosture).
    const front = hostileFront(projection, active.slot, targetSlot);
    if (!front) {
      this.setNotice('order.notAtWar', 'warn', { country: targetTag ?? '' });
      this.publish(false);
      return { ok: false, code: 'notAtWar', targetTag };
    }
    this.sendMap('issue_order', {
      tag: active.tag, unitIds, kind: 'attack', x: tx, y: ty,
      targetTag, targetCountryId: targetCountry?.i ?? null, frontSlot: front.slot, queue: !!opts.queue,
    });
    this.setNotice('order.attackIssued', 'good', { count: units.length, eta, country: targetTag ?? '' });
    this.publish(false);
    return { ok: true };
  }

  issueImmediate(kind: 'defend' | 'hold'): void {
    const units = this.selectedUnits();
    if (units.length === 0) {
      this.setNotice('order.noSelection', 'warn');
      this.publish(false);
      return;
    }
    this.sendMap('immediate_order', { tag: this.state.activeTag, unitIds: units.map((u) => u.id), kind });
    this.setNotice(kind === 'defend' ? 'order.defendIssued' : 'order.holdIssued', 'info', { count: units.length });
    this.publish(false);
  }

  cancelOrders(): void {
    const units = this.selectedUnits();
    if (units.length === 0) return;
    this.sendMap('cancel_orders', { tag: this.state.activeTag, unitIds: units.map((u) => u.id) });
    this.setNotice('order.cancelled', 'info', { count: units.length });
    this.publish(false);
  }

  // ---------------------------------------------------------------------------------------------
  // Plans / frontline drawing
  // ---------------------------------------------------------------------------------------------
  addPlanPoint(x: number, y: number): void {
    this.planDraft = [...this.planDraft, x, y];
    this.publish(false);
  }

  undoPlanPoint(): void {
    if (this.planDraft.length >= 2) {
      this.planDraft = this.planDraft.slice(0, -2);
      this.publish(false);
    }
  }

  cancelPlanDraft(): void {
    this.planDraft = [];
    this.planKind = null;
    if (this.mode === 'plan' || this.mode === 'frontline') this.mode = 'default';
    this.publish(false);
  }

  finishPlan(): string | null {
    if (this.planDraft.length < 4) {
      this.setNotice('plan.tooShort', 'warn');
      this.publish(false);
      return null;
    }
    const tag = this.state.activeTag;
    const kind: OperationKind = this.planKind ?? 'offensive';
    const id = `op-${tag}-${this.seq()}`;
    const armyIds = this.selectedArmyId ? [this.selectedArmyId] : [...new Set(this.selectedUnits().map((u) => u.armyId))];
    const fallbackArmy = Object.values(this.state.armies).find((a) => a.tag === tag);
    const front = this.projection?.fronts.find((f) => {
      const a = this.projection?.countries.find((c) => c.slot === f.a)?.tag;
      const b = this.projection?.countries.find((c) => c.slot === f.b)?.tag;
      return a === tag || b === tag;
    });
    const points = this.planDraft.slice();
    const objectiveX = points[points.length - 2];
    const objectiveY = points[points.length - 1];
    const plan = {
      id, tag, nameKey: kind === 'offensive' ? 'operation.offensive' : kind === 'defensive' ? 'operation.defensive' : kind === 'frontline' ? 'operation.frontline' : 'operation.offensive',
      kind, armyIds: armyIds.length ? armyIds : fallbackArmy ? [fallbackArmy.id] : [],
      points, objectiveX, objectiveY, status: 'draft' as const, createdTick: this.tick, progress: 0,
      frontSlot: front?.slot ?? null,
    };
    this.state = { ...this.state, seq: this.seq(), operations: { ...this.state.operations, [id]: plan } };
    this.planDraft = [];
    this.planKind = null;
    this.mode = 'default';
    this.setNotice('plan.created', 'good');
    this.publish();
    return id;
  }

  activateOperation(id: string): void {
    const op = this.state.operations[id];
    if (!op) return;
    if (op.tag !== this.state.activeTag) {
      this.setNotice('plan.notYours', 'warn');
      this.publish(false);
      return;
    }
    if (op.armyIds.length === 0) {
      this.setNotice('plan.noArmy', 'warn');
      this.publish(false);
      return;
    }
    const kind = op.kind === 'defensive' ? 'defend' : 'attack';
    const tx = Math.round(op.objectiveX * 1000);
    const ty = Math.round(op.objectiveY * 1000);
    let moved = 0;
    for (const armyId of op.armyIds) {
      const army = this.state.armies[armyId];
      if (!army) continue;
      const unitIds = army.unitIds.filter((uid) => this.state.units[uid]);
      if (unitIds.length === 0) continue;
      moved += unitIds.length;
      this.sendMap('issue_order', {
        tag: op.tag, unitIds, kind, x: tx, y: ty,
        targetTag: null, targetCountryId: null, frontSlot: op.frontSlot ?? null, queue: false,
      });
    }
    const operations = { ...this.state.operations, [id]: { ...op, status: 'active' as const, progress: 0, createdTick: this.tick } };
    this.state = { ...this.state, operations };
    // Attack orders push posture 1 from the simulation session; defensive plans set posture 0.
    if (op.frontSlot !== null && op.frontSlot !== undefined && op.kind === 'defensive') {
      void this.sim.submit({ action: 'setFrontPosture', front: op.frontSlot, posture: 0 });
    }
    this.setNotice('plan.activated', 'good', { count: moved });
    this.publish();
  }

  cancelOperation(id: string): void {
    const op = this.state.operations[id];
    if (!op || op.status === 'cancelled') return;
    const operations = { ...this.state.operations, [id]: { ...op, status: 'cancelled' as const } };
    this.state = { ...this.state, operations };
    this.setNotice('plan.cancelled', 'info');
    this.publish();
  }

  deletePlan(id: string): void {
    const operations = { ...this.state.operations };
    delete operations[id];
    this.state = { ...this.state, operations };
    this.publish();
  }

  // ---------------------------------------------------------------------------------------------
  // Armies, commanders and appointments
  // ---------------------------------------------------------------------------------------------
  assignCommander(armyId: string, characterId: string): void {
    const army = this.state.armies[armyId];
    const char = getCharacter(characterId);
    if (!army || !char || char.tag !== army.tag) return;
    this.sendMap('assign_commander', { tag: army.tag, armyId, characterId });
    this.setNotice('army.commanderAssigned', 'good', { name: char.name });
    this.publish(false);
  }

  renameArmy(armyId: string, nameKey: string): void {
    const army = this.state.armies[armyId];
    if (!army) return;
    this.sendMap('rename_army', { tag: army.tag, armyId, nameKey });
  }

  createArmyFromSelection(): string | null {
    const units = this.selectedUnits();
    if (units.length === 0) {
      this.setNotice('army.noUnits', 'warn');
      this.publish(false);
      return null;
    }
    const tag = this.state.activeTag;
    const unitIds = units.map((u) => u.id);
    const appt = activeAppointments(this.state, tag);
    // Pick a commander: the current general unless already commanding another army of this tag.
    let commander = appt.general;
    const busy = new Set(Object.values(this.state.armies).filter((a) => a.tag === tag).map((a) => a.commanderId));
    if (commander && busy.has(commander.id)) {
      commander = appt.defence ?? appt.foreign ?? commander;
    }
    void this.sim.campaign('create_army', { tag, unitIds, commanderId: commander?.id ?? null }).then((ack) => {
      if (!ack.ok) {
        this.setNotice('sys.error', 'bad', { code: ack.code ?? 'reject.unknown' });
        this.publish(false);
        return;
      }
      const id = (ack.result as { id?: string } | undefined)?.id ?? null;
      if (id) {
        this.selectedArmyId = id;
        this.selectedUnitIds = unitIds;
      }
      this.setNotice('army.created', 'good', { name: unitIds.length });
      this.publish(false);
    });
    return null;
  }

  assignSelectionToArmy(armyId: string): void {
    const army = this.state.armies[armyId];
    const units = this.selectedUnits();
    if (!army || units.length === 0 || army.tag !== this.state.activeTag) return;
    this.sendMap('assign_units_to_army', { tag: army.tag, armyId, unitIds: units.map((u) => u.id) });
    this.selectedArmyId = armyId;
    this.setNotice('army.unitsAssigned', 'good', { name: units.length });
    this.publish(false);
  }

  appointMinister(tag: string, role: 'finance' | 'foreign' | 'defence' | 'general', characterId: string): void {
    const char = getCharacter(characterId);
    if (!char || char.tag !== tag) return;
    const appt = { ...(this.state.appointments[tag] ?? {}), [role]: characterId };
    const appointments = { ...this.state.appointments, [tag]: appt };
    this.state = { ...this.state, appointments };
    if (role === 'general') {
      const armyId = `army-${tag}-1`;
      const army = this.state.armies[armyId];
      if (army && army.tag === tag && army.commanderId !== characterId) {
        this.sendMap('assign_commander', { tag, armyId, characterId });
      }
    }
    this.setNotice('government.appointed', 'good', { name: char.name });
    this.publish();
  }

  // ---------------------------------------------------------------------------------------------
  // Construction
  // ---------------------------------------------------------------------------------------------
  startConstruction(kind: ConstructionKind, x: number, y: number, country: WorldCountry | null): string | null {
    const projection = this.projection;
    const def = CONSTRUCTION_BY_KIND.get(kind);
    if (!projection || !def) return null;
    const active = activeCountry(this.state, projection);
    if (!country || country.s !== active.slot) {
      this.setNotice('construct.ownTerritory', 'warn');
      this.publish(false);
      return null;
    }
    const cost = constructionCost(this.state, active.tag, kind);
    if (active.treasury < cost) {
      this.setNotice('construct.noFunds', 'bad');
      this.publish(false);
      return null;
    }
    void this.sim.submit({ action: 'addTreasury', country: active.slot, delta: -cost });
    const id = `con-${active.tag}-${this.seq()}`;
    const project = {
      id, tag: active.tag, kind, nameKey: def.nameKey, x, y, countryId: country.i, costCents: cost,
      startedTick: this.tick, durationTicks: constructionDuration(this.state, active.tag, kind), progress: 0, status: 'building' as const,
    };
    this.state = { ...this.state, seq: this.seq(), constructions: { ...this.state.constructions, [id]: project } };
    this.setNotice('construct.started', 'good', { nameKey: def.nameKey });
    this.publish();
    return id;
  }

  cancelConstruction(id: string): void {
    const p = this.state.constructions[id];
    if (!p || p.status === 'cancelled' || p.status === 'complete') return;
    this.state = { ...this.state, constructions: { ...this.state.constructions, [id]: { ...p, status: 'cancelled' } } };
    this.setNotice('construct.cancelled', 'info');
    this.publish();
  }

  // ---------------------------------------------------------------------------------------------
  // Events
  // ---------------------------------------------------------------------------------------------
  markEventRead(id: string): void {
    const events = this.state.events.map((e) => (e.id === id ? { ...e, read: true } : e));
    this.state = { ...this.state, events };
    this.publish(false);
  }

  resolveEvent(id: string, choiceId: string): void {
    const ev = this.state.events.find((e) => e.id === id);
    if (!ev || ev.resolvedChoice) return;
    const mods = { ...this.state.modifiers };
    if (id.startsWith('evt-campaign-')) {
      if (id.endsWith('-1')) {
        if (choiceId === 'expand') { mods.readinessBonus += 6; mods.constructionSpeedBonus -= 4; }
        else { mods.constructionSpeedBonus += 5; }
      } else if (id.endsWith('-2')) {
        if (choiceId === 'backchannel') { mods.diplomacyBonus += 8; mods.influenceBonus += 5; }
        else { mods.diplomacyBonus += 3; mods.readinessBonus += 2; }
      } else if (id.endsWith('-3')) {
        if (choiceId === 'subsidies') { mods.constructionSpeedBonus += 12; }
        else { mods.constructionSpeedBonus -= 3; mods.readinessBonus += 3; }
      } else if (id.endsWith('-4')) {
        if (choiceId === 'forward') { mods.readinessBonus += 8; mods.diplomacyBonus -= 4; }
        else { mods.readinessBonus += 3; mods.constructionSpeedBonus += 3; }
      }
    } else if (ev.source === 'sim') {
      if (choiceId === 'austerity') { mods.constructionSpeedBonus += 8; mods.readinessBonus -= 4; }
      else if (choiceId === 'stimulus') { mods.readinessBonus += 4; mods.constructionSpeedBonus -= 6; }
      else { mods.diplomacyBonus += 1; }
    }
    const events = this.state.events.map((e) => (e.id === id ? { ...e, resolvedChoice: choiceId, read: true } : e));
    this.state = { ...this.state, events, modifiers: mods };
    this.setNotice('event.resolved', 'info');
    this.publish();
  }

  /** Submit a real simulation command through the authoritative worker channel. */
  submitSim(action: Record<string, string | number> & { action: string }): void {
    void this.sim.submit(action);
  }

  /**
   * Submit a campaign-systems command (force, market, designers, intel, research, events) to the
   * simulation worker. The Rust engine owns validation and state; the refreshed projection flows
   * back through the mirror store.
   */
  async systemCommand(op: string, args: Record<string, unknown> = {}, opts: { refresh?: boolean } = {}): Promise<{ ok: boolean; code?: string }> {
    const ack = await this.sim.campaign(op, args, opts);
    if (!ack.ok) this.setNotice('sys.error', 'bad', { code: ack.code ?? 'reject.unknown' });
    return { ok: ack.ok, code: ack.code };
  }

  // Helpers for panels.
  activeEvents(): CampaignEvent[] {
    return [...this.state.events].reverse();
  }

  unitsOfArmy(armyId: string): Unit[] {
    const army = this.state.armies[armyId];
    if (!army) return [];
    return army.unitIds.map((id) => this.state.units[id]).filter(Boolean);
  }

  activeArmies(tag = this.state.activeTag): Army[] {
    return Object.values(this.state.armies).filter((a) => a.tag === tag);
  }

  armyCommanderName(army: Army): string {
    return armyCommander(this.state, army)?.name ?? '—';
  }
}

export { UNIT_AIR, UNIT_NAVAL, RUS_POL_FRONT_ANCHOR };
