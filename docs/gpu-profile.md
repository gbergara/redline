# GPU performance profile and map quality tiers (issue #18)

The map renderer exposes explicit quality tiers, auto-detects a tier from the WebGL renderer and
device hints, persists the player's selection (`localStorage: redline.map.quality`) and allows a
manual override in the map toolbar (`Auto`, `Low`, `Medium`, `High`, `Ultra`).

## Tiers

| Tier | Selection | Resolution (dpr) | Shader uniform | Notes |
|---|---|---|---|---|
| `softwareLite` | auto-detect on SwiftShader / llvmpipe / softpipe / software WebGL | **0.34** (auto) | **0** | early-return fast path; on-demand frame scheduler in auto mode |
| `integrated` | auto-detect on low-end integrated GPUs (Intel HD/UHD/Iris, Mali, Adreno, PowerVR, ≤4 GB deviceMemory or ≤2 cores) | **0.75** | **1** | full shader, AA + 2-step shadow |
| `desktop` | auto-detect on desktop / Apple Silicon GPUs | `min(devicePixelRatio, 2)` | **2** | full shader, AA + 4-step shadow + macro relief |
| `ultra` | manual override only | **2** | **3** | full shader, AA + 6-step shadow + macro relief |

Manual `Low` is the legacy explicit fast path at CSS resolution (dpr 1, uniform 0); `Medium` maps
to the integrated tier (0.75/1); `High` maps to desktop (uniform 2); `Ultra` maps to 2 dpr /
uniform 3. `?gfx=1` disables software-lite auto detection (force desktop) for debugging.

The diagnostics panel and `window.__redlineMap.getDiagnostics()` expose `tier`, `uniform`,
`autoDetected`, `gpu`, `resolution`, `labelUpdateMs`, and `data-map-tier` /
`data-map-uniform` / `data-map-resolution` / `data-map-auto` / `data-map-renders` attributes on the
map stage for harnesses and visual checks. Camera movement updates readouts by refs/DOM (no
React state per frame); a camera pan sweep records zero `MapView` re-renders.

## Profile harness and report

```sh
npm run build --workspace web
npm run e2e:gpu --workspace web          # headless software baseline
npm run e2e:gpu:hardware --workspace web # headed Chromium on the host GPU
# or: node web/test/gpu-profile.mjs --browsers chromium --modes headless --out FILE
npm run shader:audit --workspace web     # JSON shader uniform/sampler inventory
```

`web/test/gpu-profile.mjs` measures every tier × zoom band (global, regional, operational, close)
with a pan sweep, captures a non-blank visual check screenshot per tier, verifies auto detection
and manual override persistence/reload, and writes a report to `bench/reports/`.

Recorded hardware report: **`bench/reports/gpu/2026-12-29-web-gpu-profile.json`** — headless
Chromium (SwiftShader software baseline) and headed Chromium on Apple M1 (ANGLE Metal hardware),
viewport 1600×1000 dpr 1. Results: **42/42 checks passed**. On the M1 hardware run, desktop
auto/high tiers measured p95 **17.6–17.7 ms** (60 Hz vsync + scheduling jitter; target 16.7 ms
with an 18.0 ms jitter allowance), label updates **≤ 1.1 ms**, zero React camera re-renders;
software SwiftShader auto selected `softwareLite` (dpr 0.34, uniform 0) with p95 **250.1 ms**
versus **1300.0 ms** high and **1533.2 ms** ultra (~5–6× faster).
Ultra (dpr 2, 6 shadow steps) measured 33.3 ms p95 on the M1 hardware run and is manual-only.

Budgets in the harness: desktop p95 target **16.7 ms** with an **18.0 ms** one-vsync jitter
allowance on vsync-locked headless/headed browsers, label update **≤ 4 ms**, and **0** React
renders during a pure camera pan. Software rasterisers are reported separately and are not held
to the desktop GPU budget.

## Shader-uniform cost audit

`npm run shader:audit --workspace web` reads `web/src/map/shader.ts` and reports 23 uniforms (14
scalars + 9 samplers), 29 texture-call sites, 15 `elevPx` sites, 6 `idPx` sites and quality gates:
software uniform 0 early-return fast path; uniform ≥0.5 AA + 2-step shadow; uniform ≥1.5 macro
relief + 4-step shadow; uniform ≥2.5 six-step shadow. Changing the shader should be accompanied
by a fresh `e2e:gpu` report so uniform/texture costs and tier timings stay visible in review.

## Limits

The hardware measurement was captured on one Apple M1 machine in headed Chromium (ANGLE Metal);
integrated-laptop and mobile GPUs follow the same tiers by auto-detection/override but need a
run of `e2e:gpu` on those devices to populate platform-specific numbers. Headless SwiftShader is
useful as a relative regression baseline, not an absolute hardware performance claim.
