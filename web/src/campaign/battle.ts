// Battle readability model: derives a 0–100 projected advantage, trend and factor breakdown from
// the simulation-owned front projection. No authoritative state lives here — every input is read
// from the worker projection (strength, supply, posture, country readiness and campaign forces).

import type { CampaignProjection, FormationView, MapArmyView, MapUnitView } from './systems/types';
import type { Projection, CountryProjection, FrontProjection, StateProjection } from '../sim/types';
import { getCharacter, roleCharacter } from './roster';
import type { Character } from './types';

export type BattleSide = 'attacker' | 'defender' | 'observer';
export type BattleRating = 'winning' | 'contested' | 'losing';
export type BattleFactorId = 'strength' | 'supply' | 'readiness' | 'posture' | 'reserves';

export interface BattleFactor {
  id: BattleFactorId;
  /** Value for the attacker and defender side, in display units (percent, bps or raw points). */
  a: number;
  b: number;
  /** Which side this factor favours, or even when within a tiny margin. */
  favours: 'attacker' | 'defender' | 'even';
  /** Relative pull of this factor on the balance (0..1, for sorting / subtle bars). */
  pull: number;
}

export interface BattleAssessment {
  front: FrontProjection;
  tagA: string;
  tagB: string;
  slotA: number;
  slotB: number;
  /** Projected advantage (0..100) from the selected country's perspective (attacker if observer). */
  advantage: number;
  /** Projected attacker advantage (0..100) regardless of perspective. */
  attackerAdvantage: number;
  perspective: BattleSide;
  rating: BattleRating;
  /** -1 worsening, 0 steady, +1 improving (compared with the previous projection state). */
  trend: -1 | 0 | 1;
  effA: number;
  effB: number;
  readinessA: number;
  readinessB: number;
  postureModifierBps: number;
  defenderBonusBps: number;
  factors: BattleFactor[];
  /** Highest-impact factor explaining the current balance. */
  leadFactor: BattleFactor;
  divisionsA: number;
  divisionsB: number;
  formationsA: number;
  formationsB: number;
  equippedA: number;
  equippedB: number;
  readinessFormationA: number;
  readinessFormationB: number;
  airPowerA: number;
  airPowerB: number;
  attritionPressureA: number;
  attritionPressureB: number;
  stateA: StateProjection | undefined;
  stateB: StateProjection | undefined;
  unitsA: MapUnitView[];
  unitsB: MapUnitView[];
  armiesA: MapArmyView[];
  armiesB: MapArmyView[];
  commanderA: Character | null;
  commanderB: Character | null;
}

// Mirrors crates/redline-rules/src/war.rs (WAR.POSTURE / WAR.COMBAT_DAY constants) for a
// read-only display projection. The simulation remains the single owner of combat resolution.
export const POSTURE_MODIFIER_BPS = [1_000, 2_000, 1_500, -2_000, 0] as const;
export const POSTURE_SUPPLY_DRAIN_BPS = [50, 200, 150, 25, 0] as const;
export const DEFENDER_BONUS_BPS = 1_000;
export const ATTRITION_DIV_ATTACKER = 250;
export const ATTRITION_DIV_DEFENDER = 200;

interface HistoryEntry { raw: number; trend: number; sig: string }
const history = new Map<string, HistoryEntry>();
const cache = new Map<string, BattleAssessment>();

export function clearBattleCache(): void { history.clear(); cache.clear(); }

const clamp100 = (n: number): number => Math.max(0, Math.min(100, Math.round(n)));

function sideForSlot(front: FrontProjection, slot: number): BattleSide {
  if (slot === front.a) return 'attacker';
  if (slot === front.b) return 'defender';
  return 'observer';
}

function countrySlot(projection: Projection, slot: number): CountryProjection | undefined {
  return projection.countries.find((c) => c.slot === slot);
}

function tagOf(projection: Projection, slot: number): string {
  return projection.countries.find((c) => c.slot === slot)?.tag ?? `#${slot}`;
}

function countryCampaign(camp: CampaignProjection | undefined, tag: string) {
  return camp?.countries?.[tag];
}

function sideForces(camp: CampaignProjection | undefined, tag: string) {
  const map = camp?.map;
  const armies = Object.values(map?.armies ?? {}).filter((a) => a.tag === tag).sort((a, b) => a.id.localeCompare(b.id));
  const units = Object.values(map?.units ?? {}).filter((u) => u.tag === tag).sort((a, b) => a.id.localeCompare(b.id));
  const formations: FormationView[] = countryCampaign(camp, tag)?.formations ?? [];
  const equipped = formations.filter((f) => f.readiness.fullyEquipped).length;
  const avgFormationReadiness = formations.length
    ? Math.round(formations.reduce((n, f) => n + f.readiness.readiness, 0) / formations.length)
    : 0;
  const view = countryCampaign(camp, tag);
  const airPower = (view?.missionPower?.['equipment.fighter'] ?? 0) + (view?.missionPower?.['equipment.helicopter'] ?? 0);
  return { armies, units, formations, equipped, avgFormationReadiness, airPower };
}

function commanderFor(camp: CampaignProjection | undefined, tag: string, armies: MapArmyView[]): Character | null {
  const appointed = getCharacter(camp?.appointments?.[tag]?.general);
  if (appointed) return appointed;
  for (const a of armies) {
    const c = getCharacter(a.commanderId);
    if (c) return c;
  }
  return roleCharacter(tag, 'general');
}

function pickLead(factors: BattleFactor[]): BattleFactor {
  const decided = factors.filter((f) => f.favours !== 'even');
  const pool = decided.length > 0 ? decided : factors;
  return pool.reduce((best, f) => (f.pull > best.pull ? f : best), pool[0]);
}

/**
 * Compute the projected battle assessment for one front. `activeSlot` is the player's selected
 * country slot so advantage/trend are always presented as "your projected advantage" for the
 * player, while the attacker/defender identities remain explicit.
 */
export function battleAssessment(projection: Projection, front: FrontProjection, activeSlot: number | null | undefined): BattleAssessment {
  const camp = projection.campaign;
  const tagA = tagOf(projection, front.a);
  const tagB = tagOf(projection, front.b);
  const perspective = activeSlot === null || activeSlot === undefined ? 'observer' : sideForSlot(front, activeSlot);
  const countryA = countrySlot(projection, front.a);
  const countryB = countrySlot(projection, front.b);
  const readinessA = countryA?.readinessBps ?? 10_000;
  const readinessB = countryB?.readinessBps ?? 10_000;
  const postureBps = POSTURE_MODIFIER_BPS[front.posture] ?? 1_000;
  const sig = [
    front.slot, front.a, front.b, front.strengthA, front.strengthB, front.supplyA, front.supplyB,
    front.reservesA, front.reservesB, front.posture, front.status, readinessA, readinessB,
  ].join('|');

  const cacheKey = `${front.slot}:${front.a}:${front.b}:${front.strengthA}:${front.strengthB}:${front.supplyA}:${front.supplyB}:${front.posture}:${readinessA}:${readinessB}:${activeSlot ?? 'x'}`;
  const cached = cache.get(cacheKey);
  if (cached) return cached;

  const supA = Math.max(0, Math.min(10_000, front.supplyA)) / 10_000;
  const supB = Math.max(0, Math.min(10_000, front.supplyB)) / 10_000;
  const strA = Math.max(0, Math.min(10_000, front.strengthA)) / 10_000;
  const strB = Math.max(0, Math.min(10_000, front.strengthB)) / 10_000;
  const readyA = Math.max(0, Math.min(10_000, readinessA)) / 10_000;
  const readyB = Math.max(0, Math.min(10_000, readinessB)) / 10_000;
  const attMod = (10_000 + postureBps) / 10_000;
  const defMod = (10_000 + DEFENDER_BONUS_BPS) / 10_000;
  const effA = strA * supA * attMod * readyA;
  const effB = strB * supB * defMod * readyB;
  const total = effA + effB;
  const rawAttacker = total > 0 ? (effA / total) * 100 : 50;
  const attackerAdvantage = clamp100(rawAttacker);

  const key = `${front.slot}:${front.a}:${front.b}`;
  const prev = history.get(key);
  let trendRaw = 0;
  if (prev && prev.sig !== sig) {
    const delta = rawAttacker - prev.raw;
    trendRaw = delta >= 0.5 ? 1 : delta <= -0.5 ? -1 : 0;
  }
  history.set(key, { raw: rawAttacker, trend: prev && prev.sig !== sig ? trendRaw : (prev?.trend ?? 0), sig });
  const trend: -1 | 0 | 1 = (perspective === 'defender' ? -trendRaw : trendRaw) as -1 | 0 | 1;
  const advantage = perspective === 'defender' ? clamp100(100 - rawAttacker) : attackerAdvantage;
  const rating: BattleRating = advantage >= 60 ? 'winning' : advantage <= 40 ? 'losing' : 'contested';

  const compare = (id: BattleFactorId, a: number, b: number, scale: number): BattleFactor => {
    const diff = a - b;
    const favours = Math.abs(diff) < Math.max(1, scale * 0.05) ? 'even' : diff > 0 ? 'attacker' : 'defender';
    const denom = Math.max(1, Math.abs(a) + Math.abs(b));
    return { id, a, b, favours, pull: Math.abs(diff) / denom };
  };
  const modA = 10_000 + postureBps;
  const modB = 10_000 + DEFENDER_BONUS_BPS;
  const factors: BattleFactor[] = [
    compare('strength', front.strengthA, front.strengthB, 10_000),
    compare('supply', front.supplyA, front.supplyB, 10_000),
    compare('readiness', readinessA, readinessB, 10_000),
    { id: 'posture', a: modA, b: modB, favours: modA > modB ? 'attacker' : modA < modB ? 'defender' : 'even', pull: Math.abs(modA - modB) / Math.max(1, modA + modB) },
    compare('reserves', front.reservesA, front.reservesB, 4_000),
  ];
  // Weight factor pulls by how strongly each enters the effective-power product; keep ordering
  // intuitive: the highest relative gap plus posture baseline drives the explanation.
  const weights: Record<BattleFactorId, number> = { strength: 1.15, supply: 1.05, readiness: 1.0, posture: 1.1, reserves: 0.55 };
  for (const f of factors) f.pull *= weights[f.id];
  factors.sort((a, b) => b.pull - a.pull || a.id.localeCompare(b.id));

  const fa = sideForces(camp, tagA);
  const fb = sideForces(camp, tagB);
  const attPressure = effA > 0 ? (effB / (ATTRITION_DIV_ATTACKER * 10_000)) * 100 : 0;
  const defPressure = effB > 0 ? (effA / (ATTRITION_DIV_DEFENDER * 10_000)) * 100 : 0;

  const result: BattleAssessment = {
    front,
    tagA,
    tagB,
    slotA: front.a,
    slotB: front.b,
    advantage,
    attackerAdvantage,
    perspective,
    rating,
    trend,
    effA,
    effB,
    readinessA,
    readinessB,
    postureModifierBps: postureBps,
    defenderBonusBps: DEFENDER_BONUS_BPS,
    factors,
    leadFactor: pickLead(factors),
    divisionsA: fa.units.length || fa.armies.reduce((n, a) => n + a.unitIds.length, 0),
    divisionsB: fb.units.length || fb.armies.reduce((n, a) => n + a.unitIds.length, 0),
    formationsA: fa.formations.length,
    formationsB: fb.formations.length,
    equippedA: fa.equipped,
    equippedB: fb.equipped,
    readinessFormationA: fa.avgFormationReadiness,
    readinessFormationB: fb.avgFormationReadiness,
    airPowerA: fa.airPower,
    airPowerB: fb.airPower,
    attritionPressureA: attPressure,
    attritionPressureB: defPressure,
    stateA: projection.states.find((s) => s.slot === front.stateA),
    stateB: projection.states.find((s) => s.slot === front.stateB),
    unitsA: fa.units,
    unitsB: fb.units,
    armiesA: fa.armies,
    armiesB: fb.armies,
    commanderA: commanderFor(camp, tagA, fa.armies),
    commanderB: commanderFor(camp, tagB, fb.armies),
  };
  // Bounded cache: clear stale front keys when a new campaign/front set appears.
  if (cache.size > 64) cache.clear();
  cache.set(cacheKey, result);
  return result;
}

/** White-box factor sentence data used by tooltips and the inspector. */
export function factorValues(f: BattleFactor): { a: string; b: string; kind: 'pct' | 'bps' | 'points' } {
  if (f.id === 'strength' || f.id === 'supply' || f.id === 'readiness') {
    return { a: `${Math.round(f.a / 100)}%`, b: `${Math.round(f.b / 100)}%`, kind: 'pct' };
  }
  if (f.id === 'posture') {
    return { a: `${f.a >= 10_000 ? '+' : ''}${((f.a - 10_000) / 100).toFixed(0)}%`, b: `${f.b >= 10_000 ? '+' : ''}${((f.b - 10_000) / 100).toFixed(0)}%`, kind: 'pct' };
  }
  return { a: `${Math.round(f.a)}`, b: `${Math.round(f.b)}`, kind: 'points' };
}
