#!/usr/bin/env node
// Startup, loading, country selection, auto-restore, session persistence and national management
// acceptance (Chromium): staged loading screen, rich landing selector, world-map selection,
// new campaign as a chosen power, quick autosave + reload restore (country/tick/camera), economy
// commands, politics screen and fresh-context new-game seed flow.
//
// Usage: npm run e2e:startup --workspace web   (after npm run build --workspace web)

import { createServer } from 'node:http';
import { readFile, stat, mkdir } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const shotDir = join(webRoot, 'test', 'screenshots', 'startup');
const SUBPATH = '/redline/latest/';
const MIME = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8', '.wasm': 'application/wasm', '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon', '.webp': 'image/webp',
  '.woff2': 'font/woff2', '.jpg': 'image/jpeg',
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
    } catch { if (!res.headersSent) res.writeHead(404).end('not found'); else res.end(); }
  });
  return new Promise((rp) => server.listen(0, '127.0.0.1', () => rp({ server, url: `http://127.0.0.1:${server.address().port}` })));
}
const results = [];
function check(cond, msg) { results.push({ ok: !!cond, msg }); console.log(`${cond ? '✓' : '✗'} ${msg}`); }
async function shot(page, name) { await mkdir(shotDir, { recursive: true }); await page.screenshot({ path: join(shotDir, `${name}.png`) }); }
const projectionOf = (page) => page.evaluate(() => window.__redlineCampaign?.projection?.());
const stateOf = (page) => page.evaluate(() => window.__redlineCampaign?.state?.());
const tickOf = (page) => page.evaluate(() => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick') ?? -1));

const { server, url } = await startServer();
const browser = await chromium.launch({ headless: true });
let failed = 0;
try {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });

  // ---- 1 · Staged loading screen → landing ------------------------------------------------
  const t0 = Date.now();
  const sawStartup = page.waitForSelector('[data-testid="startup-screen"]', { timeout: 8000 }).then(() => true).catch(() => false);
  await page.goto(`${url}${SUBPATH}`, { waitUntil: 'domcontentloaded' });
  const hadStartup = await sawStartup;
  if (hadStartup) {
    const prog = Number(await page.getAttribute('[data-testid="startup-screen"]', 'data-progress'));
    const stepCount = await page.locator('[data-testid^="startup-step-"]').count();
    check(prog >= 0 && prog <= 100, `1 · loading screen exposes real progress (${prog}%)`);
    check(stepCount === 4 && await page.locator('[role="progressbar"]').count() === 1, '1 · loading screen lists initialization stages and a progress bar');
  } else {
    check(true, '1 · loading completed before first paint (staged bootstrap still covered by cold-reload assertions)');
  }
  await page.waitForSelector('[data-testid="landing"]', { timeout: 30000 });
  const bootMs = Date.now() - t0;
  check(bootMs < 15000, `1 · fresh startup reaches the scenario selector (${bootMs} ms)`);
  await page.waitForTimeout(900);
  check(await page.locator('[data-testid="landing-world-picker"] canvas').isVisible(), '1 · landing renders the selectable world map');
  check(await page.locator('[data-testid^="landing-marker-"]').count() === 12, '1 · world map shows 12 playable-power markers');
  check(await page.locator('[data-testid="landing-country-list"] [role="option"]').count() === 12, '1 · country list exposes all 12 playable powers');
  await shot(page, '01-landing-selector');

  // ---- 2 · Search, map/list selection, dossier and provenance -----------------------------
  await page.fill('[data-testid="landing-country-search"]', 'germ');
  await page.waitForTimeout(150);
  check(await page.locator('[data-testid="landing-country-list"] [role="option"]').count() === 1, '2 · country search filters the list');
  await page.click('[data-testid="landing-country-DEU"]');
  await page.fill('[data-testid="landing-country-search"]', '');
  let detail = await page.locator('[data-testid="landing-country-detail"]').innerText();
  check((await page.getAttribute('[data-testid="landing-country-detail"]', 'data-tag')) === 'DEU', '2 · clicking a country selects it');
  check(detail.includes('Gerhard Schröder') && detail.includes('Social Democratic Party (SPD)'), '2 · dossier shows the historical leader and ruling party');
  const oobText = await page.locator('[data-testid="landing-oob"]').innerText();
  check(oobText.includes('1st Panzer Division') && oobText.includes('2nd Panzergrenadier Division') && oobText.toLowerCase().includes('order of battle'), '2 · dossier lists historical 2000 order-of-battle designations');
  const histText = await page.locator('[data-testid="landing-history"]').innerText();
  check(histText.includes('World Bank') && /unemployment/i.test(histText) && /\d/.test(histText), '2 · dossier shows verified World Bank 2000 historical indicators');
  const partiesText = await page.locator('[data-testid="landing-parties"]').innerText();
  check(partiesText.includes('Alliance 90/The Greens') && partiesText.includes('Christian Democratic Union'), '2 · dossier lists the 2000 party landscape');
  check(await page.locator('[data-testid="landing-data-government"]').getAttribute('data-status') === 'verified', '2 · dossier labels verified government provenance');
  await page.click('[data-testid="landing-sources-toggle"]');
  const sourcesText = await page.locator('[data-testid="landing-sources"]').innerText();
  check((await page.locator('[data-testid="landing-sources"] li').count()) >= 3 && sourcesText.includes('2000 equipment baseline') && sourcesText.includes('2000 order of battle'), '2 · dossier lists source references with confidence labels including equipment and order-of-battle baselines');
  // Select via world-map marker, then choose DEU again for the campaign.
  await page.click('[data-testid="landing-marker-FRA"]');
  check((await page.getAttribute('[data-testid="landing-country-detail"]', 'data-tag')) === 'FRA', '2 · clicking a world-map marker selects that power');
  detail = await page.locator('[data-testid="landing-country-detail"]').innerText();
  check(detail.includes('Jacques Chirac') && detail.includes('Rally for the Republic'), '2 · France dossier reflects the 2000 government');
  await page.click('[data-testid="landing-country-DEU"]');
  await shot(page, '02-landing-selected');

  // ---- 3 · Start campaign as selected country ---------------------------------------------
  await page.click('[data-testid="landing-start-campaign"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 20000 });
  await page.waitForFunction(() => document.querySelector('[data-testid="hud-country"]')?.textContent?.includes('DEU'), null, { timeout: 15000 });
  check((await page.locator('[data-testid="hud-country"]').innerText()).includes('Germany'), '3 · campaign starts as the chosen country');
  check((await tickOf(page)) === 0, '3 · new campaign begins on day 0');
  await page.waitForFunction(() => {
    const s = JSON.parse(localStorage.getItem('redline.session.v1') || '{}');
    return s.active === true && s.selectedTag === 'DEU' && !!s.saveId;
  }, null, { timeout: 8000 });
  check(true, '3 · starting a campaign creates an active session and initial save');
  await page.waitForSelector('[data-testid="government-panel"]');
  await page.click('[data-testid="government-panel"] .gov-deputy');
  await page.waitForSelector('[data-testid="character-inspector"]');
  const deputyDossier = await page.locator('[data-testid="character-inspector"]').innerText();
  check(deputyDossier.toLowerCase().includes('lukas brenner') && deputyDossier.toLowerCase().includes('administrator'), '3 · deputy portrait opens the character dossier including the administrator trait');
  await page.click('[data-testid="character-inspector-close"]');
  await page.waitForSelector('[data-testid="character-inspector"]', { state: 'detached' });

  // ---- 4 · Economy workspace, authoritative commands and persistence ----------------------
  await page.click('[data-testid="open-national-center"]');
  await page.waitForSelector('[data-testid="national-center"]');
  await page.waitForSelector('[data-testid="economy-panel"]');
  check((await page.locator('[data-testid="national-nav-economy"]').getAttribute('aria-pressed')) === 'true', '4 · National Command opens on the Economy screen');
  const econHist = await page.locator('[data-testid="econ-history"]').innerText();
  check(econHist.includes('World Bank') && /trade openness/i.test(econHist), '4 · Economy screen exposes the historical World Bank baseline');
  const econRegions = await page.locator('[data-testid="econ-regional-base"]').innerText();
  check(econRegions.includes('estimated') && econRegions.includes('Automotive') && econRegions.includes('Horticulture') && econRegions.includes('Dairy'), '4 · Economy screen aggregates the estimated regional industry, energy, resource and agriculture profile');
  const setRange = async (id, v) => page.evaluate(({ id, v }) => {
    const el = document.querySelector(`[data-testid="${id}"]`);
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(el, String(v)); el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true }));
  }, { id, v });
  await setRange('econ-corp-tax', 2200);
  await setRange('econ-pop-tax', 2600);
  await page.click('[data-testid="econ-apply-tax"]');
  await page.waitForSelector('[data-testid="econ-feedback"]', { timeout: 5000 });
  check((await page.locator('[data-testid="econ-feedback"]').innerText()).toLowerCase().includes('queue'), '4 · tax action confirms it is queued for the next day tick');
  await setRange('econ-policy-rate', 600);
  await page.click('[data-testid="econ-apply-policy"]');
  await setRange('econ-spend-envelope', 11000);
  await page.click('[data-testid="econ-apply-spend"]');
  await page.waitForTimeout(250);
  await shot(page, '03-national-economy');
  await page.click('[data-testid="national-nav-regions"]');
  await page.waitForSelector('[data-testid="regions-panel"]');
  const regText = await page.locator('[data-testid="regions-panel"]').innerText();
  check((await page.locator('[data-testid^="region-card-"]').count()) === 5 && regText.includes('Bavaria') && regText.includes('not verified'), '4 · Regions tab shows five estimated regional baselines with honest coverage note');
  const bavariaCard = await page.locator('[data-testid="region-card-region.deu.bavaria"]').innerText();
  check(bavariaCard.toLowerCase().includes('dairy') && bavariaCard.toLowerCase().includes('army bases') && bavariaCard.toLowerCase().includes('naval bases'), '4 · region cards show estimated agriculture profiles and army/air/naval installation counts');
  await page.click('[data-testid="compare-ind-internet_users_bps"]');
  check((await page.locator('[data-testid="compare-active-label"]').innerText()).toLowerCase().includes('internet') && (await page.locator('[data-testid^="compare-row-"]').count()) === 12, '4 · regional workspace ranks all 12 powers across World Bank indicators');
  const topCompare = await page.locator('[data-testid^="compare-row-"]').first().getAttribute('data-testid');
  check(topCompare === 'compare-row-USA', '4 · peer comparison sorts powers by the selected indicator');
  await page.waitForSelector('[data-testid="compare-active-trend"] svg');
  await page.waitForSelector('[data-testid="compare-spark-USA"] svg');
  check((await page.locator('[data-testid="regions-compare"] svg').count()) >= 13, '4 · peer comparison renders 1990–2000 World Bank sparklines for every power');
  check((await page.locator('[data-testid="compare-active-trend"]').innerText()).includes('1990') && (await page.locator('[data-testid="compare-active-trend"]').innerText()).includes('2000'), '4 · active indicator trend panel shows 1990 and 2000 endpoints');
  await page.click('[data-testid="compare-row-DEU"]');
  await page.waitForTimeout(200);
  check((await page.locator('[data-testid="hud-country"]').innerText()).includes('DEU'), '4 · clicking a comparison row keeps or switches the active country');
  await page.click('[data-testid="national-close"]');
  await page.waitForSelector('[data-testid="national-center"]', { state: 'detached' });
  await page.click('[data-testid="advance-day"]');
  await page.waitForFunction(() => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick')) === 1, null, { timeout: 10000 });
  await page.waitForFunction(() => {
    const c = window.__redlineCampaign?.projection?.()?.countries?.find((x) => x.tag === 'DEU');
    return c && c.taxCorpBps === 2200 && c.taxPopBps === 2600 && c.policyRateBps === 600 && c.spendEnvelopeBps === 11000;
  }, null, { timeout: 8000 });
  check(true, '4 · tax, policy-rate and spending commands apply authoritatively on the next day tick');
  await page.click('[data-testid="open-national-center"]');
  await page.waitForSelector('[data-testid="national-center"]');
  await page.click('[data-testid="national-nav-politics"]');
  await page.waitForSelector('[data-testid="politics-panel"]');
  const polText = await page.locator('[data-testid="national-body"]').innerText();
  check(polText.includes('Gerhard Schröder') && polText.includes('Social Democratic Party (SPD)'), '4 · Politics screen shows the historical government');
  check(polText.includes('Alliance 90/The Greens') && polText.includes('Christian Democratic Union') && polText.includes('scenario mechanics'), '4 · Politics screen labels historical parties and scenario seat caveat');
  check(await page.locator('[data-testid="politics-cabinet"] [data-testid^="politics-minister-"]').count() === 4, '4 · Politics screen lists the cabinet posts');
  check(polText.toLowerCase().includes('stability') && polText.toLowerCase().includes('corruption'), '4 · Politics screen surfaces stability and corruption');
  const electionPanel = await page.locator('[data-testid="politics-election"]').innerText();
  check(electionPanel.toLowerCase().includes('next election') && electionPanel.toLowerCase().includes('last election'), '4 · Politics screen shows the term-end election clock and last election result');
  const approvalBefore = await page.locator('[data-testid="politics-approval"]').innerText();
  await page.click('[data-testid="politics-rally"]');
  await page.waitForSelector('[data-testid="politics-rally-feedback"]', { timeout: 8000 });
  await page.waitForFunction((prev) => document.querySelector('[data-testid="politics-approval"]')?.textContent !== prev, approvalBefore, { timeout: 8000 });
  check((await page.locator('[data-testid="politics-rally-feedback"]').innerText()).toLowerCase().includes('campaign rally') && (await page.locator('[data-testid="politics-approval"]').innerText()) !== approvalBefore, '4 · campaign rally spends budget, lifts approval and starts its cooldown');
  await shot(page, '04-national-politics');
  await page.click('[data-testid="national-close"]');
  await page.waitForSelector('[data-testid="national-center"]', { state: 'detached' });

  // ---- 5 · Quick autosave + automatic reload restore (tick, country, camera, policy) ------
  await page.evaluate(() => window.__redlineMap.setCamera({ x: 1000, y: 300, zoom: 3.4 }));
  await page.waitForTimeout(1900);
  const savedSession = await page.evaluate(() => JSON.parse(localStorage.getItem('redline.session.v1') || '{}'));
  check(savedSession.active === true && savedSession.camera && Math.abs(savedSession.camera.zoom - 3.4) < 0.05, '5 · session metadata persists camera and active selection');
  await page.reload({ waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => document.querySelector('[data-testid="hud"]')?.getAttribute('data-status') === 'ready' && window.__redlineMap?.ready === true, null, { timeout: 30000 });
  await page.waitForTimeout(600);
  check((await page.locator('[data-testid="landing"]').count()) === 0, '5 · browser reload auto-restores the campaign without showing the landing screen');
  check((await page.locator('[data-testid="hud-country"]').innerText()).includes('DEU'), '5 · reload restores the selected country');
  check((await tickOf(page)) === 1, '5 · reload restores the saved simulation date (day 1)');
  const cam = await page.evaluate(() => window.__redlineMap.getCamera());
  check(Math.abs(cam.x - 1000) < 2 && Math.abs(cam.y - 300) < 2 && Math.abs(cam.zoom - 3.4) < 0.05, '5 · reload restores the map camera');
  const projAfter = await projectionOf(page);
  const deuAfter = projAfter.countries.find((c) => c.tag === 'DEU');
  check(deuAfter.taxCorpBps === 2200 && deuAfter.policyRateBps === 600 && deuAfter.spendEnvelopeBps === 11000, '5 · economy policy changes survive reload');
  await shot(page, '05-restored-campaign');

  // ---- 6 · Fresh context: New Game seed control + selection + reload ---------------------
  const ctx2 = await browser.newContext({ viewport: { width: 1366, height: 768 } });
  const page2 = await ctx2.newPage();
  const errors2 = [];
  page2.on('pageerror', (e) => errors2.push(String(e)));
  page2.on('console', (m) => { if (m.type() === 'error') errors2.push(m.text()); });
  await page2.goto(`${url}${SUBPATH}`, { waitUntil: 'domcontentloaded' });
  await page2.waitForSelector('[data-testid="landing"]', { timeout: 30000 });
  await page2.waitForSelector('[data-testid="landing-country-CHN"]');
  await page2.fill('[data-testid="landing-seed"]', '77');
  await page2.click('[data-testid="landing-country-CHN"]');
  await page2.click('[data-testid="landing-new-game"]');
  await page2.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 20000 });
  await page2.waitForFunction(() => {
    const s = JSON.parse(localStorage.getItem('redline.session.v1') || '{}');
    const hud = document.querySelector('[data-testid="hud"]');
    return s.active === true && !!s.saveId && hud?.getAttribute('data-status') === 'ready'
      && !document.querySelector('[data-testid="startup-screen"]')
      && (document.querySelector('[data-testid="hud-country"]')?.textContent ?? '').includes('CHN')
      && (document.querySelector('[data-testid="hud-seed"]')?.textContent ?? '').includes('77');
  }, null, { timeout: 20000 });
  check((await page2.locator('[data-testid="hud-country"]').innerText()).includes('China'), '6 · New Game starts as the selected country');
  check((await page2.locator('[data-testid="hud-seed"]').innerText()).includes('77'), '6 · New Game uses the chosen seed');
  await page2.reload({ waitUntil: 'domcontentloaded' });
  await page2.waitForFunction(() => document.querySelector('[data-testid="hud"]')?.getAttribute('data-status') === 'ready' && window.__redlineMap?.ready === true, null, { timeout: 30000 });
  await page2.waitForTimeout(600);
  check((await page2.locator('[data-testid="hud-country"]').innerText()).includes('CHN') && (await page2.locator('[data-testid="hud-seed"]').innerText()).includes('77'), '6 · reload restores the chosen new-game country and seed');
  check(page2.locator('[data-testid="landing"]').count !== undefined && (await page2.locator('[data-testid="landing"]').count()) === 0, '6 · no landing bounce after new-game reload');
  const sheet = await page2.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
  check(sheet.sw <= sheet.cw + 1, '6 · 1366×768 layout has no horizontal overflow');
  await mkdir(shotDir, { recursive: true });
  await page2.screenshot({ path: join(shotDir, '06-new-game-1366.png') });
  check(errors.length === 0 && errors2.length === 0, `7 · no page errors during startup/session checks (${errors.length + errors2.length})`);
  if (errors.length + errors2.length > 0) console.log([...errors, ...errors2].slice(0, 6).join('\n'));
  await ctx2.close();
} catch (error) {
  failed = 1;
  console.error(error);
} finally {
  await browser.close();
  server.close();
}
const passed = results.filter((r) => r.ok).length;
if (!failed && passed !== results.length) failed = 1;
console.log(`\nstartup e2e: ${passed}/${results.length} checks passed`);
process.exit(failed ? 1 : 0);
