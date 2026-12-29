---
name: redline-tick-perf
description: Use when a Redline phase or WASM worker slice is slow, or before merging any hot-path change — profile, fix, and prove byte-identical results inside the tick budget.
---
# Tick and phase performance

Trigger: p95 tick above budget, a phase-counter regression, or any change touching dzygar-world, redline-rules or redline-ai.

## Rules
- Profile first: redline-bench phase counters → cargo flamegraph → browser Performance panel. Write the expected gain before editing.
- Work must scale with active, dirty or due entities. Never "all countries", never the event catalog, never history.
- No f64, no HashMap iteration, no String keys in sim paths. Use indexes, dirty bitsets, timing wheels, per-phase tables.
- Cache keys include every mutated input (generation or rev invalidation) — otherwise it is a correctness bug.
- Optimisation must be byte-identical. A semantic change needs rule_version + migration and its own review.

## Steps
1. Reproduce: cargo run -p redline-bench -- bench 20y --fixture <name>; record mean, p95, max and phase costs.
2. Locate: compare phase counters year 1 vs year 20. A growing share is a decay bug — find the scan.
3. Fix the smallest structure: an index, a dirty mask, a timing-wheel row, a precomputed table.
4. Prove parity: cargo run -p redline-bench -- replay --seed 42 --years 10 before and after → identical hash.
5. Re-measure; report before/after mean and p95 plus the replay hash.

## Done when
- Replay hash identical (or rule_version bumped with approval);
- 20-year p95 ≤ 12 ms and ≤ 1.25 × the year-1 p95;
- redline-bench numbers and the fixture name are in the PR body.
