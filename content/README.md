# content/

Authored Redline content packs (TOML) compiled by the `redline-data` content pipeline into
hash-pinned packs under `packs/`:

- `world/core.world.toml` — 193-nation reference table (5 P5, NATO founders, flags, modifiers)
  and 1,268 authored map states (deterministic fallback from `redline_data::mapgen`; swap for
  Natural Earth + geoBoundaries rows keeping the same schema and pinned sources).
- `econ/core.econ.toml` — 12 commodities and 8 building archetypes.
- `politics/core.politics.toml` — 5 ideologies, 24 subideologies, 23 faction archetypes,
  12 laws × 3 stances.
- `blocs/core.blocs.toml` — 3 authored blocs (NATO/EU/BRICS) + 8 regional templates.
- `policy/core.policy.toml` — 8 global programs + 12 authored majors × 18-node policy DAGs
  (224 nodes) and 28 decisions.
- `history/core.history.toml` — 3 era cards (2001 security, 2003 disarmament, 2008 liquidity)
  + 12 major crisis cards, compiled into the runtime history catalog.
- `tech/core.tech.toml` — 24 techs (6 categories × 4 eras), 6 equipment archetypes × 2 variants,
  7 doctrines and 4 training levels.
- `loc/en.json` + `loc/es.json` — localisation catalogues for every `loc:` key used by packs.

Commands:

```
cargo run -p redline-tools -- pack validate content/
cargo run -p redline-tools -- pack build content/ --out packs/
```

`pack validate` runs the full compile/validation gates (schema/reference integrity, predicate
depth ≤ 8, per-major policy DAG acyclicity/reachability, event windows/MTTH/termination, tech
prerequisite DAG/unlock references, en/es loc parity and original-text sanity).
