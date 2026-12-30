// Character roster accessors and trait metadata.

import rosterData from './roster.json';
import worldLeadersData from './world-leaders.json';
import type { Character, Portfolio, RosterFile, TraitId } from './types';
import type { IconName } from '../ui/icons';

const roster = { ...(rosterData as RosterFile), characters: [...(rosterData as RosterFile).characters] };
roster.characters.push(...((worldLeadersData as RosterFile).characters ?? []));

export const CHARACTERS: Character[] = roster.characters;
const byId = new Map(CHARACTERS.map((c) => [c.id, c]));
const byTag = new Map<string, Character[]>();
for (const c of CHARACTERS) {
  const list = byTag.get(c.tag) ?? [];
  list.push(c);
  byTag.set(c.tag, list);
}

export function getCharacter(id: string | null | undefined): Character | null {
  return id ? byId.get(id) ?? null : null;
}

export function charactersOf(tag: string): Character[] {
  return byTag.get(tag) ?? [];
}

export function roleCharacter(tag: string, role: Portfolio): Character | null {
  return byTag.get(tag)?.find((c) => c.role === role) ?? null;
}

/** Leader for a country at the active historical start: the pack's government.leader id once
 * available, falling back to the base roster leader. */
export function leaderFor(
  tag: string,
  catalogCountry?: { government?: { leader?: string | null } } | null,
): Character | null {
  return getCharacter(catalogCountry?.government?.leader) ?? roleCharacter(tag, 'leader');
}

export function roleTitleKey(role: Portfolio): string {
  return `role.${role}`;
}

export interface TraitDef {
  labelKey: string;
  descKey: string;
  icon: IconName;
}

export const TRAIT_DEFS: Record<TraitId, TraitDef> = {
  orator: { labelKey: 'trait.orator', descKey: 'trait.orator.desc', icon: 'politics' },
  reformer: { labelKey: 'trait.reformer', descKey: 'trait.reformer.desc', icon: 'politics' },
  pragmatic: { labelKey: 'trait.pragmatic', descKey: 'trait.pragmatic.desc', icon: 'gauge' },
  organizer: { labelKey: 'trait.organizer', descKey: 'trait.organizer.desc', icon: 'command' },
  diplomat: { labelKey: 'trait.diplomat', descKey: 'trait.diplomat.desc', icon: 'diplomacy' },
  intellect: { labelKey: 'trait.intellect', descKey: 'trait.intellect.desc', icon: 'gauge' },
  economist: { labelKey: 'trait.economist', descKey: 'trait.economist.desc', icon: 'treasury' },
  technocrat: { labelKey: 'trait.technocrat', descKey: 'trait.technocrat.desc', icon: 'gauge' },
  administrator: { labelKey: 'trait.administrator', descKey: 'trait.administrator.desc', icon: 'command' },
  defensive: { labelKey: 'trait.defensive', descKey: 'trait.defensive.desc', icon: 'war' },
  logistician: { labelKey: 'trait.logistician', descKey: 'trait.logistician.desc', icon: 'war' },
  veteran: { labelKey: 'trait.veteran', descKey: 'trait.veteran.desc', icon: 'war' },
  aggressive: { labelKey: 'trait.aggressive', descKey: 'trait.aggressive.desc', icon: 'war' },
  hardliner: { labelKey: 'trait.hardliner', descKey: 'trait.hardliner.desc', icon: 'crisis' },
  opportunist: { labelKey: 'trait.opportunist', descKey: 'trait.opportunist.desc', icon: 'diplomacy' },
};

export const PORTFOLIOS: Portfolio[] = ['leader', 'deputy', 'finance', 'foreign', 'defence', 'general', 'opposition'];
export const CABINET_KEYS = ['finance', 'foreign', 'defence'] as const;
export type CabinetKey = (typeof CABINET_KEYS)[number];

export function statsTotal(c: Character): number {
  return c.stats.econ + c.stats.diplo + c.stats.mil + c.stats.intel + c.stats.admin;
}

export function characterBioKey(c: Character): string {
  return `bio.${c.role}`;
}
