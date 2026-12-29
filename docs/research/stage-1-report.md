# Implementation prompt — stage report (2026-12-27)

## Stage 1 · Audit and foundation

| Deliverable | Where | State |
|---|---|---|
| Research table (one row per mechanic, 35 rows) + versions/dates + verified vs reported vs proposed + unresolved questions | `docs/research/millennium-dawn.md` | done |
| Repository assessment, baseline, risks, sources register | `docs/research/assessment.md` | done |
| Coverage report by country/year/category, latest historical date, projection policy | `docs/research/coverage.md` (generated from `validate.mjs --coverage`) | done |
| YAML schema, load order, validator, rejections, modding guide, migration plan | `docs/campaign-data.md` | done |
| Validity checks | `node web/scripts/campaign/validate.mjs --coverage --selftest` (pack valid; 6/6 invalid fixtures rejected; pristine pack valid) | done |
| Small playable 2000 dataset | `web/public/campaign/` — USA + RUS | done |
| Ownership decision & boundaries | `docs/architecture-campaign.md`; new crate `crates/redline-campaign`; snapshot wrapper `RLC1` | done |

Data sources: Natural Earth 1:50m (borders), US Census / Rosstat / World Bank 2000 estimates
(rounded, marked estimated), public equipment specifications (abstract gameplay indices marked
estimated), gameplay values marked projected/example. No mod files were supplied; the user did
not provide Millennium Dawn data, so nothing was imported from it.

## Stage 2 · First playable milestone

| Requirement | Where | State |
|---|---|---|
| Game Guide beside New Game and Continue on landing; before country selection and from a running campaign | `web/src/ui/Guide.tsx` (`LandingScreen`, `GameGuide`), topbar `guide-open` | done |
| Search, glossary (18 terms), contextual help, links to screens, goal/cost/expected result/recovery | `Guide.tsx`, `web/src/i18n/loc/*.json` | done |
| Skippable First 30 Days walkthrough: pause, inspect map & budget, choose research, review formation, identify shortage, source replacements, advance time, check readiness, what remains pending, resume/restart, live values | `Guide.tsx` (`First30Days`), localStorage `redline.walkthrough.v1` | done |
| Template editor: create, duplicate, rename, compare, revise, retire; derived totals; preview manpower/equipment/fuel/supply/training/cost/mobility/combat; selective revision with surplus returned to stockpile | `web/src/ui/ForcePanel.tsx`; Rust `force.rs`, `engine.rs` | create / duplicate / rename / compare / revise / retire wired in Rust and the Force panel |
| Inventory, reserves, assigned vs authorised, readiness causes + remedies | `ForcePanel.tsx`, Rust `force.rs` (`formation_readiness`) | done |
| Equipment market with offers, requests (buy), quantity, price, currency, export restrictions, reservations, partial shipments, delivery dates, cancellation, interruption, refunds; AI evaluates affordability, shortage, diplomatic risk (embargoes + budget cap) | `MarketPanel.tsx`; Rust `market.rs`, `ai.rs` | done (offer listing side is data-driven, AI sellers do not create new offers) |
| Designers for fighters, helicopters, armor, naval: platform, compatible modules, research requirements, capacity, live comparisons, named revisions, prototypes, production lines, upgrades, refits, exports, retirement; module change affects cost/production/mission power | `DesignPanel.tsx`; Rust `design.rs` | done; export is a flag only; designer outputs base model ids |
| Intelligence: agency funding, recruit & assign agents, networks, gather, counterintelligence, duration, cost, exposure, failure/compromise, confidence & age, better intel narrows estimates, old reports decay, no hidden truth in UI/AI | `SystemsIntel.tsx`; Rust `intel.rs` | done |
| Audio: master mute + 0–100 master volume on landing and in game, separate interface/effects/ambience, remembered volume on unmute, persisted, rate limit and voice cap, visual equivalents | `web/src/audio/sound.ts`, `SoundSettings.tsx` | done |
| Required end-to-end test (30 vehicles, 20 assigned, buy 10 of 15, deliver 6 → 26/30, save/reload, deliver 4 → 30, 5 left, payments, no duplicates, shortage penalty removed, others remain; interrupted shipment cancellation rules) | Rust: `required_scenario_buy_deliver_reload_and_clear_shortage`, `interrupted_shipment_and_cancellation_rules`; browser: `web/test/campaign-systems-e2e.mjs` (snapshot save/reload) | done |
| Save/load regression, AI-only simulation, YAML edit without code change | Rust: `ai_only_simulation_runs_and_is_deterministic`, `editing_pack_data_changes_the_game_without_code_changes`, `game_session_campaign_defs_commands_projection_and_snapshot_wrapper`; browser: §8–§9 | done |
| Guide synchronised with shipped behaviour | walkthrough live values bind to the real projection/commands | done |

## Commands run (this increment)

```
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo test --workspace                                                              # all green
cargo test -p redline-campaign                                                      # 9 passed
cargo test -p redline-wasm                                                          # 16 passed
node web/scripts/campaign/validate.mjs --coverage --selftest                        # valid + 6/6 rejections
bash scripts/build-wasm.sh && npm run build --workspace web && bash scripts/check-budgets.sh
npm test --workspace web                                                            # i18n 1,655 × 3
npm run e2e --workspace web                                                         # chromium/firefox/webkit × en/es/en-XA
npm run e2e:smoke --workspace web ; npm run e2e:protocol --workspace web
npm run e2e:campaign --workspace web                                                # 58/58
npm run e2e:systems --workspace web                                                 # 48/48
npm run e2e:audit --workspace web
cargo run -p redline-tools -- i18n check ; provenance check ; parity report
```

## Known gaps / next dependencies

See `docs/architecture-campaign.md` §limits and `docs/research/millennium-dawn.md` §deferred.
Highest priority: readiness→front coupling (C3 migration and parity e2e are complete: the campaign layer is in Rust with one
persistence surface and browser e2e coverage through projection.campaign), campaign data packs for the remaining 10 playable powers, per-revision
equipment ids and designer exports.

## Update — issue #21 legacy cleanup

The legacy TypeScript campaign localStorage adapter and the Rust `import_legacy` command were retired. Campaign state has one persistence surface (`RLC1` snapshot in IndexedDB/.redsave); `CampaignStore` is a read-only projection mirror plus view state, and old `redline.campaign.v3.*` keys are ignored. See `docs/architecture-campaign.md` (C3i) and worklog Round 35.
