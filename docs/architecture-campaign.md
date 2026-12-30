# Campaign systems architecture — scope, ownership and boundaries

This note records **what lives in the Rust simulation**, **what stays in TypeScript**, and why.
It exists because the boundary is a design decision, not an accident.

## Decision

| Area | Owner | Where | Why |
|---|---|---|---|
| World economy, debt, inflation, politics, laws, coalitions, diplomacy, influence, NATO/UN, fronts, air/naval missions, history events, technology tree (`core.tech`), synthetic/scenario world, canonical state hash, sealed snapshot bundle | **Rust simulation** | `crates/redline-rules`, `crates/dzygar-*` | The world has exactly one owner; deterministic integer tick; sealed saves; browser/native parity. |
| **Campaign systems**: force structure (templates, revisions, formations, equipment stockpiles, readiness), equipment market (offers, contracts, escrow, shipments, embargoes), equipment designers & production lines, research queue, intelligence agencies/agents/networks/missions/reports, dated dispatches, national decisions, campaign AI | **Rust simulation** | `crates/redline-campaign`, hosted by `GameSession` in `crates/redline-wasm` | These are mutable, rule-bearing state with hidden information and AI decisions. They need determinism, save/restore inside the sealed snapshot, validation independent of the UI, and a headless AI-only run. Putting them in the browser would make the UI thread an owner of authoritative state and would let "save" miss them. |
| Campaign **content** (equipment, designers, modules, unit types, templates, offers, missions, events, decisions, country baselines) | **Editable YAML data** | `web/public/campaign/**/*.yaml` | Designers/modders edit data, not code. Loaded at runtime by the worker; no rebuild needed. |
| Presentation, map canvas, panels, guide, walkthrough, audio settings, input | **TypeScript / React** | `web/src/**` | View state only. Reads the campaign projection; submits commands through the worker channel. |
| **Map forces** (the twelve playable powers' armies, unit counters, deployment coordinates, move/attack/defend/hold orders with deterministic integer routes, ETA and day-stepped progress, army/commander commands) | **Rust simulation** (C3a, issue #1) | `crates/redline-campaign/src/mapforces.rs` (state version 2), projection `campaign.map` | Deterministic integer stepping in the daily campaign step; orders, armies and units live in the sealed `RLC1` snapshot; attack orders push the real front posture through `GameSession` (`SetFrontPosture`); the UI keeps only selection/hover/mode view state. |
| **Campaign interaction layer** (operational plans drawn on the map, construction queue, illustrated dispatches + modifiers, cabinet appointments, trait effects) | **Rust simulation** (C3b, issue #2) | `crates/redline-campaign/src/{plans,constructions,dispatches,appointments}.rs` (state version 4), projection `campaign.{operations,constructions,constructionCatalog,dispatches,appointments,modifiers}` | Operational plans commit army orders and daily progress; construction cost/duration include finance-minister traits and the national modifier, and cost is paid through the real engine `AddTreasury` command; dispatches resolve to national modifiers and archive read/resolved state; appointments drive construction pricing and army readiness in Rust. `CampaignStore` is a thin mirror + view state only; no campaign data is written to localStorage. |

### Hard boundaries enforced by the code

1. **`redline-campaign` never depends on Dzygar or on `redline-rules`.** It is a pure rules crate
   (`serde` only). The wasm session feeds it definitions and read-only world facts and persists
   its state. This keeps the campaign rules testable natively in milliseconds and prevents a
   second path into engine state.
2. **The UI never holds authoritative campaign state.** Panels read `projection.campaign`
   (built by `crates/redline-campaign/src/projection.rs`); every action is a worker command
   `{ action: "campaign", op, ...args }` handled by `GameSession::submit` → `Campaign::apply_json`.
   The mirror store refreshes the projection after each accepted command.
3. **Hidden truth never leaves the simulation.** Intelligence reports carry a numeric band,
   confidence and creation tick only; `WorldFacts` (true values) is injected into the daily step
   by the wasm session from the engine world and is never serialised.
4. **AI uses the same command path as the player** (`redline-campaign/src/ai.rs` →
   `dispatch_value`), so an AI-only campaign is a deterministic native test.
5. **Campaign state is inside the save.** `GameSession::snapshot` writes a wrapper
   `RLC1 | defs_len | state_len | pack JSON | state JSON | engine snapshot bundle`.
   `GameSession::restore` restores both; plain legacy bundles (no wrapper) still load the engine
   world and are reported as `needsCampaignDefs() == true`, after which the worker attaches a
   fresh campaign pack at the saved tick.
6. **Campaign state reaches the engine only through tick-boundary commands.** With a campaign
   pack loaded, `GameSession::advance` interleaves one engine tick and one campaign day per day:
   before each engine tick it pushes changed per-country formation readiness as
   `SetCountryReadiness` (`WAR.READINESS`: `readiness_bps = round(mean(formation_readiness) × 100)`,
   clamped 0..=10 000, default full readiness with no formations), and after the tick it steps the
   campaign day with fresh `WorldFacts`. The engine multiplies front effective power by the
   country factor in the combat phase. Other engine mutations still use real commands
   (`SetFrontPosture`, `AddTreasury`). A session with no campaign pack loaded is untouched by the
   coupling; replay hashes and cross-engine determinism stay identical within a rule version.

### What the Rust engine owns day to day

- Income and budget ledger; agency running costs; research progress (one day per campaign day).
- Map forces: daily step of move/attack orders (route progress, arrival, queued-order start),
  front-supply blending for units of belligerent powers (from `WorldFacts.front_supply`).
- Formation dynamics: training accrues daily toward 100 (new formations start at 40; faster with
  engine training-ground level and `training_bonus` decision modifiers), supply converges toward
  front/state supply facts, fuel drains while the country has active move/attack orders and is
  refilled through budget `resupply_formation` purchases; all feed `formation_readiness` causes.
- Readiness → front coupling: per-country formation readiness (`force::country_readiness_bps`)
  is pushed to the engine as `SetCountryReadiness` before each tick; the engine combat phase
  scales effective attacker/defender power by it (`WAR.READINESS`).
- Operational plans: active plans progress (30 days offensive / 24 otherwise) and complete.
- National paths: active steps advance one campaign day at a time; when `duration_days` elapses
  the step's completion effects (flags, modifiers, budget, research, intel security) apply once and
  the path waits for the next sequential or branching step choice (or completes).
- Construction queue: building projects track elapsed days and complete; the cost is enqueued as
  the engine's real `AddTreasury` deduction by `GameSession::submit`.
- Dispatches: dated campaign dispatches are generated for the active player country on their due
  days; accepted attack orders / activated plans push the real `SetFrontPosture` posture
  (`1` push/attack, `0` defensive plans).
- Weekly production lines (every 7th day from line start), paying unit cost when affordable;
  output is `design:<designId>` for modified revisions or the platform base model when no module
  is fitted. Output is capped by national industrial capacity (economy base + completed factories
  and supply hubs) and scaled by line efficiency, which starts at 40% and ramps +20 points per
  weekly batch to 100%. `switch_line` retargets a line to another design for 25% of the new unit
  cost and resets efficiency to at most 60%.
- Market deliveries due that day (escrow → seller, reservation → buyer formation/stockpile), with route-based default lead times, seller/buyer convoy lanes from ports, naval bases and the engine naval pool, deterministic convoy interception risk during conflict/sanctions, optional insurance and war/sanction interruptions.
- Intelligence mission resolution (keyed integer roll from seed, tick, task id), exposure and
  counterintelligence sweeps, report creation as an estimate band. Missions include gathering
  (economy/military/diplomacy), network building, infiltration (persistent network + moles),
  sabotage (target stockpile and line efficiency), propaganda (engine stability shock plus
  readiness penalty), passive collection (two reports) and counterintelligence (security, burning
  compromised agents, removing foreign moles). Agency upgrades complete after their campaign days
  and compromised agents can be turned into double agents; secret reports stay in the agency
  archive with age-decayed reliability.
- AI pass per non-player country: research, agent recruitment/tasking, event resolution,
  designer prototyping (issue #9: cheapest unlocked platform in a shortage category), weekly
  production, surplus equipment listing as dynamic market offers, procurement of shortages
  through the market, design-export evaluation (affordability, current category shortage, seller
  diplomatic climate, embargoes, strategic reserve; only surplus designs listed), decisions.
- Modifier expiry, dispatches eligibility, decisions cooldown.

### Deliberate, documented limits of this increment

- **Country coverage is all twelve playable powers** with complete 1 Jan 2000 baselines
  (USA and RUS originally, plus CHN, DEU, JPN, GBR, FRA, IND, BRA, TUR, POL and ZAF in issue #5).
  There are no missing playable-power categories; 181 other polities remain cartographic context
  until the full world-pack work.
- **Designer outputs are per-revision models (issue #7).** A modified design revision (one or
  more fitted modules) produces its own dynamic equipment model `design:<designId>` with
  category, stats, cost, build time and upkeep derived from platform + modules; the catalog
  projection registers every revision and stockpiles, formations, contracts/deliveries, refits
  and readiness resolve dynamic ids. Unmodified revisions (empty module map) still produce the
  platform's YAML base model; old models stay in service and refits swap model ids from reserve
  without changing assigned counts or readiness math. Static market offers remain YAML base
  models for now (dynamic AI surplus offers may carry design models).
- **Design exports are targeted build/licence contracts (issue #8).** An exportable, owned,
  non-retired revision can be listed for one buyer at a negotiated price (`list_design_offer`,
  `design_offers` in state). Contracts reuse escrow, lot shipments, cancellation and embargo
  interruption/refund, but reserve no seller stock: each delivery builds the revision's base or
  derived model in the buyer's reserve. Static YAML offers remain equipment base models; AI
  surplus equipment offers (issue #9) stay separate. AI buyers evaluate design offers by
  affordability above a 30-day income strategic reserve, current category shortage, seller
  diplomatic climate, and embargoes; AI sellers only list surplus designs (produced revision
  model reserve ≥ 2 and no own shortage in that category). Designer tech/knowledge is not
  transferred by an export, and exported units do not change the buyer's designer roster.
- **National paths (issue #15).** `paths/*.yaml` defines focus-like programmes (two per
  playable power, 24 paths / 60 steps in the baseline) with a `country`, `name_key`, `ai_weight`
  and a step DAG. Each step declares `duration_days`, `cost_cents`, `prerequisites` (techs,
  required/absent flags, minimum budget, available-from/date-to), `next` step ids, completion
  `effects` (existing event/decision effect grammar: budget, flag, modifiers, research progress,
  intel security) and a branch `weight`. `start_path` starts step one after checking prerequisites
  and paying cost; `choose_path_step` starts a next sequential/branching step once the previous
  step completed; only one path per country may be active. `step_paths` advances each active step
  daily and applies completion effects exactly once, recording completed steps and final
  completion tick; the state lives in the additive `paths` map (serde default, no state version
  bump). Completion flags integrate with dispatches via `trigger.flags_required` (the 12
  country-scoped `event.2000.<tag>.path_dividend` dispatches unlock from `path_reform_ready`) and
  gate the alternative branch (`path_reform_complete`). AI chooses the highest-weight available
  path and branch deterministically (id tie-break), using the same commands as the player.
  Projection exposes `catalog.paths` and per-country `countries.<tag>.paths` with active step
  progress, completed steps and available/blocked options; the Government panel renders a compact
  national paths section and the guide/glossary document the layer.
- **Market transport, convoy risk and insurance (issue #14).** Default contract lead time adds
  `ceil(distance_km / 4 000)` route days to the offer's `lead_days`, where distance is capital
  design-map pixels × 20 km. Each country has 1–6 convoy lanes derived from its ports, naval
  bases and the engine theatre naval pool (`WorldFacts.naval_pool_bps`, with a pack fallback):
  `clamp(1 + pool / 2 500 + ports / 20 + naval_bases / 10, 1, 6)`. Every active contract occupies
  one lane on both seller and buyer from `transport_start_tick` through its last pending shipment;
  if either side is full, a new contract is shifted to the earliest tick where both sides have a
  free lane (`transportDelayDays`). War or engine/campaign arms-sanction pairs block new contracts
  (`contract.at_war` / `contract.embargoed`) and interrupt active contracts with the existing
  refund/stock-return settlement. Two-sided conflict exposure (both endpoints belligerent in active engine fronts whose posture
  is not Hold) adds 500 bps per endpoint; one-sided trade with a neutral counterparty stays at
  zero. A third-party sanction edge on either endpoint adds 300 bps, and conflict/sanction risk
  adds `max(country/world tension) / 20`, capped at 3 000 bps; peacetime risk is zero. At signing the buyer may insure (default when risk > 0) for a
  non-refundable premium of 125% of risk × contract value. Each due shipment rolls
  `roll_text("convoy:{seed}:{contract_id}:{shipment_index}", tick) < risk_bps`; a lost shipment
  is marked `lost`, releases its reserved quantity and, when insured, refunds its value once
  through the same escrow accounting as an interruption. Intercepted goods are not returned to
  the seller. Offer cards show route distance/days, lane use/wait, risk and insurance estimate;
  contract cards show the same plus lane delay, premium and losses. State additions are additive
  with serde defaults (`market_climate` and new contract fields), so no state version bump is
  required and legacy saves load with zero risk/no delay.
- **Production has capacity and a ramp (issue #10).** National industrial capacity is
  `clamp(5 + start GDP (million USD) / 300 000, 5, 14)` units/week from the economy plus +2 per
  completed industrial plant and +1 per completed supply hub in the map construction queue. Active
  lines request `unitsPerWeek`; over-subscription is split proportionally by largest remainder
  with a line-id tie-break, so total allocated capacity never exceeds capacity. Line efficiency
  starts at 40% (`LINE_START_EFFICIENCY_BPS = 4 000`), gains +20 percentage points after each
  weekly batch up to 100%, and a weekly batch outputs
  `max(1, round_half_up(allocated × efficiency / 10 000))` when allocated > 0, clipped by what
  the budget can afford. `switch_line` converts a line to another non-retired own design for 25%
  of the new design's unit cost and caps efficiency at 60%. Projection adds
  `countries.<tag>.industrial` and per-line `allocatedUnitsPerWeek`, `efficiencyBps`,
  `forecastUnitsPerWeek` and `forecastCostCents`; AI production checks remaining capacity before
  starting a line. Legacy lines without `efficiencyBps` load at 100% (serde default; no state
  version bump).
- **Intelligence depth (issue #11).** The model adds four missions: infiltration (network gain
  `12 + skill × 3 + roll % 5` and a placed mole up to 3 per target, each mole +5 effective network
  for chance/confidence), sabotage (`3 + skill + roll % 4` stockpile units removed and active
  target line efficiency −30 percentage points, floor 10%), propaganda (pending engine stability
  shock `-(300 + skill × 100)` bps applied via the existing `SetStability` command on the next tick
  boundary, plus a `-(6 + skill × 2)` readiness modifier for 14 days as the war-support hit) and
  passive collection (economy + military reports at confidence −5). Agency upgrades have three
  levels (800M / 1.6B / 2.6B cents, 30 / 45 / 60 days, cumulative +400 / +800 / +1 200 bps mission
  success, +8 security per level, +2 counterintelligence sweep gain per level); upgrades are
  projected with level/ends-tick/next cost/bonus. Compromised agents can be turned into double
  agents for 100M cents (idle, +800 bps success, exposure × 0.60 on future missions). A successful
  counterintelligence sweep detects and removes one foreign mole in the agency's own country.
  Reports remain an 80-entry archive per agency with age-decayed reliability and target/confidence/
  age filtering in Intel; foreign AI agencies can target the player with propaganda/sabotage after
  the opening months (tick ≥ 45). A dedicated engine war-support delta command remains future work;
  currently the war-support effect is represented by a temporary target readiness penalty.
- **Research has no points economy beyond one day per day** (no minister/speed modifiers yet).
- **No campaign state in localStorage (legacy cleanup, issue #21).** Armies/units/orders (C3a),
  plans, construction, dispatches, appointments and all later campaign systems live only in the
  sealed `RLC1` snapshot. The old TypeScript `redline.campaign.v3.*` adapter/import path and the
  Rust `import_legacy` command were deleted; retired legacy keys are ignored, never read or
  written. Only UI preferences/session pointers (locale, audio, walkthrough/exercise progress,
  selection/camera) stay in localStorage. Landing **Continue** resumes the latest IndexedDB save
  (or starts a fresh session when there is none).
- **Roster traits ride with the campaign pack envelope.** The YAML pack files stay unchanged;
  the loader adds a top-level `characters` array (`id, tag, role, traits`) so Rust can resolve
  commander/minister trait multipliers deterministically for movement speed, construction
  cost/duration and army readiness. Old packs/saves without it fall back to untraited defaults.

### Military Command Center (issue #26) — presentation-only layer

The Military Command Center (`web/src/ui/military/`) is a lazy React workspace over the existing
simulation projection. It adds **no authoritative state**: drafts (module edits, unsaved templates,
compare targets, view filters) remain UI view state, while every committed action goes through
the existing worker commands (`create_design`, `upgrade_design`, `start_production`,
`set_exportable`, `retire_design`, `create_template`, `revise_template`, `rename_template`,
`duplicate_template`, `retire_template`, `create_formation`, `apply_revision`, `auto_fill`,
`resupply_formation`, `assign_commander`, `appoint_minister`, `assign_units_to_army`,
`set_research`, `stop_line`, `set_line_rate`). No save format, state version or simulation rule
changed.

- Sections: Overview, Army, Navy, Air Force, Equipment (Designer + Armory), Templates,
  Production, Logistics, Commanders, Doctrine, plus the interactive Order of Battle overlay.
- Cross-screen history and cached drafts preserve context while the overlay is open; the map
  camera, country selection and simulation keep running untouched behind it. Escape closes the
  OOB layer first, then the center. Locate actions reuse `uiStore.focusMap`; a small PixiMap fix
  wakes the idle map ticker so programmatic camera focus animates reliably when no frame loop is
  active.
- **Disclosed limits:** the simulation models armies, map units, templates, deployed formations,
  designs/revisions and stockpiles — not individual ships, aircraft airframes, airbases or naval
  ports. Navy/Air Force workspaces therefore show map units, formations and designs grouped by
  branch rather than hull-by-hull or tail-number records; home-port/airbase assignment is a
  content milestone. Equipment artwork covers 12 family renders (with APC sharing IFV art and
  one small-arms still life) rather than a unique illustration per platform generation.
  Layer-swap module artwork, user-authored template favourites and ship/flight designers remain
  future increments; existing Force/Design/Market panels are kept for compatibility.

### Gameplay-first presentation layer (issue #27)

The battle indicator, detailed battle inspector, command guidance, explainable tooltips, field
manual chapters and optional Field Exercise are presentation-only over existing projections. The
battle model (`web/src/campaign/battle.ts`) mirrors the published `WAR.*` effective-power terms
for display and never changes simulation state; posture orders still travel as real
`SetFrontPosture` engine commands and apply at the next tick. Direct simulation commands refresh
the projection immediately after acceptance so posture/diplomacy decisions give prompt feedback.
Known limits are explicit in the UI: weather, per-battle air support and separate casualty records
are not simulated yet; the inspector shows national air mission power, reserves and an estimated
attrition pressure instead and states what is not modelled.

### Operational plan editing, pause/resume and army distribution (issue #27)

The plan lifecycle adds `update_plan`, `pause_plan` and `resume_plan`. Drafts and paused active
plans may have their axis points, kind or army list edited; an active unpaused plan rejects edits
with `plan.active_edit` so unit orders are not rewritten mid-movement. Pausing freezes progress
and records `paused_at`; resuming adds the paused days to `paused_ticks`, excludes them from
elapsed progress time, re-commits orders and pushes the front posture through `SetFrontPosture`.
When several armies are assigned, their objective centres are spread evenly along the drawn axis
(first army at the first point, last at the final objective) and each army's units keep the normal
small formation spread around that centre. Previously issued unit orders remain after editing or
pausing so manual orders and plans coexist; the player can override or cancel them. New plan
fields carry `#[serde(default)]`, so older snapshots load without migration.

The map editor preloads the stored axis into the view-state draft, shows numbered target
markers for each assigned army and suppresses the battle indicator while plotting so clicks fall
through to the plan tool. Assignment checkboxes and per-army point previews live in the Intelligence
panel; the editor focuses the axis immediately on entry.

## Migration plan

| Step | Change | Save impact | Status |
|---|---|---|---|
| C1 | Introduce `redline-campaign` + `RLC1` snapshot wrapper; legacy saves load engine world and attach fresh campaign pack | Backward compatible; round-trip tests in `redline-wasm` | **Done (this increment)** |
| C2 | Move campaign content to YAML + validator + worker loader; runtime edits without rebuild | None (data only) | **Done** |
| C3a | Map forces (units, armies, move/attack/defend/hold orders, routes, ETA, progress, army commands) into `redline-campaign::mapforces`; worker commands `issue_order`, `immediate_order`, `cancel_orders`, `assign_commander`, `create_army`, `assign_units_to_army`, `rename_army`; projection `campaign.map`; attack orders enqueue real `SetFrontPosture`; snapshot carries map forces | `state.version` 1 → 2 with migration (v1 states attach the deterministic default deployment); units/armies/orders no longer written to localStorage | **Done (#1)** |
| C3b | Operational plans (`plans`), construction queue (`constructions`, cost/duration + `AddTreasury`), illustrated dispatches with modifiers/archive (`dispatches`), appointments with trait effects (`appointments`, army readiness) into `redline-campaign`; worker commands `create_plan`, `activate_plan`, `cancel_plan`, `delete_plan`, `start_construction`, `cancel_construction`, `appoint_minister`, `ingest_news`, `mark_dispatch_read`, `resolve_dispatch`; TS `CampaignStore` reduced to a projection mirror + view state; localStorage retired | `state.version` 2 → 3 with migration (v1/v2 states attach defaults); one-time legacy import later retired in #21 | **Done (#2)** |
| C3f | Operational plan editing and pause/resume: `update_plan`, `pause_plan`, `resume_plan`, paused tick accounting, even multi-army axis distribution, paused/edited plan UI and map draft editing | Additive fields default on old snapshots (no version bump); active unpaused edits rejected; paused progress frozen; existing unit orders preserved | **Done (#27)** |
| C3c | Time-based formation training, supply and fuel dynamics with budget resupply (`resupply_formation`), engine training-ground level + `training_bonus` decision modifiers feeding readiness causes | `state.version` 3 → 4 migration clamps legacy formation values; engine `RULE_VERSION` unchanged | **Done (#4)** |
| C3d | Per-revision design models (`design:<id>`) derived from design revisions, registered in the catalog and resolved by stockpiles, formations, market contracts/deliveries, refits and readiness; unmodified revisions still produce YAML base models | No state version bump: models are derived from existing `designs`; existing stockpiles/formations stay valid as base models | **Done (#7)** |
| C3e | Design-export market: targeted `design_offers`, `list_design_offer`, escrow/shipment/cancellation/embargo reuse without seller stock reservation, delivery builds the revision model in the buyer's reserve; AI buyer and surplus-seller evaluation | No state version bump: additive `design_offers` map and `design_export` contract flag with serde defaults (old saves load with no exports) | **Done (#8)** |
| C3g | Production depth (issue #10): country industrial capacity from economy + completed factories/supply hubs, proportional capacity allocation across active lines, efficiency ramp from 40% to 100% per weekly batch, line conversion cost/efficiency reset, projection `industrial` + per-line efficiency/forecast, UI capacity/efficiency/forecast/conversion, AI capacity check | No state version bump: additive `LineRec.efficiency_bps` with serde default 10 000 (old lines load at full efficiency); capacity is derived from existing pack GDP + construction records | **Done (#10)** |
| C3i | Legacy cleanup (issue #21): deleted Rust `legacy` module / `import_legacy` worker command and the TS legacy-localStorage adapter; removed optimistic TS event mutations and dead store helpers; campaign types are a read-only `CampaignMirror` + view state | No save-format or state-version change; old `RLC1` v1–v4 saves still load; retired `redline.campaign.*` localStorage keys are ignored | **Done (#21)** |
| C3h | Intelligence depth (issue #11): four new missions (infiltration/moles, sabotage, propaganda, passive collection), agency upgrades (budget + days), turn compromised agents into double agents, foreign moles detected by counterintelligence sweeps, pending stability effects applied to the engine through `SetStability`, filterable archive + agent history + mission progress UI, foreign AI operations against the player | Additive `AgencyState` fields (`upgradeLevel`, `upgradeEndsTick`, `moles`), `IntelAgent.doubleAgent` and `CampaignState.pendingWorldEffects` all serde-default (old saves load cleanly, no state-version bump); no engine rule change | **Done (#11)** |
| C4 | Research depth (#13): parallel slots, funding/speed modifiers, year gates, explicit designer/module/unit/equipment unlocks | Additive `ResearchRec` fields (serde defaults on old saves; no state bump) | **Done (#13)** |
| C5 | Historical year starts (#12): `overlays/2004.yaml` and `overlays/2008.yaml` applied by latest `effective_from <= start_date`; date-gated leaders/techs/offers/events; world calendar tick + UI start selector; coverage records dated categories and starts | Additive overlay files, pack JSON root `start_date` persisted inside `RLC1` pack JSON; no state-version bump; 2000 saves unchanged | **Done (#12)** |
| C6 | Strategic layer (#19): `strategic/strategic.yaml` defines layered SAM batteries linked to `equipment.sam`, conventional short/medium-range missiles and recon-satellite programs; additive `CampaignState.strategic` stores inventories, production orders, launch projects, strike history and launch-window cooldowns; intel success/confidence/network consume satellite bonuses; AI maintains layered AD and fires rare packages at war opponents | Additive serde-default `strategic` field (old `RLC1` saves initialise from pack definitions on load; no state-version bump); engine rules/hash untouched | **Done (#19)** |

State version rule: `CampaignState.version` is checked on restore; unknown versions are rejected
with a typed error (`SnapshotError::BadLength`), never silently reinterpreted.


## Round 18 — startup/session persistence, scenario selector and national command center (issue #28)

### Boot, autosave and reload restore
- `web/src/saves/session.ts` stores only view/session pointers (`active`, `saveId`, `selectedSlot`,
  `selectedTag`, `camera`) in `localStorage` (`redline.session.v1`); authoritative state remains
  in IndexedDB `.redline` snapshots.
- On mount `App` reads the session: when active it loads the pointed save (or latest save) and
  calls `MirrorStore.restoreBoot(bytes)` → `SimClient.restore`, which builds the worker session
  directly from the sealed snapshot without synthesising a fresh world first. The selected
  country and camera are restored and the landing screen is skipped.
- `loadCampaignPack` now loads manifest → all YAML files in parallel with real file counts and
  rejects with file-qualified errors; `SimClient` reports stage/progress through the worker
  `stage` messages. A branded Startup screen shows four stages, percentage, elapsed time, and
  retry/error handling.
- Autosaves: the 30-day ring remains (`autosave-0..2`); additionally a rolling `session-latest`
  save is written at most every 1.2 s after real day ticks, on pagehide/visibility hidden, after
  legacy import and after restoring a manual save. Starting a new campaign writes an initial
  save so an immediate reload restores the chosen power.
- Selection, camera (debounced 250 ms) and save ids are persisted with the session. Loading a
  save from the Saves panel becomes the active session via a follow-up quick save.

### Scenario / country selection landing
- `LandingScreen.tsx` + `WorldPicker.tsx` replace the old modal: interactive canvas world map
  with collision-relaxed playable-power markers, searchable country list, selected-power dossier
  with historical leader/party, difficulty, economy/military/industry stats, data-status chips
  and expandable source references, plus Continue / New Game seed / Guide / audio settings.
- The selected country is started via `MirrorStore.init(seed, slot)` then `set_player`; a fresh
  save is written and the map returns to the world view.

### Economy and politics management
- New full-screen `NationalCommandCenter.tsx` (topbar “Economy & Politics”, lazy loaded) with
  dedicated Economy and Politics tabs; the dock tabs remain as compact views and expose an
  Expand button.
- `EconomyPanel` gains derived macro KPIs (debt service ratio, effective interest rate, inflation
  quarter ring, monthly balance/spend estimates), three interactive fiscal/monetary levers and
  economic-law controls. New engine commands in `redline-rules`/`redline-wasm`:
  `setTaxRates {country, corpBps, popBps}` (0..=6000 each), `setPolicyRate {country, rateBps}`
  (0..=2000) and `setSpendingEnvelope {country, spendBps}` (1000..=15000). Commands apply at the
  next day tick like every engine command; the UI labels them as queued and confirms after the
  tick. Projection adds `interestRateBps`, `corruptionBps` and country catalog
  `government.{partyKey,ideologyKey,sources}`.
- `PoliticsPanel` gains leader/term card, real ruling party name, stability/war-support/
  corruption/approval/seat metrics, cabinet minister cards, party seat bars and the existing
  coalition/faction/law controls.

### Data & verification
- All 12 playable country YAMLs add `government: verified` status and a public-record source;
  turn-end dates corrected for the 1 Jan 2000 government; ruling parties corrected
  (FRA RPR, POL SLD, TUR DSP with PM Bülent Ecevit; roster leaders replaced with historical
  2000 office-holders and illustrative fallback busts).
- `web/scripts/campaign/coverage.mjs` + `npm run campaign:coverage` generate
  `docs/research/data-coverage.md` (status matrix, leaders, per-country sources, domain table,
  explicit gaps); `--check` fails if stale. Validator coverage adds the `government` category.

### Known limits
- Only the 12 authored powers are playable; the other 181 polities are cartographic context.
- Subnational state data remains generated fallback rather than a sourced state-level dataset;
  base-world macro values remain bounded 64-bit gameplay projections while campaign systems
  consume pack baselines. Full multi-party seats, employment/energy/resource flows and exact
  historical orders of battle remain future data/system work.
