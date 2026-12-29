// Campaign-layer types: characters, armies, operational orders, plans, construction and events.
// The simulation remains authoritative for economy, politics, diplomacy and front strengths; this
// layer binds characters and map orders to those authoritative values and persists alongside saves.

import type { Projection } from '../sim/types';
import type { WorldCountry } from '../map/types';

export type Portfolio = 'leader' | 'deputy' | 'finance' | 'foreign' | 'defence' | 'general' | 'opposition';
export type TraitId =
  | 'orator' | 'reformer' | 'pragmatic' | 'organizer' | 'diplomat' | 'intellect' | 'economist'
  | 'technocrat' | 'administrator' | 'defensive' | 'logistician' | 'veteran' | 'aggressive' | 'hardliner'
  | 'opportunist';

export interface CharacterStats {
  econ: number;
  diplo: number;
  mil: number;
  intel: number;
  admin: number;
}

export interface Character {
  id: string;
  tag: string;
  slot: number;
  role: Portfolio;
  name: string;
  title: string;
  age: number;
  sex: 'm' | 'f';
  country: string;
  demonym: string;
  traits: TraitId[];
  stats: CharacterStats;
  key: boolean;
  portrait: string;
  appearance: string;
  personality: string;
  clothing: string;
}

export interface RosterFile {
  schema: number;
  collection: string;
  characters: Character[];
}

export type UnitKind = 'mbt' | 'ifv' | 'spg' | 'mlrs' | 'sam' | 'truck' | 'fighter' | 'heli' | 'frigate' | 'carrier' | 'submarine';
export type UnitStatus = 'idle' | 'moving' | 'attacking' | 'defending' | 'retreating' | 'encircled' | 'low_supply' | 'reinforcing';
export type OrderKind = 'move' | 'attack' | 'defend' | 'hold';

export interface UnitOrder {
  id: string;
  kind: OrderKind;
  targetX: number;
  targetY: number;
  targetTag?: string | null;
  targetCountryId?: number | null;
  path: number[]; // flat design-space coordinates [x,y,x,y...]
  distance: number; // design px
  etaTicks: number;
  startedTick: number;
  frontSlot?: number | null;
  progress: number; // 0..1
}

export interface Unit {
  id: string;
  armyId: string;
  tag: string;
  slot: number;
  kind: UnitKind;
  nameKey: string;
  strength: number; // 0..100
  organization: number; // 0..100
  supply: number; // 0..100
  experience: number; // 0..100
  x: number;
  y: number;
  status: UnitStatus;
  order: UnitOrder | null;
  orderQueue: UnitOrder[];
  homeX: number;
  homeY: number;
}

export interface Army {
  id: string;
  tag: string;
  slot: number;
  nameKey: string;
  commanderId: string;
  unitIds: string[];
  parentGroupKey?: string;
  /** Authoritative readiness (0..100) computed by the Rust campaign engine. */
  readiness?: number;
}

export type OperationKind = 'offensive' | 'defensive' | 'frontline' | 'naval' | 'air';
export type OperationStatus = 'draft' | 'active' | 'completed' | 'cancelled';

export interface OperationPlan {
  id: string;
  tag: string;
  nameKey: string;
  kind: OperationKind;
  armyIds: string[];
  points: number[]; // flat [x,y,...] drawn line or front
  objectiveX: number;
  objectiveY: number;
  status: OperationStatus;
  createdTick: number;
  progress: number;
  frontSlot?: number | null;
  paused?: boolean;
  pausedTicks?: number;
}

export type ConstructionKind = 'infrastructure' | 'factory' | 'airbase' | 'naval_base' | 'fortification' | 'power_plant' | 'supply_hub';

export interface ConstructionProject {
  id: string;
  tag: string;
  kind: ConstructionKind;
  nameKey: string;
  x: number;
  y: number;
  countryId: number | null;
  costCents: number;
  startedTick: number;
  durationTicks: number;
  progress: number;
  status: 'queued' | 'building' | 'complete' | 'cancelled';
}

export type EventKind = 'info' | 'national' | 'diplomatic' | 'military' | 'global' | 'decision';

export interface CampaignEvent {
  id: string;
  tick: number;
  kind: EventKind;
  titleKey: string;
  bodyKey: string;
  tag?: string;
  characterId?: string;
  countryId?: number;
  x?: number;
  y?: number;
  choices?: Array<{ id: string; labelKey: string; effectKey?: string }>;
  resolvedChoice?: string;
  read: boolean;
  source?: 'sim' | 'campaign';
  newsKey?: string;
  labelKey?: string;
  countryTag?: string;
  vars?: Record<string, string | number>;
}

export interface CampaignModifiers {
  readinessBonus: number; // percentage points from decisions / ministers
  constructionSpeedBonus: number; // percent
  diplomacyBonus: number; // abstract points shown in panels
  influenceBonus: number; // percent
}

export interface CampaignState {
  version: number;
  seed: number;
  ready: boolean;
  lastTick: number;
  activeTag: string; // player's selected country tag
  armies: Record<string, Army>;
  units: Record<string, Unit>;
  appointments: Record<string, Partial<Record<'finance' | 'foreign' | 'defence' | 'general', string>>>;
  operations: Record<string, OperationPlan>;
  constructions: Record<string, ConstructionProject>;
  events: CampaignEvent[];
  modifiers: CampaignModifiers;
  /** persistent counter for generated ids */
  seq: number;
  /** UI command feedback for order validation / diplomacy prompts */
  notice: { id: number; key: string; tone: 'info' | 'warn' | 'bad' | 'good'; vars?: Record<string, string | number> } | null;
}

export type InteractionMode = 'default' | 'select' | 'move' | 'attack' | 'frontline' | 'plan' | 'construct' | 'diplomacy';

export interface CampaignSnapshot {
  state: CampaignState;
  projection: Projection | null;
  tick: number;
  selectedUnitIds: string[];
  selectedArmyId: string | null;
  mode: InteractionMode;
  constructionKind: ConstructionKind | null;
  planDraft: number[];
  planKind: OperationKind | null;
  planEditId: string | null;
  hoverUnitId: string | null;
}

export interface MapHit {
  country: WorldCountry | null;
  unitId: string | null;
  mapX: number;
  mapY: number;
}
