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
  debt: number;
  gdpMicro: number;
  debtRatioBps: number;
  taxCorpBps: number;
  taxPopBps: number;
  stabilityBps: number;
  warSupportBps: number;
  pp: number;
  powerRank: number;
  policyRateBps: number;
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
}

export interface Projection {
  tick: number;
  rev: number;
  seed: number;
  ruleVersion: number;
  countries: CountryProjection[];
  blocs: BlocProjection[];
  fronts: FrontProjection[];
  influenceEdges: InfluenceEdge[];
  policyCatalog: PolicyCatalogEntry[];
  constants: SimConstants;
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
  [key: string]: string | number;
}

export interface CommandAck {
  cmdId: number;
  ok: boolean;
  code?: string;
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
