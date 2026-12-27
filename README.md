# Redline

**Grand strategy in a browser tab.** Modern-era grand strategy (2000 → present) with the full strategic machinery of Hearts of Iron IV + Millennium Dawn — economy, debt and interest, inflation, influence and satellite states, factions and coalitions, UN / NATO / EU / AU blocs, MIOs, land / air / naval fronts, missiles and nuclear deterrence — rebuilt clean-room as a solo-first, static, bilingual (English + Spanish) web game.

> Engine: **Дзиґар / Dzygar** (reusable deterministic simulation kernel) · Game: **Redline**

## Design paper (v2.1)

- **Read online:** <https://gbergara.github.io/redline/initial-design/> — one self-contained HTML file, works offline once loaded; the live Unit Token Lab is in §09.
- **Repo site:** <https://gbergara.github.io/redline/> — a placeholder landing for now; the game will live at that root when it exists.
- **Source:** [`docs/initial-design/index.html`](docs/initial-design/index.html) — GitHub Pages publishes this folder as-is (`.github/workflows/pages.yml`).

What is in it: the clean-room parity matrix tagged **v1.0 / v1.x**, the 42-week solo-first roadmap and v1.x pack plan, static deployment and CI / semantic-release hardening, determinism and fixed-point rules, the dynamic history engine, the Redline brand system, the interactive Unit Token Lab (MBT, IFV, Frigate, Fighter across five renderers), `AGENTS.md` / `DESIGN.md` / skills, and the huge-N benchmark ledger (Appendix C).

## Status

**Phase 0 — kernel truth (in progress).** The Cargo workspace now carries the first vertical slice of the paper's §04/§05 kernel:

- `crates/dzygar-core` — fixed-point arithmetic (rules O1–O5: `mul_bps`, `mul_micro`, `mul_q32`, `div_round`), generational handles, keyed RNG substreams (`substream(seed, tick, actor, purpose)`), Gregorian calendar math on `Tick` day numbers, canonical xxh3-128 hashing.
- `crates/dzygar-world` — `BitSet`, generational `Slots`, canonical state encoding.
- `crates/dzygar-flow` — cadence tiers (D/W/M/Q with monthly stagger), phase barriers, sequential and optional native-parallel `run_phase`, deterministic merge, revision-fenced `CommandQueue`, `Scheduler` and `advance_tick`.
- `crates/redline-rules` — Redline's eight phases as Phase 0 budgeted stubs (Economy → Events), SoA arenas, the synthetic world generator for Scale-Lab rungs S/M/L/XL, commands and the canonical state hash.
- `crates/dzygar-bench` — headless Scale-Lab CLI (`bench`, `replay`, `report`) writing Appendix-C JSON under `bench/reports/`.
- `crates/redline-wasm` — wasm32 replay entry points (`replay_hash`) that match the native hash.

Operating manual extracted from the paper: [`AGENTS.md`](AGENTS.md), [`DESIGN.md`](DESIGN.md) and [`skills/`](skills/).

```sh
cargo test --workspace
cargo run --release -p dzygar-bench -- bench 20y --rung S --seed 42
cargo run --release -p dzygar-bench -- replay --seed 42 --years 10
cargo build -p redline-wasm --target wasm32-unknown-unknown --release
```

Still to come in Phase 0: snapshot/restore (`dzygar-snapshot`), deltas and the worker bridge (`dzygar-proto`, `dzygar-bridge`), the browser WASM smoke in a Web Worker, and i18n scaffolding (`en`, `es`, `en-XA`). Phase 1 (the 12-nation vertical slice on GitHub Pages) starts after the Phase 0 exit criteria are green.

## Worklog, versioning and releases

- **Worklog:** [`docs/worklog/index.html`](docs/worklog/index.html) — live at <https://gbergara.github.io/redline/worklog/>. Per-phase completion, the Phase 0 checklist, Scale-Lab numbers and what is left next; updated by hand until the game build can generate it.
- **Versioning:** Conventional Commits on `main` drive [semantic-release](.releaserc.json): `feat` → minor, `fix`/`perf`/`revert` → patch, `type!`/`BREAKING CHANGE` → major. Release plumbing lives in `.github/workflows/release.yml` and the reusable `.github/workflows/deploy-pages.yml`; `scripts/setVersion.mjs` is the single writer of `package.json`, `package-lock.json`, `[workspace.package] version` in `Cargo.toml` and workspace packages in `Cargo.lock`; `scripts/stage-site.sh` builds the static site for both the release tarball (`redline-vX.Y.Z.tar.gz`) and Pages.
- **Pages layout:** `/redline/` serves the newest `stable/vX.Y.Z` release (or `main` until one exists) and `/redline/latest/` serves `main`. `docs/worklog/` and `docs/initial-design/` are staged under both roots.
- **First release:** with no prior tags, the first `feat` commit merged to `main` cuts `v1.0.0` and creates `CHANGELOG.md`.

## Reading locally

Open [`docs/index.html`](docs/index.html), [`docs/initial-design/index.html`](docs/initial-design/index.html) or [`docs/worklog/index.html`](docs/worklog/index.html) in any modern browser — no build step, no server.
