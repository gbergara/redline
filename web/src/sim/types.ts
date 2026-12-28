// Typed mirror of the JSON projections emitted by crates/redline-wasm/src/projection.rs.
// These objects are read-only UI mirror views; the worker owns the authoritative World.

export interface Header {
  tick: number;
  rev: number;
  seed: number;
  packHash: string;
  wasmHash: string;
  ruleVersion: number;
}

export interface ActivePolicy {
  slot: number;
  id: number;
  untilTick: number;
}

export interface CrisisMasks {
  resolvedMask: number;
  armedMask: number;
  altMask: number;
}

export interface CountryProjection {
  slot: number;
  tag: string;
  treasury: number;
  /** Combat readiness factor pushed from campaign formations (0..=10 000 bps). */
  readinessBps?: number;
  /** Engine national training-ground level (0..=3). */
  trainingLevel?: number;
  debt: number;
  gdpMicro: number;
  debtRatioBps: number;
  taxCorpBps: number;
  taxPopBps: number;
  stabilityBps: number;
  warSupportBps: number;
  pp: number;
  powerRank: number;
  powerRankKey: string;
  policyRateBps: number;
  interestRateBps: number;
  corruptionBps: number;
  threatBps: number;
  tensionBps: number;
  fxBps: number;
  spendEnvelopeBps: number;
  potentialGrowthBps: number;
  cycleStage: number;
  restructuring: boolean;
  lastBalanceBps: number;
  inflationAnnualBps: number;
  inflationQuarterBps: number;
  inflationRingBps: number[];
  autonomyBps: number;
  lastSpreadTick: number | null;
  lastAutonomyTick: number | null;
  policies: ActivePolicy[];
  crisis: CrisisMasks;
  ideologyGroup: number;
  ideologyGroupKey: string;
  subideology: number;
  subideologyKey: string;
  parties: PartyProjection[];
  coalitionMask: number;
  coalitionSeatsBps: number;
  coalitionGoverns: boolean;
  campaignFunding: number;
  factions: FactionProjection[];
  laws: LawStateProjection[];
  natoStatus: number;
  natoStatusKey: string;
  natoAppliedTick: number;
  natoReapplyAfter: number;
  natoBlacklisted: boolean;
  natoArticle5Until: number;
  article5Active: boolean;
  unMember: boolean;
  unScSeat: number;
  unscCooldownUntil: number;
  gaCooldownUntil: number;
  subjectTier: number;
  subjectTierKey: string;
  subjectOverlord: number | null;
  nuclearDeterrence: number;
}

export interface PartyProjection {
  slot: number;
  subideology: number;
  subideologyKey: string;
  seatsBps: number;
  inCoalition: boolean;
  eligible: boolean;
  distanceBps: number;
  inviteCostPp: number;
  costPaidPp: number;
}

export interface FactionProjection {
  slot: number;
  archetype: number;
  key: string;
  preferredGroup: number;
  opinion: number;
  tier: string;
  electionFunding: number;
}

export interface LawStateProjection {
  law: number;
  key: string;
  stance: number;
  stanceKey: string;
  costPp: number;
  lockoutDays: number;
  unlocked: boolean;
  changedTick: number | null;
  cooldownUntil: number | null;
}

export interface BlocProjection {
  tag: string;
  members: number[];
}

export interface FrontProjection {
  slot: number;
  a: number;
  b: number;
  strengthA: number;
  strengthB: number;
  supplyA: number;
  supplyB: number;
  posture: number;
  status: number;
  stateA: number;
  stateB: number;
  reservesA: number;
  reservesB: number;
  stateSupplyA: number;
  stateSupplyB: number;
  networkSupplyA: number;
  networkSupplyB: number;
}

export interface StateProjection {
  slot: number;
  owner: number;
  controller: number;
  occupied: boolean;
  supplyBps: number;
  controlBps: number;
  resistanceBps: number;
  garrisonBps: number;
  depotBps: number;
  infraBps: number;
  unrestBps: number;
  terrain: number;
}

export interface UnProjection {
  active: boolean;
  motion: number;
  motionKey: string;
  chamber: string;
  proposer: number;
  target: number;
  rateBps: number;
  openedTick: number;
  closesTick: number;
  yes: number;
  no: number;
  abstain: number;
  p5Veto: boolean;
  seatsTotal: number;
  pendingVoters: number;
  lastResultPassed: boolean;
  lastResultTick: number;
  gaMembers: number;
  budgetRateBps: number;
}

export interface NatoProjection {
  leader: number;
  members: number[];
  pending: number[];
  blacklisted: number[];
}

export interface SubideologyDef {
  id: number;
  key: string;
  group: number;
  groupKey: string;
}

export interface LawStanceDef {
  stance: number;
  key: string;
  stabilityPerMonthBps: number;
  warSupportPerMonthBps: number;
}

export interface LawDef {
  law: number;
  key: string;
  allowedGroupMask: number;
  costPp: number;
  lockoutDays: number;
  stances: LawStanceDef[];
}

export interface FactionDef {
  id: number;
  key: string;
  preferredGroup: number;
  preferredGroupKey: string;
}

export interface UnMotionDef {
  motion: number;
  key: string;
  chamber: string;
  ppCost: number;
  cooldownDays: number;
}

export interface SubjectTierDef {
  tier: number;
  key: string;
  civilianIndustryBps: number;
  militaryIndustryBps: number;
  extraTradeBps: number;
  tradeCostReductionBps: number;
  manpowerShareBps: number;
  canDeclareWar: boolean;
}

export interface PowerRankDef {
  rank: number;
  key: string;
}

export interface WarRules {
  airMissions: string[];
  navalMissions: string[];
  airNav: {
    missionBudgetMaxBps: number;
    airAttritionRateBps: number;
    navalAttritionRateBps: number;
  };
  nuclear: {
    survivableCapWarheads: number;
    fractionMaxBps: number;
    inputWarheadCap: number;
  };
  supply: Record<string, number>;
  occupation: Record<string, number>;
}

export interface CatalogsProjection {
  ideologyGroups: Array<{ id: number; key: string }>;
  subideologies: SubideologyDef[];
  laws: LawDef[];
  factions: FactionDef[];
  unMotions: UnMotionDef[];
  subjectTiers: SubjectTierDef[];
  natoStatuses: string[];
  powerRanks: PowerRankDef[];
  war: WarRules;
}

export interface InfluenceEdge {
  slot: number;
  owner: number;
  target: number;
  shareBps: number;
}

export interface PolicyCatalogEntry {
  id: number;
  key: string;
  costPp: number;
  durationDays: number;
  immediate: {
    stabilityBps: number;
    warSupportBps: number;
    treasury: number;
    taxCorpBps: number;
    taxPopBps: number;
    policyRateBps: number;
  };
  ongoing: {
    growthBps: number;
    inflationBps: number;
    stabilityPerMonthBps: number;
    spendingOffsetBps: number;
  };
}

export interface SimConstants {
  policySlots: number;
  manualSpreadPpCost: number;
  manualSpreadCooldownDays: number;
  manualSpreadBaseBps: number;
  coupGateBps: number;
  satelliteGateBps: number;
  reduceAutonomyPpCost: number;
  reduceAutonomyCooldownDays: number;
  reduceAutonomyDurationDays: number;
  reduceAutonomyGateBps: number;
  postureCount: number;
  crisisCount: number;
  restructuringGateBps: number;
  partySlots: number;
  seatThresholdBps: number;
  coalitionMajorityBps: number;
  coalitionRefundBps: number;
  factionSlots: number;
  factionSeatPpCost: number;
  factionArchetypeCount: number;
  lawCount: number;
  natoApplyPpCost: number;
  natoProcessingDays: number;
  natoReapplyCooldownDays: number;
  natoLeavePpCost: number;
  natoArticle5Days: number;
  unVotingWindowDays: number;
  unVoteCloseDay: number;
  unUnscCooldownDays: number;
  unGaCooldownDays: number;
  unBudgetRateMinBps: number;
  unBudgetRateMaxBps: number;
  unAscensionEligibilityBps: number;
  associatedShareGateBps: number;
  makeSatellitePpCost: number;
  subjectTierCount: number;
  airMissionCount: number;
  navalMissionCount: number;
  missionBudgetMaxBps: number;
  airAttritionRateBps: number;
  navalAttritionRateBps: number;
  nuclearSurvivableCapWarheads: number;
  nuclearFractionMaxBps: number;
}

import type { CampaignProjection } from '../campaign/systems/types';

export interface Projection {
  tick: number;
  rev: number;
  seed: number;
  ruleVersion: number;
  countries: CountryProjection[];
  blocs: BlocProjection[];
  fronts: FrontProjection[];
  states: StateProjection[];
  statesTruncated: boolean;
  occupiedStates: number[];
  influenceEdges: InfluenceEdge[];
  policyCatalog: PolicyCatalogEntry[];
  un: UnProjection;
  nato: NatoProjection;
  catalogs: CatalogsProjection;
  constants: SimConstants;
  /** Simulation-owned campaign systems projection (force, market, designers, intel, research). */
  campaign?: CampaignProjection;
}

export interface TickReport {
  tick: number;
  rev: number;
  revAfter: number;
  tickAfter: number;
  hash: string;
  deltaBytes: number;
  deltaBytesTotal: number;
  signalsPublished: number;
  rejected: string[];
}

export interface CommandEnvelope {
  seat: number;
  seq: number;
  tickGuard: number;
  action: string;
  [key: string]: unknown;
}

export interface CommandAck {
  cmdId: number;
  ok: boolean;
  code?: string;
  detail?: string;
  result?: unknown;
  rev: number;
}

export interface SnapshotResult {
  bytes: Uint8Array;
  header: Header;
}

export interface TickResult {
  report: TickReport;
  delta: ArrayBuffer;
  projection: Projection;
}
