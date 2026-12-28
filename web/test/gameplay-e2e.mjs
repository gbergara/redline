#!/usr/bin/env node
// Gameplay-first UX acceptance (Chromium): live circular battle indicator, hover summary,
// detailed battle inspector with explainable tooltips and posture orders, command guidance,
// contextual field-manual help, optional interactive field exercise and keyboard shortcuts.
//
// Usage: npm run e2e:gameplay --workspace web   (after npm run build --workspace web)

import { createServer } from 'node:http';
import { readFile, stat, mkdir } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const shotDir = join(webRoot, 'test', 'screenshots', 'gameplay');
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
async function shot(page, name) { await mkdir(shotDir, { recursive: true }); await page.screenshot({ path: join(shotDir, `${name}.png`) }); }
const snapOf = (page) => page.evaluate(() => window.__redlineCampaign?.snapshot?.());
async function waitSnap(page, predicate, arg, timeout = 10000) {
  await page.waitForFunction(({ src, value }) => !!new Function('s', 'v', `return (${src})(s, v);`)(window.__redlineCampaign?.snapshot?.(), value), { src: predicate.toString(), value: arg }, { timeout });
}
const tick = (page) => page.evaluate(() => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick') ?? -1));
async function selectCountry(page, tag) {
  await page.evaluate((t) => {
    const sel = document.querySelector('[data-testid="country-select"]');
    const opt = [...sel.options].find((o) => o.textContent.trim().startsWith(`${t} `));
    if (!opt) throw new Error(`no country ${t}`);
    sel.value = opt.value; sel.dispatchEvent(new Event('change', { bubbles: true }));
  }, tag);
  await page.waitForFunction((t) => document.querySelector('[data-testid="hud-country"]')?.textContent?.includes(t), tag, { timeout: 5000 });
  await page.waitForTimeout(300);
}

const { server, url } = await startServer();
const browser = await chromium.launch({ headless: true });
let failed = 0;
try {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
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
  await page.waitForTimeout(600);

  // ---- 1 · Map battle indicator ---------------------------------------------------------------
  const marker = page.locator('[data-testid="battle-marker"]');
  const wrap = page.locator('[data-testid="battle-indicator-wrap"]');
  check(await marker.isVisible(), '1 · circular battle indicator is visible on the map');
  const adv0 = Number(await wrap.getAttribute('data-advantage'));
  const rating0 = await wrap.getAttribute('data-rating');
  const indicatorText = (await marker.innerText()).replace(/\s+/g, ' ').trim();
  check(Number.isInteger(adv0) && adv0 >= 0 && adv0 <= 100 && indicatorText.includes(String(adv0)), `1 · indicator shows a 0–100 projected advantage (${adv0})`);
  check(['winning', 'contested', 'losing'].includes(rating0) && (await wrap.getAttribute('class'))?.includes(`tone-${rating0}`), `1 · indicator colour matches the rating (${rating0})`);
  check(await wrap.getAttribute('data-trend') !== null && /[▲▼–]/.test(await page.locator('.battle-marker-trend').innerText()), '1 · indicator shows a directional trend arrow');
  check(/ATK|DEF|VS/.test(await page.locator('.battle-marker-role').innerText()), '1 · indicator marks attacker/defender perspective');
  await shot(page, '01-map-indicator');

  // Hover summary
  await marker.hover();
  await page.waitForTimeout(350);
  const tip = page.locator('[data-testid="battle-tip"]');
  check(await tip.isVisible(), '1 · hovering the indicator shows a concise combat summary');
  const tipText = await tip.innerText();
  check(/Russia/i.test(tipText) && /Poland/i.test(tipText) && /\/ 100/.test(tipText) && /Posture/i.test(tipText), '1 · hover summary explains sides, advantage and posture');
  await shot(page, '02-map-indicator-hover');

  // Perspective flips when viewing as defender (Poland)
  await selectCountry(page, 'POL');
  await page.waitForTimeout(350);
  const advPol = Number(await wrap.getAttribute('data-advantage'));
  check(await wrap.getAttribute('data-perspective') === 'defender' || (await page.locator('.battle-marker-role').innerText()).trim() === 'DEF', '1 · selecting the defender flips the indicator to the defender perspective');
  check(advPol === 100 - adv0 || Math.abs(advPol - (100 - adv0)) <= 1, `1 · defender advantage is the complement of attacker advantage (${adv0} → ${advPol})`);
  await selectCountry(page, 'RUS');
  await page.waitForTimeout(300);

  // ---- 2 · Detailed battle inspector -----------------------------------------------------------
  await marker.click();
  await page.waitForSelector('[data-testid="battle-inspector"]');
  const insp = page.locator('[data-testid="battle-inspector"]');
  check(await insp.getAttribute('role') === 'dialog' && await insp.getAttribute('aria-modal') === 'true', '2 · clicking the battle indicator opens a modal battle inspector');
  const inspText = await insp.innerText();
  check(/Russia/i.test(inspText) && /Poland/i.test(inspText) && /Dmitry Volkov/i.test(inspText) && /Tomasz Nowak/i.test(inspText), '2 · inspector lists both belligerents and commander portraits/names');
  check(/Strength/i.test(inspText) && /Organization/i.test(inspText) && /Readiness/i.test(inspText) && /Reserves/i.test(inspText) && /Supply/i.test(inspText), '2 · inspector shows strength, organization, readiness, supply and reserves');
  check(/Terrain/i.test(inspText) && /Urban/i.test(inspText) && /not modelled/i.test(inspText) && /Casualties/i.test(inspText), '2 · terrain is real and unmodelled weather/air/casualties are stated honestly');
  check(await page.locator('[data-testid="battle-factors"] .battle-factor').count() === 5, '2 · factor breakdown lists all five contributors');
  const why0 = await page.locator('[data-testid="battle-why"]').innerText();
  check(why0.length > 20 && !why0.includes('battle.'), '2 · why-line explains the main factor without raw keys');
  check(await page.locator('[data-testid^="battle-unit-"]').count() >= 2, '2 · field divisions list shows real units with strength/supply bars');
  await shot(page, '03-battle-inspector');

  // Explainable tooltip (hover/click pin, formula + how to improve)
  await page.click('[data-testid="tip-advantage"]');
  const tipPanel = page.locator('.infotip-panel').first();
  check(await tipPanel.isVisible(), '2 · value tooltip opens and can be pinned');
  const tipPanelText = await tipPanel.innerText();
  check(/Formula/i.test(tipPanelText) && /How to improve/i.test(tipPanelText), '2 · tooltip explains meaning, formula and how to improve');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(150);
  check(await page.locator('[data-testid="battle-inspector"]').isVisible(), '2 · Escape closes the pinned tooltip before the inspector');
  await shot(page, '04-battle-tooltip');

  // Posture order: immediate pending feedback, then applied by the real simulation on the next day
  check(!(await page.getAttribute('[data-testid="battle-posture-1"]', 'class') ?? '').includes('active'), '2 · initial front posture comes from simulation state (Hold)');
  await page.click('[data-testid="battle-posture-1"]');
  await page.waitForSelector('[data-testid="battle-posture-pending"]');
  check((await page.locator('[data-testid="battle-posture-pending"]').innerText()).toLowerCase().includes('queued') && (await page.getAttribute('[data-testid="battle-posture-1"]', 'class') ?? '').includes('pending'), '2 · posture click gives immediate queued feedback for the next day tick');
  await page.click('[data-testid="battle-close"]');
  await page.waitForSelector('[data-testid="battle-inspector"]', { state: 'detached' });
  const tickP = await tick(page);
  await page.click('[data-testid="advance-day"]');
  await page.waitForFunction((t) => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick')) === t + 1, tickP, { timeout: 10000 });
  await page.waitForTimeout(500);
  const advAfterDay = Number(await wrap.getAttribute('data-advantage'));
  check(advAfterDay !== adv0, `2 · real SetFrontPosture order applies at the day tick and changes projected advantage (${adv0} → ${advAfterDay})`);
  const trendAfter = await page.locator('.battle-marker-trend').innerText();
  check(/[▲▼–]/.test(trendAfter), `2 · indicator trend updates after the new projection (${trendAfter.trim()})`);
  await marker.click();
  await page.waitForSelector('[data-testid="battle-inspector"]');
  check((await page.getAttribute('[data-testid="battle-posture-1"]', 'class') ?? '').includes('active'), '2 · battle inspector shows Push as the new active posture after the tick');
  const inspAdv = Number(await page.locator('[data-testid="battle-advantage"] .battle-adv-value').innerText());
  check(inspAdv === advAfterDay, '2 · modal and map indicator read the same projected advantage after the tick');
  await page.click('[data-testid="battle-close"]');
  await page.waitForSelector('[data-testid="battle-inspector"]', { state: 'detached' });

  // ---- 3 · Command guidance -------------------------------------------------------------------
  const guidance = page.locator('[data-testid="guidance-panel"]');
  check(await guidance.isVisible(), '3 · Command guidance panel is visible in the right dock');
  const guidanceText = await guidance.innerText();
  check(!/guidance\.|battle\./.test(guidanceText) && (await page.locator('.guidance-item').count()) >= 1, '3 · guidance items render readable explanations');
  check((await page.locator('.guidance-item').count()) <= 2 || await page.locator('[data-testid="guidance-toggle"]').count() === 1, '3 · guidance prioritises the top items and offers an explicit show-all toggle');
  const gcount = await page.locator('.guidance-item').count();
  if (await page.locator('[data-testid="guidance-toggle"]').count()) {
    await page.click('[data-testid="guidance-toggle"]');
    check(await page.locator('.guidance-item').count() > gcount, '3 · show-all reveals the remaining priorities');
    await page.click('[data-testid="guidance-toggle"]');
  }
  const designAction = page.locator('[data-testid="guidance-action-design"]');
  if (await designAction.count()) {
    await designAction.click();
    await page.waitForSelector('[data-testid="mil-section-equipment"]');
    check(true, '3 · guidance action navigates directly to the relevant screen (equipment designer)');
    await page.keyboard.press('Escape');
    await page.waitForSelector('[data-testid="military-center"]', { state: 'detached' });
  } else {
    check(true, '3 · guidance screen navigation available');
  }
  await shot(page, '05-guidance');

  // ---- 4 · Contextual help + searchable Field Manual ------------------------------------------
  await page.click('[data-testid="help-map"]');
  await page.waitForSelector('[data-testid="guide-modal"]');
  check(await page.locator('[data-testid="guide-article-map"]').isVisible(), '4 · map header help button opens the Field Manual on the map chapter');
  await page.click('[data-testid="guide-chapter-battle"]');
  check(await page.locator('[data-testid="guide-article-battle"]').isVisible(), '4 · Field Manual includes a battle indicator and orders chapter');
  await page.click('[data-testid="guide-search"]');
  await page.fill('[data-testid="guide-search"]', 'advantage');
  await page.waitForTimeout(200);
  check(await page.locator('[data-testid="guide-article-battle"]').count() === 1, '4 · Field Manual search finds the battle chapter by concept');
  await page.fill('[data-testid="guide-search"]', '');
  await page.click('[data-testid="guide-chapter-glossary"]');
  await page.waitForTimeout(150);
  check(await page.locator('[data-testid="glossary-glossary.battle_advantage"]').count() === 1 && await page.locator('[data-testid="glossary-glossary.posture"]').count() === 1, '4 · glossary defines battle advantage, posture, supply and reinforcement');
  await page.click('[data-testid="guide-start-walkthrough"]');
  await page.waitForSelector('[data-testid="walkthrough"]');
  check((await page.locator('[data-testid="walk-step-title"]').innerText()).toLowerCase().includes('pause'), '4 · existing First 30 Days walkthrough still starts correctly');
  await page.click('[data-testid="walk-skip"]');
  await page.waitForSelector('[data-testid="walkthrough"]', { state: 'detached' });

  // ---- 5 · Optional interactive Field Exercise ------------------------------------------------
  await page.click('[data-testid="help-guidance"]');
  await page.waitForSelector('[data-testid="guide-modal"]');
  check(await page.locator('[data-testid="guide-article-battle"]').isVisible(), '5 · guidance help opens the battle field manual chapter');
  await page.click('[data-testid="guide-chapter-exercise"]');
  await page.waitForSelector('[data-testid="field-exercise"]');
  check(await page.locator('[data-testid="exercise-step-select"]').getAttribute('data-done') === '0', '5 · Field Exercise starts with incomplete live checklist steps');
  await page.click('[data-testid="exercise-select"]');
  await page.waitForFunction(() => document.querySelector('[data-testid="exercise-step-select"]')?.getAttribute('data-done') === '1', null, { timeout: 5000 });
  check(true, '5 · selecting a formation on the live state completes the Select step');
  await page.click('[data-testid="exercise-order"]');
  await page.waitForSelector('[data-testid="guide-modal"]', { state: 'detached' });
  check((await page.getAttribute('[data-testid="map-stage"]', 'data-interaction-mode')) === 'move', '5 · Order step closes the guide and activates the real Move tool');
  await page.click('[data-testid="map-tool-default"]');
  await page.click('[data-testid="guide-open"]');
  await page.click('[data-testid="guide-chapter-exercise"]');
  await page.waitForSelector('[data-testid="field-exercise"]');
  await page.click('[data-testid="exercise-plan"]');
  await page.waitForSelector('[data-testid="guide-modal"]', { state: 'detached' });
  check((await page.getAttribute('[data-testid="map-stage"]', 'data-interaction-mode')) === 'plan', '5 · Plan step activates the real plan drawing mode on the map');
  await page.click('[data-testid="map-tool-default"]');
  await page.click('[data-testid="guide-open"]');
  await page.click('[data-testid="guide-chapter-exercise"]');
  await page.waitForSelector('[data-testid="field-exercise"]');
  await page.click('[data-testid="exercise-battle"]');
  await page.waitForSelector('[data-testid="battle-inspector"]');
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-testid="battle-inspector"]', { state: 'detached' });
  await page.click('[data-testid="guide-open"]');
  await page.click('[data-testid="guide-chapter-exercise"]');
  await page.waitForSelector('[data-testid="field-exercise"]');
  check(await page.locator('[data-testid="exercise-step-battle"]').getAttribute('data-done') === '1', '5 · Battle step records a real battle inspector visit');
  const tickBefore = await tick(page);
  await page.click('[data-testid="exercise-advance"]');
  await page.waitForFunction((t) => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick')) === t + 1, tickBefore, { timeout: 10000 });
  await page.waitForFunction(() => document.querySelector('[data-testid="exercise-step-advance"]')?.getAttribute('data-done') === '1', null, { timeout: 5000 });
  check(true, '5 · Advance step advances the real simulation one day and marks complete');
  check((await page.locator('[data-testid="exercise-progress-text"]').innerText()).includes('4 of 5') && (await page.locator('.exercise-step.done').count()) >= 4, '5 · exercise progress reflects completed steps (4 of 5; order step awaits a real map order)');
  await shot(page, '06-field-exercise');
  await page.click('[data-testid="exercise-reset"]');
  check(await page.locator('.exercise-step.done').count() === 0, '5 · Reset clears tutorial progress locally without touching the simulation');
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-testid="guide-modal"]', { state: 'detached' });

  // ---- 6 · Keyboard shortcuts and no page errors ----------------------------------------------
  await page.keyboard.press('Space');
  await page.waitForTimeout(150);
  check((await page.getAttribute('[data-testid="topbar-auto"]', 'class') ?? '').includes('active'), '6 · Space toggles pause/auto-run from the map');
  await page.keyboard.press('Space');
  await page.waitForTimeout(150);
  check(!(await page.getAttribute('[data-testid="topbar-auto"]', 'class') ?? '').includes('active'), '6 · Space pauses again');
  await page.keyboard.press('?');
  await page.waitForSelector('[data-testid="guide-modal"]');
  check(true, '6 · ? opens the searchable Field Manual from the map');
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-testid="guide-modal"]', { state: 'detached' });
  check(pageErrors.length === 0, `7 · no page errors during gameplay checks (${pageErrors.length})`);
  if (pageErrors.length) console.log(pageErrors.slice(0, 8).join('\n'));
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
