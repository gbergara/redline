# Redline

**Grand strategy in a browser tab.** Modern-era grand strategy (2000 → present) with the full strategic machinery of Hearts of Iron IV + Millennium Dawn — economy, debt and interest, inflation, influence and satellite states, factions and coalitions, UN / NATO / EU / AU blocs, MIOs, land / air / naval fronts, missiles and nuclear deterrence — rebuilt clean-room as a solo-first, static, bilingual (English + Spanish) web game.

> Engine: **Дзиґар / Dzygar** (reusable deterministic simulation kernel) · Game: **Redline**

## Design paper (v2.1)

- **Read online:** <https://gbergara.github.io/redline/initial-design/> — one self-contained HTML file, works offline once loaded; the live Unit Token Lab is in §09.
- **Repo site:** <https://gbergara.github.io/redline/> — a placeholder landing for now; the game will live at that root when it exists.
- **Source:** [`docs/initial-design/index.html`](docs/initial-design/index.html) — GitHub Pages publishes this folder as-is (`.github/workflows/pages.yml`).

What is in it: the clean-room parity matrix tagged **v1.0 / v1.x**, the 42-week solo-first roadmap and v1.x pack plan, static deployment and CI / semantic-release hardening, determinism and fixed-point rules, the dynamic history engine, the Redline brand system, the interactive Unit Token Lab (MBT, IFV, Frigate, Fighter across five renderers), `AGENTS.md` / `DESIGN.md` / skills, and the huge-N benchmark ledger (Appendix C).

## Status

Pre-implementation: the design paper is the only artefact so far. The game's hosting model is specified in §04 (GitHub Pages stable at `/redline/`, latest at `/redline/latest/`); until the game exists, the Pages site serves the paper.

## Reading locally

Open [`docs/initial-design/index.html`](docs/initial-design/index.html) in any modern browser — no build step, no server.
