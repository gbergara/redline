// Deterministic default campaign state, persistence and catalogues.

import type { Character, CampaignState, ConstructionKind, Portfolio, Unit, UnitKind } from './types';
import { CAPITALS, NAVAL_ANCHORS, PLAYABLE_TAGS, ARMY_HOME, hash01 } from './geo';
import { charactersOf, roleCharacter } from './roster';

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

function unitSeed(tag: string, idx: number, kind: string): number {
  return hash01(`unit:${tag}:${idx}:${kind}`);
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

function makeUnit(unit: Unit, tag: string, idx: number, kind: UnitKind, x: number, y: number): Unit {
  const r = unitSeed(tag, idx, kind);
  const r2 = unitSeed(tag, idx + 7, kind);
  return {
    ...unit,
    id: `${tag}-${idx}-${kind}`,
    kind,
    nameKey: UNIT_LABEL_KEYS[kind],
    strength: Math.round(78 + r * 16),
    organization: Math.round(74 + r2 * 18),
    supply: Math.round(82 + r * 14),
    experience: Math.round(42 + r2 * 48),
    x, y, homeX: x, homeY: y,
  };
}

function buildCountryUnits(tag: string, slot: number): { units: Unit[]; armyId: string; commanderId: string } {
  const armyId = `army-${tag}-1`;
  const general = roleCharacter(tag, 'general');
  const commanderId = general?.id ?? `${tag}-general`;
  const anchor = ARMY_HOME[tag] ?? CAPITALS[tag] ?? [1024, 512];
  const isFront = tag === 'RUS' || tag === 'POL';
  const units: Unit[] = [];
  const groundKinds: UnitKind[] = ['mbt', 'ifv', 'ifv', 'spg', 'sam', 'truck'];
  if (tag === 'RUS' || tag === 'POL' || tag === 'USA' || tag === 'CHN') groundKinds.push('mbt', 'ifv');
  const offsetGrid: Array<[number, number]> = [
    [-6, -4], [0, -5.5], [6, -4], [-8, 2], [-2, 2.5], [4, 2.5], [9, 2.5], [-11, 6.5],
  ];
  const frontShift = tag === 'RUS' ? [-3.0, -3.2] : tag === 'POL' ? [4.0, 4.2] : [0, 0];
  let idx = 1;
  groundKinds.forEach((kind, i) => {
    const off = offsetGrid[i % offsetGrid.length];
    const spread = isFront ? 0.9 : 0.72;
    const x = anchor[0] + frontShift[0] + off[0] * spread;
    const y = anchor[1] + frontShift[1] + off[1] * spread;
    units.push(makeUnit({} as Unit, tag, idx, kind, x, y));
    unitArmy(units[units.length - 1], armyId, tag, slot);
    idx += 1;
  });
  // Air wing
  (['fighter', 'heli'] as UnitKind[]).forEach((kind, i) => {
    const x = anchor[0] + frontShift[0] + (i === 0 ? 7 : -8) * (isFront ? 0.9 : 0.7);
    const y = anchor[1] + frontShift[1] + (i === 0 ? -9 : -7) * (isFront ? 0.9 : 0.7);
    units.push(makeUnit({} as Unit, tag, idx, kind, x, y));
    unitArmy(units[units.length - 1], armyId, tag, slot);
    idx += 1;
  });
  // Naval picket
  const naval = NAVAL_ANCHORS[tag];
  if (naval) {
    const kinds: UnitKind[] = tag === 'USA' ? ['carrier', 'frigate'] : ['frigate'];
    kinds.forEach((kind) => {
      units.push(makeUnit({} as Unit, tag, idx, kind, naval[0] + (kind === 'carrier' ? 5 : 0), naval[1] + (kind === 'carrier' ? 3 : 0)));
      unitArmy(units[units.length - 1], armyId, tag, slot);
      idx += 1;
    });
  }
  return { units, armyId, commanderId };
}

function unitArmy(unit: Unit, armyId: string, tag: string, slot: number): void {
  unit.armyId = armyId;
  unit.tag = tag;
  unit.slot = slot;
  unit.status = 'idle';
  unit.order = null;
  unit.orderQueue = [];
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
  PLAYABLE_TAGS.forEach((tag, slot) => {
    const { units, armyId, commanderId } = buildCountryUnits(tag, slot);
    state.armies[armyId] = {
      id: armyId,
      tag,
      slot,
      nameKey: 'army.name.first',
      commanderId,
      unitIds: units.map((u) => u.id),
      parentGroupKey: `armyGroup.${tag}`,
    };
    for (const u of units) state.units[u.id] = u;
    state.appointments[tag] = defaultAppointments(tag);
  });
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

export function savePersisted(state: CampaignState): void {
  try {
    const { notice: _notice, ...rest } = state;
    void _notice;
    window.localStorage.setItem(storageKey(state.seed), JSON.stringify(rest));
  } catch {
    // storage may be unavailable; campaign still runs in memory
  }
}

/** Merge a persisted delta onto fresh defaults without losing newly added characters/units. */
export function hydrateCampaign(seed: number): CampaignState {
  const base = createDefaultCampaign(seed);
  const saved = loadPersisted(seed);
  if (!saved) return base;
  const merged: CampaignState = {
    ...base,
    ...saved,
    version: CAMPAIGN_VERSION,
    ready: true,
    modifiers: { ...base.modifiers, ...(saved.modifiers ?? {}) },
    armies: { ...base.armies, ...(saved.armies ?? {}) },
    units: { ...base.units },
    appointments: { ...base.appointments },
    operations: { ...base.operations, ...(saved.operations ?? {}) },
    constructions: { ...base.constructions, ...(saved.constructions ?? {}) },
    events: saved.events ?? [],
    notice: null,
  };
  if (saved.units) {
    for (const [id, u] of Object.entries(saved.units)) {
      if (merged.units[id]) merged.units[id] = { ...merged.units[id], ...u };
    }
  }
  if (saved.appointments) {
    for (const [tag, appt] of Object.entries(saved.appointments)) {
      merged.appointments[tag] = { ...(merged.appointments[tag] ?? {}), ...appt };
    }
  }
  // Make sure army rosters still reference existing units.
  for (const army of Object.values(merged.armies)) {
    army.unitIds = army.unitIds.filter((id) => merged.units[id]);
  }
  return merged;
}

export function rosterFor(stage: 'all' | Portfolio, tag: string): Character[] {
  const list = charactersOf(tag);
  return stage === 'all' ? list : list.filter((c) => c.role === stage);
}

