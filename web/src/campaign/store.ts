// CampaignStore — the player-facing campaign layer above the authoritative simulation.
// It owns characters' appointments, armies, map orders, plans, construction queue and events,
// persists them alongside saves, derives operational effects from real simulation projections,
// and submits real simulation commands for front posture and treasury spending.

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
  Army, CampaignEvent, CampaignSnapshot, CampaignState, ConstructionKind, InteractionMode, OperationKind, OrderKind,
  Unit, UnitOrder,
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
    const projectionChanged = this.projection !== projection;
    this.projection = projection;
    this.tick = tick;
    this.refreshFromProjection(projection);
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
    const units = { ...state.units };
    let changed = false;
    for (const [id, u] of Object.entries(units)) {
      if (!u.order) continue;
      changed = true;
      const started = u.order.startedTick;
      const elapsed = tick - started;
      const eta = Math.max(1, u.order.etaTicks);
      if (u.order.kind === 'move' || u.order.kind === 'attack') {
        const progress = Math.min(1, elapsed / eta);
        if (progress >= 1) {
          const arrived: Unit = { ...u, x: u.order.targetX, y: u.order.targetY, order: null, status: u.order.kind === 'attack' ? 'attacking' : 'idle' };
          if (u.orderQueue.length > 0) {
            const [next, ...rest] = u.orderQueue;
            const startedOrder = this.startOrder(arrived, next.kind, next.targetX, next.targetY, tick + deltaTicks, next.targetTag, next.targetCountryId, next.frontSlot);
            units[id] = { ...arrived, order: startedOrder, orderQueue: rest, status: 'moving' };
          } else {
            units[id] = arrived;
          }
          // Update any active operations expecting this unit.
          if (u.order.kind === 'attack') {
            const opId = Object.keys(state.operations).find((oid) => state.operations[oid].status === 'active' && state.operations[oid].armyIds.includes(u.armyId));
            if (opId) state.operations = { ...state.operations, [opId]: { ...state.operations[opId], progress: 1, status: 'completed' } };
          }
        } else {
          const pos = pointAlongPath(u.order.path, progress);
          units[id] = { ...u, x: pos.x, y: pos.y, status: u.order.kind === 'attack' && progress > 0.78 ? 'attacking' : 'moving', order: { ...u.order, progress } };
        }
      }
    }
    // Advance operations and construction.
    const operations = { ...state.operations };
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
      this.state = { ...state, lastTick: tick, units, operations, constructions };
    } else {
      this.state = { ...state, lastTick: tick };
    }
  }

  private startOrder(unit: Unit, kind: OrderKind, tx: number, ty: number, startedTick: number, targetTag?: string | null, targetCountryId?: number | null, frontSlot?: number | null): UnitOrder {
    const speed = Math.max(0.4, unitSpeed(this.state, unit));
    const path = makeRoute(unit.x, unit.y, tx, ty, 0.10, 16);
    const distance = routeLength(path);
    const eta = Math.max(1, Math.ceil(distance / speed));
    return {
      id: `ord-${this.seq()}-${Math.round(tx)}-${Math.round(ty)}`,
      kind, targetX: tx, targetY: ty, targetTag: targetTag ?? null, targetCountryId: targetCountryId ?? null,
      path, distance, etaTicks: eta, startedTick, frontSlot: frontSlot ?? null, progress: 0,
    };
  }

  private refreshFromProjection(projection: Projection): void {
    const state = this.state;
    const units = { ...state.units };
    let changed = false;
    for (const front of projection.fronts) {
      const tagA = projection.countries.find((c) => c.slot === front.a)?.tag;
      const tagB = projection.countries.find((c) => c.slot === front.b)?.tag;
      for (const unit of Object.values(units)) {
        let frontSupply: number | null = null;
        if (tagA && unit.tag === tagA) frontSupply = Math.round((front.supplyA / 10000) * 100);
        else if (tagB && unit.tag === tagB) frontSupply = Math.round((front.supplyB / 10000) * 100);
        if (frontSupply === null) continue;
        const nextSupply = Math.max(5, Math.min(100, Math.round(unit.supply * 0.55 + frontSupply * 0.45)));
        if (nextSupply !== unit.supply) { units[unit.id] = { ...unit, supply: nextSupply }; changed = true; }
      }
    }
    if (changed) this.state = { ...state, units };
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
    if (kind === 'move') {
      const friendly = targetCountry === null || areFriendly(projection, active.slot, targetSlot);
      if (!friendly) {
        this.setNotice('order.noAccess', 'warn', { country: targetTag ?? '' });
        this.publish(false);
        return { ok: false, code: 'notFriendly', targetTag };
      }
      const anchor = targetCountry ? [targetCountry.l[0] / 10, targetCountry.l[1] / 10] : [x, y];
      // Move to the clicked point if it lies inside the target country; otherwise its label anchor.
      const targetX = x, targetY = y;
      void anchor;
      const nextUnits = { ...this.state.units };
      let eta = 1;
      units.forEach((u, idx) => {
        const spread = (idx - (units.length - 1) / 2) * 3.2;
        const tx = Math.max(8, Math.min(2040, targetX + spread));
        const ty = Math.max(8, Math.min(1016, targetY + (idx % 2 ? 2.6 : -2.2)));
        const startedTick = this.tick;
        const order = this.startOrder(u, 'move', tx, ty, startedTick, targetTag, targetCountry?.i ?? null, null);
        eta = order.etaTicks;
        if (opts.queue) {
          const queued = [order];
          if (u.order) {
            nextUnits[u.id] = { ...u, orderQueue: [...u.orderQueue, ...queued] };
          } else {
            nextUnits[u.id] = { ...u, order, status: 'moving' };
          }
        } else {
          nextUnits[u.id] = { ...u, order, orderQueue: [], status: 'moving' };
        }
      });
      this.state = { ...this.state, units: nextUnits };
      this.setNotice('order.moveIssued', 'good', { count: units.length, eta });
      this.publish();
      return { ok: true };
    }
    // Attack
    const front = hostileFront(projection, active.slot, targetSlot);
    if (!front) {
      this.setNotice('order.notAtWar', 'warn', { country: targetTag ?? '' });
      this.publish(false);
      return { ok: false, code: 'notAtWar', targetTag };
    }
    const nextUnits = { ...this.state.units };
    let eta = 1;
    units.forEach((u, idx) => {
      const spread = (idx - (units.length - 1) / 2) * 3.2;
      const tx = Math.max(8, Math.min(2040, x + spread));
      const ty = Math.max(8, Math.min(1016, y + (idx % 2 ? 2.4 : -2.4)));
      const order = this.startOrder(u, 'attack', tx, ty, this.tick, targetTag, targetCountry?.i ?? null, front.slot);
      eta = order.etaTicks;
      if (opts.queue && u.order) {
        nextUnits[u.id] = { ...u, orderQueue: [...u.orderQueue, order] };
      } else {
        nextUnits[u.id] = { ...u, order, orderQueue: [], status: 'moving' };
      }
    });
    this.state = { ...this.state, units: nextUnits };
    // Real simulation consequence: push the front's posture through the command channel.
    void this.sim.submit({ action: 'setFrontPosture', front: front.slot, posture: 1 });
    this.setNotice('order.attackIssued', 'good', { count: units.length, eta, country: targetTag ?? '' });
    this.publish();
    return { ok: true };
  }

  issueImmediate(kind: 'defend' | 'hold'): void {
    const units = this.selectedUnits();
    if (units.length === 0) {
      this.setNotice('order.noSelection', 'warn');
      this.publish(false);
      return;
    }
    const nextUnits = { ...this.state.units };
    for (const u of units) {
      const order: UnitOrder = {
        id: `ord-hold-${this.seq()}-${u.id}`, kind, targetX: u.x, targetY: u.y, path: [u.x, u.y, u.x, u.y],
        distance: 0, etaTicks: 0, startedTick: this.tick, progress: 1, targetTag: null,
      };
      nextUnits[u.id] = { ...u, order, orderQueue: [], status: kind === 'defend' ? 'defending' : 'idle' };
    }
    this.state = { ...this.state, units: nextUnits };
    this.setNotice(kind === 'defend' ? 'order.defendIssued' : 'order.holdIssued', 'info', { count: units.length });
    this.publish();
  }

  cancelOrders(): void {
    const units = this.selectedUnits();
    if (units.length === 0) return;
    const nextUnits = { ...this.state.units };
    for (const u of units) nextUnits[u.id] = { ...u, order: null, orderQueue: [], status: 'idle' };
    this.state = { ...this.state, units: nextUnits };
    this.setNotice('order.cancelled', 'info', { count: units.length });
    this.publish();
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
    const nextUnits = { ...this.state.units };
    let moved = 0;
    for (const armyId of op.armyIds) {
      const army = this.state.armies[armyId];
      if (!army) continue;
      for (const uid of army.unitIds) {
        const u = nextUnits[uid];
        if (!u) continue;
        const idx = moved;
        const tx = Math.max(8, Math.min(2040, op.objectiveX + (idx - 2) * 2.4));
        const ty = Math.max(8, Math.min(1016, op.objectiveY + (idx % 2 ? 2 : -2)));
        const order = this.startOrder(u, op.kind === 'defensive' ? 'defend' : 'attack', tx, ty, this.tick, null, null, op.frontSlot ?? null);
        if (op.kind === 'defensive') {
          nextUnits[uid] = { ...u, order, orderQueue: [], status: 'defending' };
        } else {
          nextUnits[uid] = { ...u, order, orderQueue: [], status: 'moving' };
        }
        moved += 1;
      }
    }
    const operations = { ...this.state.operations, [id]: { ...op, status: 'active' as const, progress: 0, createdTick: this.tick } };
    this.state = { ...this.state, units: nextUnits, operations };
    if (op.frontSlot !== null && op.frontSlot !== undefined) {
      void this.sim.submit({ action: 'setFrontPosture', front: op.frontSlot, posture: op.kind === 'defensive' ? 0 : 1 });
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
    const armies = { ...this.state.armies, [armyId]: { ...army, commanderId: characterId } };
    this.state = { ...this.state, armies };
    this.setNotice('army.commanderAssigned', 'good', { name: char.name });
    this.publish();
  }

  renameArmy(armyId: string, nameKey: string): void {
    const army = this.state.armies[armyId];
    if (!army) return;
    this.state = { ...this.state, armies: { ...this.state.armies, [armyId]: { ...army, nameKey } } };
    this.publish();
  }

  createArmyFromSelection(): string | null {
    const units = this.selectedUnits();
    if (units.length === 0) {
      this.setNotice('army.noUnits', 'warn');
      this.publish(false);
      return null;
    }
    const tag = this.state.activeTag;
    const slot = units[0].slot;
    const id = `army-${tag}-${this.seq()}`;
    const appt = activeAppointments(this.state, tag);
    // Pick a commander: the current general unless already commanding another army of this tag.
    let commander = appt.general;
    const busy = new Set(Object.values(this.state.armies).filter((a) => a.tag === tag).map((a) => a.commanderId));
    if (commander && busy.has(commander.id)) {
      commander = appt.defence ?? appt.foreign ?? commander;
    }
    const armies = { ...this.state.armies };
    const nextUnits = { ...this.state.units };
    // Remove from existing rosters.
    for (const a of Object.values(armies)) {
      if (a.tag !== tag) continue;
      const remaining = a.unitIds.filter((uid) => !units.some((u) => u.id === uid));
      if (remaining.length !== a.unitIds.length) armies[a.id] = { ...a, unitIds: remaining };
    }
    for (const u of units) nextUnits[u.id] = { ...u, armyId: id };
    armies[id] = {
      id, tag, slot, nameKey: 'army.name.new', commanderId: commander?.id ?? `${tag}-general`,
      unitIds: units.map((u) => u.id), parentGroupKey: `armyGroup.${tag}`,
    };
    this.state = { ...this.state, seq: this.seq(), armies, units: nextUnits };
    this.selectedArmyId = id;
    this.selectedUnitIds = units.map((u) => u.id);
    this.setNotice('army.created', 'good', { name: units.length });
    this.publish();
    return id;
  }

  assignSelectionToArmy(armyId: string): void {
    const army = this.state.armies[armyId];
    const units = this.selectedUnits();
    if (!army || units.length === 0 || army.tag !== this.state.activeTag) return;
    const armies = { ...this.state.armies };
    const nextUnits = { ...this.state.units };
    for (const a of Object.values(armies)) {
      if (a.tag !== army.tag) continue;
      const remaining = a.unitIds.filter((uid) => !units.some((u) => u.id === uid));
      if (remaining.length !== a.unitIds.length) armies[a.id] = { ...a, unitIds: remaining };
    }
    for (const u of units) nextUnits[u.id] = { ...u, armyId: armyId };
    armies[armyId] = { ...armies[armyId], unitIds: [...new Set([...armies[armyId].unitIds, ...units.map((u) => u.id)])] };
    this.state = { ...this.state, armies, units: nextUnits };
    this.selectedArmyId = armyId;
    this.setNotice('army.unitsAssigned', 'good', { name: units.length });
    this.publish();
  }

  appointMinister(tag: string, role: 'finance' | 'foreign' | 'defence' | 'general', characterId: string): void {
    const char = getCharacter(characterId);
    if (!char || char.tag !== tag) return;
    const appt = { ...(this.state.appointments[tag] ?? {}), [role]: characterId };
    const appointments = { ...this.state.appointments, [tag]: appt };
    let armies = this.state.armies;
    if (role === 'general') {
      armies = { ...armies };
      for (const army of Object.values(armies)) {
        if (army.tag === tag && army.commanderId !== characterId) {
          // Reassign only the first army to the new chief; keep others' commanders if any.
          if (army.id === `army-${tag}-1`) armies[army.id] = { ...army, commanderId: characterId };
        }
      }
    }
    this.state = { ...this.state, appointments, armies };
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

function pointAlongPath(path: number[], fraction: number): { x: number; y: number } {
  const total = path.length;
  if (total < 4) return { x: path[0] ?? 0, y: path[1] ?? 0 };
  const segs = total / 2 - 1;
  const pos = Math.max(0, Math.min(1, fraction)) * segs;
  const i = Math.min(segs - 1, Math.floor(pos));
  const t = pos - i;
  const x0 = path[i * 2], y0 = path[i * 2 + 1], x1 = path[(i + 1) * 2], y1 = path[(i + 1) * 2 + 1];
  return { x: x0 + (x1 - x0) * t, y: y0 + (y1 - y0) * t };
}

export { UNIT_AIR, UNIT_NAVAL, RUS_POL_FRONT_ANCHOR };
