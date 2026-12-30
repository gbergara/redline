# Campaign data coverage — 2000 baseline pack (`redline.core.2000`)

> **Updated 2026-12-28 (Round 18).** Machine-readable detail is now generated at
> `docs/research/data-coverage.md` with `npm run campaign:coverage --workspace web`
> (`node web/scripts/campaign/coverage.mjs --check` in CI). The pack now adds a `government`
> status category (verified for all 12 playable powers), records the 1 January 2000 historical
> office-holder and ruling party for each power in roster/country data, and exposes source lists
> and data-status chips in the landing dossier. Remaining gaps are listed in
> `docs/research/data-coverage.md` §5 (notably: only 12 playable country packs, subnational
> state data is generated fallback rather than a sourced dataset, and base-engine macro values
> are bounded 64-bit game projections while campaign systems consume pack baselines).

Generated from the pack itself with `npm run campaign:validate --workspace web -- --coverage`;
the same numbers are asserted by the validator. Base latest supported historical date in this pack:
**2000-06-30** (`manifest.latest_historical_date`). Values after that date — and every gameplay
value labelled `projected` or `estimated` — are **scenario projections**, not historical claims.
The strategic layer pack (`strategic/strategic.yaml`) adds nine projected SAM battery definitions linked to existing `equipment.sam` models, two conventional missile types (short/medium range) and one recon-satellite program, with starting inventories for all 12 powers; values, costs, build/launch times, interception and intelligence bonuses are projected gameplay estimates (issue #19).

Dated start overlays extend the modelled start dates: **2004-01-01** (latest historical date
2004-12-31) and **2008-01-01** (latest historical date 2008-12-31) live in `overlays/`, update
leaders/ruling parties, start macro values, start techs, selected formations/offers/inventory and
add dated events. Categories not replaced by an overlay (base indicators, regions, equipment stats,
designers, intelligence, borders) intentionally keep their 2000 date and are listed per start in
`docs/research/data-coverage.md` §1b. Intermediate years without an authored overlay are not
selectable.

## 1 · Coverage by country and category

Statuses: `verified` (checked against a cited public source) · `estimated` (public-data estimate
or rounded figure) · `projected` (gameplay value chosen for balance) · `missing`.

| Country | borders | government | population | gdp | indicators | budget ledger | inventory | formations | equipment stats | designers | research | intelligence |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **USA** | verified | verified | verified | estimated | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **RUS** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **CHN** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **DEU** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **JPN** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **GBR** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **FRA** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **IND** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **BRA** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **TUR** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **POL** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **ZAF** | verified | verified | verified | verified | verified | projected | estimated | projected | estimated | estimated | estimated | estimated |
| 181 other polities (cartographic context) | verified | cartographic only | cartographic only | cartographic only | cartographic only | — | — | — | — | — | — | — |

All twelve playable powers (`world.json → playable`) now carry complete 1 Jan 2000 country
baselines in `web/public/campaign/countries/{USA,RUS,CHN,DEU,JPN,GBR,FRA,IND,BRA,TUR,POL,ZAF}.yaml`.
Population and GDP (current US$, rounded to integer millions) plus twelve historical context
indicators — GDP per capita, inflation, unemployment, military spending share, armed forces
personnel, trade openness, electricity access/use, energy use, urban share, internet users and
life expectancy — are verified against the World Bank Open Data API v2 for 2000; the vendored
snapshot lives at `web/scripts/campaign/sources/worldbank-2000.json` and `import-worldbank.mjs
--check` verifies the YAML stays in sync. Indicators are surfaced as historical context in the
landing dossier and Economy screen, not as live simulation state.
Each carries the same `data_status` map read by this table, a `sources` list, techs, at least one
designer, an intelligence agency, an inventory stockpile and 2–4 formations. There are **no
missing categories** for a playable power. All twelve now use World Bank 2000 population, GDP and 12 context indicators marked `verified` with API URLs;
budgets, stockpiles, formation organisations and equipment indices remain scenario `projected` /
gameplay-`estimated` values.

## 2 · Coverage by domain

| Domain | Definition file(s) | Entries | Status | Notes |
|---|---|---|---|---|
| Equipment categories | `equipment/categories.yaml` | 13 | — | rifle, apc, ifv, mbt, spg, mlrs, sam, truck, fighter, helicopter, frigate, carrier, submarine |
| Equipment models | `equipment/{infantry,ground,air,naval}.yaml` | 90 | estimated | 26 original models + 52 authored for the ten new powers + 12 historical 2000 in-service models (Tornado IDS/F3, Bo 105, Lynx AH7, Mirage 2000, F-15J, T-72M1, M-46 Catapult, S-125, AH-64A, M109A3, Type 96). Costs/build days/upkeep in cents and abstract 0–100 stats; each model has `source.status: estimated`; models with no 2000 formation operator (e.g. Nimitz, Eurofighter, Tiger, Rafale, Arjun, F-2, Type 99) remain designer/catalogue options |
| Technology | `research/techs.yaml` | 8 | estimated | Own clean-room 8-project queue; durations 18–40 days chosen for the POC, not copied from any mod |
| Designers / platforms / modules | `designers/{fighter,helicopter,armor,naval}.yaml` | 19 designers · 19 platforms · 46 modules | estimated | All four categories present; 11 new designers/platforms bring a domestic design house to every new power (Norinco Type 99, Krauss-Maffei Leopard 2, Eurofighter Typhoon, Vickers Challenger 2, Mitsubishi F-2, Dassault Rafale, DRDO Arjun, Emgepron Niterói, MKE Leopard 1T, Bumar PT-91, Denel Olifant); capacity 1–2; module dates 1976–2000 (in-pack availability), tech gates |
| Unit types | `templates/unit_types.yaml` | 13 (incl. 1 test fixture) | estimated | Per-component equipment/fuel/supply/training/combat |
| Templates | `templates/templates.yaml` + `synthetic_test.yaml` | 6 (5 playable + 1 fixture) | example/estimated | `template.training_mechanized` matches the brief's example (source `example.synthetic`); fixture `template.synthetic.ifv_company` requires exactly 30 IFVs |
| Market offers | `markets/offers.yaml` | 8 | estimated | 4 original (RUS BMP-3 ×15, RUS AK-74M ×2000, USA Bradley ×15, USA HEMTT ×20) + 4 new surplus lots (CHN Type 99 ×4, DEU Leopard 2A5 ×4, GBR Challenger 2 ×3, FRA Rafale ×2). Seller stock is validated against country inventory |
| Market transport & convoy risk | campaign market rules · countries/*.yaml ports/naval_bases | 12 powers | projected | route lead days, 1–6 convoy lanes coupled to theatre naval pool, deterministic conflict/sanction interception risk, 125% insurance premium, war/sanction interruptions |
| Intelligence | `intelligence/agencies.yaml` | 12 agencies · 4 missions · 4 funding levels | estimated | One agency per playable power (USA CIA, RUS SVR, CHN MSS, DEU BND, JPN PSIA, GBR MI6, FRA DGSE, IND R&AW, BRA ABIN, TUR MİT, POL AW, ZAF SASS) |
| Events | `events/2000.yaml`, `events/historical-2000.yaml` | 27 | projected | 3 generic 2000 windows, 12 country-specific historical-context windows and 12 country-scoped path-dividend dispatches gated by a path flag; effects are gameplay values |
| Decisions | `decisions/2000.yaml`, `decisions/historical-2000.yaml` | 15 | projected | 3 universal plus 12 country-specific 2000 agenda decisions |
| Formation & equipment baselines | `formations-2000.json`, `equipment-2000.json` | 34 formations · 12 powers | estimated | 2000 OOB designations and in-service equipment/reserve model selection; quantities/stats/readiness projected |
| Approval & elections | countries/*.yaml term_end · campaign politics | 12 powers | projected | public 2000 term-end dates; approval drift, rallies and election stability shocks are projected mechanics |
| Research economy | research/techs.yaml · country research_slots | 8 techs · 12 powers | estimated | year gates, 1–3 slots, projected speed modifiers/funding, explicit designer/module/unit/equipment unlocks |
| National paths | `paths/paths.yaml` · campaign paths | 24 paths · 12 powers | projected | 2 focus-like paths per major power, 60 timed steps, tech/flag/budget/date prerequisites, sequential + branching steps, once-only completion effects, flags unlock dispatches and alt branch |
| Countries | `countries/*.yaml` | 12 | verified/estimated/projected | All playable powers; USA 4 formations (1st Armored, 3rd Infantry, 4th Mech, Air Expeditionary), RUS 3 (2nd Guards, 27th Motor Rifle, Air Regiment), the other ten powers 2–3 each |
| Formations | country YAML | 34 | projected | USA 4, RUS 3, CHN 3, DEU 3, JPN 3, GBR 3, FRA 3, IND 3, BRA 2, TUR 3, POL 2, ZAF 2. The ten new baselines start fully equipped and at training/supply/fuel 100; USA/RUS keep their deliberate campaign shortfalls |
| Characters (leaders, ministers, generals) | `web/src/campaign/roster.json` | 84 fictional + 24 world leaders | fictional / real (officials) | Leaders reference the roster; real-world leader portraits for Spain/Ukraine are in `art/portraits/world-leaders.json` |

Run locally:

```sh
node web/scripts/campaign/validate.mjs --coverage
cargo run -p redline-tools -- pack validate content/      # world packs unchanged
```

## 3 · Missing / estimated / disputed / verified — policy

- **Missing** entries are omitted deliberately rather than invented: the parser rejects broken
  references; a country without a YAML file simply has no campaign systems and the UI says so.
- **Estimated** entries must carry a `source` with `status: estimated` and a short reference
  (public specification, rounded statistical yearbook figure). Abstract stats are explicitly
  gameplay estimates.
- **Disputed** entries use `status: disputed` (none in the 2000 pack; the field exists).
- **Verified** entries need a public source note in the country/definition `sources` list. Only
  borders (Natural Earth) and the US 2000 population figure carry `verified` in this pack.
- **Projections**: any value created by game mechanics (budgets, stockpiles, formation
  organisation, readiness, market prices) is `projected` and is registered as such in the
  country `data_status` map, so a UI tooltip can tell the player what is historical and what is
  scenario. A later start date must not be shown historical data from a later year; the pack
  records `start_date` and `latest_historical_date`, and `is_historical` exists in
  `redline-campaign::intel` for labelling.
