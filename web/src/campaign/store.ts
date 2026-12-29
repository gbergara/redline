// CampaignStore — thin projection adapter over the simulation-owned campaign layer.
// `redline-campaign` owns armies/units/orders, operational plans, the construction queue,
// illustrated dispatches, cabinet appointments and modifiers; this store mirrors read-only
// `projection.campaign` slices and keeps only view state (selection, hover, mode, plan draft,
// notice). It never writes campaign data to localStorage; legacy keys are ignored.

import type { Projection } from '../sim/types';
import type { NewsEntry, MirrorStore } from '../sim/mirror';
import type { WorldCountry } from '../map/types';
import {
  activeAppointments, activeCountry, areFriendly, hostileFront,
} from './logic';
import type {
  Army, CampaignEvent, CampaignMirror, CampaignSnapshot, ConstructionKind, ConstructionProject, InteractionMode,
  OperationKind, OperationPlan, Unit,
} from './types';
import { getCharacter } from './roster';

export interface OrderResult {
  ok: boolean;
  code?: string;
  targetTag?: string | null;
  noticeKey?: string;
}

function emptyMirror(): CampaignMirror {
  return {
    ready: true,
    activeTag: 'USA',
    armies: {},
    units: {},
    appointments: {},
    operations: {},
    constructions: {},
    events: [],
    modifiers: { readinessBonus: 0, constructionSpeedBonus: 0, diplomacyBonus: 0, influenceBonus: 0 },
    notice: null,
  };
}

export class CampaignStore {
  private sim: MirrorStore;
  private state: CampaignMirror;
  private seed = 42;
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
  private planEditId: string | null = null;
  private hoverUnitId: string | null = null;
  private sentNews = new Set<string>();
  private lastSelectedSlot = -1;

  constructor(sim: MirrorStore) {
    this.sim = sim;
    this.state = emptyMirror();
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
      planEditId: this.planEditId,
      hoverUnitId: this.hoverUnitId,
    };
  }

  private publish(): void {
    this.rebuildSnap();
    for (const l of this.listeners) l();
  }

  private setNotice(key: string, tone: 'info' | 'warn' | 'bad' | 'good' = 'info', vars?: Record<string, string | number>): void {
    this.state = { ...this.state, notice: { id: (this.state.notice?.id ?? 0) + 1, key, tone, vars } };
  }

  notify(key: string, tone: 'info' | 'warn' | 'bad' | 'good' = 'info', vars?: Record<string, string | number>): void {
    this.setNotice(key, tone, vars);
    this.publish();
  }

  dismissNotice(): void {
    if (!this.state.notice) return;
    this.state = { ...this.state, notice: null };
    this.publish();
  }


  /** Send one authoritative campaign command to the worker. Errors surface as a notice. */
  private sendMap(op: string, args: Record<string, unknown>): void {
    void this.sim.campaign(op, args).then((ack) => {
      if (!ack.ok) {
        this.setNotice('sys.error', 'bad', { code: ack.code ?? 'reject.unknown' });
        this.publish();
      }
    });
  }

  // ---------------------------------------------------------------------------------------------
  // Simulation synchronisation
  // ---------------------------------------------------------------------------------------------
  sync(projection: Projection | null, tick: number, seed: number, selectedSlot: number, news: NewsEntry[]): void {
    if (!projection) {
      if (this.projection !== null) { this.projection = null; this.publish(); }
      return;
    }
    const projectionChanged = this.projection !== projection;
    let dirty = false;
    if (seed !== this.seed) {
      this.seed = seed;
      this.state = emptyMirror();
      this.sentNews = new Set();
      this.selectedUnitIds = [];
      this.selectedArmyId = null;
      this.mode = 'default';
      this.planDraft = [];
      this.planKind = null;
      this.constructionKind = null;
      dirty = true;
    }
    this.tick = tick;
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
    // Mirror every simulation-owned campaign slice; the UI store keeps only view state.
    const camp = projection.campaign;
    if (camp && (projectionChanged || dirty || this.state.units !== camp.map?.units)) {
      this.state = {
        ...this.state,
        ready: true,
        units: (camp.map?.units ?? {}) as unknown as Record<string, Unit>,
        armies: (camp.map?.armies ?? {}) as unknown as Record<string, Army>,
        appointments: (camp.appointments ?? {}) as CampaignMirror['appointments'],
        operations: (camp.operations ?? {}) as unknown as Record<string, OperationPlan>,
        constructions: (camp.constructions ?? {}) as unknown as Record<string, ConstructionProject>,
        events: (camp.dispatches ?? []) as unknown as CampaignEvent[],
        modifiers: camp.modifiers ?? this.state.modifiers,
      };
      if (this.planEditId && !this.state.operations[this.planEditId]) {
        this.planEditId = null;
        if (this.mode === 'plan') this.mode = 'default';
        this.planDraft = [];
        this.planKind = null;
      }
      dirty = true;
    }
    this.projection = projection;
    this.forwardNews(news);
    if (dirty) this.publish();
    else {
      this.rebuildSnap();
      // Panels read the systems projection from here: a new projection (even without a tick)
      // must re-render subscribers.
      if (projectionChanged) for (const l of this.listeners) l();
    }
  }


  /** Forward qualifying simulated-news entries to the Rust dispatch archive (idempotent). */
  private forwardNews(news: NewsEntry[]): void {
    for (const n of news) {
      const isCrisis = n.key === 'news.crisis.fired' || n.key === 'news.crisis.alt';
      const isTemplate = n.key === 'news.template';
      const isUn = n.key.startsWith('news.un.');
      const isOccupied = n.key === 'news.occupied';
      if (!isCrisis && !isTemplate && !isUn && !isOccupied) continue;
      const id = `news-${n.id}-${n.key}`;
      if (this.sentNews.has(id)) continue;
      this.sentNews.add(id);
      if (this.state.events.some((e) => e.id === id)) continue;
      this.sendMap('ingest_news', {
        newsId: n.id,
        tick: n.tick,
        key: n.key,
        labelKey: n.labelKey ?? null,
        countryTag: n.countryTag ?? null,
        vars: n.vars ?? null,
      });
    }
  }

  // ---------------------------------------------------------------------------------------------
  // Selection, modes and interaction (view state only)
  // ---------------------------------------------------------------------------------------------
  setMode(mode: InteractionMode, constructionKind?: ConstructionKind | null): void {
    this.mode = mode;
    this.constructionKind = mode === 'construct' ? (constructionKind ?? this.constructionKind ?? 'infrastructure') : null;
    this.planDraft = [];
    this.planKind = mode === 'plan' ? 'offensive' : mode === 'frontline' ? 'frontline' : null;
    this.planEditId = null;
    this.publish();
  }

  setConstructionKind(kind: ConstructionKind): void {
    this.mode = 'construct';
    this.constructionKind = kind;
    this.planDraft = [];
    this.publish();
  }

  selectUnit(id: string, additive = false): void {
    const unit = this.state.units[id];
    if (!unit) return;
    if (unit.tag !== this.state.activeTag) {
      this.setNotice('order.notYourUnit', 'warn');
      this.publish();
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
    this.publish();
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
    this.publish();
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
      this.publish();
      return;
    }
    this.selectedArmyId = armyId;
    this.selectedUnitIds = [...army.unitIds];
    this.publish();
  }

  clearSelection(): void {
    this.selectedUnitIds = [];
    this.selectedArmyId = null;
    this.publish();
  }

  setHoverUnit(id: string | null): void {
    if (this.hoverUnitId === id) return;
    this.hoverUnitId = id;
    this.publish();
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
      this.publish();
      return { ok: false, code: 'noSelection' };
    }
    const targetTag = targetCountry?.t ?? null;
    const targetSlot = targetCountry && targetCountry.s >= 0 ? targetCountry.s : null;
    const tx = Math.round(x * 1000);
    const ty = Math.round(y * 1000);
    const unitIds = units.map((u) => u.id);
    if (kind === 'move') {
      const friendly = targetCountry === null || areFriendly(projection, active.slot, targetSlot);
      if (!friendly) {
        this.setNotice('order.noAccess', 'warn', { country: targetTag ?? '' });
        this.publish();
        return { ok: false, code: 'notFriendly', targetTag };
      }
      void this.sim.campaign('issue_order', {
        tag: active.tag, unitIds, kind: 'move', x: tx, y: ty,
        targetTag, targetCountryId: targetCountry?.i ?? null, queue: !!opts.queue,
      }).then((ack) => {
        if (!ack.ok) {
          this.setNotice('sys.error', 'bad', { code: ack.code ?? 'reject.unknown' });
        } else {
          const eta = Number((ack.result as { eta?: number } | undefined)?.eta ?? 0);
          this.setNotice('order.moveIssued', 'good', { count: units.length, eta });
        }
        this.publish();
      });
      return { ok: true };
    }
    // Attack: the simulation validates the order and, on acceptance, pushes the real front
    // posture through the engine command queue (GameSession::submit → SetFrontPosture).
    const front = hostileFront(projection, active.slot, targetSlot);
    if (!front) {
      this.setNotice('order.notAtWar', 'warn', { country: targetTag ?? '' });
      this.publish();
      return { ok: false, code: 'notAtWar', targetTag };
    }
    void this.sim.campaign('issue_order', {
      tag: active.tag, unitIds, kind: 'attack', x: tx, y: ty,
      targetTag, targetCountryId: targetCountry?.i ?? null, frontSlot: front.slot, queue: !!opts.queue,
    }).then((ack) => {
      if (!ack.ok) {
        this.setNotice('sys.error', 'bad', { code: ack.code ?? 'reject.unknown' });
      } else {
        const eta = Number((ack.result as { eta?: number } | undefined)?.eta ?? 0);
        this.setNotice('order.attackIssued', 'good', { count: units.length, eta, country: targetTag ?? '' });
      }
      this.publish();
    });
    return { ok: true };
  }

  issueImmediate(kind: 'defend' | 'hold'): void {
    const units = this.selectedUnits();
    if (units.length === 0) {
      this.setNotice('order.noSelection', 'warn');
      this.publish();
      return;
    }
    this.sendMap('immediate_order', { tag: this.state.activeTag, unitIds: units.map((u) => u.id), kind });
    this.setNotice(kind === 'defend' ? 'order.defendIssued' : 'order.holdIssued', 'info', { count: units.length });
    this.publish();
  }

  cancelOrders(): void {
    const units = this.selectedUnits();
    if (units.length === 0) return;
    this.sendMap('cancel_orders', { tag: this.state.activeTag, unitIds: units.map((u) => u.id) });
    this.setNotice('order.cancelled', 'info', { count: units.length });
    this.publish();
  }

  // ---------------------------------------------------------------------------------------------
  // Plans / frontline drawing (draft points are view state; plans live in Rust)
  // ---------------------------------------------------------------------------------------------
  addPlanPoint(x: number, y: number): void {
    this.planDraft = [...this.planDraft, x, y];
    this.publish();
  }

  undoPlanPoint(): void {
    if (this.planDraft.length >= 2) {
      this.planDraft = this.planDraft.slice(0, -2);
      this.publish();
    }
  }

  cancelPlanDraft(): void {
    const wasEdit = this.planEditId !== null;
    this.planDraft = [];
    this.planKind = null;
    this.planEditId = null;
    if (this.mode === 'plan' || this.mode === 'frontline') this.mode = 'default';
    if (wasEdit) this.setNotice('plan.editCancelled', 'info');
    this.publish();
  }

  /** Start editing a draft or paused active plan's axis directly on the map. */
  editOperation(id: string): boolean {
    const op = this.state.operations[id];
    if (!op) return false;
    if (op.tag !== this.state.activeTag) {
      this.setNotice('plan.notYours', 'warn');
      this.publish();
      return false;
    }
    if (op.status !== 'draft' && !(op.status === 'active' && op.paused)) {
      this.setNotice('plan.activeEdit', 'warn');
      this.publish();
      return false;
    }
    this.planEditId = id;
    this.planKind = op.kind;
    this.planDraft = [...op.points];
    this.mode = 'plan';
    this.publish();
    return true;
  }

  finishPlan(): void {
    if (this.planDraft.length < 4) {
      this.setNotice('plan.tooShort', 'warn');
      this.publish();
      return;
    }
    const points: number[] = [];
    for (let i = 0; i + 1 < this.planDraft.length; i += 2) {
      points.push(Math.round(this.planDraft[i] * 1000), Math.round(this.planDraft[i + 1] * 1000));
    }
    const editingId = this.planEditId;
    if (editingId) {
      const op = this.state.operations[editingId];
      if (!op) {
        this.planEditId = null;
        this.planDraft = [];
        this.planKind = null;
        this.mode = 'default';
        this.publish();
        return;
      }
      this.sendMap('update_plan', { id: editingId, points });
      this.planEditId = null;
      this.planDraft = [];
      this.planKind = null;
      this.mode = 'default';
      this.setNotice('plan.updated', 'good');
      this.publish();
      return;
    }
    const tag = this.state.activeTag;
    const kind: OperationKind = this.planKind ?? 'offensive';
    const armyIds = this.selectedArmyId ? [this.selectedArmyId] : [...new Set(this.selectedUnits().map((u) => u.armyId))];
    const fallbackArmy = Object.values(this.state.armies).find((a) => a.tag === tag);
    const front = this.projection?.fronts.find((f) => {
      const a = this.projection?.countries.find((c) => c.slot === f.a)?.tag;
      const b = this.projection?.countries.find((c) => c.slot === f.b)?.tag;
      return a === tag || b === tag;
    });
    const resolvedArmies = armyIds.length ? armyIds : fallbackArmy ? [fallbackArmy.id] : [];
    this.sendMap('create_plan', { tag, kind, points, armyIds: resolvedArmies, frontSlot: front?.slot ?? null });
    this.planDraft = [];
    this.planKind = null;
    this.mode = 'default';
    this.setNotice('plan.created', 'good');
    this.publish();
  }

  updatePlanArmies(id: string, armyIds: string[]): void {
    const op = this.state.operations[id];
    if (!op || op.tag !== this.state.activeTag) return;
    if (op.status !== 'draft' && !(op.status === 'active' && op.paused)) {
      this.setNotice('plan.activeEdit', 'warn');
      this.publish();
      return;
    }
    this.sendMap('update_plan', { id, armyIds });
    this.setNotice('plan.updated', 'good');
    this.publish();
  }

  pauseOperation(id: string): void {
    const op = this.state.operations[id];
    if (!op || op.tag !== this.state.activeTag || op.status !== 'active') return;
    this.sendMap('pause_plan', { id });
    this.setNotice('plan.pausedNotice', 'info');
    this.publish();
  }

  resumeOperation(id: string): void {
    const op = this.state.operations[id];
    if (!op || op.tag !== this.state.activeTag || op.status !== 'active') return;
    this.sendMap('resume_plan', { id });
    this.setNotice('plan.resumed', 'good');
    this.publish();
  }

  activateOperation(id: string): void {
    const op = this.state.operations[id];
    if (!op) return;
    if (op.tag !== this.state.activeTag) {
      this.setNotice('plan.notYours', 'warn');
      this.publish();
      return;
    }
    if (op.armyIds.length === 0) {
      this.setNotice('plan.noArmy', 'warn');
      this.publish();
      return;
    }
    let moved = 0;
    for (const armyId of op.armyIds) {
      const army = this.state.armies[armyId];
      if (!army) continue;
      moved += army.unitIds.filter((uid) => this.state.units[uid]).length;
    }
    this.sendMap('activate_plan', { id });
    this.setNotice('plan.activated', 'good', { count: moved });
    this.publish();
  }

  cancelOperation(id: string): void {
    const op = this.state.operations[id];
    if (!op || op.status === 'cancelled') return;
    this.sendMap('cancel_plan', { id });
    if (this.planEditId === id) {
      this.planEditId = null;
      this.planDraft = [];
      this.planKind = null;
      if (this.mode === 'plan') this.mode = 'default';
    }
    this.setNotice('plan.cancelled', 'info');
    this.publish();
  }

  deletePlan(id: string): void {
    if (!this.state.operations[id]) return;
    this.sendMap('delete_plan', { id });
    if (this.planEditId === id) {
      this.planEditId = null;
      this.planDraft = [];
      this.planKind = null;
      if (this.mode === 'plan') this.mode = 'default';
    }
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
    this.publish();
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
      this.publish();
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
        this.publish();
        return;
      }
      const id = (ack.result as { id?: string } | undefined)?.id ?? null;
      if (id) {
        this.selectedArmyId = id;
        this.selectedUnitIds = unitIds;
      }
      this.setNotice('army.created', 'good', { name: unitIds.length });
      this.publish();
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
    this.publish();
  }

  appointMinister(tag: string, role: 'finance' | 'foreign' | 'defence' | 'general', characterId: string): void {
    const char = getCharacter(characterId);
    if (!char || char.tag !== tag) return;
    this.sendMap('appoint_minister', { tag, role, characterId });
    this.setNotice('government.appointed', 'good', { name: char.name });
    this.publish();
  }

  // ---------------------------------------------------------------------------------------------
  // Construction
  // ---------------------------------------------------------------------------------------------
  startConstruction(kind: ConstructionKind, x: number, y: number, country: WorldCountry | null): string | null {
    const projection = this.projection;
    if (!projection) return null;
    const active = activeCountry(this.state, projection);
    if (!country || country.s !== active.slot) {
      this.setNotice('construct.ownTerritory', 'warn');
      this.publish();
      return null;
    }
    const catalog = projection.campaign?.constructionCatalog?.[active.tag] ?? [];
    const def = catalog.find((d) => d.kind === kind);
    if (!def) return null;
    if (active.treasury < def.costCents) {
      this.setNotice('construct.noFunds', 'bad');
      this.publish();
      return null;
    }
    this.sendMap('start_construction', {
      tag: active.tag, kind,
      x: Math.round(x * 1000), y: Math.round(y * 1000),
      territorySlot: country.s, countryId: country.i,
    });
    this.setNotice('construct.started', 'good', { nameKey: def.nameKey });
    this.publish();
    return null;
  }

  cancelConstruction(id: string): void {
    const p = this.state.constructions[id];
    if (!p || p.status === 'cancelled' || p.status === 'complete') return;
    this.sendMap('cancel_construction', { id });
    this.setNotice('construct.cancelled', 'info');
    this.publish();
  }

  // ---------------------------------------------------------------------------------------------
  // Dispatches / illustrated events
  // ---------------------------------------------------------------------------------------------
  markEventRead(id: string): void {
    const ev = this.state.events.find((e) => e.id === id);
    if (!ev || ev.read) return;
    this.sendMap('mark_dispatch_read', { event: id });
  }

  resolveEvent(id: string, choiceId: string): void {
    const ev = this.state.events.find((e) => e.id === id);
    if (!ev || ev.resolvedChoice) return;
    this.sendMap('resolve_dispatch', { event: id, choice: choiceId });
    this.setNotice('event.resolved', 'info');
    this.publish();
  }

  /** Submit a real simulation command through the authoritative worker channel. */
  async submitSim(action: Record<string, string | number> & { action: string }): Promise<{ ok: boolean; code?: string }> {
    const ack = await this.sim.submit(action);
    if (ack.ok) await this.sim.refreshProjection();
    return { ok: ack.ok, code: ack.code };
  }

  /**
   * Submit a campaign-systems command (force, market, designers, intel, research, events) to the
   * simulation worker. The Rust engine owns validation and state; the refreshed projection flows
   * back through the mirror store.
   */
  /** Advance simulation time through the same mirror store the map controls use (tutorial/steps). */
  async advance(ticks = 1): Promise<void> {
    await this.sim.advance(ticks);
  }

  async systemCommand(op: string, args: Record<string, unknown> = {}, opts: { refresh?: boolean } = {}): Promise<{ ok: boolean; code?: string }> {
    const ack = await this.sim.campaign(op, args, opts);
    if (!ack.ok) this.setNotice('sys.error', 'bad', { code: ack.code ?? 'reject.unknown' });
    return { ok: ack.ok, code: ack.code };
  }

}

