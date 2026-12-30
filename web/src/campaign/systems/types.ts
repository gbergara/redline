// Read-only view types for the campaign systems projection produced by the Rust engine
// (`crates/redline-campaign/src/projection.rs`). The UI only ever sees this projection and sends
// commands through the worker; it never owns authoritative campaign state.

export interface CampaignProjection {
  loaded: boolean;
  today?: string;
  tick?: number;
  seed?: number;
  stateVersion?: number;
  packId?: string;
  startDate?: string;
  latestHistoricalDate?: string;
  baseStartDate?: string;
  supportedStarts?: Array<{ date: string; latestHistoricalDate: string }>;
  catalog?: CampaignCatalog;
  countries?: Record<string, CountrySystemsView>;
  templates?: Record<string, TemplateView>;
  intel?: Record<string, AgencyView>;
  events?: { eligible: Record<string, string[]>; resolved: Record<string, string> };
  log?: Array<{ tick: number; tag: string | null; key: string; vars: Record<string, string> }>;
  /** Simulation-owned map forces: armies, unit counters and map orders (C3a). */
  map?: MapForcesView;
  /** C3b: Rust-owned appointments, plans, construction queue, dispatches and modifiers. */
  appointments?: Record<string, Partial<Record<'finance' | 'foreign' | 'defence' | 'general', string>>>;
  operations?: Record<string, OperationView>;
  constructions?: Record<string, ConstructionView>;
  constructionCatalog?: Record<string, ConstructionTypeView[]>;
  dispatches?: DispatchView[];
  modifiers?: { readinessBonus: number; constructionSpeedBonus: number; diplomacyBonus: number; influenceBonus: number };
}

export interface OperationView {
  id: string;
  tag: string;
  nameKey: string;
  kind: string;
  armyIds: string[];
  points: number[];
  objectiveX: number;
  objectiveY: number;
  status: string;
  createdTick: number;
  progress: number;
  frontSlot: number | null;
}

export interface ConstructionView {
  id: string;
  tag: string;
  kind: string;
  nameKey: string;
  x: number;
  y: number;
  countryId: number | null;
  costCents: number;
  startedTick: number;
  durationTicks: number;
  progress: number;
  status: string;
}

export interface ConstructionTypeView {
  kind: string;
  nameKey: string;
  descKey: string;
  effectKey: string;
  icon: string;
  costCents: number;
  durationTicks: number;
}

export interface DispatchView {
  id: string;
  tick: number;
  kind: string;
  titleKey: string;
  bodyKey: string;
  tag?: string;
  characterId?: string;
  countryId?: number;
  x?: number;
  y?: number;
  choices: Array<{ id: string; labelKey: string; effectKey?: string | null }>;
  resolvedChoice?: string | null;
  read: boolean;
  source?: string;
  newsKey?: string;
  labelKey?: string;
  countryTag?: string;
  vars?: Record<string, string | number>;
}

export interface MapOrderView {
  id: string;
  kind: 'move' | 'attack' | 'defend' | 'hold';
  targetX: number;
  targetY: number;
  targetTag: string | null;
  targetCountryId: number | null;
  path: number[];
  distance: number;
  etaTicks: number;
  startedTick: number;
  frontSlot: number | null;
  progress: number;
}

export interface MapUnitView {
  id: string;
  armyId: string;
  tag: string;
  slot: number;
  kind: string;
  nameKey: string;
  strength: number;
  organization: number;
  supply: number;
  experience: number;
  x: number;
  y: number;
  status: string;
  order: MapOrderView | null;
  orderQueue: MapOrderView[];
  homeX: number;
  homeY: number;
}

export interface MapArmyView {
  id: string;
  tag: string;
  slot: number;
  nameKey: string;
  commanderId: string;
  unitIds: string[];
  parentGroupKey?: string | null;
  readiness?: number;
}

export interface MapForcesView {
  activeTag: string;
  armies: Record<string, MapArmyView>;
  units: Record<string, MapUnitView>;
}

export interface CampaignCatalog {
  equipment: Record<string, EquipmentView>;
  categories: Record<string, { id: string; nameKey: string; branch: string }>;
  techs: Array<{ id: string; nameKey: string; summaryKey: string; year: number; days: number; prerequisites: string[]; unlocks: string[] }>;
  designerCategories: Array<{ category: string; categoryNameKey: string; slots: string[]; modules: ModuleView[] }>;
  designers: Array<DesignerView>;
  unitTypes: Record<string, UnitTypeView>;
  offers: Array<{ id: string; nameKey: string; seller: string; model: string; quantity: number; condition: string; unitPriceCents: number; currency: string; availableFrom: string; leadDays: number; lotSize: number; lotIntervalDays: number; embargoedTo: string[] }>;
  missions: Array<{ id: string; nameKey: string; descriptionKey: string; domain: string; durationDays: number; costCents: number; exposureBps: number }>;
  funding: Array<{ level: number; nameKey: string; dailyCostCents: number; successBonusBps: number }>;
  agencies: Array<{ id: string; nameKey: string; country: string }>;
  decisions: Array<{ id: string; nameKey: string; descriptionKey: string; countries?: string[]; availableFrom: string; costCents: number; cooldownDays: number }>;
  events: Array<{ id: string; nameKey: string; bodyKey: string; kind: string; dateFrom: string; dateTo: string; choices: Array<{ id: string; labelKey: string }> }>;
  paths: PathCatalogView[];
  strategic?: StrategicCatalogView;
  countries: Array<{ tag: string; nameKey: string; startDate: string; start: { population: number; gdpMusd: number }; government: { leader: string; partyKey?: string; ideologyKey?: string; termEnd: string | null }; researchSlots?: number; indicators?: Record<string, number>; parties?: Array<{ nameKey: string; ideologyKey: string; role: string }>; regions?: Array<{ nameKey: string; typeKey: string; population: number; gdpShareBps: number; industry: string[]; energy: string[]; resources: string[]; agriculture: string[]; ports: number; airports: number; railKm: number; supplyHubs: number; armyBases: number; airBases: number; navalBases: number }>; dataStatus: Record<string, string>; sources?: Array<{ ref: string; status: string }> }>;
}

export interface EquipmentView {
  id: string; nameKey: string; category: string; origin: string; introduced: string; requiresTech?: string | null;
  costCents: number; buildDays: number; upkeepCentsPerDay: number; fuelLitresPerDay: number; crew: number;
  stats: Record<string, number>; source: { ref: string; status: string };
  /** Derived design-revision equipment model (`design:<id>`); dynamic entries are registered at runtime. */
  dynamic?: boolean; designId?: string; revision?: number; ownerTag?: string; label?: string;
}

export interface ModuleView {
  id: string; nameKey: string; slot: string; weight: number; availableFrom: string; requiresTech: string | null; effects: Record<string, number>;
}

export interface PlatformView {
  id: string; nameKey: string; baseModel: string; maxWeight: number; baseStats: Record<string, number>;
  slots: string[]; allowedModules: string[];
}

export interface DesignerView {
  id: string; nameKey: string; country: string; category: string; requiresTech: string | null; capacity: number; platforms: PlatformView[];
}

export interface UnitTypeView {
  id: string; nameKey: string; branch: string; requiresTech?: string | null; personnel: number;
  equipment: Array<{ category: string; count: number }>;
  fuelLitresPerDay: number; supplyTonsPerDay: number; trainingDays: number; baseCostCents: number;
  mobility: { speedKmh: number; mode: string };
  combat: { attack: number; defense: number; breakthrough: number }; tags: string[];
}

export interface PathEffectView { type: string; value?: unknown; key?: string | null; days?: number | null }
export interface PathPrereqView { techs: string[]; flags: string[]; flagsAbsent: string[]; budgetCents: number | null; availableFrom: string | null; dateTo: string | null }
export interface PathStepCatalogView {
  id: string; nameKey: string; durationDays: number; costCents: number;
  prerequisites: PathPrereqView; next: string[]; effects: PathEffectView[]; weight: number;
}
export interface PathCatalogView { id: string; country: string; nameKey: string; aiWeight: number; steps: PathStepCatalogView[] }
export interface PathActiveStepView {
  id: string; nameKey: string; startedTick: number; elapsedDays: number; durationDays: number;
  remainingDays: number; progressBps: number; costCents: number; effects: PathEffectView[];
}
export interface PathOptionView { id: string; nameKey: string; durationDays: number; costCents: number; effects: PathEffectView[]; blocked: string | null }
export interface PathView {
  id: string; nameKey: string; status: 'available' | 'active' | 'awaiting' | 'completed';
  startedTick: number | null; completedTick: number | null; completedSteps: string[];
  activeStep: PathActiveStepView | null; options: PathOptionView[];
}

export interface ReadinessCause { key: string; penalty: number; value?: number; outstanding?: number }
export interface ReadinessCategory { category: string; required: number; assigned: number; short: number; pending: number }
export interface ReadinessView {
  readiness: number; equipmentPenalty: number; supplyPenalty: number; fuelPenalty: number; trainingPenalty: number; modifierBonus: number;
  causes: ReadinessCause[]; categories: ReadinessCategory[]; fullyEquipped: boolean;
}

export interface FormationView {
  id: string; nameKey: string | null; customName?: string | null; templateId: string; templateRev: number;
  equipment: Record<string, Record<string, number>>; training: number; supply: number; fuel: number;
  required: Record<string, number>; pending: Record<string, number>; readiness: ReadinessView;
  /** Budget cost in cents to refill supply and fuel to 100 (`resupply_formation`). */
  resupplyCostCents?: number;
}

export interface DesignView {
  id: string; designerId: string; platformId: string; category: string; modules: Record<string, string>;
  rev: number; label: string; baseDesignId: string | null;
  stats: { stats: Record<string, number>; costCents: number; buildDays: number; upkeepCentsPerDay: number; totalWeight: number };
  status: string; createdTick: number; exportable: boolean; produced: number; missionPower: number;
  /** Dynamic model id of this revision (`design:<designId>`). */
  modelId?: string;
  /** Stockpile/catalog model id produced by this revision (base model when unmodified). */
  producedModelId?: string;
}

export interface LineView {
  id: string; designId: string; unitsPerWeek: number; allocatedUnitsPerWeek: number;
  efficiencyBps: number; efficiency: number; forecastUnitsPerWeek: number; forecastCostCents: number;
  active: boolean; startedTick: number; produced: number; paidCents: number;
}

export interface IndustrialView {
  baseCapacity: number; factoryCount: number; supplyHubCount: number; buildingCapacity: number;
  capacity: number; requestedCapacity: number; allocatedCapacity: number; capacityUseBps: number;
}

export interface ContractView {
  id: string; offerId: string; sellerTag: string; buyerTag: string; modelId: string; category: string; qty: number;
  unitPriceCents: number; totalCents: number; paidCents: number; refundedCents: number; sellerReceivedCents: number;
  reservedQty: number;
  shipments: Array<{ index: number; qty: number; dueTick: number; status: string; deliveredTick: number | null }>;
  status: string; createdTick: number; destinationFormationId: string | null;
  designExport?: boolean;
  distanceKm?: number; routeDays?: number; transportDelayDays?: number; transportStartTick?: number;
  riskBps?: number; insured?: boolean; insuranceCents?: number; lostQty?: number; lostValueCents?: number;
}

export interface OfferView {
  id: string; nameKey: string; seller: string; model: string; category: string; quantity: number; remaining: number;
  stockOnHand: number; sellable: number; condition: string; unitPriceCents: number; currency: string;
  leadDays: number; lotSize: number; lotIntervalDays: number; embargoed: boolean; affordable: boolean; availableFrom: string;
  distanceKm?: number; routeDays?: number; effectiveLeadDays?: number; transportWaitDays?: number;
  sellerCapacity?: number; sellerUsed?: number; buyerCapacity?: number; buyerUsed?: number;
  riskBps?: number; insuranceRateBps?: number; insuranceEstimateCents?: number; atWar?: boolean;
  /** Design-export offer: targeted at one buyer, no seller stock reserved; delivery builds the derived model. */
  designExport?: boolean; designId?: string | null; buyerTag?: string | null;
}

export interface DesignExportView {
  id: string; nameKey: string; designId: string | null; model: string; category: string;
  buyerTag: string | null; quantity: number; remaining: number; unitPriceCents: number; currency: string;
  availableFrom: string; leadDays: number; lotSize: number; lotIntervalDays: number; activeContracts: number;
}

export interface ElectionView {
  tick: number; date: string; approvalBps: number; outcome: string; stabilityDeltaBps: number;
}

export interface PoliticsView {
  approvalBps: number; nextElectionTick: number; nextElectionDate: string;
  lastElectionTick: number | null; lastElectionOutcome: string | null; lastElectionApprovalBps: number | null;
  lastRallyTick: number | null; rallyCostCents: number; rallyCooldownDays: number;
  rallyCooldownRemaining: number; rallyApprovalBps: number; elections: ElectionView[];
}

export interface StrategicAirDefenceView {
  id: string; nameKey: string; model: string; rangeKm: number; interceptionBps: number;
  costCents: number; buildDays: number; source: { ref: string; status: string };
}
export interface StrategicMissileView {
  id: string; nameKey: string; summaryKey: string; rangeKm: number; damageBps: number;
  evasionBps: number; costCents: number; buildDays: number; launchWindowDays: number;
  source: { ref: string; status: string };
}
export interface StrategicSatelliteView {
  id: string; nameKey: string; summaryKey: string; launchCostCents: number; launchDays: number;
  reconBonusBps: number; networkBonusBps: number; visibilityBonusBps: number; maxActive: number;
  source: { ref: string; status: string };
}
export interface StrategicCatalogView {
  airDefence: StrategicAirDefenceView[];
  missiles: StrategicMissileView[];
  satellites: StrategicSatelliteView[];
}
export interface StrategicOrderView {
  id: string; kind: string; itemId: string; qty: number; startedTick: number; dueTick: number;
}
export interface StrategicLaunchView {
  id: string; programId: string; startedTick: number; dueTick: number; status: string;
}
export interface StrategicStrikeView {
  id: string; tick: number; attacker: string; target: string; weaponId: string; qty: number;
  intercepted: number; hits: number; interceptionBps: number; damageBps: number; stabilityDeltaBps: number;
}
export interface StrategicCountryView {
  airDefence: Record<string, number>;
  missiles: Record<string, number>;
  satellites: Record<string, number>;
  orders: StrategicOrderView[];
  launches: StrategicLaunchView[];
  strikes: StrategicStrikeView[];
  interception: Array<{ missile: string; chanceBps: number }>;
  reconBonusBps: number;
  networkBonusBps: number;
  visibilityBonusBps: number;
  satelliteCount: number;
  lastLaunchTick: number | null;
  launchWindowDays: Record<string, number>;
}

export interface CountrySystemsView {
  tag: string; budgetCents: number; incomePerDay: number;
  politics: PoliticsView;
  stockpile: Record<string, number>; techs: string[]; designers: string[]; agencyId: string | null;
  embargoes: string[]; flags: string[];
  modifiers: Array<{ key: string; value: number; untilTick: number }>;
  research: { current: string | null; progress: Record<string, number>; slots: string[]; capacity: number; fundingLevel: number; fundingCostCents: number; speedBps: number; forecastDays: Record<string, number> };
  formations: FormationView[];
  designs: DesignView[];
  lines: LineView[];
  industrial: IndustrialView;
  contracts: ContractView[];
  decisions: Array<{ id: string; costCents: number; cooldownDays: number; lastUsedTick: number | null; blocked: string | null }>;
  paths: PathView[];
  strategic?: StrategicCountryView;
  missionPower: Record<string, number>;
  offers: OfferView[];
  designExports: DesignExportView[];
}

export interface TemplateView {
  id: string; nameKey: string | null; customName?: string | null; availableFrom: string; tags: string[];
  retired: boolean; activeRev: number; createdBy: string | null;
  revisions: Array<{ rev: number; label: string; createdTick: number; components: Array<{ type: string; count: number }>; policy: { category: string; allowOlderModels: boolean } }>;
  derived: Record<string, TemplateTotalsView>;
  activePolicy: { category: string; allowOlderModels: boolean } | null;
}

export interface TemplateTotalsView {
  personnel: number; equipment: Record<string, number>; fuelLitresPerDay: number; supplyTonsPerDay: number; trainingDays: number;
  baseCostCents: number; estimatedEquipmentCostCents: number; estimatedCostCents: number; speedKmh: number; mode: string;
  attack: number; defense: number; breakthrough: number;
}

export interface AgencyView {
  id: string; tag: string; fundingLevel: number; security: number;
  upgradeLevel: number; upgradeEndsTick: number | null; nextUpgradeCostCents: number | null; nextUpgradeDays: number | null; upgradeBonusBps: number;
  moles: Record<string, number>;
  agents: Array<{ id: string; code: string; skill: number; status: string; missionId: string | null; doubleAgent: boolean }>;
  networks: Record<string, number>;
  missions: Array<{ id: string; missionId: string; agentId: string; targetTag: string; startTick: number; endTick: number; status: string; exposureBps: number; outcome: string | null; reportId: string | null }>;
  reports: Array<{ id: string; targetTag: string; domain: string; tick: number; low: number; high: number; confidence: number; unit: string; reliability: number; ageDays: number }>;
}

/** Command argument shape for `MirrorStore.campaign(op, args)`. */
export type CampaignCommandArgs = Record<string, unknown>;
