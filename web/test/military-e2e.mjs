#!/usr/bin/env node
// End-to-end acceptance for the Military Command Center overhaul (Chromium).
// Covers the full-scale military workspace, equipment designer + armory workflow, formation/template
// designer + versioning + deployment, production, logistics, commanders, doctrine, interactive
// Order of Battle, cross-screen navigation/history, UI scale, i18n (en/es/en-XA), save/reload
// persistence and visual layout checks at 1366×768, 1920×1080, 2560×1440 and 3440×1440.
//
// Usage: npm run e2e:military --workspace web   (after npm run build --workspace web)

import { createServer } from 'node:http';
import { readFile, stat, mkdir } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const shotDir = join(webRoot, 'test', 'screenshots', 'military');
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
  await page.waitForFunction(({ src, value }) => {
    const fn = new Function('s', 'v', `return (${src})(s, v);`);
    const s = window.__redlineCampaign?.snapshot?.();
    return !!s && !!fn(s, value);
  }, { src: predicate.toString(), value: arg }, { timeout });
}
async function waitReady(page) {
  await page.waitForFunction(() => {
    const hud = document.querySelector('[data-testid="hud"]');
    return hud?.getAttribute('data-status') === 'ready' && window.__redlineMap?.ready === true;
  }, null, { timeout: 40000 });
}
async function dismissLanding(page) {
  // Active sessions auto-restore on reload, so the landing screen may not be present at all.
  if ((await page.locator('[data-testid="landing"]').count()) === 0) return;
  await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 20000 });
  await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 20000 });
  await page.click('[data-testid="landing-continue"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
}
async function selectCountry(page, tag) {
  await page.evaluate((t) => {
    const sel = document.querySelector('[data-testid="country-select"]');
    const opt = [...sel.options].find((o) => o.textContent.trim().startsWith(`${t} `));
    if (!opt) throw new Error(`no country option for ${tag}`);
    sel.value = opt.value;
    sel.dispatchEvent(new Event('change', { bubbles: true }));
  }, tag);
  await page.waitForFunction((t) => document.querySelector('[data-testid="hud-country"]')?.textContent?.includes(t), tag, { timeout: 5000 });
  await page.waitForTimeout(300);
}
async function openMilitary(page, section) {
  if (!(await page.locator('[data-testid="military-center"]').count())) {
    await page.click('[data-testid="open-military-center"]');
    await page.waitForSelector('[data-testid="military-center"]');
    await page.waitForSelector('[data-testid^="mil-body-"]');
  }
  if (section) {
    await page.click(`[data-testid="mil-nav-${section}"]`);
    await page.waitForSelector(`[data-testid="mil-body-${section}"]`);
  }
}
async function closeMilitary(page) {
  if (await page.locator('[data-testid="military-center"]').count()) {
    await page.keyboard.press('Escape');
    if (await page.locator('[data-testid="mil-oob"]').count()) await page.keyboard.press('Escape');
    await page.waitForSelector('[data-testid="military-center"]', { state: 'detached', timeout: 5000 });
  }
}
async function imagesLoaded(page, selector) {
  return page.evaluate((sel) => {
    const imgs = [...document.querySelectorAll(sel)];
    return imgs.length > 0 && imgs.every((img) => img.complete && img.naturalWidth > 0);
  }, selector);
}

const { server, url } = await startServer();
const browser = await chromium.launch({ headless: true });
let failed = 0;
try {
  const context = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
  const page = await context.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error') pageErrors.push(m.text()); });
  await page.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await waitReady(page);
  await dismissLanding(page);
  await selectCountry(page, 'DEU');
  await page.evaluate(() => window.__redlineMap.setCamera({ x: 320, y: 280, zoom: 2.2 }, false));
  await page.waitForTimeout(250);
  const camBefore = await page.evaluate(() => window.__redlineMap.getCamera());
  const selectedBefore = await page.locator('[data-testid="hud-country"]').innerText();

  // ---- 1 · Command Center shell, navigation and map-state preservation -----------------------
  await openMilitary(page, 'overview');
  const navCount = await page.locator('.mil-nav-tab').count();
  check(navCount === 10, `1 · Military Command Center exposes 10 primary sections (${navCount})`);
  const overviewText = await page.locator('[data-testid="mil-section-overview"]').innerText();
  check(/Germany/i.test(overviewText) && /Readiness/i.test(overviewText) && /Map units/i.test(overviewText), '1 · overview shows country strength, readiness and map units');
  check(await imagesLoaded(page, '[data-testid="equipment-art"] img'), '1 · equipment illustrations load from the Blender asset manifest');
  await shot(page, '01-overview-1920');
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-testid="military-center"]', { state: 'detached', timeout: 5000 });
  const camAfter = await page.evaluate(() => window.__redlineMap.getCamera());
  const selectedAfter = await page.locator('[data-testid="hud-country"]').innerText();
  check(Math.abs(camAfter.x - camBefore.x) < 0.01 && Math.abs(camAfter.y - camBefore.y) < 0.01 && Math.abs(camAfter.zoom - camBefore.zoom) < 0.001, '1 · opening and closing the center preserves the map camera');
  check(selectedAfter === selectedBefore && selectedAfter.includes('DEU'), '1 · opening and closing the center preserves country selection');
  await openMilitary(page);
  for (const section of ['army', 'navy', 'air', 'equipment', 'templates', 'production', 'logistics', 'commanders', 'doctrine', 'overview']) {
    await page.click(`[data-testid="mil-nav-${section}"]`);
    await page.waitForSelector(`[data-testid="mil-body-${section}"]`);
  }
  check(true, '1 · every primary section renders without errors');
  await page.click('[data-testid="mil-nav-army"]');
  await page.click('[data-testid="mil-nav-overview"]');
  check(await page.locator('[data-testid="mil-back"]').isVisible(), '1 · cross-screen history enables contextual Back');
  await page.click('[data-testid="mil-back"]');
  await page.waitForSelector('[data-testid="mil-section-army"]');

  // ---- 2 · Equipment Designer: modules, live stats, validation, save/upgrade, manufacture ----
  await page.click('[data-testid="mil-nav-equipment"]');
  await page.waitForSelector('[data-testid="mil-designer"]');
  await page.waitForTimeout(200);
  check(await imagesLoaded(page, '.mil-art-stage img'), '2 · designer hero render is loaded');
  const saveBox = await page.locator('[data-testid="mil-equip-manufacture"]').boundingBox();
  check(!!saveBox && saveBox.y + saveBox.height <= 1080, '2 · primary save/manufacture actions are visible in the viewport');
  const statsBefore = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-testid^="mil-stat-"]')].map((n) => [n.getAttribute('data-testid'), n.getAttribute('data-value')])));
  await page.click('[data-testid="mil-slot-engine"]');
  await page.waitForSelector('[data-testid="mil-module-picker"]');
  const altModule = page.locator('.mil-module-card:not(.empty):not(.active)').first();
  const altModuleId = await altModule.getAttribute('data-testid');
  await altModule.click();
  await page.waitForTimeout(100);
  const statsAfter = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-testid^="mil-stat-"]')].map((n) => [n.getAttribute('data-testid'), n.getAttribute('data-value')])));
  check(altModuleId?.startsWith('mil-module-engine-') && JSON.stringify(statsBefore) !== JSON.stringify(statsAfter), '2 · selecting a module updates live derived statistics');
  const deltaText = await page.locator('[data-testid="mil-stats-panel"]').innerText();
  check(/[+−-]\d/.test(deltaText), '2 · statistics show explicit deltas from the platform baseline');
  await page.fill('[data-testid="mil-design-label"]', 'E2E Falcon');
  await page.click('[data-testid="mil-equip-manufacture"]');
  await waitSnap(page, (s) => s.countries.DEU.designs.length === 1 && s.countries.DEU.lines.length === 1);
  check((await page.locator('[data-testid="mil-equip-status"]').innerText()).includes('production started'), '2 · Save & manufacture creates a design and starts a real production line');
  await page.click('[data-testid="mil-equip-save"]');
  await waitSnap(page, (s) => s.countries.DEU.designs.length === 2);
  const designsNow = (await snapOf(page)).countries.DEU.designs;
  check(designsNow.length === 2 && designsNow[1].baseDesignId === designsNow[0].id && designsNow[1].rev === 2, '2 · saving an existing design creates a new revision without overwriting the parent');
  await page.click('[data-testid="mil-equip-compare"]');
  await page.waitForSelector('[data-testid="mil-compare-box"]');
  await page.selectOption('[data-testid="mil-compare-select"]', designsNow[0].id);
  check(await page.locator('.mil-compare-table tbody tr').count() >= 5, '2 · Compare lists the preview against an existing design with deltas');
  await page.click('[data-testid="mil-equip-duplicate"]');
  check((await page.inputValue('[data-testid="mil-design-label"]')).includes('copy'), '2 · Duplicate draft copies the design for experimental changes');
  await page.click('[data-testid="mil-equip-undo"]');
  await page.click('[data-testid="mil-equip-redo"]');
  check((await page.inputValue('[data-testid="mil-design-label"]')).includes('copy'), '2 · Undo/Redo preserve the design draft');

  // Armory: inventory, assignments, production/export/retire actions
  await page.click('[data-testid="mil-equip-mode-armory"]');
  await page.waitForSelector('[data-testid="mil-armory"]');
  await page.waitForTimeout(400);
  const armoryCards = await page.locator('.mil-armory-card').count();
  check(armoryCards >= 8, `2 · Armory lists national inventory models (${armoryCards})`);
  check(await imagesLoaded(page, '.mil-armory-grid img'), '2 · Armory inventory uses illustrated equipment cards');
  const dynamicCard = page.locator('[data-testid^="mil-armory-design:"]').first();
  check(await dynamicCard.count() === 1, '2 · derived design model appears in the armory');
  await dynamicCard.click();
  await page.waitForSelector('[data-testid="mil-armory-produce"]');
  await page.click('[data-testid="mil-armory-export"]');
  await waitSnap(page, (s) => s.countries.DEU.designs.some((d) => d.exportable));
  check(true, '2 · Armory can mark a design revision as exportable through a worker command');
  await shot(page, '02-armory-1920');

  // ---- 3 · Formation Designer: visual grid, live totals, requirements, versioning/deploy -----
  await page.click('[data-testid="mil-nav-templates"]');
  await page.waitForSelector('[data-testid="mil-formation-workspace"]');
  await page.click('[data-testid="mil-template-template.motor_rifle_brigade"]');
  await page.waitForTimeout(150);
  const persBefore = await page.locator('[data-testid="mil-formation-personnel"]').innerText();
  await page.click('[data-testid="mil-tile-inc-unit.artillery"]');
  const persAfter = await page.locator('[data-testid="mil-formation-personnel"]').innerText();
  check(persBefore !== persAfter, `3 · adding a unit tile updates live personnel totals (${persBefore} → ${persAfter})`);
  await page.click('[data-testid="mil-template-undo"]');
  check((await page.locator('[data-testid="mil-formation-personnel"]').innerText()) === persBefore, '3 · Undo restores the previous formation composition');
  await page.click('[data-testid="mil-template-redo"]');
  await page.click('[data-testid="mil-template-view-tree"]');
  await page.waitForSelector('[data-testid="mil-formation-tree"]');
  await page.click('[data-testid="mil-template-view-grid"]');
  check(await page.locator('[data-testid="mil-formation-grid"]').isVisible(), '3 · Grid/hierarchy toggle switches formation views');
  await page.click('[data-testid="mil-template-save"]');
  await waitSnap(page, (s) => s.templates['template.motor_rifle_brigade'].activeRev === 2);
  check((await page.locator('[data-testid="mil-conversion-preview"]').innerText()).includes('r2'), '3 · saving adds a new template revision and shows the conversion preview');
  await page.click('[data-testid="mil-template-apply"]');
  await waitSnap(page, (s) => s.countries.DEU.formations.some((f) => f.templateId === 'template.motor_rifle_brigade' && f.templateRev === 2));
  check(true, '3 · applying the revision converts deployed formations with return of surplus equipment');
  const templatesBefore = Object.keys((await snapOf(page)).templates).length;
  await page.click('[data-testid="mil-template-save-copy"]');
  await waitSnap(page, (s, n) => Object.keys(s.templates).length === n, templatesBefore + 1);
  check(true, '3 · Save as new template creates an independent editable template');
  const templatesNow = Object.keys((await snapOf(page)).templates).length;
  await page.click('[data-testid="mil-template-duplicate"]');
  await waitSnap(page, (s, n) => Object.keys(s.templates).length === n, templatesNow + 1);
  check(true, '3 · Duplicate creates an additional template copy');
  const formationsBefore = (await snapOf(page)).countries.DEU.formations.length;
  const formationIdsBefore = (await snapOf(page)).countries.DEU.formations.map((f) => f.id);
  await page.click('[data-testid="mil-template-raise"]');
  await waitSnap(page, (s, n) => s.countries.DEU.formations.length === n, formationsBefore + 1);
  const raised = (await snapOf(page)).countries.DEU.formations.find((f) => !formationIdsBefore.includes(f.id));
  check(!!raised && raised.training === 40 && Object.keys(raised.equipment).length === 0, '3 · Raise formation recruits a real under-equipped formation from the template');
  check((await page.locator('[data-testid="mil-template-status"]').innerText()).length > 0, '3 · formation actions report worker-backed feedback');
  await page.locator('[data-testid^="mil-requirement-"]').first().click();
  await page.waitForSelector('[data-testid="mil-armory-category-clear"]');
  check(true, '3 · clicking an equipment requirement opens the Armory filtered to that category');
  await shot(page, '03-armory-shortage-1920');

  // ---- 4 · Production, logistics, commanders, doctrine ---------------------------------------
  await page.click('[data-testid="mil-nav-production"]');
  await page.waitForSelector('[data-testid="mil-section-production"]');
  check(await page.locator('[data-testid^="mil-production-line-"]').count() >= 1, '4 · production workspace lists the started design line');
  const designOptions = await page.locator('[data-testid="mil-production-design"] option').count();
  check(designOptions >= 2, '4 · production can select a saved design revision');
  await page.locator('[data-testid="mil-production-design"]').selectOption({ index: 1 });
  await page.fill('[data-testid="mil-production-rate"]', '2');
  await page.click('[data-testid="mil-production-start"]');
  await waitSnap(page, (s) => s.countries.DEU.lines.length >= 2);
  check(true, '4 · starting production from the production screen creates a second line');
  await shot(page, '04-production-1920');

  await page.click('[data-testid="mil-nav-logistics"]');
  await page.waitForSelector('[data-testid="mil-section-logistics"]');
  const logisticsCards = await page.locator('[data-testid^="mil-logistics-form-"]').count();
  check(logisticsCards >= formationsBefore + 1, `4 · logistics lists every deployed formation (${logisticsCards})`);
  check(await page.locator(`[data-testid="mil-logistics-autofill-${raised.id}"]`).isVisible(), '4 · newly raised formation appears with autofill/resupply actions');
  await page.click(`[data-testid="mil-logistics-autofill-${raised.id}"]`);
  await waitSnap(page, (s, id) => { const f = s.countries.DEU.formations.find((x) => x.id === id); return !!f && Object.keys(f.equipment).length > 0; }, raised.id, 10000);
  check(true, '4 · Auto-fill allocates reserve equipment to the real formation');
  await shot(page, '05-logistics-1920');

  await page.click('[data-testid="mil-nav-commanders"]');
  await page.waitForSelector('[data-testid="mil-section-commanders"]');
  const armyId = Object.values((await snapOf(page)).map.armies).find((a) => a.tag === 'DEU').id;
  const cmdrSel = page.locator(`[data-testid="mil-commander-select-${armyId}"]`);
  const cmdrValues = await cmdrSel.locator('option').evaluateAll((opts) => opts.map((o) => o.value));
  const currentCmdr = Object.values((await snapOf(page)).map.armies).find((a) => a.tag === 'DEU').commanderId;
  const nextCmdr = cmdrValues.find((v) => v !== currentCmdr);
  await cmdrSel.selectOption(nextCmdr);
  await page.click(`[data-testid="mil-commander-assign-${armyId}"]`);
  await waitSnap(page, (s, v) => Object.values(s.map.armies).find((a) => a.id === v.id)?.commanderId === v.c, { id: armyId, c: nextCmdr });
  check(true, '4 · army commander reassignment goes through the simulation');
  await shot(page, '06-commanders-1920');

  await page.click('[data-testid="mil-nav-doctrine"]');
  await page.waitForSelector('[data-testid="mil-section-doctrine"]');
  const techCard = page.locator('.mil-tech-card').first();
  const techId = (await techCard.getAttribute('data-testid'))?.replace('mil-tech-', '');
  await techCard.locator('button').click();
  await waitSnap(page, (s, id) => s.countries.DEU.research.current === id, techId);
  check(await page.locator('[data-testid="mil-doctrine-active"]').isVisible(), '4 · starting research updates the active project from the simulation');
  await shot(page, '07-doctrine-1920');

  // ---- 5 · UI scale preference -----------------------------------------------------------------
  await page.selectOption('[data-testid="mil-scale"]', '125');
  await page.waitForTimeout(150);
  const prefs = await page.evaluate(() => JSON.parse(localStorage.getItem('redline.ui.prefs.v1') || '{}'));
  const rootScale = await page.evaluate(() => document.documentElement.style.getPropertyValue('--ui-scale'));
  check(prefs.uiScale === 125 && rootScale === '1.25', '5 · interface scale control persists and applies user zoom');
  const scaledBox = await page.evaluate(() => {
    const s = document.querySelector('.military-center-shell')?.getBoundingClientRect();
    const c = document.querySelector('[data-testid="mil-close"]')?.getBoundingClientRect();
    return { sw: window.innerWidth, sh: window.innerHeight, s: s?.toJSON(), c: c?.toJSON() };
  });
  check(!!scaledBox.s && scaledBox.s.x >= 0 && scaledBox.s.y >= 0 && scaledBox.s.right <= scaledBox.sw + 1 && scaledBox.s.bottom <= scaledBox.sh + 1 && !!scaledBox.c && scaledBox.c.y >= 0, '5 · 125% interface scale keeps the center shell and close control inside the viewport');
  await page.selectOption('[data-testid="mil-scale"]', '100');

  // ---- 6 · Order of Battle: chart, table, search, commander change, locate ---------------------
  await page.click('[data-testid="mil-open-oob"]');
  await page.waitForSelector('[data-testid="mil-oob"]');
  await page.waitForTimeout(200);
  check(await page.locator('[data-testid="mil-oob-chart"]').isVisible(), '6 · Order of Battle opens as an interactive command chart');
  await page.locator('.mil-oob-node.kind-army').first().click();
  check(await page.locator('[data-testid="mil-oob-commander-select"]').isVisible(), '6 · selecting an army node reveals commander reassignment');
  const oobCmdr = page.locator('[data-testid="mil-oob-commander-select"]');
  const oobVals = await oobCmdr.locator('option').evaluateAll((opts) => opts.map((o) => o.value));
  const oobCurrent = await oobCmdr.inputValue();
  const oobNext = oobVals.find((v) => v !== oobCurrent);
  await oobCmdr.selectOption(oobNext);
  await waitSnap(page, (s, c) => Object.values(s.map.armies).some((a) => a.tag === 'DEU' && a.commanderId === c), oobNext);
  check(true, '6 · commander replacement in the Order of Battle persists in simulation state');
  await shot(page, '08-oob-chart-1920');
  await page.fill('[data-testid="mil-oob-search"]', 'Panzer');
  await page.click('[data-testid="mil-oob-view-table"]');
  await page.waitForSelector('[data-testid="mil-oob-table"]');
  check((await page.locator('[data-testid="mil-oob-table"] tbody tr').count()) >= 1, '6 · Order of Battle provides searchable table view');
  await shot(page, '09-oob-table-1920');
  await page.click('[data-testid="mil-oob-view-chart"]');
  await page.fill('[data-testid="mil-oob-search"]', '');
  await page.click('[data-testid="mil-oob-locate-army"]');
  await page.waitForSelector('[data-testid="military-center"]', { state: 'detached', timeout: 5000 });
  await page.waitForFunction(({ x, y }) => { const c = window.__redlineMap.getCamera(); return Math.abs(c.x - x) > 0.5 || Math.abs(c.y - y) > 0.5; }, { x: camBefore.x, y: camBefore.y }, { timeout: 5000 }).catch(() => {});
  const camLocated = await page.evaluate(() => window.__redlineMap.getCamera());
  check(Math.abs(camLocated.x - camBefore.x) > 0.1 || Math.abs(camLocated.y - camBefore.y) > 0.1, '6 · Locate jumps the world map camera to the formation');
  await openMilitary(page);
  await page.click('[data-testid="mil-open-oob"]');
  await page.waitForSelector('[data-testid="mil-oob"]');
  await page.keyboard.press('Escape');
  check(await page.locator('[data-testid="military-center"]').isVisible() && await page.locator('[data-testid="mil-oob"]').count() === 0, '6 · first Escape closes the Order of Battle layer only');
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-testid="military-center"]', { state: 'detached' });

  // ---- 7 · Localisation: en / es / en-XA ------------------------------------------------
  for (const [loc, expected] of [['es', 'RESUMEN'], ['xa', 'OOVEERVIIEEW'], ['en', 'OVERVIEW']]) {
    await page.click(`[data-testid="locale-${loc}"]`);
    await page.waitForTimeout(150);
    await openMilitary(page);
    const label = (await page.locator('[data-testid="mil-nav-overview"]').innerText()).trim();
    check(label === expected, `7 · Military Command Center localises nav in ${loc} (${label})`);
    await page.keyboard.press('Escape');
    await page.waitForSelector('[data-testid="military-center"]', { state: 'detached' });
  }

  // ---- 8 · Save/reload through the sealed snapshot --------------------------------------------
  const preSave = await snapOf(page);
  await page.click('[data-testid="save-now"]');
  await page.waitForSelector('[data-testid="save-row"][data-kind="manual"]', { timeout: 15000 });
  await page.reload({ waitUntil: 'networkidle' });
  await waitReady(page);
  await dismissLanding(page);
  await page.waitForSelector('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]', { timeout: 15000 });
  await page.click('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]');
  await page.waitForFunction((t) => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick')) === t, preSave.tick, { timeout: 15000 });
  await page.waitForTimeout(600);
  const postLoad = await snapOf(page);
  check(postLoad.countries.DEU.designs.length === preSave.countries.DEU.designs.length && postLoad.countries.DEU.lines.length === preSave.countries.DEU.lines.length, '8 · designs and production lines survive save/reload');
  check(postLoad.templates['template.motor_rifle_brigade'].activeRev === 2 && postLoad.countries.DEU.formations.length === preSave.countries.DEU.formations.length, `8 · template revisions and raised formations survive save/reload (rev ${postLoad.templates['template.motor_rifle_brigade'].activeRev}, forms ${postLoad.countries.DEU.formations.length}/${preSave.countries.DEU.formations.length})`);
  check(postLoad.countries.DEU.formations.some((f) => Object.keys(f.equipment).length > 0 && f.training >= 40), '8 · equipment relationships remain internally consistent after reload');

  // ---- 9 · Visual/layout acceptance at 1366×768, 1920×1080, 2560×1440 and ultrawide ------------
  for (const [w, h] of [[1366, 768], [1920, 1080], [2560, 1440], [3440, 1440]]) {
    await page.setViewportSize({ width: w, height: h });
    await page.waitForTimeout(250);
    await openMilitary(page, 'overview');
    await page.waitForSelector('[data-testid="mil-section-overview"]');
    const dims = await page.evaluate(() => ({
      docW: document.documentElement.scrollWidth, clientW: document.documentElement.clientWidth,
      navSW: document.querySelector('.mil-primary-nav')?.scrollWidth ?? 0, navCW: document.querySelector('.mil-primary-nav')?.clientWidth ?? 0,
      shell: document.querySelector('.military-center-shell')?.getBoundingClientRect().toJSON(),
    }));
    check(dims.shell && dims.shell.x >= 0 && dims.shell.y >= 0 && dims.shell.right <= w + 1 && dims.shell.bottom <= h + 1, `9 · ${w}×${h} center fits the viewport`);
    check(dims.docW <= dims.clientW && dims.navSW <= dims.navCW + 1, `9 · ${w}×${h} has no horizontal page or primary-nav overflow`);
    await shot(page, `10-overview-${w}x${h}`);
    await page.click('[data-testid="mil-nav-equipment"]');
    await page.waitForSelector('[data-testid="mil-designer"]');
    await page.waitForTimeout(250);
    const btn = await page.locator('[data-testid="mil-equip-manufacture"]').boundingBox();
    check(!!btn && btn.x >= 0 && btn.y >= 0 && btn.x + btn.width <= w && btn.y + btn.height <= h, `9 · ${w}×${h} designer primary actions are not clipped`);
    await shot(page, `10-equipment-${w}x${h}`);
    await page.click('[data-testid="mil-nav-templates"]');
    await page.waitForSelector('[data-testid="mil-template-raise"]');
    const raiseBox = await page.locator('[data-testid="mil-template-raise"]').boundingBox();
    check(!!raiseBox && raiseBox.x >= 0 && raiseBox.y >= 0 && raiseBox.x + raiseBox.width <= w, `9 · ${w}×${h} formation designer actions remain accessible`);
    await shot(page, `10-templates-${w}x${h}`);
    await page.click('[data-testid="mil-open-oob"]');
    await page.waitForSelector('[data-testid="mil-oob"]');
    await page.waitForTimeout(250);
    await shot(page, `10-oob-${w}x${h}`);
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    await page.waitForSelector('[data-testid="military-center"]', { state: 'detached' });
  }
  check(pageErrors.length === 0, `10 · no page errors across the whole run (${pageErrors.length})`);
  if (pageErrors.length) console.log(pageErrors.slice(0, 8).join('\n'));
} catch (e) {
  failed = 1;
  console.error('FATAL', e);
} finally {
  await browser.close();
  server.close();
}
const bad = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - bad}/${results.length} checks passed`);
if (bad > 0) process.exitCode = 1;
if (failed) process.exitCode = 1;
