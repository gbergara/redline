---
name: redline-parity-fixture
description: Use when adding or changing a Redline mechanic that maps to a row of the parity matrix (paper §02 / Appendix B) — write the fixture first, keep the mechanic clean-room, update the matrix evidence.
---
# Parity fixture

## Rules
- Parity is a testable rule, not a copy: state the player-facing consequence, then the fixture that proves it.
- Numbers come from Appendix B / docs/provenance.md with a FormulaId attached; never invent a coefficient quietly.
- No Clausewitz script, no copied text. If a mechanic cannot be expressed as data, redesign the mechanic.

## Steps
1. Find the row in docs/parity.md (paper §02). Write the parity rule in one sentence.
2. Add a fixture in crates/redline-rules/tests/parity_<name>.rs using the shared scenario harness.
3. Drive it through commands or events; assert integers exactly (bps, cents), never floats.
4. Add the boundary counter-example just below and above the threshold — e.g. 4999 vs 5000 bps for the coup gate.
5. Run cargo test -p redline-rules parity_ and cargo run -p redline-tools -- parity report.
6. Update the evidence column in docs/parity.md and, if needed, Appendix B of the paper.

## Done when
- A failing version would exist without the mechanic; both sides of every boundary are covered;
- The coverage report shows the row green; no test depends on unseeded randomness.
