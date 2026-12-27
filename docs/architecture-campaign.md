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
| **POC map campaign layer** (map unit counters, right-click move/attack orders, operational plans drawn on the map, construction queue, illustrated event toasts/decisions, cabinet appointments, portraits) | **TypeScript POC layer** (known compromise) | `web/src/campaign/*` (outside `systems/`) | Built before the campaign-systems decision as a fast prototype over the map. It never edits simulation world state: orders that map to a real command submit it (`setFrontPosture`, `addTreasury`, `spreadInfluence`, …); the rest is persisted in `localStorage` next to saves. This is deliberately **not** the pattern for new systems and is scheduled for migration (see below). |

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
6. **Campaign steps never alter the engine hash.** The engine world is advanced first; campaign
   systems are then stepped once per simulated day (`advance_days`). Replay hashes, soak hashes
   and cross-engine determinism are unchanged (verified by the exit audit).

### What the Rust engine owns day to day

- Income and budget ledger; agency running costs; research progress (one day per campaign day).
- Weekly production lines (every 7th day from line start), paying unit cost when affordable.
- Market deliveries due that day (escrow → seller, reservation → buyer formation/stockpile).
- Intelligence mission resolution (keyed integer roll from seed, tick, task id), exposure and
  counterintelligence sweeps, report creation as an estimate band.
- AI pass per non-player country: research, agent recruitment/tasking, event resolution,
  designer prototyping (issue #9: cheapest unlocked platform in a shortage category), weekly
  production, surplus listing as dynamic market offers, procurement of shortages through the
  market, decisions.
- Modifier expiry, dispatches eligibility, decisions cooldown.

### Deliberate, documented limits of this increment

- **Country coverage is two powers (USA, RUS)** with verified/estimated baselines; 10 other
  playable powers render the legacy map campaign layer but show *campaign systems unavailable*
  until their YAML files exist (the pack validator/coverage report lists them as missing).
- **Designer outputs are base models.** A new revision changes derived stats, cost, build time
  and mission power, but produced units enter the reserve under the platform's base model id;
  per-revision model ids in inventories are not yet modelled.
- **No designer exports market.** `exportable` is recorded and shown; listing a design on the
  market and AI buyers evaluating it is deferred (offers remain data-driven). AI sellers do list
  **surplus equipment** (including AI-produced units) as dynamic offers (issue #9, `dynamic_offers`
  in campaign state) which the same market, reservation, escrow and interruption rules govern.
- **Research has no points economy beyond one day per day** (no minister/speed modifiers yet).
- **The legacy TS campaign layer is still a second persistence surface** (localStorage) for map
  orders/plans/construction/illustrated events. It is not authoritative for anything the
  simulation models; migrating it is Phase-2 follow-up (below).

## Migration plan

| Step | Change | Save impact | Status |
|---|---|---|---|
| C1 | Introduce `redline-campaign` + `RLC1` snapshot wrapper; legacy saves load engine world and attach fresh campaign pack | Backward compatible; round-trip tests in `redline-wasm` | **Done (this increment)** |
| C2 | Move campaign content to YAML + validator + worker loader; runtime edits without rebuild | None (data only) | **Done** |
| C3 | Migrate the TS POC campaign layer (map units/orders/plans/construction/illustrated events/appointments) into a `redline-campaign` module or `redline-rules`; extend `RLC1` state; UI reads it from the projection; delete localStorage campaign store | Save version bump inside `RLC1` state (`state.version`) + migration from v1; localStorage data imported once on first load | Planned |
| C4 | Per-revision equipment model ids, designer export market, more country/year packs, AI evaluation of exports/embargoes | State version bump `2` with migration | Planned |
| C5 | Historical year starts (`2000` baseline first; later years as overlays) | Pack version bump; save records pack id | Planned |

State version rule: `CampaignState.version` is checked on restore; unknown versions are rejected
with a typed error (`SnapshotError::BadLength`), never silently reinterpreted.
