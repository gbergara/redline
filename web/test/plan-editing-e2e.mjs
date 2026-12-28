#!/usr/bin/env node
// End-to-end checks for operational plan editing, pause/resume, army assignment and
// distribution preview (issue #27).
//
// Usage: npm run e2e:plans --workspace web   (after npm run build --workspace web)

import { createServer } from 'node:http';
import { readFile, mkdir, stat } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const shotDir = join(webRoot, 'test', 'screenshots', 'plans');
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
async function countrySelect(page, tag) {
  await page.evaluate((t) => {
    const sel = document.querySelector('[data-testid="country-select"]');
    const opt = [...sel.options].find((o) => o.textContent.trim().startsWith(`${t} `));
    if (!opt) throw new Error(`no country option for ${t}`);
    sel.value = opt.value;
    sel.dispatchEvent(new Event('change', { bubbles: true }));
  }, tag);
  await page.waitForFunction((t) => document.querySelector('[data-testid="hud-country"]')?.textContent?.includes(t), tag, { timeout: 5000 });
  await page.waitForTimeout(400);
}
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
  await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 15000 });
  await page.waitForFunction(() => !document.querySelector('[data-testid="landing-continue"]')?.disabled, null, { timeout: 15000 });
  await page.click('[data-testid="landing-continue"]');
  await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 });
  await page.waitForTimeout(600);
  await countrySelect(page, 'RUS');
  await page.click('[data-testid="left-tab-intelligence"]');
  await page.waitForSelector('[data-testid="operation-row-op-rus-west-1"]', { timeout: 8000 });

  const OP = 'op-rus-west-1';
  const row = page.locator(`[data-testid="operation-row-${OP}"]`);
  check((await row.getAttribute('data-status')) === 'draft', '1 · default RUS plan is a draft and owns the editing controls');
  check((await row.getAttribute('data-paused')) === 'false', '1 · draft plan reports not paused');
  check(await page.locator(`[data-testid="operation-armies-${OP}"]`).isVisible(), '1 · editable plan shows army assignment panel');
  const armyBox = page.locator(`[data-testid="operation-army-${OP}-army-RUS-1"]`);
  check(await armyBox.isChecked(), '1 · default army is assigned and checked');
  const slotText = await row.locator('.operation-army-slot').innerText();
  check(/Point \d+ of \d+/.test(slotText), `1 · assignment preview shows the army's target point (${slotText.trim()})`);
  check((await row.innerText()).includes('4 points'), '1 · plan row reports its point count');

  // 2 · Army assignment updates through the engine and refreshes the projection.
  await armyBox.click();
  await waitCamp(page, (s, id) => s.operations?.[id]?.armyIds?.length === 0, OP);
  check((await row.innerText()).includes('No army assigned'), '2 · removing the last army shows No army assigned');
  await armyBox.click();
  await waitCamp(page, (s, id) => s.operations?.[id]?.armyIds?.includes('army-RUS-1'), OP);
  check(await armyBox.isChecked(), '2 · re-assigning an army persists from simulation projection');

  // 3 · Edit a draft plan's axis on the map.
  const beforeDraft = await campSnap(page);
  const pointsBefore = beforeDraft.operations[OP].points.length;
  await page.click(`[data-testid="operation-edit-${OP}"]`);
  await page.waitForSelector('[data-testid="plan-draw-info"]', { timeout: 5000 });
  check(/Editing/i.test(await page.locator('[data-testid="plan-draw-info"]').innerText()), '3 · Edit axis opens the map plan tool in editing mode');
  const finishLabel = (await page.locator('[data-testid="cmd-plan-finish"]').innerText()).trim().toLowerCase();
  check(finishLabel === 'save plan', `3 · finish action becomes Save plan while editing (${finishLabel})`);
  check(/Save plan stores the new axis/i.test(await page.locator('[data-testid="command-bar"]').innerText()), '3 · command bar explains that saving edits keeps plan status');
  await page.waitForTimeout(250);
  const stage = await page.locator('[data-testid="map-stage"]').boundingBox();
  const draftCountBefore = await page.locator('.cmd-draw-count').innerText();

  await page.mouse.click(stage.x + stage.width / 2 + 80, stage.y + stage.height / 2 + 40);
  await page.waitForTimeout(300);
  const draftCountAfter = await page.locator('.cmd-draw-count').innerText();
  check(draftCountAfter !== draftCountBefore || /5 points|6 points/.test(draftCountAfter), `3 · clicking the map appends a point to the existing draft (${draftCountAfter.trim()})`);
  await shot(page, '01-plan-editing-draft');
  await page.click('[data-testid="cmd-plan-finish"]');
  await page.waitForFunction(({ id, n }) => (window.__redlineCampaign?.snapshot?.()?.operations?.[id]?.points?.length ?? 0) === n, { id: OP, n: pointsBefore + 2 }, { timeout: 8000 });
  const afterDraft = await campSnap(page);
  check(afterDraft.operations[OP].points.length === pointsBefore + 2, '3 · saving the edited draft persists the new axis in simulation projection');
  check((await page.locator('[data-testid="plan-draw-info"]').count()) === 0, '3 · map editing UI closes after saving');
  check((await page.locator('[data-testid="battle-inspector"]').count()) === 0, '3 · clicking over the battle indicator while plotting adds a plan point without opening the modal');
  const draftNotice = await page.locator('[data-testid="campaign-notice"]').innerText().catch(() => '');
  check(/Plan saved/i.test(draftNotice), `3 · saving shows plan-updated feedback (${draftNotice.trim()})`);

  // 4 · Activate, pause, edit while paused and resume.
  await page.click(`[data-testid="operation-activate-${OP}"]`);
  await waitCamp(page, (s, id) => s.operations?.[id]?.status === 'active', OP);
  await page.waitForSelector(`[data-testid="operation-pause-${OP}"]`, { timeout: 5000 });
  check((await page.locator(`[data-testid="operation-edit-${OP}"]`).count()) === 0, '4 · active unpaused plan hides edit and army controls');
  check((await page.locator(`[data-testid="operation-armies-${OP}"]`).count()) === 0, '4 · active unpaused plan locks army assignment');
  await page.click(`[data-testid="operation-pause-${OP}"]`);
  await waitCamp(page, (s, id) => s.operations?.[id]?.paused === true, OP);
  await page.waitForSelector(`[data-testid="operation-paused-badge-${OP}"]`, { timeout: 5000 });
  check((await row.getAttribute('data-paused')) === 'true', '4 · pause marks the plan as paused');
  check((await row.getAttribute('data-status')) === 'active', '4 · paused plan stays active');
  check(await page.locator(`[data-testid="operation-resume-${OP}"]`).isVisible(), '4 · paused plan offers Resume');
  check(await page.locator(`[data-testid="operation-edit-${OP}"]`).isVisible(), '4 · paused plan unlocks axis editing');
  const pausedBefore = (await campSnap(page)).operations[OP];
  await advanceDay(page);
  const pausedAfter = (await campSnap(page)).operations[OP];
  check(pausedAfter.paused === true && pausedAfter.progress === pausedBefore.progress, '4 · paused plan progress is frozen across a day advance');

  // Edit the paused plan's axis and army list, then resume.
  const pointsPaused = pausedAfter.points.length;
  await page.click(`[data-testid="operation-edit-${OP}"]`);
  await page.waitForSelector('[data-testid="plan-draw-info"]', { timeout: 5000 });
  await page.waitForTimeout(250);
  await page.mouse.click(stage.x + stage.width / 2 - 70, stage.y + stage.height / 2 - 30);
  await page.waitForTimeout(250);
  await page.click('[data-testid="cmd-plan-finish"]');
  await page.waitForFunction(({ id, n }) => (window.__redlineCampaign?.snapshot?.()?.operations?.[id]?.points?.length ?? 0) === n, { id: OP, n: pointsPaused + 2 }, { timeout: 8000 });
  const pausedEdited = (await campSnap(page)).operations[OP];
  check(pausedEdited.points.length === pointsPaused + 2 && pausedEdited.paused === true, '4 · paused plan axis edit saves while remaining paused');
  await shot(page, '02-plan-paused-editing');
  await page.click(`[data-testid="operation-resume-${OP}"]`);
  await waitCamp(page, (s, id) => s.operations?.[id]?.paused === false, OP);
  check((await row.getAttribute('data-paused')) === 'false', '4 · resume clears the paused state');
  check((await page.locator(`[data-testid="operation-edit-${OP}"]`).count()) === 0, '4 · active resumed plan locks editing again');
  await advanceDay(page);
  const resumed = (await campSnap(page)).operations[OP];
  check(resumed.paused === false && resumed.progress > 0.02, `4 · resumed plan advances again after the freeze (progress ${Math.round(resumed.progress * 100)}%)`);
  await shot(page, '03-plan-active-map');

  // 5 · Cancel discards an edit without changing the stored axis.
  await page.click(`[data-testid="operation-pause-${OP}"]`);
  await waitCamp(page, (s, id) => s.operations?.[id]?.paused === true, OP);
  const storedBeforeCancel = (await campSnap(page)).operations[OP].points.length;
  await page.click(`[data-testid="operation-edit-${OP}"]`);
  await page.waitForSelector('[data-testid="plan-draw-info"]', { timeout: 5000 });
  await page.mouse.click(stage.x + stage.width / 2 + 100, stage.y + stage.height / 2 + 10);
  await page.waitForTimeout(250);
  await page.click('[data-testid="cmd-plan-cancel"]');
  await page.waitForTimeout(400);
  const storedAfterCancel = (await campSnap(page)).operations[OP];
  check(storedAfterCancel.points.length === storedBeforeCancel && storedAfterCancel.paused === true, '5 · cancel discards draft edits and keeps the stored paused plan unchanged');
  check((await page.locator('[data-testid="plan-draw-info"]').count()) === 0, '5 · cancelling an edit closes the map drawing controls');
  const cancelNotice = await page.locator('[data-testid="campaign-notice"]').innerText().catch(() => '');
  check(/discarded/i.test(cancelNotice), `5 · cancelling an edit explains that changes were discarded (${cancelNotice.trim()})`);

  check(pageErrors.length === 0, `6 · no page errors during plan editing checks (${pageErrors.length})`);
} catch (error) {
  failed = 1;
  console.error(error);
}
await browser.close();
server.close();
const passed = results.filter((r) => r.ok).length;
if (!failed && passed !== results.length) failed = 1;
console.log(`\nplan editing e2e: ${passed}/${results.length} checks passed`);
process.exit(failed ? 1 : 0);
