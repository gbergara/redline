# Modding Redline — content packs, rlpack and alternate history

Redline treats content as **compiled data, never script**. Authors write TOML packs plus
`en`/`es` localisation catalogues; `redline-tools` compiles them through `dzygar-data` into a
closed Rust IR, validates every gate, and writes canonical `.rlpack` bytes + a pinned
`packset.json`. The simulation never sees language, script or raw TOML.

- Core content lives in `content/`:
  - `world/core.world.toml` — 12-country reference table (ranks, P5, NATO founders, flags, modifiers).
  - `policy/core.policy.toml` — the 8-node authored policy-program DAG.
  - `history/core.history.toml` — 3 authored history cards.
  - `loc/en.json` + `loc/es.json` — every `loc:` key referenced by the packs.
- A standalone **alternate-history sample pack** lives in `examples/alt-history/` (do not edit
  `content/` to try things out). It has a compact world pack, two diverging history cards and
  both locale catalogues.

## Quickstart

Run from the repository root (commands are the same locally and in CI):

```bash
# Validate one content root (compiles end-to-end; any error fails loudly).
cargo run -q -p redline-tools -- pack validate content/
cargo run -q -p redline-tools -- pack validate examples/alt-history

# Compile + write deterministic .rlpack files and packset.json.
cargo run -q -p redline-tools -- pack build examples/alt-history --out /tmp/alt-packs
ls /tmp/alt-packs
# alt.history.rlpack  alt.world.rlpack  packset.json
```

`pack validate` prints one line with pack count, countries, policies, events, resolved loc keys
and the 32-byte `pack_hash`, for example:

```
pack validate ok: 2 packs (7 countries, 0 policies, 2 events, 17 loc keys), pack_hash cb6c2221...
```

`pack build` writes:
- `<pack-id>.rlpack` per pack — little-endian canonical bytes (`RLPK` magic), deterministic
  across runs and machines;
- `packset.json` — `schema: 1`, the combined `packHash`, and per-pack `contentHash`,
  `locHash`, `manifestHash`, `bytes`, `version`, `ruleVersion`.

Rebuilding the same source must produce byte-identical `.rlpack` files and `packset.json`
(`redline-tools/src/pack.rs` and `parity_content.rs` assert determinism).

## Content-root layout and authoring schema

A **content root** is one directory containing TOML packs and a `loc/` directory:

```
<root>/
  loc/en.json         # required; flat {"key": "text"} object, lower_snake dot keys
  loc/es.json         # required; exact same key set + matching {placeholders}
  world.toml          # exactly ONE world pack (kind = "world")
  policy.toml         # optional policy packs (kind = "policy")
  history.toml        # optional history packs (kind = "history")
```

Every TOML file starts with:

```toml
schema = 1
id = "alt.history"      # unique pack id (ASCII); built files are <id>.rlpack
kind = "history"        # "world" | "policy" | "history"
version = 1
```

Unknown fields are rejected (`deny_unknown_fields`), so typos never disappear silently. A pack
must contain only its own kind's tables.

### World pack (`kind = "world"`)

Exactly one world pack per root, declaring `[[countries]]`, optional top-level `flags = [...]`
and `modifiers = [...]`:

- `tag`: 3 uppercase ASCII/digit characters, unique.
- `name`, plus all policy/event title/description/summary keys: `loc:` references only (no
  inline prose).
- `rank`: `0..=4` (superpower → minor power).
- `p5` (bool), `nato_founder` (bool, default false).
- Exactly **5** countries must have `p5 = true`.
- Flags and modifiers are lower_snake ids; they are interned in sorted order so ids never
  depend on declaration order.

`examples/alt-history/world.toml` is a minimal 7-country example with two flags and two
modifiers.

### Policy pack (`kind = "policy"`)

`[[policies]]`: `id` (unique), `title`/`description` `loc:` keys, `cost_pp` `1..=5000`,
`duration_days` `1..=3650`, optional `requires = ["other_policy_id"]`, optional `gate = { ... }`
predicate, `effects = [ ... ]` (max 16). The compiler checks the DAG is acyclic, every node is
reachable from a requirement-free root, and computes each node's tier (longest path from a
root). See `content/policy/core.policy.toml`.

### History pack (`kind = "history"`)

`[[events]]`: `id` (unique across all history packs in the root), `title`/`summary` `loc:` keys,
up to 8 `tags`, `window.earliest`/`latest` (`YYYY-MM-DD`, 2000–2200, inclusive ticks),
`scheduling.cadence` (`"weekly"` or `"monthly"`), `base_mtth_days` / `min_mtth_days` /
`max_mtth_days` (`min ≥ 1`, `min ≤ base ≤ max ≤ 100000`), `prereqs` predicate, up to 8
`mtth_modifiers` (`factor_bps` in `1000..=30000`), 1–8 `choices` (each with positive
`ai_weight` and `effects`), and optional `[events.alt]` fallback (title + effects).

History cards are probability fields, not date rails: prerequisites gate eligibility, MTTH
modifiers adjust the keyed weekly/monthly hazard, and an armed card whose window closes resolves
to its `alt` fallback instead of firing. The compiler extracts sorted/deduped signal keys so the
runtime schedules only due/interesting cards.

### Closed predicate and effect vocabularies

Predicates (tagged by `kind`, nesting depth ≤ 8, combinators non-empty):
`always`, `flag { country, flag }`, `country_stability_gte { country, bps }`,
`world_tension_between { lo_bps, hi_bps }`, `has_posture { country, posture }` (`survive`,
`retrench`, `hedge`, `build`, `assert`, `expand`), `not { of }`, `all { items }`, `any { items }`.

Effects (max 16 per list):
`add_treasury { country, cents }` (`|cents| ≤ 10^15`),
`change_tax { country, tax = "corporate" | "personal", delta_bps }` (`|Δ| ≤ 5000`),
`add_influence { from, to, delta_bps }` (`from != to`, `|Δ| ≤ 10000`),
`add_stability { country, delta_bps }`, `add_war_support { country, delta_bps }`,
`set_flag { country, flag }`, `apply_modifier { country, modifier, days }` (`1..=3650 days`).

There is no script VM, no eval and no string interpolation: adding a new predicate or effect is
a code review in `dzygar-data`, not a content accident.

## Validation gates (what `pack validate` enforces)

1. Schema 1, unique pack ids, `version ≥ 1`, pack kind matches its tables.
2. Links: country/flag/modifier/`loc:` references all resolve; world has exactly 5 P5 states.
3. Predicate depth ≤ 8, combinators non-empty, tension ranges ordered, stability ≤ 10000 bps.
4. Policy DAG acyclic, roots present, all nodes reachable; cost/duration ranges; effect caps.
5. History cards: valid dates and ordered window, min ≤ base ≤ max MTTH, ≤ caps on tags,
   modifiers and choices, choices non-empty and weights positive, alt-fallback shape.
6. Localisation: exact key parity between `en` and `es`, matching `{placeholder}` sets,
   non-empty trimmed values (≤ 400 chars to prevent pasted prose), no `loc:` values, and
   original-text sanity markers reject copied source wording.
7. Deterministic canonical bytes and blake3 hashes.

Any failed gate exits non-zero with every error listed; a broken pack never yields a green
"validate ok".

## Packset hashing and save pinning

Every compiled pack has:
- `contentHash`: blake3 over canonical pack bytes (`RLPK` payload);
- `locHash`: blake3 over the locale tables (localisation never enters world state);
- `manifestHash`: blake3 over the canonical `PackManifest` (id, version, schema, `ruleVersion`,
  content hash, module table, loc hash).

`PackSet::pack_hash` (`packHash` in `packset.json`) hashes `redline.packs.v1`, the pack count
and every manifest in **sorted pack-id order**, so it is independent of file order and changes
when any pack id, version, module or byte changes. Saves and campaign sessions pin this 32-byte
hash together with `schema`, `rule_version` and `wasm_hash` (paper §05 D10); restoring a save
with a different packset is rejected with a `pack_hash` mismatch instead of running on
mismatched rules. The native Scale-Lab harness uses a fixed synthetic pack hash
(`SYNTHETIC_PACK_HASH`) so replay hashes stay stable across content edits.

## Alternate-history packs

An alternate-history pack is a normal history pack authored around a diverging premise instead
of a narrow historical window:

- use wide `window` bounds (often a decade or more) and prerequisites built from flags,
  stability, tension and postures rather than a single date;
- give conditional `mtth_modifiers` so the card accelerates or stalls with world state;
- provide weighted `choices` whose effects set/clear flags that later cards read;
- always provide `[events.alt]` so a window closing while armed has an explicit branch;
- keep all player text in `loc/en.json` + `loc/es.json` and clean-room original.

`examples/alt-history/` demonstrates two cards: a Pacific currency pact (weekly; joins set
`alt_pacific_pact`, declines raise war support, fallback applies `alt_tariff_shock`) and an
energy charter reform (monthly; compromise sets `alt_energy_charter`, hardline transfers
treasury and applies `alt_energy_shock`). It validates and builds with the commands above.

Combining with the core packs: a content root must contain exactly one world pack, so either
(a) build the sample as its own self-contained root/packset, or (b) add your alternate-history
TOML plus its new loc keys to an existing root such as `content/` and rebuild — the resulting
`packset.json` `packHash` changes and pins the combined packset. Campaign modes
(Historical / Dynamic / Sandbox, see `dzygar-data::mode`) shape hazard curves and gates over
the same compiled cards.

## Status and limits in this phase

The compiler, validation gates, deterministic `.rlpack` build and packset hash pinning are
implemented and locked by `parity_content.rs` and `redline-tools` tests. The live browser app
still boots the authored scenario/synthetic worlds; wiring a custom built packset into a user
campaign (including a pack import UI) is part of the remaining Phase 4/5 work. Built outputs
are not meant to be edited by hand — change TOML/loc and rebuild; never commit secrets or
generated `target/` artefacts.
