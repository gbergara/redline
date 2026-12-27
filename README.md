# Redline

**Grand strategy in a browser tab.** Modern-era grand strategy (2000 → present) with the full strategic machinery of Hearts of Iron IV + Millennium Dawn — economy, debt and interest, inflation, influence and satellite states, factions and coalitions, UN / NATO / EU / AU blocs, MIOs, land / air / naval fronts, missiles and nuclear deterrence — rebuilt clean-room as a solo-first, static, bilingual (English + Spanish) web game.

> Engine: **Дзиґар / Dzygar** (reusable deterministic simulation kernel) · Game: **Redline**

## Design paper (v2.1)

- **Read online:** <https://gbergara.github.io/redline/initial-design/> — one self-contained HTML file, works offline once loaded; the live Unit Token Lab is in §09.
- **Repo site:** <https://gbergara.github.io/redline/> — landing + worklog for now; the game will live at that root when it exists (`/latest/` serves `main`, see [Worklog, versioning and releases](#worklog-versioning-and-releases)).
- **Source:** [`docs/initial-design/index.html`](docs/initial-design/index.html) — staged into Pages by `scripts/stage-site.sh` from `.github/workflows/release.yml` → `.github/workflows/deploy-pages.yml`.

What is in it: the clean-room parity matrix tagged **v1.0 / v1.x**, the 42-week solo-first roadmap and v1.x pack plan, static deployment and CI / semantic-release hardening, determinism and fixed-point rules, the dynamic history engine, the Redline brand system, the interactive Unit Token Lab (MBT, IFV, Frigate, Fighter across five renderers), `AGENTS.md` / `DESIGN.md` / skills, and the huge-N benchmark ledger (Appendix C).

## Status

**Phase 0 — kernel truth (97%) and Phase 1 — static vertical slice (69%), see the [worklog](docs/worklog/index.html).** The workspace carries the Phase-0 kernel, the Phase-1 simulation slice (12-nation scenario, Appendix B economy cards 1–3, influence card 4, 8 policy programs, 6 crisis cards, 3 procedural templates, one land front model, timed reduce autonomy), a wasm `GameSession` with JSON projections behind a revision-fenced module Web Worker, Scale-Lab reports, i18n scaffolding and the CI/release pipeline:

- **Engine (`dzygar-*`, never imports `redline-*`):**
  - `dzygar-core` — fixed point O1–O5 (`mul_bps`, `mul_micro`, `mul_q32`, `div_round`), generational handles, keyed RNG substreams, calendar math, canonical xxh3-128 hashing.
  - `dzygar-world` — `BitSet`, generational `Slots`, `CanonicalState` encoding.
  - `dzygar-data` — closed `Cond` / `Effect` IR, `ModeProfile` (Historical / Dynamic / Sandbox), `PackManifest` / `PackSet` hashing, predicate-depth validation.
  - `dzygar-flow` — cadence tiers (D/W/M/Q with monthly stagger), fork-join phase barrier, sequential + native `parallel` `run_phase`, deterministic merge, `CommandQueue`, `Scheduler`, `advance_tick` / `advance_tick_with_delta`.
  - `dzygar-events` — MTTH hazard math (Appendix B card 7), padded tick windows, event cursor, signal index.
  - `dzygar-ai` — fixed-point utility scorer and action tables.
  - `dzygar-proto` — `CommandEnvelope`, `WorldDelta` row-bitmap frames, `WorldHeader`, `TickSummary`.
  - `dzygar-snapshot` — Zstd/raw codec, 64 KiB chunking, `SaveManifest`, blake3 per chunk + raw snapshot, single-file bundles, build-pin checks, migration hooks.
  - `dzygar-bridge` — game-agnostic `Session` (advance slices with one union delta frame per slice, snapshot bundle, pinned restore).
  - `dzygar-bench` — dev-only Scale-Lab harness (`bench` / `replay` / `report`, rungs S/M/L/XL/E, snapshot + delta metrics, Appendix-C JSON).
  - `dzygar-demo` — engine-boundary proof game (one entity, two phases, a weekly event card).
- **Game (`redline-*`):**
  - `redline-rules` — eight-phase pipeline with the Phase 1 economy core (`economy.rs`: interest, weekly service, restructuring gate, quarterly growth/cycle/inflation ring — Appendix B cards 1–3), influence mechanics (`influence.rs`: pool, rank slots, manual spread, cooldown, coup gate — card 4), the 12-nation / 60-state / 3-bloc scenario (`World::scenario_s12`), SoA arenas + dirty bitsets, synthetic S/M/L/XL worlds, commands, lossless world snapshot, delta frame, canonical state hash (`RULE_VERSION = 5`). Policy programs (`policy.rs`), weekly crisis cards (`crisis.rs` via `dzygar-events`), monthly procedural templates (`templates.rs`) and the land front model (`war.rs`) are compiled data/pure formulas with provenance rows `POLICY.*`, `CRISIS.*`, `TEMPLATE.*`, `WAR.*` in [`docs/provenance.md`](docs/provenance.md); parity fixtures in `crates/redline-rules/tests/parity_*.rs`.
  - `redline-ai` — deterministic credit budget (`ceil(n/28)`), priority queue, postures, `dzygar-ai` scoring wrapper.
  - `redline-wasm` — wasm-pack build: `SoloSession` (synthetic S-rung eval session) and `GameSession` (12-nation scenario: JSON projections, JSON command envelopes, slice delta frames, snapshot / pinned restore) plus replay entry points; protocol smoke runs the module worker in Chromium, Firefox and WebKit.
  - `redline-tools` — `i18n check` / `i18n build`, `bench publish` (rewrites the paper's Appendix-C ledger block), `pack validate`.
- **Web scaffolding:** `web/` npm workspace with `en`, `es`, `en-XA` catalogues (18 keys), `npm test --workspace web`, and the Playwright module-worker smoke test in Chromium, Firefox and WebKit (`web/test/worker-smoke.mjs`).
- Operating manual extracted from the paper: [`AGENTS.md`](AGENTS.md), [`DESIGN.md`](DESIGN.md) and [`skills/`](skills/).

```sh
cargo test --workspace                            # 165 tests
cargo run --release -p dzygar-bench -- bench 20y --rung S --seed 42
cargo run --release -p dzygar-bench -- replay --seed 42 --years 10   # d3f9c13ff8175db03d9413e67cb72644
cargo run -q -p redline-tools -- i18n check
cargo run -q -p redline-tools -- bench publish    # regenerate the paper ledger from bench/reports/
bash scripts/build-wasm.sh web                    # wasm-pack -> web/src/pkg
npm ci && npm test --workspace web
# worker smoke (needs `npx playwright install chromium firefox webkit`):
REDLINE_EXPECTED_HASH_10Y=d3f9c13ff8175db03d9413e67cb72644 \
REDLINE_EXPECTED_HASH_365=69c86bce61c410f67567f9f347f31374 \
  npm run e2e:smoke --workspace web
npm run e2e:protocol --workspace web             # worker protocol smoke (init / cmd / advance / save / restore)
```

Exit criteria proven on this machine: S-rung 20-year p95 0.111 ms (budget 12 ms), hot world 206 KB, snapshot 174 KB raw → 62 KB Zstd, typical delta 694 B, snapshot/restore continues to the identical hash, and the 10-year replay hash `d3f9c13ff8175db03d9413e67cb72644` is identical in sequential native, native parallel with 1/4/8 Rayon threads, and single-thread WASM inside Chromium, Firefox and WebKit. Open Phase-0 polish: the cross-machine proof on the CI runner (first push to `main`) and Zstd inside the WASM build (browser currently uses the raw codec; 178 KB is still under the 250 KB budget). Phase 1 is at 69%: the simulation slice is complete (scenario, economy, influence, 8 policies, 6 crisis cards, 3 procedural templates, land front, timed reduce autonomy) and the wasm `GameSession` + revision-fenced module worker protocol pass a three-browser protocol smoke; the React + Vite client with mirror store, IndexedDB/`.redsave` saves, map shell and the bilingual e2e exit audit are next.

## Worklog, versioning and releases

- **Worklog:** [`docs/worklog/index.html`](docs/worklog/index.html) — live at <https://gbergara.github.io/redline/worklog/>. Per-phase completion, the Phase 0 checklist, Scale-Lab numbers and what is left next; updated by hand until the game build can generate it.
- **Versioning:** Conventional Commits on `main` drive [semantic-release](.releaserc.json): `feat` → minor, `fix`/`perf`/`revert` → patch, `type!`/`BREAKING CHANGE` → major. Release plumbing lives in `.github/workflows/release.yml` and the reusable `.github/workflows/deploy-pages.yml`; `scripts/setVersion.mjs` is the single writer of root and web `package.json`, `package-lock.json`, `[workspace.package] version` in `Cargo.toml` and workspace packages in `Cargo.lock`; `scripts/stage-site.sh` builds the static site for both the release tarball (`redline-vX.Y.Z.tar.gz`) and Pages; `scripts/build-wasm.sh` wraps wasm-pack with an absolute output path.
- **Pages layout:** `/redline/` serves the newest `stable/vX.Y.Z` release (or `main` until one exists) and `/redline/latest/` serves `main`. `docs/worklog/` and `docs/initial-design/` are staged under both roots.
- **First release:** with no prior tags, the first `feat` commit merged to `main` cuts `v1.0.0` and creates `CHANGELOG.md`.

## Reading locally

Open [`docs/index.html`](docs/index.html), [`docs/initial-design/index.html`](docs/initial-design/index.html) or [`docs/worklog/index.html`](docs/worklog/index.html) in any modern browser — no build step, no server.
