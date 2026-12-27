# Redline

**Grand strategy in a browser tab.** Modern-era grand strategy (2000 → present) with the full strategic machinery of Hearts of Iron IV + Millennium Dawn — economy, debt and interest, inflation, influence and satellite states, factions and coalitions, UN / NATO / EU / AU blocs, MIOs, land / air / naval fronts, missiles and nuclear deterrence — rebuilt clean-room as a solo-first, static, bilingual (English + Spanish) web game.

> Engine: **Дзиґар / Dzygar** (reusable deterministic simulation kernel) · Game: **Redline**

## Design paper (v2.1)

- **Read online:** <https://gbergara.github.io/redline/initial-design/> — one self-contained HTML file, works offline once loaded; the live Unit Token Lab is in §09.
- **Repo site:** <https://gbergara.github.io/redline/> — landing + worklog for now; the game will live at that root when it exists (`/latest/` serves `main`, see [Worklog, versioning and releases](#worklog-versioning-and-releases)).
- **Source:** [`docs/initial-design/index.html`](docs/initial-design/index.html) — staged into Pages by `scripts/stage-site.sh` from `.github/workflows/release.yml` → `.github/workflows/deploy-pages.yml`.

What is in it: the clean-room parity matrix tagged **v1.0 / v1.x**, the 42-week solo-first roadmap and v1.x pack plan, static deployment and CI / semantic-release hardening, determinism and fixed-point rules, the dynamic history engine, the Redline brand system, the interactive Unit Token Lab (MBT, IFV, Frigate, Fighter across five renderers), `AGENTS.md` / `DESIGN.md` / skills, and the huge-N benchmark ledger (Appendix C).

## Status

**v1.0 roadmap at 69% — Phase 0 kernel 97%, Phase 1 static vertical slice 100%, Phase 2 statecraft core 46%, Phase 3 war & operations 75%, Phase 4 content cut & release 55% (see the [worklog](docs/worklog/index.html)).** The workspace carries the deterministic Rust→WASM simulation, the playable React + Vite client, the content compiler and authored packs, the war/operations model and the release/Stability tooling:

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
  - `dzygar-bench` — dev-only Scale-Lab harness (`bench` / `replay` / `report` / `soak` with per-tick invariants and p95/flatness gates, rungs S/M/L/XL/E).
  - `dzygar-demo` — engine-boundary proof game (one entity, two phases, a weekly event card).
- **Game (`redline-*`):**
  - `redline-rules` — eight-phase pipeline with the economy core (`economy.rs`: Appendix B cards 1–3), influence (`influence.rs`, card 4), 8 policy programs, 6 crisis cards, 3 procedural templates, the land front model (`war.rs`), politics (`politics.rs`: coalitions, 23 factions, 12 laws, elections), diplomacy/UN/NATO/subjects (`diplomacy.rs`, `un.rs`), the state supply network + occupation (`supply.rs`, `occupation.rs`), air/naval budgets (`airnav.rs`) and nuclear deterrence (`nuclear.rs`); 12-nation / 60-state / 3-bloc scenario (`World::scenario_s12`), SoA arenas, synthetic S/M/L/XL worlds, commands, snapshot v5 (`RLW5`) and canonical hash (`RULE_VERSION = 6`). Formulae and FormulaIds live in [`docs/provenance.md`](docs/provenance.md); parity fixtures in `crates/redline-rules/tests/parity_*.rs` (75 fixtures).
  - `redline-ai` — deterministic credit budget (`ceil(n/28)`), priority queue, postures, L0 posture beam planner, L1 fiscal solver and influence allocation, L2 GOAP-lite front commander and L3 event responder.
  - `content/` + `packs/` — authored `core.world`, `core.policy`, `core.history` TOML packs, compiled `.rlpack` files and `packset.json` hash manifest.
  - `redline-wasm` — wasm-pack build: `SoloSession` and `GameSession` (12-nation scenario: JSON projections, JSON command envelopes, slice delta frames, snapshot / pinned restore) plus replay entry points.
- **Web app (`web/`):** React 19 + Vite 7 client over the revision-fenced module worker — HUD, 12-nation selector, policy panel, influence actions, front posture panel, news ticker, advance day/week/auto-run, EN/ES/en-XA switch with Intl formatting, IndexedDB saves with manifest-last swap, `.redsave` export/import, Web Locks single-writer lease, persistence request + cue, lazy PixiJS v8 map canvas with SVG counters and the Token Lab (MBT, IFV, Frigate, Fighter).
  - `redline-tools` — `i18n check` / `i18n build` (247 keys in en/es/en-XA), `bench publish`, `pack validate` / `pack build` (rlpack TOML → hashed `.rlpack` packs), `parity report`, `provenance check`.
- **Web scaffolding:** `web/` npm workspace with `en`, `es`, `en-XA` catalogues (18 keys), `npm test --workspace web`, and the Playwright module-worker smoke test in Chromium, Firefox and WebKit (`web/test/worker-smoke.mjs`).
- Operating manual extracted from the paper: [`AGENTS.md`](AGENTS.md), [`DESIGN.md`](DESIGN.md) and [`skills/`](skills/).

```sh
cargo test --workspace                            # 230 tests
cargo run --release -p dzygar-bench -- bench 20y --rung S --seed 42
cargo run --release -p dzygar-bench -- replay --seed 42 --years 10   # c6c1dd6469a719cd4413cdbaf99cede7
cargo run --release -p dzygar-bench -- soak --seed 42 --years 50     # invariants + p95 + flatness gate
cargo run -q -p redline-tools -- pack validate content/
cargo run -q -p redline-tools -- parity report
cargo run -q -p redline-tools -- provenance check
bash scripts/check-budgets.sh                    # after npm run build --workspace web
cargo run -q -p redline-tools -- i18n check
cargo run -q -p redline-tools -- bench publish    # regenerate the paper ledger from bench/reports/
bash scripts/build-wasm.sh web                    # wasm-pack -> web/src/pkg
npm ci && npm test --workspace web
# worker smoke (needs `npx playwright install chromium firefox webkit`):
REDLINE_EXPECTED_HASH_10Y=c6c1dd6469a719cd4413cdbaf99cede7 \
REDLINE_EXPECTED_HASH_365=c9d5846e02d36163ddab7058c677bade \
  npm run e2e:smoke --workspace web
npm run e2e:protocol --workspace web             # worker protocol smoke (init / cmd / advance / save / restore)
npm run build --workspace web                    # web/dist, base ./, relative asset URLs
npm run e2e --workspace web                      # three-browser app smoke in en, es, en-XA
npm run e2e:audit --workspace web                # 10y soak + cold start + budget exit audit
```

Proof on this machine: S-rung 20-year p95 0.293 ms (budget 12 ms), hot world 302 KB, snapshot 275 KB raw → 70 KB Zstd, typical delta 750 B, snapshot/restore continues to the identical hash, and the 10-year replay hash `c6c1dd6469a719cd4413cdbaf99cede7` is identical in sequential native, native parallel 1/4/8 threads, and single-thread WASM inside Chromium, Firefox and WebKit. The Phase 1 exit audit runs the 12-nation app in all three browsers under `/redline/latest/`: 10-year hash `da19801078e5fc0917f433129d89959e`, cold start ≤ 303 ms, ~3.8 ticks/s auto-run, slice p95 ≤ 3.0 ms, budgets shell 98 KB gz / WASM 133 KB gz / total 398 KB gz, and app smoke passes in en, es and en-XA. The Stability workflow, soak gate, parity/provenance tools and budget script are in place. Open: evidence refresh in `docs/parity.md` for the merged Phase 2/3 fixtures, Phase 2 content/industry/majors/map pack, Phase 3 runtime integration + full 193-nation browser world, Phase 4 PWA/modding/content cut/stable release, and the cross-machine CI proof + optional WASM Zstd from Phase 0.

## Worklog, versioning and releases

- **Worklog:** [`docs/worklog/index.html`](docs/worklog/index.html) — live at <https://gbergara.github.io/redline/worklog/>. Per-phase completion, the Phase 0 checklist, Scale-Lab numbers and what is left next; updated by hand until the game build can generate it.
- **Versioning:** Conventional Commits on `main` drive [semantic-release](.releaserc.json): `feat` → minor, `fix`/`perf`/`revert` → patch, `type!`/`BREAKING CHANGE` → major. Release plumbing lives in `.github/workflows/release.yml` and the reusable `.github/workflows/deploy-pages.yml`; `scripts/setVersion.mjs` is the single writer of root and web `package.json`, `package-lock.json`, `[workspace.package] version` in `Cargo.toml` and workspace packages in `Cargo.lock`; `scripts/stage-site.sh` builds the static site for both the release tarball (`redline-vX.Y.Z.tar.gz`) and Pages; `scripts/build-wasm.sh` wraps wasm-pack with an absolute output path.
- **Pages layout:** `/redline/` serves the newest `stable/vX.Y.Z` release (or `main` until one exists) and `/redline/latest/` serves `main`. `docs/worklog/` and `docs/initial-design/` are staged under both roots.
- **First release:** with no prior tags, the first `feat` commit merged to `main` cuts `v1.0.0` and creates `CHANGELOG.md`.

## Reading locally

Open [`docs/index.html`](docs/index.html), [`docs/initial-design/index.html`](docs/initial-design/index.html) or [`docs/worklog/index.html`](docs/worklog/index.html) in any modern browser — no build step, no server.
