---
name: redline-content-pack
description: Use when authoring, compiling, validating or shipping Redline content packs (TOML → rlpack → hashed static files) — no script, no eval, everything pinned by hash.
---
# Content packs

## Rules
- Content is data: TOML compiled into typed Cond, Effect, policy DAG, MIO and law records. No expressions, no eval.
- Packs are the unit of versioning and modding. A save manifest pins pack_hash; a mismatch is refused with a diagnostic.
- Signal keys, visibility indexes and DAG edges are derived at compile time — never at runtime.
- Every pack ships with en and es locale entries; no prose lives inside the pack itself.

## Steps
1. Edit or add TOML under content/<module>/.
2. Run cargo run -p redline-tools -- pack validate content/ and cargo run -p redline-tools -- pack build content/ --out packs/.
3. Run cargo run -p redline-tools -- i18n check and cargo test -p redline-rules --test parity.
4. Read the build report: coverage, unreachable nodes, predicate depth ≤ 8, size budget.
5. Commit the sources and the rebuilt pack manifest; bump the pack version on every change.

## Done when
- Validate and build are clean; parity fixtures and en/es key parity are green;
- The pack hash changed and the PR explains why.
