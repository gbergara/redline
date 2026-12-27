# Campaign data coverage — 2000 baseline pack (`redline.core.2000`)

Generated from the pack itself with `npm run campaign:validate --workspace web -- --coverage`;
the same numbers are asserted by the validator. Latest supported historical date in this pack:
**2000-06-30** (`manifest.latest_historical_date`). Values after that date — and every gameplay
value labelled `projected` or `estimated` — are **scenario projections**, not historical claims.

## 1 · Coverage by country and category

Statuses: `verified` (checked against a cited public source) · `estimated` (public-data estimate
or rounded figure) · `projected` (gameplay value chosen for balance) · `missing`.

| Country | borders | population | gdp | budget ledger | inventory | formations | equipment stats | designers | research | intelligence |
|---|---|---|---|---|---|---|---|---|---|---|
| **USA** | verified | verified | estimated | projected | estimated | projected | estimated | estimated | estimated | estimated |
| **RUS** | verified | estimated | estimated | projected | estimated | projected | estimated | estimated | estimated | estimated |
| 10 other playable powers (CHN, DEU, JPN, GBR, FRA, IND, BRA, TUR, POL, ZAF) | verified (map + sim pack) | missing in campaign pack | missing | missing | missing | missing | missing | missing | missing | missing |
| 181 other polities (cartographic context) | verified (Natural Earth) | cartographic only | cartographic only | — | — | — | — | — | — | — |

Country files: `web/public/campaign/countries/USA.yaml`, `RUS.yaml`. Each carries a
`data_status` map (used to render this table) and a `sources` list.

## 2 · Coverage by domain

| Domain | Definition file(s) | Entries | Status | Notes |
|---|---|---|---|---|
| Equipment categories | `equipment/categories.yaml` | 13 | — | rifle, apc, ifv, mbt, spg, mlrs, sam, truck, fighter, helicopter, frigate, carrier, submarine |
| Equipment models | `equipment/{infantry,ground,air,naval}.yaml` | 26 | estimated | Costs/build days/upkeep in cents and abstract 0–100 stats; each model has `source.status: estimated`; models with no country operator in pack (e.g. Nimitz) exist for designers/catalogues only |
| Technology | `research/techs.yaml` | 8 | estimated | Own clean-room 8-project queue; durations 18–40 days chosen for the POC, not copied from any mod |
| Designers / platforms / modules | `designers/{fighter,helicopter,armor,naval}.yaml` | 8 designers · 8 platforms · 46 modules | estimated | All four categories present; capacity 1–2; module dates 1976–2000 (in-pack availability), tech gates |
| Unit types | `templates/unit_types.yaml` | 13 (incl. 1 test fixture) | estimated | Per-component equipment/fuel/supply/training/combat |
| Templates | `templates/templates.yaml` + `synthetic_test.yaml` | 6 (5 playable + 1 fixture) | example/estimated | `template.training_mechanized` matches the brief's example (source `example.synthetic`); fixture `template.synthetic.ifv_company` requires exactly 30 IFVs |
| Market offers | `markets/offers.yaml` | 4 (RUS BMP-3 ×15, RUS AK-74M ×2000, USA Bradley ×15, USA HEMTT ×20) | estimated | Seller stock is validated against country inventory |
| Intelligence | `intelligence/agencies.yaml` | 2 agencies · 4 missions · 4 funding levels | estimated | |
| Events | `events/2000.yaml` | 3 | example/projected | Dated windows Feb–Apr 2000; effects are gameplay values |
| Decisions | `decisions/2000.yaml` | 3 | example/projected | |
| Formations | country YAML | 7 | projected | USA 4 (1st Armored, 3rd Infantry, 4th Mech, Air Expeditionary), RUS 3 (2nd Guards, 27th Motor Rifle, Air Regiment) |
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
