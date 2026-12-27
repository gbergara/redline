---
name: redline-event-card
description: Use when authoring or changing a Redline dynamic-history crisis card (TOML → compiled Cond/Effect) — dates as windows, prerequisites, MTTH modifiers, choices and ai_weights, alt-history fallback, fixtures for all three campaign modes.
---
# Dynamic history card

## Rules
- No fixed dates: window.earliest / window.latest, and firing is a weekly hazard roll derived from MTTH modifiers.
- Every predicate must exist in the closed Cond vocabulary — the compiler extracts signal keys; nothing is polled.
- Every card needs: prereqs, at least one choice with ai_weights, an alt_history fallback, and fixtures.
- Historical beats are anchors, not rails: they can fire late, be suppressed, or become an alt-history sibling.
- No prose copied from the audited mod: original titles, original options, loc keys only.

## Steps
1. Copy content/history/_template.toml; choose an id like region.year.slug and its tags.
2. Write the window, 3–6 strong prereqs, and mtth_modifiers each with a human reason.
3. Add 2–3 choices with effects from the Effect enum and ai_weights referencing postures or tags.
4. Define alt_history (when_suppressed / on_window_expiry / seeds) and optional chain steps.
5. Run: cargo run -p redline-tools -- pack validate content/ and cargo test -p redline-rules event_<id>.
6. Add fixtures: fires inside the window; suppressed → alt card fires; never eligible → archived with no side effects; dates differ across Historical, Dynamic and Sandbox for at least one seed.
7. Add loc keys to loc/en.json and loc/es.json — and nothing else.

## Done when
- The pack validates with zero warnings; the card appears in no per-tick scan path;
- The three mode fixtures pass with keyed seeds only (paper §07).
