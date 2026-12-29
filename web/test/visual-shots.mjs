#!/usr/bin/env node
// Visual verification harness for the REDLINE map overhaul.
//
// Serves the built static bundle (web/dist) under the same /redline/latest/ subpath used by
// app-smoke.mjs, drives the map through window.__redlineMap, captures deterministic
// screenshots at named regions/zoom levels, and records render-performance diagnostics
// during a slow pan/zoom sweep.
//
// Usage:
//   node web/test/visual-shots.mjs [options]
//   node web/test/visual-shots.mjs --help
//
// Options:
//   --base-url URL        Point at an already running server instead of spawning one.
//   --out DIR             Output directory (default: web/test/screenshots/after).
//   --browser NAME        chromium (default) | firefox | webkit.
//   --only A[,B...]       Capture only the named shots (canonical order is preserved).
//   --quality Q           auto | low | medium | high (default) | ultra; passed to setQuality().
//   --reduced-motion      Create the browser context with reducedMotion: 'reduce'.
//   --full / --no-full    Capture the 1600x1000 full-viewport PNG (default: on). The
//                         map-stage crop <name>.map.png is always captured.
//
// Requires `npm run build --workspace web` (web/dist) unless --base-url is given.

import { createServer } from 'node:http';
import { mkdir, readFile, stat, writeFile } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const repoRoot = resolve(webRoot, '..');
const distRoot = join(webRoot, 'dist');
const SUBPATH = '/redline/latest/';

const VIEWPORT = { width: 1600, height: 1000 };
const DEVICE_SCALE_FACTOR = 1;
const READY_TIMEOUT_MS = 45000;
const READY_SETTLE_MS = 600;
const QUALITY_SETTLE_MS = 300;
const SHOT_SETTLE_MS = 900;
const PERF_SETTLE_MS = 200;
const PERF_DURATION_MS = 4000;
const PERF_STEP_MS = 50;
const DEFAULT_QUALITY = 'high';
const DEFAULT_OUT = join(webRoot, 'test', 'screenshots', 'after');

const BROWSERS = { chromium, firefox, webkit };
const QUALITIES = ['auto', 'low', 'medium', 'high', 'ultra'];
const MODES = ['political', 'bloc', 'debtRatio', 'stability', 'terrain'];
const ATMOSPHERES = ['day', 'dusk', 'night'];

// MIME map copied from app-smoke.mjs, extended for map/asset formats (.webp, .woff2, .json,
// .png, .svg, .wasm, .jpg) used by the map overhaul textures and fonts.
const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.ico': 'image/x-icon',
};

// ---------------------------------------------------------------------------
// Named shots (exact names; x/y in map design coords 0..2048 x 0..1024,
// zoom relative to fit: 1 global, 2.2 regional, 5 operational, 10 close).
// ---------------------------------------------------------------------------
const SHOTS = [
  { name: 'global-political', camera: { x: 1024, y: 512, zoom: 1 }, mode: 'political', atmosphere: 'day' },
  { name: 'global-terrain', camera: { x: 1024, y: 512, zoom: 1 }, mode: 'terrain', atmosphere: 'day' },
  { name: 'global-bloc', camera: { x: 1024, y: 512, zoom: 1 }, mode: 'bloc', atmosphere: 'day' },
  { name: 'global-stability-night', camera: { x: 1024, y: 512, zoom: 1 }, mode: 'stability', atmosphere: 'night' },
  { name: 'europe-regional', camera: { x: 1076, y: 208, zoom: 2.3 }, mode: 'political', atmosphere: 'day' },
  { name: 'alps-operational', camera: { x: 1070, y: 223, zoom: 4.6 }, mode: 'political', atmosphere: 'day' },
  { name: 'alps-close', camera: { x: 1070, y: 223, zoom: 10 }, mode: 'terrain', atmosphere: 'day' },
  { name: 'sahara-regional', camera: { x: 1074, y: 384, zoom: 3.2 }, mode: 'political', atmosphere: 'day' },
  { name: 'himalaya-close', camera: { x: 1463, y: 330, zoom: 8.5 }, mode: 'terrain', atmosphere: 'day' },
  { name: 'amazon-close', camera: { x: 680, y: 587, zoom: 8 }, mode: 'terrain', atmosphere: 'day' },
  { name: 'north-america-operational', camera: { x: 528, y: 265, zoom: 4.2 }, mode: 'political', atmosphere: 'day' },
  { name: 'east-asia-regional', camera: { x: 1622, y: 319, zoom: 2.6 }, mode: 'political', atmosphere: 'day' },
  { name: 'baltic-front-operational', camera: { x: 1109, y: 176, zoom: 5.5 }, mode: 'political', atmosphere: 'day' },
  { name: 'baltic-front-close', camera: { x: 1109, y: 176, zoom: 11 }, mode: 'political', atmosphere: 'dusk' },
  { name: 'arctic-close', camera: { x: 1105, y: 110, zoom: 9 }, mode: 'political', atmosphere: 'day' },
];
const SHOT_NAMES = SHOTS.map((s) => s.name);

// Fixed, deterministic sweep across Europe -> Middle East -> Central Asia -> East Asia.
// Each waypoint is [x, y, zoom]; zoom spans 3.5 .. 6.0 as required.
const PERF_SWEEP_PATH = [
  [1076, 208, 3.5], // Europe
  [1180, 300, 6.0], // Black Sea / Anatolia
  [1300, 370, 4.2], // Middle East
  [1420, 320, 5.5], // Central Asia
  [1463, 330, 6.0], // Himalaya / South Asia
  [1600, 300, 4.0], // East Asia
  [1737, 294, 3.5], // Japan / Pacific
];
const PERF_START_CAMERA = { x: PERF_SWEEP_PATH[0][0], y: PERF_SWEEP_PATH[0][1], zoom: PERF_SWEEP_PATH[0][2] };
const PERF_END_CAMERA = { x: 1480, y: 320, zoom: 5 };

const HOOK_FUNCTIONS = ['setCamera', 'getCamera', 'setMode', 'setAtmosphere', 'setQuality', 'getDiagnostics'];
// Core functions without which no shot can be configured/measured reliably.
const REQUIRED_HOOK_FUNCTIONS = ['setCamera', 'getCamera', 'setMode', 'setAtmosphere', 'getDiagnostics'];

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------
function printUsage(stream = process.stdout) {
  stream.write(
    [
      'Usage: node web/test/visual-shots.mjs [options]',
      '',
      'Options:',
      '  --base-url URL       Use an already running server (serves under /redline/latest/).',
      `  --out DIR            Output directory (default: ${DEFAULT_OUT}).`,
      '  --browser NAME       chromium (default) | firefox | webkit.',
      '  --only A[,B...]      Capture only these shots (comma-separated, canonical order).',
      `  --quality Q          auto | low | medium | high (default) | ultra.`,
      '  --reduced-motion     Emulate prefers-reduced-motion: reduce.',
      '  --full / --no-full   Capture 1600x1000 full screenshots (default: on).',
      '                       <name>.map.png map-stage crops are always captured.',
      '  --help, -h           Show this help.',
      '',
      `Shots: ${SHOT_NAMES.join(', ')}`,
      '',
    ].join('\n'),
  );
}

function parseBoolean(flag, raw) {
  const v = String(raw).toLowerCase();
  if (['1', 'true', 'yes', 'on'].includes(v)) return true;
  if (['0', 'false', 'no', 'off'].includes(v)) return false;
  throw new Error(`Invalid boolean for ${flag}: ${raw}`);
}

function parseArgs(argv) {
  const opts = {
    baseUrl: null,
    out: DEFAULT_OUT,
    browser: 'chromium',
    only: null,
    quality: DEFAULT_QUALITY,
    reducedMotion: false,
    full: true,
    help: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    let arg = argv[i];
    let inlineValue = null;
    if (arg.startsWith('--') && arg.includes('=')) {
      const idx = arg.indexOf('=');
      inlineValue = arg.slice(idx + 1);
      arg = arg.slice(0, idx);
    }
    const takeValue = (flag) => {
      if (inlineValue !== null) return inlineValue;
      const next = argv[i + 1];
      if (next === undefined || next.startsWith('--')) throw new Error(`Missing value for ${flag}`);
      i += 1;
      return next;
    };

    switch (arg) {
      case '--help':
      case '-h':
        opts.help = true;
        break;
      case '--base-url': {
        const raw = takeValue(arg);
        let parsed;
        try {
          parsed = new URL(raw);
        } catch {
          throw new Error(`Invalid --base-url: ${raw}`);
        }
        if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
          throw new Error(`--base-url must be http(s): ${raw}`);
        }
        opts.baseUrl = raw;
        break;
      }
      case '--out':
        opts.out = resolve(process.cwd(), takeValue(arg));
        break;
      case '--browser': {
        const value = takeValue(arg).toLowerCase();
        if (!(value in BROWSERS)) {
          throw new Error(`Invalid --browser "${value}" (expected chromium, firefox or webkit)`);
        }
        opts.browser = value;
        break;
      }
      case '--only': {
        const names = takeValue(arg)
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean);
        if (names.length === 0) throw new Error('--only needs at least one shot name');
        opts.only = opts.only ? [...opts.only, ...names] : names;
        break;
      }
      case '--quality': {
        const value = takeValue(arg);
        if (!QUALITIES.includes(value)) {
          throw new Error(`Invalid --quality "${value}" (expected ${QUALITIES.join(', ')})`);
        }
        opts.quality = value;
        break;
      }
      case '--reduced-motion':
        opts.reducedMotion = inlineValue === null ? true : parseBoolean(arg, inlineValue);
        break;
      case '--no-reduced-motion':
        opts.reducedMotion = false;
        break;
      case '--full':
        opts.full = inlineValue === null ? true : parseBoolean(arg, inlineValue);
        break;
      case '--no-full':
        opts.full = false;
        break;
      default:
        throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (opts.only) {
    const unknown = opts.only.filter((name) => !SHOT_NAMES.includes(name));
    if (unknown.length > 0) {
      throw new Error(`Unknown shot name(s) in --only: ${unknown.join(', ')}. Available: ${SHOT_NAMES.join(', ')}`);
    }
    const wanted = new Set(opts.only);
    opts.shots = SHOTS.filter((s) => wanted.has(s.name));
  } else {
    opts.shots = SHOTS;
  }
  return opts;
}

// ---------------------------------------------------------------------------
// Static server (same subpath + fallback logic as app-smoke.mjs)
// ---------------------------------------------------------------------------
function startServer() {
  const server = createServer(async (req, res) => {
    try {
      const url = new URL(req.url, 'http://127.0.0.1');
      if (!url.pathname.startsWith(SUBPATH)) {
        res.writeHead(404, { 'content-type': 'text/plain' }).end('not found outside subpath');
        return;
      }
      let rel = normalize(decodeURIComponent(url.pathname.slice(SUBPATH.length))).replace(/^([/\\])+/, '');
      if (rel === '' || rel === '.' || rel.endsWith('/')) rel = join(rel, 'index.html');
      if (rel.startsWith('.')) rel = 'index.html';
      const file = resolve(distRoot, rel);
      if (!file.startsWith(distRoot)) {
        res.writeHead(403).end();
        return;
      }
      const info = await stat(file);
      if (info.isDirectory()) {
        res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
        return;
      }
      const body = await readFile(file);
      res.writeHead(200, {
        'content-type': MIME[extname(file)] ?? 'application/octet-stream',
        'cache-control': 'no-store',
      });
      res.end(body);
    } catch {
      res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
    }
  });
  return new Promise((resolvePromise, rejectPromise) => {
    server.once('error', rejectPromise);
    server.listen(0, '127.0.0.1', () => {
      server.removeListener('error', rejectPromise);
      resolvePromise({ server, url: `http://127.0.0.1:${server.address().port}` });
    });
  });
}

function appUrlFor(baseUrl) {
  const trimmed = baseUrl.replace(/\/+$/, '');
  // Accept either a server root (append the deploy subpath) or an already-suffixed URL.
  if (trimmed.endsWith('/redline/latest')) return `${trimmed}/`;
  return `${trimmed}${SUBPATH}`;
}

async function ensureDistBuilt() {
  try {
    const info = await stat(join(distRoot, 'index.html'));
    if (!info.isFile()) throw new Error('not a file');
  } catch {
    throw new Error(`web/dist/index.html not found at ${distRoot}. Run "npm run build --workspace web" first, or pass --base-url.`);
  }
}

// ---------------------------------------------------------------------------
// Readiness, hook verification, tooltip hiding
// ---------------------------------------------------------------------------
async function waitForMapReady(page) {
  try {
    await page.waitForFunction(
      () => {
        const hud = document.querySelector('[data-testid="hud"]');
        const hook = window.__redlineMap;
        return (
          !!hud &&
          hud.getAttribute('data-status') === 'ready' &&
          !!hook &&
          hook.ready === true
        );
      },
      null,
      { timeout: READY_TIMEOUT_MS },
    );
  } catch (error) {
    // Collect a precise diagnosis so a missing hook or stuck HUD is obvious.
    const state = await page
      .evaluate(() => {
        const hud = document.querySelector('[data-testid="hud"]');
        const hook = window.__redlineMap;
        return {
          hudFound: !!hud,
          hudStatus: hud ? hud.getAttribute('data-status') : null,
          hookPresent: !!hook,
          hookReady: hook ? hook.ready === true : null,
          hookKeys: hook ? Object.keys(hook) : [],
        };
      })
      .catch((evaluateError) => ({ evaluateError: String(evaluateError) }));
    const detail = JSON.stringify(state);
    throw new Error(
      `Timed out after ${READY_TIMEOUT_MS} ms waiting for [data-testid="hud"][data-status="ready"] ` +
        `and window.__redlineMap.ready === true. State: ${detail}`,
    );
  }
}

async function validateHook(page) {
  const info = await page.evaluate((names) => {
    const hook = window.__redlineMap;
    const types = {};
    for (const name of [...names, 'ready']) {
      types[name] = hook ? typeof hook[name] : 'undefined';
    }
    return {
      present: !!hook,
      ready: hook ? hook.ready : null,
      types,
      keys: hook && typeof hook === 'object' ? Object.keys(hook) : [],
    };
  }, HOOK_FUNCTIONS);

  const missing = HOOK_FUNCTIONS.filter((name) => info.types[name] !== 'function');
  if (info.ready !== true) missing.unshift('ready=true');
  return { ...info, missing };
}

async function readHookState(page) {
  return page.evaluate(() => {
    const hook = window.__redlineMap;
    return {
      camera: typeof hook.getCamera === 'function' ? hook.getCamera() : null,
      diagnostics: typeof hook.getDiagnostics === 'function' ? hook.getDiagnostics() : null,
    };
  });
}

// Inject a stylesheet that suppresses hover/cursor tooltips for clean screenshots, and
// hide any tooltip nodes already in the DOM. Runs once after ready; element hiding is
// repeated before each capture in case the app mounts a new tooltip node later.
async function installTooltipHider(page) {
  await page.evaluate(() => {
    const STYLE_ID = 'visual-shots-hide-tooltips';
    if (!document.getElementById(STYLE_ID)) {
      const style = document.createElement('style');
      style.id = STYLE_ID;
      style.textContent = `
        [role="tooltip"],
        [data-tooltip],
        [data-testid*="tooltip" i],
        [id*="tooltip" i],
        [class*="tooltip" i],
        [class*="cursor-tip" i] {
          display: none !important;
          visibility: hidden !important;
          opacity: 0 !important;
          pointer-events: none !important;
        }
      `;
      document.head.appendChild(style);
    }
  });
}

async function hideCursorTooltips(page) {
  await page
    .evaluate(() => {
      const selector = '[role="tooltip"], [data-tooltip], [data-testid*="tooltip" i], [id*="tooltip" i], [class*="tooltip" i], [class*="cursor-tip" i]';
      for (const el of document.querySelectorAll(selector)) {
        if (el instanceof HTMLElement || el instanceof SVGElement) {
          el.style.setProperty('display', 'none', 'important');
          el.style.setProperty('visibility', 'hidden', 'important');
          el.style.setProperty('opacity', '0', 'important');
        }
      }
      // Keep the viewport pinned to the top-left so map-stage clip coordinates match the viewport.
      window.scrollTo(0, 0);
    })
    .catch(() => {
      // Tooltip hiding is best-effort; never fail a capture over it.
    });
}

// ---------------------------------------------------------------------------
// Screenshot capture
// ---------------------------------------------------------------------------
async function setShotState(page, shot) {
  await page.evaluate(
    ({ camera, mode, atmosphere }) => {
      const hook = window.__redlineMap;
      // Order specified by the harness contract: camera, mode, atmosphere.
      hook.setCamera({ x: camera.x, y: camera.y, zoom: camera.zoom });
      hook.setMode(mode);
      hook.setAtmosphere(atmosphere);
    },
    { camera: shot.camera, mode: shot.mode, atmosphere: shot.atmosphere },
  );
}

async function waitFrames(page, count = 2) {
  await page.evaluate(
    (n) =>
      new Promise((resolvePromise) => {
        let left = n;
        const step = () => {
          left -= 1;
          if (left <= 0) resolvePromise();
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
    count,
  );
}

async function captureMapCrop(page, outDir, name) {
  const stage = page.locator('[data-testid="map-stage"]');
  await stage.waitFor({ state: 'visible', timeout: 10000 });
  const box = await stage.boundingBox();
  if (!box || box.width < 2 || box.height < 2) {
    throw new Error(`[data-testid="map-stage"] has no usable bounding box (${JSON.stringify(box)})`);
  }
  const doc = await page.evaluate(() => ({
    width: Math.max(document.documentElement.scrollWidth, window.innerWidth),
    height: Math.max(document.documentElement.scrollHeight, window.innerHeight),
    scrollX: window.scrollX,
    scrollY: window.scrollY,
  }));
  // scrollTo(0,0) above means the viewport-relative box is also page-relative.
  const x = Math.max(0, Math.round(box.x + doc.scrollX));
  const y = Math.max(0, Math.round(box.y + doc.scrollY));
  const width = Math.min(Math.max(1, Math.round(box.width)), doc.width - x);
  const height = Math.min(Math.max(1, Math.round(box.height)), doc.height - y);
  if (width < 2 || height < 2) {
    throw new Error(`map-stage clip is outside the document: ${JSON.stringify({ x, y, width, height, doc })}`);
  }
  const mapPath = join(outDir, `${name}.map.png`);
  await page.screenshot({ path: mapPath, clip: { x, y, width, height } });
  return { path: mapPath, clip: { x, y, width, height } };
}

async function captureShot(page, outDir, shot, { full }) {
  await setShotState(page, shot);
  await page.waitForTimeout(SHOT_SETTLE_MS);
  await waitFrames(page, 2);
  await hideCursorTooltips(page);

  let fullPath = null;
  if (full) {
    fullPath = join(outDir, `${shot.name}.png`);
    // Viewport screenshot (not fullPage): always 1600x1000 at deviceScaleFactor 1.
    await page.screenshot({ path: fullPath, fullPage: false });
  }
  const mapCrop = await captureMapCrop(page, outDir, shot.name);

  // Read back the camera for logging/diagnostics; hook may clamp values.
  const readback = await page
    .evaluate(() => {
      try {
        return window.__redlineMap.getCamera();
      } catch {
        return null;
      }
    })
    .catch(() => null);

  console.log(
    `✓ ${shot.name}: mode=${shot.mode} atmosphere=${shot.atmosphere} ` +
      `camera=(${shot.camera.x},${shot.camera.y},${shot.camera.zoom}) ` +
      `readback=${readback ? `(${readback.x},${readback.y},${readback.zoom})` : 'n/a'} ` +
      `map=${mapCrop.clip.width}x${mapCrop.clip.height}` +
      `${fullPath ? ' + full' : ''}`,
  );
  return { fullPath, mapPath: mapCrop.path, clip: mapCrop.clip, readback };
}

// ---------------------------------------------------------------------------
// Performance measurement
// ---------------------------------------------------------------------------
function round2(n) {
  return Number.isFinite(n) ? Math.round(n * 100) / 100 : 0;
}

function computeFrameStats(frames) {
  if (!Array.isArray(frames) || frames.length < 2) {
    return {
      frames: Array.isArray(frames) ? frames.length : 0,
      intervals: 0,
      elapsedMs: 0,
      fps: 0,
      frameMsMean: 0,
      frameMsP95: 0,
      frameMsMax: 0,
    };
  }
  const intervals = [];
  for (let i = 1; i < frames.length; i += 1) {
    const dt = frames[i] - frames[i - 1];
    if (Number.isFinite(dt) && dt >= 0) intervals.push(dt);
  }
  if (intervals.length === 0) {
    return { frames: frames.length, intervals: 0, elapsedMs: 0, fps: 0, frameMsMean: 0, frameMsP95: 0, frameMsMax: 0 };
  }
  const sorted = [...intervals].sort((a, b) => a - b);
  const sum = intervals.reduce((acc, v) => acc + v, 0);
  const elapsed = frames[frames.length - 1] - frames[0];
  const mean = sum / intervals.length;
  // Nearest-rank p95 over frame intervals.
  const p95Index = Math.min(sorted.length - 1, Math.max(0, Math.ceil(0.95 * sorted.length) - 1));
  const p95 = sorted[p95Index];
  const max = sorted[sorted.length - 1];
  const fps = elapsed > 0 ? ((frames.length - 1) * 1000) / elapsed : 0;
  return {
    frames: frames.length,
    intervals: intervals.length,
    elapsedMs: round2(elapsed),
    fps: round2(fps),
    frameMsMean: round2(mean),
    frameMsP95: round2(p95),
    frameMsMax: round2(max),
  };
}

// Sample requestAnimationFrame timestamps for durationMs while sweeping the camera along
// PERF_SWEEP_PATH in ~stepMs increments. Returns an object suitable for perf.json.
async function measurePerf(
  page,
  {
    label = 'run',
    afterShot = null,
    durationMs = PERF_DURATION_MS,
    stepMs = PERF_STEP_MS,
    startCamera = PERF_START_CAMERA,
    endCamera = null,
    settleMs = PERF_SETTLE_MS,
  } = {},
) {
  if (startCamera) {
    await page.evaluate((cam) => window.__redlineMap.setCamera(cam), startCamera);
  }
  if (settleMs > 0) await page.waitForTimeout(settleMs);

  const before = await readHookState(page);

  // The rAF sampler and the sweep timer live in the page so frame timestamps are not
  // distorted by Playwright round-trips. The sweep interpolates with smoothstep so the
  // pan/zoom eases through each waypoint instead of jerking at segment boundaries.
  const raw = await page.evaluate(
    async ({ durationMs: dur, stepMs: step, path }) => {
      const hook = window.__redlineMap;
      const frames = [];
      const steps = Math.max(1, Math.round(dur / step));
      const intervalMs = dur / steps;
      let sweepSteps = 0;
      let zoomMin = Infinity;
      let zoomMax = -Infinity;
      let done = false;
      let finishResolve = null;
      let rafId = 0;
      let sweepTimer = null;
      let watchdog = null;

      const finish = (reason) => {
        if (done) return;
        done = true;
        if (sweepTimer !== null) clearInterval(sweepTimer);
        if (watchdog !== null) clearTimeout(watchdog);
        cancelAnimationFrame(rafId);
        finishResolve({
          frames,
          sweepSteps,
          plannedSteps: steps,
          zoomMin: Number.isFinite(zoomMin) ? zoomMin : null,
          zoomMax: Number.isFinite(zoomMax) ? zoomMax : null,
          reason,
        });
      };

      const sample = (ts) => {
        if (done) return;
        frames.push(ts);
        if (frames.length < 2 || ts - frames[0] < dur) {
          rafId = requestAnimationFrame(sample);
        } else {
          finish('complete');
        }
      };

      return await new Promise((resolvePromise) => {
        finishResolve = resolvePromise;
        rafId = requestAnimationFrame(sample);
        sweepTimer = setInterval(() => {
          if (done) return;
          sweepSteps = Math.min(steps, sweepSteps + 1);
          const progress = sweepSteps / steps;
          const segments = path.length - 1;
          const scaled = progress * segments;
          const seg = Math.min(segments - 1, Math.floor(scaled));
          const local = Math.min(1, Math.max(0, scaled - seg));
          const eased = local * local * (3 - 2 * local); // smoothstep
          const a = path[seg];
          const b = path[seg + 1];
          const cam = {
            x: a[0] + (b[0] - a[0]) * eased,
            y: a[1] + (b[1] - a[1]) * eased,
            zoom: a[2] + (b[2] - a[2]) * eased,
          };
          hook.setCamera(cam);
          zoomMin = Math.min(zoomMin, cam.zoom);
          zoomMax = Math.max(zoomMax, cam.zoom);
          if (sweepSteps >= steps) {
            clearInterval(sweepTimer);
            sweepTimer = null;
          }
        }, intervalMs);
        // Safety net if rAF stalls (e.g. page throttled); still returns collected frames.
        watchdog = setTimeout(() => finish('timeout'), dur + 2000);
      });
    },
    { durationMs, stepMs, path: PERF_SWEEP_PATH.map((p) => [...p]) },
  );

  const sweepEnd = await readHookState(page);

  if (endCamera) {
    await page.evaluate((cam) => window.__redlineMap.setCamera(cam), endCamera);
    await page.waitForTimeout(settleMs);
  }
  const after = await readHookState(page);

  const stats = computeFrameStats(raw.frames);
  const run = {
    label,
    afterShot,
    durationMs,
    frames: stats.frames,
    fps: stats.fps,
    frameMsMean: stats.frameMsMean,
    frameMsP95: stats.frameMsP95,
    frameMsMax: stats.frameMsMax,
    elapsedMs: stats.elapsedMs,
    sweepSteps: raw.sweepSteps,
    plannedSteps: raw.plannedSteps,
    zoomMin: raw.zoomMin === null ? null : round2(raw.zoomMin),
    zoomMax: raw.zoomMax === null ? null : round2(raw.zoomMax),
    finishReason: raw.reason,
    cameraBefore: before.camera,
    cameraAfter: after.camera,
    sweepEndCamera: sweepEnd.camera,
    diagnosticsBefore: before.diagnostics,
    diagnosticsAfter: after.diagnostics,
  };
  return run;
}

function fmtDiagFps(diag) {
  if (!diag || typeof diag !== 'object') return 'n/a';
  const v = diag.fps;
  if (typeof v !== 'number' || !Number.isFinite(v)) return 'n/a';
  return v.toFixed(1);
}

function fmtZoom(cam, diag) {
  const z = diag && typeof diag.zoom === 'number' ? diag.zoom : cam && typeof cam.zoom === 'number' ? cam.zoom : null;
  return z === null ? 'n/a' : String(round2(z));
}

function printPerfTable(perf) {
  const runs = perf.runs;
  const headers = ['run', 'frames', 'fps', 'mean ms', 'p95 ms', 'max ms', 'diag fps before→after', 'zoom after'];
  const rows = runs.map((r) => [
    r.label,
    String(r.frames),
    Number(r.fps).toFixed(1),
    Number(r.frameMsMean).toFixed(2),
    Number(r.frameMsP95).toFixed(2),
    Number(r.frameMsMax).toFixed(2),
    `${fmtDiagFps(r.diagnosticsBefore)}→${fmtDiagFps(r.diagnosticsAfter)}`,
    fmtZoom(r.cameraAfter, r.diagnosticsAfter),
  ]);
  const widths = headers.map((h, i) => Math.max(h.length, ...rows.map((row) => row[i].length)));
  const fmtRow = (cols) => cols.map((c, i) => c.padEnd(widths[i])).join('  ');
  console.log(
    `\nPerformance (${perf.browser}, quality=${perf.quality}, ${PERF_DURATION_MS} ms sweep, zoom 3.5–6.0):`,
  );
  console.log(`  ${fmtRow(headers)}`);
  console.log(`  ${widths.map((w) => '-'.repeat(w)).join('  ')}`);
  for (const row of rows) console.log(`  ${fmtRow(row)}`);
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------
async function main() {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`✗ ${error.message}`);
    printUsage(process.stderr);
    return 2;
  }
  if (opts.help) {
    printUsage(process.stdout);
    return 0;
  }

  const pageErrors = [];
  const consoleErrors = [];
  let serverHandle = null;
  let browser = null;
  let context = null;
  let fatalError = null;
  const perfRuns = [];

  try {
    await mkdir(opts.out, { recursive: true });

    let baseUrl;
    if (opts.baseUrl) {
      baseUrl = opts.baseUrl;
    } else {
      await ensureDistBuilt();
      serverHandle = await startServer();
      baseUrl = serverHandle.url;
    }
    const appUrl = appUrlFor(baseUrl);
    console.log(`Visual shots → ${opts.out}`);
    console.log(`Target: ${appUrl} (${opts.baseUrl ? 'external server' : 'bundled static server'})`);
    console.log(`Browser: ${opts.browser}, quality: ${opts.quality}, reducedMotion: ${opts.reducedMotion ? 'reduce' : 'no-preference'}`);

    browser = await BROWSERS[opts.browser].launch({ headless: true });
    context = await browser.newContext({
      viewport: { width: VIEWPORT.width, height: VIEWPORT.height },
      deviceScaleFactor: DEVICE_SCALE_FACTOR,
      reducedMotion: opts.reducedMotion ? 'reduce' : 'no-preference',
    });
    const page = await context.newPage();
    page.on('pageerror', (error) => {
      pageErrors.push(String((error && error.stack) || error));
    });
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });

    const response = await page.goto(appUrl, { waitUntil: 'load', timeout: 60000 });
    if (response && !response.ok()) {
      throw new Error(`Navigation to ${appUrl} returned HTTP ${response.status()}`);
    }

    // Wait for both the HUD ready flag and the map control hook, then let layout/fonts settle.
    await waitForMapReady(page);
    // Landing screen: Continue resumes the session so captures show the map workspace.
    try {
      await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 8000 });
      await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 8000 });
      await page.click('[data-testid="landing-continue"]');
      await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
    } catch { /* already dismissed */ }
    await page.waitForTimeout(READY_SETTLE_MS);
    await installTooltipHider(page);
    await page.mouse.move(1, 1).catch(() => {});

    // Verify hook surface and report anything missing.
    const hookInfo = await validateHook(page);
    console.log(`Hook keys: ${hookInfo.keys.length ? hookInfo.keys.join(', ') : '(none)'}`);
    if (hookInfo.missing.length > 0) {
      console.warn(`! window.__redlineMap missing: ${hookInfo.missing.join(', ')}`);
    } else {
      console.log(`✓ window.__redlineMap exposes ${HOOK_FUNCTIONS.join(', ')}`);
    }
    const missingRequired = REQUIRED_HOOK_FUNCTIONS.filter((name) => hookInfo.types[name] !== 'function');
    if (missingRequired.length > 0) {
      throw new Error(
        `window.__redlineMap is missing required function(s): ${missingRequired.join(', ')} ` +
          `(found keys: ${hookInfo.keys.join(', ') || 'none'})`,
      );
    }

    // Apply quality through the hook; setQuality is treated as optional with a loud warning.
    if (hookInfo.types.setQuality === 'function') {
      await page.evaluate((q) => window.__redlineMap.setQuality(q), opts.quality);
      await page.waitForTimeout(QUALITY_SETTLE_MS);
    } else {
      console.warn(`! window.__redlineMap.setQuality missing; skipping --quality=${opts.quality}`);
    }

    // Decide when the "start" perf run fires: after the first captured global shot,
    // or after the first captured shot if no global shot is selected.
    const selectedShots = opts.shots;
    const firstGlobal = selectedShots.find((s) => s.name.startsWith('global-'));
    const perfStartTrigger = (firstGlobal ?? selectedShots[0]).name;
    let perfStartDone = false;

    for (const shot of selectedShots) {
      await captureShot(page, opts.out, shot, { full: opts.full });

      if (!perfStartDone && shot.name === perfStartTrigger) {
        perfStartDone = true;
        console.log(`\nMeasuring performance (start, after ${shot.name})…`);
        const run = await measurePerf(page, {
          label: 'start',
          afterShot: shot.name,
          durationMs: PERF_DURATION_MS,
          startCamera: PERF_START_CAMERA,
          endCamera: null,
        });
        perfRuns.push(run);
        console.log(
          `  start: ${run.frames} frames, ${run.fps.toFixed(1)} fps, mean ${run.frameMsMean.toFixed(2)} ms, ` +
            `p95 ${run.frameMsP95.toFixed(2)} ms, max ${run.frameMsMax.toFixed(2)} ms`,
        );
      }
    }

    // Second perf run at the end, anchored at zoom 5 and restored to zoom 5 afterwards.
    console.log('\nMeasuring performance (end, zoom 5)…');
    const endRun = await measurePerf(page, {
      label: 'end',
      afterShot: selectedShots.length ? selectedShots[selectedShots.length - 1].name : null,
      durationMs: PERF_DURATION_MS,
      startCamera: PERF_END_CAMERA,
      endCamera: PERF_END_CAMERA,
    });
    perfRuns.push(endRun);
    console.log(
      `  end: ${endRun.frames} frames, ${endRun.fps.toFixed(1)} fps, mean ${endRun.frameMsMean.toFixed(2)} ms, ` +
        `p95 ${endRun.frameMsP95.toFixed(2)} ms, max ${endRun.frameMsMax.toFixed(2)} ms`,
    );

    const perfReport = {
      schema: 'redline.visual-shots.perf/v1',
      browser: opts.browser,
      quality: opts.quality,
      reducedMotion: opts.reducedMotion ? 'reduce' : 'no-preference',
      viewport: { ...VIEWPORT, deviceScaleFactor: DEVICE_SCALE_FACTOR },
      sweep: {
        durationMs: PERF_DURATION_MS,
        stepMs: PERF_STEP_MS,
        zoomRange: [3.5, 6],
        path: PERF_SWEEP_PATH,
      },
      runs: perfRuns,
    };
    const perfPath = join(opts.out, 'perf.json');
    await writeFile(perfPath, `${JSON.stringify(perfReport, null, 2)}\n`, 'utf8');
    printPerfTable(perfReport);

    console.log(`\nCaptured ${selectedShots.length} shot(s) → ${selectedShots.length * (opts.full ? 2 : 1)} PNG file(s).`);
    console.log(`Wrote ${perfPath}`);
  } catch (error) {
    fatalError = error;
    console.error(`\n✗ visual-shots failed: ${String((error && error.stack) || error)}`);
  } finally {
    if (context) await context.close().catch(() => {});
    if (browser) await browser.close().catch(() => {});
    if (serverHandle) {
      await new Promise((resolveClose) => serverHandle.server.close(() => resolveClose()));
    }
  }

  // Always report collected page/console errors at the end.
  console.log('\n--- Diagnostics summary ---');
  if (consoleErrors.length === 0) {
    console.log('Console errors: none');
  } else {
    console.log(`Console errors (${consoleErrors.length}):`);
    for (const text of consoleErrors) console.log(`  - ${text}`);
  }
  if (pageErrors.length === 0) {
    console.log('Page errors: none');
  } else {
    console.log(`Page errors (${pageErrors.length}):`);
    for (const text of pageErrors) console.log(`  - ${text}`);
  }

  if (fatalError) return 1;
  if (pageErrors.length > 0) {
    console.error(`\n✗ ${pageErrors.length} page error(s) occurred during the run.`);
    return 1;
  }
  return 0;
}

process.exitCode = await main();
