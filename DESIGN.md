# DESIGN.md — Redline (canonical contract)

Modern-era grand strategy in a browser tab. Mechanic parity with HOI4 + Millennium Dawn, clean-room
implementation, solo-first, English + Spanish from day one. Long-form rationale and diagrams: docs/initial-design/index.html (live: https://gbergara.github.io/redline/initial-design/).

## 1. Identity
- Engine: Dzygar (crates dzygar-*, reusable, game-agnostic). Game: Redline (redline-*, web/, content/, brand/).
- Name: Redline. Tagline: "Find the red line first." (ES: "Encuentra la línea roja primero.")
- Colour rule: crimson means a threshold was crossed; amber is action; teal is diplomacy or good news.
- Voice: wire service, not war movie. Numbers first, no exclamation marks, civilian cost shown not celebrated.

## 2. Pillars
1. Thresholds over sprawl — every mechanic has a visible red line.
2. One static bundle — GitHub Pages / Vercel; no server, no database in v1.
3. Flat forever — cost scales with active entities; year 20 costs like year 1.
4. Readable at 24 px — cartoonish tokens, ink outlines, three flat tones.
5. Bilingual by default — English + Spanish ship together; the simulation never sees language.

## 3. Runtime
- Rust 2024, stable pinned. Engine crates (`dzygar-core`, `dzygar-world`, `dzygar-flow`, `dzygar-events`, `dzygar-ai`,
  `dzygar-proto`, `dzygar-snapshot`, `dzygar-bridge`) live in [github.com/gbergara/dzygar](https://github.com/gbergara/dzygar)
  and are pinned by release tag in `Cargo.toml`; game crates `redline-rules`, `redline-ai`, `redline-campaign`,
  `redline-data`, `redline-wasm` compile to wasm32-unknown-unknown (wasm-pack --target web) and run in one module Web
  Worker. `redline-bench` (native, tokio + rayon) is dev-only. `dzygar-server` is deferred and not built in v1.
- UI: TypeScript + React + Vite, base './', single page, PixiJS v8 map canvas + inline SVG counters.
  The UI holds a mirror (snapshot + deltas) and view state; the worker owns World.
- Hosting: GitHub Pages (production), Vercel (previews). No COOP/COEP dependency: single-threaded WASM baseline.

## 4. State and arithmetic
- SoA arenas in Vec columns, generational IDs (24-bit slot + 8-bit generation), BitSets for alive and dirty.
- i64 Cents (0.01), i64 Micro (1e-6), i32 Bps (1/10 000), Q32.32 ratios; i128 intermediates.
- Rounding: mul_bps, mul_micro, mul_q32, div_round — half away from zero, one place. No f32/f64 anywhere in sim.

## 5. Determinism contract
- D1 integer-only state · D2 named rounding · D3 ordered iteration (no HashMap in sim)
- D4 sequential default; optional threaded shards merge by (entity_id, field_id) with identical hashes
- D5 keyed RNG substream(seed, tick, actor, purpose) · D6 commands sorted by (seat, seq)
- D7 canonical hash = xxh3-128 over LE column bytes + tick + rev + pack_hash + rule_version
- D8 no wall clock, locale, Intl, Math.random or user agent in decisions or hashes
- D9 a snapshot decoded into a fresh session must hash equal · D10 saves record wasm_hash, pack_hash, rule_version, schema
- Guarantee: same seed + command log + wasm_hash => same state hash, in every engine and harness.

## 6. Time
- One tick = one day. Eight phases, always in this order when due:
  Economy → Politics → Diplomacy → Influence → AI → Supply → Combat → Events.
- Cadence tiers: D daily · W weekly (Mon) · M monthly · Q quarterly (Mar/Jun/Sep/Dec).
  Weekly: prices and trade, diplomacy, auto-influence tick and votes, front orders.
  Monthly: budget close; staggered country cabinet and politics (country i on day (i mod 28) + 1); auto-influence;
           UN; scheduled events. Quarterly: inflation, GDP revision, cycle; power ranking; bloc reviews; grand strategy.
- Every phase is a barrier: active IDs only → evaluate → merge in ascending ID → publish changed signals.

## 7. Saves
- Save = SaveManifest + Zstd chunks. IndexedDB holds manifests and the chunk ring; OPFS and .redsave files hold
  exports and replays.
- Write order: chunks first, manifest last in one transaction; every write carries (save_id, rev); an older rev is
  discarded; the previous manifest is kept until the next commit; the Web Locks lease "redline-save:<profile>" makes
  one tab the writer; blake3 per chunk and over the raw snapshot; import validates pack_hash and wasm_hash and writes
  a new save id. Autosave every 30 ticks at commit boundaries, off the tick path. Recovery = newest valid manifest.

## 8. Worker protocol (revision-fenced, one advance in flight)
- UI → worker: init(seed, scenario, mode, packs) · cmd(CommandEnvelope{seat, seq, tickGuard, action, args}) ·
  advance(ticks 1..8, screens) · projection(screens) · save · restore(manifest, chunks).
- worker → UI: ready(header) · ack(cmdId, ok, rev or code) · tick(TickReport, WorldDelta, projections) ·
  projection(screen, bytes) · snapshot(manifest, chunks) · failed(code, lastGoodRev).
- Transfer ArrayBuffers; never post the world. Deltas ≤ 4 KB typical, ≤ 40 KB on monthly days, snapshot ≤ 250 KB Zstd.

## 9. i18n-first
- Locales in v1: en and es (complete) plus the en-XA pseudo-locale in CI. "Redline" is a proper noun and is not translated.
- Strings: web/src/i18n/loc/en.json and es.json, typed keys. Content packs reference loc: keys, never text.
- No concatenation; ICU placeholders and plurals; number, date and currency formatting only via Intl in the UI.
- Checks: key parity, placeholder parity, every pack key resolves, equal state hash under en and es, e2e and
  screenshots in en, es and en-XA, no bare literals in components or Rust.
- Spanish: neutral international Spanish; tú for direct actions, third person for world narration; es as fallback locale.

## 10. AI (bounded, anytime, deterministic)
- L0 Grand Strategist (monthly/quarterly, staggered): posture in {SURVIVE, RETRENCH, HEDGE, BUILD, ASSERT, EXPAND};
  beam search (width 4, depth 4) over the compiled policy DAG; envelopes and red lines.
- L1 cabinet (monthly, staggered): Budget Solver (debt-stabilising primary balance pb* = (r − g)·d, NPV gate on
  borrowing, restructuring trigger at 75% service) · Politics Minister · Diplomacy and Bloc Agent (influence knapsack).
- L2 Operational Commanders (weekly and on signal): theatre, front GOAP (Hold/Push/Encircle/Withdraw/Reinforce),
  logistics. L3 Event Responders: utility over due cards under red-line constraints.
- Budget: deterministic work credits decide how many tasks run; priority = (class, urgency, age, id); round-robin
  cursor for minors. Wall clock is only an emergency fuse. Target ≤ 2.2 ms/day average, hard cap 4 ms.

## 11. Dynamic history
- Historical beats are crisis cards with windows, prerequisites, MTTH modifiers, choices/ai_weights and an
  alt-history fallback. No date-locked rails and no global polling: signal-indexed subscriptions, weekly or monthly
  cadence, a timing wheel, and a weekly hazard p = Δdays / mtth_eff from a keyed substream per event.
- Campaign modes: Historical (logistic hazard near the anchor, strict gates), Dynamic (default; geometric, full
  modifiers), Sandbox (flat hazard, relaxed gates, alt branches, template shocks). One engine, one ModeProfile.
- UX: attention-budgeted — at most one crisis modal per 4 weeks; everything else is ticker, weekly brief, timeline.

## 12. Content pipeline (data, not script)
- TOML → rlpack validate/compile → hashed packs (world, econ, politics, blocs, policy, history, tech, war) plus
  locale packs (en, es). Closed Cond and Effect vocabularies; no eval, no script VM. Signal keys extracted at compile.
- Validation: schema, references, acyclicity, reachability, termination, parity fixtures, provenance and
  original-text check, determinism smoke, i18n key parity. Majors: 18–40 authored policy nodes; minors: procedural.

## 13. Visual language
- Tokens use a 120×72 design space; one TOKENS table drives five renderers (inline SVG, SVG.js 3, PixiJS v8,
  Two.js, Three.js toon showcase). 2.2-unit ink stroke, three flat tones, faction palettes swap body colours only.
- Production: PixiJS v8 for the map canvas; inline SVG for counters and HUD (viewport-culled, about 300 tokens max);
  SVG.js and Two.js for tooling; Three.js only as a lazy showcase chunk.

## 14. Parity and scope
- Parity is the §02 matrix plus the Appendix B formula cards, enforced by fixtures. Full list: docs/parity.md.
- Reference facts: interest premiums (debt/GDP×10 + 0.33×policy + 5×threat + 0.1×tension, clamp 0.8–50; weekly
  service = debt×0.00019×interest×fx, fx ≤ 2) · influence pool 10 000 bps, coup ≥ 50%, satellite ≥ 81%, slots 3–7,
  manual 50 PP / 30 days / +150 bps · factions 23 archetypes, 3 slots, 1500 PP, tiers 20/40/60/80 · UNSC 9+ yes and
  no P5 veto, GA two-thirds for ascension/seat/budget, simple majority otherwise · coalition invite cost grows with
  seats × distance, 75% refund · weekly event hazard bps = 70 000 / mtth_eff_days.

## 15. Budgets (targets, proven in CI)
p95 tick ≤ 12 ms (193 nations, year 20, single-thread WASM) · year-20 p95 ≤ 1.25 × year-1 · hot world ≤ 2 MB ·
worker ≤ 250 MB at year 20 · snapshot ≤ 1 MB raw and ≤ 250 KB Zstd · deltas ≤ 4 KB typical · first load ≤ 5 MB gz ·
cold start ≤ 1.5 s · app shell ≤ 300 KB gz · WASM ≤ 1.5 MB gz · packs ≤ 7 MB lazy.

## 16. Non-goals for v1
Live multiplayer servers (see paper §13), accounts, cloud saves, leaderboards, matchmaking, real-time co-op,
3D units on the map, province-level combat, Clausewitz script compatibility, Steam Workshop.

## 17. Roadmap (paper §12)
0 kernel truth (headless + WASM determinism) · 1 static vertical slice on GitHub Pages (12 nations, 10 years,
EN + ES) · 2 statecraft (politics, blocs, tech and MIOs, content packs, AI L0/L1, history engine) · 3 war and
operations (fronts, supply, air and naval, missiles, L2/L3, full 193-nation worker world) · 4 parity completion,
polish, release · 5 optional and unscheduled: live rooms.

## 18. Releases and hosting
- Repo github.com/gbergara/redline → https://gbergara.github.io/redline/ (stable) and /redline/latest/ (main).
- Conventional Commits only; main runs release.yml: tests → semantic-release (vX.Y.Z, CHANGELOG.md, GitHub Release with
  redline-vX.Y.Z.tar.gz) → reusable deploy-pages.yml. A manual Stability run marks a release stable (stable/vX.Y.Z).
- PRs: ci.yml enforces the commit convention and runs Rust fmt/clippy/tests, the WASM build, web tests, e2e in en, es
  and en-XA, and the web build. No secrets or server code in the bundle.
