#!/usr/bin/env node
// PWA offline acceptance test (issue #16): first online load installs the versioned service
// worker and precaches the app shell + wasm + editable campaign pack + icons; then the browser
// goes offline, reloads through the service worker, plays 7 days, saves and restores a manual
// save. Served under /redline/latest/ exactly like GitHub Pages.
import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const SUBPATH = '/redline/latest/';

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
  '.manifest': 'application/manifest+json; charset=utf-8',
  '.yaml': 'text/yaml; charset=utf-8',
  '.yml': 'text/yaml; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webp': 'image/webp',
  '.woff2': 'font/woff2',
  '.ico': 'image/x-icon',
};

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
  return new Promise((resolvePromise) => {
    server.listen(0, '127.0.0.1', () => {
      resolvePromise({ server, url: `http://127.0.0.1:${server.address().port}` });
    });
  });
}

const results = [];
function check(cond, msg) {
  results.push({ ok: !!cond, msg });
  console.log(`${cond ? '✓' : '✗'} ${msg}`);
}
const tickOf = (page) => page.evaluate(() => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick') ?? -1));
async function waitReady(page) {
  await page.waitForFunction(() => {
    const hud = document.querySelector('[data-testid="hud"]');
    return hud?.getAttribute('data-status') === 'ready' && window.__redlineMap?.ready === true;
  }, null, { timeout: 40000 });
}
async function waitTick(page, want, timeout = 20000) {
  await page.waitForFunction((t) => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick')) === t, want, { timeout });
}
async function dismissLanding(page) {
  if ((await page.locator('[data-testid="landing"]').count()) === 0) return;
  await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 15000 });
  await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 15000 });
  await page.click('[data-testid="landing-continue"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
}

let browser;
let server;
let failed = 0;
try {
  const started = await startServer();
  server = started.server;
  const url = started.url;
  browser = await chromium.launch({ headless: true });
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (msg) => { if (msg.type() === 'error') errors.push(msg.text()); });

  // 1 · Online load installs the service worker and precaches shell + wasm + campaign + icons.
  await page.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await waitReady(page);
  await dismissLanding(page);
  await waitTick(page, 0);
  await page.evaluate(() => navigator.serviceWorker.ready);
  if (!(await page.evaluate(() => !!navigator.serviceWorker.controller))) {
    await page.reload({ waitUntil: 'networkidle' });
    await waitReady(page);
    await dismissLanding(page);
    await waitTick(page, 0);
    await page.evaluate(() => navigator.serviceWorker.ready);
  }
  await page.waitForFunction(
    () => document.querySelector('[data-testid="map-stage"]')?.getAttribute('data-map-engine') !== 'loading',
    null,
    { timeout: 15000 },
  ).catch(() => {});
  await page.waitForTimeout(600);
  // Exercise the runtime stale-while-revalidate cache with one lazy portrait (portraits are not
  // precached) so the versioned runtime cache exists deterministically before going offline.
  await page.evaluate(async () => {
    const r = await fetch(new URL('portraits/USA-leader-192.webp', document.baseURI));
    await r.arrayBuffer();
  });
  await page.waitForTimeout(150);

  const pwa = await page.evaluate(async () => {
    const keys = await caches.keys();
    const precacheName = keys.find((k) => k.startsWith('redline-precache-'));
    const runtimeName = keys.find((k) => k.startsWith('redline-runtime-'));
    const cache = precacheName ? await caches.open(precacheName) : null;
    const requests = cache ? await cache.keys() : [];
    const urls = requests.map((r) => r.url);
    const manifestHref = document.querySelector('link[rel="manifest"]')?.getAttribute('href');
    return {
      keys,
      precacheName,
      runtimeName,
      count: requests.length,
      hasIndex: urls.some((u) => u.endsWith('/index.html')),
      hasCampaign: urls.some((u) => u.endsWith('/campaign/manifest.yaml')),
      hasPaths: urls.some((u) => u.endsWith('/campaign/paths/paths.yaml')),
      hasWasm: urls.some((u) => u.endsWith('.wasm')),
      hasIcon: urls.some((u) => u.endsWith('/icons/icon-192.png')),
      controlled: !!navigator.serviceWorker.controller,
      manifestHref,
    };
  });
  check(pwa.controlled, '1 · service worker controls the page after the online load');
  check(!!pwa.precacheName && pwa.keys.some((k) => k === pwa.runtimeName), `1 · versioned precache and runtime caches exist (${pwa.keys.join(', ')})`);
  check(pwa.count >= 50 && pwa.hasIndex && pwa.hasWasm, `1 · precache contains shell, wasm and lazy chunks (${pwa.count} files)`);
  check(pwa.hasCampaign && pwa.hasPaths, '1 · editable campaign pack YAML is precached with the shell');
  check(pwa.hasIcon && (pwa.manifestHref ?? '').includes('manifest.webmanifest'), '1 · PWA manifest link and brand-mark icons are installed');

  const manifest = await page.evaluate(async () => {
    const r = await fetch('./manifest.webmanifest');
    const j = await r.json();
    return { ok: r.ok, name: j.name, display: j.display, icons: j.icons ?? [], start: j.start_url, scope: j.scope };
  });
  check(manifest.ok && manifest.name === 'Redline' && manifest.display === 'standalone' && manifest.icons.length === 3, '1 · web app manifest is installable with 192/512/maskable icons');
  check(manifest.start === './' && manifest.scope === './', '1 · manifest start_url/scope stay subpath-relative');

  const precache = await page.evaluate(async () => (await fetch('./pwa-precache.json')).json());
  check(precache.gzipBytes <= precache.firstLoadBudgetBytes && precache.fileCount === pwa.count,
    `1 · precache budget respects first-load limit (${(precache.gzipBytes / 1024).toFixed(1)} / ${(precache.firstLoadBudgetBytes / 1024).toFixed(0)} KiB gz, ${precache.fileCount} files)`);

  // 2 · Go offline, reload through the offline navigation fallback, verify campaign pack loads.
  await context.setOffline(true);
  await page.waitForSelector('[data-testid="offline-badge"]', { timeout: 5000 });
  check(/offline|sin conexión/i.test(await page.locator('[data-testid="offline-badge"]').innerText()), '2 · offline badge appears when the browser goes offline');
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitReady(page);
  await dismissLanding(page);
  await waitTick(page, 0);
  const offlineSnap0 = await page.evaluate(() => window.__redlineCampaign?.snapshot?.());
  check(offlineSnap0?.loaded === true && !!offlineSnap0?.countries?.USA, '2 · offline reload restores the campaign pack and systems from cache');
  check(/offline|sin conexión/i.test(await page.locator('[data-testid="offline-badge"]').innerText()), '2 · offline badge remains visible after the offline reload');

  // 3 · Play 7 days offline.
  for (let i = 0; i < 7; i += 1) {
    const t = await tickOf(page);
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, t + 1);
  }
  check((await tickOf(page)) === 7, '3 · seven campaign days advance while offline');
  const offlineDate = await page.textContent('[data-testid="hud-date"]');
  check((offlineDate ?? '').includes('2000'), `3 · offline date advances from the 2000 campaign start (${offlineDate})`);
  const offlineSnap7 = await page.evaluate(() => window.__redlineCampaign?.snapshot?.());
  check(offlineSnap7?.tick === 7 && !!offlineSnap7?.countries?.USA?.budgetCents, '3 · campaign projection advances offline through the worker');

  // 4 · Save offline, diverge, reload offline and restore the manual save.
  await page.fill('[data-testid="save-name"]', 'Offline run');
  await page.click('[data-testid="save-now"]');
  await page.waitForSelector('[data-testid="save-row"][data-kind="manual"]', { timeout: 10000 });
  await page.waitForFunction(() => document.querySelector('[data-testid="save-message"]')?.textContent?.includes('Saved at day'), null, { timeout: 5000 });
  const t = await tickOf(page);
  await page.click('[data-testid="advance-day"]');
  await waitTick(page, t + 1);
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitReady(page);
  await dismissLanding(page);
  await page.waitForSelector('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]', { timeout: 15000 });
  await page.click('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]');
  await waitTick(page, 7);
  await page.waitForFunction(() => document.querySelector('[data-testid="save-message"]')?.textContent?.includes('Loaded save at day'), null, { timeout: 5000 });
  check((await tickOf(page)) === 7, '4 · manual save created offline restores to day 7 after an offline reload');
  check(await page.locator('[data-testid="save-row"][data-kind="manual"]').count() === 1, '4 · IndexedDB save metadata survives offline reloads');
  check(errors.length === 0, `4 · no page errors or console errors during the offline flow (${errors.length})`);
  if (errors.length) console.log(errors.slice(0, 8).join('\n'));
  await context.close();
} catch (err) {
  console.error('✗ offline e2e aborted:', err instanceof Error ? err.message : String(err));
  failed = 1;
} finally {
  if (browser) await browser.close();
  if (server) server.close();
}
const passed = results.filter((r) => r.ok).length;
console.log(`\noffline e2e: ${passed}/${results.length} checks passed`);
if (failed || passed !== results.length) process.exit(1);
