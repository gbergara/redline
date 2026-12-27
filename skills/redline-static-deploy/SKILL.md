---
name: redline-static-deploy
description: Use when building or shipping Redline to GitHub Pages or Vercel — WASM worker build, relative base, .nojekyll, budgets and post-deploy smoke checks.
---
# Static deploy (GitHub Pages / Vercel)

## Rules
- v1 is static only: no server functions, no secrets, no runtime environment. The same dist/ goes to Pages and Vercel.
- Releases come from Conventional Commits via release.yml (semantic-release); never bump a version by hand. Stable is earned by a green Stability run.
- Single-threaded WASM baseline: never require COOP/COEP or SharedArrayBuffer on Pages.
- Load WASM and packs via relative URLs — new URL(..., import.meta.url) — with base './'.
- Budgets are gates: shell ≤ 300 KB gz, WASM ≤ 1.5 MB gz, packs lazy ≤ 7 MB, first load ≤ 5 MB gz, cold start ≤ 1.5 s.

## Steps
1. wasm-pack build crates/redline-wasm --target web --release --out-dir web/src/pkg --out-name redline_wasm
2. npm ci, npm run test --workspace web, npm run build --workspace web → web/dist
3. touch web/dist/.nojekyll; check dist sizes against budgets (npm run budget --workspace web).
4. Push to main → release.yml: tests → semantic-release (tag, CHANGELOG, GitHub Release + redline-vX.Y.Z.tar.gz)
   → reusable deploy-pages.yml (stable at /redline/, main at /redline/latest/).
5. Smoke the deployed URL: load, start a 10-year fast-forward, save, reload, export, import, switch EN ↔ ES.
6. Open a Vercel preview for the PR and run the same smoke list there (headers optional, never required).

## Done when
- The Pages URL passes the smoke list with the network blocked after first load;
- The replay hash of the deployed build equals the local and CI hash;
- No server or environment dependency appears in the build manifest.
