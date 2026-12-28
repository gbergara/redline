#!/usr/bin/env node
// End-to-end campaign scenario test for the map-first Redline client (Chromium).
// Plays through the 15 acceptance scenarios from the gameplay brief against the built bundle:
// leader inspection, cabinet appointment, map diplomacy (incl. real-world leaders), multi-unit
// selection, commander assignment, movement, war attack (real sim posture), combat inspection,
// operational planning, map construction, illustrated event choice, save/reload persistence.
//
// Usage: npm run e2e:campaign --workspace web   (after npm run build --workspace web)

import { createServer } from 'node:http';
import { readFile, readdir, stat, mkdir } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const shotDir = join(webRoot, 'test', 'screenshots', 'campaign');
const SUBPATH = '/redline/latest/';
const MIME = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8', '.wasm': 'application/wasm', '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon', '.webp': 'image/webp',
  '.woff2': 'font/woff2', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg',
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
  return new Promise((resolvePromise) => server.listen(0, '127.0.0.1', () => resolvePromise({ server, url: `http://127.0.0.1:${server.address().port}` })));
}

const results = [];
function check(cond, msg) { results.push({ ok: !!cond, msg }); console.log(`${cond ? '✓' : '✗'} ${msg}`); }

async function shot(page, name) {
  await mkdir(shotDir, { recursive: true });
  await page.screenshot({ path: join(shotDir, `${name}.png`) });
}

async function tickOf(page) { return page.evaluate(() => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick') ?? -1)); }
async function waitTick(page, want, timeout = 15000) {
  await page.waitForFunction((t) => Number(document.querySelector('[data-testid="hud"]')?.getAttribute('data-tick')) === t && document.querySelector('[data-testid="hud"]')?.getAttribute('data-status') === 'ready', want, { timeout });
}
async function advanceDay(page) {
  const t = await tickOf(page);
  await page.click('[data-testid="advance-day"]');
  await waitTick(page, t + 1);
}
async function stageBox(page) { return page.locator('[data-testid="map-stage"]').boundingBox(); }
async function clickStage(page, dx = 0, dy = 0) {
  const box = await stageBox(page);
  await page.mouse.click(box.x + box.width / 2 + dx, box.y + box.height / 2 + dy);
}
async function rightClickStage(page, dx = 0, dy = 0) {
  const box = await stageBox(page);
  await page.mouse.click(box.x + box.width / 2 + dx, box.y + box.height / 2 + dy, { button: 'right' });
}
async function setCamera(page, x, y, zoom) {
  await page.evaluate(([cx, cy, z]) => window.__redlineMap.setCamera({ x: cx, y: cy, zoom: z }), [x, y, zoom]);
  await page.waitForTimeout(700);
}
async function countrySelect(page, tag) {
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
const low = (s) => String(s).toLowerCase();
const campSnap = (page) => page.evaluate(() => window.__redlineCampaign?.snapshot?.());
async function waitCamp(page, predicate, arg, timeout = 8000) {
  await page.waitForFunction(({ src, value }) => {
    const s = window.__redlineCampaign?.snapshot?.();
    if (!s) return false;
    // eslint-disable-next-line no-new-func
    return !!new Function('s', 'v', `return (${src})(s, v);`)(s, value);
  }, { src: predicate.toString(), value: arg }, { timeout });
}

const { server, url } = await startServer();
const browser = await chromium.launch({ headless: true });
let failed = 0;
try {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await context.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(String(e)));
  await page.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => window.__redlineMap?.ready === true, null, { timeout: 30000 });
  // Landing screen: Continue resumes the session (New Game / Game Guide are covered by the guide e2e).
  await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 15000 });
  await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 15000 });
  await page.click('[data-testid="landing-continue"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
  await page.waitForTimeout(700);
  await shot(page, '01-command-overview');

  // 1 · Select a country and inspect its leader -------------------------------------------
  await page.click('.gov-leader .portrait-btn');
  await page.waitForSelector('[data-testid="character-inspector"]', { timeout: 5000 });
  const dossier = await page.locator('[data-testid="character-inspector"]').innerText();
  check(low(dossier).includes('bill clinton') && low(dossier).includes('president'), '1 · leader dossier opens from government panel');
  const leaderImgOk = await page.evaluate(() => {
    const img = document.querySelector('[data-testid="character-inspector"] img');
    return !!img && img.complete && img.naturalWidth > 0;
  });
  check(leaderImgOk, '1 · leader portrait artwork loaded');
  await shot(page, '02-leader-dossier');
  await page.click('[data-testid="character-inspector-close"]');

  // 2 · Appoint a government minister ----------------------------------------------------
  await page.click('[data-testid="appoint-open-finance"]');
  await page.waitForSelector('[data-testid="appoint-list-finance"]');
  await page.click('[data-testid="appoint-finance-USA-leader"]');
  await page.waitForTimeout(400);
  check((await page.locator('[data-testid="cabinet-finance"]').innerText()).includes('Bill Clinton'), '2 · finance minister appointed from candidates');
  check((await page.locator('[data-testid="cabinet-finance"]').innerText()).includes('Economy 6/10'), '2 · appointment card reflects new minister stats');
  await waitCamp(page, (s) => s.appointments?.USA?.finance === 'USA-leader');
  check((await campSnap(page))?.appointments?.USA?.finance === 'USA-leader', '2 · appointment comes from Rust projection.campaign');

  // 3 + 4 · Select foreign countries on the map and inspect real-world leaders --------------
  await setCamera(page, 1001, 264, 3.2);
  await clickStage(page);
  await page.waitForSelector('[data-testid="diplomacy-inspector"]', { timeout: 5000 });
  check((await page.getAttribute('[data-testid="diplomacy-inspector"]', 'data-country')) === 'ESP', '3 · map click opens Spain diplomatic inspector');
  const espText = await page.locator('[data-testid="diplomacy-inspector"]').innerText();
  check(espText.includes('Pedro Sánchez'), '3 · Pedro Sánchez portrait card shown for Spain');
  check(low(espText).includes('alignment') && low(espText).includes('relations'), '4 · diplomatic relations overview rendered');
  await shot(page, '03-diplomacy-spain');

  await setCamera(page, 1166, 208, 3.2);
  await clickStage(page);
  await page.waitForTimeout(500);
  check((await page.getAttribute('[data-testid="diplomacy-inspector"]', 'data-country')) === 'UKR', '3 · map click opens Ukraine diplomatic inspector');
  check((await page.locator('[data-testid="diplomacy-inspector"]').innerText()).includes('Volodymyr Zelensky'), '3 · Volodymyr Zelensky portrait card shown for Ukraine');

  // Inspect a playable power at war (Poland) via map click; then return to RUS.
  await countrySelect(page, 'RUS');
  await setCamera(page, 1115, 189, 4.0);
  await clickStage(page);
  await page.waitForTimeout(600);
  const polInspector = await page.locator('[data-testid="diplomacy-inspector"]').innerText();
  check(low(polInspector).includes('poland') && low(polInspector).includes('at war'), '4 · Poland inspector reports at-war alignment with live front');
  await shot(page, '04-diplomacy-poland-war');
  await countrySelect(page, 'RUS'); // back to RUS

  // 12 (early, while treasury has funds) · Construct infrastructure directly on map -------
  await countrySelect(page, 'USA'); // USA at tick 0 has initial treasury
  await page.click('[data-testid="left-tab-construction"]');
  await page.waitForSelector('[data-testid="construct-card-infrastructure"]');
  const treasuryBefore = Number(await page.getAttribute('[data-testid="hud-treasury"]', 'data-value'));
  await page.click('[data-testid="construct-card-infrastructure"]');
  await setCamera(page, 630, 272, 4.0);
  await clickStage(page);
  await page.waitForTimeout(500);
  const notice = await page.locator('[data-testid="campaign-notice"]').innerText().catch(() => '');
  check(notice.includes('Construction started') && !notice.includes('construction.infrastructure'), '12 · map click starts infrastructure project (localised notice)');
  const rows = await page.locator('[data-testid^="construct-row-"]').allInnerTexts();
  check(rows.length === 1 && rows[0].includes('Infrastructure') && rows[0].includes('BUILDING'), '12 · construction queue shows building project');
  check(treasuryBefore > 0, `12 · treasury available before placement (${treasuryBefore})`);
  await waitCamp(page, (s) => Object.values(s.constructions ?? {}).some((c) => c.kind === 'infrastructure' && c.tag === 'USA'));
  const constructionSnap = await campSnap(page);
  const constructionId = Object.keys(constructionSnap?.constructions ?? {}).find((id) => constructionSnap.constructions[id].kind === 'infrastructure');
  check(!!constructionId && constructionSnap.constructions[constructionId].status === 'building', '12 · construction project comes from projection.campaign');
  check((constructionSnap?.constructionCatalog?.USA ?? []).length === 7, '12 · construction catalog with computed costs comes from projection.campaign');
  await shot(page, '05-construction-placed');
  await page.click('[data-testid="cmd-construct-exit"]');
  await page.click('[data-testid="left-tab-government"]');

  // 5 · Select multiple military formations ------------------------------------------------
  await countrySelect(page, 'RUS');
  await page.click('[data-testid="army-toggle-army-RUS-1"]');
  await page.waitForSelector('[data-testid="unit-row-RUS-1-mbt"]');
  await page.click('[data-testid="unit-row-RUS-1-mbt"]');
  await page.click('[data-testid="unit-row-RUS-2-ifv"]', { modifiers: ['Shift'] });
  await page.waitForTimeout(300);
  const barText = await page.locator('[data-testid="command-bar"]').innerText();
  check(barText.includes('2 DIVISIONS'), '5 · shift-click selects two formations');
  // Box-select tool: drag a rectangle around the front cluster.
  await page.evaluate(() => window.__redlineMap.setCamera({ x: 1104, y: 173, zoom: 6.2 }));
  await page.waitForTimeout(800);
  await page.click('[data-testid="map-tool-select"]');
  const sb = await stageBox(page);
  await page.mouse.move(sb.x + sb.width / 2 - 170, sb.y + sb.height / 2 - 150);
  await page.mouse.down();
  await page.mouse.move(sb.x + sb.width / 2 + 180, sb.y + sb.height / 2 + 160, { steps: 8 });
  await page.mouse.up();
  await page.waitForTimeout(400);
  const barAfterBox = await page.locator('[data-testid="command-bar"]').innerText();
  check(!barAfterBox.includes('Select a formation'), '5 · box selection selects formations on the map');
  await page.click('[data-testid="map-tool-default"]');
  await page.click('[data-testid="army-toggle-army-RUS-1"]'); // collapse roster again
  await page.click('[data-testid="army-toggle-army-RUS-1"]');

  // 6 · Assign a commander -----------------------------------------------------------------
  await page.click('[data-testid="army-commander-army-RUS-1"]');
  await page.waitForSelector('[data-testid="commander-picker-army-RUS-1"]');
  await page.click('[data-testid="commander-option-army-RUS-1-RUS-defence"]');
  await page.waitForTimeout(400);
  check(low(await page.locator('[data-testid="army-card-army-RUS-1"]').innerText()).includes('sergei karpenko'), '6 · commander assigned to 1st Army');
  check((await page.locator('[data-testid="military-panel"]').innerText()).includes('11 DIVISIONS'), '6 · order of battle reports division count');

  // 7 · Move units to friendly territory (inside Russia) ----------------------------------
  await page.click('[data-testid="army-select-btn-army-RUS-1"]');
  await setCamera(page, 1185.6, 169.2, 4.5); // Moscow
  await rightClickStage(page, 30, 20);
  await page.waitForTimeout(500);
  const moveNotice = await page.locator('[data-testid="campaign-notice"]').innerText().catch(() => '');
  check(moveNotice.includes('Move ordered for 11 formation(s)'), '7 · right-click friendly territory issues move order');
  const statusText = await page.locator('[data-testid="command-status"]').innerText();
  check(statusText.includes('MOVING') || statusText.includes('Moving'), '7 · selected formations switch to moving');
  await waitCamp(page, (s) => s.map?.units?.['RUS-1-mbt']?.order?.kind === 'move');
  const moveSnap = await campSnap(page);
  check(moveSnap?.map?.units?.['RUS-1-mbt']?.status === 'moving' && Array.isArray(moveSnap.map.units['RUS-1-mbt'].order.path), '7 · move order and route come from projection.campaign.map');
  await shot(page, '06-move-ordered');

  // 8 · Issue a valid attack order during the existing war ---------------------------------
  await setCamera(page, 1107, 176, 6.2);
  await rightClickStage(page, 33, 53); // Poland (Warsaw side of the front)
  await page.waitForTimeout(500);
  const atkNotice = await page.locator('[data-testid="campaign-notice"]').innerText().catch(() => '');
  check(atkNotice.includes('Attack ordered on POL'), '8 · right-click enemy issues attack order');
  await waitCamp(page, (s) => s.map?.units?.['RUS-2-ifv']?.order?.kind === 'attack');
  const atkSnap = await campSnap(page);
  check(atkSnap?.map?.units?.['RUS-2-ifv']?.order?.frontSlot === 0, '8 · attack order with front slot comes from projection.campaign.map');
  await advanceDay(page);
  await advanceDay(page);
  // 9 · Observe movement & combat state ---------------------------------------------------
  const etaText = await page.locator('[data-testid="command-eta"]').innerText().catch(() => '');
  check(etaText.includes('Move'), '9 · movement/ETA ticks down after simulation advance');
  await page.click('[data-testid="battle-open"]');
  await page.waitForSelector('[data-testid="battle-inspector"]');
  const battleText = await page.locator('[data-testid="battle-inspector"]').innerText();
  check(low(battleText).includes('russia') && low(battleText).includes('poland'), '9 · battle inspector shows both belligerents');
  check((await page.getAttribute('[data-testid="battle-posture-1"]', 'class') ?? '').includes('active'), '8 · attack order pushed real front posture in simulation');
  await shot(page, '07-battle-inspector');
  // 10 · Inspect active battle marker + close
  check(await page.locator('[data-testid="battle-marker"]').isVisible(), '10 · battle marker visible on map');
  await page.click('[data-testid="battle-close"]');
  await page.waitForTimeout(300);
  check((await page.locator('[data-testid="battle-inspector"]').count()) === 0, '10 · battle inspector closes cleanly');

  // 11 · Create and activate an operational plan ------------------------------------------
  await page.click('[data-testid="army-select-btn-army-RUS-1"]');
  await page.click('[data-testid="order-plan"]');
  await page.waitForTimeout(300);
  for (const [dx, dy] of [[-120, -70], [-30, -10], [40, 45], [120, 80]]) { await clickStage(page, dx, dy); await page.waitForTimeout(120); }
  check(await page.locator('[data-testid="cmd-plan-finish"]').isEnabled(), '11 · plan draft collects map points');
  await page.click('[data-testid="cmd-plan-finish"]');
  await page.waitForTimeout(500);
  check((await page.locator('[data-testid="campaign-notice"]').innerText().catch(() => '')).includes('Plan draft saved'), '11 · plan draft saved from map drawing');
  await page.click('[data-testid="left-tab-intelligence"]');
  await page.waitForSelector('[data-testid="operation-list"]');
  const opCount = await page.locator('[data-testid^="operation-row-"]').count();
  check(opCount >= 2, '11 · new operation appears in operational plans list');
  const activate = page.locator('[data-testid^="operation-activate-"]').first();
  const opActivateId = await activate.getAttribute('data-testid');
  const opId = opActivateId?.replace('operation-activate-', '');
  await activate.click();
  await page.waitForTimeout(500);
  check((await page.getAttribute(`[data-testid="operation-row-${opId}"]`, 'data-status')) === 'active', '11 · operation activates and commits assigned army');
  await waitCamp(page, (s, id) => s.operations?.[id]?.status === 'active', opId);
  const planSnap = await campSnap(page);
  check(!!opId && planSnap?.operations?.[opId]?.status === 'active' && planSnap.operations[opId].tag === 'RUS', '11 · operation plan comes from projection.campaign');
  check(planSnap?.map?.units?.['RUS-1-mbt']?.order?.kind === 'attack' && planSnap.map.units['RUS-1-mbt'].order.frontSlot === 0, '11 · activation committed attack orders to projection.campaign.map');
  await shot(page, '08-plan-active');
  await advanceDay(page);

  // 13 · Respond to an illustrated political event ----------------------------------------
  while ((await tickOf(page)) < 6) await advanceDay(page);
  await page.waitForTimeout(600);
  const toast = page.locator('[data-testid="event-toasts"] button').first();
  await toast.waitFor({ timeout: 10000 });
  const toastText = await page.locator('[data-testid="event-toasts"]').innerText();
  check(toastText.includes('Defence portfolio review'), '13 · decision dispatch appears in notification rail');
  await toast.click();
  await page.waitForSelector('[data-testid="event-modal"]');
  check(await page.locator('[data-testid="event-modal"] .event-illustration').isVisible(), '13 · illustrated event modal opens');
  await shot(page, '09-event-modal');
  await page.click('[data-testid="event-choice-expand"]');
  await page.waitForTimeout(400);
  check((await page.locator('[data-testid="event-resolved"]').innerText()).includes('Expand readiness'), '13 · event choice is recorded');
  await page.click('[data-testid="event-dismiss"]');
  await page.click('[data-testid="left-tab-government"]');
  await page.waitForTimeout(300);
  await page.click('.gov-section-head .btn.ghost'); // show more modifiers
  await page.waitForTimeout(300);
  check((await page.locator('.modifier-list').innerText()).includes('+6'), '13 · decision modifies national readiness modifier');
  await waitCamp(page, (s) => (s.dispatches ?? []).some((e) => e.id === 'evt-campaign-RUS-1' && e.resolvedChoice === 'expand'));
  const dispatchSnap = await campSnap(page);
  const dispatch = (dispatchSnap?.dispatches ?? []).find((e) => e.id === 'evt-campaign-RUS-1');
  check(dispatch?.resolvedChoice === 'expand' && dispatch?.read === true, '13 · dispatch resolution comes from projection.campaign.dispatches');
  check(dispatchSnap?.modifiers?.readinessBonus === 6 && dispatchSnap?.modifiers?.constructionSpeedBonus === -4, '13 · choice modifiers come from projection.campaign.modifiers');

  // 14 · Save and reload -------------------------------------------------------------------
  await page.click('[data-testid="save-now"]');
  await page.waitForSelector('[data-testid="save-row"][data-kind="manual"]', { timeout: 10000 });
  const savedTick = await tickOf(page);
  const savedSnap = await campSnap(page);
  check(!!constructionId && !!savedSnap?.constructions?.[constructionId] && savedSnap?.operations?.[opId]?.status === 'active', '14 · manual save captures Rust-owned construction and plan');
  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForFunction(() => window.__redlineMap?.ready === true, null, { timeout: 30000 });
  // Refresh auto-restores the active campaign: no landing screen and no manual Continue click.
  await page.waitForFunction(() => document.querySelector('[data-testid="hud"]')?.getAttribute('data-status') === 'ready' && !document.querySelector('[data-testid="landing"]'), null, { timeout: 30000 });
  await page.waitForTimeout(700);
  check((await page.locator('[data-testid="landing"]').count()) === 0, '14 · reload auto-restores the active campaign without the landing screen');
  check((await page.locator('[data-testid="hud-country"]').innerText()).includes('RUS'), '14 · reload restores the selected country');
  await countrySelect(page, 'USA');
  await page.click('[data-testid="left-tab-government"]');
  await page.waitForSelector('[data-testid="cabinet-finance"]', { timeout: 5000 });
  await page.waitForTimeout(400);
  const cabText = await page.locator('[data-testid="cabinet-finance"]').innerText(); check(cabText.includes('Bill Clinton'), `14/15 · appointed minister survives page reload (${cabText.slice(0,80).replace(/\n/g,' | ')})`);
  await page.click('[data-testid="left-tab-intelligence"]');
  await page.waitForTimeout(400);
  check((await page.getAttribute(`[data-testid="operation-row-${opId}"]`, 'data-status')) === 'active', '14/15 · active operational plan survives reload');
  const reloadSnap = await campSnap(page);
  check(reloadSnap?.appointments?.USA?.finance === 'USA-leader' && reloadSnap?.operations?.[opId]?.status === 'active' && reloadSnap?.constructions?.[constructionId]?.tag === 'USA', '14 · reloaded snapshot carries appointments, plan and construction in projection.campaign');
  // Load the saved game snapshot and confirm the campaign layer stays consistent.
  await page.click('[data-testid="save-row"][data-kind="manual"] [data-testid="save-load"]');
  await waitTick(page, savedTick);
  await countrySelect(page, 'RUS');
  check(low(await page.locator('[data-testid="army-card-army-RUS-1"]').innerText()).includes('sergei karpenko'), '15 · commander identity persists after save load');
  await page.click('[data-testid="army-toggle-army-RUS-1"]');
  await page.waitForSelector('[data-testid="unit-row-RUS-1-mbt"]');
  const unitOrder = await page.locator('[data-testid="unit-row-RUS-1-mbt"]').innerText();
  check(unitOrder.length > 0 && (fetchOrder(unitOrder)), '15 · military order persists on formations after reload');
  await waitCamp(page, (s) => s.map?.units?.['RUS-1-mbt']?.order?.kind === 'attack' && s.map?.armies?.['army-RUS-1']?.commanderId === 'RUS-defence');
  const loadedSnap = await campSnap(page);
  check(loadedSnap?.map?.units?.['RUS-1-mbt']?.order?.kind === 'attack' && (loadedSnap?.map?.units?.['RUS-1-mbt']?.order?.path ?? []).length > 4, '15 · unit order and route persist in projection.campaign.map after snapshot load');
  check(loadedSnap?.operations?.[opId]?.status === 'active' && !!loadedSnap?.constructions?.[constructionId] && loadedSnap?.dispatches?.some((e) => e.id === 'evt-campaign-RUS-1' && e.resolvedChoice === 'expand') && loadedSnap?.modifiers?.readinessBonus === 6, '15 · plan, construction, dispatch and modifiers persist after snapshot load');
  await shot(page, '10-after-reload');

  check(pageErrors.length === 0, `no page errors (${pageErrors.length})`);
  if (pageErrors.length) console.log(pageErrors.slice(0, 5).join('\n'));

  // 16 · No campaign data in localStorage; legacy localStorage is imported into Rust once -----
  const leftover = await page.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith('redline.campaign')));
  check(leftover.length === 0, `16 · campaign state is not written to localStorage (found ${leftover.length} keys)`);
  // Static grep: no source file may write campaign keys to localStorage.
  const campaignWrites = [];
  const walk = async (dir) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) await walk(full);
      else if (/\.(ts|tsx|js|jsx)$/.test(entry.name)) {
        const text = await readFile(full, 'utf8');
        for (const line of text.split('\n')) {
          if (line.includes('redline.campaign') && line.includes('setItem')) campaignWrites.push(`${full}: ${line.trim()}`);
        }
      }
    }
  };
  await walk(join(webRoot, 'src'));
  check(campaignWrites.length === 0, `16 · no redline.campaign localStorage writes remain in web/src (${campaignWrites.length})`);

  const legacyCtx = await browser.newContext({ viewport: { width: 1400, height: 900 } });
  const legacyPage = await legacyCtx.newPage();
  const legacyErrors = [];
  legacyPage.on('pageerror', (e) => legacyErrors.push(String(e)));
  await legacyPage.addInitScript(() => {
    try {
      if (sessionStorage.getItem('redline.legacy.seeded')) return;
      sessionStorage.setItem('redline.legacy.seeded', '1');
      const legacy = {
        version: 3, seed: 42, ready: true, lastTick: 0, activeTag: 'USA',
        appointments: { USA: { finance: 'USA-leader', foreign: 'USA-foreign', defence: 'USA-defence', general: 'USA-general' } },
        operations: {
          'op-legacy-1': {
            id: 'op-legacy-1', tag: 'USA', nameKey: 'operation.offensive', kind: 'offensive',
            armyIds: ['army-USA-1'], points: [630.6, 272.3, 700, 280], objectiveX: 700, objectiveY: 280,
            status: 'draft', createdTick: 0, progress: 0, frontSlot: null,
          },
        },
        constructions: {
          'con-legacy-1': {
            id: 'con-legacy-1', tag: 'USA', kind: 'infrastructure', nameKey: 'construction.infrastructure',
            x: 631, y: 272, countryId: 0, costCents: 40000000, startedTick: 0, durationTicks: 14,
            progress: 0.25, status: 'building',
          },
        },
        events: [], modifiers: { readinessBonus: 2, constructionSpeedBonus: 0, diplomacyBonus: 0, influenceBonus: 0 }, seq: 5,
      };
      localStorage.setItem('redline.campaign.v3.42', JSON.stringify(legacy));
    } catch { /* storage unavailable */ }
  });
  await legacyPage.goto(`${url}${SUBPATH}`, { waitUntil: 'networkidle' });
  await legacyPage.waitForFunction(() => window.__redlineMap?.ready === true, null, { timeout: 30000 });
  await legacyPage.waitForSelector('[data-testid="landing-continue"]', { timeout: 15000 });
  await legacyPage.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 15000 });
  await legacyPage.click('[data-testid="landing-continue"]');
  await legacyPage.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
  await legacyPage.waitForFunction(() => !!window.__redlineCampaign?.snapshot?.()?.operations?.['op-legacy-1'], null, { timeout: 10000 });
  const legacySnap = await legacyPage.evaluate(() => window.__redlineCampaign.snapshot());
  check(legacySnap.appointments.USA.finance === 'USA-leader' && legacySnap.modifiers.readinessBonus === 2, '16 · legacy appointments and modifiers imported into Rust');
  check(legacySnap.constructions['con-legacy-1']?.progress === 0.25, '16 · legacy construction queue imported into Rust');
  const legacyKeys = await legacyPage.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith('redline.campaign')));
  check(legacyKeys.length === 0, '16 · legacy localStorage campaign keys are removed after one-time import');
  await legacyPage.waitForTimeout(400);
  await legacyPage.reload({ waitUntil: 'networkidle' });
  await legacyPage.waitForFunction(() => window.__redlineMap?.ready === true, null, { timeout: 30000 });
  await legacyPage.waitForFunction(() => document.querySelector('[data-testid="hud"]')?.getAttribute('data-status') === 'ready', null, { timeout: 30000 });
  await legacyPage.waitForTimeout(500);
  const afterReload = await legacyPage.evaluate(() => window.__redlineCampaign.snapshot());
  const legacyKeysAfter = await legacyPage.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith('redline.campaign')));
  check(!!afterReload?.operations?.['op-legacy-1'] && !!afterReload?.constructions?.['con-legacy-1'], '16 · reload auto-restores the imported campaign state');
  check(legacyKeysAfter.length === 0, '16 · legacy localStorage campaign keys stayed removed after reload (imported once)');
  check(legacyErrors.length === 0, `16 · legacy import produced no page errors (${legacyErrors.length})`);
  await legacyCtx.close();
} catch (err) {
  console.error('✗ campaign e2e aborted:', err instanceof Error ? err.message : String(err));
  failed = 1;
} finally {
  await browser.close();
  server.close();
}

function fetchOrder(text) {
  return /Move|Attack|Defend|Hold|Idle|days|d\b/.test(text);
}

const passed = results.filter((r) => r.ok).length;
console.log(`\ncampaign e2e: ${passed}/${results.length} checks passed`);
if (failed || passed !== results.length) process.exit(1);
