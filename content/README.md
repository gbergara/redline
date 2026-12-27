# content/

Authored Redline content packs (TOML) compiled by the `dzygar-data` content pipeline:

- `world/core.world.toml` — world reference table (countries, ranks, P5 flags, NATO founders,
  flags and modifier ids).
- `policy/core.policy.toml` — 8-node authored policy-program DAG with closed `Cond`/`Effect`
  trees and localisation keys.
- `history/core.history.toml` — 3 compiled history cards (windows, prerequisites, MTTH
  modifiers, choices/ai_weights, alt fallbacks, extracted signal keys).
- `loc/en.json` + `loc/es.json` — localisation catalogues for every `loc:` key used by the packs.

Commands:

```
cargo run -p redline-tools -- pack validate content/
cargo run -p redline-tools -- pack build content/ --out packs/
```

`pack validate` runs the full compile/validation gates (schema, references, predicate depth ≤ 8,
policy DAG acyclicity/reachability, event windows/MTTH/termination, en/es loc parity and
original-text sanity). Built, hash-pinned packs live in `packs/` (`*.rlpack` + `packset.json`).
