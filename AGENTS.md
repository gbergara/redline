# AGENTS.md — Redline

Redline is a solo-first, browser-native grand strategy game: HOI4 + Millennium Dawn mechanic parity in a
clean-room Rust simulation compiled to WebAssembly, running in a Web Worker behind a TypeScript + React + Vite UI.
Read DESIGN.md first. Long-form rationale: docs/initial-design/index.html (§01–§14) · live: https://gbergara.github.io/redline/initial-design/.

## Non-negotiables
1. Clean room. No Clausewitz/Paradox script; no copied names, prose, localisation or assets from Millennium Dawn.
   Mechanics and numeric facts only; every calibrated constant has a FormulaId and a row in docs/provenance.md.
2. Solo-first, static only. v1 is files on GitHub Pages / Vercel. No server, database, queue or account in the
   shipped app. Postgres / Redis / room shards are deferred (paper §13) and no core crate may depend on them.
3. One owner of the world. The WASM worker owns World; React holds a mirror (snapshot + deltas) and view state.
   Never read or mutate authoritative state from the UI thread.
4. Integer-only simulation. No f32/f64 in dzygar-world, redline-rules, redline-ai. Use i64 cents, i128 notional, i32 bps, Q32.32,
   and the helpers mul_bps / mul_micro / mul_q32 / div_round. No floats, no wall clock, no locale, no HashMap
   iteration in sim paths.
5. Determinism is a feature. Same seed + same command log + same wasm_hash => same state hash in Chrome, Firefox
   and Safari, in the native headless harness, and in sequential or optional threaded builds (contract D1–D10).
6. No whole-world scans. Work scales with active / dirty / due entities only: timing wheels, inverted signal
   indexes, dirty bitsets, sparse influence and trade graphs. Never iterate the event catalog, all history or
   "all countries" in a daily tick.
7. Optimisation must be byte-identical. A semantic change is a new rule_version with a migration and its own review.
8. Saves are sacred. Chunks first, manifest last, atomic swap, blake3, revision-fenced, Web Locks single-writer
   lease. Old saves load through migrations; a newer build's save never loads silently in an older build.
9. i18n-first: English + Spanish from the first string. Every player-facing string is a localisation key; no literals
   in components or Rust. Both locales complete for every change; placeholders and plural categories match; numbers
   and dates via Intl. e2e runs in en, es and the pseudo-locale en-XA. The simulation never sees language.
10. Budgets are gates. p95 tick ≤ 12 ms at 193 nations / year 20 in the worker; hot world ≤ 2 MB; snapshot ≤ 250 KB
    Zstd; first load ≤ 5 MB gz; cold start ≤ 1.5 s. A breach fails CI: redesign the phase, do not average it away.
11. Engine boundary. Dzygar lives at github.com/gbergara/dzygar (crates/dzygar-*); it never imports redline-* or knows
    game concepts. Redline (redline-*, web/, content/) depends on Dzygar through a pinned release tag, never the reverse.
    Engine changes ship with redline-bench numbers and the Dzygar demo RuleSet test still passing. Huge-N benchmark reports
    go to bench/reports/ and the ledger is published into the paper (Appendix C).

## Repository layout (target)
engine/  github.com/gbergara/dzygar — crates/dzygar-core dzygar-world dzygar-flow dzygar-events dzygar-ai dzygar-proto
         dzygar-snapshot dzygar-bridge dzygar-demo (own CI + semantic-release; pinned by tag in Cargo.toml; never imports redline-*)
game/    crates/redline-rules redline-ai redline-campaign redline-data redline-bench redline-wasm redline-tools
         content/ (TOML)   packs/ (built, hashed)
         web/ src/workers src/i18n (loc/en.json, loc/es.json) src/tokens (TOKENS) src/map (PixiJS) src/ui src/saves
         loc/  brand/ (mark, wordmark, tokens.css, BRAND.md)  docs/provenance.md  docs/parity.md  skills/

## Commands
- cargo test --workspace ; cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --check
- wasm-pack build crates/redline-wasm --target web --release --out-dir web/src/pkg --out-name redline_wasm
- npm ci ; npm run test --workspace web ; npm run e2e --workspace web ; npm run build --workspace web
- cargo run -p redline-bench -- bench 20y ; cargo run -p redline-bench -- replay --seed 42 --years 10
- cargo run -p redline-tools -- pack validate content/ ; cargo run -p redline-tools -- i18n check

## Definition of done (every change)
- Smallest complete change; a regression test fails before and passes after.
- Determinism: replay hash unchanged, or rule_version bumped with a migration note.
- Performance: before/after mean and p95 from redline-bench (or the browser harness) for any hot-path change.
- i18n: en + es keys present and reviewed; e2e green in en, es and en-XA; no hardcoded strings.
- Saves: backward compatible, or schema bumped with migration and a round-trip test.
- Content: packs compile and validate; parity fixtures green; no text copied from the audited mod.
- Docs: DESIGN.md and the paper updated when a design decision changes.

## Banned patterns
f32/f64 in state · HashMap iteration in sim · all-events / all-history loops · unbounded AI work · UI-owned state ·
synchronous save or snapshot on the tick path · posting the whole world to the UI · cache keys missing a mutated
input · optimisation without byte-identical replay · copied MD prose, names or assets · server imports in core
crates · hardcoded user-facing strings · skipping or weakening a gate to land a change.

## Commits and releases
- Conventional Commits only: feat → minor, fix / perf / revert → patch, type!: or BREAKING CHANGE → major.
  docs, ci, chore, refactor, test, style and build do not cut a release. PRs are rebase-merged; no merge commits.
- Push to main runs release.yml: tests → semantic-release (tag vX.Y.Z, CHANGELOG.md, GitHub Release) → the built
  static site is attached as redline-vX.Y.Z.tar.gz → deploy-pages.yml publishes stable at /redline/ and main at
  /redline/latest/. Marking a release stable is a manual Stability run (soak, determinism, budgets) that tags
  stable/vX.Y.Z. Repo: github.com/gbergara/redline.

## Workflow
- Profile first (redline-bench phase counters, cargo flamegraph, browser Performance panel). State the expected gain first.
- Reuse the skills in skills/ before a recurring job: redline-tick-perf, redline-event-card, redline-parity-fixture,
  redline-i18n, redline-token, redline-content-pack, redline-save-schema, redline-static-deploy.
- Stop after two failed fixes on the same symptom; report what was tried and what you would change.
- Reports lead with the conclusion: what changed, checks run with results, unverified risks.
