#!/usr/bin/env node
// Hardware-GPU performance profile and quality-tier harness (issue #18).
//
// Serves the built static bundle under /redline/latest/, launches Chromium/Firefox/WebKit
// headless (so the report records each browser's real WebGL renderer string — Chromium on CI/
// macOS is software SwiftShader while Firefox/WebKit use the host GPU), measures automatic tier
// detection, manual override persistence, visual non-blank checks and interaction frame timings at
// every quality tier × zoom band, and writes a JSON report under bench/reports/.
//
// Usage:
//   node web/test/gpu-profile.mjs [--out FILE] [--browsers chromium,firefox,webkit]
//                                 [--duration 700] [--shots-dir DIR] [--no-fail]
import { createHash } from 'node:crypto';
import { availableParallelism, cpus, platform, arch, release } from 'node:os';
import { createServer } from 'node:http';
import { mkdir, readFile, stat, writeFile } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit } from 'playwright';
import sharp from 'sharp';
import { auditShader } from '../scripts/shader-audit.mjs';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const repoRoot = resolve(webRoot, '..');
const distRoot = join(webRoot, 'dist');
const SUBPATH = '/redline/latest/';
const BROWSERS = { chromium, firefox, webkit };
const QUALITIES = ['auto', 'low', 'medium', 'high', 'ultra'];
const BANDS = [
  { name: 'global', camera: { x: 1024, y: 512, zoom: 1 } },
  { name: 'regional', camera: { x: 1076, y: 208, zoom: 3 } },
  { name: 'operational', camera: { x: 1189, y: 176, zoom: 5.5 } },
  { name: 'close', camera: { x: 1070, y: 223, zoom: 10 } },
];
const EXPECTED = {
  low: { tier: 'softwareLite', uniform: 0 },
  medium: { tier: 'integrated', uniform: 1, resolution: 0.75 },
  high: { tier: 'desktop', uniform: 2 },
  ultra: { tier: 'ultra', uniform: 3, resolution: 2 },
};
const DESKTOP_P95_TARGET_MS = 16.7;
// One-vsync scheduling/jitter allowance around the 60 Hz frame budget (measured p95 includes rAF timer jitter).
const DESKTOP_P95_BUDGET_MS = 18.0;
const LABEL_UPDATE_BUDGET_MS = 4;
const MIME = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm', '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8', '.yaml': 'text/yaml; charset=utf-8',
  '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg',
  '.webp': 'image/webp', '.woff2': 'font/woff2', '.ico': 'image/x-icon',
};

function parseArgs(argv) {
  const now = new Date().toISOString().slice(0, 10);
  const opts = {
    out: join(repoRoot, 'bench', 'reports', 'gpu', `${now}-web-gpu-profile.json`),
    browsers: ['chromium'],
    modes: ['headless'],
    duration: 700,
    shotsDir: join(webRoot, 'test', 'screenshots', 'gpu-profile'),
    fail: true,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const next = () => {
      const v = argv[i + 1];
      if (v === undefined) throw new Error(`missing value for ${arg}`);
      i += 1;
      return v;
    };
    if (arg === '--out') opts.out = resolve(process.cwd(), next());
    else if (arg === '--browsers') opts.browsers = next().split(',').map((s) => s.trim()).filter(Boolean);
    else if (arg === '--duration') opts.duration = Math.max(200, Number(next()) || 700);
    else if (arg === '--shots-dir') opts.shotsDir = resolve(process.cwd(), next());
    else if (arg === '--no-fail') opts.fail = false;
    else if (arg === '--headed') opts.modes = ['headed'];
    else if (arg === '--modes') opts.modes = next().split(',').map((s) => s.trim()).filter(Boolean);
    else if (arg === '--help' || arg === '-h') {
      console.log('Usage: node web/test/gpu-profile.mjs [--out FILE] [--browsers chromium,firefox,webkit] [--duration MS] [--shots-dir DIR] [--no-fail]');
      process.exit(0);
    } else throw new Error(`unknown argument ${arg}`);
  }
  for (const b of opts.browsers) if (!(b in BROWSERS)) throw new Error(`unknown browser ${b}`);
  for (const m of opts.modes) if (m !== 'headless' && m !== 'headed') throw new Error(`unknown mode ${m}`);
  return opts;
}

function startServer() {
  const server = createServer(async (req, res) => {
    try {
      const url = new URL(req.url, 'http://127.0.0.1');
      if (!url.pathname.startsWith(SUBPATH)) { res.writeHead(404).end('not found'); return; }
      let rel = normalize(decodeURIComponent(url.pathname.slice(SUBPATH.length))).replace(/^([/\\])+/, '');
      if (rel === '' || rel === '.' || rel.endsWith('/')) rel = join(rel, 'index.html');
      if (rel.startsWith('.')) rel = 'index.html';
      const file = resolve(distRoot, rel);
      if (!file.startsWith(distRoot)) { res.writeHead(403).end(); return; }
      const info = await stat(file);
      if (info.isDirectory()) { res.writeHead(404).end('not found'); return; }
      const body = await readFile(file);
      res.writeHead(200, { 'content-type': MIME[extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-store' });
      res.end(body);
    } catch { res.writeHead(404, { 'content-type': 'text/plain' }).end('not found'); }
  });
  return new Promise((rp) => server.listen(0, '127.0.0.1', () => rp({ server, url: `http://127.0.0.1:${server.address().port}` })));
}

async function waitReady(page) {
  await page.waitForFunction(() => {
    const hud = document.querySelector('[data-testid="hud"]');
    return hud?.getAttribute('data-status') === 'ready' && window.__redlineMap?.ready === true;
  }, null, { timeout: 45000 });
}
async function dismissLanding(page) {
  try {
    const btn = page.locator('[data-testid="landing-continue"]');
    await btn.waitFor({ state: 'visible', timeout: 5000 });
    await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 12000 });
    await btn.click();
    await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
  } catch { /* already dismissed */ }
}

function frameStats(frames) {
  if (!Array.isArray(frames) || frames.length < 2) return { frames: frames?.length ?? 0, fps: 0, frameMsMean: 0, frameMsP95: 0, frameMsMax: 0 };
  const intervals = [];
  for (let i = 1; i < frames.length; i += 1) {
    const dt = frames[i] - frames[i - 1];
    if (Number.isFinite(dt) && dt >= 0) intervals.push(dt);
  }
  const sorted = [...intervals].sort((a, b) => a - b);
  const elapsed = frames[frames.length - 1] - frames[0];
  const mean = intervals.reduce((a, b) => a + b, 0) / Math.max(1, intervals.length);
  const p95 = sorted[Math.min(sorted.length - 1, Math.max(0, Math.ceil(0.95 * sorted.length) - 1))] ?? 0;
  const r = (n) => Math.round(n * 100) / 100;
  return {
    frames: frames.length,
    fps: elapsed > 0 ? r(((frames.length - 1) * 1000) / elapsed) : 0,
    frameMsMean: r(mean),
    frameMsP95: r(p95),
    frameMsMax: r(sorted[sorted.length - 1] ?? 0),
  };
}

async function readDevice(page) {
  return page.evaluate(() => {
    const c = document.createElement('canvas');
    const gl = c.getContext('webgl2') || c.getContext('webgl');
    let gpu = 'unavailable'; let vendor = '';
    if (gl) {
      const dbg = gl.getExtension('WEBGL_debug_renderer_info');
      gpu = String(dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER));
      vendor = String(dbg ? gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) : gl.getParameter(gl.VENDOR));
      gl.getExtension('WEBGL_lose_context')?.loseContext?.();
    }
    return {
      userAgent: navigator.userAgent,
      platform: navigator.platform,
      hardwareConcurrency: navigator.hardwareConcurrency ?? null,
      deviceMemory: navigator.deviceMemory ?? null,
      devicePixelRatio: window.devicePixelRatio,
      screen: { width: window.screen.width, height: window.screen.height },
      gpu,
      vendor,
    };
  });
}

async function measureBand(page, band, durationMs) {
  const raw = await page.evaluate(async ({ base, duration }) => {
    const hook = window.__redlineMap;
    hook.setCamera(base);
    await new Promise((r) => setTimeout(r, 280));
    const rendersBefore = Number(document.querySelector('[data-testid="map-stage"]')?.getAttribute('data-map-renders') ?? NaN);
    const frames = [];
    await new Promise((resolve) => {
      const t0 = performance.now();
      const step = (now) => {
        frames.push(now);
        const p = Math.min(1, (now - t0) / duration);
        const angle = p * Math.PI * 2;
        hook.setCamera({
          x: base.x + Math.sin(angle) * 28,
          y: base.y + Math.cos(angle) * 12,
          zoom: base.zoom,
        });
        if (now - t0 < duration) requestAnimationFrame(step);
        else resolve();
      };
      requestAnimationFrame(step);
    });
    hook.setCamera(base);
    await new Promise((r) => setTimeout(r, 100));
    const rendersAfter = Number(document.querySelector('[data-testid="map-stage"]')?.getAttribute('data-map-renders') ?? NaN);
    const diag = hook.getDiagnostics();
    const stage = document.querySelector('[data-testid="map-stage"]');
    return {
      frames,
      diagnostics: diag,
      rendersBefore: Number.isFinite(rendersBefore) ? rendersBefore : null,
      rendersAfter: Number.isFinite(rendersAfter) ? rendersAfter : null,
      dataTier: stage?.getAttribute('data-map-tier') ?? null,
      dataUniform: stage?.getAttribute('data-map-uniform') ?? null,
      dataResolution: stage?.getAttribute('data-map-resolution') ?? null,
      dataAuto: stage?.getAttribute('data-map-auto') ?? null,
    };
  }, { base: band.camera, duration: durationMs });
  const stats = frameStats(raw.frames);
  return {
    zoom: band.camera.zoom,
    ...stats,
    diagnostics: raw.diagnostics,
    dataTier: raw.dataTier,
    dataUniform: raw.dataUniform,
    dataResolution: raw.dataResolution,
    dataAuto: raw.dataAuto,
    reactRendersDuringPan: raw.rendersBefore !== null && raw.rendersAfter !== null ? raw.rendersAfter - raw.rendersBefore : null,
    labelUpdateMs: raw.diagnostics?.labelUpdateMs ?? null,
  };
}

async function measureVisual(page, browserName, tier, shotsDir) {
  await page.evaluate(() => {
    window.__redlineMap.setCamera({ x: 1024, y: 512, zoom: 1 });
    window.__redlineMap.setMode('political');
    window.__redlineMap.setAtmosphere('day');
  });
  await page.waitForTimeout(280);
  const stage = page.locator('[data-testid="map-stage"]');
  await stage.waitFor({ state: 'visible', timeout: 10000 });
  const box = await stage.boundingBox();
  if (!box) throw new Error('map-stage has no bounding box');
  const path = join(shotsDir, `${browserName}-${tier}.png`);
  await page.screenshot({
    path,
    clip: { x: Math.max(0, Math.round(box.x)), y: Math.max(0, Math.round(box.y)), width: Math.max(1, Math.round(box.width)), height: Math.max(1, Math.round(box.height)) },
    timeout: 30000,
  });
  const meta = await sharp(path).metadata();
  const stats = await sharp(path).stats();
  const buf = await readFile(path);
  const channelStdev = stats.channels.slice(0, 3).map((c) => Math.round(c.stdev * 100) / 100);
  const lumaStdev = Math.round((channelStdev.reduce((a, b) => a + b, 0) / channelStdev.length) * 100) / 100;
  return {
    path: path.replace(`${repoRoot}/`, ''),
    width: meta.width,
    height: meta.height,
    bytes: buf.length,
    sha256: createHash('sha256').update(buf).digest('hex'),
    lumaStdev,
    nonBlank: (meta.width ?? 0) >= 320 && (meta.height ?? 0) >= 200 && lumaStdev > 2,
  };
}

async function runBrowser(name, engine, url, opts, mode) {
  const headed = mode === 'headed';
  const label = `${name}-${mode}`;
  const launchArgs = name === 'chromium'
    ? ['--disable-background-timer-throttling', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-features=CalculateNativeWinOcclusion']
    : [];
  const browser = await engine.launch({ headless: !headed, args: launchArgs });
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (msg) => { if (msg.type() === 'error') errors.push(msg.text()); });
  const checks = [];
  try {
    await page.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
    await waitReady(page);
    await dismissLanding(page);
    await page.waitForTimeout(500);
    const version = browser.version();
    const device = await readDevice(page);
    const tiers = [];

    for (const tier of QUALITIES) {
      await page.evaluate((q) => window.__redlineMap.setQuality(q), tier);
      await page.waitForTimeout(260);
      const diag = await page.evaluate(() => window.__redlineMap.getDiagnostics());
      const stageAttrs = await page.evaluate(() => {
        const s = document.querySelector('[data-testid="map-stage"]');
        return {
          tier: s?.getAttribute('data-map-tier'), uniform: s?.getAttribute('data-map-uniform'),
          resolution: s?.getAttribute('data-map-resolution'), auto: s?.getAttribute('data-map-auto'),
          quality: s?.getAttribute('data-map-quality'), gpu: s?.getAttribute('data-map-gpu'),
        };
      });
      const visual = await measureVisual(page, label, tier, opts.shotsDir);
      checks.push({ id: `${label}:${tier}:visual-nonblank`, ok: visual.nonBlank, detail: `lumaStdev=${visual.lumaStdev}` });
      checks.push({ id: `${label}:${tier}:tier-info`, ok: !!diag.tier && stageAttrs.tier === diag.tier && stageAttrs.uniform === String(diag.uniform), detail: `${stageAttrs.tier}/${stageAttrs.uniform}` });
      if (EXPECTED[tier]) {
        const exp = EXPECTED[tier];
        checks.push({
          id: `${label}:${tier}:mapping`,
          ok: diag.tier === exp.tier && diag.uniform === exp.uniform && (exp.resolution === undefined || Math.abs(diag.resolution - exp.resolution) < 0.01) && diag.autoDetected === false,
          detail: `${diag.tier}/u${diag.uniform}/dpr${diag.resolution}`,
        });
      } else if (tier === 'auto') {
        const expectedTier = /swiftshader/i.test(device.gpu) ? 'softwareLite' : (diag.tier === 'softwareLite' ? 'softwareLite' : 'desktop');
        checks.push({
          id: `${label}:auto:detected`,
          ok: diag.autoDetected === true && diag.tier === expectedTier,
          detail: `${diag.tier} from ${device.gpu}`,
        });
      }
      const bands = {};
      for (const band of BANDS) {
        bands[band.name] = await measureBand(page, band, opts.duration);
      }
      const maxP95 = Math.max(...Object.values(bands).map((b) => b.frameMsP95));
      const maxLabel = Math.max(...Object.values(bands).map((b) => b.labelUpdateMs ?? 0));
      const maxRenders = Math.max(...Object.values(bands).map((b) => b.reactRendersDuringPan ?? 0));
      if (tier === 'high' || tier === 'auto') {
        checks.push({ id: `${label}:${tier}:camera-no-react-render`, ok: maxRenders <= 0, detail: `renders=${maxRenders}` });
      }
      const desktopHardware = diag.tier === 'desktop' && !/swiftshader/i.test(device.gpu);
      if (desktopHardware && (tier === 'auto' || tier === 'high')) {
        checks.push({ id: `${label}:${tier}:desktop-p95-budget`, ok: maxP95 <= DESKTOP_P95_BUDGET_MS, detail: `${maxP95}ms <= ${DESKTOP_P95_BUDGET_MS}ms` });
        checks.push({ id: `${label}:${tier}:label-update-budget`, ok: maxLabel <= LABEL_UPDATE_BUDGET_MS, detail: `${maxLabel}ms <= ${LABEL_UPDATE_BUDGET_MS}ms` });
      }
      tiers.push({
        requested: tier,
        resolvedTier: diag.tier,
        quality: diag.quality,
        uniform: diag.uniform,
        resolution: Math.round(diag.resolution * 100) / 100,
        autoDetected: diag.autoDetected,
        visual,
        bands,
        maxP95FrameMs: maxP95,
        maxLabelUpdateMs: maxLabel,
        maxReactRendersDuringPan: maxRenders,
      });
      console.log(`  ${label} ${tier.padEnd(6)} -> ${diag.tier.padEnd(12)} u${diag.uniform} dpr${diag.resolution.toFixed(2)} maxP95=${maxP95.toFixed(2)}ms labels=${maxLabel.toFixed(2)}ms renders=${maxRenders} visual=${visual.nonBlank ? 'ok' : 'BLANK'}`);
    }

    // Manual override persistence check (run in the first browser only).
    let persistence = null;
    if (label === `${opts.browsers[0]}-${opts.modes[0]}`) {
      await page.selectOption('[data-testid="map-quality"]', 'medium');
      await page.waitForTimeout(200);
      const storedMedium = await page.evaluate(() => localStorage.getItem('redline.map.quality'));
      const mediumTier = await page.evaluate(() => document.querySelector('[data-testid="map-stage"]')?.getAttribute('data-map-tier'));
      await page.reload({ waitUntil: 'networkidle' });
      await waitReady(page);
      await dismissLanding(page);
      await page.waitForTimeout(400);
      const selectedAfterReload = await page.locator('[data-testid="map-quality"]').inputValue();
      const tierAfterReload = await page.evaluate(() => document.querySelector('[data-testid="map-stage"]')?.getAttribute('data-map-tier'));
      const autoAfterReset = await page.evaluate(() => {
        const sel = document.querySelector('[data-testid="map-quality"]');
        if (sel) {
          sel.value = 'auto';
          sel.dispatchEvent(new Event('change', { bubbles: true }));
        }
        return new Promise((r) => setTimeout(() => r({
          stored: localStorage.getItem('redline.map.quality'),
          tier: document.querySelector('[data-testid="map-stage"]')?.getAttribute('data-map-tier'),
          auto: document.querySelector('[data-testid="map-stage"]')?.getAttribute('data-map-auto'),
        }), 250));
      });
      persistence = { storedMedium, mediumTier, selectedAfterReload, tierAfterReload, autoAfterReset };
      checks.push({ id: `${label}:persist-manual-override`, ok: storedMedium === 'medium' && mediumTier === 'integrated' && selectedAfterReload === 'medium' && tierAfterReload === 'integrated', detail: JSON.stringify(persistence) });
      checks.push({ id: `${label}:persist-auto-reset`, ok: autoAfterReset.stored === 'auto' && autoAfterReset.auto === 'true', detail: JSON.stringify(autoAfterReset) });
    }
    return {
      browser: name, version, mode,
      device,
      detectedTier: tiers.find((t) => t.requested === 'auto')?.resolvedTier ?? null,
      tiers,
      persistence,
      errors,
      checks,
    };
  } finally {
    await context.close();
    await browser.close();
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  await mkdir(opts.shotsDir, { recursive: true });
  try { await stat(join(distRoot, 'index.html')); } catch { throw new Error('web/dist missing; run npm run build --workspace web first'); }
  const shaderAudit = await auditShader();
  const { server, url } = await startServer();
  const results = [];
  try {
    for (const name of opts.browsers) {
      for (const mode of opts.modes) {
        console.log(`\nProfiling ${name} (${mode})…`);
        results.push(await runBrowser(name, BROWSERS[name], url, opts, mode));
      }
    }
  } finally {
    server.close();
  }
  const checks = results.flatMap((r) => r.checks.map((c) => ({ browser: r.browser, ...c })));
  const failed = checks.filter((c) => !c.ok);
  const desktopHardware = results.filter((r) => r.device && !/swiftshader/i.test(r.device.gpu));
  const report = {
    schema: 'redline.gpu-profile/v1',
    capturedOn: new Date().toISOString().slice(0, 10),
    viewport: { width: 1600, height: 1000, deviceScaleFactor: 1 },
    host: {
      platform: platform(), arch: arch(), release: release(),
      cpu: cpus()[0]?.model ?? 'unknown', cpuCount: availableParallelism(),
    },
    budgets: {
      desktopP95TargetMs: DESKTOP_P95_TARGET_MS,
      desktopP95BudgetMs: DESKTOP_P95_BUDGET_MS,
      labelUpdateMs: LABEL_UPDATE_BUDGET_MS,
      reactRendersDuringCameraPan: 0,
      scope: 'hardware desktop GPU browsers at auto/high tiers; software rasteriser reported separately',
    },
    shaderAudit,
    browsers: results,
    summary: {
      browsers: results.map((r) => ({ browser: r.browser, mode: r.mode, version: r.version, gpu: r.device.gpu, detectedTier: r.detectedTier, errors: r.errors.length })),
      hardwareDesktopBrowsers: desktopHardware.map((r) => r.browser),
      checks: checks.length,
      passed: checks.length - failed.length,
      failed: failed.length,
      failures: failed,
    },
  };
  await mkdir(resolve(opts.out, '..'), { recursive: true });
  await writeFile(opts.out, `${JSON.stringify(report, null, 2)}\n`, 'utf8');
  console.log(`\ngpu profile: ${report.summary.passed}/${report.summary.checks} checks passed; wrote ${opts.out}`);
  if (failed.length) {
    for (const f of failed.slice(0, 12)) console.error(`✗ ${f.browser}:${f.id}: ${f.detail}`);
    if (opts.fail) process.exitCode = 1;
  }
}

main().catch((err) => { console.error(err?.stack || String(err)); process.exit(1); });
