#!/usr/bin/env node
// Map navigation acceptance (Chromium): wheel zoom at cursor, drag pan, middle-button pan in every
// tool, keyboard WASD/arrow pan + +/- zoom + Home reset with input guard, wheel/drag over country
// label hit-targets, and the fullscreen map workspace on a small 1366×768 viewport.
//
// Usage: npm run e2e:map --workspace web   (after npm run build --workspace web)

import { createServer } from 'node:http';
import { readFile, stat, mkdir } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const shotDir = join(webRoot, 'test', 'screenshots', 'map');
const SUBPATH = '/redline/latest/';
const MIME = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8', '.wasm': 'application/wasm', '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon', '.webp': 'image/webp',
  '.woff2': 'font/woff2', '.jpg': 'image/jpeg', '.yaml': 'text/yaml; charset=utf-8',
};
function startServer() {
  const server = createServer(async (req, res) => {
    try {
      const url = new URL(req.url, 'http://127.0.0.1');
      if (!url.pathname.startsWith(SUBPATH)) { res.writeHead(404).end('not found'); return; }
      let rel = normalize(decodeURIComponent(url.pathname.slice(SUBPATH.length))).replace(/^([/\\])+/, '');
      if (rel === '' || rel === '.' || rel.endsWith('/')) rel = join(rel, 'index.html');
      const file = resolve(distRoot, rel);
      if (!file.startsWith(distRoot)) { res.writeHead(403).end(); return; }
      const info = await stat(file);
      if (info.isDirectory()) { res.writeHead(404).end(); return; }
      res.writeHead(200, { 'content-type': MIME[extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-store' });
      res.end(await readFile(file));
    } catch { res.writeHead(404).end('not found'); }
  });
  return new Promise((rp) => server.listen(0, '127.0.0.1', () => rp({ server, url: `http://127.0.0.1:${server.address().port}` })));
}
const results = [];
function check(cond, msg) { results.push({ ok: !!cond, msg }); console.log(`${cond ? '✓' : '✗'} ${msg}`); }
const cam = (page) => page.evaluate(() => window.__redlineMap.getCamera());
const near = (a, b, eps = 1) => Math.abs(a - b) <= eps;
async function waitCam(page, predicate, arg, timeout = 4000) {
  try {
    await page.waitForFunction(({ src, value }) => {
      const c = window.__redlineMap?.getCamera?.();
      if (!c) return false;
      // eslint-disable-next-line no-new-func
      return !!new Function('c', 'v', `return (${src})(c, v);`)(c, value);
    }, { src: predicate.toString(), value: arg }, { timeout });
    return true;
  } catch { return false; }
}

const { server, url } = await startServer();
const browser = await chromium.launch({ headless: true });
let failed = 0;
try {
  const context = await browser.newContext({ viewport: { width: 1366, height: 768 } });
  const page = await context.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error') pageErrors.push(m.text()); });
  await page.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => {
    const hud = document.querySelector('[data-testid="hud"]');
    return hud?.getAttribute('data-status') === 'ready' && window.__redlineMap?.ready === true;
  }, null, { timeout: 40000 });
  await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 20000 });
  await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 20000 });
  await page.click('[data-testid="landing-continue"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
  await page.waitForTimeout(400);
  let stage = await page.locator('[data-testid="map-stage"]').boundingBox();
  const cx = stage.x + stage.width / 2;
  const cy = stage.y + stage.height / 2;

  // 1 · Mouse wheel zooms at the cursor (and zooms back out).
  const c0 = await cam(page);
  await page.mouse.move(cx, cy);
  await page.mouse.wheel(0, -480);
  const zoomedIn = await waitCam(page, (c, v) => c.zoom > v + 0.2, c0.zoom);
  const c1 = await cam(page);
  check(zoomedIn && c1.zoom > c0.zoom, `1 · mouse wheel zooms in at the cursor (${c0.zoom.toFixed(2)} → ${c1.zoom.toFixed(2)})`);
  await page.mouse.wheel(0, 360);
  const zoomedOut = await waitCam(page, (c, v) => c.zoom < v - 0.1, c1.zoom);
  check(zoomedOut, '1 · mouse wheel zooms back out');

  // 2 · Left-button drag pans the map with the cursor (panning needs a zoomed-in map frame).
  await page.click('[data-testid="map-reset"]');
  await page.click('[data-testid="map-zoom-in"]');
  await page.click('[data-testid="map-zoom-in"]');
  await waitCam(page, (c) => c.zoom > 1.6);
  const beforeDrag = await cam(page);
  await page.mouse.move(cx + 120, cy + 80);
  await page.mouse.down();
  await page.mouse.move(cx - 160, cy - 40, { steps: 14 });
  await page.mouse.up();
  const panned = await waitCam(page, (c, v) => Math.abs(c.x - v.x) > 40 || Math.abs(c.y - v.y) > 20, beforeDrag);
  check(panned, '2 · left-button drag pans the map with the cursor');

  // 3 · Middle-button drag pans even in the Box tool.
  await page.click('[data-testid="map-tool-select"]');
  await page.click('[data-testid="map-reset"]');
  await page.click('[data-testid="map-zoom-in"]');
  await page.click('[data-testid="map-zoom-in"]');
  await waitCam(page, (c) => c.zoom > 1.6);
  const beforeMiddle = await cam(page);
  await page.mouse.move(cx - 100, cy + 60);
  await page.mouse.down({ button: 'middle' });
  await page.mouse.move(cx + 140, cy - 50, { steps: 12 });
  await page.mouse.up({ button: 'middle' });
  const middlePanned = await waitCam(page, (c, v) => Math.abs(c.x - v.x) > 30 || Math.abs(c.y - v.y) > 20, beforeMiddle);
  check(middlePanned, '3 · middle-button drag pans the map in any tool mode');
  await page.click('[data-testid="map-tool-default"]');

  // 4 · Keyboard WASD / arrows pan; +/- zoom; Home resets; typing in a field is ignored.
  await page.click('[data-testid="map-reset"]');
  await page.click('[data-testid="map-zoom-in"]');
  await page.click('[data-testid="map-zoom-in"]');
  await waitCam(page, (c) => Math.abs(c.x - 1024) <= 2 && Math.abs(c.y - 512) <= 2 && c.zoom > 1.6);
  const beforeKeys = await cam(page);
  await page.keyboard.press('d');
  const keyRight = await waitCam(page, (c, v) => c.x > v.x + 30, beforeKeys);
  check(keyRight, '4 · D key pans the map east');
  await page.keyboard.press('ArrowUp');
  const keyUp = await waitCam(page, (c, v) => c.y < v - 15, beforeKeys.y);
  check(keyUp, '4 · arrow key pans the map north');
  const beforePlus = await cam(page);
  await page.keyboard.press('+');
  const keyZoom = await waitCam(page, (c, v) => c.zoom > v.zoom + 0.1, beforePlus);
  check(keyZoom, '4 · + key zooms the map in');
  const beforeGuard = await cam(page);
  await page.focus('[data-testid="ui-scale"]');
  await page.keyboard.press('w');
  await page.waitForTimeout(200);
  const afterGuard = await cam(page);
  check(near(afterGuard.y, beforeGuard.y, 1) && near(afterGuard.x, beforeGuard.x, 1), '4 · map keys are ignored while a form control has focus');

  // 5 · Wheel zoom and drag-pan over a country label hit-target, without accidental selection.
  await page.click('[data-testid="map-reset"]');
  await waitCam(page, (c) => Math.abs(c.x - 1024) <= 2 && Math.abs(c.y - 512) <= 2 && Math.abs(c.zoom - 1) <= 0.02);
  await page.waitForTimeout(500);
  const hit = page.locator('[data-testid="map-region-BRA"]');
  const hitBox = await hit.boundingBox();
  check(!!hitBox, '5 · country label hit-target is present');
  if (hitBox) {
    const selectedBefore = await page.locator('[data-testid="hud-country"]').innerText();
    const hx = hitBox.x + hitBox.width / 2;
    const hy = hitBox.y + hitBox.height / 2;
    const beforeHitWheel = await cam(page);
    await page.mouse.move(hx, hy);
    await page.mouse.wheel(0, -360);
    const hitWheel = await waitCam(page, (c, v) => c.zoom > v.zoom + 0.15, beforeHitWheel);
    check(hitWheel, '5 · mouse wheel over a country label still zooms the map');
    await page.waitForTimeout(500);
    const hitBox2 = await hit.boundingBox();
    const beforeHitDrag = await cam(page);
    const hx2 = (hitBox2 ?? hitBox).x + 19;
    const hy2 = (hitBox2 ?? hitBox).y + 19;
    await page.mouse.move(hx2, hy2);
    await page.mouse.down();
    await page.mouse.move(hx2 - 130, hy2 + 80, { steps: 12 });
    await page.mouse.up();
    const hitDrag = await waitCam(page, (c, v) => Math.abs(c.x - v.x) > 25 || Math.abs(c.y - v.y) > 15, beforeHitDrag);
    await page.waitForTimeout(350);
    const selectedAfter = await page.locator('[data-testid="hud-country"]').innerText();
    check(hitDrag && selectedAfter === selectedBefore, '5 · drag starting on a country label pans the map without selecting that country');
    // After the drag-suppression window (and back at the global view so the label is clear of the
    // battle indicator) a plain click on the label still selects that country.
    await page.waitForTimeout(380);
    await page.click('[data-testid="map-reset"]');
    await waitCam(page, (c) => Math.abs(c.x - 1024) <= 2 && Math.abs(c.y - 512) <= 2 && Math.abs(c.zoom - 1) <= 0.02);
    await page.waitForTimeout(300);
    const clickHit = page.locator('[data-testid="map-region-BRA"]');
    const hitBox3 = await clickHit.boundingBox();
    if (hitBox3) {
      await page.mouse.click(hitBox3.x + 19, hitBox3.y + 19);
      let clickSelected = true;
      try {
        await page.waitForFunction(() => (document.querySelector('[data-testid="hud-country"]')?.textContent ?? '').includes('BRA'), null, { timeout: 2500 });
      } catch { clickSelected = false; }
      check(clickSelected, '5 · a plain click on a country label still selects it');
    }
  }

  // 6 · Fullscreen map workspace on a 1366×768 screen.
  const full = page.locator('[data-testid="map-fullscreen"]');
  const fbox = await full.boundingBox();
  check(!!fbox && fbox.x >= 0 && fbox.x + fbox.width <= 1366 && fbox.y >= 0 && fbox.y + fbox.height <= 768, '6 · fullscreen map button is visible and not covered on 1366×768');
  const normalHeight = (await page.locator('[data-testid="map-stage"]').boundingBox()).height;
  await mkdir(shotDir, { recursive: true });
  await page.screenshot({ path: join(shotDir, '01-map-1366.png') });
  await full.click();
  await page.waitForSelector('.map-panel.is-fullscreen');
  await page.waitForTimeout(350);
  const panelBox = await page.locator('[data-testid="map"]').boundingBox();
  const fsStage = await page.locator('[data-testid="map-stage"]').boundingBox();
  const fsState = await full.getAttribute('data-state');
  const fsLabel = (await full.getAttribute('aria-label')) ?? '';
  check(!!panelBox && panelBox.x === 0 && panelBox.y === 0 && near(panelBox.width, 1366, 2) && near(panelBox.height, 768, 2), '6 · fullscreen map panel fills the viewport');
  check(!!fsStage && fsStage.height > normalHeight * 1.25, `6 · fullscreen gives the map much more height (${Math.round(normalHeight)} → ${Math.round(fsStage.height)} px)`);
  check(fsState === 'fullscreen' && /exit/i.test(fsLabel) && (await full.locator('svg').count()) === 1, `6 · squared bottom-right fullscreen icon switches to exit-fullscreen (${fsLabel})`);
  const ibox = await full.boundingBox();
  check(!!ibox && ibox.width >= 32 && ibox.height >= 32 && Math.abs(ibox.width - ibox.height) <= 1 && ibox.x + ibox.width > 1366 - 24 && ibox.y + ibox.height > fsStage.y + fsStage.height - 24, '6 · fullscreen icon is squared and anchored bottom-right of the map like a web player');
  await page.screenshot({ path: join(shotDir, '02-map-fullscreen-1366.png') });
  await full.click();
  await page.waitForFunction(() => !document.querySelector('.map-panel.is-fullscreen') && !document.fullscreenElement, null, { timeout: 5000 });
  const restoredHeight = (await page.locator('[data-testid="map-stage"]').boundingBox()).height;
  check(near(restoredHeight, normalHeight, 4), '6 · exiting fullscreen restores the normal map workspace');
  // F keyboard shortcut toggles fullscreen too.
  await page.keyboard.press('f');
  await page.waitForSelector('.map-panel.is-fullscreen', { timeout: 5000 });
  check(true, '6 · F shortcut toggles fullscreen map workspace');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('.map-panel.is-fullscreen') && !document.fullscreenElement, null, { timeout: 5000 });
  check(true, '6 · Escape leaves fullscreen');
  check(pageErrors.length === 0, `7 · no page errors during map controls checks (${pageErrors.length})`);
  if (pageErrors.length) console.log(pageErrors.slice(0, 6).join('\n'));
  await context.close();
} catch (e) {
  failed = 1;
  console.error('FATAL', e);
} finally {
  await browser.close();
  server.close();
}
const bad = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - bad}/${results.length} checks passed`);
if (bad > 0 || failed) process.exitCode = 1;
