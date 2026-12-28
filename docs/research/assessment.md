# Repository assessment & verification baseline (before/after this increment)

Baseline captured 2026-12-27 on `feat/phase0-kernel` (HEAD before this work: `e8eaef0`).

## 1 · What exists

| Layer | Location | Notes |
|---|---|---|
| Dzygar engine (`dzygar-*`) | `crates/dzygar-*` | Deterministic tick flow, canonical hashing, sealed snapshot bundles, protocol/delta, bench, events/signals. Never imports `redline-*`. |
| Redline rules (`redline-rules`) | `crates/redline-rules` | 8-phase tick: economy, politics, diplomacy, influence, tech/industry, war/supply/air/naval/nuclear, crisis cards + history runtime. 12-nation scenario world (`scenario_s12`) and synthetic Scale-Lab rungs. |
| WASM session (`redline-wasm`) | `crates/redline-wasm` | `GameSession`: header/projection JSON, command envelopes (`parse_envelope`), `advance`, delta, snapshot/restore. `SoloSession` for replay proof. |
| Content pipeline | `content/*.toml`, `packs/`, `redline-tools` | Seven authored packs (193 countries, 1,268 states, 224 policies, 15 events, 956 loc keys), `pack validate`, `i18n check`, `parity report`, `provenance check`, `bench publish`. |
| Web client | `web/` | React 19 + Vite 7 + PixiJS 8 map-first workspace, worker mirror, IndexedDB saves + `.redsave`, 3 locales (en/es/en-XA), 12-nation selector, policy/influence/front/war/politics/diplomacy/crisis panels, Token Lab, campaign POC layer (map units/orders/plans/construction/illustrated events/appointments/portraits), procedural audio. |
| Assets & tooling | `web/scripts/assets`, `web/public/assets`, `art/portraits`, `docs/assets.md` | Natural Earth + terrarium + Blue Marble rasters, Blender unit atlas, 84 fictional portraits + 2 official real-leader portraits (PIC); deterministic rebuild scripts. |
| Tests | `web/test/*.mjs`, `crates/*/tests` | worker/protocol/app smoke in 3 browsers × 3 locales, campaign map e2e, exit audit (budgets, cold start, 10-year soak, auto-run), Rust unit/integration/parity/provenance tests, visual-shot harness. |

## 2 · Baseline test results (before this increment)

| Gate | Result |
|---|---|
| `cargo test --workspace` | 297 tests green |
| `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check` | clean |
| `npm test --workspace web` (i18n check) | 1,801 keys × 3 locales ok |
| `npm run e2e --workspace web` | Chromium, Firefox, WebKit: main + `es` + `en-XA` green |
| `npm run e2e:campaign --workspace web` | 58/58 checks |
| `npm run e2e:systems --workspace web` | 65/65 checks |
| `npm run e2e:smoke`, `e2e:protocol`, `e2e:audit` | green (10-year hash `7fae210d808a…` in chromium/firefox/webkit; soak ≤ 0.63 ms/tick; auto-run 3.56 ticks/s; cold start ≤ 0.67 s) |
| Budgets (`scripts/check-budgets.sh`) | shell 288.0 KiB gz ≤ 300; wasm 453.4 KiB gz ≤ 1536; total 3830 KiB gz ≤ 5120 |
| `redline-tools parity report` | v1.0 green 13/36 (+ core 2/3 = 15/39), cards 8/8 |

## 3 · Risks found while reading the repository

1. **Two owners of campaign-like state.** The map campaign layer (units, orders, plans,
   construction, illustrated events, appointments) lives in Rust since C3a/C3b; only view state remains in TypeScript.
   Its docs already disclose this. Adding force structure / market / designers / intel there
   would repeat the mistake at a larger scale — hence the Rust decision (see
   `docs/architecture-campaign.md`).
2. **Quirky sim treasury.** The simulation treasury reads 300,000,000 cents at tick 0, jumps to
   ~$6.02B at ticks 1–2 and 0 from tick 3 (existing economy behaviour). Campaign-systems budgets
   therefore use a separate simulation-owned **campaign ledger** (procurement income per day),
   never the sim treasury, and this is labelled in the UI.
3. **Software-renderer starvation.** The animated WebGL map on SwiftShader starved the worker
   (soak 17 ms/tick). Fixed before this increment: software-lite fast shader path, render on
   demand, auto-run catch-up (soak 0.54 ms/tick, auto-run 3.59 ticks/s).
4. **Bundle pressure.** The YAML parser + new panels initially pushed the app shell to
   325.6 KiB gz (limit 300). Resolved by code-splitting the Token Lab, Force/Design/Market/Intel
   panels and the YAML parser (lazy chunk fetched by the worker at init): app shell back to
   284.0 KiB gz.
5. **Empty-test-harness trap.** A gate can pass while doing nothing; the campaign systems tests
   assert exact quantities (26/30 → 30/30, payments, stock levels, penalty removal) and that the
   other readiness penalties remain.

## 4 · Sources register

| Ref | URL | Accessed |
|---|---|---|
| HOI4 patch 1.20 (*To the Bitter End*, 2026-11-19) | https://hoi4.paradoxwikis.com/Patch_1.20 | 2026-12-27 |
| HOI4 patch 1.19 (*Thunder at Our Gates*, 2026-06-10) and 1.19.x | https://hoi4.paradoxwikis.com/Patch_1.19 · /Patch_1.19.X | 2026-12-27 |
| HOI4 1.19.4 QoL notes (secondary summary + Steam announcement) | https://steamcommunity.com/games/394360/announcements/detail/712286322480383531 | 2026-12-27 |
| HOI4 DLC overview (release dates; secondary) | https://guides-factory.com/guides/hoi4-dlc-guide | 2026-12-27 |
| Millennium Dawn releases (v1.12.x, v2.0.0, v2.0.1) | https://github.com/MillenniumDawn/Millennium-Dawn/releases | 2026-12-27 |
| Millennium Dawn wiki home & changelog index (v2.0.2, ccc6; MIO roadmap) | https://millenniumdawn.github.io/Millennium-Dawn/ · /changelogs/ | 2026-12-27 |
| MD v2.0.3 announcement (secondary, Reddit) | https://www.reddit.com/r/MillenniumDawn/comments/1xh201r/ | 2026-12-27 |
| Campaign data facts used in YAML | Natural Earth 1:50m (borders), US Census / Rosstat / World Bank 2000 estimates (population, GDP, rounded), public equipment specifications (abstract indices) | see `docs/research/coverage.md` |

## 5 · Gaps & next dependencies

- Migration C3 (issues #1/#2/#6) is complete: map forces, plans, construction, dispatches and
  appointments live in Rust, and all twelve playable powers have 1 Jan 2000 campaign baselines
  (issue #5) with full coverage across every playable-power category.
- Formation readiness/training/supply/fuel now evolve in the simulation and feed front combat
  (#3/#4), design revisions produce per-revision `design:<id>` equipment models (#7), and
  exportable designs trade on a targeted export market with AI evaluation (#8). Remaining P2
  milestone work is production depth (#10), intelligence depth (#11), later-year starts (#12)
  and the research economy (#13), followed by the P3/P4 items.
