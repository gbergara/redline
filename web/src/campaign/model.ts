// Deterministic campaign layer catalogues, legacy persistence helpers and TypeScript-owned
// campaign state defaults (plans, construction, dispatches, appointments until C3b).
// Armies, units and map orders are owned by the Rust campaign engine (`redline-campaign` →
// `mapforces`); the store mirrors them from `projection.campaign.map`.

import type { CampaignState, ConstructionKind, Portfolio, UnitKind } from './types';
import { roleCharacter } from './roster';

export const CAMPAIGN_VERSION = 3;
export const STORAGE_PREFIX = 'redline.campaign.v3.';

export interface ConstructionDef {
  kind: ConstructionKind;
  nameKey: string;
  descKey: string;
  costCents: number;
  durationTicks: number;
  effectKey: string;
  icon: 'factory' | 'road' | 'plane' | 'anchor' | 'shield' | 'power' | 'mapPin';
}

export const CONSTRUCTIONS: ConstructionDef[] = [
  { kind: 'infrastructure', nameKey: 'construction.infrastructure', descKey: 'construction.infrastructure.desc', costCents: 40_000_000, durationTicks: 14, effectKey: 'construction.infrastructure.effect', icon: 'road' },
  { kind: 'factory', nameKey: 'construction.factory', descKey: 'construction.factory.desc', costCents: 60_000_000, durationTicks: 21, effectKey: 'construction.factory.effect', icon: 'factory' },
  { kind: 'supply_hub', nameKey: 'construction.supply_hub', descKey: 'construction.supply_hub.desc', costCents: 35_000_000, durationTicks: 10, effectKey: 'construction.supply_hub.effect', icon: 'mapPin' },
  { kind: 'airbase', nameKey: 'construction.airbase', descKey: 'construction.airbase.desc', costCents: 55_000_000, durationTicks: 18, effectKey: 'construction.airbase.effect', icon: 'plane' },
  { kind: 'naval_base', nameKey: 'construction.naval_base', descKey: 'construction.naval_base.desc', costCents: 50_000_000, durationTicks: 18, effectKey: 'construction.naval_base.effect', icon: 'anchor' },
  { kind: 'fortification', nameKey: 'construction.fortification', descKey: 'construction.fortification.desc', costCents: 30_000_000, durationTicks: 8, effectKey: 'construction.fortification.effect', icon: 'shield' },
  { kind: 'power_plant', nameKey: 'construction.power_plant', descKey: 'construction.power_plant.desc', costCents: 70_000_000, durationTicks: 24, effectKey: 'construction.power_plant.effect', icon: 'power' },
];

export const CONSTRUCTION_BY_KIND = new Map(CONSTRUCTIONS.map((c) => [c.kind, c]));

export const UNIT_LABEL_KEYS: Record<UnitKind, string> = {
  mbt: 'gallery.unit.mbt',
  ifv: 'gallery.unit.ifv',
  spg: 'gallery.unit.spg',
  mlrs: 'gallery.unit.mlrs',
  sam: 'gallery.unit.sam',
  truck: 'gallery.unit.truck',
  fighter: 'gallery.unit.fighter',
  heli: 'gallery.unit.heli',
  frigate: 'gallery.unit.frigate',
  carrier: 'gallery.unit.carrier',
  submarine: 'gallery.unit.submarine',
};

export const UNIT_SHORT_KEYS: Record<UnitKind, string> = {
  mbt: 'unit.short.mbt',
  ifv: 'unit.short.ifv',
  spg: 'unit.short.spg',
  mlrs: 'unit.short.mlrs',
  sam: 'unit.short.sam',
  truck: 'unit.short.truck',
  fighter: 'unit.short.fighter',
  heli: 'unit.short.heli',
  frigate: 'unit.short.frigate',
  carrier: 'unit.short.carrier',
  submarine: 'unit.short.submarine',
};

export const UNIT_AIR: UnitKind[] = ['fighter', 'heli'];
export const UNIT_NAVAL: UnitKind[] = ['frigate', 'carrier', 'submarine'];

export function isFriendlyTag(tag: string | null | undefined, activeTag: string): boolean {
  return !!tag && tag === activeTag;
}

export function defaultAppointments(tag: string): CampaignState['appointments'][string] {
  const pick = (role: Portfolio) => roleCharacter(tag, role)?.id;
  return {
    finance: pick('finance'),
    foreign: pick('foreign'),
    defence: pick('defence'),
    general: pick('general'),
  };
}

export function createDefaultCampaign(seed: number): CampaignState {
  const state: CampaignState = {
    version: CAMPAIGN_VERSION,
    seed,
    ready: true,
    lastTick: 0,
    activeTag: 'USA',
    armies: {},
    units: {},
    appointments: {},
    operations: {},
    constructions: {},
    events: [],
    modifiers: { readinessBonus: 0, constructionSpeedBonus: 0, diplomacyBonus: 0, influenceBonus: 0 },
    seq: 1,
    notice: null,
  };
  for (const tag of ['USA', 'CHN', 'RUS', 'DEU', 'JPN', 'GBR', 'FRA', 'IND', 'BRA', 'TUR', 'POL', 'ZAF']) {
    state.appointments[tag] = defaultAppointments(tag);
  }
  // A pre-drafted defensive plan for the Baltic theatre (editable/activatable by the player).
  const plan: CampaignState['operations'][string] = {
    id: 'op-rus-west-1',
    tag: 'RUS',
    nameKey: 'operation.russianShield',
    kind: 'defensive',
    armyIds: ['army-RUS-1'],
    points: [1094, 164, 1100, 172, 1104, 181, 1102, 191],
    objectiveX: 1094,
    objectiveY: 164,
    status: 'draft',
    createdTick: 0,
    progress: 0,
    frontSlot: 0,
  };
  state.operations[plan.id] = plan;
  return state;
}

export function storageKey(seed: number): string {
  return `${STORAGE_PREFIX}${seed}`;
}

export function loadPersisted(seed: number): Partial<CampaignState> | null {
  try {
    const raw = window.localStorage.getItem(storageKey(seed));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<CampaignState>;
    if (parsed.version !== CAMPAIGN_VERSION) return null;
    return parsed;
  } catch {
    return null;
  }
}

/**
 * Persist the TypeScript-owned campaign slice only (plans, construction, dispatches,
 * appointments, modifiers). Map forces, armies and orders live in the sealed Rust snapshot
 * and are never written to localStorage.
 */
export function savePersisted(state: CampaignState): void {
  try {
    const payload: Partial<CampaignState> = {
      version: state.version,
      seed: state.seed,
      ready: state.ready,
      lastTick: state.lastTick,
      activeTag: state.activeTag,
      appointments: state.appointments,
      operations: state.operations,
      constructions: state.constructions,
      events: state.events,
      modifiers: state.modifiers,
      seq: state.seq,
    };
    window.localStorage.setItem(storageKey(state.seed), JSON.stringify(payload));
  } catch {
    // storage may be unavailable; campaign still runs in memory
  }
}

/** Merge a persisted delta onto fresh defaults without restoring Rust-owned map forces. */
export function hydrateCampaign(seed: number): CampaignState {
  const base = createDefaultCampaign(seed);
  const saved = loadPersisted(seed);
  if (!saved) return base;
  const merged: CampaignState = {
    ...base,
    ...saved,
    version: CAMPAIGN_VERSION,
    ready: true,
    // Armies/units are mirrored from the simulation projection; ignore any legacy copies.
    armies: {},
    units: {},
    modifiers: { ...base.modifiers, ...(saved.modifiers ?? {}) },
    appointments: { ...base.appointments },
    operations: { ...base.operations, ...(saved.operations ?? {}) },
    constructions: { ...base.constructions, ...(saved.constructions ?? {}) },
    events: saved.events ?? [],
    notice: null,
  };
  if (saved.appointments) {
    for (const [tag, appt] of Object.entries(saved.appointments)) {
      merged.appointments[tag] = { ...(merged.appointments[tag] ?? {}), ...appt };
    }
  }
  return merged;
}
