# Campaign data pack — schema, validation, load order and modding guide

The 2000 campaign baseline lives in **versioned YAML files** under `web/public/campaign/`.
The simulation worker fetches and parses them at startup and hands the Rust engine a JSON pack
(`{ manifest, start_date, files: [{ entry, data }], characters: [{ id, tag, role, traits }] }`);
`start_date` selects a dated historical start overlay (default: the base manifest date). The
`characters` array is not a YAML file: the loader derives it from the portrait roster
(`web/src/campaign/roster.json` + `world-leaders.json`) so the engine can apply roster traits
deterministically (commander movement speed in C3a; appointments in C3b). Editing YAML changes
the game on the next page load — no rebuild and no Rust change. Invalid packs are rejected by the
engine before they can enter authoritative state.

```
web/public/campaign/
  manifest.yaml               schema_version, start_date, latest_historical_date, load_order
  equipment/{categories,infantry,ground,air,naval}.yaml
  research/techs.yaml
  designers/{fighter,helicopter,armor,naval}.yaml
  templates/{unit_types,templates,synthetic_test}.yaml
  markets/offers.yaml
  intelligence/agencies.yaml
  events/2000.yaml
  events/historical-2000.yaml
  decisions/2000.yaml
  decisions/historical-2000.yaml
  countries/*.yaml          twelve playable powers (USA, RUS, CHN, DEU, JPN, GBR, FRA, IND, BRA, TUR, POL, ZAF)
  overlays/2004.yaml        dated start overlay (effective_from 2004-01-01)
  overlays/2008.yaml        dated start overlay (effective_from 2008-01-01)
```

## Commands

```sh
# quick JS validator (full YAML parser + reference/date/quantity/module checks); --selftest proves
# it rejects duplicate ids, broken references, impossible dates, negative inventory, incompatible
# modules and offers exceeding stock; --coverage prints the coverage matrix
node web/scripts/campaign/validate.mjs --coverage
node web/scripts/campaign/validate.mjs --selftest
npm run campaign:coverage --workspace web        # writes docs/research/data-coverage.md
node web/scripts/campaign/coverage.mjs --check    # CI freshness check
node web/scripts/campaign/import-worldbank.mjs --refresh  # fetch World Bank 2000 indicators + 1990–2000 trend series, refresh snapshots+YAML
node web/scripts/campaign/import-worldbank.mjs --check    # verify YAML and both World Bank snapshots (2000 baseline, 1990–2000 trends)
node web/scripts/campaign/import-regions.mjs              # write estimated regional baselines from snapshot
node web/scripts/campaign/import-regions.mjs --check      # verify regional baselines match snapshot
node web/scripts/campaign/import-oob.mjs                  # write 2000 formation designations from snapshot
node web/scripts/campaign/import-oob.mjs --check          # verify designations and source lines match snapshot
node web/scripts/campaign/import-equipment.mjs            # write 2000 formation equipment/reserve stockpiles
node web/scripts/campaign/import-equipment.mjs --check    # verify equipment baseline matches snapshot

# convert the YAML pack to the JSON payload consumed by the engine (used by tests/tooling)
node web/scripts/campaign/pack-json.mjs --out crates/redline-campaign/tests/fixtures/pack.json
node web/scripts/campaign/pack-json.mjs --start 2004-01-01 --out /tmp/pack-2004.json

# engine tests (includes validating the fixture and the acceptance scenario)
cargo test -p redline-campaign -p redline-wasm
npm run e2e:systems --workspace web     # end-to-end incl. live YAML edit without code change
```

The Rust engine re-validates the pack in `Definitions::from_pack_json` (duplicate ids, broken
references, impossible dates, negative quantities, incompatible modules, offers exceeding seller
stock). `GameSession::loadCampaignDefs` returns `{ ok:false, errors:[…] }` with file-qualified
messages and refuses to load an invalid pack. The two validators intentionally mirror each other;
the Node one also checks files on disk against `load_order` and the character roster.

## Load order & override rules

1. Files are loaded in the order listed in `manifest.load_order`. Cross-file references are
   resolved after all files are parsed, so order only matters for **duplicate ID detection**.
2. Duplicate IDs are an error, never an override. To replace content, edit the definition (or
   ship a different pack root selected by the manifest).
3. `load_order` must list every `.yaml` file present in the known subdirectories (the JS
   validator flags files on disk that the manifest never loads).
4. The pack is identified by `pack_id`; the id and state version are stored in snapshots so a
   save remembers which data it was played with. Changing pack data does **not** rewrite an
   existing save: campaign state is persisted separately from definitions.
5. **Dated start overlays** (`kind: overlay`) are listed in `load_order` and validated against the
   base pack. A start date selects the latest overlay whose `effective_from` is on or before the
   requested start (`2000-01-01` when none applies; selectable starts are the manifest base date
   plus every overlay `effective_from`). The loader applies exactly that overlay to the base
   definitions; base files and other overlays are never mutated. An overlay dated before the base,
   duplicate `effective_from`, unknown country tag/id, or broken reference is rejected by both
   validators, even when a different start date is loaded.

## Schema (schema_version 1)

Every file has `schema_version: 1` and a `kind`. IDs are dotted lower-case
(`equipment.bmp3`, `template.armored_battalion`, `designer.usa.lockheed`, …). Dates are ISO
`YYYY-MM-DD` strings and validated as real calendar dates. Money is integer **cents**;
percent effects use `*_pct` integer keys. `source: { ref, status }` is required on models,
unit types, templates and offers (`verified|estimated|disputed|projected|example`).

| File kind | Key fields |
|---|---|
| `manifest` | `schema_version`, `pack_id`, `title_key`, `start_date` (base calendar start, tick 0 = 2000-01-01), `latest_historical_date`, `projection_policy`, `load_order` |
| `overlay` | `effective_from`, `latest_historical_date`, optional `sources[{ref,status}]`, `countries{tag: partial country patch}`, optional `offers[]`, `events[]`, `decisions[]`, `techs[]` (full entries replace an existing id or append a new id) |
| `equipment_categories` | `categories[]: { id, name_key, branch }` |
| `equipment_models` | `models[]: { id, name_key, category, origin, introduced, requires_tech?, cost_cents, build_days, upkeep_cents_per_day, fuel_litres_per_day, crew, stats{}, source }` |
| `techs` | `techs[]: { id, name_key, summary_key, year, days, prerequisites[], effects.unlocks[] }` (unlocks designers, modules, unit types or equipment models) |
| `designer_category` | `category`, `category_name_key`, `slots[]`, `modules[]: { id, name_key, slot, weight, available_from, requires_tech?, effects{} }`, `designers[]: { id, name_key, country, requires_tech?, capacity, platforms[]: { id, name_key, base_model, max_weight, base_stats{}, slots[], allowed_modules[] } }` |
| `unit_types` | `unit_types[]: { id, name_key, branch, requires_tech?, personnel, equipment[{category,count}], fuel_litres_per_day, supply_tons_per_day, training_days, base_cost_cents, mobility{speed_kmh,mode}, combat{attack,defense,breakthrough}, tags[]?, source }` |
| `templates` | `templates[]: { id, name_key, available_from, tags[], components[{type,count}], equipment_policy{category,allow_older_models}, source }` |
| `market` | `offers[]: { id, name_key, seller, model, quantity, condition, unit_price_cents, currency, available_from, export{embargoed_to[]}, lead_days, lot_size, lot_interval_days, source }` |
| `intelligence` | `funding_levels[]: { level, name_key, daily_cost_cents, success_bonus_bps }`, `missions[]: { id, name_key, description_key, domain, duration_days, cost_cents, exposure_bps, skill }`, `agencies[]: { id, name_key, country }` |
| `events` | `events[]: { id, name_key, body_key, kind, once, trigger{date_from,date_to,countries[],flags_required?[],flags_absent[],conditions[]}, choices[]: { id, label_key, effects[] } }` |
| `decisions` | `decisions[]: { id, name_key, description_key, countries?[], available_from, cost_cents, cooldown_days, effects[] }` |
| `paths` | `paths[]: { id, country, name_key, ai_weight, source, steps[]: { id, name_key, duration_days, cost_cents, weight?, prerequisites{techs[],flags[],flags_absent[],budget_cents?,available_from?,date_to?}, next[], effects[] } }` (sequential/branching DAG; first step starts the path; each completion applies effects once; flags can gate event triggers and branches) |
| `strategic` | `air_defence[]: { id, name_key, model (existing equipment.sam), range_km, interception_bps, cost_cents, build_days, source }`, `missiles[]: { id, name_key, summary_key?, range_km, damage_bps, evasion_bps, cost_cents, build_days, launch_window_days, source }`, `satellites[]: { id, name_key, summary_key?, launch_cost_cents, launch_days, recon_bonus_bps, network_bonus_bps, visibility_bonus_bps, max_active, source }`, `countries{tag: {air_defence{id:qty}, missiles{id:qty}, satellites{id:qty}}}` (additive campaign strategic layer; nuclear deterrence remains in the base engine) |
| `campaign/trends/worldbank-1990-2000.json` | Vendored World Bank annual trend series 1990–2000 for all 12 powers × 12 indicators, packed into the same integer units as the 2000 baseline; schema 1. Generated by `import-worldbank.mjs --refresh` and verified by `--check`. Used only for trend context sparklines, never as simulation input. |
| `country` | `id`, `tag`, `name_key`, `start_date`, `research_slots (1..3)`, `data_status{borders,government,population,gdp_musd,budget,inventory,formations,equipment_stats,designers,research,intelligence}` (population/gdp verified from World Bank API 2000 snapshot), `start{population,gdp_musd,budget_cents,budget_income_cents_per_day}`, `government{leader,party_key,ideology_key,term_end}`, `indicators{...12 World Bank 2000 fields...}`, `parties[4]{name_key,ideology_key,role: ruling|coalition|opposition|aligned}`, `regions[5]{name_key,type_key,population,gdp_share_bps,industry[],energy[],resources[],agriculture[],ports,airports,rail_km,supply_hubs,army_bases,air_bases,naval_bases}`, `military{doctrine_key,reserve_personnel,techs[]}`, `designers[]`, `agency`, `inventory.stockpile{}`, `formations[]: { id, name_key, template, equipment{category:{model:qty}}, training?, supply?, fuel? }`, `sources[{ref,status}]` |

### Effect grammar (events/decisions)

| `type` | Fields | Meaning |
|---|---|---|
| `budget_cents` | `value` (signed int) | Add to the campaign ledger (clamped at 0) |
| `modifier` | `key` in `readiness_bonus\|construction_pct\|research_pct\|training_bonus`, `value`, `days` | Timed modifier (readiness bonus is active in formation readiness; training bonus accelerates daily training) |
| `flag` | `value` (string) | Set a persistent country flag (`flags_absent` conditions test it) |
| `intel_security` | `value` | Add agency security (0..100) |
| `research_progress` | `value` days | Advance the first active research project |

### Historical start overlays

The base pack is the 1 January 2000 baseline. Later available starts live in `overlays/<year>.yaml`
with `kind: overlay` and `effective_from: "YYYY-MM-DD"`. Supported starts are derived from the base
`manifest.start_date` plus every overlay `effective_from`; the pack JSON root `start_date` (sent by
the UI/worker or `pack-json --start`) selects one. The engine applies the latest overlay with
`effective_from <= start_date`, sets every country's effective `start_date`, updates
`latest_historical_date` from that overlay, and starts the DWP world calendar at the matching tick
(`2004-01-01` = tick 1461, `2008-01-01` = tick 2922, relative to 2000-01-01) without replaying
past days. Saves store the selected pack JSON (including root `start_date`), so an `RLC1` snapshot
restores the same start, overlay leader/tech/offer state and world tick.

Overlay patch semantics (mirrored by the Node validator and Rust engine):

- `countries.<TAG>` is a partial patch deep-merged into the base country file: objects merge
  recursively (`start`, `government`, `military`, `inventory.stockpile`, `data_status`, `indicators`),
  arrays/scalars replace (`parties`, `military.techs`, `regions`), and `formations[]` entries are
  upserted by `id` (only changed fields need to be listed; a new `id` must carry full fields).
  `id`, `tag` and `start_date` cannot be overridden by a patch. Overlay `sources` are appended to
  the patched country source lists. All map to existing external ids (country tag, roster leader,
  techs, designers, agency, templates, models, categories); unknown ids are validation errors.
- `offers[]`, `events[]`, `decisions[]` and `techs[]` entries must carry an `id`. An entry with the
  same id replaces the base entry; a new id is appended. Existing validators then check all
  references, dates, quantities, effects, seller stock and character-roster leaders on the merged
  pack.
- Date gating stays in force: 2000 starts never load 2004/2008-only leaders, techs, offers or
  events; later starts carry their own current leaders/techs/offers and past-dated event windows
  never re-fire (`event.not_eligible`). Research year gates still reject future-year projects.
- Provenance: overlay `latest_historical_date` updates the effective historical date; patched
  countries set `data_status` for the values they replace (e.g. `government: verified`,
  `population/gdp_musd: estimated`, `budget: projected`), and the overlay `sources` line records
  that leadership/party facts are public record while economic/military/gameplay values are
  estimates or projected. `docs/research/data-coverage.md` §1b lists the latest dated coverage per
  category and start, the leaders across starts, and each overlay's source line.

### Rejection examples (from `--selftest`)

```
equipment/infantry.yaml: duplicate id "equipment.m4_carbine" (equipment); already defined as equipment in equipment/infantry.yaml
templates/templates.yaml: template.training_mechanized: component references unknown unit type "unit.wizards"
countries/USA.yaml: country.usa: government.term_end is not a valid date
countries/RUS.yaml: country.rus: inventory.stockpile.equipment.bmp3 must be a non-negative integer (got -4)
designers/armor.yaml: platform.m1a2: incompatible module "module.fighter.fuel.drop_tanks" (equipment.fighter) for equipment.mbt platform
markets/offers.yaml: offer.rus.bmp3_surplus: seller RUS holds 15 × equipment.bmp3 in stockpile, but the offer promises 99
overlays/2004.yaml: effective_from 1999-01-01 is before base start_date 2000-01-01
overlays/2004.yaml: country "XXX" is not defined in countries/*.yaml
overlays/2004.yaml: countries/USA.yaml: country.usa: government.leader "USA-leader-missing" is not in the character roster
overlays/2004.yaml: markets/offers.yaml: offer.usa.bradley_surplus: model references unknown equipment "equipment.unknown"
strategic/strategic.yaml: ad.patriot: model equipment.m1a2 must be an equipment.sam battery (got equipment.mbt)
strategic/strategic.yaml: strategic USA: missiles references unknown missile "missile.unknown"
```

## Modding guide — add a country or a system in five steps

1. Copy `countries/USA.yaml` to `countries/XXX.yaml`, set `tag` to an existing playable tag
   (`world.json → playable`), fill `start`, `techs`, `designers`, `agency`, `inventory` and
   `formations`. Add the file to `manifest.load_order`.
2. Add the equipment models it uses under `equipment/*.yaml` (or reuse existing ones). Models
   must be operated by their `origin` country to be offered by that seller.
3. Validate: `node web/scripts/campaign/validate.mjs --coverage`. The validator tells you which
   reference, date, quantity or module is wrong and in which file.
4. Add localisation keys for every `name_key` / `summary_key` / `description_key` you introduced
   to `web/src/i18n/loc/en.json` and `es.json`, then run
   `cargo run -p redline-tools -- i18n build` (regenerates `en-XA`) and `npm test --workspace web`.
5. For cargo tests regenerate the fixture
   (`node web/scripts/campaign/pack-json.mjs --out crates/redline-campaign/tests/fixtures/pack.json`).
   In the browser just reload — the worker fetches the edited YAML.

**Worked example (system e2e §9):** changing `unit.armor.personnel` from `220` to `240` in
`templates/unit_types.yaml` makes the Armored Battalion template total change from 820 to 880
personnel in the UI and in the engine projection with no code change.

## Change process & migrations

- **Additive** changes (new optional definitions, new events, new countries, new dated overlays)
  need no state migration; existing 2000 saves stay byte-compatible because overlays only apply
  when the selected start date requests them.
- **Later starts** use a new `overlays/<year>.yaml` file plus its manifest `load_order` entry and
  localisation keys for any new `name_key`/`summary_key`/`description_key`/`label_key`. Add the
  overlay to `pack-json` fixture regeneration, run the JS validator selftest/coverage and the native
  `historical_start_overlays_*` test, and keep 2000 baseline values untouched so replay hashes and
  existing saves are unchanged.
- **Breaking** schema changes bump `manifest.schema_version` and `STATE_VERSION` in
  `crates/redline-campaign/src/state.rs`; `Campaign::from_snapshot` rejects unknown state
  versions with a typed snapshot error instead of silently misreading a save. A migration
  function must be added alongside the bump (pattern: `from_snapshot` reads the old version,
  rewrites missing fields, then deserialises into the current type).
- **Campaign pack vs world packs**: the campaign pack is separate from `content/*.toml` (the
  compiled `core.*` world packs). The `redline-tools pack validate content/` gate is unchanged.
- Snapshot format: `RLC1 | defs_len u32 | state_len u32 | pack JSON | state JSON | engine bundle`;
  plain legacy bundles without `RLC1` still restore the engine world and the worker attaches a
  fresh campaign pack at the saved tick (`needsCampaignDefs()`).

See also: `docs/architecture-campaign.md` (ownership & boundaries), `docs/research/coverage.md`,
`docs/research/millennium-dawn.md`, `docs/research/assessment.md`.
