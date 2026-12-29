// Pure campaign formulas shared by the store and UI: alliances, readiness, movement speed,
// construction pricing, operational supply radius and trait effects.

import type { Projection } from '../sim/types';
import type { Army, CampaignMirror, Character, TraitId, Unit, UnitKind } from './types';
import { getCharacter, roleCharacter } from './roster';

export function activeSlotFor(state: CampaignMirror, projection: Projection): number {
  return projection.countries.find((c) => c.tag === state.activeTag)?.slot ?? 0;
}

export function activeCountry(state: CampaignMirror, projection: Projection) {
  return projection.countries.find((c) => c.tag === state.activeTag) ?? projection.countries[0];
}

export function countryBySlot(projection: Projection, slot: number) {
  return projection.countries.find((c) => c.slot === slot);
}

export function countryByTag(projection: Projection, tag: string) {
  return projection.countries.find((c) => c.tag === tag);
}

/** Two playable powers are friendly when aligned in the same bloc or NATO programme. */
export function areFriendly(projection: Projection, activeSlot: number, targetSlot: number | null | undefined): boolean {
  if (targetSlot === null || targetSlot === undefined) return false;
  if (activeSlot === targetSlot) return true;
  const nato = projection.nato.members;
  if (nato.includes(activeSlot) && nato.includes(targetSlot)) return true;
  for (const bloc of projection.blocs) {
    if (bloc.members.includes(activeSlot) && bloc.members.includes(targetSlot) && bloc.tag !== 'UN') return true;
  }
  return false;
}

export interface HostileFront {
  slot: number;
  a: number;
  b: number;
  posture: number;
  status: number;
}

export function hostileFront(projection: Projection, activeSlot: number, targetSlot: number | null | undefined): HostileFront | null {
  if (targetSlot === null || targetSlot === undefined || targetSlot === activeSlot) return null;
  const f = projection.fronts.find(
    (x) => (x.a === activeSlot && x.b === targetSlot) || (x.a === targetSlot && x.b === activeSlot),
  );
  if (!f) return null;
  return { slot: f.slot, a: f.a, b: f.b, posture: f.posture, status: f.status };
}

export function activeAppointments(state: CampaignMirror, tag: string): Record<'finance' | 'foreign' | 'defence' | 'general', Character | null> {
  const a = state.appointments[tag] ?? {};
  return {
    finance: getCharacter(a.finance) ?? roleCharacter(tag, 'finance'),
    foreign: getCharacter(a.foreign) ?? roleCharacter(tag, 'foreign'),
    defence: getCharacter(a.defence) ?? roleCharacter(tag, 'defence'),
    general: getCharacter(a.general) ?? roleCharacter(tag, 'general'),
  };
}

export function hasTrait(c: Character | null | undefined, trait: TraitId): boolean {
  return !!c && c.traits.includes(trait);
}

export function armyCommander(state: CampaignMirror, army: Army): Character | null {
  const appt = state.appointments[army.tag] ?? {};
  return getCharacter(army.commanderId) ?? getCharacter(appt.general) ?? roleCharacter(army.tag, 'general');
}

export function unitKindSpeed(kind: UnitKind): number {
  switch (kind) {
    case 'fighter': return 4.4;
    case 'heli': return 3.0;
    case 'frigate': return 1.9;
    case 'carrier': return 1.5;
    case 'submarine': return 1.6;
    case 'truck': return 1.75;
    default: return 1.35;
  }
}

export function commanderSpeedMul(commander: Character | null): number {
  let mul = 1;
  if (hasTrait(commander, 'logistician')) mul += 0.16;
  if (hasTrait(commander, 'aggressive')) mul += 0.10;
  if (hasTrait(commander, 'defensive')) mul -= 0.06;
  if (hasTrait(commander, 'veteran')) mul += 0.05;
  return Math.max(0.7, mul);
}

export function unitSpeed(state: CampaignMirror, unit: Unit): number {
  const army = state.armies[unit.armyId];
  const commander = army ? armyCommander(state, army) : null;
  return unitKindSpeed(unit.kind) * commanderSpeedMul(commander);
}

/** Supply 0..100 for display: unit supply blended with nearby completed supply infrastructure. */
export function unitSupply(state: CampaignMirror, unit: Unit): number {
  let supply = unit.supply;
  for (const p of Object.values(state.constructions)) {
    if (p.tag !== unit.tag || p.status !== 'complete') continue;
    const d = Math.hypot(p.x - unit.x, p.y - unit.y);
    if (p.kind === 'supply_hub' && d < 32) supply += 12 * (1 - d / 32);
    if (p.kind === 'infrastructure' && d < 48) supply += 6 * (1 - d / 48);
  }
  return Math.max(0, Math.min(100, Math.round(supply)));
}

export function unitStatusKey(unit: Unit, supply: number): string {
  if (supply < 32 && unit.status !== 'moving' && unit.status !== 'attacking') return 'status.lowSupply';
  return `status.${unit.status}`;
}

/** Army readiness is computed authoritatively in Rust (`mapforces::army_readiness`) and
 * projected on the army mirror alongside its commander, units and appointments/modifiers. */
export function armyReadiness(_state: CampaignMirror, army: Army): number {
  return typeof army.readiness === 'number' ? army.readiness : 0;
}

export function armyStrength(state: CampaignMirror, army: Army): { strength: number; organization: number; supply: number; experience: number; count: number } {
  const units = army.unitIds.map((id) => state.units[id]).filter(Boolean);
  if (units.length === 0) return { strength: 0, organization: 0, supply: 0, experience: 0, count: 0 };
  const avg = (fn: (u: Unit) => number) => Math.round(units.reduce((s, u) => s + fn(u), 0) / units.length);
  return {
    strength: avg((u) => u.strength),
    organization: avg((u) => u.organization),
    supply: avg((u) => unitSupply(state, u)),
    experience: avg((u) => u.experience),
    count: units.length,
  };
}

export function traitEffectLines(character: Character, state: CampaignMirror): Array<{ trait: TraitId; value: string; key: string }> {
  void state;
  const lines: Array<{ trait: TraitId; value: string; key: string }> = [];
  for (const tr of character.traits) {
    let value = '';
    if (tr === 'logistician') value = '+16%';
    else if (tr === 'aggressive') value = '+10%';
    else if (tr === 'defensive') value = '−6%';
    else if (tr === 'veteran') value = '+5%';
    else if (tr === 'economist') value = '−10%';
    else if (tr === 'technocrat') value = '−5%';
    else if (tr === 'organizer') value = '+4';
    else if (tr === 'reformer') value = '−4%';
    lines.push({ trait: tr, value, key: `trait.${tr}` });
  }
  return lines;
}
