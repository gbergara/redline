# PWA offline mode and cached campaign pack (issue #16)

Redline is still a static site (GitHub Pages / Vercel, no server, database or account), but after
one successful online load it is installable and fully playable offline.

## What ships

- **Web app manifest** — `web/public/manifest.webmanifest` with `name`, `short_name`,
  `display: standalone`, `start_url: "./"`, `scope: "./"` (subpath-relative so `/redline/`,
  `/redline/latest/` and Vercel previews work), theme/background `#070b0f`, and 192/512/maskable
  icons. `web/index.html` links the manifest and favicon; `web/scripts/pwa-icons.mjs` generates the
  icon set (`web/public/icons/`) from the original `BrandMark` reticle/red-line geometry with
  `sharp` (`npm run pwa:icons --workspace web`).
- **Service worker** — generated after every `vite build` by `web/scripts/pwa.mjs` into
  `dist/sw.js` plus `dist/pwa-precache.json`. It registers from `web/src/pwa.ts` with the document
  base as scope (`sw.js` + `./`), so one build works under any subpath.
  - **Versioned caches**: `redline-precache-<content-hash>` and `redline-runtime-<content-hash>`;
    old `redline-*` caches are deleted in `activate`, and clients are claimed.
  - **Precache**: app shell/hashed chunks, WASM, campaign YAML/JSON pack (manifest, load order,
    paths/events/etc, trends), PWA manifest/icons, fonts, essential map geometry/textures and the
    unit atlas. Individual portraits are not precached; the list is checked against the 5 MiB
    first-load gzip budget on every build (`pwa-precache.json` records `gzipBytes`,
    `firstLoadBudgetBytes` and hashes).
  - **Offline navigation fallback**: navigation requests are network-first and fall back to the
    precached `index.html` when the network is unavailable.
  - **Stale-while-revalidate for lazy assets**: portraits, map/military/unit assets and other
    runtime requests are served from the runtime cache when present while a background fetch
    refreshes the entry; missing entries are fetched and cached. Saves remain IndexedDB/.redsave
    files, not network assets.
  - **Campaign pack offline**: the worker's startup campaign-pack fetch (`campaign/manifest.yaml` +
    `load_order` YAML) goes through the precached service-worker cache, so the campaign systems
    load without a network.
- **Install and offline UI**: `web/src/App.tsx` listens to `beforeinstallprompt`/`appinstalled`
  and shows an **Install app** button only when the browser offers installation (dismissal hides
  it until the browser offers it again); an offline badge appears whenever `navigator.onLine` is
  false. Both are localised in en/es/en-XA.

## Verification

- `npm run build --workspace web` runs Vite and then `scripts/pwa.mjs`; the script fails if any
  required asset is missing or if precache gzip bytes exceed the 5,120 KiB first-load budget.
  Current build baseline: **111 files · ~2,677.9 KiB gz** (budget 5,120 KiB; includes campaign overlays and strategic pack YAML); full dist
  budgets remain inside shell 295.1/300 KiB gz, WASM 495.4/1536 KiB gz, total 4302.3/5120 KiB gz.
- `npm run e2e:offline --workspace web` (Playwright Chromium, served under `/redline/latest/`):
  loads online, waits for the service worker and checks the versioned cache contains shell, WASM,
  campaign YAML and icons, validates the manifest/icons and precache budget, then goes offline,
  reloads through the offline navigation fallback, verifies the campaign pack loads, plays 7 days
  offline, creates a manual save, advances, reloads offline and restores the save to day 7, and
  asserts zero page/console errors. 17/17 checks.
- `scripts/stage-site.sh` refuses to stage a dist without `sw.js`, `manifest.webmanifest` and
  `pwa-precache.json`; CI and release run the offline e2e after the web build.

### Lighthouse-style PWA checklist (documented)

Lighthouse/DevTools installability criteria are covered by the offline e2e and build checks:

| Criterion | Where enforced |
|---|---|
| HTTPS (or localhost for tests) + web app manifest with name, icons (192/512), start_url, display | manifest + offline e2e check 1 |
| Maskable icon + theme-color + apple/mobile meta | `pwa-icons.mjs`, `manifest.webmanifest`, `index.html` |
| Service worker registered and controlling the page | offline e2e check 1 (`navigator.serviceWorker.controller`) |
| Precache/offline response for start URL | offline e2e check 2 (offline reload + campaign pack) |
| Offline gameplay, save and restore | offline e2e checks 3–4 |
| Budgets (shell/WASM/total + precache) | `scripts/check-budgets.sh`, `scripts/pwa.mjs`, `pwa-precache.json` |

To audit manually: `npm run build --workspace web`, serve `web/dist` over HTTPS or localhost, run
Chrome DevTools Lighthouse (Application → Manifest/Service Workers/Cache Storage) or
`npx lighthouse <url> --only-categories=pwa,performance`. No Lighthouse CLI binary is required in
CI; the Playwright offline flow and budget assertions are the deterministic CI gate.

## Deliberate limits

- First load/reload online once is still required to install the service worker and precache;
  offline updates are not attempted.
- Individual portraits are lazy-cached only after they have been viewed online; the fallback bust
  remains available offline if a portrait was never fetched.
- Push notifications, background sync and server-side accounts are out of scope (static app).
