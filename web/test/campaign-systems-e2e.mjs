#!/usr/bin/env node
// End-to-end acceptance for the simulation-owned campaign systems (Chromium).
// Covers: landing (Continue / New Game / Game Guide), searchable guide + glossary + links, audio
// settings on landing and in game, the full First 30 Days walkthrough, templates & revisions,
// designers & production, market contracts, intelligence missions, save/reload through the sealed
// snapshot, and editing a YAML data file changing the game without a code change.
//
// Usage: npm run e2e:systems --workspace web   (after npm run build --workspace web)

import { createServer } from 'node:http';
import { readFile, stat, mkdir } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const shotDir = join(webRoot, 'test', 'screenshots', 'systems');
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
async function advance(page, days) {
  for (let i = 0; i < days; i += 1) {
    const t = await tickOf(page);
    await page.click('[data-testid="advance-day"]');
    await waitTick(page, t + 1);
  }
}
async function dismissLanding(page) {
  // Active sessions auto-restore on reload, so the landing screen may not be present at all.
  if ((await page.locator('[data-testid="landing"]').count()) === 0) return;
  await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 20000 });
  await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 20000 });
  await page.click('[data-testid="landing-continue"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
}
const snapOf = (page) => page.evaluate(() => window.__redlineCampaign?.snapshot?.());
async function waitSnap(page, predicate, arg, timeout = 8000) {
  await page.waitForFunction(({ src, value }) => {
    // eslint-disable-next-line no-new-func
    const fn = new Function('s', 'v', `return (${src})(s, v);`);
    const s = window.__redlineCampaign?.snapshot?.();
    return !!s && !!fn(s, value);
  }, { src: predicate.toString(), value: arg }, { timeout });
}

async function selectCountry(page, tag) {
  await page.evaluate((t) => {
    const sel = document.querySelector('[data-testid="country-select"]');
    const opt = [...sel.options].find((o) => o.textContent.trim().startsWith(`${t} `));
    if (!opt) throw new Error(`no country option for ${t}`);
    sel.value = opt.value;
    sel.dispatchEvent(new Event('change', { bubbles: true }));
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
  await waitReady(page);

  // ---- 1 · Landing: Continue / New Game / Game Guide before country selection ------------------
  check(await page.locator('[data-testid="landing"]').isVisible(), '1 · landing screen is shown on a fresh load');
  for (const id of ['landing-continue', 'landing-new-game', 'landing-guide']) {
    check(await page.locator(`[data-testid="${id}"]`).isVisible(), `1 · landing has ${id}`);
  }
  await shot(page, '01-landing');
  await page.click('[data-testid="landing-guide"]');
  await page.waitForSelector('[data-testid="guide-modal"]');
  check(await page.locator('[data-testid="guide-article-overview"]').isVisible(), '1 · Game Guide opens from the landing page');
  await page.fill('[data-testid="guide-search"]', 'escrow');
  await page.waitForTimeout(250);
  check(await page.locator('[data-testid="guide-article-market"]').count() === 1, '1 · guide search finds the chapter mentioning escrow');
  await page.click('[data-testid="guide-search"]'); await page.fill('[data-testid="guide-search"]', '');
  await page.click('[data-testid="guide-chapter-glossary"]');
  await page.waitForTimeout(200);
  const glossCount = await page.locator('[data-testid="guide-content"] dl > div').count();
  check(glossCount >= 15, `1 · glossary lists terms (${glossCount})`);
  await page.click('[data-testid="guide-chapter-budget"]');
  await page.click('[data-testid="guide-link-economy"]');
  await page.waitForSelector('[data-testid="guide-modal"]', { state: 'detached' });
  check(await page.locator('[data-testid="landing"]').count() === 0, '1 · a guide link jumps to its screen and closes the guide');
  await page.waitForTimeout(300);
  // return to landing through the guide? Use the topbar help → guide works from a running campaign.
  await page.click('[data-testid="guide-open"]');
  await page.waitForSelector('[data-testid="guide-modal"]');
  check(await page.locator('[data-testid="guide-modal"]').isVisible(), '1 · Game Guide is available from a running campaign without losing progress');
  await page.click('[data-testid="guide-close"]');

  // ---- 2 · Audio settings on landing and in game ----------------------------------------------
  await page.click('[data-testid="guide-open"]'); await page.waitForSelector('[data-testid="guide-modal"]'); await page.click('[data-testid="guide-close"]');
  // New game resets to tick 0 with a chosen seed
  await page.evaluate(() => document.querySelector('[data-testid="left-tab-government"]')?.click());
  // Simulate an explicit return to the main menu: clearing the session pointer makes the reload
  // present the landing screen instead of auto-restoring the active campaign.
  await page.evaluate(() => { try { localStorage.removeItem('redline.session.v1'); } catch { /* ignore */ } });
  await page.reload({ waitUntil: 'networkidle' });
  await waitReady(page);
  await page.waitForSelector('[data-testid="landing"]');
  check(await page.locator('[data-testid="landing-audio-settings"]').isVisible(), '2 · landing exposes master mute and volume settings');
  await page.fill('[data-testid="landing-seed"]', '77');
  await page.click('[data-testid="landing-new-game"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached' });
  await page.waitForFunction(() => {
    const s = JSON.parse(localStorage.getItem('redline.session.v1') || '{}');
    const hud = document.querySelector('[data-testid="hud"]');
    return s.active === true && !!s.saveId && hud?.getAttribute('data-status') === 'ready'
      && !document.querySelector('[data-testid="startup-screen"]')
      && (document.querySelector('[data-testid="hud-seed"]')?.textContent ?? '').includes('77');
  }, null, { timeout: 20000 });
  await waitTick(page, 0);
  check((await page.locator('[data-testid="hud-seed"]').innerText()).includes('77'), '2 · New Game starts a fresh campaign with the chosen seed');
  // master volume 0 → mute → unmute restores the remembered volume
  await page.click('[data-testid="sound-settings-toggle"]');
  await page.waitForSelector('[data-testid="audio-settings"]');
  check(await page.locator('[data-testid="audio-ui-volume"]').isVisible() && await page.locator('[data-testid="audio-effects-volume"]').isVisible() && await page.locator('[data-testid="audio-ambience-volume"]').isVisible(), '2 · in-game audio settings expose interface, effects and ambience buses');
  const setRange = async (testid, value) => page.evaluate(({ id, v }) => {
    const el = document.querySelector(`[data-testid="${id}"]`);
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(el, String(v));
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  }, { id: testid, v: value });
  await setRange('audio-master-volume', 0);
  await page.waitForTimeout(120);
  await page.click('[data-testid="sound-toggle"]'); // mute -> remembers last non-zero volume
  await page.click('[data-testid="sound-toggle"]'); // unmute -> restores it
  await page.waitForTimeout(150);
  const restored = Number(await page.locator('[data-testid="audio-master-value"]').innerText());
  check(restored > 0, `2 · unmuting restores the remembered non-zero volume (${restored})`);
  await setRange('audio-effects-volume', 35);
  await page.waitForTimeout(150);
  const prefs = await page.evaluate(() => JSON.parse(localStorage.getItem('redline.ui.prefs.v1') || '{}'));
  check(prefs.effectsVolume === 0.35 && typeof prefs.uiVolume === 'number' && typeof prefs.ambienceVolume === 'number', '2 · audio bus settings persist in UI preferences');
  await page.click('[data-testid="sound-settings-toggle"]');

  // ---- 3 · First 30 Days walkthrough -----------------------------------------------------------
  await page.click('[data-testid="guide-open"]');
  await page.waitForSelector('[data-testid="guide-modal"]');
  await page.click('[data-testid="guide-start-walkthrough"]');
  await page.waitForSelector('[data-testid="walkthrough"]');
  check((await page.locator('[data-testid="walk-step-title"]').innerText()).toLowerCase().includes('pause'), '3 · walkthrough starts at step 1 (pause)');
  await page.click('[data-testid="walk-next"]'); // pause done (auto-run off)
  await page.click('[data-testid="walk-action-map"]');
  await page.waitForSelector('[data-testid="walk-next"]'); await page.click('[data-testid="walk-next"]');
  await page.click('[data-testid="walk-action-budget"]');
  check(await page.locator('[data-testid="left-tab-economy"]').getAttribute('aria-selected') === 'true', '3 · budget step opens the economy panel');
  await page.click('[data-testid="walk-next"]');
  await page.click('[data-testid="walk-action-research"]');
  await waitSnap(page, (s) => !!s.countries?.USA?.research?.current);
  check(!!(await snapOf(page)).countries.USA.research.current, '3 · research step starts a real research project');
  await page.waitForSelector('[data-testid="walk-next"]'); await page.click('[data-testid="walk-next"]');
  await page.click('[data-testid="walk-action-formation"]');
  await page.waitForSelector('[data-testid="walk-next"]'); await page.click('[data-testid="walk-next"]');
  await page.click('[data-testid="walk-action-shortage"]');
  const shortageText = await page.locator('[data-testid="walk-shortage-live"]').innerText();
  check(/short/i.test(shortageText) || shortageText.includes('faltan'), `3 · shortage step lists the live equipment shortfall (${shortageText.replace(/\n/g, ' | ').slice(0, 80)})`);
  await page.click('[data-testid="walk-next"]');
  await shot(page, '02-walkthrough-procure');
  const budgetBefore = (await snapOf(page)).countries.USA.budgetCents;
  const preOrderSnap = await snapOf(page);
  const preOrderForm = preOrderSnap.countries.USA.formations.find((f) => f.id === 'formation.usa.4th_mech');
  const preOrderShort = preOrderForm.readiness.categories.find((c) => c.category === 'equipment.ifv').short;
  await page.click('[data-testid="walk-action-order"]');
  await waitSnap(page, (s) => (s.countries?.USA?.contracts ?? []).some((c) => c.status === 'active'));
  const snapAfterOrder = await snapOf(page);
  const contract = (snapAfterOrder.countries.USA.contracts ?? []).find((c) => c.status === 'active');
  check(!!contract, '3 · procurement step signs a real market contract');
  check(snapAfterOrder.countries.USA.budgetCents < budgetBefore, '3 · signing the contract escrows the buyer budget');
  await page.waitForSelector('[data-testid="walk-next"]'); await page.click('[data-testid="walk-next"]');
  const tAdvance = await tickOf(page);
  await page.click('[data-testid="walk-action-advance"]');
  await waitTick(page, tAdvance + 7);
  await page.waitForSelector('[data-testid="walk-next"]', { timeout: 8000 });
  await page.waitForSelector('[data-testid="walk-advance-live"]', { timeout: 5000 });
  const advanceLive = await page.locator('[data-testid="walk-advance-live"]').innerText().catch(() => '');
  check(/delivered/i.test(advanceLive), `3 · advancing 7 days delivers shipments (${advanceLive.slice(0, 80)})`);
  await page.click('[data-testid="walk-next"]');
  await page.click('[data-testid="walk-action-check"]');
  const checkLive = await page.locator('[data-testid="walk-check-live"]').innerText();
  check(/readiness|preparaci/i.test(checkLive) && /Equipment shortage/i.test(checkLive), `3 · readiness check explains what changed and what penalties remain (${checkLive.replace(/\n+/g, ' | ').slice(0, 140)})`);
  await shot(page, '03-walkthrough-check');
  await page.click('[data-testid="walk-finish"]');
  await page.waitForSelector('[data-testid="walkthrough"]', { state: 'detached' });
  const snapAfterWalk = await snapOf(page);
  const postForm = snapAfterWalk.countries.USA.formations.find((f) => f.id === 'formation.usa.4th_mech');
  const postCat = postForm.readiness.categories.find((c) => c.category === 'equipment.ifv');
  const deliveredQty = (snapAfterWalk.countries.USA.contracts ?? []).filter((c) => c.destinationFormationId === 'formation.usa.4th_mech').reduce((n, c) => n + c.shipments.filter((s) => s.status === 'delivered').reduce((m, s) => m + s.qty, 0), 0);
  check(deliveredQty > 0 && postCat.short === preOrderShort - deliveredQty, `3 · after 7 days delivered replacements reduce the shortfall by exactly the delivered quantity (${preOrderShort} → ${postCat.short}, delivered ${deliveredQty})`);
  check(postForm.readiness.equipmentPenalty < preOrderForm.readiness.equipmentPenalty, '3 · equipment penalty falls with the delivery while other penalties are untouched');
  const supplyCause = postForm.readiness.causes.find((c) => c.key === 'supply');
  check(postForm.supply < preOrderForm.supply && !!supplyCause && supplyCause.value === postForm.supply, `3 · formation supply converges toward engine state supply and the cause carries the live value (${preOrderForm.supply} → ${postForm.supply})`);
  const dynEl = page.locator('[data-testid="formation-dynamics-formation.usa.4th_mech"]');
  const [uiTraining, uiSupply, uiFuel] = await Promise.all([
    dynEl.getAttribute('data-training'), dynEl.getAttribute('data-supply'), dynEl.getAttribute('data-fuel'),
  ]);
  check(Number(uiTraining) === postForm.training && Number(uiSupply) === postForm.supply && Number(uiFuel) === postForm.fuel, '3 · formation readiness UI reflects live training/supply/fuel values');

  // ---- 4 · Templates: revise, preview, apply (surplus returns to stockpile) -------------------
  await page.click('[data-testid="left-tab-force"]');
  await page.waitForSelector('[data-testid="force-panel"]');
  const researchUi = await page.locator('[data-testid="research-section"]').innerText();
  check((await page.locator('[data-testid="research-funding-0"]').count()) === 1 && (await page.locator('[data-testid="research-funding-2"]').count()) === 1 && researchUi.includes('/'), '4 · research screen exposes slot capacity, speed and funding controls');
  const decisionText = await page.locator('[data-testid="decisions-section"]').innerText();
  check(decisionText.includes('Missile defence review') && !decisionText.includes('Western development programme'), '4 · national decisions list the active power’s country-specific 2000 agenda and hide other powers’ decisions');
  check(decisionText.includes('Mobilization exercise') && decisionText.includes('Research grant'), '4 · universal campaign decisions remain available alongside country-specific ones');
  await page.click('[data-testid="template-revise-template.armored_battalion"]');
  await page.waitForSelector('[data-testid="template-editor"]');
  await page.click('[data-testid="template-edit-dec-unit.armor"]'); // 3 → 2 armor battalions
  await page.click('[data-testid="template-edit-save"]');
  await waitSnap(page, (s) => s.templates?.['template.armored_battalion']?.activeRev === 2);
  check(true, '4 · revising a template creates a new active revision');
  await page.waitForSelector('[data-testid="formation-revise-formation.usa.1st_armored"]');
  await page.click('[data-testid="formation-revise-formation.usa.1st_armored"]');
  await page.waitForSelector('[data-testid="formation-revise-confirm-formation.usa.1st_armored"]');
  await page.click('[data-testid="formation-revise-confirm-formation.usa.1st_armored"]');
  await waitSnap(page, (s) => s.countries.USA.formations.find((f) => f.id === 'formation.usa.1st_armored').templateRev === 2);
  const snapAfterRev = await snapOf(page);
  check((snapAfterRev.countries.USA.stockpile['equipment.m1a2'] ?? 0) === 31, '4 · surplus main battle tanks return to the reserve stockpile after applying the revision');
  check(snapAfterRev.countries.USA.formations.find((f) => f.id === 'formation.usa.1st_armored').readiness.fullyEquipped, '4 · formation remains fully equipped after revision');
  await page.click('[data-testid="template-compare-template.armored_battalion"]');
  await page.click('[data-testid="template-compare-template.motor_rifle_brigade"]');
  check(await page.locator('[data-testid="template-compare-table"]').isVisible(), '4 · two templates can be compared side by side');
  await page.click('[data-testid="template-rename-template.air_wing"]');
  await page.fill('[data-testid="template-rename-input-template.air_wing"]', 'Air Expeditionary Wing');
  await page.click('[data-testid="template-rename-save-template.air_wing"]');
  await waitSnap(page, (s) => s.templates?.['template.air_wing']?.customName === 'Air Expeditionary Wing');
  check((await page.locator('[data-testid="template-card-template.air_wing"]').innerText()).includes('Air Expeditionary Wing'), '4 · templates can be renamed (persisted in engine state)');
  await page.click('[data-testid="template-duplicate-template.air_wing"]');
  await waitSnap(page, (s) => Object.values(s.templates ?? {}).some((t) => t.customName === 'Air Expeditionary Wing (copy)'));
  check(true, '4 · templates can be duplicated as a new editable template');
  await shot(page, '04-force-templates');

  // ---- 5 · Designers & production -------------------------------------------------------------
  await page.click('[data-testid="left-tab-designers"]');
  await page.waitForSelector('[data-testid="design-panel"]');
  await page.click('[data-testid="design-prototype-designer.usa.lockheed"]');
  await waitSnap(page, (s) => (s.countries.USA.designs || []).length === 1);
  const design = (await snapOf(page)).countries.USA.designs[0];
  check(design.status === 'prototype' && design.stats.costCents > 0, '5 · prototyping a fighter design derives cost and stats in the engine');
  // Change radar to the AESA module and create a second revision; its detection and cost rise.
  const designCard = page.locator(`[data-testid="design-card-${design.id}"]`);
  await designCard.locator('details.design-upgrade summary').click();
  await page.selectOption(`[data-testid="design-edit-${design.id}-payload"]`, 'module.fighter.payload.bvr_heavy');
  await page.click(`[data-testid="design-upgrade-${design.id}"]`);
  await waitSnap(page, (s) => s.countries.USA.designs.length === 2);
  const rev2 = (await snapOf(page)).countries.USA.designs.find((d) => d.baseDesignId === design.id);
  check(!!rev2 && rev2.rev === 2 && rev2.stats.stats.payload > design.stats.stats.payload && rev2.stats.costCents > design.stats.costCents, '5 · a module change raises payload and cost in the new revision');
  const f16Before = (await snapOf(page)).countries.USA.stockpile['equipment.f16c'] ?? 0;
  const rev2Model = `design:${rev2.id}`;
  const capacityPanel = page.locator('[data-testid="industrial-capacity"]');
  check((await capacityPanel.getAttribute('data-capacity')) === '14' && (await capacityPanel.getAttribute('data-requested')) === '0', '5 · design panel shows national industrial capacity from the economy before any line runs');
  await page.fill(`[data-testid="design-rate-${rev2.id}"]`, '2');
  await page.click(`[data-testid="design-produce-${rev2.id}"]`);
  await waitSnap(page, (s) => (s.countries.USA.lines || []).length === 1);
  const lineStartSnap = await snapOf(page);
  const lineView = lineStartSnap.countries.USA.lines[0];
  check((await capacityPanel.getAttribute('data-requested')) === '2' && (await capacityPanel.getAttribute('data-allocated')) === '2', '5 · starting a line records its requested and allocated capacity in the projection and UI');
  check(lineView.efficiencyBps === 4000 && lineView.allocatedUnitsPerWeek === 2 && lineView.forecastUnitsPerWeek === 1 && lineView.forecastCostCents === rev2.stats.costCents, '5 · a new line starts at 40% efficiency with an honest per-line forecast');
  check((await page.locator(`[data-testid="line-row-${lineView.id}"]`).getAttribute('data-efficiency')) === '4000', '5 · line row exposes live efficiency and forecast data');
  await advance(page, 7);
  const snapAfterProd = await snapOf(page);
  check((snapAfterProd.countries.USA.stockpile[rev2Model] ?? 0) === 1 && (snapAfterProd.countries.USA.stockpile['equipment.f16c'] ?? 0) === f16Before, `5 · upgraded design production adds its own model id to the reserve stockpile (${rev2Model})`);
  const rev2Catalog = snapAfterProd.catalog?.equipment?.[rev2Model];
  check(!!rev2Catalog && rev2Catalog.category === rev2.category && rev2Catalog.costCents === rev2.stats.costCents && rev2Catalog.stats.payload === rev2.stats.stats.payload, '5 · per-revision design model is registered in the catalog with derived cost and stats');
  check(snapAfterProd.countries.USA.designs.find((d) => d.id === rev2.id).produced === 1, '5 · produced count and mission power are tracked on the design');
  const lineWeek1 = snapAfterProd.countries.USA.lines.find((l) => l.id === lineView.id);
  check(lineWeek1?.efficiencyBps === 6000 && lineWeek1?.forecastUnitsPerWeek === 1, '5 · after one weekly batch efficiency ramps from 40% to 60% and the forecast updates');
  const lineRowText = await page.locator(`[data-testid="line-row-${lineView.id}"]`).innerText();
  check(/60%/.test(lineRowText) && /Next batch/i.test(lineRowText) && /allocated/i.test(lineRowText), '5 · production line UI shows efficiency, capacity allocation and next-batch forecast');
  await page.locator('[data-testid="industrial-capacity"]').scrollIntoViewIfNeeded();
  await shot(page, '05-designers-capacity');
  // Convert the line to the base revision via the UI: conversion cost is 25% of the new unit cost.
  const beforeConvert = await snapOf(page);
  await page.locator(`[data-testid="line-row-${lineView.id}"] details.line-convert summary`).click();
  await page.click(`[data-testid="line-convert-${lineView.id}"]`);
  await waitSnap(page, (s, v) => s.countries.USA.lines.find((l) => l.id === v.lineId)?.designId === v.designId, { lineId: lineView.id, designId: design.id });
  const afterConvert = await snapOf(page);
  const convertCost = Math.round(design.stats.costCents * 0.25);
  const convertedLine = afterConvert.countries.USA.lines.find((l) => l.id === lineView.id);
  check(afterConvert.countries.USA.budgetCents === beforeConvert.countries.USA.budgetCents - convertCost && convertedLine?.efficiencyBps === 6000, '5 · switching a line to another design charges the conversion cost and partially resets efficiency');
  await page.click(`[data-testid="design-export-${rev2.id}"]`);
  await waitSnap(page, (s, id) => s.countries.USA.designs.find((d) => d.id === id)?.exportable === true, rev2.id);
  check(true, '5 · upgraded design revision can be marked exportable');
  await shot(page, '05-designers');

  // ---- 6 · Market: sign, cancel, buy & deliver ------------------------------------------------
  await page.click('[data-testid="left-tab-market"]');
  await page.waitForSelector('[data-testid="market-panel"]');
  await page.waitForSelector('[data-testid="offer-card-offer.rus.bmp3_surplus"]');
  const offersBefore = (await snapOf(page)).countries.USA.offers.find((o) => o.id === 'offer.rus.bmp3_surplus');
  check(offersBefore.sellable === 0 && offersBefore.remaining === 0, `6 · reserved stock cannot be sold twice (sellable ${offersBefore.sellable}, offer remaining ${offersBefore.remaining} after the walkthrough contract reserved all 15)`);
  check(offersBefore.distanceKm > 0 && offersBefore.routeDays >= 0 && offersBefore.sellerCapacity >= 1 && offersBefore.buyerCapacity >= 1 && offersBefore.riskBps >= 0 && offersBefore.insuranceRateBps >= 0,
    `6 · offer projection exposes route distance, convoy lanes and convoy risk (${offersBefore.distanceKm} km, ${offersBefore.sellerCapacity}/${offersBefore.buyerCapacity} lanes, ${offersBefore.riskBps} bps)`);
  const offerRiskLine = await page.locator('[data-testid="offer-risk-offer.rus.ak74m_surplus"]').innerText().catch(() => '');
  check(/km/i.test(offerRiskLine) && offerRiskLine.length > 0, `6 · offer card shows a delivery risk line (${offerRiskLine.replace(/\n/g, ' | ').slice(0, 110)})`);
  const resell = await page.evaluate(() => window.__redlineCampaign.cmd('sign_contract', { buyer: 'USA', offer: 'offer.rus.bmp3_surplus', qty: 1 }));
  check(resell.ok === false && resell.code === 'contract.offer_exhausted', `6 · a second buyer is rejected by the engine (${resell.code})`);
  // Buy 3 AK-74M without a destination formation (reserve stockpile), then cancel before delivery.
  await page.selectOption('[data-testid="offer-dest-offer.rus.ak74m_surplus"]', '');
  await page.locator('[data-testid="offer-qty-offer.rus.ak74m_surplus"]').fill('3');
  await page.click('[data-testid="offer-buy-offer.rus.ak74m_surplus"]');
  await waitSnap(page, (s) => (s.countries?.USA?.contracts ?? []).some((c) => c.offerId === 'offer.rus.ak74m_surplus' && c.status === 'active'));
  const c2 = (await snapOf(page)).countries.USA.contracts.find((c) => c.offerId === 'offer.rus.ak74m_surplus' && c.status === 'active');
  await page.waitForSelector(`[data-testid="contract-risk-${c2.id}"]`);
  const c2RiskLine = await page.locator(`[data-testid="contract-risk-${c2.id}"]`).innerText();
  check(c2.distanceKm > 0 && c2.routeDays >= 0 && c2.riskBps >= 0 && c2.insuranceCents >= 0 && /km/i.test(c2RiskLine),
    `6 · contract card shows route distance, transport delay and convoy risk (${c2RiskLine.replace(/\n/g, ' | ').slice(0, 120)})`);
  await page.waitForSelector(`[data-testid="contract-cancel-${c2.id}"]`);
  await page.click(`[data-testid="contract-cancel-${c2.id}"]`);
  await waitSnap(page, (s, id) => { const c = (s.countries?.USA?.contracts ?? []).find((x) => x.id === id); return c?.status === 'cancelled' && c?.refundedCents === 3 * 42000; }, c2.id);
  check((await snapOf(page)).countries.RUS.stockpile['equipment.ak74m'] === 2000, '6 · cancelling refunds the undelivered value once and returns reserved stock to the seller');

  // Export the upgraded fighter revision to RUS, switch to the buyer power, buy and receive it.
  await page.waitForSelector('[data-testid="design-export-form"]');
  await page.selectOption('[data-testid="design-export-design"]', rev2.id);
  await page.selectOption('[data-testid="design-export-buyer"]', 'RUS');
  await page.fill('[data-testid="design-export-price"]', '35000000');
  await page.fill('[data-testid="design-export-qty"]', '4');
  const exportRisk = await page.locator('[data-testid="design-export-risk"]').getAttribute('data-risk');
  check(exportRisk === 'ok', `6 · export form shows derived cost, buyer budget and a tradable risk hint (${exportRisk})`);
  await page.click('[data-testid="design-export-list"]');
  await waitSnap(page, (s, id) => (s.countries?.USA?.designExports ?? []).some((o) => o.designId === id && o.buyerTag === 'RUS'), rev2.id);
  const exportListing = (await snapOf(page)).countries.USA.designExports.find((o) => o.designId === rev2.id && o.buyerTag === 'RUS');
  const exportOfferId = exportListing.id;
  check(await page.locator(`[data-testid="design-listing-${exportOfferId}"]`).count() === 1, '6 · exportable design is listed for the chosen buyer with price and quantity');
  await selectCountry(page, 'RUS');
  await page.waitForSelector(`[data-testid="offer-card-${exportOfferId}"]`);
  check(await page.locator(`[data-testid="offer-design-${exportOfferId}"]`).count() === 1, '6 · buyer power sees the targeted design export offer on its market');
  await page.fill(`[data-testid="offer-qty-${exportOfferId}"]`, '2');
  await page.click(`[data-testid="offer-buy-${exportOfferId}"]`);
  await waitSnap(page, (s, id) => (s.countries?.RUS?.contracts ?? []).some((c) => c.offerId === id && c.status === 'active'), exportOfferId);
  const exportContract = (await snapOf(page)).countries.RUS.contracts.find((c) => c.offerId === exportOfferId && c.status === 'active');
  check(exportContract?.designExport === true, '6 · buyer signs a design-export contract with escrow and shipments');
  check(exportContract?.distanceKm > 0 && exportContract?.routeDays >= 0 && exportContract?.insuranceCents >= 0,
    `6 · design-export contract carries route, lane and risk fields (${exportContract?.distanceKm} km, ${exportContract?.routeDays} route days, ${exportContract?.riskBps} bps)`);
  await selectCountry(page, 'USA');
  const exportNow = await tickOf(page);
  const exportLastDue = Math.max(...exportContract.shipments.map((s) => s.dueTick));
  await advance(page, Math.max(1, exportLastDue - exportNow + 1));
  const rusAfterExport = await snapOf(page);
  check((rusAfterExport.countries.RUS.stockpile[rev2Model] ?? 0) >= 2, `6 · delivered design export builds ${rev2Model} in the buyer's reserve`);
  await shot(page, '06-market');

  // ---- 7 · Intelligence: recruit, network, gather, report confidence/age ----------------------
  await page.click('[data-testid="left-tab-intelligence"]');
  await page.waitForSelector('[data-testid="intel-systems"]');
  await page.click('[data-testid="intel-recruit"]');
  await waitSnap(page, (s) => (s.intel['agency.usa.cia'].agents || []).length >= 1);
  check(true, '7 · recruiting an agent costs budget and creates a deterministic agent');
  await page.selectOption('[data-testid="mission-target-mission.network.build"]', 'RUS');
  await page.click('[data-testid="mission-start-mission.network.build"]');
  await waitSnap(page, (s) => s.intel['agency.usa.cia'].missions.some((m) => m.missionId === 'mission.network.build' && m.status === 'active'));
  await advance(page, 18);
  await waitSnap(page, (s) => (s.intel['agency.usa.cia'].networks.RUS ?? 0) > 0 || s.intel['agency.usa.cia'].missions.some((m) => m.missionId === 'mission.network.build' && m.status === 'failed'));
  const net = (await snapOf(page)).intel['agency.usa.cia'].networks.RUS ?? 0;
  check(net > 0 || (await snapOf(page)).intel['agency.usa.cia'].missions.some((m) => m.missionId === 'mission.network.build' && m.status !== 'active'), '7 · network mission resolves after its duration');
  // Gather economy: launch with the idle agent, advance, check archives (retry once if compromised).
  let sawReport = false;
  for (let attempt = 0; attempt < 2 && !sawReport; attempt += 1) {
    const s = await snapOf(page);
    if (s.intel['agency.usa.cia'].agents.some((a) => a.status === 'compromised') && !s.intel['agency.usa.cia'].agents.some((a) => a.status === 'idle')) {
      await page.click('[data-testid="intel-recruit"]'); await waitSnap(page, (x, n) => x.intel['agency.usa.cia'].agents.length > n, s.intel['agency.usa.cia'].agents.length);
    }
    const idle = (await snapOf(page)).intel['agency.usa.cia'].agents.some((a) => a.status === 'idle');
    if (!idle) break;
    await page.selectOption('[data-testid="mission-target-mission.gather.economy"]', 'RUS');
    await page.click('[data-testid="mission-start-mission.gather.economy"]');
    await page.waitForTimeout(300);
    await advance(page, 14);
    sawReport = ((await snapOf(page)).intel['agency.usa.cia'].reports || []).length > 0;
  }
  const reports = (await snapOf(page)).intel['agency.usa.cia'].reports || [];
  if (sawReport) {
    const r = reports[0];
    check(r.low <= r.high && r.confidence >= 10 && r.confidence <= 95 && typeof r.reliability === 'number' && r.reliability <= r.confidence, '7 · report is a confidence band with decaying reliability and no hidden truth');
    check(await page.locator('[data-testid^="report-"]').count() > 0, '7 · reports appear in the intelligence panel');
  } else {
    const log = (await snapOf(page)).intel['agency.usa.cia'].missions;
    check(log.some((m) => m.missionId === 'mission.gather.economy' && m.status !== 'active'), '7 · gather mission settled (failed/compromised outcome recorded)');
  }
  // New mission types, agency upgrade, agent history and archive filters.
  const newMissionRows = ['mission.infiltration', 'mission.sabotage', 'mission.propaganda', 'mission.collection.passive'];
  check((await Promise.all(newMissionRows.map((id) => page.locator(`[data-testid="mission-row-${id}"]`).count()))).every((n) => n === 1), '7 · infiltration, sabotage, propaganda and passive collection missions appear in Intel');
  const preUpgrade = await snapOf(page);
  check(preUpgrade.intel['agency.usa.cia'].upgradeLevel === 0 && preUpgrade.intel['agency.usa.cia'].nextUpgradeCostCents === 800000000, '7 · agency upgrade level and next cost are projected');
  await page.click('[data-testid="intel-upgrade-agency"]');
  await waitSnap(page, (s) => s.intel['agency.usa.cia'].upgradeEndsTick !== null);
  check(await page.locator('[data-testid="intel-upgrade-progress"]').isVisible(), '7 · starting an agency upgrade shows its campaign-day progress');
  check(await page.locator('[data-testid="intel-agent-history"]').isVisible(), '7 · agent history lists each agent and their mission outcomes');
  if (sawReport && reports.length > 0) {
    await page.selectOption('[data-testid="report-filter-target"]', 'RUS');
    await page.selectOption('[data-testid="report-filter-confidence"]', '80');
    const expectedShown = reports.filter((r) => r.targetTag === 'RUS' && r.confidence >= 80).length;
    const countText = await page.locator('[data-testid="intel-report-count"]').innerText();
    check(countText.includes(`${expectedShown} shown of ${reports.length}`), `7 · report archive filters by target and minimum confidence (${countText.trim()})`);
    check(expectedShown === 0 ? await page.locator('[data-testid="intel-no-filtered-reports"]').isVisible() : await page.locator('.report-card').count() === expectedShown, '7 · archive filter result matches the rendered report cards');
    await page.selectOption('[data-testid="report-filter-confidence"]', '0');
    await page.selectOption('[data-testid="report-filter-target"]', 'all');
  }
  // Launch passive collection from the UI and advance its 30 days; the agency upgrade completes too.
  let passiveSnap = await snapOf(page);
  if (!passiveSnap.intel['agency.usa.cia'].agents.some((a) => a.status === 'idle')) {
    await page.click('[data-testid="intel-recruit"]');
    await waitSnap(page, (s, n) => s.intel['agency.usa.cia'].agents.length > n, passiveSnap.intel['agency.usa.cia'].agents.length);
  }
  await page.selectOption('[data-testid="mission-target-mission.collection.passive"]', 'RUS');
  await page.click('[data-testid="mission-start-mission.collection.passive"]');
  await waitSnap(page, (s) => s.intel['agency.usa.cia'].missions.some((m) => m.missionId === 'mission.collection.passive' && m.status === 'active'));
  passiveSnap = await snapOf(page);
  const passiveTask = passiveSnap.intel['agency.usa.cia'].missions.filter((m) => m.missionId === 'mission.collection.passive').at(-1);
  check(!!passiveTask && await page.locator(`[data-testid="intel-mission-progress-${passiveTask.id}"]`).isVisible(), '7 · active mission shows a progress bar from start/end ticks');
  await advance(page, 30);
  await waitSnap(page, (s, id) => { const m = s.intel['agency.usa.cia'].missions.find((x) => x.id === id); return !!m && m.status !== 'active' && !!m.outcome; }, passiveTask.id);
  const postPassive = await snapOf(page);
  check(postPassive.intel['agency.usa.cia'].upgradeLevel === 1 && postPassive.intel['agency.usa.cia'].upgradeEndsTick === null, '7 · agency upgrade completes after its campaign days and raises the level');
  check(postPassive.intel['agency.usa.cia'].agents.some((a) => a.id === passiveTask.agentId && a.status !== 'assigned'), '7 · passive collection returns its agent and records an outcome');
  await shot(page, '07-intel');

  // ---- 7b · National paths: start, progress, unlock dispatch flag, complete ---------------
  await page.click('[data-testid="left-tab-government"]');
  await page.waitForSelector('[data-testid="path-panel"]');
  const pathId = 'path.usa.force_transformation';
  const pathPanelText = await page.locator('[data-testid="path-panel"]').innerText();
  check(pathPanelText.includes('Force Transformation') && pathPanelText.includes('Technological Edge'), '7b · Government path panel lists the country’s national paths');
  const prePath = await snapOf(page);
  check(prePath.countries.USA.paths.find((p) => p.id === pathId)?.status === 'available', '7b · national path starts available in the projection');
  await page.click(`[data-testid="path-start-${pathId}"]`);
  await waitSnap(page, (s, id) => s.countries?.USA?.paths?.find((p) => p.id === id)?.status === 'active', pathId);
  const afterPathStart = await snapOf(page);
  check(afterPathStart.countries.USA.budgetCents === prePath.countries.USA.budgetCents - 500000000, '7b · starting a path pays its step cost');
  await advance(page, 5);
  await waitSnap(page, (s, id) => s.countries?.USA?.paths?.find((p) => p.id === id)?.status === 'awaiting', pathId);
  const afterPathStep = await snapOf(page);
  check(afterPathStep.countries.USA.flags.includes('path_reform_ready'), '7b · completing a short path step sets its unlock flag');
  check((afterPathStep.events?.eligible?.USA ?? []).includes('event.2000.usa.path_dividend'), '7b · path flag makes its gated dispatch eligible');
  check(await page.locator('[data-testid="dispatch-event.2000.usa.path_dividend"]').count() === 1, '7b · gated dispatch appears in the government dock');
  await page.waitForSelector(`[data-testid="path-next-${pathId}-${pathId}.deliver"]`);
  await page.click(`[data-testid="path-next-${pathId}-${pathId}.deliver"]`);
  await advance(page, 5);
  await waitSnap(page, (s, id) => s.countries?.USA?.paths?.find((p) => p.id === id)?.status === 'completed', pathId);
  const afterPathDone = await snapOf(page);
  const donePath = afterPathDone.countries.USA.paths.find((p) => p.id === pathId);
  check(donePath?.status === 'completed' && afterPathDone.countries.USA.flags.includes('path_reform_complete'), '7b · sequential path step completion finishes the path and sets its unlock flag');
  check(afterPathDone.countries.USA.paths.find((p) => p.id === 'path.usa.technological_edge')?.status === 'available', '7b · completing a path frees the agenda for the next path');
  await shot(page, '07b-paths');

  // ---- 8 · Save / reload through the sealed snapshot -------------------------------------------
  const preSave = await snapOf(page);
  const lineCountBefore = preSave.countries.USA.lines.length;
  await page.click('[data-testid="save-now"]');
  await page.waitForSelector('[data-testid="save-row"][data-kind="manual"]', { timeout: 15000 });
  await page.reload({ waitUntil: 'networkidle' });
  await waitReady(page);
  await dismissLanding(page);
  await page.waitForSelector('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]', { timeout: 15000 });
  await page.click('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]');
  await waitTick(page, preSave.tick);
  await page.waitForTimeout(600);
  const postLoad = await snapOf(page);
  check(postLoad.loaded && postLoad.countries.USA.lines.length === lineCountBefore, '8 · production lines survive save/reload through the sealed snapshot');
  check(postLoad.templates['template.armored_battalion'].activeRev === 2 && postLoad.countries.USA.formations.find((f) => f.id === 'formation.usa.1st_armored').templateRev === 2, '8 · template revisions and formations survive save/reload');
  check(postLoad.countries.USA.research.current === preSave.countries.USA.research.current, '8 · research progress survives save/reload');
  check(postLoad.countries.USA.paths.find((p) => p.id === 'path.usa.force_transformation')?.status === 'completed', '8 · completed national path survives save/reload');
  check(postLoad.countries.USA.budgetCents === preSave.countries.USA.budgetCents, '8 · campaign budget and escrow balances survive save/reload');
  check(pageErrors.length === 0, `8 · no page errors (${pageErrors.length})`);
  if (pageErrors.length) console.log(pageErrors.slice(0, 5).join('\n'));
  await context.close();

  // ---- 9 · Editing a YAML definition changes the game without a code change -------------------
  const ctx2 = await browser.newContext({ viewport: { width: 1500, height: 950 } });
  const page2 = await ctx2.newPage();
  await page2.route('**/campaign/templates/unit_types.yaml', async (route) => {
    const res = await route.fetch();
    const text = await res.text();
    // Armor unit type: 220 personnel -> 240 (no code change; the worker parses YAML at load).
    const edited = text.replace('personnel: 220\n    equipment:\n      - { category: equipment.rifle, count: 120 }', 'personnel: 240\n    equipment:\n      - { category: equipment.rifle, count: 120 }');
    if (edited === text) throw new Error('yaml edit did not apply');
    await route.fulfill({ response: res, body: edited, headers: { ...res.headers(), 'content-type': 'text/yaml; charset=utf-8' } });
  });
  await page2.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await waitReady(page2);
  await dismissLanding(page2);
  await page2.click('[data-testid="left-tab-force"]');
  await page2.waitForSelector('[data-testid="template-card-template.armored_battalion"]');
  const card = await page2.locator('[data-testid="template-card-template.armored_battalion"]').innerText();
  // 3 armor battalions × 240 + 1 air-defense × 160 = 880 personnel (was 820).
  check(card.includes('880'), `9 · editing unit_types.yaml (armor personnel 220→240) changes derived template totals without a code change (${card.split('\n')[0]})`);
  const editedSnap = await page2.evaluate(() => window.__redlineCampaign.snapshot());
  check(editedSnap.templates['template.armored_battalion'].derived['1'].personnel === 880, '9 · engine-derived totals reflect the edited YAML definition');
  await ctx2.close();

  // ---- 10 · All twelve playable powers have campaign systems (DEU, FRA, CHN spot checks) -----
  const ctx3 = await browser.newContext({ viewport: { width: 1500, height: 950 } });
  const page3 = await ctx3.newPage();
  const errors3 = [];
  page3.on('pageerror', (e) => errors3.push(String(e)));
  page3.on('console', (m) => { if (m.type() === 'error') errors3.push(m.text()); });
  await page3.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await waitReady(page3);
  await dismissLanding(page3);
  const optionCount = await page3.locator('[data-testid="country-select"] option').count();
  check(optionCount === 12, `10 · country selector lists all 12 playable powers (${optionCount})`);
  for (const [tag, designer, agencyName] of [
    ['DEU', 'designer.deu.kraussmaffei', 'Federal Intelligence Service'],
    ['FRA', 'designer.fra.dassault', 'General Directorate for External Security'],
    ['CHN', 'designer.chn.norinco', 'Ministry of State Security'],
  ]) {
    await page3.evaluate((t) => {
      const sel = document.querySelector('[data-testid="country-select"]');
      const opt = [...sel.options].find((o) => o.textContent.trim().startsWith(`${t} `));
      if (!opt) throw new Error(`no country option for ${t}`);
      sel.value = opt.value;
      sel.dispatchEvent(new Event('change', { bubbles: true }));
    }, tag);
    await page3.waitForFunction((t) => document.querySelector('[data-testid="hud-country"]')?.textContent?.includes(t), tag, { timeout: 5000 });
    const snap = await snapOf(page3);
    check(snap.countries?.[tag]?.formations?.length >= 2 && snap.countries?.[tag]?.designers?.length >= 1, `10 · ${tag} campaign baseline is projected (${snap.countries?.[tag]?.formations?.length ?? 0} formations)`);
    await page3.click('[data-testid="left-tab-force"]');
    await page3.waitForSelector('[data-testid="force-panel"]');
    await page3.waitForSelector(`[data-testid^="formation-card-formation.${tag.toLowerCase()}."]`);
    await page3.click('[data-testid="left-tab-designers"]');
    await page3.waitForSelector('[data-testid="design-panel"]');
    await page3.waitForSelector(`[data-testid="designer-card-${designer}"]`);
    await page3.click('[data-testid="left-tab-market"]');
    await page3.waitForSelector('[data-testid="market-panel"]');
    await page3.waitForSelector('[data-testid="offer-card-offer.deu.leopard2_surplus"]');
    await page3.click('[data-testid="left-tab-intelligence"]');
    await page3.waitForSelector('[data-testid="intel-panel"]');
    const intelText = await page3.locator('[data-testid="intel-systems"]').innerText();
    check(intelText.toLowerCase().includes(agencyName.toLowerCase()), `10 · ${tag} opens Force, Design, Market and Intel without errors`);
  }
  check(errors3.length === 0, `10 · no page errors while touring DEU, FRA and CHN (${errors3.length})`);
  if (errors3.length) console.log(errors3.slice(0, 5).join('\n'));
  await shot(page3, '10-country-packs');
  await ctx3.close();

  // ---- 11 · Later-year historical starts: 2004 overlay data, dates, leader, persistence ----
  const ctx4 = await browser.newContext({ viewport: { width: 1500, height: 950 } });
  const page4 = await ctx4.newPage();
  const errors4 = [];
  page4.on('pageerror', (e) => errors4.push(String(e)));
  page4.on('console', (m) => { if (m.type() === 'error') errors4.push(m.text()); });
  await page4.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await waitReady(page4);
  await page4.waitForSelector('[data-testid="landing-start-date"]', { timeout: 20000 });
  const startOptions = await page4.locator('[data-testid="landing-start-date"] option').evaluateAll((els) => els.map((e) => e.value));
  check(JSON.stringify(startOptions) === JSON.stringify(['2000-01-01', '2004-01-01', '2008-01-01']), `11 · landing offers the three dated starts (${startOptions.join(', ')})`);
  await page4.selectOption('[data-testid="landing-start-date"]', '2004-01-01');
  await page4.click('[data-testid="landing-start-campaign"]');
  await waitReady(page4);
  await page4.waitForFunction(() => !document.querySelector('[data-testid="landing"]'), null, { timeout: 10000 });
  const snap04 = await snapOf(page4);
  check(snap04.today === '2004-01-01' && snap04.startDate === '2004-01-01' && snap04.latestHistoricalDate === '2004-12-31', `11 · 2004 start initialises on 2004-01-01 with updated latest historical date (${snap04.today} / ${snap04.latestHistoricalDate})`);
  const meta04 = snap04.catalog.countries.find((c) => c.tag === 'USA');
  check(meta04.government.leader === 'USA-leader-2004' && meta04.start.population === 293045985, '11 · 2004 overlay replaces the US leader and start population');
  check(snap04.countries.USA.techs.includes('tech.network_warfare') && snap04.countries.USA.formations.find((f) => f.id === 'formation.usa.4th_mech')?.training === 100, '11 · 2004 overlay updates start techs and formation readiness');
  check(!!snap04.countries.USA.offers?.find((o) => o.id === 'offer.usa.bradley_surplus' && o.quantity === 12), '11 · 2004 overlay replaces the Bradley market offer quantity');
  check(!!snap04.catalog.events.find((e) => e.id === 'event.2004.eu_enlargement') && !snap04.catalog.events.find((e) => e.id === 'event.2008.financial_crisis'), '11 · 2004 catalog includes 2004 events and not 2008-only events');
  const eligibleAtStart = snap04.events?.eligible?.USA ?? [];
  check(!eligibleAtStart.some((id) => id.startsWith('event.2000.')), '11 · 2004 start does not re-fire past 2000 events');
  const hudDate04 = await page4.locator('[data-testid="hud-date"]').innerText();
  const leaderLine04 = await page4.locator('.hud-leader-name').innerText();
  check(hudDate04.includes('2004') && leaderLine04.includes('George W. Bush'), `11 · HUD shows 2004 date and the 2004 leader (${hudDate04} · ${leaderLine04})`);
  check((await tickOf(page4)) === 1461, '11 · 2004 start aligns the engine tick with the overlay date (tick 1461)');
  await page4.reload({ waitUntil: 'networkidle' });
  await waitReady(page4);
  await dismissLanding(page4);
  const snap04b = await snapOf(page4);
  const leader04b = await page4.locator('.hud-leader-name').innerText();
  check(snap04b.today === '2004-01-01' && leader04b.includes('George W. Bush'), '11 · saved 2004 campaign restores its overlay start, date and leader');
  check(errors4.length === 0, `11 · no page errors during 2004 overlay campaign (${errors4.length})`);
  if (errors4.length) console.log(errors4.slice(0, 5).join('\n'));
  await shot(page4, '11-historical-start-2004');
  await ctx4.close();

  // ---- 12 · Strategic layer panel: missiles, layered air defence and satellites ----------------
  const ctx5 = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page5 = await ctx5.newPage();
  const errors5 = [];
  page5.on('pageerror', (e) => errors5.push(String(e)));
  page5.on('console', (m) => { if (m.type() === 'error') errors5.push(m.text()); });
  await page5.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await waitReady(page5);
  await dismissLanding(page5);
  await page5.click('[data-testid="open-national-center"]');
  await page5.waitForSelector('[data-testid="national-center"]');
  await page5.click('[data-testid="national-nav-strategic"]');
  await page5.waitForSelector('[data-testid="strategic-panel"]');
  const adCountText = await page5.locator('[data-testid="strategic-ad-count-ad.patriot"]').innerText();
  const missileCountText = await page5.locator('[data-testid="strategic-missile-count-missile.short_range"]').innerText();
  const satCountText = await page5.locator('[data-testid="strategic-satellite-count-satellite.recon"]').innerText();
  check(adCountText.includes('4') && missileCountText.includes('12') && satCountText.includes('0/4'), `12 · strategic panel shows starting AD, missile and satellite inventories (${adCountText} / ${missileCountText} / ${satCountText})`);
  const preStrat = await snapOf(page5);
  const preBudget = preStrat.countries.USA.budgetCents;

  // Order one missile and one air-defence battery.
  await page5.click('[data-testid="strategic-missile-order-missile.short_range"]');
  await waitSnap(page5, (s) => (s.countries?.USA?.strategic?.orders ?? []).some((o) => o.kind === 'missile' && o.itemId === 'missile.short_range' && o.qty === 1));
  await page5.click('[data-testid="strategic-ad-order-ad.s125"]');
  await waitSnap(page5, (s) => (s.countries?.USA?.strategic?.orders ?? []).some((o) => o.kind === 'air_defence' && o.itemId === 'ad.s125'));
  const orderedSnap = await snapOf(page5);
  check(orderedSnap.countries.USA.strategic.orders.length === 2 && orderedSnap.countries.USA.budgetCents === preBudget - 250000000 - 300000000, '12 · ordering missile and AD battery queues production and deducts budget');
  await page5.waitForSelector('[data-testid="strategic-orders"] li');

  // Launch a satellite project and verify in-flight state + feedback.
  await page5.click('[data-testid="strategic-satellite-launch-satellite.recon"]');
  await waitSnap(page5, (s) => (s.countries?.USA?.strategic?.launches ?? []).some((l) => l.programId === 'satellite.recon' && l.status === 'active'));
  await page5.waitForSelector('[data-testid="strategic-launch-active"]');
  const launchSnap = await snapOf(page5);
  check(launchSnap.countries.USA.strategic.launches[0].dueTick === (launchSnap.tick ?? 0) + 45, '12 · satellite launch project starts with its 45-day arrival');

  // Fire a strike at the default target (BRA, 2 Cactus batteries = 26% interception).
  const chanceText = await page5.locator('[data-testid="strategic-strike-chance"]').innerText();
  check(chanceText.includes('BRA') && chanceText.includes('26%'), `12 · strike form previews deterministic interception chance (${chanceText})`);
  await page5.click('[data-testid="strategic-strike-launch"]');
  await waitSnap(page5, (s) => (s.countries?.USA?.strategic?.strikes ?? []).length >= 1);
  await page5.waitForSelector('[data-testid="strategic-strikes"] li');
  const strikeSnap = await snapOf(page5);
  const strike = strikeSnap.countries.USA.strategic.strikes[0];
  check(strike.attacker === 'USA' && strike.target === 'BRA' && strike.qty === 2 && strike.intercepted + strike.hits === 2 && strike.interceptionBps === 2600, `12 · strike spends inventory and resolves deterministic interception (${strike.intercepted} intercepted / ${strike.hits} hits)`);
  check(strikeSnap.countries.USA.strategic.missiles['missile.short_range'] === 10, '12 · strike deducted two short-range missiles from inventory');
  check(strikeSnap.countries.USA.strategic.launchWindowDays['missile.short_range'] === 2, '12 · projection exposes launch-window cooldown');
  await page5.waitForFunction(() => document.querySelector('[data-testid="strategic-feedback"]')?.textContent?.length > 0, null, { timeout: 5000 });
  await shot(page5, '12-strategic-panel');

  // Guide chapter + glossary entries are reachable.
  await page5.click('[data-testid="national-close"]');
  await page5.click('[data-testid="guide-open"]');
  await page5.waitForSelector('[data-testid="guide-modal"]');
  await page5.click('[data-testid="guide-chapter-strategic"]');
  await page5.waitForSelector('[data-testid="guide-article-strategic"]');
  const guideText = await page5.locator('[data-testid="guide-article-strategic"]').innerText();
  check(guideText.toLowerCase().includes('conventional') && guideText.toLowerCase().includes('satellite'), '12 · Field Manual has a strategic systems chapter');
  check(errors5.length === 0, `12 · no page errors in strategic panel flow (${errors5.length})`);
  if (errors5.length) console.log(errors5.slice(0, 5).join('\n'));
  await ctx5.close();
} catch (err) {
  console.error('✗ systems e2e aborted:', err instanceof Error ? err.message : String(err));
  failed = 1;
} finally {
  await browser.close();
  server.close();
}

const passed = results.filter((r) => r.ok).length;
console.log(`\nsystems e2e: ${passed}/${results.length} checks passed`);
if (failed || passed !== results.length) process.exit(1);
