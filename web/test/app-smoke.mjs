#!/usr/bin/env node
// Full-app Playwright smoke against the built static bundle served under a subpath
// (/redline/latest/), exactly like GitHub Pages. Runs in Chromium, Firefox and WebKit:
// load, advance ticks, policy, influence, front posture, locale switches (en/es/en-XA),
// IndexedDB save/load, .redsave export/import, autosave at 30 ticks, second-tab read-only
// lease, Token Lab render/palette/motion/reduced-motion, and zero console errors.

import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit } from 'playwright';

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
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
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

async function waitTick(page, expected, timeout = 20000) {
  await page.waitForFunction(
    (want) => {
      const el = document.querySelector('[data-testid="hud"]');
      return el && Number(el.getAttribute('data-tick')) === want && el.getAttribute('data-status') === 'ready';
    },
    expected,
    { timeout },
  );
}

async function tickOf(page) {
  return page.evaluate(() => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick') ?? -1));
}

async function waitForText(page, testId, fragment, timeout = 20000) {
  await page.waitForFunction(
    ([id, text]) => {
      const el = document.querySelector(`[data-testid="${id}"]`);
      return el && (el.textContent ?? '').includes(text);
    },
    [testId, fragment],
    { timeout },
  );
}

async function waitForReady(page) {
  await page.waitForFunction(
    () => {
      const el = document.querySelector('[data-testid="hud"]');
      return el && el.getAttribute('data-status') === 'ready';
    },
    null,
    { timeout: 30000 },
  );
}


async function patchBestEffort(context) {
  await context.addInitScript(() => {
    try {
      if (navigator.storage) {
        Object.defineProperty(navigator.storage, 'persist', {
          value: async () => false,
          configurable: true,
        });
      }
    } catch {
      // patch is best-effort; the real browser answer still works
    }
  });
}

async function runLocalePass(name, engine, url, locale) {
  const browser = await engine.launch({ headless: true });
  const problems = [];
  const check = (cond, msg) => {
    if (!cond) problems.push(msg);
  };
  try {
    const context = await browser.newContext();
    await patchBestEffort(context);
    await context.addInitScript((loc) => {
      try {
        localStorage.setItem('redline.locale', loc);
      } catch {
        // storage unavailable
      }
    }, locale);
    const page = await context.newPage();
    const consoleErrors = [];
    page.on('pageerror', (e) => consoleErrors.push(String(e)));
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    await page.goto(`${url}${SUBPATH}`);
    await waitForReady(page);
    await waitTick(page, 0);

    const expected = {
      es: { heading: 'Programas de política', tab: 'Mando', token: 'Laboratorio de fichas de unidad' },
      'en-XA': { heading: 'Pooliicy proograams', tab: 'Coommaand', token: 'UUniit Tookeen Laab' },
    }[locale];
    const heading = (await page.textContent('[data-testid="policy-panel"] h2')) ?? '';
    check(heading.trim() === expected.heading, `${locale} heading ${heading}`);
    const tab = (await page.textContent('[data-testid="tab-command"]')) ?? '';
    check(tab.trim() === expected.tab, `${locale} tab ${tab}`);
    const statusText = (await page.textContent('[data-testid="sim-status"]')) ?? '';
    check(statusText.length > 0, `${locale} status empty`);

    // Core interaction in the stored locale: advance, enact, save, cue, tokens.
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, 1);
    const dateText = (await page.textContent('[data-testid="hud-date"]')) ?? '';
    check(/2000/.test(dateText), `${locale} date ${dateText}`);
    await page.click('[data-testid="policy-enact-2"]');
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, 2);
    await page.waitForSelector('[data-testid="active-policy-2"]', { timeout: 10000 });
    await page.click('[data-testid="save-now"]');
    await page.waitForSelector('[data-testid="save-row"][data-kind="manual"]', { timeout: 10000 });
    await page.waitForSelector('[data-testid="persist-cue"]', { timeout: 5000 });
    const saveMessage = (await page.textContent('[data-testid="save-message"]')) ?? '';
    const expectedSaved = { es: 'Guardado en el día', 'en-XA': 'Saaveed aat daay' }[locale];
    check(saveMessage.includes(expectedSaved), `${locale} save message ${saveMessage}`);

    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    check(overflow <= 1, `${locale} horizontal overflow ${overflow}px`);

    await page.click('[data-testid="tab-tokens"]');
    await page.waitForSelector('[data-testid="tokenlab"]', { timeout: 10000 });
    const tokenTitle = (await page.textContent('[data-testid="tokenlab"] h2')) ?? '';
    check(tokenTitle.trim() === expected.token, `${locale} token title ${tokenTitle}`);
    check((await page.locator('[data-testid="tokenlab"] svg').count()) === 8, `${locale} token svg count`);
    check(consoleErrors.length === 0, `${locale} console errors: ${consoleErrors.join(' | ')}`);
    await context.close();
    if (problems.length) {
      console.error(`✗ ${name} [${locale}]: ${problems.join('; ')}`);
      return false;
    }
    console.log(`✓ ${name} [${locale}]: locale pass ok`);
    return true;
  } catch (error) {
    console.error(`✗ ${name} [${locale}]: ${String((error && error.stack) || error)}`);
    return false;
  } finally {
    await browser.close();
  }
}

async function runLocalePasses(name, engine, url) {
  let ok = true;
  for (const locale of ['es', 'en-XA']) {
    if (!(await runLocalePass(name, engine, url, locale))) ok = false;
  }
  return ok;
}

async function runEngine(name, engine, url) {
  const browser = await engine.launch({ headless: true });
  const problems = [];
  const check = (cond, msg) => {
    if (!cond) problems.push(msg);
  };
  try {
    const context = await browser.newContext({ acceptDownloads: true });
    await patchBestEffort(context);
    const page = await context.newPage();
    const consoleErrors = [];
    const outsideSubpath = [];
    page.on('pageerror', (e) => consoleErrors.push(String(e)));
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('request', (req) => {
      const reqUrl = req.url();
      if (!reqUrl.startsWith(url + SUBPATH) && !reqUrl.startsWith('data:') && !reqUrl.startsWith('blob:')) {
        outsideSubpath.push(reqUrl);
      }
    });

    await page.goto(`${url}${SUBPATH}`);
    await waitForReady(page);
    await waitTick(page, 0);

    // Basic chrome + initial date rendered with UTC math from 2000-01-01.
    const title = await page.title();
    check(title === 'Redline', `title expected Redline, got ${title}`);
    const initialDate = await page.textContent('[data-testid="hud-date"]');
    check((initialDate ?? '').includes('2000'), `initial HUD date ${initialDate}`);
    check((await page.getAttribute('[data-testid="hud-tick"]', 'data-tick')) === null, 'unexpected attr');

    // Advance 1 day, then a week.
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, 1);
    const deltaBefore = await page.getAttribute('[data-testid="hud"]', 'data-delta-rev-before');
    const deltaAfter = await page.getAttribute('[data-testid="hud"]', 'data-delta-rev-after');
    const deltaRows = Number(await page.getAttribute('[data-testid="hud"]', 'data-delta-rows'));
    const deltaFenced = await page.getAttribute('[data-testid="hud"]', 'data-delta-fenced');
    check(deltaBefore === '0' && deltaAfter === '1', `delta fence ${deltaBefore}->${deltaAfter}`);
    check(deltaRows > 0, `delta changed rows ${deltaRows}`);
    check(deltaFenced === 'false', `delta unexpectedly fenced: ${deltaFenced}`);
    const day1 = await page.textContent('[data-testid="hud-date"]');
    check(day1 !== initialDate, 'date did not change after one day');
    await page.click('[data-testid="advance-week"]');
    await waitTick(page, 8);
    await waitForText(page, 'news-ticker', 'Day 8');

    // Map engine settles after the lazy Pixi chunk (or SVG fallback); both share interactions.
    await page.waitForFunction(
      () => {
        const stage = document.querySelector('[data-testid="map-stage"]');
        return stage && stage.getAttribute('data-map-engine') !== 'loading';
      },
      null,
      { timeout: 15000 },
    );
    const mapEngine = await page.getAttribute('[data-testid="map-stage"]', 'data-map-engine');
    check(mapEngine === 'pixi' || mapEngine === 'svg', `bad map engine ${mapEngine}`);
    if (mapEngine === 'pixi') {
      check((await page.locator('[data-testid="pixi-map"] canvas').count()) === 1, 'pixi canvas missing');
    }

    // Select via country select and via the map.
    await page.selectOption('[data-testid="country-select"]', '1');
    await waitForText(page, 'hud-country', 'CHN');
    await page.click('[data-testid="map-region-POL"]');
    await waitForText(page, 'hud-country', 'POL');
    await page.click('[data-testid="map-region-USA"]');
    await waitForText(page, 'hud-country', 'USA');

    // Map fill modes render without errors.
    await page.click('[data-testid="map-fill-debtRatio"]');
    await page.click('[data-testid="map-fill-stability"]');
    await page.click('[data-testid="map-fill-bloc"]');

    // Policy: enact public investment (id 2) for USA, advance one day, see it active.
    await page.click('[data-testid="policy-enact-2"]');
    const beforePolicyTick = await tickOf(page);
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, beforePolicyTick + 1);
    await page.waitForSelector('[data-testid="active-policy-2"]', { timeout: 10000 });

    // Duplicate enactment is rejected at the next tick boundary and surfaced in the panel.
    await page.click('[data-testid="policy-enact-2"]');
    const beforeRejectTick = await tickOf(page);
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, beforeRejectTick + 1);
    await page.waitForSelector('[data-testid="rejection-policy"]', { timeout: 10000 });
    const rejectText = await page.textContent('[data-testid="rejection-policy"]');
    check((rejectText ?? '').includes('Command rejected'), `rejection text ${rejectText}`);
    await page.waitForSelector('[data-testid="news-ticker"] [data-key="news-rejected"], [data-testid="news-ticker"] .news-news-rejected', {
      timeout: 10000,
    });

    // Influence: spread USA -> CHN, see the edge, gates keep coup/autonomy disabled.
    await page.click('[data-testid="influence-spread"]');
    const beforeSpreadTick = await tickOf(page);
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, beforeSpreadTick + 1);
    await page.waitForSelector('[data-testid="influence-edge-0-1"]', { timeout: 10000 });
    const edgeText = await page.textContent('[data-testid="influence-edges"]');
    check((edgeText ?? '').includes('USA') && (edgeText ?? '').includes('CHN'), `edge text ${edgeText}`);
    check(await page.isDisabled('[data-testid="influence-coup"]'), 'coup should be gated below 50%');
    check(await page.isDisabled('[data-testid="influence-autonomy"]'), 'autonomy should be gated below 5%');
    // Spread again immediately -> cooldown rejection key surfaced.
    await page.click('[data-testid="influence-spread"]');
    const beforeCooldownTick = await tickOf(page);
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, beforeCooldownTick + 1);
    await page.waitForSelector('[data-testid="rejection-influence"]', { timeout: 10000 });
    const cooldownText = await page.textContent('[data-testid="rejection-influence"]');
    check((cooldownText ?? '').includes('Cooldown'), `cooldown rejection ${cooldownText}`);

    // Front posture: switch the RUS-POL front to Push and see it reflected.
    await page.click('[data-testid="front-posture-1"]');
    const beforePostureTick = await tickOf(page);
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, beforePostureTick + 1);
    check((await page.getAttribute('[data-testid="front-posture-1"]', 'aria-pressed')) === 'true', 'posture 1 not active');
    const frontStatus = await page.textContent('[data-testid="front-status"]');
    check((frontStatus ?? '').trim().length > 0, 'front status empty');

    // Locale switches: EN -> ES -> en-XA -> EN.
    await page.click('[data-testid="locale-es"]');
    await waitForText(page, 'policy-panel', 'Programas de política');
    const esDate = await page.textContent('[data-testid="hud-date"]');
    check(esDate !== day1, 'es date should be formatted differently');
    await page.click('[data-testid="locale-xa"]');
    await page.waitForFunction(
      () => {
        const el = document.querySelector('[data-testid="policy-panel"] h2');
        return el && !el.textContent.includes('Programas') && !el.textContent.includes('Policy programs');
      },
      null,
      { timeout: 5000 },
    );
    const xaHeading = await page.textContent('[data-testid="policy-panel"] h2');
    check(/oo|ii|aa/i.test(xaHeading ?? ''), `en-XA heading not pseudo: ${xaHeading}`);
    await page.click('[data-testid="locale-en"]');
    await waitForText(page, 'policy-panel', 'Policy programs');

    // Selector returns to USA for saves.
    await page.selectOption('[data-testid="country-select"]', '0');

    // Manual save at the current tick.
    const savedTick = await tickOf(page);
    await page.fill('[data-testid="save-name"]', 'Smoke run');
    await page.click('[data-testid="save-now"]');
    await waitForText(page, 'save-message', 'Saved at day');
    await page.waitForSelector('[data-testid="save-row"][data-kind="manual"]', { timeout: 10000 });
    await page.waitForSelector('[data-testid="persist-cue"]', { timeout: 5000 });
    const cueText = (await page.textContent('[data-testid="persist-cue"]')) ?? '';
    check(cueText.includes('best-effort'), `persist cue text ${cueText}`);
    const rowText = await page.textContent('[data-testid="save-row"][data-kind="manual"]');
    check((rowText ?? '').includes('Smoke run'), `save row text ${rowText}`);

    // Advance, then load the manual save -> tick must return to savedTick.
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, savedTick + 1);
    await page.click('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]');
    await waitTick(page, savedTick);
    await waitForText(page, 'save-message', 'Loaded save at day');

    // Export .redsave, verify the envelope magic, advance to diverge, then import.
    const downloadPromise = page.waitForEvent('download', { timeout: 15000 });
    await page.click('[data-testid="export-redsave"]');
    const download = await downloadPromise;
    const exportPath = await download.path();
    const exported = await readFile(exportPath);
    check(exported.length > 44, `redsave too small: ${exported.length}`);
    check(
      exported[0] === 0x52 && exported[1] === 0x4c && exported[2] === 0x44 && exported[3] === 0x53,
      'redsave magic RLDS missing',
    );
    await waitForText(page, 'save-message', 'Exported .redsave');
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, savedTick + 1);
    await page.setInputFiles('[data-testid="import-file"]', exportPath);
    await waitTick(page, savedTick);
    await waitForText(page, 'save-message', 'Imported save at day');
    await page.waitForSelector('[data-testid="save-row"][data-kind="import"]', { timeout: 10000 });

    // Corrupt import is rejected cleanly and does not replace the live session.
    const badPath = `${exportPath}.bad`;
    const { writeFile } = await import('node:fs/promises');
    const corrupt = Buffer.from(exported);
    corrupt[corrupt.length - 1] ^= 0xff;
    await writeFile(badPath, corrupt);
    await page.setInputFiles('[data-testid="import-file"]', badPath);
    await waitForText(page, 'save-message', 'Import failed');
    check((await tickOf(page)) === savedTick, 'corrupt import changed the session tick');

    // New campaign with a seed, then advance 30 ticks in slices -> autosave row appears.
    await page.fill('[data-testid="seed-input"]', '99');
    await page.click('[data-testid="new-campaign"]');
    await waitTick(page, 0);
    await waitForText(page, 'hud-seed', 'Seed 99');
    for (let i = 0; i < 4; i += 1) {
      const t = await tickOf(page);
      await page.click('[data-testid="advance-week"]');
      await waitTick(page, t + 7);
    }
    for (let i = 0; i < 2; i += 1) {
      const t = await tickOf(page);
      await page.click('[data-testid="advance-day"]');
      await waitTick(page, t + 1);
    }
    await waitTick(page, 30);
    await page.waitForSelector('[data-testid="save-row"][data-kind="autosave"]', { timeout: 15000 });

    // Auto-run ~4 ticks/s then pause.
    const beforeAuto = await tickOf(page);
    await page.click('[data-testid="auto-run"]');
    await page.waitForFunction(
      (start) => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick')) >= start + 3,
      beforeAuto,
      { timeout: 10000 },
    );
    await page.click('[data-testid="pause"]');
    const pausedAt = await tickOf(page);
    await new Promise((r) => setTimeout(r, 700));
    check((await tickOf(page)) === pausedAt, 'auto-run did not pause');

    // Second tab: Web Locks lease makes it read-only.
    const page2 = await context.newPage();
    const page2Errors = [];
    page2.on('pageerror', (e) => page2Errors.push(String(e)));
    await page2.goto(`${url}${SUBPATH}`);
    await waitForReady(page2);
    await page2.waitForSelector('[data-testid="read-only-banner"]', { timeout: 10000 });
    check(await page2.isDisabled('[data-testid="save-now"]'), 'read-only tab can still save');
    check(await page2.isDisabled('[data-testid="import-redsave"]'), 'read-only tab can still import');
    check(page2Errors.length === 0, `second tab errors: ${page2Errors.join(' | ')}`);
    await page2.close();

    // Token Lab: four silhouettes at 24 px and large, palette swap, motion toggle, reduced motion.
    await page.click('[data-testid="tab-tokens"]');
    await page.waitForSelector('[data-testid="tokenlab"]', { timeout: 10000 });
    for (const unit of ['mbt', 'ifv', 'frigate', 'fighter']) {
      check((await page.locator(`[data-testid="token-${unit}-24"] svg`).count()) === 1, `missing ${unit} 24px token`);
      check((await page.locator(`[data-testid="token-${unit}-large"] svg`).count()) === 1, `missing ${unit} large token`);
    }
    const smallBox = await page.locator('[data-testid="token-mbt-24"] svg').boundingBox();
    check(!!smallBox && Math.round(smallBox.width) === 24, `24px token width ${smallBox?.width}`);
    const beforePalette = await page.innerHTML('[data-testid="token-mbt-24"]');
    await page.click('[data-testid="palette-teal"]');
    const afterPalette = await page.innerHTML('[data-testid="token-mbt-24"]');
    check(beforePalette !== afterPalette, 'palette swap did not change token fill');
    check(afterPalette.includes('#49b0a3'), 'teal palette body colour missing');
    const shapeCountBefore = await page.locator('[data-testid="token-mbt-24"] polygon').count();
    await page.click('[data-testid="palette-crimson"]');
    const shapeCountAfter = await page.locator('[data-testid="token-mbt-24"] polygon').count();
    check(shapeCountBefore === shapeCountAfter, 'palette swap changed geometry');
    await page.click('[data-testid="tokenlab-motion"]');
    check((await page.locator('[data-testid="tokenlab"] .tok-motion').count()) === 0, 'motion off still animates');
    await page.click('[data-testid="tokenlab-motion"]');
    await page.emulateMedia({ reducedMotion: 'reduce' });
    const animationName = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="token-mbt-24"] .tok-motion');
      return el ? getComputedStyle(el).animationName : 'missing';
    });
    check(animationName === 'none', `reduced motion animationName=${animationName}`);
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await page.click('[data-testid="tab-command"]');
    await page.waitForSelector('[data-testid="map"]', { timeout: 5000 });

    // No console errors, no requests outside the deploy subpath.
    check(consoleErrors.length === 0, `console errors: ${consoleErrors.join(' | ')}`);
    check(outsideSubpath.length === 0, `requests outside subpath: ${outsideSubpath.join(', ')}`);

    await context.close();
    if (problems.length) {
      console.error(`✗ ${name}: ${problems.join('; ')}`);
      return false;
    }
    console.log(`✓ ${name}: app smoke ok (map=${mapEngine}, saved day ${savedTick}, autosave day 30, tokens ok)`);
    return true;
  } catch (error) {
    console.error(`✗ ${name}: ${String((error && error.stack) || error)}`);
    return false;
  } finally {
    await browser.close();
  }
}

const { server, url } = await startServer();
let failed = false;
try {
  for (const [name, engine] of Object.entries({ chromium, firefox, webkit })) {
    const ok = await runEngine(name, engine, url);
    const localesOk = await runLocalePasses(name, engine, url);
    if (!ok || !localesOk) failed = true;
  }
} finally {
  server.close();
}
if (failed) process.exit(1);
